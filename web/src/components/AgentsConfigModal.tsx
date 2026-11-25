import React, { useEffect, useMemo, useState } from "react";
import { useHub } from "../store/hubStore";
import type { AgentInfo } from "../types/protocol";
import {
  IconCheck,
  IconCpu,
  IconGauge,
  IconPlus,
  IconSliders,
  IconTrash,
  IconX,
} from "./Icons";

interface EnvRow {
  key: string;
  value: string;
}

const CONTEXT_WINDOW_PRESETS = [
  { label: "128K", value: 128_000 },
  { label: "200K", value: 200_000 },
  { label: "256K", value: 256_000 },
  { label: "1M", value: 1_000_000 },
];

export function formatContextSize(tokens: number): string {
  if (tokens >= 1_000_000) {
    const m = tokens / 1_000_000;
    return `${Number.isInteger(m) ? m : m.toFixed(1)}M`;
  }
  if (tokens >= 1_000) {
    const k = tokens / 1_000;
    return `${Number.isInteger(k) ? k : k.toFixed(1)}K`;
  }
  return String(tokens);
}

function splitArgs(raw: string): string[] {
  const result: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw[i];
    if (quote) {
      if (ch === quote) {
        quote = null;
      } else {
        current += ch;
      }
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (/\s/.test(ch)) {
      if (current.length > 0) {
        result.push(current);
        current = "";
      }
    } else {
      current += ch;
    }
  }
  if (current.length > 0) {
    result.push(current);
  }
  return result;
}

function joinArgs(args?: string[]): string {
  if (!args || args.length === 0) return "";
  return args
    .map((a) => (/\s/.test(a) ? `"${a}"` : a))
    .join(" ");
}

function slugifyAgentId(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 32);
}

