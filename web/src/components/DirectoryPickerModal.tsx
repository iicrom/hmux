import React, { useCallback, useEffect, useMemo, useState } from "react";
import { useHub } from "../store/hubStore";
import type { FsBrowseResponse } from "../types/protocol";
import {
  IconArrowUp,
  IconCheck,
  IconChevronRight,
  IconFolder,
  IconFolderPlus,
  IconNetwork,
  IconSearch,
  IconX,
} from "./Icons";

interface DirectoryPickerModalProps {
  open: boolean;
  initialPath?: string;
  onClose: () => void;
  onSelect: (path: string) => void;
}

export const DirectoryPickerModal: React.FC<DirectoryPickerModalProps> = ({
  open,
  initialPath,
  onClose,
  onSelect,
}) => {
  const { state } = useHub();

  const [browseData, setBrowseData] = useState<FsBrowseResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [filterQuery, setFilterQuery] = useState("");

  // Optional direct path jump mode inside dialog
  const [editingPath, setEditingPath] = useState(false);
  const [pathDraft, setPathDraft] = useState("");

  // Create new folder state
  const [creatingFolder, setCreatingFolder] = useState(false);
  const [newFolderName, setNewFolderName] = useState("");
  const [mkdirLoading, setMkdirLoading] = useState(false);

  const loadDirectory = useCallback(
    async (targetPath?: string, hidden = showHidden) => {
      setLoading(true);
      setError(null);
      try {
        const params = new URLSearchParams();
        if (targetPath && targetPath.trim()) {
          params.set("path", targetPath.trim());
        }
        if (hidden) {
          params.set("show_hidden", "true");
        }
        const res = await fetch(`/api/fs/browse?${params.toString()}`);
        const body = (await res.json()) as FsBrowseResponse & { error?: string };
        if (!res.ok) {
          throw new Error(body.error ?? `无法访问目录 (${res.status})`);
        }
        setBrowseData(body);
        setPathDraft(body.current_path);
        setFilterQuery("");
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        setLoading(false);
      }
    },
    [showHidden]
  );

  useEffect(() => {
    if (!open) return;
    setEditingPath(false);
    setCreatingFolder(false);
    setNewFolderName("");
    const startPath = initialPath?.trim() || state.recentCwds[0] || "";
    void loadDirectory(startPath, showHidden);
    // Intentionally only trigger when modal opens
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  const filteredEntries = useMemo(() => {
    const entries = browseData?.entries ?? [];
    const q = filterQuery.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter((e) => e.name.toLowerCase().includes(q));
  }, [browseData, filterQuery]);

  if (!open) return null;

  const handleToggleHidden = () => {
    const next = !showHidden;
    setShowHidden(next);
    void loadDirectory(browseData?.current_path, next);
  };

  const handleJumpPath = (e: React.FormEvent) => {
    e.preventDefault();
    setEditingPath(false);
    if (pathDraft.trim()) {
      void loadDirectory(pathDraft.trim(), showHidden);
    }
  };

  const handleCreateFolder = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!browseData || !newFolderName.trim()) return;
    setMkdirLoading(true);
    setError(null);
    try {
      const res = await fetch("/api/fs/mkdir", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          parent_path: browseData.current_path,
          name: newFolderName.trim(),
        }),
      });
      const body = (await res.json()) as { path?: string; error?: string };
      if (!res.ok) {
        throw new Error(body.error ?? `新建文件夹失败 (${res.status})`);
      }
      setCreatingFolder(false);
      setNewFolderName("");
      if (body.path) {
        await loadDirectory(body.path, showHidden);
      } else {
        await loadDirectory(browseData.current_path, showHidden);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setMkdirLoading(false);
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-[60] flex items-center justify-center bg-[var(--bg-backdrop)] p-4 backdrop-blur-xs"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="hmux-float flex h-[78vh] max-h-[680px] w-full max-w-3xl flex-col overflow-hidden rounded-2xl border"
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex h-7 w-7 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-500">
              <IconFolder size={15} />
            </span>
            <div>
              <h3 className="text-sm font-bold text-[var(--text-primary)]">
                选择项目工作目录
              </h3>
              <p className="text-[11px] text-[var(--text-muted)]">
                浏览本机文件夹或从快捷位置进入目标项目目录
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
          >
            <IconX size={16} />
          </button>
        </div>

        {/* Navigation & Breadcrumb Toolbar */}
        <div className="space-y-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-4 py-2.5">
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={!browseData?.parent_path || loading}
              onClick={() =>
                browseData?.parent_path && void loadDirectory(browseData.parent_path)
              }
              className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] disabled:opacity-40"
              title="返回上一级目录"
            >
              <IconArrowUp size={14} />
            </button>

            {editingPath ? (
              <form onSubmit={handleJumpPath} className="flex flex-1 items-center gap-1.5">
                <input
                  type="text"
                  autoFocus
                  value={pathDraft}
                  onChange={(e) => setPathDraft(e.target.value)}
                  className="hmux-input flex-1 rounded-lg border px-2.5 py-1 font-mono text-xs"
                  placeholder="/Volumes/..."
                />
                <button
                  type="submit"
                  className="rounded-lg bg-indigo-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-indigo-500"
                >
                  跳转
                </button>
                <button
                  type="button"
                  onClick={() => setEditingPath(false)}
                  className="rounded-lg border border-[var(--border-default)] px-2 py-1 text-xs text-[var(--text-secondary)]"
                >
                  取消
                </button>
              </form>
            ) : (
              <div
                onDoubleClick={() => setEditingPath(true)}
                className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1 text-xs"
                title="双击可输入路径直接跳转"
              >
                {(browseData?.breadcrumbs ?? []).map((crumb, idx) => (
                  <React.Fragment key={crumb.path}>
                    {idx > 0 && (
                      <IconChevronRight
                        size={12}
                        className="shrink-0 text-[var(--text-muted)]"
                      />
                    )}
                    <button
                      type="button"
                      onClick={() => void loadDirectory(crumb.path)}
                      className={`shrink-0 rounded px-1.5 py-0.5 font-mono text-[11px] transition-colors hover:bg-[var(--bg-surface)] ${
                        idx === (browseData?.breadcrumbs.length ?? 0) - 1
                          ? "font-semibold text-[var(--text-primary)]"
                          : "text-[var(--text-muted)]"
                      }`}
                    >
                      {crumb.name}
                    </button>
                  </React.Fragment>
                ))}
              </div>
            )}

            <button
              type="button"
              onClick={() => setEditingPath((v) => !v)}
              className="shrink-0 rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-1.5 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
              title="输入路径跳转"
            >
              路径跳转
            </button>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="relative flex-1">
              <IconSearch
                size={13}
                className="pointer-events-none absolute top-2 left-2.5 text-[var(--text-muted)]"
              />
              <input
                type="text"
                value={filterQuery}
                onChange={(e) => setFilterQuery(e.target.value)}
                placeholder="筛选当前目录下的子文件夹..."
                className="hmux-input w-full rounded-lg border py-1 pr-7 pl-8 text-xs"
              />
              {filterQuery && (
                <button
                  type="button"
                  onClick={() => setFilterQuery("")}
                  className="absolute top-1.5 right-2 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                >
                  <IconX size={12} />
                </button>
              )}
            </div>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={handleToggleHidden}
                className={`rounded-lg border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                  showHidden
                    ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                    : "border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                }`}
              >
                显示隐藏目录
              </button>

              <button
                type="button"
                onClick={() => {
                  setCreatingFolder((v) => !v);
                  setNewFolderName("");
                }}
                className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
              >
                <IconFolderPlus size={12} />
                <span>新建文件夹</span>
              </button>
            </div>
          </div>

          {creatingFolder && (
            <form
              onSubmit={(e) => void handleCreateFolder(e)}
              className="flex items-center gap-2 rounded-xl border border-indigo-500/30 bg-indigo-500/[0.06] px-3 py-2"
            >
              <IconFolderPlus size={14} className="shrink-0 text-indigo-500" />
              <input
                type="text"
                autoFocus
                value={newFolderName}
                onChange={(e) => setNewFolderName(e.target.value)}
                placeholder="输入新文件夹名称..."
                className="hmux-input flex-1 rounded-lg border px-2.5 py-1 text-xs"
              />
              <button
                type="submit"
                disabled={mkdirLoading || !newFolderName.trim()}
                className="rounded-lg bg-indigo-600 px-3 py-1 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-45"
              >
                {mkdirLoading ? "创建中..." : "创建并进入"}
              </button>
              <button
                type="button"
                onClick={() => setCreatingFolder(false)}
                className="rounded-lg px-2 py-1 text-xs text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              >
                取消
              </button>
            </form>
          )}
        </div>

        {/* Main Content: Sidebar Quick Places + Folder List */}
        <div className="flex min-h-0 flex-1 overflow-hidden">
          {/* Quick Shortcuts Sidebar */}
          <aside className="hidden w-52 shrink-0 flex-col overflow-y-auto border-r border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] p-2.5 sm:flex">
            <div className="mb-1.5 px-2 text-[10px] font-semibold tracking-wider text-[var(--text-muted)] uppercase">
              常用位置
            </div>
            <div className="space-y-0.5">
              {(browseData?.roots ?? []).map((root) => {
                const active = browseData?.current_path === root.path;
                return (
                  <button
                    key={root.path}
                    type="button"
                    onClick={() => void loadDirectory(root.path)}
                    className={`flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors ${
                      active
                        ? "bg-[var(--bg-active)] font-semibold text-indigo-600 dark:text-indigo-300"
                        : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
                    }`}
                    title={root.path}
                  >
                    <IconFolder size={13} className="shrink-0 opacity-75" />
                    <span className="truncate">{root.name}</span>
                  </button>
                );
              })}
            </div>

            {state.recentCwds.length > 0 && (
              <>
                <div className="mt-4 mb-1.5 px-2 text-[10px] font-semibold tracking-wider text-[var(--text-muted)] uppercase">
                  最近使用
                </div>
                <div className="space-y-0.5">
                  {state.recentCwds.map((recent) => {
                    const label = recent.split("/").filter(Boolean).pop() || recent;
                    const active = browseData?.current_path === recent;
                    return (
                      <button
                        key={recent}
                        type="button"
                        onClick={() => void loadDirectory(recent)}
                        className={`flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors ${
                          active
                            ? "bg-[var(--bg-active)] font-semibold text-indigo-600 dark:text-indigo-300"
                            : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
                        }`}
                        title={recent}
                      >
                        <IconFolder size={13} className="shrink-0 text-indigo-500/80" />
                        <span className="truncate font-mono text-[11px]">{label}</span>
                      </button>
                    );
                  })}
                </div>
              </>
            )}
          </aside>

          {/* Directory Entries List */}
          <div className="flex-1 overflow-y-auto p-3">
            {error && (
              <div className="mb-2.5 rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
                {error}
              </div>
            )}

            {loading ? (
              <div className="py-12 text-center text-xs text-[var(--text-muted)]">
                正在读取目录内容...
              </div>
            ) : filteredEntries.length === 0 ? (
              <div className="flex flex-col items-center justify-center py-12 text-center">
                <IconFolder size={28} className="mb-2 text-[var(--text-muted)] opacity-40" />
                <div className="text-xs font-medium text-[var(--text-secondary)]">
                  {filterQuery ? "无匹配的子文件夹" : "当前目录下没有子文件夹"}
                </div>
                <p className="mt-1 text-[11px] text-[var(--text-muted)]">
                  可直接点击右下角「选择此目录」使用当前路径
                </p>
              </div>
            ) : (
              <div className="grid grid-cols-1 gap-1 sm:grid-cols-2">
                {filteredEntries.map((entry) => (
                  <button
                    key={entry.path}
                    type="button"
                    onClick={() => void loadDirectory(entry.path)}
                    className="group flex items-center justify-between gap-2 rounded-xl border border-transparent bg-[var(--bg-surface)]/55 px-3 py-2 text-left transition-all hover:border-indigo-500/40 hover:bg-[var(--bg-surface)]"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <IconFolder
                        size={15}
                        className={`shrink-0 ${
                          entry.has_hub_config
                            ? "text-indigo-500"
                            : entry.is_git_repo
                              ? "text-amber-500"
                              : "text-[var(--text-muted)] group-hover:text-indigo-400"
                        }`}
                      />
                      <span className="truncate text-xs font-medium text-[var(--text-primary)]">
                        {entry.name}
                      </span>
                    </div>

                    <div className="flex shrink-0 items-center gap-1">
                      {entry.has_hub_config && (
                        <span className="inline-flex items-center gap-0.5 rounded bg-indigo-500/15 px-1.5 py-0.2 text-[10px] font-medium text-indigo-600 dark:text-indigo-300">
                          <IconNetwork size={9} />
                          <span>协作</span>
                        </span>
                      )}
                      {entry.is_git_repo && (
                        <span className="rounded bg-amber-500/15 px-1.5 py-0.2 font-mono text-[10px] text-amber-600 dark:text-amber-300">
                          git
                        </span>
                      )}
                      <IconChevronRight
                        size={13}
                        className="text-[var(--text-muted)] opacity-0 transition-opacity group-hover:opacity-100"
                      />
                    </div>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>

        {/* Footer: Current Selection & Confirm */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-5 py-3">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)]">
              <span>当前所在目录:</span>
              {browseData?.is_git_repo && (
                <span className="rounded bg-amber-500/15 px-1.5 py-0.2 font-mono text-[10px] text-amber-600 dark:text-amber-300">
                  Git 仓库
                </span>
              )}
              {browseData?.has_hub_config && (
                <span className="inline-flex items-center gap-0.5 rounded bg-indigo-500/15 px-1.5 py-0.2 text-[10px] font-medium text-indigo-600 dark:text-indigo-300">
                  <IconNetwork size={10} />
                  <span>已启用协作</span>
                </span>
              )}
            </div>
            <div
              className="truncate font-mono text-xs font-semibold text-[var(--text-primary)]"
              title={browseData?.current_path}
            >
              {browseData?.current_path ?? "..."}
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel)] px-3.5 py-2 text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
            >
              取消
            </button>
            <button
              type="button"
              disabled={!browseData?.current_path}
              onClick={() => {
                if (browseData?.current_path) {
                  onSelect(browseData.current_path);
                  onClose();
                }
              }}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-xs hover:bg-indigo-500 disabled:opacity-45"
            >
              <IconCheck size={13} />
              <span>选择此目录</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
