import React, { useEffect, useMemo, useRef, useState } from "react";
import { useHub } from "../store/hubStore";
import {
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconCopy,
  IconSearch,
  IconTerminal,
  IconX,
} from "./Icons";

export const LogDrawer: React.FC = () => {
  const { state, setDrawerOpen, setDrawerHeight, clearLogs } = useHub();
  const [filter, setFilter] = useState<"all" | "acp" | "stderr">("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedTabOverride, setSelectedTabOverride] = useState<string | null>(null);
  const [autoScroll, setAutoScroll] = useState(true);
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const listRef = useRef<HTMLDivElement | null>(null);

  // Default to the currently focused pane's tabId unless overridden
  const defaultTabId =
    state.focusedPane === "secondary" && state.splitMode && state.secondaryTabId
      ? state.secondaryTabId
      : state.activeTabId;

  const effectiveTabId =
    selectedTabOverride && state.sessions[selectedTabOverride]
      ? selectedTabOverride
      : defaultTabId;

  const logs = useMemo(
    () => (effectiveTabId ? (state.logs[effectiveTabId] ?? []) : []),
    [effectiveTabId, state.logs]
  );

  const filtered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return logs.filter((entry) => {
      if (filter !== "all" && entry.category !== filter) return false;
      if (!q) return true;
      return (
        entry.summary.toLowerCase().includes(q) ||
        JSON.stringify(entry.raw).toLowerCase().includes(q)
      );
    });
  }, [logs, filter, searchQuery]);

  useEffect(() => {
    if (state.drawerOpen && autoScroll && listRef.current) {
      listRef.current.scrollTop = listRef.current.scrollHeight;
    }
  }, [filtered.length, state.drawerOpen, autoScroll]);

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startHeight = state.drawerHeight;

    const onMouseMove = (moveEvent: MouseEvent) => {
      const delta = startY - moveEvent.clientY;
      setDrawerHeight(startHeight + delta);
    };

    const onMouseUp = () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  const handleCopyJson = async (id: string, raw: unknown) => {
    try {
      const str = typeof raw === "string" ? raw : JSON.stringify(raw, null, 2);
      await navigator.clipboard.writeText(str);
      setCopiedId(id);
      setTimeout(() => setCopiedId(null), 1500);
    } catch {
      // ignore
    }
  };

  const stderrCount = logs.filter((l) => l.category === "stderr").length;

  return (
    <div className="hmux-panel relative shrink-0 border-t select-none">
      {/* Top Resize Drag Handle when open */}
      {state.drawerOpen && (
        <div
          onMouseDown={startResize}
          className="absolute -top-1 right-0 left-0 z-20 h-1.5 cursor-row-resize transition-colors hover:bg-indigo-500/60"
          title="拖拽调节日志抽屉高度"
        />
      )}

      {/* Drawer Header Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-1.5 text-xs">
        <div className="flex items-center gap-2.5">
          <button
            type="button"
            onClick={() => setDrawerOpen(!state.drawerOpen)}
            className="flex items-center gap-1.5 font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
          >
            {state.drawerOpen ? (
              <IconChevronDown size={14} />
            ) : (
              <IconChevronRight size={14} />
            )}
            <IconTerminal size={13} />
            <span>ACP 协议流 & Stderr 诊断抽屉</span>
          </button>

          <span className="rounded-full border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
            {logs.length} 事件
          </span>

          {stderrCount > 0 && (
            <span className="rounded-full bg-rose-500/15 px-2 py-0.2 font-mono text-[10px] font-medium text-rose-500">
              {stderrCount} stderr
            </span>
          )}

          {/* Session selector inside drawer */}
          {state.drawerOpen && state.sessionOrder.length > 1 && (
            <select
              value={effectiveTabId ?? ""}
              onChange={(e) => setSelectedTabOverride(e.target.value || null)}
              className="hmux-input rounded-md border px-2 py-0.5 text-[11px]"
            >
              {state.sessionOrder.map((id) => {
                const s = state.sessions[id];
                if (!s) return null;
                return (
                  <option key={id} value={id}>
                    {s.agent_name} ({s.depth > 0 ? `子代理 D${s.depth}` : "主会话"} ·{" "}
                    {id.slice(0, 6)})
                  </option>
                );
              })}
            </select>
          )}
        </div>

        {state.drawerOpen && (
          <div className="flex flex-wrap items-center gap-2">
            {/* Search input */}
            <div className="relative">
              <IconSearch
                size={12}
                className="pointer-events-none absolute top-1.5 left-2 text-[var(--text-muted)]"
              />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="搜索日志..."
                className="hmux-input w-36 rounded-md border py-0.5 pr-5 pl-6 text-[11px]"
              />
              {searchQuery && (
                <button
                  type="button"
                  onClick={() => setSearchQuery("")}
                  className="absolute top-1 right-1.5 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                >
                  <IconX size={11} />
                </button>
              )}
            </div>

            {/* Category Filter Pills */}
            <div className="flex rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5">
              {(["all", "acp", "stderr"] as const).map((f) => (
                <button
                  key={f}
                  type="button"
                  onClick={() => setFilter(f)}
                  className={`rounded px-2 py-0.5 text-[11px] font-medium transition-colors ${
                    filter === f
                      ? "bg-indigo-600 text-white"
                      : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  {f === "all" ? "全部" : f === "acp" ? "ACP JSON" : "Stderr"}
                </button>
              ))}
            </div>

            <button
              type="button"
              onClick={() => setAutoScroll((v) => !v)}
              className={`rounded-md border px-2 py-0.5 text-[11px] ${
                autoScroll
                  ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-500"
                  : "border-[var(--border-default)] text-[var(--text-muted)]"
              }`}
            >
              自动滚动
            </button>

            {effectiveTabId && (
              <button
                type="button"
                onClick={() => clearLogs(effectiveTabId)}
                className="rounded-md border border-[var(--border-default)] px-2 py-0.5 text-[11px] text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
              >
                清空
              </button>
            )}
          </div>
        )}
      </div>

      {/* Drawer Content */}
      {state.drawerOpen && (
        <div
          ref={listRef}
          style={{ height: `${state.drawerHeight}px` }}
          className="overflow-y-auto overscroll-contain border-t border-[var(--border-subtle)] bg-[var(--bg-code)] px-4 py-2 font-mono text-[11px] text-slate-300 select-text"
        >
          {filtered.length === 0 ? (
            <div className="py-10 text-center font-sans text-xs text-slate-500">
              暂无匹配的调试日志
            </div>
          ) : (
            filtered.map((entry) => (
              <details
                key={entry.id}
                className="group border-b border-slate-800/80 py-1.5"
              >
                <summary className="flex cursor-pointer list-none items-center justify-between gap-2 text-slate-300 hover:text-white">
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="shrink-0 text-slate-500">
                      {new Date(entry.timestamp).toLocaleTimeString()}
                    </span>
                    <span
                      className={`shrink-0 rounded px-1.5 py-0.2 text-[10px] font-semibold ${
                        entry.category === "stderr"
                          ? "bg-rose-950/90 text-rose-300 ring-1 ring-rose-500/30"
                          : "bg-sky-950/90 text-sky-300 ring-1 ring-sky-500/30"
                      }`}
                    >
                      {entry.category.toUpperCase()}
                    </span>
                    <span className="truncate">{entry.summary}</span>
                  </div>

                  <button
                    type="button"
                    onClick={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      void handleCopyJson(entry.id, entry.raw);
                    }}
                    className="hidden shrink-0 items-center gap-1 rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-300 hover:bg-slate-700 group-hover:inline-flex"
                  >
                    {copiedId === entry.id ? (
                      <>
                        <IconCheck size={10} className="text-emerald-400" />
                        <span>已复制</span>
                      </>
                    ) : (
                      <>
                        <IconCopy size={10} />
                        <span>复制</span>
                      </>
                    )}
                  </button>
                </summary>
                {entry.category === "acp" && (
                  <pre className="mt-1.5 max-h-56 overflow-auto rounded-lg border border-slate-800 bg-slate-950 p-2.5 text-[11px] text-slate-400">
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
