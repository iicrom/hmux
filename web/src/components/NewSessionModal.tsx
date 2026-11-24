import React, { useEffect, useState } from "react";
import { useHub } from "../store/hubStore";
import type { ProjectCheckResponse } from "../types/protocol";
import {
  IconCheck,
  IconColumns,
  IconCpu,
  IconFolder,
  IconNetwork,
  IconX,
} from "./Icons";

export const NewSessionModal: React.FC = () => {
  const {
    state,
    setNewModalOpen,
    createSession,
    refreshRunningAgents,
    attachRunningAgent,
    selectTab,
    removeRecentCwd,
  } = useHub();

  const [agentId, setAgentId] = useState("");
  const [cwd, setCwd] = useState("");
  const [projectCheck, setProjectCheck] = useState<ProjectCheckResponse | null>(null);
  const [checking, setChecking] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [attachingPid, setAttachingPid] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (state.agents.length > 0 && !agentId) {
      const preferred =
        state.agents.find((a) => a.installed !== false) ?? state.agents[0];
      setAgentId(preferred.id);
    }
  }, [state.agents, agentId]);

  useEffect(() => {
    if (state.newModalOpen) {
      void refreshRunningAgents();
      if (!cwd && state.recentCwds.length > 0) {
        setCwd(state.recentCwds[0]);
      }
    }
  }, [state.newModalOpen, cwd, state.recentCwds, refreshRunningAgents]);

  useEffect(() => {
    if (!state.newModalOpen) return;
    const trimmed = cwd.trim();
    if (!trimmed) {
      setProjectCheck(null);
      return;
    }
    const timer = setTimeout(async () => {
      setChecking(true);
      try {
        const res = await fetch(`/api/projects/check?cwd=${encodeURIComponent(trimmed)}`);
        if (res.ok) {
          const data = (await res.json()) as ProjectCheckResponse;
          setProjectCheck(data);
        }
      } catch {
        // ignore transient errors
      } finally {
        setChecking(false);
      }
    }, 200);
    return () => clearTimeout(timer);
  }, [cwd, state.newModalOpen]);

  if (!state.newModalOpen) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!agentId) {
      setError("请选择一个要启动的 ACP Agent");
      return;
    }
    if (!cwd.trim()) {
      setError("请输入项目工作目录的本机绝对路径");
      return;
    }
    setSubmitting(true);
    try {
      await createSession(agentId, cwd.trim(), state.newModalTargetPane);
      setNewModalOpen(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      onClick={() => setNewModalOpen(false)}
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--bg-backdrop)] p-4 backdrop-blur-xs"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="hmux-float w-full max-w-xl rounded-2xl border p-5"
      >
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] pb-3">
          <div className="flex items-center gap-2">
            <span className="flex h-7 w-7 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-500">
              {state.newModalTargetPane === "secondary" ? (
                <IconColumns size={16} />
              ) : (
                <IconCpu size={16} />
              )}
            </span>
            <div>
              <h2 className="text-sm font-bold text-[var(--text-primary)]">
                新建本地 ACP Agent 会话
                {state.newModalTargetPane === "secondary" && " (在右侧副屏打开)"}
              </h2>
              <p className="text-[11px] text-[var(--text-muted)]">
                自动检测目标项目的 `.agents/hub.json` 协作配置并按需注入 Loopback MCP
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={() => setNewModalOpen(false)}
            className="rounded-lg p-1.5 text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
          >
            <IconX size={16} />
          </button>
        </div>

        <form onSubmit={(e) => void handleSubmit(e)} className="mt-4 space-y-4">
          {/* Discovered Running System ACP Agents Section */}
          <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/[0.06] p-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-1.5 text-xs font-semibold text-emerald-600 dark:text-emerald-300">
                <span className="relative flex h-2 w-2">
                  <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-emerald-400 opacity-75" />
                  <span className="relative inline-flex h-2 w-2 rounded-full bg-emerald-500" />
                </span>
                <span>
                  发现系统中正在运行的 ACP Agent ({state.runningAgents.length})
                </span>
              </div>
              <button
                type="button"
                onClick={() => void refreshRunningAgents()}
                disabled={state.discoveringAgents}
                className="rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-50"
              >
                {state.discoveringAgents ? "扫描中..." : "刷新扫描"}
              </button>
            </div>

            {state.runningAgents.length === 0 ? (
              <p className="mt-1.5 text-[11px] text-[var(--text-muted)]">
                当前未在系统中检测到外部运行的 ACP / 编程 Agent 进程，可在下方直接启动新会话。
              </p>
            ) : (
              <div className="mt-2 max-h-36 space-y-1.5 overflow-y-auto">
                {state.runningAgents.map((ra) => {
                  const isAttached = Boolean(
                    ra.attached_tab_id && state.sessions[ra.attached_tab_id]
                  );
                  return (
                    <div
                      key={ra.pid}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-2 text-xs"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="font-bold text-[var(--text-primary)]">
                            {ra.agent_name}
                          </span>
                          <span className="rounded bg-emerald-500/15 px-1.5 py-0.2 font-mono text-[10px] font-semibold text-emerald-600 dark:text-emerald-300">
                            PID {ra.pid}
                          </span>
                          <span className="font-mono text-[10px] text-[var(--text-muted)]">
                            运行 {ra.elapsed}
                          </span>
                          {ra.listening_ports.length > 0 && (
                            <span className="rounded bg-[var(--bg-surface)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
                              :{ra.listening_ports.join(", :")}
                            </span>
                          )}
                        </div>
                        {ra.title && (
                          <div className="mt-0.5 truncate text-[11px] font-medium text-indigo-500">
                            会话: {ra.title}
                          </div>
                        )}
                        <div
                          className="mt-0.5 truncate font-mono text-[11px] text-[var(--text-muted)]"
                          title={ra.cwd}
                        >
                          {ra.cwd}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            setAgentId(ra.agent_id);
                            setCwd(ra.cwd);
                          }}
                          className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-1 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
                          title="使用此运行中 Agent 的类型与工作目录新建会话"
                        >
                          填入目录
                        </button>
                        <button
                          type="button"
                          disabled={attachingPid === ra.pid}
                          onClick={async () => {
                            if (isAttached && ra.attached_tab_id) {
                              selectTab(ra.attached_tab_id, state.newModalTargetPane);
                              setNewModalOpen(false);
                              return;
                            }
                            setError(null);
                            setAttachingPid(ra.pid);
                            try {
                              await attachRunningAgent(ra, state.newModalTargetPane);
                              setNewModalOpen(false);
                            } catch (err) {
                              setError(err instanceof Error ? err.message : String(err));
                            } finally {
                              setAttachingPid(null);
                            }
                          }}
                          className="rounded-lg bg-emerald-600 px-2.5 py-1 text-[11px] font-semibold text-white shadow-xs hover:bg-emerald-500 disabled:opacity-50"
                        >
                          {attachingPid === ra.pid
                            ? "接入中..."
                            : isAttached
                              ? "已接入 · 跳转"
                              : "一键接入会话"}
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* Visual Agent Card Selector */}
          <div>
            <label className="mb-1.5 block text-xs font-semibold text-[var(--text-secondary)]">
              1. 选择编程 Agent
            </label>
            <div className="grid max-h-48 grid-cols-1 gap-2 overflow-y-auto sm:grid-cols-2">
              {state.agents.map((a) => {
                const selected = a.id === agentId;
                const installed = a.installed !== false;
                return (
                  <button
                    key={a.id}
                    type="button"
                    onClick={() => setAgentId(a.id)}
                    className={`flex flex-col justify-between rounded-xl border p-3 text-left transition-all ${
                      selected
                        ? "border-indigo-500 bg-indigo-500/10 ring-1 ring-indigo-500/40"
                        : "border-[var(--border-default)] bg-[var(--bg-surface)] hover:border-[var(--border-strong)]"
                    }`}
                  >
                    <div>
                      <div className="flex items-center justify-between gap-1">
                        <span className="text-xs font-bold text-[var(--text-primary)]">
                          {a.name}
                        </span>
                        <div className="flex items-center gap-1">
                          <span
                            className={`rounded px-1.5 py-0.2 text-[10px] font-medium ${
                              installed
                                ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                                : "bg-amber-500/15 text-amber-600 dark:text-amber-300"
                            }`}
                          >
                            {installed ? "已就绪" : "未安装"}
                          </span>
                          <span className="rounded bg-[var(--bg-panel)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
                            {a.id}
                          </span>
                        </div>
                      </div>
                      <p className="mt-1 line-clamp-2 text-[11px] leading-snug text-[var(--text-muted)]">
                        {a.description}
                      </p>
                    </div>
                    <div
                      className="mt-2 truncate font-mono text-[10px] text-indigo-500"
                      title={a.resolved_path ?? a.command}
                    >
                      $ {a.resolved_path ?? a.command}{" "}
                      {a.args && a.args.length > 0 ? a.args.join(" ") : ""}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Working Directory Input & Recent Chips */}
          <div>
            <label className="mb-1.5 block text-xs font-semibold text-[var(--text-secondary)]">
              2. 项目工作目录绝对路径 (cwd)
            </label>
            <div className="relative">
              <IconFolder
                size={15}
                className="pointer-events-none absolute top-2.5 left-3 text-[var(--text-muted)]"
              />
              <input
                type="text"
                value={cwd}
                onChange={(e) => setCwd(e.target.value)}
                placeholder="/Volumes/Untitled/Projects/my-repo"
                className="hmux-input w-full rounded-xl border py-2 pr-3 pl-9 font-mono text-xs"
              />
            </div>

            {state.recentCwds.length > 0 && (
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <span className="text-[11px] text-[var(--text-muted)]">常用目录:</span>
                {state.recentCwds.map((path) => (
                  <div
                    key={path}
                    className={`inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 font-mono text-[11px] transition-colors ${
                      cwd === path
                        ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                        : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => setCwd(path)}
                      className="max-w-[200px] truncate"
                      title={path}
                    >
                      {path.split("/").filter(Boolean).slice(-2).join("/") || path}
                    </button>
                    <button
                      type="button"
                      onClick={() => removeRecentCwd(path)}
                      className="ml-0.5 text-[var(--text-muted)] hover:text-rose-500"
                      title="移除此记录"
                    >
                      ×
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* Live Collaboration Config Inspection Card */}
          {(checking || projectCheck) && (
            <div className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] p-3 text-xs">
              {checking ? (
                <span className="text-[var(--text-muted)]">
                  正在检测目录与 `.agents/hub.json` 协作配置...
                </span>
              ) : projectCheck?.error ? (
                <span className="font-medium text-rose-500">⚠️ {projectCheck.error}</span>
              ) : projectCheck?.collaboration_enabled ? (
                <div className="space-y-1">
                  <div className="flex items-center gap-1.5 font-semibold text-indigo-600 dark:text-indigo-300">
                    <IconNetwork size={14} />
                    <span>已启用项目级多 Agent 协作（方案 A · 动态注入 Loopback MCP）</span>
                  </div>
                  <div className="text-[11px] text-[var(--text-secondary)]">
                    允许委派白名单:{" "}
                    <strong>
                      {projectCheck.allowed_sub_agents === null
                        ? "全部已注册 Agent (除自身)"
                        : projectCheck.allowed_sub_agents.length === 0
                          ? "空（禁止委派）"
                          : projectCheck.allowed_sub_agents.join(", ")}
                    </strong>
                    {" · "}最大深度: <strong>{projectCheck.max_depth}</strong>
                    {" · "}最大并发子代理: <strong>{projectCheck.max_fan_out}</strong>
                    {" · "}子代理模式: <strong>{projectCheck.sub_agent_mode}</strong>
                  </div>
                </div>
              ) : (
                <div className="flex items-center gap-1.5 text-[var(--text-secondary)]">
                  <IconCheck size={14} className="text-emerald-500" />
                  <span>
                    目录有效 · 普通独立模式（未开启 `.agents/hub.json`，零 MCP 注入）
                  </span>
                </div>
              )}
            </div>
          )}

          {error && (
            <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
              {error}
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setNewModalOpen(false)}
              className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-3.5 py-2 text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={submitting || Boolean(projectCheck?.error)}
              className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-xs hover:bg-indigo-500 disabled:opacity-45"
            >
              {submitting ? "正在启动 Agent..." : "启动会话"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
