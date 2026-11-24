import React, { useState } from "react";
import { useHub } from "../store/hubStore";
import type { PaneTarget, SessionSnapshot } from "../types/protocol";
import { ChatStream } from "./ChatStream";
import {
  IconCheck,
  IconColumns,
  IconCopy,
  IconFolder,
  IconNetwork,
  IconPlus,
  IconSend,
  IconShieldAlert,
  IconStop,
  IconSwap,
  IconX,
} from "./Icons";
import { PermissionBar } from "./PermissionBar";
import { StatusDot, StatusPill } from "./StatusBadge";

export const SessionPane: React.FC<{
  tabId: string | null;
  pane: PaneTarget;
}> = ({ tabId, pane }) => {
  const {
    state,
    selectTab,
    openInSplit,
    setSplitMode,
    swapPanes,
    setFocusedPane,
    setNewModalOpen,
    setApprovalCenterOpen,
    sendPrompt,
    cancelSession,
    closeSession,
  } = useHub();

  const [input, setInput] = useState("");
  const [sendError, setSendError] = useState<string | null>(null);
  const [cwdCopied, setCwdCopied] = useState(false);

  const session = tabId ? state.sessions[tabId] : undefined;
  const timeline = tabId ? (state.timelines[tabId] ?? []) : [];
  const isFocused = state.focusedPane === pane;

  const parentSession =
    session?.parent_tab_id ? state.sessions[session.parent_tab_id] : undefined;
  const childSessions = (session?.child_tab_ids ?? [])
    .map((id) => state.sessions[id])
    .filter((c): c is SessionSnapshot => Boolean(c));

  const handleCopyCwd = async () => {
    if (!session) return;
    try {
      await navigator.clipboard.writeText(session.cwd);
      setCwdCopied(true);
      setTimeout(() => setCwdCopied(false), 1500);
    } catch {
      // ignore
    }
  };

  const handleSend = async (overrideText?: string) => {
    const textToSend = (overrideText ?? input).trim();
    if (
      !session ||
      !textToSend ||
      (session.status !== "idle" && session.status !== "starting")
    ) {
      return;
    }
    setSendError(null);
    if (overrideText === undefined) {
      setInput("");
    }
    try {
      await sendPrompt(session.tab_id, textToSend);
    } catch (err) {
      setSendError(err instanceof Error ? err.message : String(err));
    }
  };

  // Empty Pane State
  if (!session) {
    const otherSessions = state.sessionOrder
      .map((id) => state.sessions[id])
      .filter(
        (s): s is SessionSnapshot =>
          Boolean(s) &&
          (pane === "primary" ? true : s.tab_id !== state.activeTabId)
      );

    return (
      <div
        onClick={() => setFocusedPane(pane)}
        className="flex min-w-0 flex-1 flex-col items-center justify-center p-6 text-center"
      >
        <div className="hmux-elevated max-w-md rounded-2xl border p-6">
          <div className="mx-auto mb-3 flex h-11 w-11 items-center justify-center rounded-xl bg-indigo-500/15 text-indigo-500">
            {pane === "secondary" ? <IconColumns size={20} /> : <IconNetwork size={20} />}
          </div>

          <h3 className="text-base font-semibold text-[var(--text-primary)]">
            {pane === "secondary"
              ? "选择或新建副屏并列会话"
              : "欢迎使用 Hmux 本地多 Agent 聚合工作台"}
          </h3>

          <p className="mt-1.5 text-xs leading-relaxed text-[var(--text-muted)]">
            {pane === "secondary"
              ? "将主会话与协作子代理（或另一个本地 Agent）左右并排同屏对比，实时观察任务委派与代码审查过程。"
              : "基于 Rust ACP SDK 构建，支持多 Agent 并行托管、项目级按需 Loopback MCP 子代理协作与全局统一审批。"}
          </p>

          {otherSessions.length > 0 && (
            <div className="mt-4 space-y-1.5 text-left">
              <div className="text-[11px] font-medium text-[var(--text-muted)]">
                选择已有会话在此屏打开:
              </div>
              <div className="max-h-44 space-y-1 overflow-y-auto">
                {otherSessions.map((s) => (
                  <button
                    key={s.tab_id}
                    type="button"
                    onClick={() => selectTab(s.tab_id, pane)}
                    className="flex w-full items-center justify-between rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-3 py-2 text-xs text-[var(--text-primary)] transition-colors hover:border-indigo-500/50 hover:bg-[var(--bg-surface-hover)]"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <StatusDot status={s.status} />
                      <span className="font-medium">{s.agent_name}</span>
                      {s.depth > 0 && (
                        <span className="rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] text-amber-500">
                          子代理
                        </span>
                      )}
                    </div>
                    <span className="truncate font-mono text-[11px] text-[var(--text-muted)]">
                      {s.cwd.split("/").filter(Boolean).pop() || s.cwd}
                    </span>
                  </button>
                ))}
              </div>
            </div>
          )}

          <div className="mt-5 flex items-center justify-center gap-2">
            <button
              type="button"
              onClick={() => setNewModalOpen(true, pane)}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white shadow-xs hover:bg-indigo-500"
            >
              <IconPlus size={14} />
              <span>在此屏新建会话</span>
            </button>
            {pane === "secondary" && (
              <button
                type="button"
                onClick={() => setSplitMode(false)}
                className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-3.5 py-2 text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
              >
                关闭副屏
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }

  const canSend =
    (session.status === "idle" || session.status === "starting") &&
    input.trim().length > 0;
  const isBusy =
    session.status === "running" || session.status === "waiting_permission";

  return (
    <section
      onClick={() => setFocusedPane(pane)}
      className={`flex min-w-0 flex-1 flex-col transition-colors ${
        state.splitMode && isFocused
          ? "ring-1 ring-inset ring-indigo-500/30"
          : ""
      }`}
    >
      {/* Session Header Bar */}
      <div className="hmux-panel-alt flex min-h-11 shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-1.5">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          {state.splitMode && (
            <span
              className={`rounded px-1.5 py-0.5 text-[10px] font-bold uppercase ${
                pane === "primary"
                  ? "bg-indigo-500/20 text-indigo-600 dark:text-indigo-300"
                  : "bg-sky-500/20 text-sky-600 dark:text-sky-300"
              }`}
            >
              {pane === "primary" ? "主屏" : "副屏"}
            </span>
          )}

          <span className="text-sm font-bold text-[var(--text-primary)]">
            {session.agent_name}
          </span>

          {session.title && (
            <span className="max-w-xs truncate rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-xs font-medium text-[var(--text-secondary)]">
              {session.title}
            </span>
          )}

          <StatusPill status={session.status} />

          {session.is_external && (
            <span
              className="inline-flex items-center gap-1 rounded-md border border-emerald-500/35 bg-emerald-500/15 px-2 py-0.5 font-mono text-[11px] font-semibold text-emerald-600 dark:text-emerald-300"
              title="已接入系统中正在运行的外部 Agent 进程，实时同步对话流"
            >
              <span>外部进程 · PID {session.pid}</span>
            </span>
          )}

          {/* Parent Session Breadcrumb if this is a sub-agent */}
          {parentSession ? (
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => selectTab(parentSession.tab_id, pane)}
                className="inline-flex items-center gap-1 rounded-md border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 text-[11px] font-medium text-amber-600 hover:bg-amber-500/20 dark:text-amber-300"
                title="点击切换回父会话"
              >
                <span>↑ 父会话: {parentSession.agent_name}</span>
              </button>
              <span className="rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 text-[10px] text-[var(--text-muted)]">
                {session.sub_agent_mode ?? "read-only"} · D{session.depth}
              </span>
            </div>
          ) : (
            <span
              className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[11px] font-medium ${
                session.collaboration_enabled
                  ? "border-indigo-500/30 bg-indigo-500/10 text-indigo-600 dark:text-indigo-300"
                  : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-muted)]"
              }`}
            >
              <IconNetwork size={11} />
              <span>
                {session.collaboration_enabled ? "协作已启用 (Depth 0)" : "独立会话"}
              </span>
            </span>
          )}

          {/* Copyable Working Directory Pill */}
          <button
            type="button"
            onClick={() => void handleCopyCwd()}
            className="inline-flex max-w-xs items-center gap-1.5 truncate rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 font-mono text-[11px] text-[var(--text-secondary)] transition-colors hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
            title={`点击复制工作目录: ${session.cwd}`}
          >
            <IconFolder size={11} className="shrink-0 opacity-70" />
            <span className="truncate">{session.cwd}</span>
            {cwdCopied ? (
              <IconCheck size={11} className="shrink-0 text-emerald-500" />
            ) : (
              <IconCopy size={10} className="shrink-0 opacity-60" />
            )}
          </button>

          {session.error_message && (
            <span
              className="max-w-xs truncate rounded bg-rose-500/15 px-2 py-0.5 text-[11px] font-medium text-rose-500"
              title={session.error_message}
            >
              {session.error_message}
            </span>
          )}
        </div>

        {/* Right Pane Actions */}
        <div className="flex shrink-0 items-center gap-1.5">
          {!state.splitMode && (
            <button
              type="button"
              onClick={() => {
                if (childSessions.length > 0) {
                  openInSplit(childSessions[0].tab_id);
                } else if (parentSession) {
                  openInSplit(parentSession.tab_id);
                } else {
                  setSplitMode(true);
                }
              }}
              className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2.5 py-1 text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
              title="开启左右分屏并列视图"
            >
              <IconColumns size={13} />
              <span>分屏对比</span>
            </button>
          )}

          {state.splitMode && pane === "secondary" && (
            <>
              <button
                type="button"
                onClick={swapPanes}
                className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-1 text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
                title="与主屏交换位置"
              >
                <IconSwap size={13} />
              </button>
              <button
                type="button"
                onClick={() => setSplitMode(false)}
                className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-1 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                title="退出分屏模式"
              >
                退出分屏
              </button>
            </>
          )}

          <button
            type="button"
            onClick={() => void cancelSession(session.tab_id)}
            disabled={!isBusy}
            className="inline-flex items-center gap-1 rounded-lg border border-amber-500/40 bg-amber-500/10 px-2.5 py-1 text-xs font-medium text-amber-600 transition-colors hover:bg-amber-500/20 disabled:opacity-35 dark:text-amber-300"
            title="发送 session/cancel (级联停止所有子会话)"
          >
            <IconStop size={11} />
            <span>停止</span>
          </button>

          <button
            type="button"
            onClick={() => void closeSession(session.tab_id)}
            className="inline-flex items-center gap-1 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1 text-xs font-medium text-rose-600 transition-colors hover:bg-rose-500/20 dark:text-rose-300"
            title={
              session.is_external
                ? "从 Hmux 断开此监控标签（不会终止外部正在运行的 Agent 进程）"
                : "关闭当前会话并销毁进程树"
            }
          >
            <IconX size={13} />
            <span>{session.is_external ? "断开接入" : "关闭"}</span>
          </button>
        </div>
      </div>

      {/* Non-blocking ACP initialization status banner */}
      {session.status === "starting" && (
        <div className="flex items-center justify-between gap-2 border-b border-indigo-500/30 bg-indigo-500/10 px-4 py-1.5 text-xs text-indigo-600 dark:text-indigo-300">
          <div className="flex items-center gap-2">
            <span className="h-2 w-2 animate-ping rounded-full bg-indigo-500" />
            <span>
              正在后台初始化 ACP 会话 (<code>initialize</code> → <code>session/new</code>)... 您可以提前输入指令，就绪后将自动发送。
            </span>
          </div>
          {session.pid && (
            <span className="shrink-0 font-mono text-[11px] opacity-80">
              PID {session.pid}
            </span>
          )}
        </div>
      )}

      {/* Sub-Agent Collaboration Fleet Strip (when parent session has child sessions) */}
      {childSessions.length > 0 && (
        <div className="flex items-center gap-2 overflow-x-auto border-b border-[var(--border-subtle)] bg-indigo-500/[0.05] px-4 py-1.5 text-xs">
          <span className="flex shrink-0 items-center gap-1 font-semibold text-indigo-600 dark:text-indigo-300">
            <IconNetwork size={13} />
            <span>协作子代理 ({childSessions.length}):</span>
          </span>

          <div className="flex items-center gap-1.5">
            {childSessions.map((child) => {
              const childPending = (state.pendingPermissions[child.tab_id] ?? []).length;
              const isOpenInOtherPane =
                (pane === "primary" &&
                  state.splitMode &&
                  state.secondaryTabId === child.tab_id) ||
                (pane === "secondary" && state.activeTabId === child.tab_id);

              return (
                <div
                  key={child.tab_id}
                  className={`flex items-center gap-1.5 rounded-lg border px-2.5 py-1 transition-all ${
                    isOpenInOtherPane
                      ? "border-indigo-500/50 bg-indigo-500/15"
                      : "border-[var(--border-default)] bg-[var(--bg-panel)]"
                  }`}
                >
                  <StatusDot status={child.status} size="sm" />
                  <button
                    type="button"
                    onClick={() => selectTab(child.tab_id, pane)}
                    className="font-medium text-[var(--text-primary)] hover:underline"
                  >
                    {child.agent_name}
                  </button>
                  <span className="text-[10px] text-[var(--text-muted)]">
                    ({child.sub_agent_mode ?? "read-only"})
                  </span>

                  {childPending > 0 && (
                    <button
                      type="button"
                      onClick={() => setApprovalCenterOpen(true)}
                      className="inline-flex items-center gap-0.5 rounded bg-amber-500 px-1.5 py-0.2 text-[10px] font-bold text-slate-950"
                    >
                      <IconShieldAlert size={10} />
                      <span>{childPending} 待批</span>
                    </button>
                  )}

                  {!isOpenInOtherPane && (
                    <button
                      type="button"
                      onClick={() => openInSplit(child.tab_id)}
                      className="ml-0.5 rounded p-0.5 text-indigo-500 hover:bg-indigo-500/15"
                      title="在副屏并列查看此子代理"
                    >
                      <IconColumns size={12} />
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Main Message Timeline */}
      <ChatStream
        items={timeline}
        session={session}
        onQuickPrompt={(text) => void handleSend(text)}
      />

      {/* Floating Permission Request Bar */}
      <PermissionBar tabId={session.tab_id} />

      {/* Prompt Input Composer */}
      <div className="hmux-panel border-t px-4 py-3">
        {sendError && (
          <div className="mb-2 flex items-center justify-between rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-1.5 text-xs text-rose-500">
            <span>{sendError}</span>
            <button
              type="button"
              onClick={() => setSendError(null)}
              className="ml-2 hover:opacity-75"
            >
              ✕
            </button>
          </div>
        )}

        <div className="flex items-end gap-2">
          <div className="relative flex-1">
            <textarea
              rows={2}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void handleSend();
                }
              }}
              placeholder={
                session.status === "idle"
                  ? `发送指令给 ${session.agent_name} (Enter 发送，Shift+Enter 换行)...`
                  : session.status === "starting"
                    ? `Agent 正在初始化中，可先输入指令给 ${session.agent_name} (Enter 入队自动发送)...`
                    : session.status === "waiting_permission"
                      ? "当前会话正在等待权限审批，请先在上方审批条或全局审批中心处理..."
                      : `Agent 正在执行中 (${session.status})...`
              }
              disabled={session.status !== "idle" && session.status !== "starting"}
              className="hmux-input w-full resize-none rounded-xl border px-3.5 py-2.5 text-sm placeholder-[var(--text-muted)] disabled:opacity-55"
            />
          </div>

          {isBusy ? (
            <button
              type="button"
              onClick={() => void cancelSession(session.tab_id)}
              className="flex h-11 shrink-0 items-center gap-1.5 rounded-xl border border-amber-500/50 bg-amber-500/15 px-4 text-xs font-semibold text-amber-600 transition-colors hover:bg-amber-500/25 dark:text-amber-300"
            >
              <IconStop size={13} />
              <span>停止生成</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={!canSend}
              onClick={() => void handleSend()}
              className="flex h-11 shrink-0 items-center gap-1.5 rounded-xl bg-indigo-600 px-4 text-xs font-semibold text-white shadow-xs transition-colors hover:bg-indigo-500 disabled:opacity-40"
            >
              <IconSend size={14} />
              <span>发送</span>
            </button>
          )}
        </div>
      </div>
    </section>
  );
};
