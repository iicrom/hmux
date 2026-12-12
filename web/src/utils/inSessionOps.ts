import type {
  AvailableCommand,
  SessionConfigOption,
  SessionModesSnapshot,
  TabStatus,
} from "../types/protocol";

export type SlashEntrySource = "acp" | "config" | "builtin";

export interface SessionSlashContext {
  status: TabStatus;
  available_commands?: AvailableCommand[];
  config_options?: SessionConfigOption[];
  session_modes?: SessionModesSnapshot | null;
}

export const BUSY_PROMPT_BLOCKED_MESSAGE =
  "当前会话正在执行中，普通消息需等待本轮完成或停止后发送；现在可直接使用上方配置栏，或输入 /mode、/model、/effort、/stop 等会话中命令。";

export const BUSY_ACP_COMMAND_BLOCKED_MESSAGE =
  "Agent 原生 /命令通过 ACP session/prompt 发送，需等待本轮完成或停止后执行；上方配置栏与 /mode、/model、/effort、/stop 等命令可立即在会话中执行。";

const ALWAYS_LOCAL_SLASH_COMMANDS = new Set([
  "help",
  "clear",
  "stop",
  "cancel",
  "new",
  "history",
  "split",
  "changes",
  "git",
  "logs",
  "agents",
  "close",
]);

function normalizeSlashCommandName(raw: string): string {
  return raw.trim().replace(/^\/+/, "");
}

function hasModelConfigOption(options?: SessionConfigOption[]): boolean {
  if (!options) return false;
  return options.some(
    (o) => o.type === "select" && (o.category === "model" || o.id === "model")
  );
}

function hasEffortConfigOption(options?: SessionConfigOption[]): boolean {
  if (!options) return false;
  return options.some(
    (o) =>
      o.type === "select" &&
      (o.category === "thought_level" ||
        o.id === "effort" ||
        o.id === "thought_level" ||
        o.id === "reasoning_effort")
  );
}

/**
 * Whether the session currently has an active ACP prompt turn in flight
 * (generating output, waiting for tool permission, or waiting for elicitation).
 */
export function isSessionBusy(status: TabStatus): boolean {
  return (
    status === "running" ||
    status === "waiting_permission" ||
    status === "waiting_elicitation"
  );
}

/**
 * Whether the session can accept a new ACP `session/prompt` turn.
 */
export function canSendPrompt(status: TabStatus): boolean {
  return status === "idle" || status === "starting";
}

/**
 * Whether ACP in-session configuration RPCs (`session/set_mode` and
 * `session/set_config_option`) can be invoked.
 *
 * Per the ACP specification, both `session/set_mode` and
 * `session/set_config_option` may be called at any point during an active
 * session — whether the agent is idle or actively generating a response.
 */
export function canMutateSessionConfig(status: TabStatus): boolean {
  return (
    status === "idle" ||
    status === "running" ||
    status === "waiting_permission" ||
    status === "waiting_elicitation"
  );
}

/**
 * Whether the bottom composer textarea and `/` trigger should remain editable.
 * Live sessions remain interactive during active turns so users can invoke
 * in-session ACP operations (`/mode`, `/model`, `/effort`, `/stop`, etc.) or
 * draft their next prompt while the agent works.
 */
export function canUseComposer(status: TabStatus): boolean {
  return (
    status === "idle" ||
    status === "starting" ||
    status === "running" ||
    status === "waiting_permission" ||
    status === "waiting_elicitation"
  );
}

export function getConfigMutationDisabledReason(
  status: TabStatus
): string | undefined {
  if (canMutateSessionConfig(status)) return undefined;
  if (status === "starting") {
    return "会话正在初始化中，完成后可切换配置";
  }
  if (status === "closed") {
    return "会话已关闭，无法切换配置";
  }
  if (status === "error") {
    return "会话已异常终止，无法切换配置";
  }
  return `当前状态 (${status}) 暂不可切换配置`;
}

/**
 * Whether a slash menu entry can be executed in the current session status.
 * - `acp`: sent via `session/prompt`, so requires idle/starting.
 * - `config`: sent via `session/set_mode` / `session/set_config_option`, allowed
 *   whenever the session is active (including mid-turn).
 * - `builtin`: local workbench actions & `session/cancel` (`/stop`), always
 *   allowed while the composer is usable.
 */
export function isSlashEntryEnabledForStatus(
  entry: { source: SlashEntrySource },
  status: TabStatus
): boolean {
  if (entry.source === "acp") {
    return canSendPrompt(status);
  }
  if (entry.source === "config") {
    return canMutateSessionConfig(status);
  }
  return canUseComposer(status);
}

/**
 * During an active turn, move executable in-session entries (`config` &
 * `builtin`) ahead of disabled ACP prompt commands so `/` immediately surfaces
 * commands the user can actually run right now.
 */
export function prioritizeSlashEntriesForStatus<
  T extends { source: SlashEntrySource },
>(entries: T[], status: TabStatus): T[] {
  if (!isSessionBusy(status) || entries.length <= 1) {
    return entries;
  }
  const enabled: T[] = [];
  const disabled: T[] = [];
  for (const entry of entries) {
    if (isSlashEntryEnabledForStatus(entry, status)) {
      enabled.push(entry);
    } else {
      disabled.push(entry);
    }
  }
  return disabled.length === 0 ? entries : [...enabled, ...disabled];
}

/**
 * Returns true if `rawText` will be handled locally (or via in-session ACP RPC
 * such as `session/set_mode`, `session/set_config_option`, `session/cancel`)
 * without dispatching a `session/prompt` request.
 */
export function isExecutableLocalSlashInput(
  rawText: string,
  session: SessionSlashContext
): boolean {
  if (!canUseComposer(session.status)) return false;

  const trimmed = rawText.trim();
  if (!trimmed.startsWith("/")) return false;
  if (trimmed.includes("\n")) return false;

  const afterSlash = trimmed.slice(1);
  if (!afterSlash) return false;
  const spaceIdx = afterSlash.search(/\s/);
  const cmdName = (
    spaceIdx === -1 ? afterSlash : afterSlash.slice(0, spaceIdx)
  ).toLowerCase();
  const argText = spaceIdx === -1 ? "" : afterSlash.slice(spaceIdx + 1).trim();

  const acpRegistered = (session.available_commands ?? []).some(
    (c) => normalizeSlashCommandName(c.name).toLowerCase() === cmdName
  );
  if (acpRegistered) {
    return false;
  }

  if (ALWAYS_LOCAL_SLASH_COMMANDS.has(cmdName)) {
    return true;
  }

  if (cmdName === "collab") {
    const lowerArg = argText.toLowerCase();
    return (
      !argText ||
      lowerArg === "edit" ||
      lowerArg === "config" ||
      lowerArg === "settings"
    );
  }

  if (cmdName === "mode") {
    return !argText || canMutateSessionConfig(session.status);
  }

  if (cmdName === "model") {
    return (
      hasModelConfigOption(session.config_options) &&
      (!argText || canMutateSessionConfig(session.status))
    );
  }

  if (cmdName === "effort") {
    return (
      hasEffortConfigOption(session.config_options) &&
      (!argText || canMutateSessionConfig(session.status))
    );
  }

  return false;
}
