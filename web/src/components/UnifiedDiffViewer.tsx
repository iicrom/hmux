import React, { memo, useEffect, useMemo, useState } from "react";
import type { FileChangeStatus } from "../types/protocol";
import { buildSplitDiffRows, parseUnifiedDiff } from "../utils/unifiedDiff";
import {
  IconAlertTriangle,
  IconCheck,
  IconCode,
  IconCopy,
  IconExternalLink,
  IconEye,
  IconFileDiff,
  IconWrapText,
} from "./Icons";

export function fileStatusBadge(status: FileChangeStatus): {
  short: string;
  label: string;
  className: string;
} {
  switch (status) {
    case "added":
      return {
        short: "A",
        label: "新增",
        className:
          "border-emerald-500/35 bg-emerald-500/15 text-emerald-600 dark:text-emerald-400",
      };
    case "deleted":
      return {
        short: "D",
        label: "删除",
        className: "border-rose-500/35 bg-rose-500/15 text-rose-600 dark:text-rose-400",
      };
    case "renamed":
      return {
        short: "R",
        label: "重命名",
        className: "border-sky-500/35 bg-sky-500/15 text-sky-600 dark:text-sky-400",
      };
    case "untracked":
      return {
        short: "U",
        label: "未跟踪",
        className:
          "border-emerald-500/35 bg-emerald-500/15 text-emerald-600 dark:text-emerald-400",
      };
    case "conflicted":
      return {
        short: "!",
        label: "冲突",
        className: "border-amber-500/40 bg-amber-500/20 text-amber-600 dark:text-amber-300",
      };
    default:
      return {
        short: "M",
        label: "修改",
        className: "border-amber-500/35 bg-amber-500/15 text-amber-600 dark:text-amber-400",
      };
  }
}

interface UnifiedDiffViewerProps {
  path: string;
  oldPath?: string | null;
  status: FileChangeStatus;
  additions: number;
  deletions: number;
  isBinary?: boolean;
  truncated?: boolean;
  language?: string | null;
  unifiedDiff: string;
  snapshotText?: string | null;
  snapshotTruncated?: boolean;
  snapshotLabel?: string;
  onOpenCurrentFile?: () => void;
}