export const AgentsConfigModal: React.FC = () => {
  const {
    state,
    setAgentsModalOpen,
    setNewModalOpen,
    addAgent,
    updateAgent,
    deleteAgent,
  } = useHub();

  // "new" means creating a brand new agent; otherwise holds the selected agent id
  const [mode, setMode] = useState<"new" | string>("new");
  const [id, setId] = useState("");
  const [idTouched, setIdTouched] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [command, setCommand] = useState("");
  const [argsText, setArgsText] = useState("");
  const [contextWindowText, setContextWindowText] = useState("200000");
  const [envRows, setEnvRows] = useState<EnvRow[]>([]);

  const [saving, setSaving] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const loadAgentIntoForm = (agent: AgentInfo) => {
    setMode(agent.id);
    setId(agent.id);
    setIdTouched(true);
    setName(agent.name);
    setDescription(agent.description ?? "");
    setCommand(agent.command);
    setArgsText(joinArgs(agent.args));
    setContextWindowText(
      agent.context_window && agent.context_window > 0
        ? String(agent.context_window)
        : ""
    );
    const entries = Object.entries(agent.env ?? {}).map(([key, value]) => ({
      key,
      value,
    }));
    setEnvRows(entries);
    setConfirmDelete(false);
    setError(null);
    setNotice(null);
  };

  const resetToNewForm = () => {
    setMode("new");
    setId("");
    setIdTouched(false);
    setName("");
    setDescription("");
    setCommand("");
    setArgsText("");
    setContextWindowText("200000");
    setEnvRows([]);
    setConfirmDelete(false);
    setError(null);
    setNotice(null);
  };

  useEffect(() => {
    if (!state.agentsModalOpen) return;
    if (state.agents.length > 0) {
      const targetAgent =
        (state.agentsModalInitialAgentId
          ? state.agents.find((a) => a.id === state.agentsModalInitialAgentId)
          : undefined) ?? state.agents[0];
      loadAgentIntoForm(targetAgent);
    } else {
      resetToNewForm();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state.agentsModalOpen, state.agentsModalInitialAgentId]);

  useEffect(() => {
    if (!state.agentsModalOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setAgentsModalOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [state.agentsModalOpen, setAgentsModalOpen]);

  const selectedAgent = useMemo(
    () => (mode === "new" ? null : state.agents.find((a) => a.id === mode) ?? null),
    [mode, state.agents]
  );

  if (!state.agentsModalOpen) return null;

  const isCreating = mode === "new";

  const handleNameChange = (val: string) => {
    setName(val);
    if (isCreating && !idTouched) {
      setId(slugifyAgentId(val));
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);

    const trimmedId = id.trim();
    const trimmedName = name.trim();
    const trimmedCommand = command.trim();

    if (!trimmedId) {
      setError("请输入 Agent ID（仅支持英文字母、数字、- 和 _）");
      return;
    }
    if (!/^[a-zA-Z0-9_-]+$/.test(trimmedId)) {
      setError("Agent ID 仅支持英文字母、数字、短横线 (-) 和下划线 (_)");
      return;
    }
    if (!trimmedName) {
      setError("请输入显示名称");
      return;
    }
    if (!trimmedCommand) {
      setError("请输入可执行命令或绝对路径");
      return;
    }

    let parsedContextWindow: number | null = null;
    const cwTrimmed = contextWindowText.trim();
    if (cwTrimmed.length > 0) {
      const n = Number(cwTrimmed);
      if (!Number.isFinite(n) || n <= 0 || !Number.isInteger(n)) {
        setError("Context Window 必须为正整数（Token 数量）或留空");
        return;
      }
      parsedContextWindow = n;
    }

    const envObj: Record<string, string> = {};
    for (const row of envRows) {
      const k = row.key.trim();
      if (k) {
        envObj[k] = row.value;
      }
    }

    const payload = {
      id: trimmedId,
      name: trimmedName,
      description: description.trim(),
      command: trimmedCommand,
      args: splitArgs(argsText),
      env: envObj,
      context_window: parsedContextWindow,
    };

    setSaving(true);
    try {
      if (isCreating) {
        const created = await addAgent(payload);
        loadAgentIntoForm(created);
        setNotice(`已添加 Agent「${created.name}」并持久化到 agents.json`);
      } else {
        const updated = await updateAgent(mode, payload);
        loadAgentIntoForm(updated);
        setNotice(`已保存「${updated.name}」配置并同步到 agents.json`);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (isCreating) return;
    setError(null);
    setNotice(null);
    setSaving(true);
    try {
      const deletedId = mode;
      await deleteAgent(deletedId);
      const remaining = state.agents.filter((a) => a.id !== deletedId);
      if (remaining.length > 0) {
        loadAgentIntoForm(remaining[0]);
      } else {
        resetToNewForm();
      }
      setNotice(`已删除 Agent「${deletedId}」`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
      setConfirmDelete(false);
    }
  };

  return (
    <div
      onClick={() => setAgentsModalOpen(false)}
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--bg-backdrop)] p-4 backdrop-blur-xs"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="hmux-float flex max-h-[88vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border"
      >
        {/* Modal Header */}
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <span className="flex h-8 w-8 items-center justify-center rounded-xl bg-indigo-500/15 text-indigo-500">
              <IconSliders size={16} />
            </span>
            <div>
              <h2 className="text-sm font-bold text-[var(--text-primary)]">
                Agents 配置管理
              </h2>
              <p className="text-[11px] text-[var(--text-muted)]">
                新增、编辑或移除本地 ACP 编程 Agent，配置将实时写入{" "}
                <code className="font-mono">~/.agent-hub/agents.json</code>
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setAgentsModalOpen(false)}
            className="rounded-lg p-1.5 text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
          >
            <IconX size={16} />
          </button>
        </div>

        {/* Body: Left Agent List + Right Form */}
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden md:flex-row">
          {/* Left Master List */}
          <div className="flex w-full shrink-0 flex-col border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] md:w-72 md:border-r md:border-b-0">
            <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-3.5 py-2.5">
              <span className="text-xs font-semibold text-[var(--text-secondary)]">
                已注册 ({state.agents.length})
              </span>
              <button
                type="button"
                onClick={resetToNewForm}
                className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium transition-colors ${
                  isCreating
                    ? "bg-indigo-600 text-white shadow-xs"
                    : "bg-indigo-500/15 text-indigo-600 hover:bg-indigo-500/25 dark:text-indigo-300"
                }`}
              >
                <IconPlus size={13} />
                <span>添加 Agent</span>
              </button>
            </div>

            <div className="max-h-48 flex-1 space-y-1.5 overflow-y-auto p-2.5 md:max-h-none">
              {state.agents.length === 0 ? (
                <div className="rounded-xl border border-dashed border-[var(--border-default)] p-4 text-center text-xs text-[var(--text-muted)]">
                  暂无已配置的 Agent，点击上方「添加 Agent」新建
                </div>
              ) : (
                state.agents.map((a) => {
                  const active = mode === a.id;
                  const installed = a.installed !== false;
                  return (
                    <button
                      key={a.id}
                      type="button"
                      onClick={() => loadAgentIntoForm(a)}
                      className={`w-full rounded-xl border p-2.5 text-left transition-all ${
                        active
                          ? "border-indigo-500 bg-[var(--bg-active)] ring-1 ring-indigo-500/40"
                          : "border-[var(--border-default)] bg-[var(--bg-panel)] hover:border-[var(--border-strong)]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-1.5">
                        <span className="truncate text-xs font-bold text-[var(--text-primary)]">
                          {a.name}
                        </span>
                        <span
                          className={`shrink-0 rounded px-1.5 py-0.2 text-[10px] font-medium ${
                            installed
                              ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                              : "bg-amber-500/15 text-amber-600 dark:text-amber-300"
                          }`}
                        >
                          {installed ? "已就绪" : "未安装"}
                        </span>
                      </div>
                      <div className="mt-1 flex flex-wrap items-center gap-1.5">
                        <span className="rounded bg-[var(--bg-surface)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
                          {a.id}
                        </span>
                        {a.context_window && a.context_window > 0 && (
                          <span className="inline-flex items-center gap-0.5 rounded bg-indigo-500/10 px-1.5 py-0.2 font-mono text-[10px] text-indigo-600 dark:text-indigo-300">
                            <IconGauge size={10} />
                            <span>{formatContextSize(a.context_window)}</span>
                          </span>
                        )}
                      </div>
                      <div className="mt-1 truncate font-mono text-[10px] text-[var(--text-muted)]">
                        {a.command} {joinArgs(a.args)}
                      </div>
                    </button>
                  );
                })
              )}
            </div>
          </div>

          {/* Right Form Editor */}
          <form
            onSubmit={(e) => void handleSubmit(e)}
            className="flex min-h-0 flex-1 flex-col overflow-y-auto p-5"
          >
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <IconCpu size={15} className="text-indigo-500" />
                <h3 className="text-sm font-bold text-[var(--text-primary)]">
                  {isCreating ? "添加新的 ACP Agent" : `编辑 Agent: ${selectedAgent?.name ?? mode}`}
                </h3>
              </div>

              {!isCreating && selectedAgent && (
                <div className="flex items-center gap-1.5 text-[11px]">
                  {selectedAgent.installed !== false ? (
                    <span className="inline-flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 font-medium text-emerald-600 dark:text-emerald-300">
                      <IconCheck size={11} />
                      <span>已找到: {selectedAgent.resolved_path ?? selectedAgent.command}</span>
                    </span>
                  ) : (
                    <span className="rounded-full border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 font-medium text-amber-600 dark:text-amber-300">
                      未在 PATH 中找到命令: {selectedAgent.command}
                    </span>
                  )}
                </div>
              )}
            </div>

            <div className="space-y-3.5 text-xs">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                    显示名称 *
                  </label>
                  <input
                    type="text"
                    value={name}
                    onChange={(e) => handleNameChange(e.target.value)}
                    placeholder="例如: OpenCode / Gemini CLI"
                    className="hmux-input w-full rounded-xl border px-3 py-2 text-xs"
                  />
                </div>

                <div>
                  <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                    Agent ID *{" "}
                    <span className="font-normal text-[var(--text-muted)]">
                      ({isCreating ? "唯一标识" : "不可修改"})
                    </span>
                  </label>
                  <input
                    type="text"
                    value={id}
                    disabled={!isCreating}
                    onChange={(e) => {
                      setIdTouched(true);
                      setId(e.target.value);
                    }}
                    placeholder="例如: opencode"
                    className="hmux-input w-full rounded-xl border px-3 py-2 font-mono text-xs disabled:opacity-60"
                  />
                </div>
              </div>

              <div>
                <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                  描述说明
                </label>
                <input
                  type="text"
                  value={description}
                  onChange={(e) => setDescription(e.target.value)}
                  placeholder="简要描述该 Agent 的擅长领域，也会展示在协作 subagent 列表"
                  className="hmux-input w-full rounded-xl border px-3 py-2 text-xs"
                />
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                <div className="sm:col-span-2">
                  <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                    可执行命令 / 绝对路径 *
                  </label>
                  <input
                    type="text"
                    value={command}
                    onChange={(e) => setCommand(e.target.value)}
                    placeholder="例如: opencode 或 /usr/local/bin/claude-agent-acp"
                    className="hmux-input w-full rounded-xl border px-3 py-2 font-mono text-xs"
                  />
                </div>

                <div>
                  <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                    启动参数 (Args)
                  </label>
                  <input
                    type="text"
                    value={argsText}
                    onChange={(e) => setArgsText(e.target.value)}
                    placeholder="例如: acp --stdio"
                    className="hmux-input w-full rounded-xl border px-3 py-2 font-mono text-xs"
                  />
                </div>
              </div>

              {/* Context Window Configuration */}
              <div>
                <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
                  <label className="flex items-center gap-1.5 font-semibold text-[var(--text-secondary)]">
                    <IconGauge size={13} className="text-indigo-500" />
                    <span>Context Window 大小 (Tokens)</span>
                  </label>
                  <div className="flex flex-wrap items-center gap-1">
                    {CONTEXT_WINDOW_PRESETS.map((preset) => (
                      <button
                        key={preset.value}
                        type="button"
                        onClick={() => setContextWindowText(String(preset.value))}
                        className={`rounded-md border px-2 py-0.5 font-mono text-[10px] transition-colors ${
                          contextWindowText === String(preset.value)
                            ? "border-indigo-500 bg-indigo-500/15 font-semibold text-indigo-600 dark:text-indigo-300"
                            : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        {preset.label}
                      </button>
                    ))}
                    <button
                      type="button"
                      onClick={() => setContextWindowText("")}
                      className="rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[10px] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                    >
                      自动
                    </button>
                  </div>
                </div>
                <input
                  type="number"
                  min={1000}
                  step={1000}
                  value={contextWindowText}
                  onChange={(e) => setContextWindowText(e.target.value)}
                  placeholder="留空则优先采用 ACP 协议实时返回的 Context Window"
                  className="hmux-input w-full rounded-xl border px-3 py-2 font-mono text-xs"
                />
                <p className="mt-1 text-[11px] text-[var(--text-muted)]">
                  会话中将结合此上限与 ACP <code className="font-mono">usage_update</code>{" "}
                  实时展示上下文占用进度条。
                </p>
              </div>

              {/* Environment Variables */}
              <div>
                <div className="mb-1.5 flex items-center justify-between">
                  <label className="font-semibold text-[var(--text-secondary)]">
                    环境变量 (Env)
                  </label>
                  <button
                    type="button"
                    onClick={() => setEnvRows((rows) => [...rows, { key: "", value: "" }])}
                    className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                  >
                    <IconPlus size={11} />
                    <span>添加变量</span>
                  </button>
                </div>

                {envRows.length === 0 ? (
                  <div className="rounded-xl border border-dashed border-[var(--border-subtle)] px-3 py-2 text-[11px] text-[var(--text-muted)]">
                    未配置额外环境变量（系统代理与 Loopback MCP 变量会自动注入）
                  </div>
                ) : (
                  <div className="space-y-1.5">
                    {envRows.map((row, idx) => (
                      <div key={idx} className="flex items-center gap-2">
                        <input
                          type="text"
                          value={row.key}
                          onChange={(e) => {
                            const val = e.target.value;
                            setEnvRows((prev) =>
                              prev.map((r, i) => (i === idx ? { ...r, key: val } : r))
                            );
                          }}
                          placeholder="KEY"
                          className="hmux-input w-2/5 rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                        />
                        <span className="text-[var(--text-muted)]">=</span>
                        <input
                          type="text"
                          value={row.value}
                          onChange={(e) => {
                            const val = e.target.value;
                            setEnvRows((prev) =>
                              prev.map((r, i) => (i === idx ? { ...r, value: val } : r))
                            );
                          }}
                          placeholder="VALUE"
                          className="hmux-input flex-1 rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                        />
                        <button
                          type="button"
                          onClick={() =>
                            setEnvRows((prev) => prev.filter((_, i) => i !== idx))
                          }
                          className="rounded-lg p-1.5 text-[var(--text-muted)] hover:bg-rose-500/10 hover:text-rose-500"
                          title="删除此环境变量"
                        >
                          <IconTrash size={13} />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {error && (
                <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
                  {error}
                </div>
              )}

              {notice && (
                <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/40 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-600 dark:text-emerald-300">
                  <span>{notice}</span>
                  <button
                    type="button"
                    onClick={() => {
                      const targetAgentId = mode !== "new" ? mode : undefined;
                      setAgentsModalOpen(false);
                      setNewModalOpen(true, "primary", targetAgentId);
                    }}
                    className="shrink-0 rounded-lg bg-emerald-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-emerald-500"
                  >
                    立即启动会话
                  </button>
                </div>
              )}
            </div>

            {/* Footer Actions */}
            <div className="mt-5 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-4">
              <div>
                {!isCreating && (
                  confirmDelete ? (
                    <div className="flex items-center gap-2">
                      <span className="text-xs font-medium text-rose-500">
                        确认移除 {mode}？
                      </span>
                      <button
                        type="button"
                        disabled={saving}
                        onClick={() => void handleDelete()}
                        className="rounded-lg bg-rose-600 px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
                      >
                        确认删除
                      </button>
                      <button
                        type="button"
                        onClick={() => setConfirmDelete(false)}
                        className="rounded-lg border border-[var(--border-default)] px-2.5 py-1.5 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
                      >
                        取消
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setConfirmDelete(true)}
                      className="inline-flex items-center gap-1 rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-500 hover:bg-rose-500/20"
                    >
                      <IconTrash size={13} />
                      <span>删除此 Agent</span>
                    </button>
                  )
                )}
              </div>

              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setAgentsModalOpen(false)}
                  className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-3.5 py-2 text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                >
                  关闭
                </button>
                <button
                  type="submit"
                  disabled={saving}
                  className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-xs hover:bg-indigo-500 disabled:opacity-50"
                >
                  {saving ? "保存中..." : isCreating ? "添加 Agent" : "保存修改"}
                </button>
              </div>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
};
