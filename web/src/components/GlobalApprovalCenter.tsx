import React, { useState } from "react";
import { useHub } from "../store/hubStore";
import type {
  PendingElicitationItem,
  PendingPermissionItem,
  PermissionOption,
} from "../types/protocol";
import { ElicitationRequestCard } from "./ElicitationBar";
import { IconCheck, IconColumns, IconShieldAlert, IconX } from "./Icons";

export const GlobalApprovalCenter: React.FC = () => {
  const {
    state,
    allPendingPermissions,
    allPendingElicitations,
    setApprovalCenterOpen,
    selectTab,
    openInSplit,
    resolvePermission,
  } = useHub();

  const [submittingId, setSubmittingId] = useState<string | null>(null);

  // Check if there are background permissions/elicitations not currently visible in active/secondary pane
  const visibleTabIds = new Set<string>();
  if (state.activeTabId) visibleTabIds.add(state.activeTabId);
  if (state.splitMode && state.secondaryTabId) visibleTabIds.add(state.secondaryTabId);

  const backgroundPermissions = allPendingPermissions.filter(
    (item) => !visibleTabIds.has(item.tabId)
  );
  const backgroundElicitations = allPendingElicitations.filter(
    (item) => !visibleTabIds.has(item.tabId)
  );
  const backgroundTotal = backgroundPermissions.length + backgroundElicitations.length;
  const backgroundFirstAgent =
    backgroundPermissions[0]?.session?.agent_name ??
    backgroundElicitations[0]?.session?.agent_name ??
    "后台会话";

  const handleDecision = async (
    requestId: string,
    decision: { outcome: "selected"; option_id: string } | { outcome: "cancelled" }
  ) => {
    setSubmittingId(requestId);
    try {
      await resolvePermission(requestId, decision);
    } finally {
      setSubmittingId(null);
    }
  };

  const buttonStyle = (kind: PermissionOption["kind"]) => {
    if (kind === "allow_once" || kind === "allow_always") {
      return "bg-emerald-600 hover:bg-emerald-500 text-white";
    }
    if (kind === "reject_once" || kind === "reject_always") {
      return "bg-rose-600/85 hover:bg-rose-500 text-white";
    }
    return "bg-[var(--bg-surface)] hover:bg-[var(--bg-surface-hover)] text-[var(--text-primary)] border border-[var(--border-default)]";
  };

  const renderPermissionCard = (item: PendingPermissionItem) => {
    const { tabId, session, parentSession, request } = item;
    const tc = request.toolCall ?? request.tool_call;
    const toolTitle = tc?.title ?? "Agent 请求执行操作";
    const toolKind = tc?.kind;
    const rawInput = tc?.rawInput;
    const isBusy = submittingId === request.request_id;

    return (
      <div
        key={request.request_id}
        className="hmux-elevated rounded-xl border border-amber-500/40 p-4 text-xs"
      >
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div>
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="font-bold text-[var(--text-primary)]">
                {session?.agent_name ?? tabId}
              </span>
              {parentSession && (
                <span className="text-[var(--text-muted)]">
                  (由父会话 <strong>{parentSession.agent_name}</strong> 委派)
                </span>
              )}
              {request.is_read_only_subagent && (
                <span className="rounded border border-rose-500/40 bg-rose-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-rose-500">
                  ⚠️ 只读子代理请求权限
                </span>
              )}
              {toolKind && (
                <span className="rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-secondary)]">
                  {toolKind}
                </span>
              )}
            </div>
            {session?.cwd && (
              <div className="mt-0.5 font-mono text-[11px] text-[var(--text-muted)]">
                {session.cwd}
              </div>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                openInSplit(tabId);
                setApprovalCenterOpen(false);
              }}
              className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
            >
              <IconColumns size={12} />
              <span>分屏查看</span>
            </button>
            <button
              type="button"
              onClick={() => {
                selectTab(tabId, "primary");
                setApprovalCenterOpen(false);
              }}
              className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
            >
              跳转主屏
            </button>
          </div>
        </div>

        <div className="mt-2.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] p-2.5">
          <div className="font-medium text-[var(--text-primary)]">{toolTitle}</div>
          {rawInput !== undefined && rawInput !== null && (
            <pre className="mt-1.5 max-h-32 overflow-auto rounded bg-[var(--bg-code)] p-2 font-mono text-[11px] text-slate-200">
              {JSON.stringify(rawInput, null, 2)}
            </pre>
          )}
        </div>

        <div className="mt-3 flex flex-wrap items-center justify-end gap-2">
          {request.options.map((opt) => (
            <button
              key={opt.optionId}
              type="button"
              disabled={isBusy}
              onClick={() =>
                void handleDecision(request.request_id, {
                  outcome: "selected",
                  option_id: opt.optionId,
                })
              }
              className={`rounded-lg px-3 py-1.5 text-xs font-medium transition-colors disabled:opacity-50 ${buttonStyle(
                opt.kind
              )}`}
            >
              {opt.name}
            </button>
          ))}
          <button
            type="button"
            disabled={isBusy}
            onClick={() =>
              void handleDecision(request.request_id, { outcome: "cancelled" })
            }
            className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] disabled:opacity-50"
          >
            取消请求
          </button>
        </div>
      </div>
    );
  };

  const renderElicitationCard = (item: PendingElicitationItem) => {
    const { tabId, session, parentSession, request } = item;
    return (
      <div
        key={request.request_id}
        className="hmux-elevated rounded-xl border border-violet-500/45 p-4 text-xs"
      >
        <div className="mb-3 flex flex-wrap items-start justify-between gap-2 border-b border-[var(--border-subtle)] pb-2.5">
          <div>
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="font-bold text-[var(--text-primary)]">
                {session?.agent_name ?? tabId}
              </span>
              {parentSession && (
                <span className="text-[var(--text-muted)]">
                  (由父会话 <strong>{parentSession.agent_name}</strong> 委派)
                </span>
              )}
            </div>
            {session?.cwd && (
              <div className="mt-0.5 font-mono text-[11px] text-[var(--text-muted)]">
                {session.cwd}
              </div>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                openInSplit(tabId);
                setApprovalCenterOpen(false);
              }}
              className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
            >
              <IconColumns size={12} />
              <span>分屏查看</span>
            </button>
            <button
              type="button"
              onClick={() => {
                selectTab(tabId, "primary");
                setApprovalCenterOpen(false);
              }}
              className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
            >
              跳转主屏
            </button>
          </div>
        </div>

        <ElicitationRequestCard tabId={tabId} request={request} compact />
      </div>
    );
  };

  const totalPending = allPendingPermissions.length + allPendingElicitations.length;

  return (
    <>
      {/* Floating Background Approval Banner when another tab/sub-agent is waiting for permission or elicitation */}
      {!state.approvalCenterOpen && backgroundTotal > 0 && (
        <div className="fixed right-5 bottom-14 z-40 max-w-sm animate-bounce">
          <div className="hmux-float flex items-center justify-between gap-3 rounded-xl border border-amber-500/60 px-3.5 py-2.5 text-xs">
            <div className="flex items-center gap-2">
              <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-amber-500 text-slate-950">
                <IconShieldAlert size={16} />
              </span>
              <div>
                <div className="font-bold text-[var(--text-primary)]">
                  后台会话有 {backgroundTotal} 项待审批 / 待输入请求
                </div>
                <div className="text-[11px] text-[var(--text-muted)]">
                  来自 {backgroundFirstAgent}
                </div>
              </div>
            </div>
            <button
              type="button"
              onClick={() => setApprovalCenterOpen(true)}
              className="shrink-0 rounded-lg bg-amber-500 px-2.5 py-1.5 font-semibold text-slate-950 hover:bg-amber-400"
            >
              立即处理
            </button>
          </div>
        </div>
      )}

      {/* Modal Dialog */}
      {state.approvalCenterOpen && (
        <div
          onClick={() => setApprovalCenterOpen(false)}
          className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--bg-backdrop)] p-4 backdrop-blur-xs"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="hmux-float flex max-h-[82vh] w-full max-w-2xl flex-col rounded-2xl border p-5"
          >
            <div className="flex items-center justify-between border-b border-[var(--border-subtle)] pb-3">
              <div className="flex items-center gap-2">
                <span className="flex h-7 w-7 items-center justify-center rounded-lg bg-amber-500/20 text-amber-500">
                  <IconShieldAlert size={16} />
                </span>
                <div>
                  <h2 className="text-sm font-bold text-[var(--text-primary)]">
                    跨会话全局审批与交互中心
                  </h2>
                  <p className="text-[11px] text-[var(--text-muted)]">
                    集中查看并处理所有主会话与子代理的 ACP 权限请求与 Elicitation 信息采集
                  </p>
                </div>
              </div>
              <button
                type="button"
                onClick={() => setApprovalCenterOpen(false)}
                className="rounded-lg p-1.5 text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              >
                <IconX size={16} />
              </button>
            </div>

            <div className="mt-4 flex-1 space-y-3 overflow-y-auto pr-1">
              {totalPending === 0 ? (
                <div className="flex flex-col items-center justify-center py-12 text-center">
                  <div className="mb-2 flex h-10 w-10 items-center justify-center rounded-full bg-emerald-500/15 text-emerald-500">
                    <IconCheck size={20} />
                  </div>
                  <div className="text-xs font-semibold text-[var(--text-primary)]">
                    当前没有任何挂起的审批或信息采集请求
                  </div>
                  <p className="mt-1 text-[11px] text-[var(--text-muted)]">
                    当任何 Agent 或子代理请求工具权限或发起 ACP Elicitation 时，将自动在此处汇总提醒
                  </p>
                </div>
              ) : (
                <>
                  {allPendingElicitations.map(renderElicitationCard)}
                  {allPendingPermissions.map(renderPermissionCard)}
                </>
              )}
            </div>
          </div>
        </div>
      )}
    </>
  );
};
