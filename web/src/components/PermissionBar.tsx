import React, { useState } from "react";
import { useHub } from "../store/hubStore";
import type { PermissionOption, PermissionRequestPayload } from "../types/protocol";

export const PermissionBar: React.FC<{ tabId: string }> = ({ tabId }) => {
  const { state, resolvePermission } = useHub();
  const [submitting, setSubmitting] = useState(false);

  const queue: PermissionRequestPayload[] = state.pendingPermissions[tabId] ?? [];
  if (queue.length === 0) return null;

  const current = queue[0];
  const toolTitle =
    current.toolCall?.title ?? current.tool_call?.title ?? "Agent 请求执行操作";
  const toolKind = current.toolCall?.kind ?? current.tool_call?.kind;

  const buttonStyle = (kind: PermissionOption["kind"]) => {
    if (kind === "allow_once" || kind === "allow_always") {
      return "bg-emerald-600 hover:bg-emerald-500 text-white";
    }
    if (kind === "reject_once" || kind === "reject_always") {
      return "bg-rose-600/80 hover:bg-rose-500 text-white";
    }
    return "bg-slate-700 hover:bg-slate-600 text-slate-100";
  };

  const handleSelect = async (optionId: string) => {
    setSubmitting(true);
    try {
      await resolvePermission(current.request_id, {
        outcome: "selected",
        option_id: optionId,
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleCancel = async () => {
    setSubmitting(true);
    try {
      await resolvePermission(current.request_id, { outcome: "cancelled" });
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="mx-5 mb-2 rounded-xl border border-amber-500/40 bg-amber-950/40 px-4 py-3 shadow-lg backdrop-blur-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          <span className="inline-block h-2.5 w-2.5 rounded-full bg-amber-400" />
          <span className="text-xs font-semibold text-amber-300">
            需要人工审批 {queue.length > 1 ? `(${queue.length} 待处理)` : ""}
          </span>
          {current.is_read_only_subagent && (
            <span className="rounded bg-amber-500/20 px-1.5 py-0.5 text-[11px] font-medium text-amber-200 ring-1 ring-amber-400/40">
              只读子代理请求权限
            </span>
          )}
          {toolKind && (
            <span className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[11px] text-slate-300">
              {toolKind}
            </span>
          )}
          <span className="truncate text-sm text-slate-100">{toolTitle}</span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {current.options.map((opt) => (
            <button
              key={opt.optionId}
              type="button"
              disabled={submitting}
              onClick={() => void handleSelect(opt.optionId)}
              className={`rounded-lg px-3 py-1.5 text-xs font-medium transition-colors disabled:opacity-50 ${buttonStyle(
                opt.kind
              )}`}
            >
              {opt.name}
            </button>
          ))}
          <button
            type="button"
            disabled={submitting}
            onClick={() => void handleCancel()}
            className="rounded-lg border border-slate-600 px-2.5 py-1.5 text-xs text-slate-300 hover:bg-slate-800 disabled:opacity-50"
          >
            取消
          </button>
        </div>
      </div>
    </div>
  );
};
