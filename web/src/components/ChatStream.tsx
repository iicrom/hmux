import React, {
  Suspense,
  lazy,
  memo,
  useDeferredValue,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { shallowEqual, useHubActions, useHubSelector } from "../store/hubStore";
import type {
  PlanEntry,
  SessionSnapshot,
  SubAgentSummary,
  TimelineItem,
  TurnChangeRecord,
} from "../types/protocol";
import {
  IconArrowUp,
  IconBrain,
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconColumns,
  IconCopy,
  IconFileDiff,
  IconNetwork,
  IconShieldAlert,
  IconSparkles,
  IconStop,
  IconX,
} from "./Icons";
import { StatusPill } from "./StatusBadge";
import { ToolCard } from "./ToolCard";
import { splitMarkdownForStreaming } from "../utils/markdownMath";

const LazyMarkdownRenderer = lazy(() => import("./MarkdownRenderer"));

const MarkdownFallback = memo(function MarkdownFallback({
  content,
}: {
  content: string;
}) {
  return <div className="whitespace-pre-wrap break-words">{content}</div>;
});
MarkdownFallback.displayName = "MarkdownFallback";

/**
 * Memoized, lazily-loaded markdown renderer. Keeps `react-markdown`,
 * `remark-gfm`, `remark-math`, `rehype-katex`, `katex`, and on-demand `mermaid`
 * out of the initial bundle until needed, while short-circuiting re-parses when
 * `content` is unchanged.
 */
const MemoMarkdown = memo(function MemoMarkdown({
  content,
  baseDir,
  isStreaming = false,
}: {
  content: string;
  baseDir?: string | null;
  isStreaming?: boolean;
}) {
  return (
    <Suspense fallback={<MarkdownFallback content={content} />}>
      <LazyMarkdownRenderer content={content} baseDir={baseDir} isStreaming={isStreaming} />
    </Suspense>
  );
});
MemoMarkdown.displayName = "MemoMarkdown";

const TIMELINE_INITIAL_VISIBLE = 120;
const TIMELINE_LOAD_MORE_STEP = 100;

const CopyMessageAction: React.FC<{ text: string; lightOnDark?: boolean }> = ({
  text,
  lightOnDark = false,
}) => {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore
    }
  };

  return (
    <button
      type="button"
      onClick={() => void handleCopy()}
      className={`inline-flex select-none items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] transition-opacity ${
        lightOnDark
          ? "text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
          : "text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
      }`}
      title="复制全文"
    >
      {copied ? (
        <>
          <IconCheck size={11} className="text-emerald-500" />
          <span className="text-emerald-500">已复制</span>
        </>
      ) : (
        <>
          <IconCopy size={11} />
          <span>复制</span>
        </>
      )}
    </button>
  );
};

const UserBubble = memo<{ text: string }>(({ text }) => (
  <div className="group flex flex-col items-end gap-1">
    <div
      style={{
        backgroundColor: "var(--user-bubble-bg)",
        color: "var(--user-bubble-text)",
        borderColor: "var(--user-bubble-border)",
      }}
      className="max-w-[85%] rounded-2xl rounded-br-sm border px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap select-text shadow-2xs sm:max-w-[46rem]"
    >
      {text}
    </div>
    <div className="opacity-0 transition-opacity group-hover:opacity-100">
      <CopyMessageAction text={text} />
    </div>
  </div>
));
UserBubble.displayName = "UserBubble";

const AssistantBubble = memo<{ text: string; isStreaming: boolean; baseDir?: string | null }>(
  ({ text, isStreaming, baseDir }) => {
    const split = useMemo(
      () => (isStreaming ? splitMarkdownForStreaming(text) : null),
      [text, isStreaming]
    );
    const deferredTail = useDeferredValue(split ? split.tail : "");

    return (
      <div className="group w-full">
        <div className="hmux-elevated markdown-body rounded-2xl rounded-tl-sm border px-4 py-3 text-sm select-text">
          {split ? (
            <>
              {split.stable && <MemoMarkdown content={split.stable} baseDir={baseDir} />}
              <MemoMarkdown content={deferredTail} baseDir={baseDir} isStreaming={true} />
            </>
          ) : (
            <MemoMarkdown content={text} baseDir={baseDir} />
          )}
        </div>
        <div className="mt-1 flex justify-start opacity-0 transition-opacity group-hover:opacity-100">
          <CopyMessageAction text={text} />
        </div>
      </div>
    );
  }
);
AssistantBubble.displayName = "AssistantBubble";

