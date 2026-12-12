import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  shallowEqual,
  useHubActions,
  useHubSelector,
  type HubState,
} from "../store/hubStore";
import type {
  SessionTurnChangesSummary,
  TurnChangeRecord,
  TurnFileChangeSummary,
  TurnFileDiffResponse,
} from "../types/protocol";
import { getBasename, getDirname } from "../utils/fileLinks";
import {
  IconAlertTriangle,
  IconArrowUp,
  IconFileDiff,
  IconLoader,
  IconMaximize,
  IconPanelRight,
  IconRefresh,
  IconX,
} from "./Icons";
import { Modal } from "./Modal";
import { UnifiedDiffViewer, fileStatusBadge } from "./UnifiedDiffViewer";

const CUMULATIVE_ID = "cumulative";

interface TurnChangesSlice {
  open: boolean;
  mode: HubState["turnChangesPanelMode"];
  tabId: string | null;
  selectedTurnId: string | null;
  summary: SessionTurnChangesSummary | null;
  sessionCwd: string | null;
  sessionAgentName: string | null;
  sessionStatus: string | null;
}

const selectTurnChangesSlice = (s: HubState): TurnChangesSlice => {
  const effectiveTabId =
    (s.turnChangesTabId && s.sessions[s.turnChangesTabId] ? s.turnChangesTabId : null) ??
    s.activeTabId;
  const session = effectiveTabId ? s.sessions[effectiveTabId] : undefined;
  return {
    open: s.turnChangesPanelOpen,
    mode: s.turnChangesPanelMode,
    tabId: effectiveTabId,
    selectedTurnId: s.turnChangesSelectedTurnId,
    summary: effectiveTabId ? (s.turnChangesByTab[effectiveTabId] ?? null) : null,
    sessionCwd: session?.cwd ?? null,
    sessionAgentName: session?.agent_name ?? null,
    sessionStatus: session?.status ?? null,
  };
};

function formatTimeShort(ms: number): string {
  try {
    return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  } catch {
    return "";
  }
}

export interface TurnChangesPanelProps {
  variant: "split" | "modal";
  canDock: boolean;
}

