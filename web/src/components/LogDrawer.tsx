import React, { useState } from "react";
import { useHub } from "../store/hubStore";

export const LogDrawer: React.FC<{ tabId: string | null }> = ({ tabId }) => {
  const { state, setDrawerOpen, clearLogs } = useHub();
  const [filter, setFilter] = useState<"all" | "acp" | "stderr">("all");

  const logs = tabId ? (state.logs[tabId] ?? []) : [];
  const filtered =
    filter === "all" ? logs : logs.filter((entry) => entry.category === filter);

  return (
    <div className="border-t border-slate-800 bg-slate-950">
      <div className="flex items-center justify-between px-4 py-1.5 text-xs">
        <button
          type="button"
          onClick={() => setDrawerOpen(!state.drawerOpen)}
          className="flex items-center gap-2 font-medium text-slate-300 hover:text-slate-100"
        >
          <span>{state.drawerOpen ? "▾" : "▸"}</span>
          <span>ACP & Stderr 调试日志</span>
          <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-400">
            {logs.length}
          </span>
        </button>

        {state.drawerOpen && (
          <div className="flex items-center gap-2">
            {(["all", "acp", "stderr"] as const).map((f) => (
              <button
                key={f}
                type="button"
                onClick={() => setFilter(f)}
                className={`rounded px-2 py-0.5 text-[11px] ${
                  filter === f
                    ? "bg-indigo-600 text-white"
                    : "text-slate-400 hover:bg-slate-800"
                }`}
              >
                {f === "all" ? "全部" : f === "acp" ? "ACP JSON" : "Stderr"}
              </button>
            ))}
            {tabId && (
              <button
                type="button"
                onClick={() => clearLogs(tabId)}
                className="rounded px-2 py-0.5 text-[11px] text-slate-400 hover:bg-slate-800 hover:text-slate-200"
              >
                清空
              </button>
            )}
          </div>
        )}
      </div>

      {state.drawerOpen && (
        <div className="h-56 overflow-y-auto border-t border-slate-800/80 bg-black/50 px-4 py-2 font-mono text-[11px]">
          {filtered.length === 0 ? (
            <div className="py-6 text-center text-slate-600">暂无日志</div>
          ) : (
            filtered.map((entry) => (
              <details key={entry.id} className="border-b border-slate-900 py-1">
                <summary className="cursor-pointer list-none text-slate-300 hover:text-white">
                  <span className="mr-2 text-slate-500">
                    {new Date(entry.timestamp).toLocaleTimeString()}
                  </span>
                  <span
                    className={`mr-2 rounded px-1 py-0.5 text-[10px] ${
                      entry.category === "stderr"
                        ? "bg-rose-950/70 text-rose-300"
                        : "bg-sky-950/70 text-sky-300"
                    }`}
                  >
                    {entry.category.toUpperCase()}
                  </span>
                  <span>{entry.summary}</span>
                </summary>
                {entry.category === "acp" && (
                  <pre className="mt-1 overflow-x-auto rounded bg-slate-900 p-2 text-slate-400">
                    {JSON.stringify(entry.raw, null, 2)}
                  </pre>
                )}
              </details>
            ))
          )}
        </div>
      )}
    </div>
  );
};
