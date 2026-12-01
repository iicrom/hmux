import { memo, useState } from "react";
import { useHubActions, useHubSelector } from "../store/hubStore";
import type { PermissionOption, PermissionRequestPayload } from "../types/protocol";
import { IconChevronDown, IconChevronRight, IconShieldAlert } from "./Icons";

const EMPTY_PERMISSIONS: PermissionRequestPayload[] = [];

export const PermissionBar = memo(function PermissionBar({ tabId }: { tabId: string }) {
  const resolvePermission = useHubActions().resolvePermission;
  const [submitting, setSubmitting] = useState(false);
  const [showDetails, setShowDetails] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const queue = useHubSelector((s) => s.pendingPermissions[tabId] ?? EMPTY_PERMISSIONS);
  if (queue.length === 0) return null;

  const current = queue[0];
  const tc = current.toolCall ?? current.tool_call;
  const toolTitle = tc?.title ?? "Agent 请求执行受控操作";
  const toolKind = tc?.kind;
  const rawInput = tc?.rawInput;
  const locations = tc?.locations ?? [];

  const buttonStyle = (kind: PermissionOption["kind"]) => {
    if (kind === "allow_once") {
      return "bg-emerald-600 hover:bg-emerald-500 text-white shadow-xs";
    }
    if (kind === "allow_always") {
      return "bg-emerald-700/90 hover:bg-emerald-600 text-white";
    }
    if (kind === "reject_once" || kind === "reject_always") {
      return "bg-rose-600/85 hover:bg-rose-500 text-white";
    }
    return "bg-[var(--bg-surface)] hover:bg-[var(--bg-surface-hover)] text-[var(--text-primary)] border border-[var(--border-default)]";
  };

  const handleSelect = async (optionId: string) => {
    setSubmitting(true);
    setError(null);
    try {
      await resolvePermission(current.request_id, {
        outcome: "selected",
        option_id: optionId,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleCancel = async () => {
    setSubmitting(true);
    setError(null);
    try {
      await resolvePermission(current.request_id, { outcome: "cancelled" });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="mx-4 mb-2 shrink-0 rounded-xl border border-amber-500/50 bg-amber-500/10 px-4 py-3 shadow-md backdrop-blur-xs">
      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex min-w-0 items-center gap-2">
          <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-amber-500/20 text-amber-500">
            <IconShieldAlert size={15} />
          </span>

          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="text-xs font-bold text-amber-600 dark:text-amber-300">
                需要人工审批
              </span>
              {queue.length > 1 && (
                <span className="rounded-full bg-amber-500/25 px-1.5 py-0.2 text-[10px] font-bold text-amber-700 dark:text-amber-200">
                  队列 1 / {queue.length}
                </span>
              )}
              {current.is_read_only_subagent && (
                <span className="rounded border border-rose-500/40 bg-rose-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-rose-600 dark:text-rose-200">
                  ⚠️ 只读子代理请求权限
                </span>
              )}
              {toolKind && (
                <span className="rounded border border-[var(--border-default)] bg-[var(--bg-panel)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--text-secondary)]">
                  {toolKind}
                </span>
              )}
            </div>
            <div className="mt-0.5 truncate text-xs font-medium text-[var(--text-primary)]">
              {toolTitle}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {(rawInput !== undefined || locations.length > 0) && (
            <button
              type="button"
              onClick={() => setShowDetails((v) => !v)}
              className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
            >
              {showDetails ? <IconChevronDown size={12} /> : <IconChevronRight size={12} />}
              <span>参数详情</span>
            </button>
          )}

          {current.options.map((opt) => (
            <button
              key={opt.optionId}
              type="button"
              disabled={submitting}
              onClick={() => void handleSelect(opt.optionId)}
              className={`rounded-lg px-2.5 py-1.5 text-xs font-medium transition-colors disabled:opacity-50 ${buttonStyle(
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
            className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] disabled:opacity-50"
          >
            取消
          </button>
        </div>
      </div>

      {showDetails && (
        <div className="mt-2.5 space-y-1.5 border-t border-amber-500/25 pt-2 text-xs">
          {locations.length > 0 && (
            <div className="flex flex-wrap gap-1">
              {locations.map((loc, idx) => (
                <span
                  key={idx}
                  className="rounded bg-[var(--bg-panel)] px-2 py-0.5 font-mono text-[11px] text-[var(--text-secondary)]"
                >
                  {loc.path}
                  {loc.line ? `:${loc.line}` : ""}
                </span>
              ))}
            </div>
          )}
          {rawInput !== undefined && rawInput !== null && (
            <pre className="max-h-36 overflow-auto rounded-lg bg-[var(--bg-code)] p-2 font-mono text-[11px] text-slate-200">
              {JSON.stringify(rawInput, null, 2)}
            </pre>
          )}
        </div>
      )}

      {error && (
        <div className="mt-2 text-xs text-rose-500">{error}</div>
      )}
    </div>
  );
});
PermissionBar.displayName = "PermissionBar";
