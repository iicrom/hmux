import React, {
  createContext,
  memo,
  useContext,
  useEffect,
  useRef,
  useState,
} from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { useHub } from "../store/hubStore";
import type { PlanEntry, SessionSnapshot, TimelineItem } from "../types/protocol";
import {
  IconArrowUp,
  IconBrain,
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconColumns,
  IconCopy,
  IconNetwork,
  IconShieldAlert,
  IconSparkles,
} from "./Icons";
import { StatusPill } from "./StatusBadge";
import { ToolCard } from "./ToolCard";

const REMARK_PLUGINS = [remarkGfm];
const PreBlockContext = createContext(false);

const CodeBlockWithCopy: React.FC<{
  className?: string;
  children?: React.ReactNode;
}> = ({ className, children }) => {
  const [copied, setCopied] = useState(false);
  const rawText = String(children ?? "").replace(/\n$/, "");
  const match = /language-([\w+-]+)/.exec(className || "");
  const lang = match?.[1] ?? "code";

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(rawText);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore
    }
  };

  return (
    <div className="hmux-code-block my-2.5 overflow-hidden rounded-lg border border-[var(--border-default)] bg-[var(--bg-code)] text-slate-200">
      <div className="flex select-none items-center justify-between border-b border-slate-800 bg-slate-900/90 px-3 py-1 text-[11px] text-slate-400">
        <span className="font-mono uppercase">{lang}</span>
        <button
          type="button"
          onClick={() => void handleCopy()}
          className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-slate-300 hover:bg-slate-800 hover:text-white"
        >
          {copied ? (
            <>
              <IconCheck size={12} className="text-emerald-400" />
              <span className="text-emerald-400">已复制</span>
            </>
          ) : (
            <>
              <IconCopy size={12} />
              <span>复制代码</span>
            </>
          )}
        </button>
      </div>
      <pre className="!m-0 overflow-x-auto !border-0 !bg-transparent p-3 text-slate-100 select-text">
        <code className={className}>{rawText}</code>
      </pre>
    </div>
  );
};

const MarkdownPre: Components["pre"] = ({ children }) => (
  <PreBlockContext.Provider value={true}>{children}</PreBlockContext.Provider>
);

const MarkdownCode: Components["code"] = ({ className, children }) => {
  const inPre = useContext(PreBlockContext);
  if (inPre) {
    return <CodeBlockWithCopy className={className}>{children}</CodeBlockWithCopy>;
  }
  return <code className={className}>{children}</code>;
};

const MarkdownTable: Components["table"] = ({ children }) => (
  <div className="my-2.5 overflow-x-auto rounded-lg border border-[var(--border-default)]">
    <table className="!m-0 w-full border-collapse text-[13px]">{children}</table>
  </div>
);

const MarkdownAnchor: Components["a"] = ({ href, children }) => (
  <a href={href} target="_blank" rel="noopener noreferrer">
    {children}
  </a>
);

/**
 * Module-scoped static component map so ReactMarkdown never sees recreated
 * component functions across re-renders (preventing DOM node unmount/remount
 * that would reset `window.getSelection()` during mouse selection & copy).
 */
const MARKDOWN_COMPONENTS: Components = {
  pre: MarkdownPre,
  code: MarkdownCode,
  table: MarkdownTable,
  a: MarkdownAnchor,
};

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
      className="max-w-3xl rounded-2xl rounded-br-sm border px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap select-text shadow-2xs"
    >
      {text}
    </div>
    <div className="opacity-0 transition-opacity group-hover:opacity-100">
      <CopyMessageAction text={text} />
    </div>
  </div>
));
UserBubble.displayName = "UserBubble";

