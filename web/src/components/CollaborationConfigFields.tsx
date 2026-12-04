import React, { useState } from "react";
import type {
  AgentInfo,
  CollaborationConfig,
  SubAgentModelConfig,
} from "../types/protocol";
import { parseModelList } from "../utils/agentFormat";
import { IconShieldAlert } from "./Icons";

export function initAllowedModelInputs(
  agentModels?: Record<string, SubAgentModelConfig> | null
): Record<string, string> {
  const inputs: Record<string, string> = {};
  if (!agentModels) return inputs;
  for (const [id, policy] of Object.entries(agentModels)) {
    inputs[id] = (policy.allowedModels ?? []).join(", ");
  }
  return inputs;
}

export function buildCleanCollaborationConfig(
  draft: CollaborationConfig
): CollaborationConfig {
  const cleanModels: Record<string, SubAgentModelConfig> = {};
  for (const [id, policy] of Object.entries(draft.agentModels ?? {})) {
    const def = policy.defaultModel?.trim() || null;
    const wl = (policy.allowedModels ?? []).map((x) => x.trim()).filter(Boolean);
    if (def || wl.length > 0) {
      cleanModels[id] = {
        ...(def ? { defaultModel: def } : {}),
        ...(wl.length > 0 ? { allowedModels: wl } : {}),
      };
    }
  }
  return {
    enabled: Boolean(draft.enabled),
    allowedSubAgents: draft.allowedSubAgents ?? null,
    maxDepth: Math.max(1, Math.min(3, Math.trunc(draft.maxDepth || 1))),
    maxFanOut: Math.max(1, Math.min(16, Math.trunc(draft.maxFanOut || 3))),
    maxIdleSubSessions: Math.max(
      1,
      Math.min(32, Math.trunc(draft.maxIdleSubSessions ?? 6))
    ),
    subAgentMode:
      draft.subAgentMode === "read-write" ? "read-write" : "read-only",
    ...(draft.agentSessionModes &&
    Object.keys(draft.agentSessionModes).length > 0
      ? { agentSessionModes: draft.agentSessionModes }
      : {}),
    ...(Object.keys(cleanModels).length > 0 ? { agentModels: cleanModels } : {}),
  };
}

interface CollaborationConfigFieldsProps {
  value: CollaborationConfig;
  onChange: (next: CollaborationConfig) => void;
  agents: AgentInfo[];
  allowedModelInputs: Record<string, string>;
  onAllowedModelInputChange: (agentId: string, raw: string) => void;
  enableLabel?: string;
  enableDisabled?: boolean;
  disabledReason?: string | null;
  maxDepthNote?: string | null;
}

export const CollaborationConfigFields: React.FC<
  CollaborationConfigFieldsProps
