import React, {
  Suspense,
  lazy,
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  shallowEqual,
  useHubActions,
  useHubSelector,
  type HubState,
} from "../store/hubStore";
import type {
  FilePreviewTab,
  FsPreviewDirEntry,
  FsPreviewResponse,
} from "../types/protocol";
import {
  buildFsPreviewUrl,
  buildFsRawUrl,
  formatFileSize,
  formatRelativePath,
  getDirname,
} from "../utils/fileLinks";
import {
  IconAlertTriangle,
  IconArrowUp,
  IconCheck,
  IconCode,
  IconCopy,
  IconDownload,
  IconExternalLink,
  IconEye,
  IconFile,
  IconFileCode,
  IconFileText,
  IconFolder,
  IconImage,
  IconLoader,
  IconMaximize,
  IconPanelRight,
  IconRefresh,
  IconWrapText,
  IconX,
  IconZoomIn,
  IconZoomOut,
} from "./Icons";
import { Modal } from "./Modal";

const LazyMarkdownRenderer = lazy(() => import("./MarkdownRenderer"));

interface PreviewSlice {
  open: boolean;
  mode: HubState["filePreviewMode"];
  tabs: FilePreviewTab[];
  activeTabId: string | null;
  approvalCenterOpen: boolean;
  activeSessionCwd: string | null;
}

const selectPreviewSlice = (s: HubState): PreviewSlice => ({
  open: s.filePreviewOpen,
  mode: s.filePreviewMode,
  tabs: s.filePreviewTabs,
  activeTabId: s.activeFilePreviewTabId,
  approvalCenterOpen: s.approvalCenterOpen,
  activeSessionCwd: s.activeTabId ? (s.sessions[s.activeTabId]?.cwd ?? null) : null,
});

function formatTimestamp(ms?: number | null): string | null {
  if (!ms || !Number.isFinite(ms)) return null;
  try {
    return new Date(ms).toLocaleString();
  } catch {
    return null;
  }
}

function getFileIcon(name: string, kind?: FsPreviewResponse["kind"]) {
  if (kind === "directory") return <IconFolder size={13} className="shrink-0 text-amber-500" />;
  if (kind === "image" || kind === "svg") {
    return <IconImage size={13} className="shrink-0 text-emerald-500" />;
  }
  const lower = name.toLowerCase();
  if (lower.endsWith(".md") || lower.endsWith(".markdown") || lower.endsWith(".mdx")) {
    return <IconFileText size={13} className="shrink-0 text-sky-500" />;
  }
  if (
    /\.(ts|tsx|js|jsx|rs|py|go|java|kt|swift|c|cc|cpp|h|hpp|cs|rb|php|sh|bash|zsh|sql|json|yaml|yml|toml|xml|html|css|scss|less|lua|zig|graphql)$/.test(
      lower
    )
  ) {
    return <IconFileCode size={13} className="shrink-0 text-indigo-500" />;
  }
  return <IconFile size={13} className="shrink-0 text-[var(--text-muted)]" />;
}

interface CodeViewerProps {
  text: string;
  language?: string | null;
  filePath: string;
  targetLine?: number | null;
  targetEndLine?: number | null;
  revision: number;
  wordWrap: boolean;
}

