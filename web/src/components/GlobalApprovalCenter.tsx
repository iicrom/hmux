import React, { useEffect, useMemo, useState } from "react";
import {
  selectAllPendingElicitations,
  selectAllPendingPermissions,
  useHubActions,
  useHubSelector,
  type HubState,
} from "../store/hubStore";
import type {
  PendingElicitationItem,
  PendingPermissionItem,
  PermissionOption,
} from "../types/protocol";
import { ElicitationRequestCard } from "./ElicitationBar";
import { IconCheck, IconColumns, IconEye, IconShieldAlert } from "./Icons";
import { Modal } from "./Modal";
import { extractToolFileTargets, formatRelativePath } from "../utils/fileLinks";

const EMPTY_PENDING: PendingPermissionItem[] = [];
const EMPTY_ELICITS: PendingElicitationItem[] = [];

const selApprovalOpen = (s: HubState) => s.approvalCenterOpen;
const selActiveTabId = (s: HubState) => s.activeTabId;
const selSecondaryTabId = (s: HubState) => s.secondaryTabId;
const selSplitMode = (s: HubState) => s.splitMode;
const selectPendingPermissions = (s: HubState) => {
  const items = selectAllPendingPermissions(s);
  return items.length > 0 ? items : EMPTY_PENDING;
};
const selectPendingElicitations = (s: HubState) => {
  const items = selectAllPendingElicitations(s);
  return items.length > 0 ? items : EMPTY_ELICITS;
};

