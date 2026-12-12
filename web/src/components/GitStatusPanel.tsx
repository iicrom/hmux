import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  shallowEqual,
  useHubActions,
  useHubSelector,
  type HubState,
} from "../store/hubStore";
import type {
  GitCommitDetailResponse,
  GitCommitSummary,
  GitDiffDetailResponse,
  GitDiffScope,
  GitStatusFile,
  GitStatusResponse,
} from "../types/protocol";
import { getBasename, getDirname } from "../utils/fileLinks";
import {
  IconAlertTriangle,
  IconGitBranch,
  IconGitCommit,
  IconLoader,
  IconMaximize,
  IconPanelRight,
  IconRefresh,
  IconX,
} from "./Icons";
import { Modal } from "./Modal";
import { UnifiedDiffViewer, fileStatusBadge } from "./UnifiedDiffViewer";

interface GitPanelSlice {
  open: boolean;
  mode: HubState["gitPanelMode"];
  tabId: string | null;
  status: GitStatusResponse | null;
  sessionCwd: string | null;
}

const selectGitPanelSlice = (s: HubState): GitPanelSlice => {
  const effectiveTabId =
    (s.gitPanelTabId && s.sessions[s.gitPanelTabId] ? s.gitPanelTabId : null) ?? s.activeTabId;
  const session = effectiveTabId ? s.sessions[effectiveTabId] : undefined;
  return {
    open: s.gitPanelOpen,
    mode: s.gitPanelMode,
    tabId: effectiveTabId,
    status: effectiveTabId ? (s.gitStatusByTab[effectiveTabId] ?? null) : null,
    sessionCwd: session?.cwd ?? null,
  };
};

interface StatusSelection {
  path: string;
  scope: GitDiffScope;
}

export interface GitStatusPanelProps {
  variant: "split" | "modal";
  canDock: boolean;
}