export const UnifiedDiffViewer: React.FC<UnifiedDiffViewerProps> = memo(
  function UnifiedDiffViewer({
    path,
    oldPath,
    status,
    additions,
    deletions,
    isBinary = false,
    truncated = false,
    language,
    unifiedDiff,
    snapshotText,
    snapshotTruncated = false,
    snapshotLabel = "完整快照",
    onOpenCurrentFile,
  }) {
    const [contentMode, setContentMode] = useState<"diff" | "snapshot">("diff");
    const [diffLayout, setDiffLayout] = useState<"unified" | "split">("unified");
    const [wordWrap, setWordWrap] = useState(false);
    const [copiedKind, setCopiedKind] = useState<"path" | "content" | null>(null);
    const [highlightedDiffLines, setHighlightedDiffLines] = useState<string[] | null>(null);
    const [highlightedSnapLines, setHighlightedSnapLines] = useState<string[] | null>(null);

    const parsedLines = useMemo(() => parseUnifiedDiff(unifiedDiff), [unifiedDiff]);
    const splitRows = useMemo(
      () => (diffLayout === "split" ? buildSplitDiffRows(parsedLines) : []),
      [diffLayout, parsedLines]
    );
    const snapPlainLines = useMemo(
      () => (snapshotText != null ? snapshotText.replace(/\r\n/g, "\n").split("\n") : []),
      [snapshotText]
    );

    const hasSnapshot = snapshotText != null;

    // Reset to diff view when file changes (or if snapshot isn't available)
    useEffect(() => {
      setContentMode("diff");
    }, [path, unifiedDiff]);

    useEffect(() => {
      if (contentMode !== "diff" || isBinary || parsedLines.length === 0) {
        setHighlightedDiffLines(null);
        return;
      }
      let cancelled = false;
      const codeOnly = parsedLines
        .map((l) => (l.kind === "hunk" || l.kind === "meta" ? "" : l.text))
        .join("\n");
      void import("../utils/syntaxHighlight")
        .then((mod) => {
          if (cancelled) return;
          setHighlightedDiffLines(mod.highlightCodeLines(codeOnly, language));
        })
        .catch(() => {
          // fallback to plain text
        });
      return () => {
        cancelled = true;
      };
    }, [contentMode, isBinary, parsedLines, language]);

    useEffect(() => {
      if (contentMode !== "snapshot" || !snapshotText) {
        setHighlightedSnapLines(null);
        return;
      }
      let cancelled = false;
      void import("../utils/syntaxHighlight")
        .then((mod) => {
          if (cancelled) return;
          setHighlightedSnapLines(mod.highlightCodeLines(snapshotText, language));
        })
        .catch(() => {
          // fallback
        });
      return () => {
        cancelled = true;
      };
    }, [contentMode, snapshotText, language]);

    const handleCopy = async (kind: "path" | "content") => {
      const text =
        kind === "path"
          ? path
          : contentMode === "snapshot" && snapshotText != null
            ? snapshotText
            : unifiedDiff;
      try {
        await navigator.clipboard.writeText(text);
        setCopiedKind(kind);
        setTimeout(() => setCopiedKind((prev) => (prev === kind ? null : prev)), 1500);
      } catch {
        // ignore
      }
    };

    const badge = fileStatusBadge(status);

    return (
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden bg-[var(--bg-panel)]">
        {/* Toolbar */}
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-3 py-1.5 text-[11px]">
          <div className="flex min-w-0 items-center gap-1.5">
            <span
              className={`inline-flex shrink-0 items-center rounded border px-1.5 py-0.2 font-mono text-[10px] font-semibold ${badge.className}`}
              title={badge.label}
            >
              {badge.short}
            </span>
            <span
              className="truncate font-mono text-xs font-medium text-[var(--text-primary)]"
              title={oldPath ? `${oldPath} → ${path}` : path}
            >
              {oldPath ? `${oldPath} → ${path}` : path}
            </span>
            {!isBinary && (
              <span className="inline-flex shrink-0 items-center gap-1 font-mono text-[10px]">
                <span className="text-emerald-600 dark:text-emerald-400">+{additions}</span>
                <span className="text-rose-600 dark:text-rose-400">-{deletions}</span>
              </span>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-1">
            {/* Diff / Snapshot switcher */}
            <div className="flex rounded border border-[var(--border-default)] bg-[var(--bg-panel)] p-0.5 text-[10px]">
              <button
                type="button"
                onClick={() => setContentMode("diff")}
                className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-medium transition-colors ${
                  contentMode === "diff"
                    ? "bg-indigo-600 text-white"
                    : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                }`}
              >
                <IconFileDiff size={11} />
                <span>Diff</span>
              </button>
              {hasSnapshot && (
                <button
                  type="button"
                  onClick={() => setContentMode("snapshot")}
                  className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-medium transition-colors ${
                    contentMode === "snapshot"
                      ? "bg-indigo-600 text-white"
                      : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <IconCode size={11} />
                  <span>{snapshotLabel}</span>
                </button>
              )}
            </div>

            {contentMode === "diff" && !isBinary && (
              <div className="flex rounded border border-[var(--border-default)] bg-[var(--bg-panel)] p-0.5 text-[10px]">
                <button
                  type="button"
                  onClick={() => setDiffLayout("unified")}
                  className={`rounded px-1.5 py-0.5 font-medium transition-colors ${
                    diffLayout === "unified"
                      ? "bg-[var(--bg-surface-hover)] text-[var(--text-primary)]"
                      : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  合并
                </button>
                <button
                  type="button"
                  onClick={() => setDiffLayout("split")}
                  className={`rounded px-1.5 py-0.5 font-medium transition-colors ${
                    diffLayout === "split"
                      ? "bg-[var(--bg-surface-hover)] text-[var(--text-primary)]"
                      : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  分栏
                </button>
              </div>
            )}

            <button
              type="button"
              onClick={() => setWordWrap((v) => !v)}
              className={`hmux-btn hmux-btn-sm px-1.5 ${
                wordWrap
                  ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-500"
                  : "hmux-btn-ghost"
              }`}
              title={wordWrap ? "关闭自动换行" : "开启自动换行"}
            >
              <IconWrapText size={12} />
            </button>

            <button
              type="button"
              onClick={() => void handleCopy("path")}
              className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5 text-[10px]"
              title="复制文件路径"
            >
              {copiedKind === "path" ? (
                <IconCheck size={11} className="text-emerald-500" />
              ) : (
                <IconCopy size={11} />
              )}
              <span>路径</span>
            </button>

            {!isBinary && (
              <button
                type="button"
                onClick={() => void handleCopy("content")}
                className="hmux-btn hmux-btn-sm hmux-btn-ghost px-1.5 text-[10px]"
                title={contentMode === "snapshot" ? "复制文件内容" : "复制 Diff"}
              >
                {copiedKind === "content" ? (
                  <IconCheck size={11} className="text-emerald-500" />
                ) : (
                  <IconCopy size={11} />
                )}
                <span>{contentMode === "snapshot" ? "内容" : "Diff"}</span>
              </button>
            )}

            {onOpenCurrentFile && (
              <button
                type="button"
                onClick={onOpenCurrentFile}
                className="hmux-btn hmux-btn-sm hmux-btn-secondary px-1.5 text-[10px]"
                title="在文件预览面板打开当前磁盘文件"
              >
                <IconEye size={11} />
                <span>当前文件</span>
                <IconExternalLink size={10} className="opacity-70" />
              </button>
            )}
          </div>
        </div>

        {(truncated || (contentMode === "snapshot" && snapshotTruncated)) && (
          <div className="flex shrink-0 items-center gap-1.5 border-b border-amber-500/30 bg-amber-500/10 px-3 py-1 text-[11px] text-amber-600 dark:text-amber-300">
            <IconAlertTriangle size={12} className="shrink-0" />
            <span>内容超过 1 MB，已自动截断展示。</span>
          </div>
        )}

        {/* Body */}
        {isBinary ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-xs text-[var(--text-muted)]">
            <IconAlertTriangle size={20} className="text-amber-500" />
            <span>二进制文件暂不支持文本 Diff 展示</span>
            {onOpenCurrentFile && (
              <button
                type="button"
                onClick={onOpenCurrentFile}
                className="hmux-btn hmux-btn-sm hmux-btn-secondary mt-1"
              >
                <IconEye size={12} />
                <span>在文件预览面板打开</span>
              </button>
            )}
          </div>
        ) : contentMode === "snapshot" && snapshotText != null ? (
          <div className="hmux-code-preview min-h-0 flex-1 overflow-auto font-mono text-[12px] leading-[1.6] select-text">
            <div className={wordWrap ? "w-full py-2" : "min-w-max py-2"}>
              {snapPlainLines.map((plain, idx) => {
                const htmlLine = highlightedSnapLines?.[idx];
                return (
                  <div
                    key={idx}
                    className="flex items-stretch px-2 hover:bg-[var(--bg-surface)]/60"
                  >
                    <span className="mr-3 w-10 shrink-0 select-none text-right text-[11px] text-[var(--text-muted)] opacity-60">
                      {idx + 1}
                    </span>
                    {htmlLine !== undefined ? (
                      <span
                        className={`flex-1 text-[var(--text-primary)] ${
                          wordWrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"
                        }`}
                        dangerouslySetInnerHTML={{ __html: htmlLine || "&nbsp;" }}
                      />
                    ) : (
                      <span
                        className={`flex-1 text-[var(--text-primary)] ${
                          wordWrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"
                        }`}
                      >
                        {plain || "\u00A0"}
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        ) : parsedLines.length === 0 ? (
          <div className="flex flex-1 items-center justify-center p-6 text-xs text-[var(--text-muted)]">
            {status === "renamed"
              ? "纯文件重命名（内容无行级改动）"
              : "无可展示的文本 Diff 内容"}
          </div>
        ) : diffLayout === "unified" ? (
          <div className="hmux-code-preview min-h-0 flex-1 overflow-auto font-mono text-[12px] leading-[1.55] select-text">
            <div className={wordWrap ? "w-full py-1.5" : "min-w-max py-1.5"}>
              {parsedLines.map((line, idx) => {
                if (line.kind === "hunk") {
                  return (
                    <div
                      key={idx}
                      className="border-y border-[var(--border-subtle)] bg-indigo-500/10 px-3 py-0.5 text-[11px] font-medium text-indigo-500 dark:text-indigo-300"
                    >
                      {line.text}
                    </div>
                  );
                }
                if (line.kind === "meta") {
                  return (
                    <div
                      key={idx}
                      className="px-3 py-0.5 text-[11px] italic text-[var(--text-muted)]"
                    >
                      {line.text}
                    </div>
                  );
                }

                const rowBg =
                  line.kind === "add"
                    ? "bg-[var(--diff-add-bg)]"
                    : line.kind === "del"
                      ? "bg-[var(--diff-del-bg)]"
                      : "";
                const signColor =
                  line.kind === "add"
                    ? "text-[var(--diff-add-text)]"
                    : line.kind === "del"
                      ? "text-[var(--diff-del-text)]"
                      : "text-[var(--text-muted)] opacity-40";
                const sign = line.kind === "add" ? "+" : line.kind === "del" ? "-" : " ";
                const htmlLine = highlightedDiffLines?.[idx];

                return (
                  <div key={idx} className={`flex items-stretch px-2 ${rowBg}`}>
                    <span className="w-9 shrink-0 select-none pr-1.5 text-right text-[11px] text-[var(--text-muted)] opacity-55">
                      {line.oldLine ?? ""}
                    </span>
                    <span className="w-9 shrink-0 select-none pr-2 text-right text-[11px] text-[var(--text-muted)] opacity-55">
                      {line.newLine ?? ""}
                    </span>
                    <span className={`w-4 shrink-0 select-none font-semibold ${signColor}`}>
                      {sign}
                    </span>
                    {htmlLine !== undefined ? (
                      <span
                        className={`flex-1 text-[var(--text-primary)] ${
                          wordWrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"
                        }`}
                        dangerouslySetInnerHTML={{ __html: htmlLine || "&nbsp;" }}
                      />
                    ) : (
                      <span
                        className={`flex-1 text-[var(--text-primary)] ${
                          wordWrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"
                        }`}
                      >
                        {line.text || "\u00A0"}
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        ) : (
          /* Split Side-by-Side Diff */
          <div className="hmux-code-preview min-h-0 flex-1 overflow-auto font-mono text-[11.5px] leading-[1.55] select-text">
            <div className={wordWrap ? "w-full py-1.5" : "min-w-max py-1.5"}>
              {splitRows.map((row, idx) => {
                if (row.type === "hunk") {
                  return (
                    <div
                      key={idx}
                      className="border-y border-[var(--border-subtle)] bg-indigo-500/10 px-3 py-0.5 text-[11px] font-medium text-indigo-500 dark:text-indigo-300"
                    >
                      {row.hunkHeader}
                    </div>
                  );
                }
                const left = row.left!;
                const right = row.right!;
                return (
                  <div
                    key={idx}
                    className="grid grid-cols-2 divide-x divide-[var(--border-subtle)]"
                  >
                    <div
                      className={`flex min-w-0 px-2 ${
                        left.kind === "del"
                          ? "bg-[var(--diff-del-bg)]"
                          : left.kind === "empty"
                            ? "bg-[var(--bg-surface)]/40"
                            : ""
                      }`}
                    >
                      <span className="w-8 shrink-0 select-none pr-1.5 text-right text-[10.5px] text-[var(--text-muted)] opacity-55">
                        {left.lineNumber ?? ""}
                      </span>
                      <span
                        className={`w-3.5 shrink-0 select-none ${
                          left.kind === "del"
                            ? "text-[var(--diff-del-text)]"
                            : "text-transparent"
                        }`}
                      >
                        {left.kind === "del" ? "-" : " "}
                      </span>
                      <span
                        className={`min-w-0 flex-1 text-[var(--text-primary)] ${
                          wordWrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"
                        }`}
                      >
                        {left.text || "\u00A0"}
                      </span>
                    </div>

                    <div
                      className={`flex min-w-0 px-2 ${
                        right.kind === "add"
                          ? "bg-[var(--diff-add-bg)]"
                          : right.kind === "empty"
                            ? "bg-[var(--bg-surface)]/40"
                            : ""
                      }`}
                    >
                      <span className="w-8 shrink-0 select-none pr-1.5 text-right text-[10.5px] text-[var(--text-muted)] opacity-55">
                        {right.lineNumber ?? ""}
                      </span>
                      <span
                        className={`w-3.5 shrink-0 select-none ${
                          right.kind === "add"
                            ? "text-[var(--diff-add-text)]"
                            : "text-transparent"
                        }`}
                      >
                        {right.kind === "add" ? "+" : " "}
                      </span>
                      <span
                        className={`min-w-0 flex-1 text-[var(--text-primary)] ${
                          wordWrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"
                        }`}
                      >
                        {right.text || "\u00A0"}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    );
  }
);
UnifiedDiffViewer.displayName = "UnifiedDiffViewer";
