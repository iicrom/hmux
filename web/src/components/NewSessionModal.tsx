import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useHub } from "../store/hubStore";
import type {
  AgentSessionCapabilities,
  CollaborationConfig,
  HistoricalSessionItem,
  NewModalTab,
  ProjectCheckResponse,
  SessionRestoreMode,
  SubAgentModelConfig,
} from "../types/protocol";
import { formatContextSize } from "../utils/agentFormat";
import {
  CollaborationConfigFields,
  buildCleanCollaborationConfig,
  initAllowedModelInputs,
} from "./CollaborationConfigFields";
import { DirectoryPickerModal } from "./DirectoryPickerModal";
import {
  IconColumns,
  IconCpu,
  IconFolder,
  IconGauge,
  IconHistory,
  IconNetwork,
  IconPlus,
  IconRefresh,
  IconSearch,
  IconSliders,
  IconTrash,
  IconX,
} from "./Icons";

function formatRelativeTime(iso: string | null | undefined): string {
  if (!iso) return "";
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return iso;
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return "刚刚";
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin} 分钟前`;
  const diffHour = Math.floor(diffMin / 60);
  if (diffHour < 24) return `${diffHour} 小时前`;
  const diffDay = Math.floor(diffHour / 24);
  if (diffDay < 30) return `${diffDay} 天前`;
  const d = new Date(ts);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(
    d.getDate()
  ).padStart(2, "0")}`;
}