const CodeViewer = memo(function CodeViewer({
  text,
  language,
  filePath,
  targetLine,
  targetEndLine,
  revision,
  wordWrap,
}: CodeViewerProps) {
  const [highlightedLines, setHighlightedLines] = useState<string[] | null>(null);
  const [clickedLine, setClickedLine] = useState<number | null>(null);
  const [copiedLine, setCopiedLine] = useState<number | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const plainLines = useMemo(() => text.replace(/\r\n/g, "\n").split("\n"), [text]);

  useEffect(() => {
    let cancelled = false;
    setHighlightedLines(null);
    void import("../utils/syntaxHighlight")
      .then((mod) => {
        if (cancelled) return;
        setHighlightedLines(mod.highlightCodeLines(text, language));
      })
      .catch(() => {
        // Fallback to plain text if dynamic chunk fails
      });
    return () => {
      cancelled = true;
    };
  }, [text, language]);

  useEffect(() => {
    if (!targetLine || targetLine < 1) return;
    const raf = requestAnimationFrame(() => {
      const container = containerRef.current;
      if (!container) return;
      const row = container.querySelector<HTMLElement>(`[data-line="${targetLine}"]`);
      if (row) {
        row.scrollIntoView({ block: "center", behavior: "auto" });
      }
    });
    return () => cancelAnimationFrame(raf);
  }, [targetLine, targetEndLine, revision, text]);

  const activeStart = clickedLine ?? targetLine ?? null;
  const activeEnd = clickedLine ?? targetEndLine ?? targetLine ?? null;

  const handleLineClick = async (lineNum: number) => {
    setClickedLine(lineNum);
    try {
      await navigator.clipboard.writeText(`${filePath}:${lineNum}`);
      setCopiedLine(lineNum);
      setTimeout(() => setCopiedLine((prev) => (prev === lineNum ? null : prev)), 1400);
    } catch {
      // ignore
    }
  };

  const gutterDigits = Math.max(2, String(plainLines.length).length);

  return (
    <div
      ref={containerRef}
      className="hmux-code-preview min-h-0 flex-1 overflow-auto bg-[var(--bg-panel)] font-mono text-[12px] leading-[1.6] select-text"
    >
      <div className={wordWrap ? "w-full py-2" : "min-w-max py-2"}>
        {plainLines.map((plain, idx) => {
          const lineNum = idx + 1;
          const isHighlighted =
            activeStart !== null &&
            activeEnd !== null &&
            lineNum >= activeStart &&
            lineNum <= activeEnd;
          const htmlLine = highlightedLines?.[idx];

          return (
            <div
              key={lineNum}
              data-line={lineNum}
              className={`group flex items-stretch px-2 transition-colors ${
                isHighlighted
                  ? "border-l-2 border-indigo-500 bg-indigo-500/15"
                  : "border-l-2 border-transparent hover:bg-[var(--bg-surface)]/70"
              }`}
            >
              <button
                type="button"
                onClick={() => void handleLineClick(lineNum)}
                title={
                  copiedLine === lineNum
                    ? `已复制 ${filePath}:${lineNum}`
                    : `点击复制位置 ${filePath}:${lineNum}`
                }
                style={{ width: `${gutterDigits + 1.5}ch` }}
                className={`mr-3 shrink-0 cursor-pointer select-none pr-2 text-right font-mono text-[11px] transition-colors ${
                  copiedLine === lineNum
                    ? "font-semibold text-emerald-500"
                    : isHighlighted
                      ? "font-semibold text-indigo-500"
                      : "text-[var(--text-muted)] opacity-60 group-hover:opacity-100"
                }`}
              >
                {lineNum}
              </button>
              {htmlLine !== undefined ? (
                <span
                  className={`flex-1 text-[var(--text-primary)] ${
                    wordWrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"
                  }`}
                  dangerouslySetInnerHTML={{ __html: htmlLine || "&nbsp;" }}
                />
              ) : (
                <span
                  className={`flex-1 text-[var(--text-primary)] ${
                    wordWrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"
                  }`}
                >
                  {plain || "\u00A0"}
                </span>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
});
CodeViewer.displayName = "CodeViewer";

interface ImageViewerProps {
  src: string;
  name: string;
  size: number;
  mimeType: string;
}

const ImageViewer: React.FC<ImageViewerProps> = ({ src, name, size, mimeType }) => {
  const [zoom, setZoom] = useState<"fit" | number>("fit");
  const [naturalSize, setNaturalSize] = useState<{ w: number; h: number } | null>(null);
  const [loadErr, setLoadErr] = useState(false);

  useEffect(() => {
    setZoom("fit");
    setNaturalSize(null);
    setLoadErr(false);
  }, [src]);

  const zoomStep = (delta: number) => {
    setZoom((prev) => {
      const current = prev === "fit" ? 1 : prev;
      const next = Math.max(0.25, Math.min(4, Math.round((current + delta) * 100) / 100));
      return next;
    });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-3 py-1.5 text-[11px] text-[var(--text-muted)] select-none">
        <div className="flex items-center gap-2 font-mono">
          <span>{mimeType}</span>
          <span>·</span>
          <span>{formatFileSize(size)}</span>
          {naturalSize && (
            <>
              <span>·</span>
              <span>
                {naturalSize.w} × {naturalSize.h}px
              </span>
            </>
          )}
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => zoomStep(-0.25)}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
            title="缩小"
          >
            <IconZoomOut size={13} />
          </button>
          <button
            type="button"
            onClick={() => setZoom("fit")}
            className={`rounded px-1.5 py-0.5 text-[11px] font-medium transition-colors ${
              zoom === "fit"
                ? "bg-indigo-500/20 text-indigo-500"
                : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
            }`}
          >
            适应
          </button>
          <button
            type="button"
            onClick={() => setZoom(1)}
            className={`rounded px-1.5 py-0.5 font-mono text-[11px] font-medium transition-colors ${
              zoom === 1
                ? "bg-indigo-500/20 text-indigo-500"
                : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
            }`}
          >
            {zoom === "fit" ? "100%" : `${Math.round(zoom * 100)}%`}
          </button>
          <button
            type="button"
            onClick={() => zoomStep(0.25)}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5"
            title="放大"
          >
            <IconZoomIn size={13} />
          </button>
        </div>
      </div>

      <div className="hmux-checkerboard flex min-h-0 flex-1 items-center justify-center overflow-auto p-4">
        {loadErr ? (
          <div className="flex flex-col items-center gap-2 text-xs text-[var(--text-muted)]">
            <IconAlertTriangle size={20} className="text-amber-500" />
            <span>无法加载图片：{name}</span>
          </div>
        ) : (
          <img
            src={src}
            alt={name}
            onLoad={(e) => {
              const img = e.currentTarget;
              if (img.naturalWidth > 0 && img.naturalHeight > 0) {
                setNaturalSize({ w: img.naturalWidth, h: img.naturalHeight });
              }
            }}
            onError={() => setLoadErr(true)}
            style={
              zoom === "fit"
                ? undefined
                : {
                    width: naturalSize ? `${naturalSize.w * zoom}px` : `${zoom * 100}%`,
                    maxWidth: "none",
                    maxHeight: "none",
                  }
            }
            className={
              zoom === "fit"
                ? "max-h-full max-w-full rounded border border-[var(--border-subtle)] object-contain shadow-sm"
                : "rounded border border-[var(--border-subtle)] shadow-sm"
            }
          />
        )}
      </div>
    </div>
  );
};

interface DirectoryViewerProps {
  data: FsPreviewResponse;
  showHidden: boolean;
  onToggleHidden: () => void;
  onOpenEntry: (entryPath: string, name: string) => void;
}

const DirectoryViewer: React.FC<DirectoryViewerProps> = ({
  data,
  showHidden,
  onToggleHidden,
  onOpenEntry,
}) => {
  const entries: FsPreviewDirEntry[] = data.entries ?? [];

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-3 py-1.5 text-[11px] text-[var(--text-muted)] select-none">
        <div className="flex items-center gap-2">
          {data.parent_path && (
            <button
              type="button"
              onClick={() => onOpenEntry(data.parent_path!, "..")}
              className="hmux-btn hmux-btn-sm hmux-btn-secondary"
              title={`返回上级目录: ${data.parent_path}`}
            >
              <IconArrowUp size={12} />
              <span>上级目录</span>
            </button>
          )}
          <span>
            共 <strong className="font-mono text-[var(--text-primary)]">{entries.length}</strong>{" "}
            项{data.truncated ? "（已截断前 500 项）" : ""}
          </span>
        </div>
        <label className="inline-flex cursor-pointer items-center gap-1.5 text-[11px] text-[var(--text-secondary)]">
          <input
            type="checkbox"
            checked={showHidden}
            onChange={onToggleHidden}
            className="h-3.5 w-3.5 rounded accent-indigo-500"
          />
          <span>显示隐藏项</span>
        </label>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-2">
        {entries.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-12 text-xs text-[var(--text-muted)]">
            <IconFolder size={22} className="mb-2 opacity-50" />
            <span>目录为空</span>
          </div>
        ) : (
          <div className="divide-y divide-[var(--border-subtle)]/60 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)]">
            {entries.map((entry) => (
              <button
                key={entry.path}
                type="button"
                onClick={() => onOpenEntry(entry.path, entry.name)}
                className="flex w-full items-center justify-between gap-3 px-3 py-2 text-left text-xs transition-colors hover:bg-[var(--bg-surface)]"
              >
                <div className="flex min-w-0 items-center gap-2">
                  {entry.is_dir ? (
                    <IconFolder size={14} className="shrink-0 text-amber-500" />
                  ) : (
                    getFileIcon(entry.name)
                  )}
                  <span className="truncate font-mono text-[var(--text-primary)]">
                    {entry.name}
                    {entry.is_dir ? "/" : ""}
                  </span>
                </div>
                <span className="shrink-0 font-mono text-[11px] text-[var(--text-muted)]">
                  {entry.is_dir ? "目录" : formatFileSize(entry.size)}
                </span>
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};

export interface FilePreviewPanelProps {
  variant: "split" | "modal";
  canDock: boolean;
}

export const FilePreviewPanel: React.FC<FilePreviewPanelProps> = ({ variant, canDock }) => {
  const slice = useHubSelector(selectPreviewSlice, shallowEqual);
  const {
    openFilePreview,
    selectFilePreviewTab,
    closeFilePreviewTab,
    closeAllFilePreviews,
    setFilePreviewOpen,
    setFilePreviewMode,
    updateFilePreviewTabMeta,
  } = useHubActions();

  const activeTab = useMemo(
    () =>
      slice.tabs.find((t) => t.id === slice.activeTabId) ??
      slice.tabs[slice.tabs.length - 1] ??
      null,
    [slice.tabs, slice.activeTabId]
  );

  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [data, setData] = useState<FsPreviewResponse | null>(null);
  const [refreshTick, setRefreshTick] = useState(0);
  const [showHidden, setShowHidden] = useState(false);
  const [wordWrap, setWordWrap] = useState(false);
  const [sourceView, setSourceView] = useState(false);
  const [copiedPath, setCopiedPath] = useState(false);
  const [copiedContent, setCopiedContent] = useState(false);

  // Switch between rendered vs source view automatically when targeting a line in Markdown/SVG
  useEffect(() => {
    if (!activeTab) return;
    if (activeTab.line && activeTab.line > 0) {
      setSourceView(true);
    } else {
      setSourceView(false);
    }
  }, [activeTab?.id, activeTab?.revision, activeTab?.line]);

  useEffect(() => {
    if (!slice.open || !activeTab) return;
    const controller = new AbortController();
    setLoading(true);
    setError(null);

    const url = buildFsPreviewUrl(activeTab.path, activeTab.baseDir, showHidden);
    fetch(url, { signal: controller.signal })
      .then(async (res) => {
        const body = (await res.json().catch(() => ({}))) as FsPreviewResponse & {
          error?: string;
        };
        if (!res.ok) {
          throw new Error(body.error ?? `无法加载文件 (${res.status})`);
        }
        return body;
      })
      .then((preview) => {
        if (controller.signal.aborted) return;
        setData(preview);
        setLoading(false);
        if (preview.path && preview.name) {
          updateFilePreviewTabMeta(activeTab.id, preview.path, preview.name);
        }
      })
      .catch((err) => {
        if (controller.signal.aborted) return;
        setData(null);
        setError(err instanceof Error ? err.message : String(err));
        setLoading(false);
      });

    return () => controller.abort();
  }, [
    slice.open,
    activeTab?.id,
    activeTab?.path,
    activeTab?.baseDir,
    showHidden,
    refreshTick,
    updateFilePreviewTabMeta,
  ]);

  const handleRefresh = useCallback(() => {
    setRefreshTick((t) => t + 1);
  }, []);

  const handleCopyPath = useCallback(async () => {
    const p = data?.path ?? activeTab?.path;
    if (!p) return;
    try {
      await navigator.clipboard.writeText(p);
      setCopiedPath(true);
      setTimeout(() => setCopiedPath(false), 1500);
    } catch {
      // ignore
    }
  }, [data?.path, activeTab?.path]);

  const handleCopyContent = useCallback(async () => {
    if (typeof data?.text !== "string") return;
    try {
      await navigator.clipboard.writeText(data.text);
      setCopiedContent(true);
      setTimeout(() => setCopiedContent(false), 1500);
    } catch {
      // ignore
    }
  }, [data?.text]);

  const handleToggleMode = useCallback(() => {
    setFilePreviewMode(slice.mode === "split" ? "modal" : "split");
  }, [slice.mode, setFilePreviewMode]);

  if (!slice.open || !activeTab) return null;

  const resolvedPath = data?.path ?? activeTab.path;
  const displayPath = formatRelativePath(resolvedPath, slice.activeSessionCwd);
  const rawInlineUrl = buildFsRawUrl(resolvedPath, data ? null : activeTab.baseDir, false, refreshTick);
  const rawDownloadUrl = buildFsRawUrl(resolvedPath, data ? null : activeTab.baseDir, true);
  const canToggleSource = data?.kind === "markdown" || data?.kind === "svg";
  const showingCode =
    data?.kind === "text" || ((data?.kind === "markdown" || data?.kind === "svg") && sourceView);
  const hasCopyableText = typeof data?.text === "string" && data.kind !== "directory";

  const tabBar = (
    <div className="flex shrink-0 items-center justify-between gap-1 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-2 pt-1.5 select-none">
      <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto pb-0">
        {slice.tabs.map((tab) => {
          const isActive = tab.id === activeTab.id;
          const lineBadge =
            tab.line && tab.line > 0
              ? tab.endLine && tab.endLine > tab.line
                ? `:${tab.line}-${tab.endLine}`
                : `:${tab.line}`
              : "";
          return (
            <div
              key={tab.id}
              onClick={() => selectFilePreviewTab(tab.id)}
              onMouseDown={(e) => {
                if (e.button === 1) {
                  e.preventDefault();
                  closeFilePreviewTab(tab.id);
                }
              }}
              role="tab"
              aria-selected={isActive}
              title={tab.path}
              className={`group flex max-w-[14rem] shrink-0 cursor-pointer items-center gap-1.5 rounded-t-lg border border-b-0 px-2.5 py-1.5 text-[11.5px] transition-colors ${
                isActive
                  ? "border-[var(--border-default)] bg-[var(--bg-panel)] font-medium text-[var(--text-primary)]"
                  : "border-transparent bg-transparent text-[var(--text-muted)] hover:bg-[var(--bg-surface)]/70 hover:text-[var(--text-primary)]"
              }`}
            >
              {getFileIcon(tab.label, isActive ? data?.kind : undefined)}
              <span className="truncate font-mono">{tab.label}</span>
              {lineBadge && (
                <span className="shrink-0 font-mono text-[10px] text-indigo-500">
                  {lineBadge}
                </span>
              )}
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  closeFilePreviewTab(tab.id);
                }}
                aria-label={`关闭 ${tab.label}`}
                className="ml-0.5 rounded p-0.5 text-[var(--text-muted)] opacity-60 transition-colors hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)] hover:opacity-100"
              >
                <IconX size={11} />
              </button>
            </div>
          );
        })}
      </div>

      <div className="flex shrink-0 items-center gap-1 pb-1">
        {slice.tabs.length > 1 && (
          <button
            type="button"
            onClick={closeAllFilePreviews}
            className="rounded px-1.5 py-0.5 text-[10.5px] text-[var(--text-muted)] transition-colors hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
            title="关闭所有文件标签页"
          >
            关闭全部
          </button>
        )}
        {variant === "split" && (
          <>
            <button
              type="button"
              onClick={handleToggleMode}
              className="hmux-btn hmux-btn-icon hmux-btn-ghost h-6 w-6"
              title="切换为弹窗模式"
              aria-label="切换为弹窗模式"
            >
              <IconMaximize size={13} />
            </button>
            <button
              type="button"
              onClick={() => setFilePreviewOpen(false)}
              className="hmux-btn hmux-btn-icon hmux-btn-ghost h-6 w-6"
              title="关闭预览面板"
              aria-label="关闭预览面板"
            >
              <IconX size={14} />
            </button>
          </>
        )}
      </div>
    </div>
  );

  const toolbar = (
    <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] px-3 py-1.5 text-xs select-none">
      <div className="flex min-w-0 flex-1 items-center gap-2">
        <span
          className="truncate font-mono text-[11.5px] text-[var(--text-secondary)]"
          title={resolvedPath}
        >
          {displayPath}
        </span>
        {data && (
          <div className="hidden shrink-0 items-center gap-1.5 sm:flex">
            {data.language && (
              <span className="rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.2 font-mono text-[10px] uppercase text-[var(--text-muted)]">
                {data.language}
              </span>
            )}
            {data.kind !== "directory" && (
              <span className="font-mono text-[10.5px] text-[var(--text-muted)]">
                {formatFileSize(data.size)}
              </span>
            )}
            {typeof data.line_count === "number" && (
              <span className="font-mono text-[10.5px] text-[var(--text-muted)]">
                · {data.line_count.toLocaleString()} 行
              </span>
            )}
          </div>
        )}
      </div>

      <div className="flex shrink-0 flex-wrap items-center gap-1">
        {canToggleSource && (
          <div className="mr-1 flex rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5 text-[10.5px]">
            <button
              type="button"
              onClick={() => setSourceView(false)}
              className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-medium transition-colors ${
                !sourceView
                  ? "bg-indigo-600 text-white"
                  : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              }`}
            >
              <IconEye size={11} />
              <span>预览</span>
            </button>
            <button
              type="button"
              onClick={() => setSourceView(true)}
              className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-medium transition-colors ${
                sourceView
                  ? "bg-indigo-600 text-white"
                  : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              }`}
            >
              <IconCode size={11} />
              <span>源码</span>
            </button>
          </div>
        )}

        {showingCode && (
          <button
            type="button"
            onClick={() => setWordWrap((v) => !v)}
            className={`hmux-btn hmux-btn-sm ${
              wordWrap ? "hmux-btn-primary" : "hmux-btn-ghost"
            }`}
            title={wordWrap ? "关闭自动换行" : "开启自动换行"}
          >
            <IconWrapText size={12} />
            <span className="hidden md:inline">换行</span>
          </button>
        )}

        <button
          type="button"
          onClick={() => void handleCopyPath()}
          className="hmux-btn hmux-btn-sm hmux-btn-ghost"
          title="复制完整文件路径"
        >
          {copiedPath ? (
            <IconCheck size={12} className="text-emerald-500" />
          ) : (
            <IconCopy size={12} />
          )}
          <span className="hidden xl:inline">{copiedPath ? "已复制路径" : "路径"}</span>
        </button>

        {hasCopyableText && (
          <button
            type="button"
            onClick={() => void handleCopyContent()}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost"
            title="复制文件内容"
          >
            {copiedContent ? (
              <IconCheck size={12} className="text-emerald-500" />
            ) : (
              <IconCopy size={12} />
            )}
            <span className="hidden md:inline">{copiedContent ? "已复制" : "复制"}</span>
          </button>
        )}

        <button
          type="button"
          onClick={handleRefresh}
          className="hmux-btn hmux-btn-sm hmux-btn-ghost"
          title="重新从磁盘读取最新内容"
        >
          <IconRefresh size={12} className={loading ? "animate-spin" : ""} />
        </button>

        {data && data.kind !== "directory" && (
          <a
            href={rawDownloadUrl}
            download={data.name}
            className="hmux-btn hmux-btn-sm hmux-btn-ghost"
            title="下载原文件"
          >
            <IconDownload size={12} />
          </a>
        )}
      </div>
    </div>
  );

  const truncationBanner =
    data?.truncated && data.kind !== "directory" ? (
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-amber-500/35 bg-amber-500/10 px-3 py-1.5 text-[11px] text-amber-700 dark:text-amber-300">
        <div className="flex items-center gap-1.5">
          <IconAlertTriangle size={13} className="shrink-0" />
          <span>
            文件较大（{formatFileSize(data.size)}），当前仅展示前{" "}
            {formatFileSize(data.truncated_bytes ?? 1048576)} 内容。
          </span>
        </div>
        <a
          href={rawDownloadUrl}
          download={data.name}
          className="inline-flex items-center gap-1 rounded border border-amber-500/40 bg-amber-500/15 px-2 py-0.5 font-medium hover:bg-amber-500/25"
        >
          <IconDownload size={11} />
          <span>下载完整文件</span>
        </a>
      </div>
    ) : null;

  const renderContent = () => {
    if (loading && !data) {
      return (
        <div className="flex flex-1 flex-col items-center justify-center gap-2 p-8 text-xs text-[var(--text-muted)]">
          <IconLoader size={18} className="animate-spin text-indigo-500" />
          <span>正在加载文件预览…</span>
        </div>
      );
    }

    if (error) {
      return (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-center">
          <div className="flex h-10 w-10 items-center justify-center rounded-full bg-rose-500/15 text-rose-500">
            <IconAlertTriangle size={20} />
          </div>
          <div className="max-w-md text-xs font-medium text-[var(--text-primary)]">{error}</div>
          <div className="max-w-md break-all font-mono text-[11px] text-[var(--text-muted)]">
            {activeTab.path}
          </div>
          <button
            type="button"
            onClick={handleRefresh}
            className="hmux-btn hmux-btn-sm hmux-btn-secondary"
          >
            <IconRefresh size={12} />
            <span>重试</span>
          </button>
        </div>
      );
    }

    if (!data) return null;

    if (data.kind === "directory") {
      return (
        <DirectoryViewer
          data={data}
          showHidden={showHidden}
          onToggleHidden={() => setShowHidden((v) => !v)}
          onOpenEntry={(entryPath, entryName) =>
            openFilePreview({ path: entryPath, baseDir: null, label: entryName })
          }
        />
      );
    }

    if (data.kind === "markdown" && !sourceView) {
      return (
        <div className="min-h-0 flex-1 overflow-y-auto bg-[var(--bg-panel)] px-5 py-4 select-text">
          <div className="markdown-body mx-auto max-w-3xl text-sm">
            <Suspense
              fallback={
                <div className="whitespace-pre-wrap font-mono text-xs text-[var(--text-muted)]">
                  {data.text ?? ""}
                </div>
              }
            >
              <LazyMarkdownRenderer
                content={data.text ?? ""}
                baseDir={getDirname(data.path)}
              />
            </Suspense>
          </div>
        </div>
      );
    }

    if (data.kind === "image" || (data.kind === "svg" && !sourceView)) {
      return (
        <ImageViewer
          src={rawInlineUrl}
          name={data.name}
          size={data.size}
          mimeType={data.mime_type}
        />
      );
    }

    if (data.kind === "pdf") {
      return (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden bg-[var(--bg-panel-alt)]">
          <div className="flex shrink-0 items-center justify-between border-b border-[var(--border-subtle)] px-3 py-1.5 text-[11px] text-[var(--text-muted)]">
            <span>PDF 原生预览 · {formatFileSize(data.size)}</span>
            <a
              href={rawInlineUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1 text-indigo-500 hover:underline"
            >
              <IconExternalLink size={11} />
              <span>新标签打开</span>
            </a>
          </div>
          <iframe
            src={rawInlineUrl}
            title={data.name}
            className="min-h-0 w-full flex-1 border-0 bg-white"
          />
        </div>
      );
    }

    if (data.kind === "audio") {
      return (
        <div className="flex flex-1 flex-col items-center justify-center gap-4 p-8">
          <div className="text-center">
            <div className="font-mono text-sm font-semibold text-[var(--text-primary)]">
              {data.name}
            </div>
            <div className="mt-1 text-xs text-[var(--text-muted)]">
              {data.mime_type} · {formatFileSize(data.size)}
            </div>
          </div>
          <audio controls src={rawInlineUrl} className="w-full max-w-md" />
        </div>
      );
    }

    if (data.kind === "video") {
      return (
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center bg-black/85 p-4">
          <video
            controls
            src={rawInlineUrl}
            className="max-h-full max-w-full rounded shadow-md"
          />
        </div>
      );
    }

    if (data.kind === "binary" || typeof data.text !== "string") {
      const mtime = formatTimestamp(data.modified_at);
      return (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-center">
          <div className="flex h-12 w-12 items-center justify-center rounded-2xl border border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-muted)]">
            <IconFile size={22} />
          </div>
          <div>
            <div className="font-mono text-sm font-semibold text-[var(--text-primary)]">
              {data.name}
            </div>
            <div className="mt-1 text-xs text-[var(--text-muted)]">
              该文件为二进制或暂不支持直接文本预览的格式
            </div>
          </div>
          <div className="flex flex-wrap justify-center gap-2 font-mono text-[11px] text-[var(--text-muted)]">
            <span className="rounded bg-[var(--bg-surface)] px-2 py-0.5">{data.mime_type}</span>
            <span className="rounded bg-[var(--bg-surface)] px-2 py-0.5">
              {formatFileSize(data.size)}
            </span>
            {mtime && (
              <span className="rounded bg-[var(--bg-surface)] px-2 py-0.5">
                修改于 {mtime}
              </span>
            )}
          </div>
          <a
            href={rawDownloadUrl}
            download={data.name}
            className="hmux-btn hmux-btn-md hmux-btn-primary mt-1"
          >
            <IconDownload size={14} />
            <span>下载原文件</span>
          </a>
        </div>
      );
    }

    return (
      <CodeViewer
        text={data.text}
        language={data.language}
        filePath={data.path}
        targetLine={activeTab.line}
        targetEndLine={activeTab.endLine}
        revision={activeTab.revision}
        wordWrap={wordWrap}
      />
    );
  };

  if (variant === "modal") {
    return (
      <Modal
        onClose={() => setFilePreviewOpen(false)}
        title={
          <span className="flex items-center gap-2 font-mono">
            <span>{activeTab.label}</span>
          </span>
        }
        description={displayPath}
        icon={getFileIcon(activeTab.label, data?.kind)}
        size="xl"
        className="sm:max-w-[74rem] sm:h-[86dvh]"
        bodyClassName="!p-0 flex flex-col overflow-hidden"
        zIndex={slice.approvalCenterOpen ? "nested" : "modal"}
        headerActions={
          canDock ? (
            <button
              type="button"
              onClick={handleToggleMode}
              className="hmux-btn hmux-btn-sm hmux-btn-secondary mr-1"
              title="切换为工作台右侧分屏模式"
            >
              <IconPanelRight size={13} />
              <span className="hidden sm:inline">停靠分屏</span>
            </button>
          ) : undefined
        }
      >
        {tabBar}
        {toolbar}
        {truncationBanner}
        {renderContent()}
      </Modal>
    );
  }

  return (
    <section
      aria-label="文件预览面板"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--bg-panel)]"
    >
      {tabBar}
      {toolbar}
      {truncationBanner}
      {renderContent()}
    </section>
  );
};

export default FilePreviewPanel;
