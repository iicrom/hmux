import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useHub } from "../store/hubStore";
import type { FsBrowseResponse } from "../types/protocol";
import {
  IconArrowUp,
  IconCheck,
  IconChevronRight,
  IconFolder,
  IconFolderPlus,
  IconNetwork,
  IconRefresh,
  IconSearch,
  IconX,
} from "./Icons";
import { Modal } from "./Modal";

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

  const requestSeqRef = useRef(0);

  const loadDirectory = useCallback(
    async (
      targetPath?: string,
      hidden = showHidden,
      options?: { preserveFilter?: boolean }
    ) => {
      const seq = ++requestSeqRef.current;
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
        const res = await fetch(`/api/fs/browse?${params.toString()}`, {
          cache: "no-store",
        });
        const body = (await res.json()) as FsBrowseResponse & { error?: string };
        if (!res.ok) {
          throw new Error(body.error ?? `无法访问目录 (${res.status})`);
        }
        if (seq !== requestSeqRef.current) return;
        setBrowseData(body);
        setPathDraft(body.current_path);
        if (!options?.preserveFilter) {
          setFilterQuery("");
        }
      } catch (err) {
        if (seq !== requestSeqRef.current) return;
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        if (seq === requestSeqRef.current) {
          setLoading(false);
        }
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
    return () => {
      requestSeqRef.current += 1;
    };
    // Intentionally only trigger when modal opens
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const filteredEntries = useMemo(() => {
    const entries = browseData?.entries ?? [];
    const q = filterQuery.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter((e) => e.name.toLowerCase().includes(q));
  }, [browseData, filterQuery]);

  if (!open) return null;

  const handleRefresh = () => {
    const targetPath =
      browseData?.current_path || initialPath?.trim() || state.recentCwds[0] || "";
    void loadDirectory(targetPath, showHidden, { preserveFilter: true });
  };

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
    <Modal
      onClose={onClose}
      title="选择项目工作目录"
      description="浏览本机文件夹或从快捷位置进入目标项目目录"
      icon={<IconFolder size={15} />}
      size="xl"
      zIndex="nested"
      mobileFullHeight={false}
      className="sm:h-[min(78dvh,680px)]"
      footer={
        <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div className="min-w-0 sm:flex-1">
            <div className="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)]">
              <span>当前所在目录:</span>
              {browseData?.is_git_repo && (
                <span className="hmux-chip border-amber-500/30 bg-amber-500/15 py-0 font-mono text-[10px] text-amber-600 dark:text-amber-300">
                  Git 仓库
                </span>
              )}
              {browseData?.has_hub_config && (
                <span className="hmux-chip border-indigo-500/30 bg-indigo-500/15 py-0 text-[10px] font-medium text-indigo-600 dark:text-indigo-300">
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
              className="hmux-btn hmux-btn-md hmux-btn-secondary flex-1 sm:flex-none"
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
              className="hmux-btn hmux-btn-md hmux-btn-primary flex-1 sm:flex-none"
            >
              <IconCheck size={13} />
              <span>选择此目录</span>
            </button>
          </div>
        </div>
      }
    >
      <div className="flex min-h-0 flex-col gap-3">
        {/* Navigation & Breadcrumb Toolbar */}
        <div className="space-y-2 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] p-2.5">
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={!browseData?.parent_path || loading}
              onClick={() =>
                browseData?.parent_path && void loadDirectory(browseData.parent_path)
              }
              className="hmux-btn hmux-btn-icon hmux-btn-secondary shrink-0"
              title="返回上一级目录"
              aria-label="返回上一级目录"
            >
              <IconArrowUp size={14} />
            </button>

            <button
              type="button"
              disabled={loading}
              onClick={handleRefresh}
              className="hmux-btn hmux-btn-icon hmux-btn-secondary shrink-0"
              title="刷新当前目录"
              aria-label="刷新当前目录"
            >
              <IconRefresh size={14} className={loading ? "animate-spin" : ""} />
            </button>

            {editingPath ? (
              <form
                onSubmit={handleJumpPath}
                className="order-3 flex w-full min-w-0 flex-wrap items-center gap-1.5 sm:order-none sm:w-auto sm:grow"
              >
                <input
                  type="text"
                  autoFocus
                  value={pathDraft}
                  onChange={(e) => setPathDraft(e.target.value)}
                  className="hmux-input min-w-0 grow basis-full rounded-lg border px-2.5 py-1 font-mono text-xs sm:basis-auto"
                  placeholder="/Volumes/..."
                />
                <button type="submit" className="hmux-btn hmux-btn-sm hmux-btn-primary">
                  跳转
                </button>
                <button
                  type="button"
                  onClick={() => setEditingPath(false)}
                  className="hmux-btn hmux-btn-sm hmux-btn-secondary"
                >
                  取消
                </button>
              </form>
            ) : (
              <div
                onDoubleClick={() => setEditingPath(true)}
                className="hmux-scroll-x order-3 flex w-full min-w-0 items-center gap-0.5 rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1 text-xs sm:order-none sm:w-auto sm:grow"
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
              className="hmux-btn hmux-btn-sm hmux-btn-secondary shrink-0"
              title="输入路径跳转"
            >
              路径跳转
            </button>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="relative min-w-0 grow basis-full sm:basis-auto">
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

            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={handleToggleHidden}
                className={`hmux-btn hmux-btn-sm ${
                  showHidden
                    ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 hover:bg-indigo-500/20 dark:text-indigo-300"
                    : "hmux-btn-secondary"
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
                className="hmux-btn hmux-btn-sm hmux-btn-secondary"
              >
                <IconFolderPlus size={12} />
                <span>新建文件夹</span>
              </button>
            </div>
          </div>

          {creatingFolder && (
            <form
              onSubmit={(e) => void handleCreateFolder(e)}
              className="flex flex-wrap items-center gap-2 rounded-xl border border-indigo-500/30 bg-indigo-500/[0.06] px-3 py-2"
            >
              <div className="flex min-w-0 grow basis-full items-center gap-2 sm:basis-auto">
                <IconFolderPlus size={14} className="shrink-0 text-indigo-500" />
                <input
                  type="text"
                  autoFocus
                  value={newFolderName}
                  onChange={(e) => setNewFolderName(e.target.value)}
                  placeholder="输入新文件夹名称..."
                  className="hmux-input min-w-0 grow rounded-lg border px-2.5 py-1 text-xs"
                />
              </div>
              <button
                type="submit"
                disabled={mkdirLoading || !newFolderName.trim()}
                className="hmux-btn hmux-btn-sm hmux-btn-primary"
              >
                {mkdirLoading ? "创建中..." : "创建并进入"}
              </button>
              <button
                type="button"
                onClick={() => setCreatingFolder(false)}
                className="hmux-btn hmux-btn-sm hmux-btn-ghost"
              >
                取消
              </button>
            </form>
          )}
        </div>

        {/* Main Content: Sidebar Quick Places + Folder List */}
        <div className="flex min-h-0 gap-3">
          {/* Quick Shortcuts Sidebar */}
          <aside className="hidden w-52 shrink-0 flex-col rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] p-2.5 md:flex">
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
          <div className="min-w-0 flex-1">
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
                    className="group flex items-center justify-between gap-2 rounded-xl border border-transparent bg-[var(--bg-surface)]/55 px-3 py-2 text-left transition-colors hover:border-indigo-500/40 hover:bg-[var(--bg-surface)]"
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
                        <span className="hmux-chip border-indigo-500/30 bg-indigo-500/15 py-0 text-[10px] font-medium text-indigo-600 dark:text-indigo-300">
                          <IconNetwork size={9} />
                          <span>协作</span>
                        </span>
                      )}
                      {entry.is_git_repo && (
                        <span className="hmux-chip border-amber-500/30 bg-amber-500/15 py-0 font-mono text-[10px] text-amber-600 dark:text-amber-300">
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
      </div>
    </Modal>
  );
};
