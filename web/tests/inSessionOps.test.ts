import assert from "node:assert/strict";
import test from "node:test";
import type { SessionConfigOption, TabStatus } from "../src/types/protocol.ts";
import {
  canMutateSessionConfig,
  canSendPrompt,
  canUseComposer,
  getConfigMutationDisabledReason,
  isExecutableLocalSlashInput,
  isSessionBusy,
  isSlashEntryEnabledForStatus,
  prioritizeSlashEntriesForStatus,
} from "../src/utils/inSessionOps.ts";

const SAMPLE_CONFIG_OPTIONS: SessionConfigOption[] = [
  {
    id: "model",
    name: "Model",
    category: "model",
    type: "select",
    currentValue: "claude-sonnet-4",
    options: [
      { value: "claude-sonnet-4", name: "Claude Sonnet 4" },
      { value: "claude-opus-4", name: "Claude Opus 4" },
    ],
  },
  {
    id: "effort",
    name: "Effort",
    category: "thought_level",
    type: "select",
    currentValue: "medium",
    options: [
      { value: "low", name: "Low" },
      { value: "medium", name: "Medium" },
      { value: "high", name: "High" },
    ],
  },
];

test("canMutateSessionConfig allows ACP mode/config mutations while idle and during active turns", () => {
  const allowed: TabStatus[] = [
    "idle",
    "running",
    "waiting_permission",
    "waiting_elicitation",
  ];
  for (const status of allowed) {
    assert.equal(canMutateSessionConfig(status), true, `expected ${status} to allow config mutation`);
    assert.equal(getConfigMutationDisabledReason(status), undefined);
  }

  const blocked: TabStatus[] = ["starting", "error", "closed"];
  for (const status of blocked) {
    assert.equal(canMutateSessionConfig(status), false, `expected ${status} to block config mutation`);
    assert.ok(getConfigMutationDisabledReason(status));
  }
});

test("canUseComposer keeps composer interactive during active turns and disables dead sessions", () => {
  assert.equal(canUseComposer("idle"), true);
  assert.equal(canUseComposer("starting"), true);
  assert.equal(canUseComposer("running"), true);
  assert.equal(canUseComposer("waiting_permission"), true);
  assert.equal(canUseComposer("waiting_elicitation"), true);
  assert.equal(canUseComposer("error"), false);
  assert.equal(canUseComposer("closed"), false);

  assert.equal(isSessionBusy("running"), true);
  assert.equal(isSessionBusy("waiting_permission"), true);
  assert.equal(isSessionBusy("waiting_elicitation"), true);
  assert.equal(isSessionBusy("idle"), false);
  assert.equal(isSessionBusy("starting"), false);

  assert.equal(canSendPrompt("idle"), true);
  assert.equal(canSendPrompt("starting"), true);
  assert.equal(canSendPrompt("running"), false);
  assert.equal(canSendPrompt("waiting_permission"), false);
  assert.equal(canSendPrompt("waiting_elicitation"), false);
});

test("slash entry availability and prioritization distinguish in-session ops from prompt commands", () => {
  const entries = [
    { id: "acp:review", source: "acp" as const },
    { id: "cfg:mode", source: "config" as const },
    { id: "cfg:model", source: "config" as const },
    { id: "builtin:stop", source: "builtin" as const },
  ];

  // Idle: all enabled, order preserved
  for (const e of entries) {
    assert.equal(isSlashEntryEnabledForStatus(e, "idle"), true);
  }
  assert.deepEqual(
    prioritizeSlashEntriesForStatus(entries, "idle").map((e) => e.id),
    ["acp:review", "cfg:mode", "cfg:model", "builtin:stop"]
  );

  // Running / WaitingPermission / WaitingElicitation: config + builtin enabled and moved ahead of acp
  for (const busyStatus of ["running", "waiting_permission", "waiting_elicitation"] as TabStatus[]) {
    assert.equal(isSlashEntryEnabledForStatus(entries[0], busyStatus), false);
    assert.equal(isSlashEntryEnabledForStatus(entries[1], busyStatus), true);
    assert.equal(isSlashEntryEnabledForStatus(entries[2], busyStatus), true);
    assert.equal(isSlashEntryEnabledForStatus(entries[3], busyStatus), true);

    assert.deepEqual(
      prioritizeSlashEntriesForStatus(entries, busyStatus).map((e) => e.id),
      ["cfg:mode", "cfg:model", "builtin:stop", "acp:review"]
    );
  }

  // Starting: prompt & builtin enabled, config waits for initialization
  assert.equal(isSlashEntryEnabledForStatus(entries[0], "starting"), true);
  assert.equal(isSlashEntryEnabledForStatus(entries[1], "starting"), false);
  assert.equal(isSlashEntryEnabledForStatus(entries[3], "starting"), true);
});

test("isExecutableLocalSlashInput recognizes in-session commands while rejecting prompts and ACP commands", () => {
  const runningSession = {
    status: "running" as TabStatus,
    available_commands: [{ name: "review", description: "Review changes" }],
    config_options: SAMPLE_CONFIG_OPTIONS,
    session_modes: {
      current_mode_id: "default",
      available_modes: [
        { id: "default", name: "Default" },
        { id: "plan", name: "Plan" },
      ],
    },
  };

  assert.equal(isExecutableLocalSlashInput("/mode plan", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/mode", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/model claude-opus-4", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/effort high", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/stop", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/cancel", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/collab", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/collab edit", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/clear", runningSession), true);
  assert.equal(isExecutableLocalSlashInput("/help", runningSession), true);

  // Regular prompts & agent-advertised ACP slash commands are NOT executable locally
  assert.equal(isExecutableLocalSlashInput("hello agent", runningSession), false);
  assert.equal(isExecutableLocalSlashInput("/review", runningSession), false);
  assert.equal(isExecutableLocalSlashInput("/unknown", runningSession), false);
  assert.equal(isExecutableLocalSlashInput("/collab unexpected", runningSession), false);
  assert.equal(isExecutableLocalSlashInput("/mode plan\nextra line", runningSession), false);

  // Dead session rejects all
  assert.equal(
    isExecutableLocalSlashInput("/mode plan", { ...runningSession, status: "closed" }),
    false
  );
  assert.equal(
    isExecutableLocalSlashInput("/stop", { ...runningSession, status: "error" }),
    false
  );
});