function stripInlineMarkdown(line: string): string {
  return line
    .replace(/^#{1,6}\s+/, "")
    .replace(/^>\s*/, "")
    .replace(/^[-*+]\s+\[[ xX]\]\s+/, "")
    .replace(/^[-*+]\s+/, "")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/(\*\*|__)(.*?)\1/g, "$2")
    .replace(/(\*|_)(.*?)\1/g, "$2")
    .replace(/~~(.*?)~~/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

function extractThoughtPreview(text: string, pickLatest: boolean): string {
  const lines = text.split("\n");
  if (pickLatest) {
    for (let i = lines.length - 1; i >= 0; i -= 1) {
      const raw = lines[i].trim();
      if (!raw || raw.startsWith("```") || /^[-*_]{3,}$/.test(raw)) continue;
      const cleaned = stripInlineMarkdown(raw);
      if (cleaned) return cleaned.slice(0, 96);
    }
    return "";
  }
  for (let i = 0; i < lines.length; i += 1) {
    const raw = lines[i].trim();
    if (!raw || raw.startsWith("```") || /^[-*_]{3,}$/.test(raw)) continue;
    const cleaned = stripInlineMarkdown(raw);
    if (cleaned) return cleaned.slice(0, 96);
  }
  return "";
}

function formatThoughtDuration(ms: number): string {
  if (ms < 10_000) {
    return `${(ms / 1000).toFixed(1)}s`;
  }
  if (ms < 60_000) {
    return `${Math.round(ms / 1000)}s`;
  }
  const mins = Math.floor(ms / 60_000);
  const secs = Math.round((ms % 60_000) / 1000);
  return secs > 0 ? `${mins}m ${secs}s` : `${mins}m`;
}

function formatThoughtLength(charCount: number): string {
  if (charCount >= 1000) {
    return `${(charCount / 1000).toFixed(1)}k 字`;
  }
  return `${charCount} 字`;
}

const ThoughtBlock = memo<{
  text: string;
  timestamp: number;
  updatedAt?: number;
  endedAt?: number;
  isStreaming: boolean;
  baseDir?: string | null;
}>(({ text, timestamp, updatedAt, endedAt, isStreaming, baseDir }) => {
  const [open, setOpen] = useState(false);
  const [expandedHeight, setExpandedHeight] = useState(false);
  const [copied, setCopied] = useState(false);
  const [liveNow, setLiveNow] = useState(() => Date.now());
  const bodyScrollRef = useRef<HTMLDivElement | null>(null);
  const stickThoughtBottomRef = useRef(true);

  useEffect(() => {
    if (!isStreaming) return;
    setLiveNow(Date.now());
    const timer = window.setInterval(() => {
      setLiveNow(Date.now());
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isStreaming]);

  useEffect(() => {
    if (!open || !isStreaming || expandedHeight) return;
    const el = bodyScrollRef.current;
    if (el && stickThoughtBottomRef.current && !hasActiveSelectionIn(el)) {
      el.scrollTop = el.scrollHeight;
    }
  }, [text, open, isStreaming, expandedHeight]);

  const handleBodyScroll = () => {
    const el = bodyScrollRef.current;
    if (!el) return;
    const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
    stickThoughtBottomRef.current = dist <= 28;
  };

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore
    }
  };

  const preview = useMemo(
    () => extractThoughtPreview(text, isStreaming),
    [text, isStreaming]
  );
  const lineCount = useMemo(() => {
    const trimmed = text.trim();
    return trimmed ? trimmed.split("\n").length : 0;
  }, [text]);
  const isLongThought = lineCount > 14 || text.length > 680;

  const split = useMemo(
    () => (isStreaming ? splitMarkdownForStreaming(text) : null),
    [text, isStreaming]
  );
  const deferredTail = useDeferredValue(split ? split.tail : "");

  const endRefTs = endedAt ?? updatedAt;
  const settledDurationMs =
    !isStreaming && endRefTs !== undefined && endRefTs > timestamp
      ? endRefTs - timestamp
      : 0;
  const liveDurationMs = isStreaming ? Math.max(0, liveNow - timestamp) : 0;
  const durationLabel = isStreaming
    ? liveDurationMs >= 300 && liveDurationMs < 3_600_000
      ? formatThoughtDuration(liveDurationMs)
      : null
    : settledDurationMs >= 1000 && settledDurationMs < 3_600_000
      ? formatThoughtDuration(settledDurationMs)
      : null;

  return (
    <div
      data-open={open ? "true" : "false"}
      data-streaming={isStreaming ? "true" : "false"}
      className="hmux-thought-card group/thought overflow-hidden rounded-xl border text-xs"
    >
      <div className="flex items-center justify-between gap-2 pr-2.5">
        <button
          type="button"
          aria-expanded={open}
          onClick={() => setOpen((v) => !v)}
          className="flex min-w-0 flex-1 cursor-pointer select-none items-center gap-2.5 py-2 pl-3 pr-1 text-left transition-colors"
        >
          {/* Brain Badge */}
          <span
            style={{
              backgroundColor: "var(--thought-badge-bg)",
              color: "var(--thought-badge-text)",
            }}
            className="relative flex h-5 w-5 shrink-0 items-center justify-center rounded-md"
          >
            {isStreaming && (
              <span className="absolute inset-0 animate-ping rounded-md bg-violet-400/30" />
            )}
            <IconBrain size={12} className="relative" />
          </span>

          {/* Title & Optional Duration */}
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <span
              className={`shrink-0 font-medium ${
                isStreaming
                  ? "hmux-thinking-shimmer font-semibold"
                  : "text-[var(--text-secondary)] group-hover/thought:text-[var(--text-primary)]"
              }`}
            >
              {isStreaming ? "思考中…" : "思考过程"}
            </span>

            {durationLabel && (
              <span className="shrink-0 rounded-full border border-[var(--border-subtle)] bg-[var(--bg-surface)]/80 px-1.5 py-px font-mono text-[10px] text-[var(--text-muted)]">
                {durationLabel}
              </span>
            )}

            {!open && preview && (
              <>
                <span className="shrink-0 text-[var(--border-strong)] select-none">·</span>
                <span className="truncate text-[11.5px] text-[var(--text-muted)] transition-colors group-hover/thought:text-[var(--text-secondary)]">
                  {preview}
                </span>
              </>
            )}
          </div>
        </button>

        {/* Right Metadata & Actions */}
        <div className="flex shrink-0 select-none items-center gap-1.5">
          <button
            type="button"
            onClick={() => void handleCopy()}
            title="复制思考内容"
            className={`inline-flex cursor-pointer items-center gap-1 rounded-md px-1.5 py-0.5 text-[10.5px] text-[var(--text-muted)] transition-[opacity,color,background-color] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)] ${
              open || copied
                ? "opacity-100"
                : "opacity-0 group-hover/thought:opacity-100"
            }`}
          >
            {copied ? (
              <>
                <IconCheck size={11} className="text-emerald-500" />
                <span className="text-emerald-500">已复制</span>
              </>
            ) : (
              <>
                <IconCopy size={11} />
                <span className="hidden sm:inline">复制</span>
              </>
            )}
          </button>

          <span className="hidden font-mono text-[10px] text-[var(--text-muted)] opacity-80 sm:inline">
            {formatThoughtLength(text.length)}
          </span>

          <button
            type="button"
            tabIndex={-1}
            aria-hidden="true"
            onClick={() => setOpen((v) => !v)}
            className="cursor-pointer rounded p-0.5 text-[var(--text-muted)] transition-colors group-hover/thought:text-[var(--text-primary)]"
          >
            <IconChevronRight
              size={13}
              className={`transition-transform duration-200 ${open ? "rotate-90" : ""}`}
            />
          </button>
        </div>
      </div>

      {open && (
        <div className="border-t border-[var(--border-subtle)]/80 px-3.5 py-2.5">
          <div
            ref={bodyScrollRef}
            onScroll={handleBodyScroll}
            className={`border-l-2 border-[var(--thought-rail)] pl-3.5 pr-1 ${
              expandedHeight ? "" : "max-h-80 overflow-y-auto overscroll-contain"
            }`}
          >
            <div className="markdown-body hmux-thought-markdown select-text">
              {split ? (
                <>
                  {split.stable && <MemoMarkdown content={split.stable} baseDir={baseDir} />}
                  <MemoMarkdown content={deferredTail} baseDir={baseDir} isStreaming={true} />
                </>
              ) : (
                <MemoMarkdown content={text} baseDir={baseDir} />
              )}
            </div>
          </div>

          {isLongThought && (
            <div className="mt-2 flex select-none items-center justify-between border-t border-[var(--border-subtle)]/60 pt-1.5 text-[11px] text-[var(--text-muted)]">
              <button
                type="button"
                onClick={() => setExpandedHeight((v) => !v)}
                className="inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 transition-colors hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              >
                {expandedHeight ? (
                  <>
                    <IconChevronRight size={11} className="-rotate-90" />
                    <span>恢复限高滚动</span>
                  </>
                ) : (
                  <>
                    <IconChevronDown size={11} />
                    <span>展开完整高度 ({lineCount} 行)</span>
                  </>
                )}
              </button>

              <button
                type="button"
                onClick={() => setOpen(false)}
                className="inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 transition-colors hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              >
                <IconArrowUp size={11} />
                <span>收起思考</span>
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
});
ThoughtBlock.displayName = "ThoughtBlock";

const PlanCard = memo<{
  entries: PlanEntry[];
  markdown?: string;
  baseDir?: string | null;
}>(({ entries, markdown, baseDir }) => {
    const completed = entries.filter((e) => e.status === "completed").length;
    const pct =
      entries.length > 0 ? Math.round((completed / entries.length) * 100) : 0;

    return (
      <div className="rounded-xl border border-indigo-500/30 bg-indigo-500/[0.06] p-3.5 text-xs">
        <div className="mb-2 flex select-none items-center justify-between">
          <span className="flex items-center gap-1.5 font-semibold text-indigo-600 dark:text-indigo-300">
            <IconSparkles size={13} />
            <span>Agent 执行计划</span>
          </span>
          {entries.length > 0 && (
            <span className="font-mono text-[11px] text-[var(--text-secondary)]">
              {completed}/{entries.length} ({pct}%)
            </span>
          )}
        </div>
        {entries.length > 0 && (
          <>
            <div className="mb-3 h-1.5 w-full overflow-hidden rounded-full bg-[var(--bg-surface)]">
              <div
                className="h-full bg-indigo-500 transition-[width] duration-300"
                style={{ width: `${pct}%` }}
              />
            </div>
            <ul className="space-y-1.5 select-text">
              {entries.map((entry, idx) => (
                <li
                  key={idx}
                  className="flex items-start gap-2 text-[var(--text-primary)]"
                >
                  <span
                    className={`mt-0.5 select-none font-bold ${
                      entry.status === "completed"
                        ? "text-emerald-500"
                        : entry.status === "in_progress"
                          ? "text-sky-500"
                          : "text-[var(--text-muted)]"
                    }`}
                  >
                    {entry.status === "completed"
                      ? "✓"
                      : entry.status === "in_progress"
                        ? "◐"
                        : "○"}
                  </span>
                  <span
                    className={
                      entry.status === "completed"
                        ? "line-through text-[var(--text-muted)]"
                        : ""
                    }
                  >
                    {entry.content}
                  </span>
                </li>
              ))}
            </ul>
          </>
        )}
        {markdown && (
          <div className="markdown-body mt-2 text-xs select-text">
            <MemoMarkdown content={markdown} baseDir={baseDir} />
          </div>
        )}
      </div>
    );
  }
);
PlanCard.displayName = "PlanCard";

function formatElapsedMs(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "0s";
  if (ms < 1000) return `${Math.round(ms)}ms`;
  const sec = ms / 1000;
  if (sec < 60) return `${sec.toFixed(1)}s`;
  const min = Math.floor(sec / 60);
  const rem = Math.round(sec % 60);
  return `${min}m ${rem}s`;
}

const EMPTY_CHILD_TIMELINE = { length: 0, lastText: "" };

const SubAgentEventCard = memo<{
  childTabId: string;
  agentName: string;
  subAgentMode: string | null;
  summary?: SubAgentSummary;
  parentCwd?: string | null;
}>(({ childTabId, agentName, subAgentMode, summary, parentCwd }) => {
  const { selectTab, openInSplit, setApprovalCenterOpen, cancelSession, closeSession } =
    useHubActions();
  const [promptExpanded, setPromptExpanded] = useState(false);
  const [responseExpanded, setResponseExpanded] = useState(true);

  const childSession = useHubSelector((s) => s.sessions[childTabId]);
  const pendingCount = useHubSelector(
    (s) =>
      (s.pendingPermissions[childTabId]?.length ?? 0) +
      (s.pendingElicitations[childTabId]?.length ?? 0)
  );
  const childTimelineInfo = useHubSelector((s) => {
    const list = s.timelines[childTabId];
    if (!list || list.length === 0) return EMPTY_CHILD_TIMELINE;
    let lastText = "";
    for (let i = list.length - 1; i >= 0; i -= 1) {
      const it = list[i];
      if (it.kind === "assistant") {
        lastText = it.text;
        break;
      }
    }
    return { length: list.length, lastText };
  }, shallowEqual);

  const processAlive = summary ? summary.process_alive : Boolean(childSession);
  const effectiveStatus = childSession?.status ?? summary?.status;
  const isBusy =
    processAlive &&
    (effectiveStatus === "running" ||
      effectiveStatus === "starting" ||
      effectiveStatus === "waiting_permission" ||
      effectiveStatus === "waiting_elicitation");
  const displayTitle = summary?.title || childSession?.title;
  const logicalMode = summary?.sub_agent_mode || childSession?.sub_agent_mode || subAgentMode;
  const appliedMode = summary?.applied_session_mode ?? childSession?.applied_session_mode;
  const appliedModel = summary?.applied_model ?? childSession?.applied_model;
  const tokenUsage = summary?.token_usage ?? childSession?.token_usage;
  const durationMs =
    summary && summary.started_at > 0
      ? Math.max(0, (summary.ended_at ?? summary.updated_at) - summary.started_at)
      : null;
  const finalResponse =
    summary?.final_response?.trim() || childTimelineInfo.lastText.trim();

  return (
    <div className="rounded-xl border border-indigo-500/35 bg-indigo-500/[0.06] px-4 py-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span className="flex h-6 w-6 items-center justify-center rounded-lg bg-indigo-500/20 text-indigo-600 dark:text-indigo-300">
            <IconNetwork size={14} />
          </span>
          <div>
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="font-semibold text-[var(--text-primary)]">
                {displayTitle
                  ? `${displayTitle} · ${summary?.agent_name ?? childSession?.agent_name ?? agentName}`
                  : `协作子代理 · ${summary?.agent_name ?? childSession?.agent_name ?? agentName}`}
              </span>
              {effectiveStatus ? (
                <StatusPill status={effectiveStatus} />
              ) : (
                <span className="rounded bg-slate-500/20 px-1.5 py-0.5 text-[10px] text-[var(--text-muted)]">
                  已结束
                </span>
              )}
              {!processAlive && (
                <span className="rounded border border-slate-500/30 bg-slate-500/15 px-1.5 py-0.5 text-[10px] font-medium text-[var(--text-secondary)]">
                  进程已释放 · 保留摘要
                </span>
              )}
              {logicalMode && (
                <span className="rounded border border-amber-500/30 bg-amber-500/10 px-1.5 py-0.5 text-[10px] font-medium text-amber-600 dark:text-amber-300">
                  {logicalMode}
                </span>
              )}
              {appliedMode && (
                <span
                  className="rounded border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 font-mono text-[10px] font-medium text-emerald-600 dark:text-emerald-300"
                  title="实际通过 ACP session/set_mode 应用的模式"
                >
                  ACP:{appliedMode}
                </span>
              )}
              {appliedModel && (
                <span
                  className="rounded border border-sky-500/30 bg-sky-500/10 px-1.5 py-0.5 font-mono text-[10px] font-medium text-sky-600 dark:text-sky-300"
                  title="当前 Sub-Agent 实际使用的模型"
                >
                  Model:{appliedModel}
                </span>
              )}
              {summary && summary.depth > 1 && (
                <span className="rounded bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-muted)]">
                  D{summary.depth}
                </span>
              )}
            </div>
            <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11px] text-[var(--text-muted)]">
              <span>
                ID: <code className="font-mono">{childTabId.slice(0, 8)}</code>
              </span>
              {summary && summary.turn_count > 1 && <span>· #{summary.turn_count} 轮</span>}
              {durationMs !== null && durationMs > 0 && (
                <span>· 耗时 {formatElapsedMs(durationMs)}</span>
              )}
              {tokenUsage && tokenUsage.total_tokens > 0 && (
                <span className="font-mono">
                  · {tokenUsage.total_tokens.toLocaleString()} tokens
                </span>
              )}
              {processAlive && <span>· {childTimelineInfo.length} 条事件</span>}
            </div>
          </div>
        </div>

        {processAlive && childSession ? (
          <div className="flex select-none flex-wrap items-center gap-1.5">
            {pendingCount > 0 && (
              <button
                type="button"
                onClick={() => setApprovalCenterOpen(true)}
                className="hmux-btn hmux-btn-sm bg-amber-500 font-semibold text-slate-950 hover:bg-amber-400"
              >
                <IconShieldAlert size={12} />
                <span>待处理 ({pendingCount})</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => openInSplit(childTabId)}
              className="hmux-btn hmux-btn-sm hmux-btn-primary"
            >
              <IconColumns size={12} />
              <span>分屏查看</span>
            </button>
            <button
              type="button"
              onClick={() => selectTab(childTabId, "primary")}
              className="hmux-btn hmux-btn-sm hmux-btn-secondary"
            >
              跳转
            </button>
            {isBusy && (
              <button
                type="button"
                onClick={() => void cancelSession(childTabId)}
                className="hmux-btn hmux-btn-sm border-amber-500/40 bg-amber-500/10 text-amber-600 hover:bg-amber-500/20 dark:text-amber-300"
                title="中断当前子代理轮次"
              >
                <IconStop size={10} />
                <span>停止</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => void closeSession(childTabId)}
              className="hmux-btn hmux-btn-sm hmux-btn-danger"
              title="关闭子代理会话进程（保留卡片摘要）"
            >
              <IconX size={11} />
              <span>关闭</span>
            </button>
          </div>
        ) : (
          <span
            className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2 py-1 text-[10px] text-[var(--text-muted)]"
            title="子代理进程已释放，历史摘要已保留"
          >
            只读归档摘要
          </span>
        )}
      </div>

      {summary?.prompt_preview && (
        <div className="mt-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)]/70 px-2.5 py-1.5 text-[11px]">
          <button
            type="button"
            onClick={() => setPromptExpanded((v) => !v)}
            className="flex w-full items-center justify-between text-left text-[10px] font-medium text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
          >
            <span>委派任务提示词</span>
            <span>{promptExpanded ? "收起" : "展开"}</span>
          </button>
          <div
            className={`mt-0.5 text-[var(--text-secondary)] whitespace-pre-wrap ${
              promptExpanded ? "" : "line-clamp-1"
            }`}
          >
            {summary.prompt_preview}
          </div>
        </div>
      )}

      {summary?.latest_activity && (
        <div className="mt-2 flex items-center gap-1.5 text-[11px] text-[var(--text-secondary)]">
          <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-indigo-500" />
          <span className="truncate">{summary.latest_activity}</span>
        </div>
      )}

      {summary?.error_message && (
        <div className="mt-2 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-600 dark:text-rose-300">
          ⚠ {summary.error_message}
        </div>
      )}

      {finalResponse && (
        <div className="mt-2.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-3 py-2 text-[11px] text-[var(--text-secondary)] select-text">
          <button
            type="button"
            onClick={() => setResponseExpanded((v) => !v)}
            className="mb-1 flex w-full items-center justify-between select-none text-[10px] font-medium text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
          >
            <span>{effectiveStatus === "idle" ? "最终回复摘要" : "最新输出摘要"}</span>
            <span>{responseExpanded ? "折叠" : "展开"}</span>
          </button>
          {responseExpanded ? (
            <div className="prose prose-xs max-w-none break-words dark:prose-invert">
              <MemoMarkdown
                content={finalResponse}
                baseDir={childSession?.cwd ?? parentCwd}
              />
            </div>
          ) : (
            <div className="line-clamp-2 whitespace-pre-wrap">{finalResponse}</div>
          )}
        </div>
      )}
    </div>
  );
});
SubAgentEventCard.displayName = "SubAgentEventCard";

function hasActiveSelectionIn(container: HTMLElement | null): boolean {
  if (!container || typeof window === "undefined") return false;
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || sel.rangeCount === 0) return false;
  return (
    (sel.anchorNode !== null && container.contains(sel.anchorNode)) ||
    (sel.focusNode !== null && container.contains(sel.focusNode))
  );
}

interface ChatStreamProps {
  items: TimelineItem[];
  session: SessionSnapshot;
  onQuickPrompt?: (text: string) => void;
}

export const ChatStream = memo(function ChatStream({
  items,
  session,
  onQuickPrompt,
}: ChatStreamProps) {
  const { openTurnChangesPanel } = useHubActions();
  const turnChanges = useHubSelector((s) => s.turnChangesByTab[session.tab_id] ?? null);
  const scrollToReq = useHubSelector((s) =>
    s.scrollToMessageRequest?.tabId === session.tab_id ? s.scrollToMessageRequest : null
  );
  const containerRef = useRef<HTMLDivElement | null>(null);
  const stickToBottomRef = useRef(true);
  const lastScrollTopRef = useRef(0);
  const prevTabIdRef = useRef(session.tab_id);
  const prevItemsLenRef = useRef(items.length);
  const showScrollBottomRef = useRef(false);
  const isPointerSelectingRef = useRef(false);
  const prependAnchorRef = useRef<{ scrollHeight: number; scrollTop: number } | null>(null);
  const [showScrollBottom, setShowScrollBottom] = useState(false);
  const [visibleCount, setVisibleCount] = useState(TIMELINE_INITIAL_VISIBLE);

  useEffect(() => {
    setVisibleCount(TIMELINE_INITIAL_VISIBLE);
    prependAnchorRef.current = null;
  }, [session.tab_id]);

  // Handle jump-to-turn scroll requests from TurnChangesPanel
  useEffect(() => {
    if (!scrollToReq) return;
    setVisibleCount((prev) => Math.max(prev, items.length));
    const raf = requestAnimationFrame(() => {
      const container = containerRef.current;
      if (!container) return;
      let target: HTMLElement | null = null;
      if (scrollToReq.messageId) {
        target = container.querySelector<HTMLElement>(
          `[data-message-id="${CSS.escape(scrollToReq.messageId)}"]`
        );
      }
      if (!target && scrollToReq.turnIndex) {
        target = container.querySelector<HTMLElement>(
          `[data-turn-index="${scrollToReq.turnIndex}"]`
        );
      }
      if (target) {
        stickToBottomRef.current = false;
        target.scrollIntoView({ behavior: "smooth", block: "center" });
      }
    });
    return () => cancelAnimationFrame(raf);
  }, [scrollToReq, items.length]);

  // Map user-message indices to 1-based turn indices and map each turn's ending
  // timeline item index to its corresponding TurnChangeRecord (when files > 0).
  const { userTurnNumberByItemId, turnEndRecordByItemId } = useMemo(() => {
    const userTurns = new Map<string, number>();
    const endRecords = new Map<string, TurnChangeRecord>();
    const turns = turnChanges?.turns ?? [];
    const byMsgId = new Map<string, TurnChangeRecord>();
    const byIndex = new Map<number, TurnChangeRecord>();
    for (const t of turns) {
      if (t.user_message_id) byMsgId.set(t.user_message_id, t);
      byIndex.set(t.turn_index, t);
    }

    let currentTurnIndex = 0;
    let currentTurnRecord: TurnChangeRecord | null = null;
    for (let i = 0; i < items.length; i += 1) {
      const it = items[i];
      if (it.kind === "user") {
        if (currentTurnRecord && currentTurnRecord.files.length > 0 && i > 0) {
          endRecords.set(items[i - 1].id, currentTurnRecord);
        }
        currentTurnIndex += 1;
        userTurns.set(it.id, currentTurnIndex);
        currentTurnRecord =
          (it.messageId ? byMsgId.get(it.messageId) : undefined) ??
          byIndex.get(currentTurnIndex) ??
          null;
      }
    }
    if (currentTurnRecord && currentTurnRecord.files.length > 0 && items.length > 0) {
      endRecords.set(items[items.length - 1].id, currentTurnRecord);
    }
    return { userTurnNumberByItemId: userTurns, turnEndRecordByItemId: endRecords };
  }, [items, turnChanges]);

  const hiddenCount = Math.max(0, items.length - visibleCount);
  const visibleItems = useMemo(
    () => (hiddenCount > 0 ? items.slice(hiddenCount) : items),
    [items, hiddenCount]
  );

  const expandEarlierItems = (count: number | "all") => {
    const el = containerRef.current;
    if (el) {
      prependAnchorRef.current = {
        scrollHeight: el.scrollHeight,
        scrollTop: el.scrollTop,
      };
    }
    stickToBottomRef.current = false;
    setVisibleCount((prev) =>
      count === "all" ? items.length : Math.min(items.length, prev + count)
    );
  };

  const collapseEarlierItems = () => {
    prependAnchorRef.current = null;
    setVisibleCount(TIMELINE_INITIAL_VISIBLE);
  };

  useLayoutEffect(() => {
    const anchor = prependAnchorRef.current;
    const el = containerRef.current;
    if (!anchor || !el) return;
    prependAnchorRef.current = null;
    const delta = el.scrollHeight - anchor.scrollHeight;
    if (delta > 0) {
      el.scrollTop = anchor.scrollTop + delta;
      lastScrollTopRef.current = el.scrollTop;
    }
  }, [visibleItems.length]);

  useEffect(() => {
    const onPointerUp = () => {
      isPointerSelectingRef.current = false;
    };
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerUp);
    return () => {
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", onPointerUp);
    };
  }, []);

  const updateShowScrollBottom = (next: boolean) => {
    if (showScrollBottomRef.current !== next) {
      showScrollBottomRef.current = next;
      setShowScrollBottom(next);
    }
  };

  const handleScroll = () => {
    const el = containerRef.current;
    if (!el) return;
    const distFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    const scrolledUp = el.scrollTop < lastScrollTopRef.current - 2;
    lastScrollTopRef.current = el.scrollTop;

    if (scrolledUp && distFromBottom > 24) {
      stickToBottomRef.current = false;
    } else if (distFromBottom <= 32 && !isPointerSelectingRef.current) {
      stickToBottomRef.current = true;
    }
    updateShowScrollBottom(distFromBottom > 120);
  };

  const scrollToBottom = (behavior: ScrollBehavior = "auto") => {
    const el = containerRef.current;
    if (!el) return;
    stickToBottomRef.current = true;
    updateShowScrollBottom(false);
    if (behavior === "smooth") {
      el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
    } else {
      el.scrollTop = el.scrollHeight;
      lastScrollTopRef.current = el.scrollTop;
    }
  };

  useEffect(() => {
    const tabChanged = prevTabIdRef.current !== session.tab_id;
    const lastItem = items[items.length - 1];
    const userJustSent =
      !tabChanged &&
      items.length > prevItemsLenRef.current &&
      lastItem?.kind === "user";

    prevTabIdRef.current = session.tab_id;
    prevItemsLenRef.current = items.length;

    if (tabChanged || userJustSent) {
      stickToBottomRef.current = true;
      updateShowScrollBottom(false);
    }

    const el = containerRef.current;
    let raf = 0;
    if (
      el &&
      stickToBottomRef.current &&
      (tabChanged ||
        userJustSent ||
        (!isPointerSelectingRef.current && !hasActiveSelectionIn(el)))
    ) {
      // Batch the layout read/write into a single frame to avoid forcing
      // synchronous reflow for every streamed chunk.
      raf = requestAnimationFrame(() => {
        const node = containerRef.current;
        if (!node) return;
        node.scrollTop = node.scrollHeight;
        lastScrollTopRef.current = node.scrollTop;
      });
    }
    return () => {
      if (raf) cancelAnimationFrame(raf);
    };
  }, [session.tab_id, items.length, items[items.length - 1]]);

  if (items.length === 0) {
    const suggestions = session.collaboration_enabled
      ? [
          "调用 list_agents 查看当前项目可用的协作子 Agent 列表",
          "分析当前代码库的核心架构，并委派子代理并行审查潜在问题",
          "帮我梳理当前项目的模块职责与主要数据流",
        ]
      : [
          "帮我梳理当前项目的目录结构与核心模块设计",
          "检查当前工作区最近的代码改动并分析潜在边界问题",
          "运行项目测试套件并汇总测试覆盖情况",
        ];

    return (
      <div className="flex min-h-[4.5rem] flex-1 flex-col items-center justify-center overflow-y-auto overscroll-contain px-4 py-8 text-center sm:px-6">
        <div className="mb-3 flex h-11 w-11 items-center justify-center rounded-2xl border border-indigo-500/30 bg-indigo-500/10 text-indigo-500">
          <IconSparkles size={20} />
        </div>
        <div className="text-sm font-semibold text-[var(--text-primary)]">
          与 {session.agent_name} 开始对话
        </div>
        <p className="mt-1 max-w-md text-xs text-[var(--text-muted)]">
          工作目录: <code className="font-mono">{session.cwd}</code>
          {session.collaboration_enabled && " · 已注入 Loopback MCP 协作工具"}
        </p>

        {onQuickPrompt && session.status === "idle" && (
          <div className="mt-5 flex max-w-lg flex-col items-center gap-3">
            {(session.available_commands?.length ?? 0) > 0 && (
              <div className="flex flex-wrap items-center justify-center gap-1.5">
                <span className="text-[11px] font-medium text-[var(--text-muted)]">
                  可用斜杠命令:
                </span>
                {session.available_commands!.slice(0, 6).map((cmd) => {
                  const clean = cmd.name.trim().replace(/^\/+/, "");
                  return (
                    <button
                      key={clean}
                      type="button"
                      onClick={() => onQuickPrompt(`/${clean}`)}
                      title={cmd.description}
                      className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/35 bg-indigo-500/10 px-2.5 py-1 font-mono text-xs font-medium text-indigo-600 transition-colors hover:bg-indigo-500/20 dark:text-indigo-300"
                    >
                      <span>/{clean}</span>
                    </button>
                  );
                })}
              </div>
            )}

            <div className="flex flex-wrap justify-center gap-2">
              {suggestions.map((promptText, idx) => (
                <button
                  key={idx}
                  type="button"
                  onClick={() => onQuickPrompt(promptText)}
                  className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel)] px-3 py-2 text-left text-xs text-[var(--text-secondary)] shadow-2xs transition-colors hover:border-indigo-500/50 hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
                >
                  “{promptText}”
                </button>
              ))}
            </div>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="relative flex min-h-[4.5rem] flex-1 flex-col overflow-hidden">
      <div
        ref={containerRef}
        onScroll={handleScroll}
        onPointerDown={() => {
          isPointerSelectingRef.current = true;
        }}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 py-3 sm:px-5 sm:py-4"
      >
        <div className="mx-auto flex w-full max-w-[var(--measure-chat)] flex-col gap-3.5">
        {hiddenCount > 0 ? (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] px-3.5 py-2 text-xs text-[var(--text-secondary)] select-none">
            <span>
              已折叠较早的 <strong className="font-mono text-[var(--text-primary)]">{hiddenCount}</strong>{" "}
              条历史事件（当前渲染最近 {visibleItems.length} / {items.length} 条）
            </span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => expandEarlierItems(TIMELINE_LOAD_MORE_STEP)}
                className="hmux-btn hmux-btn-sm hmux-btn-secondary"
              >
                加载更早 {Math.min(TIMELINE_LOAD_MORE_STEP, hiddenCount)} 条
              </button>
              <button
                type="button"
                onClick={() => expandEarlierItems("all")}
                className="hmux-btn hmux-btn-sm hmux-btn-ghost"
              >
                展开全部
              </button>
            </div>
          </div>
        ) : (
          items.length > TIMELINE_INITIAL_VISIBLE && (
            <div className="flex items-center justify-between rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-panel-alt)]/60 px-3.5 py-1.5 text-[11px] text-[var(--text-muted)] select-none">
              <span>已展示全部 {items.length} 条历史事件</span>
              <button
                type="button"
                onClick={collapseEarlierItems}
                className="rounded px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              >
                收起较早历史
              </button>
            </div>
          )
        )}
        {visibleItems.map((item, idx) => {
          const isLast = idx === visibleItems.length - 1;
          const streaming = isLast && session.status === "running";
          let node: React.ReactNode;
          switch (item.kind) {
            case "user":
              node = <UserBubble text={item.text} />;
              break;
            case "assistant":
              node = (
                <AssistantBubble
                  text={item.text}
                  isStreaming={streaming}
                  baseDir={session.cwd}
                />
              );
              break;
            case "thought":
              node = (
                <ThoughtBlock
                  text={item.text}
                  timestamp={item.timestamp}
                  updatedAt={item.updatedAt}
                  endedAt={item.endedAt}
                  isStreaming={streaming}
                  baseDir={session.cwd}
                />
              );
              break;
            case "tool":
              node = (
                <ToolCard
                  tool={item.tool}
                  sessionTabId={session.tab_id}
                  sessionCwd={session.cwd}
                />
              );
              break;
            case "plan":
              node = (
                <PlanCard
                  entries={item.entries}
                  markdown={item.markdown}
                  baseDir={session.cwd}
                />
              );
              break;
            case "subagent":
              node = (
                <SubAgentEventCard
                  childTabId={item.childTabId}
                  agentName={item.agentName}
                  subAgentMode={item.subAgentMode}
                  summary={item.summary}
                  parentCwd={session.cwd}
                />
              );
              break;
            default:
              node = null;
          }
          const userTurnIdx =
            item.kind === "user" ? userTurnNumberByItemId.get(item.id) : undefined;
          const endTurnRec = turnEndRecordByItemId.get(item.id);

          return (
            <div
              key={item.id}
              data-turn-index={userTurnIdx}
              data-message-id={item.kind === "user" ? (item.messageId ?? "") : undefined}
              className={isLast ? undefined : "hmux-timeline-item"}
            >
              {node}
              {endTurnRec && (
                <div className="mt-2 flex justify-start">
                  <button
                    type="button"
                    onClick={() => openTurnChangesPanel(session.tab_id, endTurnRec.turn_id)}
                    className="inline-flex max-w-full items-center gap-2 rounded-lg border border-indigo-500/30 bg-indigo-500/8 px-2.5 py-1 text-[11px] text-[var(--text-secondary)] transition-colors hover:border-indigo-500/55 hover:bg-indigo-500/15 hover:text-[var(--text-primary)]"
                    title="点击在变更面板查看本轮修改的文件内容"
                  >
                    <IconFileDiff size={13} className="shrink-0 text-indigo-500" />
                    <span className="truncate font-medium">
                      轮次 #{endTurnRec.turn_index} 修改了{" "}
                      <strong className="font-mono text-[var(--text-primary)]">
                        {endTurnRec.files.length}
                      </strong>{" "}
                      个文件
                    </span>
                    <span className="shrink-0 font-mono text-[10.5px]">
                      <span className="text-emerald-600 dark:text-emerald-400">
                        +{endTurnRec.total_additions}
                      </span>
                      <span className="ml-1 text-rose-600 dark:text-rose-400">
                        -{endTurnRec.total_deletions}
                      </span>
                    </span>
                    <span className="shrink-0 text-[10.5px] font-medium text-indigo-500">
                      查看变更 →
                    </span>
                  </button>
                </div>
              )}
            </div>
          );
        })}
        </div>
      </div>

      {showScrollBottom && (
        <div className="pointer-events-none absolute right-0 bottom-3 left-0 flex justify-center select-none">
          <button
            type="button"
            onClick={() => scrollToBottom("smooth")}
            className="hmux-float pointer-events-auto rounded-full border px-3 py-1 text-xs font-medium text-[var(--text-primary)] hover:bg-[var(--bg-surface)]"
          >
            ↓ 回到底部
          </button>
        </div>
      )}
    </div>
  );
});
ChatStream.displayName = "ChatStream";
