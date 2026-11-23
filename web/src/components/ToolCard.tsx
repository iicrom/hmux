import React, { useState } from "react";
import type { ToolCallData } from "../types/protocol";

function DiffBlock({
  path,
  oldText,
  newText,
}: {
  path: string;
  oldText?: string | null;
  newText: string;
}) {
  const oldLines = oldText ? oldText.split("\n") : [];
  const newLines = newText.split("\n");

  return (
    <div className="mt-2 overflow-hidden rounded border border-slate-700 bg-slate-950 text-xs font-mono">
      <div className="border-b border-slate-800 bg-slate-900/90 px-2.5 py-1 text-slate-300">
        {path}
      </div>
      <div className="max-h-64 overflow-auto p-2 leading-5">
        {oldLines.map((line, i) => (
          <div key={`old-${i}`} className="bg-rose-950/40 px-1.5 text-rose-300">
            - {line}
          </div>
        ))}
        {newLines.map((line, i) => (
          <div key={`new-${i}`} className="bg-emerald-950/35 px-1.5 text-emerald-300">
            + {line}
          </div>
        ))}
      </div>
    </div>
  );
}

export const ToolCard: React.FC<{ tool: ToolCallData }> = ({ tool }) => {
  const [expanded, setExpanded] = useState(false);

  const statusColor =
    tool.status === "completed"
      ? "bg-emerald-500/15 text-emerald-300 border-emerald-500/30"
      : tool.status === "failed"
        ? "bg-rose-500/15 text-rose-300 border-rose-500/30"
        : tool.status === "in_progress"
          ? "bg-sky-500/15 text-sky-300 border-sky-500/30"
          : "bg-slate-700/40 text-slate-300 border-slate-600/40";

  const hasDiff = (tool.content ?? []).some((c) => c.type === "diff");

  return (
    <div className="rounded-lg border border-slate-800 bg-slate-900/70 text-sm">
      <button
        type="button"
        onClick={() => setExpanded((v) => !v)}
        className="flex w-full items-center justify-between gap-3 px-3 py-2 text-left hover:bg-slate-800/40"
      >
        <div className="flex min-w-0 items-center gap-2">
          <span className="text-xs text-slate-500">{expanded ? "▾" : "▸"}</span>
          <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[11px] font-mono text-slate-300">
            {tool.kind ?? "tool"}
          </span>
          <span className="truncate font-medium text-slate-200">{tool.title}</span>
          {hasDiff && (
            <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-300">
              DIFF
            </span>
          )}
        </div>
        <span className={`shrink-0 rounded border px-1.5 py-0.5 text-[11px] ${statusColor}`}>
          {tool.status ?? "pending"}
        </span>
      </button>

      {(expanded || hasDiff) && (
        <div className="border-t border-slate-800/80 px-3 py-2.5 text-xs text-slate-300 space-y-2">
          {tool.locations && tool.locations.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {tool.locations.map((loc, idx) => (
                <span
                  key={idx}
                  className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[11px] text-slate-300"
                >
                  {loc.path}
                  {loc.line ? `:${loc.line}` : ""}
                </span>
              ))}
            </div>
          )}

          {(tool.content ?? []).map((item, idx) => {
            if (item.type === "diff") {
              return (
                <DiffBlock
                  key={idx}
                  path={String(item.path ?? "")}
                  oldText={item.oldText as string | null | undefined}
                  newText={String(item.newText ?? "")}
                />
              );
            }
            if (item.type === "content" && item.content && typeof item.content === "object") {
              const block = item.content as { text?: string };
              if (block.text) {
                return (
                  <pre
                    key={idx}
                    className="max-h-48 overflow-auto rounded bg-slate-950 p-2 font-mono text-[11px] text-slate-300"
                  >
                    {block.text}
                  </pre>
                );
              }
            }
            return null;
          })}

          {expanded && tool.rawInput !== undefined && tool.rawInput !== null && (
            <div>
              <div className="mb-1 text-[11px] text-slate-500">Input</div>
              <pre className="max-h-40 overflow-auto rounded bg-slate-950 p-2 font-mono text-[11px] text-slate-400">
                {JSON.stringify(tool.rawInput, null, 2)}
              </pre>
            </div>
          )}

          {expanded && tool.rawOutput !== undefined && tool.rawOutput !== null && (
            <div>
              <div className="mb-1 text-[11px] text-slate-500">Output</div>
              <pre className="max-h-40 overflow-auto rounded bg-slate-950 p-2 font-mono text-[11px] text-slate-400">
                {JSON.stringify(tool.rawOutput, null, 2)}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
};