export const GitStatusPanel: React.FC<GitStatusPanelProps> = ({ variant, canDock }) => {
  const slice = useHubSelector(selectGitPanelSlice, shallowEqual);
  const {
    fetchGitStatus,
    fetchGitFileDiff,
    fetchGitLog,
    fetchGitCommitDetail,
    fetchGitCommitFileDiff,
    setGitPanelOpen,
    setGitPanelMode,
    openFilePreview,
  } = useHubActions();

  const [viewTab, setViewTab] = useState<"status" | "commits">("status");
  const [refreshing, setRefreshing] = useState(false);

  // Working tree state
  const [selectedWorkFile, setSelectedWorkFile] = useState<StatusSelection | null>(null);
  const [workDiff, setWorkDiff] = useState<{
    loading: boolean;
    error: string | null;
    data: GitDiffDetailResponse | null;
  }>({ loading: false, error: null, data: null });

  // Commits state
  const [commits, setCommits] = useState<GitCommitSummary[]>([]);
  const [commitsLoading, setCommitsLoading] = useState(false);
  const [commitsError, setCommitsError] = useState<string | null>(null);
  const [selectedOid, setSelectedOid] = useState<string | null>(null);
  const [commitDetail, setCommitDetail] = useState<GitCommitDetailResponse | null>(null);
  const [commitDetailLoading, setCommitDetailLoading] = useState(false);
  const [selectedCommitFile, setSelectedCommitFile] = useState<string | null>(null);
  const [commitFileDiff, setCommitFileDiff] = useState<{
    loading: boolean;
    error: string | null;
    data: GitDiffDetailResponse | null;
  }>({ loading: false, error: null, data: null });

  const tabId = slice.tabId;
  const gitStatus = slice.status;
  const repoRoot = gitStatus?.repo_root ?? slice.sessionCwd;

  const loadCommits = useCallback(
    async (targetTabId: string) => {
      setCommitsLoading(true);
      setCommitsError(null);
      try {
        const res = await fetchGitLog(targetTabId, 40);
        setCommits(res.commits);
        setSelectedOid((prev) =>
          prev && res.commits.some((c) => c.oid === prev) ? prev : (res.commits[0]?.oid ?? null)
        );
      } catch (err: unknown) {
        setCommitsError(err instanceof Error ? err.message : String(err));
      } finally {
        setCommitsLoading(false);
      }
    },
    [fetchGitLog]
  );

  // Fetch status when panel opens or tab changes
  useEffect(() => {
    if (!slice.open || !tabId) return;
    void fetchGitStatus(tabId);
    if (viewTab === "commits") {
      void loadCommits(tabId);
    }
  }, [slice.open, tabId, viewTab, fetchGitStatus, loadCommits]);

  const statusGroups = useMemo(() => {
    if (!gitStatus) return [];
    const groups: Array<{ key: GitDiffScope; label: string; files: GitStatusFile[] }> = [];
    if (gitStatus.conflicted.length > 0) {
      groups.push({ key: "conflicted", label: "冲突 (Conflicted)", files: gitStatus.conflicted });
    }
    if (gitStatus.staged.length > 0) {
      groups.push({ key: "staged", label: "已暂存 (Staged)", files: gitStatus.staged });
    }
    if (gitStatus.unstaged.length > 0) {
      groups.push({ key: "unstaged", label: "未暂存 (Unstaged)", files: gitStatus.unstaged });
    }
    if (gitStatus.untracked.length > 0) {
      groups.push({ key: "untracked", label: "未跟踪 (Untracked)", files: gitStatus.untracked });
    }
    return groups;
  }, [gitStatus]);

  // Keep selectedWorkFile valid
  useEffect(() => {
    const allFiles = statusGroups.flatMap((g) => g.files);
    if (allFiles.length === 0) {
      setSelectedWorkFile(null);
      return;
    }
    setSelectedWorkFile((prev) => {
      if (prev && allFiles.some((f) => f.path === prev.path && f.scope === prev.scope)) {
        return prev;
      }
      return { path: allFiles[0].path, scope: allFiles[0].scope };
    });
  }, [statusGroups]);

  // Fetch diff for selected working-tree file
  useEffect(() => {
    if (!slice.open || viewTab !== "status" || !tabId || !selectedWorkFile) {
      setWorkDiff({ loading: false, error: null, data: null });
      return;
    }
    let cancelled = false;
    setWorkDiff((prev) => ({ loading: true, error: null, data: prev.data }));
    void fetchGitFileDiff(tabId, selectedWorkFile.path, selectedWorkFile.scope)
      .then((data) => {
        if (!cancelled) setWorkDiff({ loading: false, error: null, data });
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setWorkDiff({
            loading: false,
            error: err instanceof Error ? err.message : String(err),
            data: null,
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [
    slice.open,
    viewTab,
    tabId,
    selectedWorkFile,
    gitStatus?.checked_at,
    fetchGitFileDiff,
  ]);

  // Fetch commit detail when selectedOid changes
  useEffect(() => {
    if (!slice.open || viewTab !== "commits" || !tabId || !selectedOid) {
      setCommitDetail(null);
      setSelectedCommitFile(null);
      return;
    }
    let cancelled = false;
    setCommitDetailLoading(true);
    void fetchGitCommitDetail(tabId, selectedOid)
      .then((detail) => {
        if (cancelled) return;
        setCommitDetail(detail);
        setSelectedCommitFile(detail.files[0]?.path ?? null);
      })
      .catch(() => {
        if (!cancelled) {
          setCommitDetail(null);
          setSelectedCommitFile(null);
        }
      })
      .finally(() => {
        if (!cancelled) setCommitDetailLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [slice.open, viewTab, tabId, selectedOid, fetchGitCommitDetail]);

  // Fetch commit file diff
  useEffect(() => {
    if (!slice.open || viewTab !== "commits" || !tabId || !selectedOid || !selectedCommitFile) {
      setCommitFileDiff({ loading: false, error: null, data: null });
      return;
    }
    let cancelled = false;
    setCommitFileDiff((prev) => ({ loading: true, error: null, data: prev.data }));
    void fetchGitCommitFileDiff(tabId, selectedOid, selectedCommitFile)
      .then((data) => {
        if (!cancelled) setCommitFileDiff({ loading: false, error: null, data });
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setCommitFileDiff({
            loading: false,
            error: err instanceof Error ? err.message : String(err),
            data: null,
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [slice.open, viewTab, tabId, selectedOid, selectedCommitFile, fetchGitCommitFileDiff]);

  const handleRefresh = useCallback(async () => {
    if (!tabId) return;
    setRefreshing(true);
    try {
      await fetchGitStatus(tabId);
      if (viewTab === "commits") {
        await loadCommits(tabId);
      }
    } finally {
      setRefreshing(false);
    }
  }, [tabId, viewTab, fetchGitStatus, loadCommits]);

  if (!slice.open) return null;

  const headerActions = (
    <div className="flex shrink-0 items-center gap-1">
      <button
        type="button"
        onClick={() => void handleRefresh()}
        disabled={refreshing || !tabId}
        className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
        title="刷新 Git 状态与提交历史"
      >
        <IconRefresh size={13} className={refreshing ? "animate-spin" : ""} />
      </button>
      {canDock && (
        <button
          type="button"
          onClick={() => setGitPanelMode(slice.mode === "split" ? "modal" : "split")}
          className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
          title={slice.mode === "split" ? "切换为居中大弹窗" : "停靠至右侧分屏"}
        >
          {slice.mode === "split" ? <IconMaximize size={13} /> : <IconPanelRight size={13} />}
        </button>
      )}
    </div>
  );

  const mainContent = (
    <>
      {/* Sub-header: HEAD summary + Tab switcher */}
      {gitStatus?.is_git_repo && (
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)]/50 px-3 py-1.5 text-[11px]">
          <div className="flex rounded-md border border-[var(--border-default)] bg-[var(--bg-panel)] p-0.5">
            <button
              type="button"
              onClick={() => setViewTab("status")}
              className={`inline-flex items-center gap-1.5 rounded px-2 py-0.5 text-[11px] font-medium transition-colors ${
                viewTab === "status"
                  ? "bg-indigo-600 text-white"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              <span>工作区变更</span>
              <span className="font-mono text-[10px] opacity-85">{gitStatus.total_dirty}</span>
            </button>
            <button
              type="button"
              onClick={() => setViewTab("commits")}
              className={`inline-flex items-center gap-1.5 rounded px-2 py-0.5 text-[11px] font-medium transition-colors ${
                viewTab === "commits"
                  ? "bg-indigo-600 text-white"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              <IconGitCommit size={12} />
              <span>近期提交</span>
            </button>
          </div>

          {gitStatus.head_short_oid && (
            <div
              className="flex min-w-0 items-center gap-1.5 text-[10.5px] text-[var(--text-muted)]"
              title={gitStatus.head_subject ?? undefined}
            >
              <span className="shrink-0 rounded bg-[var(--bg-panel)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-secondary)]">
                {gitStatus.head_short_oid}
              </span>
              {gitStatus.head_subject && (
                <span className="max-w-[240px] truncate">{gitStatus.head_subject}</span>
              )}
            </div>
          )}
        </div>
      )}

      {/* Content */}
      {!tabId ? (
        <div className="flex flex-1 items-center justify-center p-6 text-xs text-[var(--text-muted)]">
          请先选择一个会话
        </div>
      ) : !gitStatus ? (
        <div className="flex flex-1 items-center justify-center gap-2 p-6 text-xs text-[var(--text-muted)]">
          <IconLoader size={14} className="animate-spin" />
          <span>正在读取 Git 状态…</span>
        </div>
      ) : !gitStatus.is_git_repo ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center text-xs text-[var(--text-muted)]">
          <IconGitBranch size={22} className="opacity-40" />
          <span>当前会话目录不是 Git 仓库</span>
          {slice.sessionCwd && (
            <span className="font-mono text-[11px] opacity-75">{slice.sessionCwd}</span>
          )}
        </div>
      ) : viewTab === "status" ? (
        statusGroups.length === 0 ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center text-xs text-[var(--text-muted)]">
            <IconGitBranch size={22} className="text-emerald-500 opacity-70" />
            <span className="font-medium text-[var(--text-secondary)]">工作区干净，无未提交改动</span>
            <button
              type="button"
              onClick={() => setViewTab("commits")}
              className="hmux-btn hmux-btn-sm hmux-btn-secondary mt-1"
            >
              <IconGitCommit size={12} />
              <span>查看近期提交记录</span>
            </button>
          </div>
        ) : (
          <div className="flex min-h-0 flex-1 flex-col overflow-hidden md:flex-row">
            {/* Grouped status file list */}
            <div className="max-h-48 shrink-0 overflow-y-auto border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)]/60 md:max-h-none md:w-56 md:border-r md:border-b-0 lg:w-64">
              {statusGroups.map((group) => (
                <div key={group.key}>
                  <div className="sticky top-0 z-10 flex items-center justify-between border-y border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2.5 py-1 text-[10px] font-semibold text-[var(--text-muted)]">
                    <span>{group.label}</span>
                    <span className="font-mono">{group.files.length}</span>
                  </div>
                  <div className="divide-y divide-[var(--border-subtle)]/50">
                    {group.files.map((f) => {
                      const selected =
                        selectedWorkFile?.path === f.path && selectedWorkFile?.scope === f.scope;
                      const badge = fileStatusBadge(f.status);
                      const dir = getDirname(f.path);
                      return (
                        <button
                          key={`${f.scope}:${f.path}`}
                          type="button"
                          onClick={() => setSelectedWorkFile({ path: f.path, scope: f.scope })}
                          className={`flex w-full items-start gap-2 px-2.5 py-1.5 text-left transition-colors ${
                            selected
                              ? "bg-indigo-500/12 text-[var(--text-primary)]"
                              : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]/70"
                          }`}
                          title={f.old_path ? `${f.old_path} → ${f.path}` : f.path}
                        >
                          <span
                            className={`mt-0.5 inline-flex shrink-0 items-center justify-center rounded border px-1 font-mono text-[10px] font-semibold ${badge.className}`}
                          >
                            {badge.short}
                          </span>
                          <div className="min-w-0 flex-1">
                            <div className="truncate font-mono text-[11.5px] font-medium text-[var(--text-primary)]">
                              {getBasename(f.path)}
                            </div>
                            {dir && (
                              <div className="truncate font-mono text-[10px] text-[var(--text-muted)]">
                                {dir}
                              </div>
                            )}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </div>
              ))}
            </div>

            {/* Diff detail */}
            <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
              {workDiff.loading && !workDiff.data ? (
                <div className="flex flex-1 items-center justify-center gap-2 text-xs text-[var(--text-muted)]">
                  <IconLoader size={14} className="animate-spin" />
                  <span>正在加载 Git Diff…</span>
                </div>
              ) : workDiff.error ? (
                <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-xs text-rose-500">
                  <IconAlertTriangle size={18} />
                  <span>{workDiff.error}</span>
                </div>
              ) : workDiff.data ? (
                <UnifiedDiffViewer
                  path={workDiff.data.path}
                  oldPath={workDiff.data.old_path}
                  status={workDiff.data.status}
                  additions={workDiff.data.additions}
                  deletions={workDiff.data.deletions}
                  isBinary={workDiff.data.is_binary}
                  truncated={workDiff.data.truncated}
                  language={workDiff.data.language}
                  unifiedDiff={workDiff.data.unified_diff}
                  snapshotText={workDiff.data.full_text}
                  snapshotTruncated={workDiff.data.full_text_truncated}
                  snapshotLabel={
                    selectedWorkFile?.scope === "staged" ? "暂存内容" : "完整文件"
                  }
                  onOpenCurrentFile={
                    workDiff.data.status !== "deleted"
                      ? () =>
                          openFilePreview({
                            path: workDiff.data!.path,
                            baseDir: repoRoot,
                            label: getBasename(workDiff.data!.path),
                          })
                      : undefined
                  }
                />
              ) : null}
            </div>
          </div>
        )
      ) : (
        /* Recent Commits View */
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden md:flex-row">
          {/* Left column: Commits + selected commit files */}
          <div className="flex max-h-60 shrink-0 flex-col overflow-hidden border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)]/60 md:max-h-none md:w-64 md:border-r md:border-b-0 lg:w-72">
            {/* Commits list */}
            <div className="min-h-0 flex-1 overflow-y-auto border-b border-[var(--border-subtle)]">
              <div className="sticky top-0 z-10 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2.5 py-1 text-[10px] font-semibold text-[var(--text-muted)]">
                近期提交 ({commits.length})
              </div>
              {commitsLoading && commits.length === 0 ? (
                <div className="flex items-center justify-center gap-2 p-4 text-xs text-[var(--text-muted)]">
                  <IconLoader size={13} className="animate-spin" />
                  <span>加载提交历史…</span>
                </div>
              ) : commitsError ? (
                <div className="p-3 text-xs text-rose-500">{commitsError}</div>
              ) : commits.length === 0 ? (
                <div className="p-4 text-center text-xs text-[var(--text-muted)]">暂无提交记录</div>
              ) : (
                <div className="divide-y divide-[var(--border-subtle)]/50">
                  {commits.map((c) => {
                    const selected = selectedOid === c.oid;
                    return (
                      <button
                        key={c.oid}
                        type="button"
                        onClick={() => setSelectedOid(c.oid)}
                        className={`flex w-full flex-col gap-0.5 px-2.5 py-2 text-left transition-colors ${
                          selected
                            ? "bg-indigo-500/12 text-[var(--text-primary)]"
                            : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]/70"
                        }`}
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span className="font-mono text-[10.5px] font-semibold text-indigo-500">
                            {c.short_oid}
                          </span>
                          <span className="truncate text-[10px] text-[var(--text-muted)]">
                            {c.relative_time}
                          </span>
                        </div>
                        <div className="truncate text-[11.5px] font-medium text-[var(--text-primary)]">
                          {c.subject}
                        </div>
                        <div className="flex items-center justify-between gap-2 text-[10px] text-[var(--text-muted)]">
                          <span className="truncate">{c.author_name}</span>
                          {c.files_changed > 0 && (
                            <span className="shrink-0 font-mono">
                              {c.files_changed}f{" "}
                              <span className="text-emerald-600 dark:text-emerald-400">
                                +{c.insertions}
                              </span>{" "}
                              <span className="text-rose-600 dark:text-rose-400">
                                -{c.deletions}
                              </span>
                            </span>
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            {/* Selected commit files */}
            <div className="max-h-48 shrink-0 overflow-y-auto md:max-h-[45%]">
              <div className="sticky top-0 z-10 flex items-center justify-between border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2.5 py-1 text-[10px] font-semibold text-[var(--text-muted)]">
                <span>提交文件 ({commitDetail?.files.length ?? 0})</span>
                {commitDetail && (
                  <span className="font-mono">
                    <span className="text-emerald-600 dark:text-emerald-400">
                      +{commitDetail.total_additions}
                    </span>
                    <span className="ml-1 text-rose-600 dark:text-rose-400">
                      -{commitDetail.total_deletions}
                    </span>
                  </span>
                )}
              </div>
              {commitDetailLoading ? (
                <div className="flex items-center justify-center gap-1.5 p-3 text-[11px] text-[var(--text-muted)]">
                  <IconLoader size={12} className="animate-spin" />
                  <span>加载文件…</span>
                </div>
              ) : (
                <div className="divide-y divide-[var(--border-subtle)]/50">
                  {(commitDetail?.files ?? []).map((f) => {
                    const selected = selectedCommitFile === f.path;
                    const badge = fileStatusBadge(f.status);
                    return (
                      <button
                        key={f.path}
                        type="button"
                        onClick={() => setSelectedCommitFile(f.path)}
                        className={`flex w-full items-center gap-2 px-2.5 py-1.5 text-left transition-colors ${
                          selected
                            ? "bg-indigo-500/12 text-[var(--text-primary)]"
                            : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]/70"
                        }`}
                        title={f.path}
                      >
                        <span
                          className={`inline-flex shrink-0 items-center justify-center rounded border px-1 font-mono text-[10px] font-semibold ${badge.className}`}
                        >
                          {badge.short}
                        </span>
                        <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-[var(--text-primary)]">
                          {getBasename(f.path)}
                        </span>
                        <span className="shrink-0 font-mono text-[10px]">
                          {f.additions > 0 && (
                            <span className="text-emerald-600 dark:text-emerald-400">
                              +{f.additions}
                            </span>
                          )}
                          {f.deletions > 0 && (
                            <span className="ml-1 text-rose-600 dark:text-rose-400">
                              -{f.deletions}
                            </span>
                          )}
                        </span>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          </div>

          {/* Right column: Commit file diff */}
          <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
            {commitFileDiff.loading && !commitFileDiff.data ? (
              <div className="flex flex-1 items-center justify-center gap-2 text-xs text-[var(--text-muted)]">
                <IconLoader size={14} className="animate-spin" />
                <span>正在加载 Commit Diff…</span>
              </div>
            ) : commitFileDiff.error ? (
              <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-xs text-rose-500">
                <IconAlertTriangle size={18} />
                <span>{commitFileDiff.error}</span>
              </div>
            ) : commitFileDiff.data ? (
              <UnifiedDiffViewer
                path={commitFileDiff.data.path}
                oldPath={commitFileDiff.data.old_path}
                status={commitFileDiff.data.status}
                additions={commitFileDiff.data.additions}
                deletions={commitFileDiff.data.deletions}
                isBinary={commitFileDiff.data.is_binary}
                truncated={commitFileDiff.data.truncated}
                language={commitFileDiff.data.language}
                unifiedDiff={commitFileDiff.data.unified_diff}
                snapshotText={commitFileDiff.data.full_text}
                snapshotTruncated={commitFileDiff.data.full_text_truncated}
                snapshotLabel="该提交版本"
                onOpenCurrentFile={
                  commitFileDiff.data.status !== "deleted"
                    ? () =>
                        openFilePreview({
                          path: commitFileDiff.data!.path,
                          baseDir: repoRoot,
                          label: getBasename(commitFileDiff.data!.path),
                        })
                    : undefined
                }
              />
            ) : (
              <div className="flex flex-1 items-center justify-center p-6 text-xs text-[var(--text-muted)]">
                选择左侧提交与文件查看改动内容
              </div>
            )}
          </div>
        </div>
      )}
    </>
  );

  if (variant === "modal") {
    return (
      <Modal
        onClose={() => setGitPanelOpen(false)}
        title="Git 状态"
        description={
          gitStatus?.is_git_repo && gitStatus.branch
            ? `${gitStatus.branch}${gitStatus.ahead > 0 ? ` ↑${gitStatus.ahead}` : ""}${gitStatus.behind > 0 ? ` ↓${gitStatus.behind}` : ""}`
            : slice.sessionCwd ?? undefined
        }
        icon={<IconGitBranch size={16} className="text-emerald-500" />}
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
      aria-label="Git 状态面板"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--bg-panel)]"
    >
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-3 py-2 select-none">
        <div className="flex min-w-0 items-center gap-2">
          <IconGitBranch size={15} className="shrink-0 text-emerald-500" />
          <span className="truncate text-xs font-semibold text-[var(--text-primary)]">
            Git 状态
          </span>
          {gitStatus?.is_git_repo && gitStatus.branch && (
            <span className="inline-flex max-w-[160px] items-center gap-1 truncate rounded border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 font-mono text-[10.5px] font-medium text-emerald-600 dark:text-emerald-300">
              <span className="truncate">{gitStatus.branch}</span>
            </span>
          )}
          {gitStatus?.is_git_repo && (gitStatus.ahead > 0 || gitStatus.behind > 0) && (
            <span className="shrink-0 rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-secondary)]">
              {gitStatus.ahead > 0 ? `↑${gitStatus.ahead}` : ""}
              {gitStatus.ahead > 0 && gitStatus.behind > 0 ? " " : ""}
              {gitStatus.behind > 0 ? `↓${gitStatus.behind}` : ""}
            </span>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {headerActions}
          <button
            type="button"
            onClick={() => setGitPanelOpen(false)}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
            title="关闭 Git 状态面板"
            aria-label="关闭 Git 状态面板"
          >
            <IconX size={14} />
          </button>
        </div>
      </div>
      {mainContent}
    </section>
  );
};

export default GitStatusPanel;