export const TurnChangesPanel: React.FC<TurnChangesPanelProps> = ({ variant, canDock }) => {
  const slice = useHubSelector(selectTurnChangesSlice, shallowEqual);
  const {
    fetchTurnChanges,
    refreshTurnChanges,
    fetchTurnFileDiff,
    setTurnChangesPanelOpen,
    setTurnChangesPanelMode,
    setTurnChangesSelectedTurnId,
    openFilePreview,
    requestScrollToMessage,
  } = useHubActions();

  const [refreshing, setRefreshing] = useState(false);
  const [selectedFilePath, setSelectedFilePath] = useState<string | null>(null);
  const [diffState, setDiffState] = useState<{
    loading: boolean;
    error: string | null;
    data: TurnFileDiffResponse | null;
  }>({ loading: false, error: null, data: null });

  const tabId = slice.tabId;
  const summary = slice.summary;

  // Hydrate turn changes when panel opens or active tab changes
  useEffect(() => {
    if (!slice.open || !tabId) return;
    void fetchTurnChanges(tabId);
  }, [slice.open, tabId, fetchTurnChanges]);

  const turnsNewestFirst = useMemo<TurnChangeRecord[]>(() => {
    if (!summary) return [];
    return [...summary.turns].reverse();
  }, [summary]);

  // Resolve effective selected turn (prefer explicit selection, else latest turn with files, else cumulative)
  const activeTurnId = useMemo(() => {
    if (!summary) return CUMULATIVE_ID;
    if (slice.selectedTurnId === CUMULATIVE_ID) return CUMULATIVE_ID;
    if (
      slice.selectedTurnId &&
      summary.turns.some((t) => t.turn_id === slice.selectedTurnId)
    ) {
      return slice.selectedTurnId;
    }
    const latestWithFiles = turnsNewestFirst.find((t) => t.files.length > 0);
    if (latestWithFiles) return latestWithFiles.turn_id;
    if (turnsNewestFirst.length > 0) return turnsNewestFirst[0].turn_id;
    return CUMULATIVE_ID;
  }, [summary, slice.selectedTurnId, turnsNewestFirst]);

  const activeTurn = useMemo(
    () =>
      activeTurnId === CUMULATIVE_ID
        ? null
        : (summary?.turns.find((t) => t.turn_id === activeTurnId) ?? null),
    [summary, activeTurnId]
  );

  const activeFiles = useMemo<TurnFileChangeSummary[]>(() => {
    if (!summary) return [];
    if (activeTurnId === CUMULATIVE_ID) return summary.cumulative_files;
    return activeTurn?.files ?? [];
  }, [summary, activeTurnId, activeTurn]);

  // Keep selectedFilePath synced to available files
  useEffect(() => {
    if (activeFiles.length === 0) {
      setSelectedFilePath(null);
      return;
    }
    setSelectedFilePath((prev) =>
      prev && activeFiles.some((f) => f.path === prev) ? prev : activeFiles[0].path
    );
  }, [activeFiles]);

  // Fetch diff on demand when tab / turn / file / summary.updated_at changes
  useEffect(() => {
    if (!slice.open || !tabId || !selectedFilePath) {
      setDiffState({ loading: false, error: null, data: null });
      return;
    }
    let cancelled = false;
    setDiffState((prev) => ({ loading: true, error: null, data: prev.data }));
    void fetchTurnFileDiff(tabId, activeTurnId, selectedFilePath)
      .then((data) => {
        if (cancelled) return;
        setDiffState({ loading: false, error: null, data });
      })
      .catch((err: unknown) => {
        if (cancelled) return;
        setDiffState({
          loading: false,
          error: err instanceof Error ? err.message : String(err),
          data: null,
        });
      });
    return () => {
      cancelled = true;
    };
  }, [slice.open, tabId, activeTurnId, selectedFilePath, summary?.updated_at, fetchTurnFileDiff]);

  const handleRefresh = useCallback(async () => {
    if (!tabId) return;
    setRefreshing(true);
    try {
      await refreshTurnChanges(tabId);
    } finally {
      setRefreshing(false);
    }
  }, [tabId, refreshTurnChanges]);

  const handleJumpToTurn = useCallback(
    (turn: TurnChangeRecord) => {
      if (!tabId) return;
      requestScrollToMessage(tabId, {
        messageId: turn.user_message_id ?? null,
        turnIndex: turn.turn_index,
      });
      if (variant === "modal") {
        setTurnChangesPanelOpen(false);
      }
    },
    [tabId, requestScrollToMessage, variant, setTurnChangesPanelOpen]
  );

  if (!slice.open) return null;

  const headerActions = (
    <div className="flex shrink-0 items-center gap-1">
      <button
        type="button"
        onClick={() => void handleRefresh()}
        disabled={refreshing || !tabId}
        className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
        title="立即刷新当前轮次文件变更"
      >
        <IconRefresh size={13} className={refreshing ? "animate-spin" : ""} />
      </button>

      {canDock && (
        <button
          type="button"
          onClick={() =>
            setTurnChangesPanelMode(slice.mode === "split" ? "modal" : "split")
          }
          className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
          title={slice.mode === "split" ? "切换为居中大弹窗" : "停靠至右侧分屏"}
        >
          {slice.mode === "split" ? <IconMaximize size={13} /> : <IconPanelRight size={13} />}
        </button>
      )}
    </div>
  );

  const mainContent = !tabId ? (
    <div className="flex flex-1 items-center justify-center p-6 text-xs text-[var(--text-muted)]">
      请先选择一个会话
    </div>
  ) : !summary ? (
    <div className="flex flex-1 items-center justify-center gap-2 p-6 text-xs text-[var(--text-muted)]">
      <IconLoader size={14} className="animate-spin" />
      <span>正在加载会话变更记录…</span>
    </div>
  ) : (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          {/* Turns strip */}
          <div className="shrink-0 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)]/50 px-2.5 py-2">
            <div className="hmux-scroll-x flex items-center gap-1.5 pb-0.5">
              <button
                type="button"
                onClick={() => setTurnChangesSelectedTurnId(CUMULATIVE_ID)}
                className={`inline-flex shrink-0 items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                  activeTurnId === CUMULATIVE_ID
                    ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                    : "border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
                }`}
              >
                <span>会话累计</span>
                <span className="rounded bg-[var(--bg-surface)] px-1 font-mono text-[10px]">
                  {summary.cumulative_files.length}
                </span>
                {(summary.cumulative_additions > 0 || summary.cumulative_deletions > 0) && (
                  <span className="font-mono text-[10px]">
                    <span className="text-emerald-600 dark:text-emerald-400">
                      +{summary.cumulative_additions}
                    </span>
                    <span className="ml-1 text-rose-600 dark:text-rose-400">
                      -{summary.cumulative_deletions}
                    </span>
                  </span>
                )}
              </button>

              {turnsNewestFirst.map((turn) => {
                const isSelected = activeTurnId === turn.turn_id;
                const isRunning = turn.status === "running";
                return (
                  <button
                    key={turn.turn_id}
                    type="button"
                    onClick={() => setTurnChangesSelectedTurnId(turn.turn_id)}
                    title={`#${turn.turn_index} · ${turn.prompt_preview || "对话轮次"}`}
                    className={`inline-flex max-w-[220px] shrink-0 items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] transition-colors ${
                      isSelected
                        ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                        : "border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    {isRunning && <IconLoader size={10} className="shrink-0 animate-spin" />}
                    <span className="shrink-0 font-mono font-semibold">#{turn.turn_index}</span>
                    <span className="truncate text-[11px] opacity-90">
                      {turn.prompt_preview || "对话轮次"}
                    </span>
                    <span className="shrink-0 rounded bg-[var(--bg-surface)] px-1 font-mono text-[10px]">
                      {turn.files.length}
                    </span>
                  </button>
                );
              })}
            </div>

            {activeTurn && (
              <div className="mt-1.5 flex items-center justify-between gap-2 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2.5 py-1 text-[11px]">
                <div className="flex min-w-0 items-center gap-2">
                  <span className="shrink-0 font-mono font-semibold text-indigo-500">
                    轮次 #{activeTurn.turn_index}
                  </span>
                  <span className="truncate text-[var(--text-secondary)]">
                    {activeTurn.prompt_preview || "（无 Prompt 预览）"}
                  </span>
                  <span className="hidden shrink-0 font-mono text-[10px] text-[var(--text-muted)] sm:inline">
                    {formatTimeShort(activeTurn.started_at)}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() => handleJumpToTurn(activeTurn)}
                  className="inline-flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium text-indigo-500 transition-colors hover:bg-indigo-500/10"
                  title="滚动对话流定位到本轮消息"
                >
                  <IconArrowUp size={11} />
                  <span>定位对话</span>
                </button>
              </div>
            )}
          </div>

          {/* Main split: File list + Diff viewer */}
          {activeFiles.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center gap-1.5 p-6 text-center text-xs text-[var(--text-muted)]">
              <IconFileDiff size={22} className="opacity-40" />
              <span>
                {activeTurn
                  ? activeTurn.status === "running"
                    ? "本轮尚无文件修改（执行中，可点击右上角刷新）"
                    : "本轮未产生文件修改"
                  : "当前会话暂未记录到文件修改"}
              </span>
            </div>
          ) : (
            <div className="flex min-h-0 flex-1 flex-col overflow-hidden md:flex-row">
              {/* File List */}
              <div className="max-h-44 shrink-0 overflow-y-auto border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)]/60 md:max-h-none md:w-56 md:border-r md:border-b-0 lg:w-64">
                <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-2.5 py-1.5 text-[10px] font-semibold uppercase tracking-wide text-[var(--text-muted)]">
                  <span>修改文件 ({activeFiles.length})</span>
                  <span className="font-mono">
                    <span className="text-emerald-600 dark:text-emerald-400">
                      +
                      {activeTurn
                        ? activeTurn.total_additions
                        : summary.cumulative_additions}
                    </span>
                    <span className="ml-1 text-rose-600 dark:text-rose-400">
                      -
                      {activeTurn
                        ? activeTurn.total_deletions
                        : summary.cumulative_deletions}
                    </span>
                  </span>
                </div>
                <div className="divide-y divide-[var(--border-subtle)]/60">
                  {activeFiles.map((file) => {
                    const selected = selectedFilePath === file.path;
                    const badge = fileStatusBadge(file.status);
                    const dir = getDirname(file.path);
                    return (
                      <button
                        key={file.path}
                        type="button"
                        onClick={() => setSelectedFilePath(file.path)}
                        className={`flex w-full items-start gap-2 px-2.5 py-2 text-left transition-colors ${
                          selected
                            ? "bg-indigo-500/12 text-[var(--text-primary)]"
                            : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]/80"
                        }`}
                        title={file.old_path ? `${file.old_path} → ${file.path}` : file.path}
                      >
                        <span
                          className={`mt-0.5 inline-flex shrink-0 items-center justify-center rounded border px-1 font-mono text-[10px] font-semibold ${badge.className}`}
                        >
                          {badge.short}
                        </span>
                        <div className="min-w-0 flex-1">
                          <div className="truncate font-mono text-[11.5px] font-medium text-[var(--text-primary)]">
                            {getBasename(file.path)}
                          </div>
                          {dir && (
                            <div className="truncate font-mono text-[10px] text-[var(--text-muted)]">
                              {dir}
                            </div>
                          )}
                        </div>
                        <div className="shrink-0 font-mono text-[10px]">
                          {file.is_binary ? (
                            <span className="text-[var(--text-muted)]">BIN</span>
                          ) : (
                            <>
                              {file.additions > 0 && (
                                <span className="text-emerald-600 dark:text-emerald-400">
                                  +{file.additions}
                                </span>
                              )}
                              {file.deletions > 0 && (
                                <span className="ml-1 text-rose-600 dark:text-rose-400">
                                  -{file.deletions}
                                </span>
                              )}
                            </>
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Diff Viewer */}
              <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
                {diffState.loading && !diffState.data ? (
                  <div className="flex flex-1 items-center justify-center gap-2 text-xs text-[var(--text-muted)]">
                    <IconLoader size={14} className="animate-spin" />
                    <span>正在加载 Diff…</span>
                  </div>
                ) : diffState.error ? (
                  <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-xs text-rose-500">
                    <IconAlertTriangle size={18} />
                    <span>{diffState.error}</span>
                  </div>
                ) : diffState.data ? (
                  <UnifiedDiffViewer
                    path={diffState.data.path}
                    oldPath={diffState.data.old_path}
                    status={diffState.data.status}
                    additions={diffState.data.additions}
                    deletions={diffState.data.deletions}
                    isBinary={diffState.data.is_binary}
                    truncated={diffState.data.truncated}
                    language={diffState.data.language}
                    unifiedDiff={diffState.data.unified_diff}
                    snapshotText={diffState.data.snapshot_text}
                    snapshotTruncated={diffState.data.snapshot_truncated}
                    snapshotLabel={activeTurn ? `轮次 #${activeTurn.turn_index} 快照` : "累计快照"}
                    onOpenCurrentFile={
                      diffState.data.status !== "deleted"
                        ? () =>
                            openFilePreview({
                              path: diffState.data!.path,
                              baseDir: slice.sessionCwd,
                              label: getBasename(diffState.data!.path),
                            })
                        : undefined
                    }
                  />
                ) : null}
              </div>
            </div>
          )}
        </div>
  );

  if (variant === "modal") {
    return (
      <Modal
        onClose={() => setTurnChangesPanelOpen(false)}
        title="每轮文件变更"
        description={
          slice.sessionAgentName
            ? `${slice.sessionAgentName}${summary ? ` · ${summary.tracking_mode === "git_snapshot" ? "Git 快照" : "ACP Diff"}` : ""}`
            : undefined
        }
        icon={<IconFileDiff size={16} className="text-indigo-500" />}
        size="xl"
        className="sm:max-w-[74rem] sm:h-[86dvh]"
        bodyClassName="!p-0 flex flex-col overflow-hidden"
        headerActions={headerActions}
      >
        {mainContent}
      </Modal>
    );
  }

  return (
    <section
      aria-label="每轮文件变更面板"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--bg-panel)]"
    >
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-3 py-2 select-none">
        <div className="flex min-w-0 items-center gap-2">
          <IconFileDiff size={15} className="shrink-0 text-indigo-500" />
          <span className="truncate text-xs font-semibold text-[var(--text-primary)]">
            每轮文件变更
          </span>
          {slice.sessionAgentName && (
            <span className="hidden truncate rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 text-[10px] text-[var(--text-muted)] sm:inline">
              {slice.sessionAgentName}
            </span>
          )}
          {summary && (
            <span
              className={`shrink-0 rounded border px-1.5 py-0.5 text-[10px] font-medium ${
                summary.tracking_mode === "git_snapshot"
                  ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-600 dark:text-emerald-300"
                  : "border-sky-500/30 bg-sky-500/10 text-sky-600 dark:text-sky-300"
              }`}
              title={
                summary.tracking_mode === "git_snapshot"
                  ? "由后端按轮次抓取 Git 工作区快照精确计算"
                  : "按 ACP tool_call Diff 事件聚合"
              }
            >
              {summary.tracking_mode === "git_snapshot" ? "Git 快照" : "ACP Diff"}
            </span>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {headerActions}
          <button
            type="button"
            onClick={() => setTurnChangesPanelOpen(false)}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
            title="关闭变更面板"
            aria-label="关闭变更面板"
          >
            <IconX size={14} />
          </button>
        </div>
      </div>
      {mainContent}
    </section>
  );
};

export default TurnChangesPanel;