export const NewSessionModal: React.FC = () => {
  const {
    state,
    selectTab,
    setNewModalOpen,
    setAgentsModalOpen,
    createSession,
    saveProjectCollaboration,
    fetchAgentHistory,
    loadHistoricalSession,
    deleteHistoricalSession,
    removeRecentCwd,
  } = useHub();

  const [modeTab, setModeTab] = useState<NewModalTab>("new");
  const [agentId, setAgentId] = useState("");
  const [cwd, setCwd] = useState("");
  const [pickerOpen, setPickerOpen] = useState(false);
  const [projectCheck, setProjectCheck] = useState<ProjectCheckResponse | null>(null);
  const [checking, setChecking] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Interactive project/session collaboration config state
  const [collabEnabled, setCollabEnabled] = useState(false);
  const [collabMaxDepth, setCollabMaxDepth] = useState(1);
  const [collabMaxFanOut, setCollabMaxFanOut] = useState(3);
  const [collabMaxIdle, setCollabMaxIdle] = useState(6);
  const [collabMode, setCollabMode] = useState<"read-only" | "read-write">("read-only");
  const [collabAllowedAgents, setCollabAllowedAgents] = useState<string[] | null>(null);
  const [collabAgentModels, setCollabAgentModels] = useState<Record<string, SubAgentModelConfig>>({});
  const [collabAllowedModelInputs, setCollabAllowedModelInputs] = useState<Record<string, string>>({});
  const [collabDirty, setCollabDirty] = useState(false);
  const [collabSaving, setCollabSaving] = useState(false);
  const [collabNotice, setCollabNotice] = useState<string | null>(null);
  const [collabError, setCollabError] = useState<string | null>(null);
  const [collabExpanded, setCollabExpanded] = useState(false);

  const collabDirtyRef = useRef(false);
  const modeTabRef = useRef<NewModalTab>(modeTab);
  collabDirtyRef.current = collabDirty;
  modeTabRef.current = modeTab;

  // History browser state
  const [historyScope, setHistoryScope] = useState<"all" | "cwd">("all");
  const [historyQuery, setHistoryQuery] = useState("");
  const [historyItems, setHistoryItems] = useState<HistoricalSessionItem[]>([]);
  const [historyCaps, setHistoryCaps] = useState<AgentSessionCapabilities | null>(null);
  const [historyNextCursor, setHistoryNextCursor] = useState<string | null>(null);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [historyLoadingMore, setHistoryLoadingMore] = useState(false);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const [restoreMode, setRestoreMode] = useState<SessionRestoreMode>("auto");
  const [loadingSessionId, setLoadingSessionId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [deletingSessionId, setDeletingSessionId] = useState<string | null>(null);
  const [manualOpen, setManualOpen] = useState(false);
  const [manualSessionId, setManualSessionId] = useState("");

  useEffect(() => {
    if (!state.newModalOpen) return;
    setModeTab(state.newModalInitialTab ?? "new");
    setError(null);
    setHistoryError(null);
    setConfirmDeleteId(null);
    setCollabDirty(false);
    setCollabExpanded(false);
    setCollabError(null);
    setCollabNotice(null);
    if (
      state.newModalInitialAgentId &&
      state.agents.some((a) => a.id === state.newModalInitialAgentId)
    ) {
      setAgentId(state.newModalInitialAgentId);
    }
  }, [state.newModalOpen, state.newModalInitialTab, state.newModalInitialAgentId, state.agents]);

  useEffect(() => {
    if (state.agents.length > 0 && (!agentId || !state.agents.some((a) => a.id === agentId))) {
      const preferred =
        (state.newModalInitialAgentId
          ? state.agents.find((a) => a.id === state.newModalInitialAgentId)
          : undefined) ??
        state.agents.find((a) => a.installed !== false) ??
        state.agents[0];
      setAgentId(preferred.id);
    }
  }, [state.agents, agentId, state.newModalInitialAgentId]);

  useEffect(() => {
    if (state.newModalOpen) {
      if (!cwd && state.recentCwds.length > 0) {
        setCwd(state.recentCwds[0]);
      }
    }
  }, [state.newModalOpen, cwd, state.recentCwds]);

  const syncCollabFromProjectCheck = useCallback((data: ProjectCheckResponse) => {
    setCollabEnabled(Boolean(data.collaboration_enabled));
    setCollabMaxDepth(Math.max(1, Math.min(3, data.max_depth || 1)));
    setCollabMaxFanOut(Math.max(1, Math.min(16, data.max_fan_out || 3)));
    setCollabMaxIdle(Math.max(1, Math.min(32, data.max_idle_sub_sessions || 6)));
    setCollabMode(data.sub_agent_mode === "read-write" ? "read-write" : "read-only");
    setCollabAllowedAgents(data.allowed_sub_agents ?? null);
    const nextModels = data.agent_models ?? {};
    setCollabAgentModels(nextModels);
    setCollabAllowedModelInputs(initAllowedModelInputs(nextModels));
    setCollabDirty(false);
    setCollabError(null);
    setCollabNotice(null);
  }, []);

  useEffect(() => {
    if (!state.newModalOpen) return;
    const trimmed = cwd.trim();
    if (!trimmed) {
      setProjectCheck(null);
      if (modeTabRef.current === "new") {
        setCollabDirty(false);
      }
      return;
    }
    let cancelled = false;
    const timer = setTimeout(async () => {
      setChecking(true);
      try {
        const res = await fetch(`/api/projects/check?cwd=${encodeURIComponent(trimmed)}`);
        if (res.ok && !cancelled) {
          const data = (await res.json()) as ProjectCheckResponse;
          setProjectCheck(data);
          if (modeTabRef.current === "new" || !collabDirtyRef.current) {
            syncCollabFromProjectCheck(data);
          }
        }
      } catch {
        // ignore transient errors
      } finally {
        if (!cancelled) {
          setChecking(false);
        }
      }
    }, 200);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [cwd, state.newModalOpen, syncCollabFromProjectCheck]);

  const loadHistoryList = useCallback(
    async (targetAgentId: string, scope: "all" | "cwd", filterCwd: string) => {
      if (!targetAgentId) return;
      setHistoryLoading(true);
      setHistoryError(null);
      setConfirmDeleteId(null);
      try {
        const resp = await fetchAgentHistory(targetAgentId, {
          cwd: scope === "cwd" && filterCwd.trim() ? filterCwd.trim() : undefined,
        });
        setHistoryCaps(resp.capabilities);
        setHistoryItems(resp.sessions);
        setHistoryNextCursor(resp.next_cursor);
        if (
          !resp.capabilities.list_sessions &&
          (resp.capabilities.load_session || resp.capabilities.resume_session)
        ) {
          setManualOpen(true);
        }
      } catch (err) {
        setHistoryError(err instanceof Error ? err.message : String(err));
        setHistoryItems([]);
        setHistoryCaps(null);
        setHistoryNextCursor(null);
      } finally {
        setHistoryLoading(false);
      }
    },
    [fetchAgentHistory]
  );

  useEffect(() => {
    if (!state.newModalOpen || modeTab !== "history" || !agentId) return;
    if (historyScope === "cwd" && !cwd.trim()) return;
    void loadHistoryList(agentId, historyScope, cwd);
  }, [state.newModalOpen, modeTab, agentId, historyScope, cwd, loadHistoryList]);

  const handleLoadMoreHistory = async () => {
    if (!agentId || !historyNextCursor || historyLoadingMore) return;
    setHistoryLoadingMore(true);
    setHistoryError(null);
    try {
      const resp = await fetchAgentHistory(agentId, {
        cwd: historyScope === "cwd" && cwd.trim() ? cwd.trim() : undefined,
        cursor: historyNextCursor,
      });
      setHistoryCaps(resp.capabilities);
      setHistoryItems((prev) => {
        const seen = new Set(prev.map((x) => x.session_id));
        const extra = resp.sessions.filter((x) => !seen.has(x.session_id));
        return [...prev, ...extra];
      });
      setHistoryNextCursor(resp.next_cursor);
    } catch (err) {
      setHistoryError(err instanceof Error ? err.message : String(err));
    } finally {
      setHistoryLoadingMore(false);
    }
  };

  const buildCollaborationConfig = (targetCwd?: string): CollaborationConfig =>
    buildCleanCollaborationConfig({
      enabled: collabEnabled,
      allowedSubAgents: collabAllowedAgents,
      maxDepth: collabMaxDepth,
      maxFanOut: collabMaxFanOut,
      maxIdleSubSessions: collabMaxIdle,
      subAgentMode: collabMode,
      agentSessionModes:
        !targetCwd || projectCheck?.cwd === targetCwd
          ? projectCheck?.agent_session_modes
          : undefined,
      agentModels: collabAgentModels,
    });

  const resetCollabToProject = () => {
    if (projectCheck && !projectCheck.error) {
      syncCollabFromProjectCheck(projectCheck);
    } else {
      setCollabDirty(false);
      setCollabError(null);
      setCollabNotice(null);
    }
  };

  const handleSaveProjectCollab = async () => {
    if (!cwd.trim()) return;
    setCollabSaving(true);
    setCollabError(null);
    setCollabNotice(null);
    try {
      const saved = await saveProjectCollaboration(
        cwd.trim(),
        buildCollaborationConfig(cwd.trim())
      );
      setProjectCheck(saved);
      syncCollabFromProjectCheck(saved);
      setCollabNotice("已写入项目 .agents/hub.json");
    } catch (err) {
      setCollabError(err instanceof Error ? err.message : String(err));
    } finally {
      setCollabSaving(false);
    }
  };

  const handleOpenHistoricalItem = async (item: HistoricalSessionItem) => {
    if (item.active_tab_id && state.sessions[item.active_tab_id]) {
      selectTab(item.active_tab_id, state.newModalTargetPane);
      setNewModalOpen(false);
      return;
    }
    setHistoryError(null);
    setLoadingSessionId(item.session_id);
    try {
      await loadHistoricalSession(
        {
          agent_id: item.agent_id,
          session_id: item.session_id,
          cwd: item.cwd,
          title: item.title,
          updated_at: item.updated_at,
          mode: restoreMode,
          ...(collabDirty
            ? { collaboration_override: buildCollaborationConfig(item.cwd) }
            : {}),
        },
        state.newModalTargetPane
      );
      setNewModalOpen(false);
    } catch (err) {
      setHistoryError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingSessionId(null);
    }
  };

  const handleManualRestore = async (e: React.FormEvent) => {
    e.preventDefault();
    setHistoryError(null);
    const sid = manualSessionId.trim();
    if (!agentId) {
      setHistoryError("请先选择一个 ACP Agent");
      return;
    }
    if (!sid) {
      setHistoryError("请输入要恢复的 ACP Session ID");
      return;
    }
    if (!cwd.trim()) {
      setHistoryError("请选择该历史会话对应的项目工作目录 (cwd)");
      return;
    }
    setLoadingSessionId(sid);
    try {
      const targetCwd = cwd.trim();
      await loadHistoricalSession(
        {
          agent_id: agentId,
          session_id: sid,
          cwd: targetCwd,
          mode: restoreMode,
          ...(collabDirty
            ? { collaboration_override: buildCollaborationConfig(targetCwd) }
            : {}),
        },
        state.newModalTargetPane
      );
      setManualSessionId("");
      setNewModalOpen(false);
    } catch (err) {
      setHistoryError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingSessionId(null);
    }
  };

  const handleDeleteHistoricalItem = async (item: HistoricalSessionItem) => {
    if (confirmDeleteId !== item.session_id) {
      setConfirmDeleteId(item.session_id);
      return;
    }
    setDeletingSessionId(item.session_id);
    setHistoryError(null);
    try {
      await deleteHistoricalSession(item.agent_id, item.session_id);
      setHistoryItems((prev) => prev.filter((x) => x.session_id !== item.session_id));
      setConfirmDeleteId(null);
    } catch (err) {
      setHistoryError(err instanceof Error ? err.message : String(err));
    } finally {
      setDeletingSessionId(null);
    }
  };

  const filteredHistory = useMemo(() => {
    const q = historyQuery.trim().toLowerCase();
    if (!q) return historyItems;
    return historyItems.filter(
      (item) =>
        (item.title && item.title.toLowerCase().includes(q)) ||
        item.cwd.toLowerCase().includes(q) ||
        item.session_id.toLowerCase().includes(q)
    );
  }, [historyItems, historyQuery]);

  if (!state.newModalOpen) return null;

  const handleSubmitNew = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!agentId) {
      setError("请选择一个要启动的 ACP Agent");
      return;
    }
    if (!cwd.trim()) {
      setError("请通过目录选择对话框选择项目工作目录");
      return;
    }
    setSubmitting(true);
    try {
      await createSession(
        agentId,
        cwd.trim(),
        state.newModalTargetPane,
        collabDirty ? buildCollaborationConfig(cwd.trim()) : null
      );
      setNewModalOpen(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const canChooseBothRestoreModes = Boolean(
    historyCaps?.load_session && historyCaps?.resume_session
  );
  const canRestoreAny =
    historyCaps === null
      ? true
      : Boolean(historyCaps.load_session || historyCaps.resume_session);

  return (
    <div
      onClick={() => setNewModalOpen(false)}
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--bg-backdrop)] p-4 backdrop-blur-xs"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="hmux-float flex max-h-[90vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border p-5"
      >
        {/* Header */}
        <div className="flex shrink-0 items-center justify-between border-b border-[var(--border-subtle)] pb-3">
          <div className="flex items-center gap-2.5">
            <span className="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-500">
              {state.newModalTargetPane === "secondary" ? (
                <IconColumns size={16} />
              ) : modeTab === "history" ? (
                <IconHistory size={16} />
              ) : (
                <IconCpu size={16} />
              )}
            </span>
            <div>
              <h2 className="text-sm font-bold text-[var(--text-primary)]">
                {modeTab === "history"
                  ? "恢复本地 ACP Agent 历史会话"
                  : "新建本地 ACP Agent 会话"}
                {state.newModalTargetPane === "secondary" && " (在右侧副屏打开)"}
              </h2>
              <p className="text-[11px] text-[var(--text-muted)]">
                {modeTab === "history"
                  ? "通过原生 ACP session/list 查询历史记录，支持在 session/load 或 session/resume 时按需注入 Loopback MCP"
                  : "自动检测目标项目的 `.agents/hub.json` 协作配置并按需注入 Loopback MCP"}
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

        {/* Mode Segmented Switcher */}
        <div className="mt-3 flex shrink-0 rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] p-1">
          <button
            type="button"
            onClick={() => setModeTab("new")}
            className={`flex flex-1 items-center justify-center gap-1.5 rounded-lg py-1.5 text-xs font-semibold transition-all ${
              modeTab === "new"
                ? "bg-indigo-600 text-white shadow-xs"
                : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
          >
            <IconPlus size={13} />
            <span>新建全新会话 (session/new)</span>
          </button>
          <button
            type="button"
            onClick={() => setModeTab("history")}
            className={`flex flex-1 items-center justify-center gap-1.5 rounded-lg py-1.5 text-xs font-semibold transition-all ${
              modeTab === "history"
                ? "bg-indigo-600 text-white shadow-xs"
                : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
          >
            <IconHistory size={13} />
            <span>ACP 历史会话 (session/list &amp; load)</span>
          </button>
        </div>

        {/* Scrollable Body */}
        <div className="mt-4 min-h-0 flex-1 space-y-4 overflow-y-auto pr-0.5">
          {/* Step 1: Shared Visual Agent Card Selector */}
          <div>
            <div className="mb-1.5 flex items-center justify-between">
              <label className="text-xs font-semibold text-[var(--text-secondary)]">
                1. 选择编程 Agent
              </label>
              <button
                type="button"
                onClick={() => {
                  const selectedId = agentId || undefined;
                  setNewModalOpen(false);
                  setAgentsModalOpen(true, selectedId);
                }}
                className="inline-flex items-center gap-1 rounded-lg px-2 py-0.5 text-[11px] font-medium text-indigo-500 transition-colors hover:bg-indigo-500/10"
              >
                <IconSliders size={11} />
                <span>配置 / 添加 Agent</span>
              </button>
            </div>
            <div className="grid max-h-40 grid-cols-1 gap-2 overflow-y-auto sm:grid-cols-2">
              {state.agents.map((a) => {
                const selected = a.id === agentId;
                const installed = a.installed !== false;
                return (
                  <button
                    key={a.id}
                    type="button"
                    onClick={() => setAgentId(a.id)}
                    className={`flex flex-col justify-between rounded-xl border p-2.5 text-left transition-all ${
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
                          {a.allow_as_sub_agent === false && (
                            <span
                              className="rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] font-medium text-amber-600 dark:text-amber-300"
                              title="默认禁止被其他 Agent 作为 Sub-Agent 委派，仍可作为主会话启动"
                            >
                              禁子代理
                            </span>
                          )}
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
                      {a.description && (
                        <p className="mt-1 line-clamp-1 text-[11px] leading-snug text-[var(--text-muted)]">
                          {a.description}
                        </p>
                      )}
                    </div>
                    <div className="mt-1.5 flex items-center justify-between gap-2">
                      <div
                        className="min-w-0 truncate font-mono text-[10px] text-indigo-500"
                        title={a.resolved_path ?? a.command}
                      >
                        $ {a.resolved_path ?? a.command}{" "}
                        {a.args && a.args.length > 0 ? a.args.join(" ") : ""}
                      </div>
                      {a.context_window && a.context_window > 0 && (
                        <span
                          className="inline-flex shrink-0 items-center gap-0.5 rounded bg-[var(--bg-panel)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--text-secondary)]"
                          title={`Context Window: ${a.context_window.toLocaleString()} tokens`}
                        >
                          <IconGauge size={10} className="text-indigo-500" />
                          <span>{formatContextSize(a.context_window)}</span>
                        </span>
                      )}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          {modeTab === "new" ? (
            <form onSubmit={(e) => void handleSubmitNew(e)} className="space-y-4">
              {/* Working Directory Dialog Selector & Recent Chips */}
              <div>
                <label className="mb-1.5 block text-xs font-semibold text-[var(--text-secondary)]">
                  2. 选择项目工作目录 (cwd)
                </label>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setPickerOpen(true)}
                    className="flex min-w-0 flex-1 items-center gap-2.5 rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-3 py-2 text-left transition-colors hover:border-indigo-500/50 hover:bg-[var(--bg-surface-hover)]"
                    title={cwd || "点击打开工作目录选择对话框"}
                  >
                    <IconFolder size={16} className="shrink-0 text-indigo-500" />
                    {cwd ? (
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-xs font-semibold text-[var(--text-primary)]">
                          {cwd.split("/").filter(Boolean).pop() || cwd}
                        </div>
                        <div className="truncate font-mono text-[11px] text-[var(--text-muted)]">
                          {cwd}
                        </div>
                      </div>
                    ) : (
                      <span className="text-xs text-[var(--text-muted)]">
                        点击打开文件夹选择对话框...
                      </span>
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={() => setPickerOpen(true)}
                    className="shrink-0 rounded-xl border border-indigo-500/40 bg-indigo-500/10 px-3.5 py-2.5 text-xs font-semibold text-indigo-600 transition-colors hover:bg-indigo-500/20 dark:text-indigo-300"
                  >
                    浏览选择...
                  </button>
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

              {/* Live Interactive Collaboration Configuration Card */}
              {(checking || projectCheck) && (
                <div className="space-y-2.5 rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] p-3 text-xs">
                  {checking ? (
                    <span className="text-[var(--text-muted)]">
                      正在检测目录与 `.agents/hub.json` 协作配置...
                    </span>
                  ) : projectCheck?.error ? (
                    <span className="font-medium text-rose-500">⚠ {projectCheck.error}</span>
                  ) : (
                    <>
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-1.5">
                          <IconNetwork
                            size={14}
                            className={
                              collabEnabled
                                ? "text-indigo-500"
                                : "text-[var(--text-muted)]"
                            }
                          />
                          <span
                            className={`font-semibold ${
                              collabEnabled
                                ? "text-indigo-600 dark:text-indigo-300"
                                : "text-[var(--text-secondary)]"
                            }`}
                          >
                            {collabEnabled
                              ? "Sub-Agent 协作已启用 (动态注入 Loopback MCP)"
                              : "普通独立模式 (未启用 MCP Sub-Agent 注入)"}
                          </span>
                          {collabDirty ? (
                            <span className="rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] font-medium text-amber-600 dark:text-amber-300">
                              仅本次会话覆盖 (未写文件)
                            </span>
                          ) : projectCheck?.has_hub_file ? (
                            <span className="rounded bg-emerald-500/15 px-1.5 py-0.2 font-mono text-[10px] text-emerald-600 dark:text-emerald-300">
                              .agents/hub.json
                            </span>
                          ) : null}
                        </div>
                        <button
                          type="button"
                          onClick={() => setCollabExpanded((v) => !v)}
                          className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        >
                          {collabExpanded ? "收起协作参数" : "调整协作参数"}
                        </button>
                      </div>

                      {collabExpanded && (
                        <div className="space-y-2.5 border-t border-[var(--border-subtle)] pt-2.5">
                          <CollaborationConfigFields
                            value={{
                              enabled: collabEnabled,
                              allowedSubAgents: collabAllowedAgents,
                              maxDepth: collabMaxDepth,
                              maxFanOut: collabMaxFanOut,
                              maxIdleSubSessions: collabMaxIdle,
                              subAgentMode: collabMode,
                              agentModels: collabAgentModels,
                            }}
                            onChange={(next) => {
                              setCollabEnabled(Boolean(next.enabled));
                              setCollabMaxDepth(next.maxDepth);
                              setCollabMaxFanOut(next.maxFanOut);
                              setCollabMaxIdle(next.maxIdleSubSessions ?? 6);
                              setCollabMode(
                                next.subAgentMode === "read-write"
                                  ? "read-write"
                                  : "read-only"
                              );
                              setCollabAllowedAgents(next.allowedSubAgents ?? null);
                              setCollabAgentModels(next.agentModels ?? {});
                              setCollabDirty(true);
                            }}
                            agents={state.agents}
                            allowedModelInputs={collabAllowedModelInputs}
                            onAllowedModelInputChange={(id, raw) =>
                              setCollabAllowedModelInputs((prev) => ({
                                ...prev,
                                [id]: raw,
                              }))
                            }
                            enableLabel="为本次主会话注入 Sub-Agent MCP 工具"
                          />

                          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-2">
                            <span className="text-[10px] text-[var(--text-muted)]">
                              提示：不保存则仅作为本次会话的临时协作参数，不污染 Git 仓库。
                            </span>
                            <button
                              type="button"
                              disabled={collabSaving || !projectCheck?.exists || !projectCheck?.is_dir}
                              onClick={() => void handleSaveProjectCollab()}
                              className="rounded-lg border border-indigo-500/50 bg-indigo-500/10 px-2.5 py-1 text-[11px] font-semibold text-indigo-600 hover:bg-indigo-500/20 disabled:opacity-45 dark:text-indigo-300"
                            >
                              {collabSaving ? "保存中..." : "保存到 .agents/hub.json"}
                            </button>
                          </div>

                          {collabError && (
                            <div className="text-[11px] text-rose-500">⚠ {collabError}</div>
                          )}
                          {collabNotice && (
                            <div className="text-[11px] text-emerald-600 dark:text-emerald-300">
                              ✓ {collabNotice}
                            </div>
                          )}
                        </div>
                      )}
                    </>
                  )}
                </div>
              )}

              {error && (
                <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
                  {error}
                </div>
              )}

              <div className="flex items-center justify-end gap-2 pt-1">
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
          ) : (
            <div className="space-y-3">
              {/* Step 2: Historical Sessions Filter & Capabilities */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <label className="text-xs font-semibold text-[var(--text-secondary)]">
                  2. 选择历史会话记录
                </label>

                {historyCaps && (
                  <div className="flex flex-wrap items-center gap-1 text-[10px]">
                    <span
                      className={`rounded px-1.5 py-0.5 font-mono ${
                        historyCaps.list_sessions
                          ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                          : "bg-[var(--bg-surface)] text-[var(--text-muted)]"
                      }`}
                    >
                      {historyCaps.list_sessions ? "✓" : "–"} session/list
                    </span>
                    <span
                      className={`rounded px-1.5 py-0.5 font-mono ${
                        historyCaps.load_session
                          ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                          : "bg-[var(--bg-surface)] text-[var(--text-muted)]"
                      }`}
                    >
                      {historyCaps.load_session ? "✓" : "–"} session/load
                    </span>
                    <span
                      className={`rounded px-1.5 py-0.5 font-mono ${
                        historyCaps.resume_session
                          ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                          : "bg-[var(--bg-surface)] text-[var(--text-muted)]"
                      }`}
                    >
                      {historyCaps.resume_session ? "✓" : "–"} session/resume
                    </span>
                    {historyCaps.delete_session && (
                      <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 font-mono text-emerald-600 dark:text-emerald-300">
                        ✓ session/delete
                      </span>
                    )}
                  </div>
                )}
              </div>

              {/* Search, Directory Scope & Refresh Bar */}
              <div className="flex flex-wrap items-center gap-2">
                <div className="relative min-w-[180px] flex-1">
                  <IconSearch
                    size={13}
                    className="pointer-events-none absolute top-2.5 left-2.5 text-[var(--text-muted)]"
                  />
                  <input
                    type="text"
                    value={historyQuery}
                    onChange={(e) => setHistoryQuery(e.target.value)}
                    placeholder="搜索会话标题、目录或 Session ID..."
                    className="hmux-input w-full rounded-xl border py-1.5 pr-7 pl-8 text-xs placeholder-[var(--text-muted)]"
                  />
                  {historyQuery && (
                    <button
                      type="button"
                      onClick={() => setHistoryQuery("")}
                      className="absolute top-2 right-2 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                    >
                      <IconX size={13} />
                    </button>
                  )}
                </div>

                <div className="flex items-center rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5 text-xs">
                  <button
                    type="button"
                    onClick={() => setHistoryScope("all")}
                    className={`rounded-lg px-2.5 py-1 text-[11px] font-medium transition-colors ${
                      historyScope === "all"
                        ? "bg-indigo-600 text-white"
                        : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    全部目录
                  </button>
                  <button
                    type="button"
                    onClick={() => setHistoryScope("cwd")}
                    className={`rounded-lg px-2.5 py-1 text-[11px] font-medium transition-colors ${
                      historyScope === "cwd"
                        ? "bg-indigo-600 text-white"
                        : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    指定目录
                  </button>
                </div>

                <button
                  type="button"
                  disabled={historyLoading || !agentId}
                  onClick={() => void loadHistoryList(agentId, historyScope, cwd)}
                  className="inline-flex items-center gap-1 rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-2.5 py-1.5 text-xs font-medium text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-45"
                  title="重新查询 ACP session/list"
                >
                  <IconRefresh
                    size={13}
                    className={historyLoading ? "animate-spin text-indigo-500" : ""}
                  />
                  <span>刷新</span>
                </button>
              </div>

              {historyScope === "cwd" && (
                <div className="flex items-center justify-between gap-2 rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] px-3 py-2 text-xs">
                  <div className="flex min-w-0 items-center gap-2">
                    <IconFolder size={14} className="shrink-0 text-indigo-500" />
                    <span className="truncate font-mono text-[11px] text-[var(--text-primary)]">
                      {cwd || "未选择过滤目录"}
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => setPickerOpen(true)}
                    className="shrink-0 rounded-lg border border-indigo-500/40 bg-indigo-500/10 px-2.5 py-1 text-[11px] font-medium text-indigo-600 hover:bg-indigo-500/20 dark:text-indigo-300"
                  >
                    切换目录...
                  </button>
                </div>
              )}

              {historyError && (
                <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
                  {historyError}
                </div>
              )}

              {/* Historical Session List */}
              <div className="max-h-64 space-y-1.5 overflow-y-auto rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] p-2">
                {historyLoading ? (
                  <div className="flex flex-col items-center justify-center py-10 text-xs text-[var(--text-muted)]">
                    <IconRefresh size={18} className="mb-2 animate-spin text-indigo-500" />
                    <span>正在通过 ACP `session/list` 拉取历史会话列表...</span>
                  </div>
                ) : historyCaps && !historyCaps.list_sessions ? (
                  <div className="px-4 py-8 text-center text-xs text-[var(--text-muted)]">
                    <div className="font-medium text-[var(--text-secondary)]">
                      当前 Agent 未声明 `sessionCapabilities.list` 列表查询能力
                    </div>
                    <p className="mt-1 text-[11px]">
                      {canRestoreAny
                        ? "但该 Agent 支持通过 Session ID 恢复历史会话，请在下方输入已知的 Session ID。"
                        : "该 Agent 暂未支持 ACP 历史会话查询与恢复协议。"}
                    </p>
                  </div>
                ) : filteredHistory.length === 0 ? (
                  <div className="px-4 py-8 text-center text-xs text-[var(--text-muted)]">
                    {historyItems.length === 0
                      ? historyScope === "cwd"
                        ? "当前目录下暂无该 Agent 的历史会话（可切换至「全部目录」查看）"
                        : "暂无可恢复的 ACP 历史会话记录"
                      : "没有匹配搜索条件的历史会话"}
                  </div>
                ) : (
                  <>
                    {filteredHistory.map((item) => {
                      const isActive = Boolean(
                        item.active_tab_id && state.sessions[item.active_tab_id]
                      );
                      const isOpening = loadingSessionId === item.session_id;
                      const isDeleting = deletingSessionId === item.session_id;
                      const isConfirmDelete = confirmDeleteId === item.session_id;
                      const relTime = formatRelativeTime(item.updated_at);
                      const displayTitle =
                        item.title && item.title.trim().length > 0
                          ? item.title
                          : `会话 ${item.session_id.slice(0, 14)}`;

                      return (
                        <div
                          key={item.session_id}
                          className="group flex items-center justify-between gap-3 rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-3 py-2.5 transition-all hover:border-indigo-500/45 hover:bg-[var(--bg-surface-hover)]"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span
                                className="truncate text-xs font-semibold text-[var(--text-primary)]"
                                title={displayTitle}
                              >
                                {displayTitle}
                              </span>
                              {isActive && (
                                <span className="rounded bg-emerald-500/15 px-1.5 py-0.2 text-[10px] font-medium text-emerald-600 dark:text-emerald-300">
                                  已在工作台打开
                                </span>
                              )}
                              {relTime && (
                                <span
                                  className="text-[10px] text-[var(--text-muted)]"
                                  title={item.updated_at ?? undefined}
                                >
                                  · {relTime}
                                </span>
                              )}
                            </div>

                            <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-[var(--text-muted)]">
                              <span
                                className="inline-flex min-w-0 items-center gap-1 truncate font-mono"
                                title={item.cwd}
                              >
                                <IconFolder size={11} className="shrink-0 opacity-75" />
                                <span className="max-w-[280px] truncate">{item.cwd}</span>
                              </span>
                              <span
                                className="rounded bg-[var(--bg-panel)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--text-muted)]"
                                title={`Session ID: ${item.session_id}`}
                              >
                                {item.session_id.slice(0, 12)}
                              </span>
                            </div>
                          </div>

                          <div className="flex shrink-0 items-center gap-1.5">
                            {historyCaps?.delete_session && !isActive && (
                              <button
                                type="button"
                                disabled={isDeleting || Boolean(loadingSessionId)}
                                onClick={() => void handleDeleteHistoricalItem(item)}
                                onBlur={() => {
                                  if (confirmDeleteId === item.session_id) {
                                    setConfirmDeleteId(null);
                                  }
                                }}
                                className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] font-medium transition-colors ${
                                  isConfirmDelete
                                    ? "border-rose-500 bg-rose-600 text-white"
                                    : "border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-muted)] hover:border-rose-500/50 hover:text-rose-500"
                                }`}
                                title="通过 ACP session/delete 永久删除该历史会话"
                              >
                                <IconTrash size={12} />
                                {isConfirmDelete && (
                                  <span>{isDeleting ? "删除中" : "确认删除"}</span>
                                )}
                              </button>
                            )}

                            <button
                              type="button"
                              disabled={
                                (!isActive && !canRestoreAny) ||
                                Boolean(loadingSessionId) ||
                                isDeleting
                              }
                              onClick={() => void handleOpenHistoricalItem(item)}
                              className={`rounded-lg px-3 py-1.5 text-xs font-semibold shadow-2xs transition-colors disabled:opacity-45 ${
                                isActive
                                  ? "border border-emerald-500/40 bg-emerald-500/15 text-emerald-600 hover:bg-emerald-500/25 dark:text-emerald-300"
                                  : "bg-indigo-600 text-white hover:bg-indigo-500"
                              }`}
                            >
                              {isOpening
                                ? "正在加载..."
                                : isActive
                                  ? "切换查看"
                                  : restoreMode === "resume" ||
                                      (historyCaps &&
                                        !historyCaps.load_session &&
                                        historyCaps.resume_session)
                                    ? "快速恢复"
                                    : "加载对话"}
                            </button>
                          </div>
                        </div>
                      );
                    })}

                    {historyNextCursor && (
                      <div className="pt-1 text-center">
                        <button
                          type="button"
                          disabled={historyLoadingMore}
                          onClick={() => void handleLoadMoreHistory()}
                          className="w-full rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] py-1.5 text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-50"
                        >
                          {historyLoadingMore ? "正在加载更多..." : "加载更多历史会话..."}
                        </button>
                      </div>
                    )}
                  </>
                )}
              </div>

              {/* History Restore Loopback MCP / Collaboration Card */}
              <div className="space-y-2.5 rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] p-3 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                    <IconNetwork
                      size={14}
                      className={
                        (collabDirty ? collabEnabled : historyScope === "cwd" && projectCheck?.collaboration_enabled)
                          ? "text-indigo-500"
                          : "text-[var(--text-muted)]"
                      }
                    />
                    <span
                      className={`font-semibold ${
                        collabDirty && collabEnabled
                          ? "text-indigo-600 dark:text-indigo-300"
                          : "text-[var(--text-secondary)]"
                      }`}
                    >
                      {!collabDirty
                        ? "MCP 注入：按项目配置"
                        : collabEnabled
                          ? "恢复时注入 Loopback MCP"
                          : "恢复时不注入 MCP (独立会话)"}
                    </span>
                    {!collabDirty ? (
                      historyScope === "cwd" && projectCheck && !projectCheck.error ? (
                        <span
                          className={`rounded px-1.5 py-0.2 text-[10px] font-medium ${
                            projectCheck.collaboration_enabled
                              ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                              : "bg-[var(--bg-surface)] text-[var(--text-muted)]"
                          }`}
                        >
                          {projectCheck.collaboration_enabled
                            ? "当前目录 .agents/hub.json 已启用"
                            : "当前目录未启用"}
                        </span>
                      ) : (
                        <span className="rounded bg-[var(--bg-surface)] px-1.5 py-0.2 text-[10px] text-[var(--text-muted)]">
                          沿用会话目录 .agents/hub.json
                        </span>
                      )
                    ) : collabEnabled ? (
                      <span className="rounded bg-indigo-500/15 px-1.5 py-0.2 font-mono text-[10px] font-medium text-indigo-600 dark:text-indigo-300">
                        {collabMode} · D{collabMaxDepth} · ×{collabMaxFanOut}
                      </span>
                    ) : (
                      <span className="rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] font-medium text-amber-600 dark:text-amber-300">
                        本次覆盖
                      </span>
                    )}
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5">
                    <div className="flex items-center rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5 text-[11px]">
                      <button
                        type="button"
                        onClick={() => resetCollabToProject()}
                        className={`rounded-md px-2 py-0.5 font-medium transition-colors ${
                          !collabDirty
                            ? "bg-indigo-600 text-white"
                            : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                        title="按历史会话所属项目目录的 .agents/hub.json 决定是否注入 MCP"
                      >
                        按项目
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setCollabEnabled(true);
                          setCollabDirty(true);
                          setCollabNotice(null);
                          setCollabError(null);
                        }}
                        className={`rounded-md px-2 py-0.5 font-medium transition-colors ${
                          collabDirty && collabEnabled
                            ? "bg-indigo-600 text-white"
                            : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                        title="恢复历史会话时强制通过 ACP session/load 或 session/resume 注入 hmux Loopback MCP"
                      >
                        注入 MCP
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setCollabEnabled(false);
                          setCollabDirty(true);
                          setCollabNotice(null);
                          setCollabError(null);
                        }}
                        className={`rounded-md px-2 py-0.5 font-medium transition-colors ${
                          collabDirty && !collabEnabled
                            ? "bg-indigo-600 text-white"
                            : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                        title="恢复历史会话时不注入 MCP（即使项目 .agents/hub.json 已启用）"
                      >
                        不注入
                      </button>
                    </div>

                    <button
                      type="button"
                      onClick={() => setCollabExpanded((v) => !v)}
                      className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    >
                      {collabExpanded ? "收起参数" : "调整参数"}
                    </button>
                  </div>
                </div>

                {collabExpanded && (
                  <div className="space-y-2.5 border-t border-[var(--border-subtle)] pt-2.5">
                    <CollaborationConfigFields
                      value={{
                        enabled: collabEnabled,
                        allowedSubAgents: collabAllowedAgents,
                        maxDepth: collabMaxDepth,
                        maxFanOut: collabMaxFanOut,
                        maxIdleSubSessions: collabMaxIdle,
                        subAgentMode: collabMode,
                        agentModels: collabAgentModels,
                      }}
                      onChange={(next) => {
                        setCollabEnabled(Boolean(next.enabled));
                        setCollabMaxDepth(next.maxDepth);
                        setCollabMaxFanOut(next.maxFanOut);
                        setCollabMaxIdle(next.maxIdleSubSessions ?? 6);
                        setCollabMode(
                          next.subAgentMode === "read-write" ? "read-write" : "read-only"
                        );
                        setCollabAllowedAgents(next.allowedSubAgents ?? null);
                        setCollabAgentModels(next.agentModels ?? {});
                        setCollabDirty(true);
                      }}
                      agents={state.agents}
                      allowedModelInputs={collabAllowedModelInputs}
                      onAllowedModelInputChange={(id, raw) =>
                        setCollabAllowedModelInputs((prev) => ({
                          ...prev,
                          [id]: raw,
                        }))
                      }
                      enableLabel="恢复该历史会话时注入 Sub-Agent Loopback MCP 工具"
                    />

                    <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-2">
                      <span className="text-[10px] text-[var(--text-muted)]">
                        提示：此配置仅覆盖本次恢复的历史会话（需底层 Agent 支持恢复时挂载 mcpServers）。
                      </span>
                      <div className="flex flex-wrap items-center gap-1.5">
                        {collabDirty && (
                          <button
                            type="button"
                            onClick={() => resetCollabToProject()}
                            className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-1 text-[11px] font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                          >
                            恢复按项目配置
                          </button>
                        )}
                        {(historyScope === "cwd" || manualOpen) &&
                          cwd.trim() &&
                          projectCheck?.exists &&
                          projectCheck?.is_dir && (
                            <button
                              type="button"
                              disabled={collabSaving}
                              onClick={() => void handleSaveProjectCollab()}
                              className="rounded-lg border border-indigo-500/50 bg-indigo-500/10 px-2.5 py-1 text-[11px] font-semibold text-indigo-600 hover:bg-indigo-500/20 disabled:opacity-45 dark:text-indigo-300"
                            >
                              {collabSaving ? "保存中..." : "保存到当前目录 .agents/hub.json"}
                            </button>
                          )}
                      </div>
                    </div>

                    {collabError && (
                      <div className="text-[11px] text-rose-500">⚠ {collabError}</div>
                    )}
                    {collabNotice && (
                      <div className="text-[11px] text-emerald-600 dark:text-emerald-300">
                        ✓ {collabNotice}
                      </div>
                    )}
                  </div>
                )}
              </div>

              {/* Restore Mode Switcher & Manual Session ID Fallback */}
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1 text-xs">
                <div className="flex flex-wrap items-center gap-2">
                  {canChooseBothRestoreModes && (
                    <div className="flex items-center gap-1.5">
                      <span className="text-[11px] text-[var(--text-muted)]">恢复方式:</span>
                      <div className="flex rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5 text-[11px]">
                        <button
                          type="button"
                          onClick={() => setRestoreMode("auto")}
                          className={`rounded-md px-2 py-0.5 font-medium ${
                            restoreMode !== "resume"
                              ? "bg-indigo-600 text-white"
                              : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                          }`}
                          title="调用 ACP session/load 完整回放历史对话消息流"
                        >
                          完整回放 (load)
                        </button>
                        <button
                          type="button"
                          onClick={() => setRestoreMode("resume")}
                          className={`rounded-md px-2 py-0.5 font-medium ${
                            restoreMode === "resume"
                              ? "bg-indigo-600 text-white"
                              : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                          }`}
                          title="调用 ACP session/resume 仅恢复上下文，不回放历史消息"
                        >
                          快速续接 (resume)
                        </button>
                      </div>
                    </div>
                  )}

                  {canRestoreAny && (
                    <button
                      type="button"
                      onClick={() => setManualOpen((v) => !v)}
                      className="text-[11px] font-medium text-indigo-500 hover:underline"
                    >
                      {manualOpen ? "收起手动输入 ID" : "手动输入 Session ID 恢复"}
                    </button>
                  )}
                </div>

                <button
                  type="button"
                  onClick={() => setNewModalOpen(false)}
                  className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-3.5 py-1.5 text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                >
                  关闭
                </button>
              </div>

              {manualOpen && canRestoreAny && (
                <form
                  onSubmit={(e) => void handleManualRestore(e)}
                  className="space-y-2.5 rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] p-3 text-xs"
                >
                  <div className="font-semibold text-[var(--text-secondary)]">
                    按指定 ACP Session ID 恢复会话
                  </div>
                  <div className="flex flex-col gap-2 sm:flex-row">
                    <input
                      type="text"
                      value={manualSessionId}
                      onChange={(e) => setManualSessionId(e.target.value)}
                      placeholder="粘贴 ACP Session ID (例如 uuid 或 ses_...)"
                      className="hmux-input flex-1 rounded-lg border px-2.5 py-1.5 font-mono text-xs placeholder-[var(--text-muted)]"
                    />
                    <button
                      type="button"
                      onClick={() => setPickerOpen(true)}
                      className="inline-flex max-w-xs items-center gap-1.5 truncate rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2.5 py-1.5 font-mono text-[11px] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                      title={cwd || "选择会话工作目录"}
                    >
                      <IconFolder size={12} className="shrink-0 text-indigo-500" />
                      <span className="truncate">
                        {cwd ? cwd.split("/").filter(Boolean).pop() || cwd : "选择目录..."}
                      </span>
                    </button>
                    <button
                      type="submit"
                      disabled={Boolean(loadingSessionId) || !manualSessionId.trim()}
                      className="shrink-0 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-45"
                    >
                      {loadingSessionId ? "恢复中..." : "按 ID 恢复"}
                    </button>
                  </div>
                </form>
              )}
            </div>
          )}
        </div>
      </div>

      <DirectoryPickerModal
        open={pickerOpen}
        initialPath={cwd}
        onClose={() => setPickerOpen(false)}
        onSelect={(selectedPath) => setCwd(selectedPath)}
      />
    </div>
  );
};
