import React, { memo, useMemo, useState } from "react";
import { useHubActions, useHubSelector } from "../store/hubStore";
import type { FilePreviewTarget, SessionSnapshot, ToolCallData } from "../types/protocol";
import {
  extractToolFileTargets,
  formatRelativePath,
  getBasename,
  parseFileLinkHref,
} from "../utils/fileLinks";
import { buildSplitDiffRows, computeLineDiff } from "../utils/unifiedDiff";
import {
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconColumns,
  IconCopy,
  IconEye,
  IconFile,
  IconNetwork,
  IconShieldAlert,
} from "./Icons";
import { StatusPill } from "./StatusBadge";

function CopyButton({ text, label = "复制" }: { text: string; label?: string }) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  return (
    <button
      type="button"
      onClick={(e) => void handleCopy(e)}
      className="inline-flex items-center gap-1 rounded border border-[var(--border-default)] bg-[var(--bg-panel)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
      title={label}
    >
      {copied ? <IconCheck size={11} className="text-emerald-500" /> : <IconCopy size={11} />}
      <span>{copied ? "已复制" : label}</span>
    </button>
  );
}

const DIFF_LINE_PREVIEW_LIMIT = 300;

function DiffBlock({
  path,
  oldText,
  newText,
  onPreviewFile,
}: {
  path: string;
  oldText?: string | null;
  newText: string;
  onPreviewFile?: () => void;
}) {
  const [viewMode, setViewMode] = useState<"unified" | "split">("unified");
  const [showAllLines, setShowAllLines] = useState(false);

  const diff = useMemo(() => computeLineDiff(oldText, newText, 3), [oldText, newText]);
  const splitRows = useMemo(
    () => (viewMode === "split" ? buildSplitDiffRows(diff.lines) : []),
    [viewMode, diff.lines]
  );

  const totalUnifiedCount = diff.lines.length;
  const totalSplitCount = splitRows.length;
  const displayedUnifiedLines =
    showAllLines || totalUnifiedCount <= DIFF_LINE_PREVIEW_LIMIT
      ? diff.lines
      : diff.lines.slice(0, DIFF_LINE_PREVIEW_LIMIT);
  const displayedSplitRows =
    showAllLines || totalSplitCount <= DIFF_LINE_PREVIEW_LIMIT
      ? splitRows
      : splitRows.slice(0, DIFF_LINE_PREVIEW_LIMIT);
  const hiddenCount =
    viewMode === "unified"
      ? Math.max(0, totalUnifiedCount - displayedUnifiedLines.length)
      : Math.max(0, totalSplitCount - displayedSplitRows.length);

  return (
    <div className="@container mt-2 overflow-hidden rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] text-xs font-mono">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-1.5">
        <div className="flex min-w-0 items-center gap-2">
          {onPreviewFile ? (
            <button
              type="button"
              onClick={onPreviewFile}
              title={`预览完整文件: ${path}`}
              className="inline-flex min-w-0 items-center gap-1.5 truncate font-semibold text-[var(--text-primary)] transition-colors hover:text-indigo-500"
            >
              <IconFile size={12} className="shrink-0 text-indigo-500" />
              <span className="truncate underline decoration-indigo-500/40 underline-offset-2 hover:decoration-indigo-500">
                {path}
              </span>
            </button>
          ) : (
            <span className="truncate font-semibold text-[var(--text-primary)]">{path}</span>
          )}
          {(diff.additions > 0 || diff.deletions === 0) && (
            <span className="rounded bg-emerald-500/15 px-1.5 py-0.2 text-[10px] font-semibold text-emerald-600 dark:text-emerald-400">
              +{diff.additions}
            </span>
          )}
          {diff.deletions > 0 && (
            <span className="rounded bg-rose-500/15 px-1.5 py-0.2 text-[10px] font-semibold text-rose-600 dark:text-rose-400">
              -{diff.deletions}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5 font-sans">
          {onPreviewFile && (
            <button
              type="button"
              onClick={onPreviewFile}
              className="inline-flex items-center gap-1 rounded border border-[var(--border-default)] bg-[var(--bg-panel)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--text-secondary)] transition-colors hover:border-indigo-500/50 hover:bg-indigo-500/10 hover:text-indigo-500"
              title="预览完整文件内容"
            >
              <IconEye size={11} />
              <span>预览文件</span>
            </button>
          )}
          <div className="flex rounded border border-[var(--border-default)] bg-[var(--bg-panel)] p-0.5 text-[10px]">
            <button
              type="button"
              onClick={() => setViewMode("unified")}
              className={`rounded px-1.5 py-0.5 ${
                viewMode === "unified"
                  ? "bg-indigo-600 text-white"
                  : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              }`}
            >
              合并视图
            </button>
            <button
              type="button"
              onClick={() => setViewMode("split")}
              className={`rounded px-1.5 py-0.5 ${
                viewMode === "split"
                  ? "bg-indigo-600 text-white"
                  : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              }`}
            >
              左右对比
            </button>
          </div>
          <CopyButton text={newText} label="复制新内容" />
        </div>
      </div>

      {diff.lines.length === 0 ? (
        <div className="px-3 py-3 text-center font-sans text-[11px] text-[var(--text-muted)]">
          {diff.hasLineEndingOnlyChange ? "(仅换行符格式变化)" : "(无文本差异)"}
        </div>
      ) : viewMode === "unified" ? (
        <div className="max-h-72 overflow-auto py-1 text-[11px] leading-5">
          {displayedUnifiedLines.map((line, i) => {
            if (line.kind === "hunk") {
              return (
                <div
                  key={`hunk-${i}`}
                  className="border-y border-[var(--border-subtle)] bg-indigo-500/10 px-2.5 py-0.5 text-[10.5px] font-medium text-indigo-500 dark:text-indigo-300"
                >
                  {line.text}
                </div>
              );
            }
            const rowClass =
              line.kind === "add"
                ? "bg-[var(--diff-add-bg)] text-[var(--diff-add-text)]"
                : line.kind === "del"
                  ? "bg-[var(--diff-del-bg)] text-[var(--diff-del-text)]"
                  : "text-[var(--text-secondary)]";
            const sign = line.kind === "add" ? "+" : line.kind === "del" ? "-" : " ";
            return (
              <div key={`line-${i}`} className={`flex px-2 ${rowClass}`}>
                <span className="w-8 shrink-0 select-none pr-1.5 text-right opacity-50">
                  {line.oldLine ?? ""}
                </span>
                <span className="w-8 shrink-0 select-none pr-2 text-right opacity-50">
                  {line.newLine ?? ""}
                </span>
                <span className="w-4 shrink-0 select-none">{sign}</span>
                <span className="whitespace-pre-wrap break-all">{line.text || "\u00A0"}</span>
              </div>
            );
          })}
          {hiddenCount > 0 && (
            <div className="border-t border-[var(--border-subtle)] px-3 py-1.5 text-center font-sans">
              <button
                type="button"
                onClick={() => setShowAllLines(true)}
                className="rounded px-2 py-0.5 text-[10.5px] font-medium text-indigo-500 transition-colors hover:bg-indigo-500/10"
              >
                展开剩余 {hiddenCount} 行差异
              </button>
            </div>
          )}
        </div>
      ) : (
        <div className="max-h-72 overflow-auto py-1 text-[11px] leading-5">
          {displayedSplitRows.map((row, i) => {
            if (row.type === "hunk") {
              return (
                <div
                  key={`shunk-${i}`}
                  className="border-y border-[var(--border-subtle)] bg-indigo-500/10 px-2.5 py-0.5 text-[10.5px] font-medium text-indigo-500 dark:text-indigo-300"
                >
                  {row.hunkHeader}
                </div>
              );
            }
            const left = row.left!;
            const right = row.right!;
            return (
              <div
                key={`srow-${i}`}
                className="grid grid-cols-1 divide-y divide-[var(--border-subtle)] @[42rem]:grid-cols-2 @[42rem]:divide-x @[42rem]:divide-y-0"
              >
                <div
                  className={`flex min-w-0 px-2 ${
                    left.kind === "del"
                      ? "bg-[var(--diff-del-bg)] text-[var(--diff-del-text)]"
                      : left.kind === "empty"
                        ? "bg-[var(--bg-surface)]/40 text-transparent"
                        : "text-[var(--text-secondary)]"
                  }`}
                >
                  <span className="w-8 shrink-0 select-none pr-1.5 text-right opacity-50">
                    {left.lineNumber ?? ""}
                  </span>
                  <span className="w-3.5 shrink-0 select-none">
                    {left.kind === "del" ? "-" : " "}
                  </span>
                  <span className="min-w-0 flex-1 whitespace-pre-wrap break-all">
                    {left.text || "\u00A0"}
                  </span>
                </div>
                <div
                  className={`flex min-w-0 px-2 ${
                    right.kind === "add"
                      ? "bg-[var(--diff-add-bg)] text-[var(--diff-add-text)]"
                      : right.kind === "empty"
                        ? "bg-[var(--bg-surface)]/40 text-transparent"
                        : "text-[var(--text-secondary)]"
                  }`}
                >
                  <span className="w-8 shrink-0 select-none pr-1.5 text-right opacity-50">
                    {right.lineNumber ?? ""}
                  </span>
                  <span className="w-3.5 shrink-0 select-none">
                    {right.kind === "add" ? "+" : " "}
                  </span>
                  <span className="min-w-0 flex-1 whitespace-pre-wrap break-all">
                    {right.text || "\u00A0"}
                  </span>
                </div>
              </div>
            );
          })}
          {hiddenCount > 0 && (
            <div className="border-t border-[var(--border-subtle)] px-3 py-1.5 text-center font-sans">
              <button
                type="button"
                onClick={() => setShowAllLines(true)}
                className="rounded px-2 py-0.5 text-[10.5px] font-medium text-indigo-500 transition-colors hover:bg-indigo-500/10"
              >
                展开剩余 {hiddenCount} 行对比
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

interface DelegationStaticInfo {
  isDelegation: boolean;
  targetAgentId?: string;
  delegatedPrompt?: string;
  subSessionId?: string;
  finalResponse?: string;
}

/**
 * Extract delegation info (sub_session_id, agent_id, prompt, final_response)
 * from a tool call if it is a Loopback MCP `delegate_task` call.
 *
 * Intentionally depends on `tool` ONLY (never on `state.sessions`) so that
 * unrelated session/store mutations never trigger a re-parse of the JSON.
 */
function parseDelegationStatic(tool: ToolCallData): DelegationStaticInfo {
  const titleLower = (tool.title ?? "").toLowerCase();
  const nameLower = (tool.name ?? "").toLowerCase();
  let isDelegation =
    titleLower.includes("delegate_task") || nameLower.includes("delegate_task");

  let targetAgentId: string | undefined;
  let delegatedPrompt: string | undefined;
  let subSessionId: string | undefined;
  let finalResponse: string | undefined;

  if (tool.rawInput && typeof tool.rawInput === "object") {
    const inp = tool.rawInput as Record<string, unknown>;
    if (typeof inp.agent_id === "string") {
      targetAgentId = inp.agent_id;
      isDelegation = true;
    }
    if (typeof inp.prompt === "string") {
      delegatedPrompt = inp.prompt;
    }
    if (typeof inp.sub_session_id === "string") {
      subSessionId = inp.sub_session_id;
    }
  }

  const inspectResultJson = (val: unknown) => {
    if (!val) return;
    if (typeof val === "string") {
      try {
        const parsed = JSON.parse(val) as Record<string, unknown>;
        if (typeof parsed.sub_session_id === "string") {
          subSessionId = parsed.sub_session_id;
          isDelegation = true;
        }
        if (typeof parsed.final_response === "string") {
          finalResponse = parsed.final_response;
        }
      } catch {
        // not JSON
      }
    } else if (typeof val === "object") {
      const obj = val as Record<string, unknown>;
      if (typeof obj.sub_session_id === "string") {
        subSessionId = obj.sub_session_id;
        isDelegation = true;
      }
      if (typeof obj.final_response === "string") {
        finalResponse = obj.final_response;
      }
    }
  };

  inspectResultJson(tool.rawOutput);
  for (const item of tool.content ?? []) {
    if (item.type === "content" && item.content && typeof item.content === "object") {
      const textVal = (item.content as { text?: unknown }).text;
      if (typeof textVal === "string") {
        inspectResultJson(textVal);
      }
    }
  }

  return { isDelegation, targetAgentId, delegatedPrompt, subSessionId, finalResponse };
}

const PRE_PREVIEW_CHAR_LIMIT = 16_000;

const BoundedPreBlock: React.FC<{
  text: string;
  className: string;
}> = memo(({ text, className }) => {
  const [showFull, setShowFull] = useState(false);
  const isTruncated = !showFull && text.length > PRE_PREVIEW_CHAR_LIMIT;
  const displayed = isTruncated
    ? `${text.slice(0, PRE_PREVIEW_CHAR_LIMIT)}\n... (已截断剩余 ${(text.length - PRE_PREVIEW_CHAR_LIMIT).toLocaleString()} 字符)`
    : text;

  return (
    <div>
      <pre className={className}>{displayed}</pre>
      {text.length > PRE_PREVIEW_CHAR_LIMIT && (
        <button
          type="button"
          onClick={() => setShowFull((v) => !v)}
          className="mt-1 rounded px-1.5 py-0.5 text-[10px] font-medium text-indigo-500 transition-colors hover:bg-indigo-500/10"
        >
          {showFull
            ? "收起超长输出"
            : `展开完整输出 (${(text.length / 1024).toFixed(1)} KB)`}
        </button>
      )}
    </div>
  );
});
BoundedPreBlock.displayName = "BoundedPreBlock";

export const ToolCard = memo(function ToolCard({
  tool,
  sessionTabId,
  sessionCwd,
}: {
  tool: ToolCallData;
  sessionTabId?: string;
  sessionCwd?: string | null;
}) {
  const { selectTab, openInSplit, setApprovalCenterOpen, openFilePreview } = useHubActions();
  const [expanded, setExpanded] = useState(false);

  // Static parse depends only on `tool` — no store reads.
  const delegation = useMemo(() => parseDelegationStatic(tool), [tool]);
  const fileTargets = useMemo(
    () => extractToolFileTargets(tool, sessionCwd),
    [tool, sessionCwd]
  );
  const primaryFile = fileTargets[0] ?? null;

  const handlePreviewTarget = (target: FilePreviewTarget) => {
    openFilePreview(target);
  };

  // Resolve which child session (if any) this delegation maps to. Returns a
  // primitive id so the selector only re-renders when the mapping changes.
  const resolvedChildId = useHubSelector((s) => {
    if (!delegation.isDelegation && !delegation.subSessionId) return undefined;
    const direct = delegation.subSessionId;
    if (direct && s.sessions[direct]) return direct;
    if (!delegation.isDelegation || !sessionTabId) return undefined;
    const parent = s.sessions[sessionTabId];
    if (!parent) return undefined;
    const children = parent.child_tab_ids
      .map((id) => s.sessions[id])
      .filter((c): c is SessionSnapshot => Boolean(c));
    if (delegation.targetAgentId) {
      const match =
        children.find((c) => c.agent_id === delegation.targetAgentId) ??
        children[children.length - 1];
      return match?.tab_id;
    }
    if (children.length === 1) return children[0].tab_id;
    return undefined;
  });

  const childSession = useHubSelector((s) =>
    resolvedChildId ? s.sessions[resolvedChildId] : undefined
  );
  const childPendingCount = useHubSelector((s) =>
    resolvedChildId
      ? (s.pendingPermissions[resolvedChildId]?.length ?? 0) +
        (s.pendingElicitations[resolvedChildId]?.length ?? 0)
      : 0
  );
  const latestChildText = useHubSelector((s) => {
    if (!resolvedChildId) return "";
    const list = s.timelines[resolvedChildId];
    if (!list || list.length === 0) return "";
    for (let i = list.length - 1; i >= 0; i -= 1) {
      const it = list[i];
      if (it.kind === "assistant") return it.text;
    }
    return "";
  });

  const statusColor =
    tool.status === "completed"
      ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300 border-emerald-500/30"
      : tool.status === "failed"
        ? "bg-rose-500/15 text-rose-600 dark:text-rose-300 border-rose-500/30"
        : tool.status === "in_progress"
          ? "bg-sky-500/15 text-sky-600 dark:text-sky-300 border-sky-500/30"
          : "bg-[var(--bg-surface)] text-[var(--text-secondary)] border-[var(--border-default)]";

  const hasDiff = (tool.content ?? []).some((c) => c.type === "diff");

  // Compute the (potentially large) JSON serialization at most once per render,
  // and only while the details are actually expanded.
  const rawInputJson = useMemo(
    () =>
      expanded && tool.rawInput !== undefined && tool.rawInput !== null
        ? JSON.stringify(tool.rawInput, null, 2)
        : null,
    [expanded, tool.rawInput]
  );
  const rawOutputJson = useMemo(
    () =>
      expanded && tool.rawOutput !== undefined && tool.rawOutput !== null
        ? JSON.stringify(tool.rawOutput, null, 2)
        : null,
    [expanded, tool.rawOutput]
  );

  const previewText = delegation.finalResponse ?? latestChildText;
  const showPreview = Boolean(delegation.finalResponse) || latestChildText.length > 0;

  return (
    <div
      className={`hmux-elevated overflow-hidden rounded-xl border text-sm transition-colors ${
        delegation.isDelegation
          ? "border-indigo-500/40 bg-indigo-500/[0.04]"
          : "border-[var(--border-default)]"
      }`}
    >
      {/* Header Row */}
      <div className="flex w-full items-center justify-between gap-2 px-3.5 py-2 transition-colors hover:bg-[var(--bg-surface)]">
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 py-0.5 text-left"
        >
          <span className="shrink-0 text-[var(--text-muted)]">
            {expanded ? <IconChevronDown size={14} /> : <IconChevronRight size={14} />}
          </span>

          {delegation.isDelegation ? (
            <span className="inline-flex shrink-0 items-center gap-1 rounded-md bg-indigo-500/20 px-2 py-0.5 font-mono text-[11px] font-semibold text-indigo-600 dark:text-indigo-300">
              <IconNetwork size={12} />
              <span>MCP · delegate_task</span>
            </span>
          ) : (
            <span className="shrink-0 rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--text-secondary)]">
              {tool.kind ?? "tool"}
            </span>
          )}

          <span className="truncate font-medium text-[var(--text-primary)]">{tool.title}</span>

          {hasDiff && (
            <span className="shrink-0 rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-amber-600 dark:text-amber-300">
              DIFF
            </span>
          )}
        </button>

        <div className="flex shrink-0 items-center gap-1.5">
          {primaryFile && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                handlePreviewTarget(primaryFile);
              }}
              title={`预览文件: ${primaryFile.path}${primaryFile.line ? `:${primaryFile.line}` : ""}`}
              className="inline-flex max-w-[14rem] cursor-pointer items-center gap-1 rounded-md border border-indigo-500/30 bg-indigo-500/10 px-2 py-0.5 font-mono text-[11px] font-medium text-indigo-600 transition-colors hover:border-indigo-500/60 hover:bg-indigo-500/20 dark:text-indigo-300"
            >
              <IconEye size={11} className="shrink-0" />
              <span className="truncate">
                {primaryFile.label || getBasename(primaryFile.path)}
                {primaryFile.line ? `:${primaryFile.line}` : ""}
              </span>
              {fileTargets.length > 1 && (
                <span className="shrink-0 rounded bg-indigo-500/20 px-1 text-[9.5px]">
                  +{fileTargets.length - 1}
                </span>
              )}
            </button>
          )}

          <span className={`shrink-0 rounded-full border px-2 py-0.5 text-[11px] font-medium ${statusColor}`}>
            {tool.status ?? "pending"}
          </span>
        </div>
      </div>

      {/* Embedded Sub-Agent Collaboration Card if this is a delegation tool call */}
      {delegation.isDelegation && (
        <div className="border-t border-indigo-500/25 bg-[var(--bg-panel-alt)] px-3.5 py-2.5 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <span className="font-semibold text-indigo-600 dark:text-indigo-300">
                ↳ 委派子代理: {childSession?.agent_name ?? delegation.targetAgentId ?? "Sub-Agent"}
              </span>
              {childSession && <StatusPill status={childSession.status} />}
              {childSession?.sub_agent_mode && (
                <span className="rounded border border-amber-500/30 bg-amber-500/10 px-1.5 py-0.5 text-[10px] text-amber-600 dark:text-amber-300">
                  {childSession.sub_agent_mode}
                </span>
              )}
            </div>

            {childSession && (
              <div className="flex items-center gap-1.5">
                {childPendingCount > 0 && (
                  <button
                    type="button"
                    onClick={() => setApprovalCenterOpen(true)}
                    className="inline-flex items-center gap-1 rounded-lg bg-amber-500 px-2 py-1 text-[11px] font-semibold text-slate-950 shadow-xs hover:bg-amber-400"
                  >
                    <IconShieldAlert size={12} />
                    <span>审批子代理 ({childPendingCount})</span>
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => openInSplit(childSession.tab_id)}
                  className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/40 bg-indigo-500/15 px-2.5 py-1 text-[11px] font-medium text-indigo-600 transition-colors hover:bg-indigo-500/25 dark:text-indigo-300"
                >
                  <IconColumns size={12} />
                  <span>分屏并列查看</span>
                </button>
                <button
                  type="button"
                  onClick={() => selectTab(childSession.tab_id, "primary")}
                  className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                >
                  切换查看
                </button>
              </div>
            )}
          </div>

          {delegation.delegatedPrompt && (
            <div className="mt-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[var(--text-secondary)]">
              <span className="mr-1.5 font-medium text-[var(--text-muted)]">委派指令:</span>
              <span className="line-clamp-2">{delegation.delegatedPrompt}</span>
            </div>
          )}

          {showPreview && (
            <div className="mt-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[var(--text-secondary)]">
              <div className="mb-0.5 text-[10px] font-medium text-[var(--text-muted)]">
                子代理实时输出预览:
              </div>
              <div className="line-clamp-3 whitespace-pre-wrap text-[11px]">
                {previewText}
              </div>
            </div>
          )}
        </div>
      )}

      {/* Expanded Details or Diff Content */}
      {(expanded || hasDiff) && (
        <div className="space-y-2.5 border-t border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-3.5 py-2.5 text-xs text-[var(--text-secondary)]">
          {fileTargets.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {fileTargets.map((target, idx) => {
                const displayPath = formatRelativePath(target.path, sessionCwd);
                const lineText = target.line
                  ? target.endLine && target.endLine > target.line
                    ? `:${target.line}-${target.endLine}`
                    : `:${target.line}`
                  : "";
                return (
                  <button
                    key={`${target.path}-${target.line ?? ""}-${idx}`}
                    type="button"
                    onClick={() => handlePreviewTarget(target)}
                    title={`点击预览: ${target.path}${lineText}`}
                    className="inline-flex max-w-full cursor-pointer items-center gap-1.5 rounded-md border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-0.5 font-mono text-[11px] text-[var(--text-secondary)] transition-colors hover:border-indigo-500/60 hover:bg-indigo-500/10 hover:text-indigo-600 dark:hover:text-indigo-300"
                  >
                    <IconFile size={11} className="shrink-0 text-indigo-500" />
                    <span className="truncate">
                      {displayPath}
                      {lineText}
                    </span>
                  </button>
                );
              })}
            </div>
          )}

          {(tool.content ?? []).map((item, idx) => {
            if (item.type === "diff") {
              const diffPath = String(item.path ?? "");
              return (
                <DiffBlock
                  key={idx}
                  path={diffPath}
                  oldText={item.oldText as string | null | undefined}
                  newText={String(item.newText ?? "")}
                  onPreviewFile={
                    diffPath
                      ? () =>
                          handlePreviewTarget({
                            path: diffPath,
                            baseDir: sessionCwd ?? null,
                            label: getBasename(diffPath),
                          })
                      : undefined
                  }
                />
              );
            }
            if (item.type === "content" && item.content && typeof item.content === "object") {
              const block = item.content as {
                type?: string;
                text?: string;
                data?: string;
                mimeType?: string;
                uri?: string;
                name?: string;
              };
              if (block.type === "image" && block.data && expanded) {
                const mime = block.mimeType || "image/png";
                return (
                  <div key={idx} className="space-y-1">
                    <span className="text-[11px] font-medium text-[var(--text-muted)]">
                      Image Output ({mime})
                    </span>
                    <div className="overflow-hidden rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] p-2">
                      <img
                        src={`data:${mime};base64,${block.data}`}
                        alt={block.name || "tool image output"}
                        className="max-h-72 max-w-full rounded object-contain"
                      />
                    </div>
                  </div>
                );
              }
              if (block.uri && expanded) {
                const parsed = parseFileLinkHref(block.uri, sessionCwd);
                if (parsed) {
                  return (
                    <div key={idx} className="flex items-center gap-2">
                      <button
                        type="button"
                        onClick={() =>
                          handlePreviewTarget({
                            ...parsed,
                            label: block.name || parsed.label,
                          })
                        }
                        className="inline-flex items-center gap-1.5 rounded-md border border-indigo-500/35 bg-indigo-500/10 px-2.5 py-1 font-mono text-[11px] font-medium text-indigo-600 transition-colors hover:bg-indigo-500/20 dark:text-indigo-300"
                      >
                        <IconEye size={12} />
                        <span>预览资源: {block.name || parsed.path}</span>
                      </button>
                    </div>
                  );
                }
              }
              if (block.text && expanded) {
                return (
                  <div key={idx} className="space-y-1">
                    <div className="flex items-center justify-between">
                      <span className="text-[11px] font-medium text-[var(--text-muted)]">
                        Content Output
                      </span>
                      <CopyButton text={block.text} />
                    </div>
                    <BoundedPreBlock
                      text={block.text}
                      className="max-h-52 overflow-auto rounded-lg border border-[var(--border-default)] bg-[var(--bg-code)] p-2.5 font-mono text-[11px] text-slate-200"
                    />
                  </div>
                );
              }
            }
            return null;
          })}

          {rawInputJson !== null && (
            <div className="space-y-1">
              <div className="flex items-center justify-between">
                <span className="text-[11px] font-medium text-[var(--text-muted)]">
                  Input Arguments
                </span>
                <CopyButton text={rawInputJson} />
              </div>
              <BoundedPreBlock
                text={rawInputJson}
                className="max-h-44 overflow-auto rounded-lg border border-[var(--border-default)] bg-[var(--bg-code)] p-2.5 font-mono text-[11px] text-slate-300"
              />
            </div>
          )}

          {rawOutputJson !== null && (
            <div className="space-y-1">
              <div className="flex items-center justify-between">
                <span className="text-[11px] font-medium text-[var(--text-muted)]">
                  Raw Output
                </span>
                <CopyButton text={rawOutputJson} />
              </div>
              <BoundedPreBlock
                text={rawOutputJson}
                className="max-h-44 overflow-auto rounded-lg border border-[var(--border-default)] bg-[var(--bg-code)] p-2.5 font-mono text-[11px] text-slate-300"
              />
            </div>
          )}
        </div>
      )}
    </div>
  );
});
ToolCard.displayName = "ToolCard";