const GlobalApprovalCenterInner: React.FC = () => {
  const approvalCenterOpen = useHubSelector(selApprovalOpen);
  const activeTabId = useHubSelector(selActiveTabId);
  const secondaryTabId = useHubSelector(selSecondaryTabId);
  const splitMode = useHubSelector(selSplitMode);
  const allPendingPermissions = useHubSelector(selectPendingPermissions);
  const allPendingElicitations = useHubSelector(selectPendingElicitations);
  const { setApprovalCenterOpen, selectTab, openInSplit, resolvePermission, openFilePreview } =
    useHubActions();

  const [submittingId, setSubmittingId] = useState<string | null>(null);
  const [errorById, setErrorById] = useState<Record<string, string>>({});

  useEffect(() => {
    if (!approvalCenterOpen) {
      setErrorById({});
    }
  }, [approvalCenterOpen]);

  // Tabs currently visible in the primary/secondary panes.
  const visibleTabIds = useMemo(() => {
    const set = new Set<string>();
    if (activeTabId) set.add(activeTabId);
    if (splitMode && secondaryTabId) set.add(secondaryTabId);
    return set;
  }, [activeTabId, splitMode, secondaryTabId]);

  const backgroundPermissions = useMemo(
    () => allPendingPermissions.filter((item) => !visibleTabIds.has(item.tabId)),
    [allPendingPermissions, visibleTabIds]
  );
  const backgroundElicitations = useMemo(
    () => allPendingElicitations.filter((item) => !visibleTabIds.has(item.tabId)),
    [allPendingElicitations, visibleTabIds]
  );
  const backgroundTotal = backgroundPermissions.length + backgroundElicitations.length;
  const totalPending = allPendingPermissions.length + allPendingElicitations.length;
  const backgroundFirstAgent =
    backgroundPermissions[0]?.session?.agent_name ??
    backgroundElicitations[0]?.session?.agent_name ??
    "后台会话";

  const handleDecision = async (
    requestId: string,
    decision: { outcome: "selected"; option_id: string } | { outcome: "cancelled" }
  ) => {
    setSubmittingId(requestId);
    setErrorById((prev) => {
      if (!(requestId in prev)) return prev;
      const next = { ...prev };
      delete next[requestId];
      return next;
    });
    try {
      await resolvePermission(requestId, decision);
    } catch (err) {
      setErrorById((prev) => ({
        ...prev,
        [requestId]: err instanceof Error ? err.message : String(err),
      }));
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
    const fileTargets = extractToolFileTargets(tc, session?.cwd);
    const isBusy = submittingId === request.request_id;
    const cardError = errorById[request.request_id];

    return (
      <div
        key={request.request_id}
        className="hmux-elevated min-w-0 rounded-xl border border-amber-500/40 p-4 text-xs"
      >
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              <span className="max-w-full break-words font-bold text-[var(--text-primary)]">
                {session?.agent_name ?? tabId}
              </span>
              {parentSession && (
                <span className="min-w-0 break-words text-[var(--text-muted)]">
                  (由父会话 <strong>{parentSession.agent_name}</strong> 委派)
                </span>
              )}
              {request.is_read_only_subagent && (
                <span className="rounded border border-rose-500/40 bg-rose-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-rose-500">
                  ⚠️ 只读子代理请求权限
                </span>
              )}
              {toolKind && (
                <span className="max-w-full truncate rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-secondary)]">
                  {toolKind}
                </span>
              )}
            </div>
            {session?.cwd && (
              <div className="mt-0.5 break-all font-mono text-[11px] text-[var(--text-muted)]">
                {session.cwd}
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                openInSplit(tabId);
                setApprovalCenterOpen(false);
              }}
              className="hmux-btn hmux-btn-sm hmux-btn-secondary"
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
              className="hmux-btn hmux-btn-sm hmux-btn-secondary"
            >
              跳转主屏
            </button>
          </div>
        </div>

        <div className="mt-2.5 min-w-0 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] p-2.5">
          <div className="break-words font-medium text-[var(--text-primary)]">{toolTitle}</div>
          {fileTargets.length > 0 && (
            <div className="mt-1.5 flex flex-wrap gap-1.5">
              {fileTargets.map((target, idx) => (
                <button
                  key={`${target.path}-${idx}`}
                  type="button"
                  onClick={() => openFilePreview(target)}
                  title={`预览文件: ${target.path}${target.line ? `:${target.line}` : ""}`}
                  className="inline-flex max-w-full cursor-pointer items-center gap-1 rounded-md border border-indigo-500/35 bg-[var(--bg-panel)] px-2 py-0.5 font-mono text-[11px] text-indigo-600 transition-colors hover:border-indigo-500 hover:bg-indigo-500/10 dark:text-indigo-300"
                >
                  <IconEye size={11} className="shrink-0" />
                  <span className="truncate">
                    {formatRelativePath(target.path, session?.cwd)}
                    {target.line ? `:${target.line}` : ""}
                  </span>
                </button>
              ))}
            </div>
          )}
          {rawInput !== undefined && rawInput !== null && (
            <pre className="mt-1.5 max-h-32 max-w-full overflow-auto rounded bg-[var(--bg-code)] p-2 font-mono text-[11px] text-slate-200">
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
              className={`hmux-btn hmux-btn-sm h-auto min-h-7 max-w-full whitespace-normal py-1 text-center ${buttonStyle(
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
            className="hmux-btn hmux-btn-sm hmux-btn-secondary h-auto min-h-7 max-w-full whitespace-normal py-1"
          >
            取消请求
          </button>
        </div>
        {cardError && (
          <div className="mt-2 text-xs text-rose-500">{cardError}</div>
        )}
      </div>
    );
  };

  const renderElicitationCard = (item: PendingElicitationItem) => {
    const { tabId, session, parentSession, request } = item;
    return (
      <div
        key={request.request_id}
        className="hmux-elevated min-w-0 rounded-xl border border-violet-500/45 p-4 text-xs"
      >
        <div className="mb-3 flex flex-wrap items-start justify-between gap-2 border-b border-[var(--border-subtle)] pb-2.5">
          <div className="min-w-0">
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              <span className="max-w-full break-words font-bold text-[var(--text-primary)]">
                {session?.agent_name ?? tabId}
              </span>
              {parentSession && (
                <span className="min-w-0 break-words text-[var(--text-muted)]">
                  (由父会话 <strong>{parentSession.agent_name}</strong> 委派)
                </span>
              )}
            </div>
            {session?.cwd && (
              <div className="mt-0.5 break-all font-mono text-[11px] text-[var(--text-muted)]">
                {session.cwd}
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                openInSplit(tabId);
                setApprovalCenterOpen(false);
              }}
              className="hmux-btn hmux-btn-sm hmux-btn-secondary"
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
              className="hmux-btn hmux-btn-sm hmux-btn-secondary"
            >
              跳转主屏
            </button>
          </div>
        </div>

        <ElicitationRequestCard tabId={tabId} request={request} compact />
      </div>
    );
  };

  if (!approvalCenterOpen && backgroundTotal === 0) {
    return null;
  }

  return (
    <>
      {/* Floating Background Approval Banner when another tab/sub-agent is waiting for permission or elicitation */}
      {!approvalCenterOpen && backgroundTotal > 0 && (
        <div className="fixed inset-x-3 bottom-[max(0.75rem,var(--safe-bottom))] z-[var(--z-toast)] mx-auto max-w-sm animate-[hmux-toast-in_240ms_ease-out] sm:inset-x-auto sm:right-5 sm:bottom-14 sm:mx-0">
          <div className="hmux-float flex items-center justify-between gap-3 rounded-xl border border-amber-500/60 px-3.5 py-2.5 text-xs">
            <div className="flex min-w-0 items-center gap-2">
              <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-amber-500 text-slate-950">
                <IconShieldAlert size={16} />
              </span>
              <div className="min-w-0">
                <div className="font-bold text-[var(--text-primary)]">
                  后台会话有 {backgroundTotal} 项待审批 / 待输入请求
                </div>
                <div className="truncate text-[11px] text-[var(--text-muted)]">
                  来自 {backgroundFirstAgent}
                </div>
              </div>
            </div>
            <button
              type="button"
              onClick={() => setApprovalCenterOpen(true)}
              className="hmux-btn hmux-btn-sm shrink-0 bg-amber-500 font-semibold text-slate-950 hover:bg-amber-400"
            >
              立即处理
            </button>
          </div>
        </div>
      )}

      {/* Modal Dialog */}
      {approvalCenterOpen && (
        <Modal
          onClose={() => setApprovalCenterOpen(false)}
          title="跨会话全局审批与交互中心"
          description="集中查看并处理所有主会话与子代理的 ACP 权限请求与 Elicitation 信息采集"
          icon={<IconShieldAlert size={16} />}
          size="lg"
          className="overflow-hidden"
          bodyClassName="space-y-3"
        >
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
        </Modal>
      )}
    </>
  );
};

export const GlobalApprovalCenter = React.memo(GlobalApprovalCenterInner);