const AssistantBubble = memo<{ text: string }>(({ text }) => (
  <div className="group max-w-4xl">
    <div className="hmux-elevated markdown-body rounded-2xl rounded-tl-sm border px-4 py-3 text-sm select-text">
      <ReactMarkdown
        remarkPlugins={REMARK_PLUGINS}
        components={MARKDOWN_COMPONENTS}
      >
        {text}
      </ReactMarkdown>
    </div>
    <div className="mt-1 flex justify-start opacity-0 transition-opacity group-hover:opacity-100">
      <CopyMessageAction text={text} />
    </div>
  </div>
));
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
}>(({ text, timestamp, updatedAt, endedAt, isStreaming }) => {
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
    }, 250);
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

  const preview = extractThoughtPreview(text, isStreaming);
  const lineCount = text.trim() ? text.trim().split("\n").length : 0;
  const isLongThought = lineCount > 14 || text.length > 680;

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
      className="hmux-thought-card group/thought max-w-4xl overflow-hidden rounded-xl border text-xs"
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
            className={`inline-flex cursor-pointer items-center gap-1 rounded-md px-1.5 py-0.5 text-[10.5px] text-[var(--text-muted)] transition-all hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)] ${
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
              <ReactMarkdown
                remarkPlugins={REMARK_PLUGINS}
                components={MARKDOWN_COMPONENTS}
              >
                {text}
              </ReactMarkdown>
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

const PlanCard = memo<{ entries: PlanEntry[]; markdown?: string }>(
  ({ entries, markdown }) => {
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
                className="h-full bg-indigo-500 transition-all duration-300"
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
            <ReactMarkdown
              remarkPlugins={REMARK_PLUGINS}
              components={MARKDOWN_COMPONENTS}
            >
              {markdown}
            </ReactMarkdown>
          </div>
        )}
      </div>
    );
  }
);
PlanCard.displayName = "PlanCard";

const SubAgentEventCard: React.FC<{
  childTabId: string;
  agentName: string;
  subAgentMode: string | null;
}> = ({ childTabId, agentName, subAgentMode }) => {
  const { state, selectTab, openInSplit, setApprovalCenterOpen } = useHub();
  const childSession = state.sessions[childTabId];
  const pendingCount =
    (state.pendingPermissions[childTabId] ?? []).length +
    (state.pendingElicitations[childTabId] ?? []).length;
  const childTimeline = state.timelines[childTabId] ?? [];
  const lastAssistant = [...childTimeline]
    .reverse()
    .find((item) => item.kind === "assistant");

  return (
    <div className="rounded-xl border border-indigo-500/35 bg-indigo-500/[0.06] px-4 py-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span className="flex h-6 w-6 items-center justify-center rounded-lg bg-indigo-500/20 text-indigo-600 dark:text-indigo-300">
            <IconNetwork size={14} />
          </span>
          <div>
            <div className="flex items-center gap-2">
              <span className="font-semibold text-[var(--text-primary)]">
                已拉起协作子代理 · {childSession?.agent_name ?? agentName}
              </span>
              {childSession ? (
                <StatusPill status={childSession.status} />
              ) : (
                <span className="rounded bg-slate-500/20 px-1.5 py-0.5 text-[10px] text-[var(--text-muted)]">
                  已结束
                </span>
              )}
              {(childSession?.sub_agent_mode ?? subAgentMode) && (
                <span className="rounded border border-amber-500/30 bg-amber-500/10 px-1.5 py-0.5 text-[10px] font-medium text-amber-600 dark:text-amber-300">
                  {childSession?.sub_agent_mode ?? subAgentMode}
                </span>
              )}
            </div>
            <div className="mt-0.5 text-[11px] text-[var(--text-muted)]">
              会话 ID: <code className="font-mono">{childTabId.slice(0, 8)}</code> · 已产生{" "}
              {childTimeline.length} 条消息/工具事件
            </div>
          </div>
        </div>

        {childSession && (
          <div className="flex select-none items-center gap-1.5">
            {pendingCount > 0 && (
              <button
                type="button"
                onClick={() => setApprovalCenterOpen(true)}
                className="inline-flex items-center gap-1 rounded-lg bg-amber-500 px-2.5 py-1 text-[11px] font-semibold text-slate-950 shadow-xs hover:bg-amber-400"
              >
                <IconShieldAlert size={12} />
                <span>待处理 ({pendingCount})</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => openInSplit(childTabId)}
              className="inline-flex items-center gap-1 rounded-lg bg-indigo-600 px-2.5 py-1 text-[11px] font-medium text-white shadow-xs hover:bg-indigo-500"
            >
              <IconColumns size={12} />
              <span>分屏并列查看</span>
            </button>
            <button
              type="button"
              onClick={() => selectTab(childTabId, "primary")}
              className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
            >
              切换至子会话
            </button>
          </div>
        )}
      </div>

      {lastAssistant && lastAssistant.kind === "assistant" && (
        <div className="mt-2.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-3 py-2 text-[11px] text-[var(--text-secondary)] select-text">
          <div className="mb-0.5 select-none text-[10px] font-medium text-[var(--text-muted)]">
            最新回复摘要:
          </div>
          <div className="line-clamp-2 whitespace-pre-wrap">{lastAssistant.text}</div>
        </div>
      )}
    </div>
  );
};

function hasActiveSelectionIn(container: HTMLElement | null): boolean {
  if (!container || typeof window === "undefined") return false;
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || sel.rangeCount === 0) return false;
  return (
    (sel.anchorNode !== null && container.contains(sel.anchorNode)) ||
    (sel.focusNode !== null && container.contains(sel.focusNode))
  );
}

export const ChatStream: React.FC<{
  items: TimelineItem[];
  session: SessionSnapshot;
  onQuickPrompt?: (text: string) => void;
}> = ({ items, session, onQuickPrompt }) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const stickToBottomRef = useRef(true);
  const lastScrollTopRef = useRef(0);
  const prevTabIdRef = useRef(session.tab_id);
  const prevItemsLenRef = useRef(items.length);
  const showScrollBottomRef = useRef(false);
  const isPointerSelectingRef = useRef(false);
  const [showScrollBottom, setShowScrollBottom] = useState(false);

  useEffect(() => {
    const onMouseUp = () => {
      isPointerSelectingRef.current = false;
    };
    window.addEventListener("mouseup", onMouseUp);
    return () => window.removeEventListener("mouseup", onMouseUp);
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
    if (
      el &&
      stickToBottomRef.current &&
      (tabChanged ||
        userJustSent ||
        (!isPointerSelectingRef.current && !hasActiveSelectionIn(el)))
    ) {
      el.scrollTop = el.scrollHeight;
      lastScrollTopRef.current = el.scrollTop;
    }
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
      <div className="flex min-h-0 flex-1 flex-col items-center justify-center overflow-y-auto overscroll-contain px-6 py-8 text-center">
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
                  className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel)] px-3 py-2 text-left text-xs text-[var(--text-secondary)] shadow-2xs transition-all hover:border-indigo-500/50 hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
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
    <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
      <div
        ref={containerRef}
        onScroll={handleScroll}
        onMouseDown={() => {
          isPointerSelectingRef.current = true;
        }}
        className="min-h-0 flex-1 space-y-3.5 overflow-y-auto overscroll-contain px-4 py-4 sm:px-5"
      >
        {items.map((item, idx) => {
          switch (item.kind) {
            case "user":
              return <UserBubble key={item.id} text={item.text} />;
            case "assistant":
              return <AssistantBubble key={item.id} text={item.text} />;
            case "thought":
              return (
                <ThoughtBlock
                  key={item.id}
                  text={item.text}
                  timestamp={item.timestamp}
                  updatedAt={item.updatedAt}
                  endedAt={item.endedAt}
                  isStreaming={
                    idx === items.length - 1 && session.status === "running"
                  }
                />
              );
            case "tool":
              return (
                <ToolCard
                  key={item.id}
                  tool={item.tool}
                  sessionTabId={session.tab_id}
                />
              );
            case "plan":
              return (
                <PlanCard
                  key={item.id}
                  entries={item.entries}
                  markdown={item.markdown}
                />
              );
            case "subagent":
              return (
                <SubAgentEventCard
                  key={item.id}
                  childTabId={item.childTabId}
                  agentName={item.agentName}
                  subAgentMode={item.subAgentMode}
                />
              );
          }
        })}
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
};
