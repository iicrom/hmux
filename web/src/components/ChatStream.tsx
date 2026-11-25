import React, { useEffect, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { useHub } from "../store/hubStore";
import type { PlanEntry, SessionSnapshot, TimelineItem } from "../types/protocol";
import {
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

const CodeBlockWithCopy: React.FC<{
  className?: string;
  children?: React.ReactNode;
}> = ({ className, children }) => {
  const [copied, setCopied] = useState(false);
  const rawText = String(children ?? "").replace(/\n$/, "");
  const match = /language-(\w+)/.exec(className || "");
  const isInline = !match && !rawText.includes("\n");

  if (isInline) {
    return <code className={className}>{children}</code>;
  }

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
    <div className="my-2.5 overflow-hidden rounded-lg border border-[var(--border-default)] bg-[var(--bg-code)] text-slate-200">
      <div className="flex items-center justify-between border-b border-slate-800 bg-slate-900/90 px-3 py-1 text-[11px] text-slate-400">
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
      <pre className="!m-0 overflow-x-auto !border-0 !bg-transparent p-3 font-mono text-xs leading-relaxed text-slate-100">
        <code className={className}>{rawText}</code>
      </pre>
    </div>
  );
};

const ThoughtBlock: React.FC<{ text: string }> = ({ text }) => {
  const [open, setOpen] = useState(false);
  const preview = text.trim().split("\n")[0]?.slice(0, 75) ?? "";

  return (
    <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] text-xs">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center justify-between gap-2 px-3.5 py-2 text-left text-[var(--text-muted)] transition-colors hover:text-[var(--text-primary)]"
      >
        <div className="flex min-w-0 items-center gap-2">
          {open ? <IconChevronDown size={13} /> : <IconChevronRight size={13} />}
          <span className="font-medium text-[var(--text-secondary)]">思考推理过程</span>
          {!open && preview && (
            <span className="truncate text-[11px] text-[var(--text-muted)] opacity-80">
              — {preview}
            </span>
          )}
        </div>
        <span className="shrink-0 font-mono text-[10px] text-[var(--text-muted)]">
          {text.length} chars
        </span>
      </button>
      {open && (
        <div className="border-t border-[var(--border-subtle)] px-3.5 py-2.5 whitespace-pre-wrap leading-relaxed text-[var(--text-secondary)]">
          {text}
        </div>
      )}
    </div>
  );
};

const PlanCard: React.FC<{ entries: PlanEntry[]; markdown?: string }> = ({
  entries,
  markdown,
}) => {
  const completed = entries.filter((e) => e.status === "completed").length;
  const pct = entries.length > 0 ? Math.round((completed / entries.length) * 100) : 0;

  return (
    <div className="rounded-xl border border-indigo-500/30 bg-indigo-500/[0.06] p-3.5 text-xs">
      <div className="mb-2 flex items-center justify-between">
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
          <ul className="space-y-1.5">
            {entries.map((entry, idx) => (
              <li
                key={idx}
                className="flex items-start gap-2 text-[var(--text-primary)]"
              >
                <span
                  className={`mt-0.5 font-bold ${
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
        <div className="markdown-body mt-2 text-xs">
          <ReactMarkdown remarkPlugins={[remarkGfm]}>{markdown}</ReactMarkdown>
        </div>
      )}
    </div>
  );
};

const SubAgentEventCard: React.FC<{
  childTabId: string;
  agentName: string;
  subAgentMode: string | null;
}> = ({ childTabId, agentName, subAgentMode }) => {
  const { state, selectTab, openInSplit, setApprovalCenterOpen } = useHub();
  const childSession = state.sessions[childTabId];
  const pendingCount = (state.pendingPermissions[childTabId] ?? []).length;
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
          <div className="flex items-center gap-1.5">
            {pendingCount > 0 && (
              <button
                type="button"
                onClick={() => setApprovalCenterOpen(true)}
                className="inline-flex items-center gap-1 rounded-lg bg-amber-500 px-2.5 py-1 text-[11px] font-semibold text-slate-950 shadow-xs hover:bg-amber-400"
              >
                <IconShieldAlert size={12} />
                <span>待审批 ({pendingCount})</span>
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
        <div className="mt-2.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-3 py-2 text-[11px] text-[var(--text-secondary)]">
          <div className="mb-0.5 text-[10px] font-medium text-[var(--text-muted)]">
            最新回复摘要:
          </div>
          <div className="line-clamp-2 whitespace-pre-wrap">{lastAssistant.text}</div>
        </div>
      )}
    </div>
  );
};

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
  const [showScrollBottom, setShowScrollBottom] = useState(false);

  const handleScroll = () => {
    const el = containerRef.current;
    if (!el) return;
    const distFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    const scrolledUp = el.scrollTop < lastScrollTopRef.current - 2;
    lastScrollTopRef.current = el.scrollTop;

    if (scrolledUp && distFromBottom > 24) {
      stickToBottomRef.current = false;
    } else if (distFromBottom <= 32) {
      stickToBottomRef.current = true;
    }
    setShowScrollBottom(distFromBottom > 120);
  };

  const scrollToBottom = (behavior: ScrollBehavior = "auto") => {
    const el = containerRef.current;
    if (!el) return;
    stickToBottomRef.current = true;
    setShowScrollBottom(false);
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
      setShowScrollBottom(false);
    }

    if (stickToBottomRef.current) {
      const el = containerRef.current;
      if (el) {
        el.scrollTop = el.scrollHeight;
        lastScrollTopRef.current = el.scrollTop;
      }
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
    <div
      ref={containerRef}
      onScroll={handleScroll}
      className="relative min-h-0 flex-1 space-y-3.5 overflow-y-auto overscroll-contain px-4 py-4 sm:px-5"
    >
      {items.map((item) => {
        switch (item.kind) {
          case "user":
            return (
              <div key={item.id} className="flex justify-end">
                <div
                  style={{
                    backgroundColor: "var(--user-bubble-bg)",
                    color: "var(--user-bubble-text)",
                    borderColor: "var(--user-bubble-border)",
                  }}
                  className="max-w-3xl rounded-2xl rounded-br-sm border px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap shadow-2xs"
                >
                  {item.text}
                </div>
              </div>
            );
          case "assistant":
            return (
              <div
                key={item.id}
                className="hmux-elevated markdown-body max-w-4xl rounded-2xl rounded-tl-sm border px-4 py-3 text-sm"
              >
                <ReactMarkdown
                  remarkPlugins={[remarkGfm]}
                  components={{
                    code({ className, children }) {
                      return (
                        <CodeBlockWithCopy className={className}>
                          {children}
                        </CodeBlockWithCopy>
                      );
                    },
                    pre({ children }) {
                      return <>{children}</>;
                    },
                  }}
                >
                  {item.text}
                </ReactMarkdown>
              </div>
            );
          case "thought":
            return <ThoughtBlock key={item.id} text={item.text} />;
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
      {showScrollBottom && (
        <div className="pointer-events-none sticky bottom-2 flex justify-center">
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