> = ({
  value,
  onChange,
  agents,
  allowedModelInputs,
  onAllowedModelInputChange,
  enableLabel = "启用 Sub-Agent MCP 协作工具",
  enableDisabled = false,
  disabledReason = null,
  maxDepthNote = null,
}) => {
  const [modelsExpanded, setModelsExpanded] = useState(
    () => Object.keys(value.agentModels ?? {}).length > 0
  );

  const subAgentMode =
    value.subAgentMode === "read-write" ? "read-write" : "read-only";
  const allowedSubAgents = value.allowedSubAgents ?? null;
  const agentModels = value.agentModels ?? {};
  const eligibleAgents = agents.filter((a) => a.allow_as_sub_agent !== false);
  const blockedAgents = agents.filter((a) => a.allow_as_sub_agent === false);

  return (
    <div className="space-y-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <label
          className={`inline-flex items-center gap-2 ${
            enableDisabled ? "cursor-not-allowed opacity-70" : "cursor-pointer"
          }`}
        >
          <input
            type="checkbox"
            disabled={enableDisabled}
            checked={Boolean(value.enabled)}
            onChange={(e) => onChange({ ...value, enabled: e.target.checked })}
            className="h-3.5 w-3.5 rounded accent-indigo-600"
          />
          <span className="font-medium text-[var(--text-primary)]">
            {enableLabel}
          </span>
        </label>

        <div className="flex items-center gap-1.5">
          {(["read-only", "read-write"] as const).map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => onChange({ ...value, subAgentMode: m })}
              className={`rounded-md border px-2 py-0.5 font-mono text-[11px] ${
                subAgentMode === m
                  ? "border-indigo-500 bg-indigo-600 text-white"
                  : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)]"
              }`}
            >
              {m}
            </button>
          ))}
        </div>
      </div>

      {disabledReason && (
        <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-700 dark:text-amber-200">
          {disabledReason}
        </div>
      )}

      <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
            最大深度 maxDepth (1-3)
          </span>
          <input
            type="number"
            min={1}
            max={3}
            value={value.maxDepth}
            onChange={(e) => {
              const v = Number(e.target.value);
              if (Number.isFinite(v)) {
                onChange({
                  ...value,
                  maxDepth: Math.max(1, Math.min(3, Math.trunc(v))),
                });
              }
            }}
            className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
          />
        </label>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
            活跃并发上限 maxFanOut
          </span>
          <input
            type="number"
            min={1}
            max={16}
            value={value.maxFanOut}
            onChange={(e) => {
              const v = Number(e.target.value);
              if (Number.isFinite(v)) {
                onChange({
                  ...value,
                  maxFanOut: Math.max(1, Math.min(16, Math.trunc(v))),
                });
              }
            }}
            className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
          />
        </label>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
            空闲驻留上限 maxIdle
          </span>
          <input
            type="number"
            min={1}
            max={32}
            value={value.maxIdleSubSessions ?? 6}
            onChange={(e) => {
              const v = Number(e.target.value);
              if (Number.isFinite(v)) {
                onChange({
                  ...value,
                  maxIdleSubSessions: Math.max(1, Math.min(32, Math.trunc(v))),
                });
              }
            }}
            className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
          />
        </label>
      </div>

      {maxDepthNote && (
        <div className="text-[11px] text-[var(--text-muted)]">{maxDepthNote}</div>
      )}

      <div>
        <div className="mb-1.5 flex items-center justify-between text-[11px] font-medium text-[var(--text-secondary)]">
          <span>
            允许作为 Sub-Agent 的 Agent 白名单（未固定则允许全部合规 Agent）
          </span>
          {allowedSubAgents !== null && (
            <button
              type="button"
              onClick={() => onChange({ ...value, allowedSubAgents: null })}
              className="text-indigo-600 hover:underline dark:text-indigo-300"
            >
              重置为全部合规
            </button>
          )}
        </div>
        <div className="flex flex-wrap gap-1.5">
          {eligibleAgents.map((a) => {
            const selected =
              allowedSubAgents === null || allowedSubAgents.includes(a.id);
            return (
              <button
                key={a.id}
                type="button"
                onClick={() => {
                  const eligibleIds = eligibleAgents.map((x) => x.id);
                  const base = allowedSubAgents ?? eligibleIds;
                  const next = base.includes(a.id)
                    ? base.filter((id) => id !== a.id)
                    : [...base, a.id];
                  onChange({ ...value, allowedSubAgents: next });
                }}
                className={`rounded-md border px-2.5 py-1 font-mono text-[11px] transition-colors ${
                  selected
                    ? "border-indigo-500/60 bg-indigo-500/15 font-medium text-indigo-700 dark:text-indigo-200"
                    : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-muted)] opacity-85 line-through hover:text-[var(--text-primary)]"
                }`}
              >
                {a.id}
              </button>
            );
          })}
        </div>
        {blockedAgents.length > 0 && (
          <div className="mt-1.5 flex items-center gap-1 text-[11px] text-amber-700 dark:text-amber-300">
            <IconShieldAlert size={12} />
            <span>
              已自动排除禁止作为子代理的 Agent (
              {blockedAgents.map((a) => a.id).join(", ")})
            </span>
          </div>
        )}
      </div>

      <div className="border-t border-[var(--border-subtle)] pt-2.5">
        <div className="flex items-center justify-between text-[11px]">
          <span className="font-medium text-[var(--text-secondary)]">
            Sub-Agent 模型策略覆盖 (agentModels，与全局模型配置取交集)
          </span>
          <button
            type="button"
            onClick={() => setModelsExpanded((v) => !v)}
            className="font-medium text-indigo-600 hover:underline dark:text-indigo-300"
          >
            {modelsExpanded
              ? "收起"
              : `展开 (${Object.keys(agentModels).length} 项覆盖)`}
          </button>
        </div>
        {modelsExpanded && (
          <div className="mt-2 space-y-2">
            {eligibleAgents
              .filter(
                (a) =>
                  allowedSubAgents === null || allowedSubAgents.includes(a.id)
              )
              .map((a) => {
                const entry = agentModels[a.id] ?? {};
                const allowedText =
                  allowedModelInputs[a.id] ??
                  (entry.allowedModels ?? []).join(", ");
                return (
                  <div
                    key={a.id}
                    className="grid grid-cols-1 gap-1.5 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-2 sm:grid-cols-5"
                  >
                    <div className="flex items-center font-mono text-[11px] font-semibold text-[var(--text-primary)]">
                      {a.id}
                    </div>
                    <input
                      type="text"
                      value={entry.defaultModel ?? ""}
                      onChange={(e) => {
                        const val = e.target.value;
                        onChange({
                          ...value,
                          agentModels: {
                            ...agentModels,
                            [a.id]: {
                              ...agentModels[a.id],
                              defaultModel: val || null,
                            },
                          },
                        });
                      }}
                      placeholder={
                        a.sub_agent_models?.defaultModel
                          ? `全局默认: ${a.sub_agent_models.defaultModel}`
                          : "默认模型 (可选)"
                      }
                      className="hmux-input rounded-md border px-2 py-1 font-mono text-[11px] sm:col-span-2"
                    />
                    <input
                      type="text"
                      value={allowedText}
                      onChange={(e) => {
                        const raw = e.target.value;
                        const parsed = parseModelList(raw);
                        onAllowedModelInputChange(a.id, raw);
                        onChange({
                          ...value,
                          agentModels: {
                            ...agentModels,
                            [a.id]: {
                              ...agentModels[a.id],
                              allowedModels:
                                parsed.length > 0 ? parsed : null,
                            },
                          },
                        });
                      }}
                      placeholder={
                        a.sub_agent_models?.allowedModels?.length
                          ? `全局白名单: ${a.sub_agent_models.allowedModels.join(", ")}`
                          : "白名单 (逗号分隔，留空继承)"
                      }
                      className="hmux-input rounded-md border px-2 py-1 font-mono text-[11px] sm:col-span-2"
                    />
                  </div>
                );
              })}
          </div>
        )}
      </div>
    </div>
  );
};
