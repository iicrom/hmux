import { memo, useEffect, useMemo, useState } from "react";
import { useHubActions, useHubSelector } from "../store/hubStore";
import type { PermissionOption, PermissionRequestPayload } from "../types/protocol";
import { extractToolFileTargets, formatRelativePath } from "../utils/fileLinks";
import { IconChevronDown, IconChevronRight, IconEye, IconFile, IconShieldAlert } from "./Icons";

const EMPTY_PERMISSIONS: PermissionRequestPayload[] = [];

export const PermissionBar = memo(function PermissionBar({ tabId }: { tabId: string }) {
  const { resolvePermission, openFilePreview } = useHubActions();
  const [submitting, setSubmitting] = useState(false);
  const [showDetails, setShowDetails] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const queue = useHubSelector((s) => s.pendingPermissions[tabId] ?? EMPTY_PERMISSIONS);
  const sessionCwd = useHubSelector((s) => s.sessions[tabId]?.cwd ?? null);
  const current = queue[0];
  const currentRequestId = current?.request_id ?? null;
  const tc = current?.toolCall ?? current?.tool_call;
  const fileTargets = useMemo(
    () => extractToolFileTargets(tc, sessionCwd),
    [tc, sessionCwd]
  );

  useEffect(() => {
    setError(null);
    setShowDetails(false);
  }, [currentRequestId]);

  if (!current) return null;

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
    <div className="mx-2 mb-1.5 max-h-[40dvh] shrink-0 overflow-y-auto rounded-xl border border-amber-500/50 bg-amber-500/10 px-4 py-3 shadow-md sm:mx-4 sm:mb-2">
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
            {fileTargets.length > 0 && (
              <div className="mt-1 flex flex-wrap items-center gap-1">
                {fileTargets.slice(0, 3).map((target, idx) => (
                  <button
                    key={`${target.path}-${idx}`}
                    type="button"
                    onClick={() => openFilePreview(target)}
                    title={`审批前预览: ${target.path}${target.line ? `:${target.line}` : ""}`}
                    className="inline-flex max-w-[18rem] cursor-pointer items-center gap-1 rounded border border-indigo-500/35 bg-[var(--bg-panel)] px-1.5 py-0.5 font-mono text-[10.5px] text-indigo-600 transition-colors hover:border-indigo-500 hover:bg-indigo-500/10 dark:text-indigo-300"
                  >
                    <IconEye size={10} className="shrink-0" />
                    <span className="truncate">
                      {formatRelativePath(target.path, sessionCwd)}
                      {target.line ? `:${target.line}` : ""}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>

        <div className="grid grid-cols-2 gap-1.5 sm:flex sm:flex-wrap sm:items-center">
          {(rawInput !== undefined || locations.length > 0) && (
            <button
              type="button"
              onClick={() => setShowDetails((v) => !v)}
              className="hmux-btn hmux-btn-md hmux-btn-secondary"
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
              className={`hmux-btn hmux-btn-md ${buttonStyle(opt.kind)}`}
            >
              {opt.name}
            </button>
          ))}
          <button
            type="button"
            disabled={submitting}
            onClick={() => void handleCancel()}
            className="hmux-btn hmux-btn-md hmux-btn-secondary"
          >
            取消
          </button>
        </div>
      </div>

      {showDetails && (
        <div className="mt-2.5 space-y-1.5 border-t border-amber-500/25 pt-2 text-xs">
          {fileTargets.length > 0 && (
            <div className="flex flex-wrap gap-1">
              {fileTargets.map((target, idx) => (
                <button
                  key={`${target.path}-${idx}`}
                  type="button"
                  onClick={() => openFilePreview(target)}
                  title={`预览文件: ${target.path}${target.line ? `:${target.line}` : ""}`}
                  className="inline-flex max-w-full cursor-pointer items-center gap-1 rounded border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-0.5 font-mono text-[11px] text-[var(--text-secondary)] transition-colors hover:border-indigo-500/60 hover:text-indigo-500"
                >
                  <IconFile size={11} className="shrink-0 text-indigo-500" />
                  <span className="truncate">
                    {formatRelativePath(target.path, sessionCwd)}
                    {target.line ? `:${target.line}` : ""}
                  </span>
                </button>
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
