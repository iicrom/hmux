import React, { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useArmedAction } from "../hooks/useArmedAction";
import {
  shallowEqual,
  useHubActions,
  useHubSelector,
  useHubStore,
  type HubState,
} from "../store/hubStore";
import type { DebugLogEntry, SessionSnapshot } from "../types/protocol";
import {
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconCopy,
  IconSearch,
  IconTerminal,
  IconX,
} from "./Icons";

const EMPTY_LOGS: DebugLogEntry[] = [];
const EMPTY_ORDER: string[] = [];
const EMPTY_SESSIONS: Record<string, SessionSnapshot> = {};

const LOG_ROW_COLLAPSED_HEIGHT = 29;
const LOG_ROW_EXPANDED_ESTIMATE = 210;
const LOG_VIRTUAL_OVERSCAN = 16;

function findRowIndexAtOffset(offsets: number[], targetOffset: number): number {
  let lo = 0;
  let hi = offsets.length - 2;
  if (hi < 0) return 0;
  while (lo < hi) {
    const mid = (lo + hi + 1) >>> 1;
    if (offsets[mid] <= targetOffset) {
      lo = mid;
    } else {
      hi = mid - 1;
    }
  }
  return lo;
}

interface LogRowItemProps {
  entry: DebugLogEntry;
  expanded: boolean;
  copied: boolean;
  onToggle: (id: string) => void;
  onCopy: (id: string, raw: unknown) => void;
  onMeasureHeight: (id: string, height: number) => void;
}

const LogRowItem = memo(function LogRowItem({
  entry,
  expanded,
  copied,
  onToggle,
  onCopy,
  onMeasureHeight,
}: LogRowItemProps) {
  const rowRef = useRef<HTMLDivElement | null>(null);
  const canExpand = entry.category === "acp";
  const formattedJson = useMemo(() => {
    if (!expanded || !canExpand) return null;
    return typeof entry.raw === "string"
      ? entry.raw
      : JSON.stringify(entry.raw, null, 2);
  }, [expanded, canExpand, entry.raw]);

  useEffect(() => {
    const el = rowRef.current;
    if (!el || !expanded) return;
    const h = Math.ceil(el.getBoundingClientRect().height);
    if (h > 0) {
      onMeasureHeight(entry.id, h);
    }
  }, [expanded, formattedJson, entry.id, onMeasureHeight]);

  return (
    <div
      ref={rowRef}
      className="group border-b border-slate-800/80 py-1.5"
    >
      <div className="flex items-center justify-between gap-2 text-slate-300 hover:text-white">
        <button
          type="button"
          onClick={() => canExpand && onToggle(entry.id)}
          className={`flex min-w-0 flex-1 items-center gap-2 text-left ${
            canExpand ? "cursor-pointer" : "cursor-default"
          }`}
        >
          {canExpand && (
            <span className="shrink-0 text-slate-500">
              {expanded ? (
                <IconChevronDown size={11} />
              ) : (
                <IconChevronRight size={11} />
              )}
            </span>
          )}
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
        </button>

        <button
          type="button"
          onClick={(e) => {
            e.preventDefault();
            e.stopPropagation();
            onCopy(entry.id, entry.raw);
          }}
          className="inline-flex shrink-0 items-center gap-1 rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-300 hover:bg-slate-700 max-md:opacity-100 md:hidden md:group-hover:inline-flex"
        >
          {copied ? (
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
      </div>
      {expanded && formattedJson !== null && (
        <pre className="mt-1.5 max-h-40 overflow-auto rounded-lg border border-slate-800 bg-slate-950 p-2.5 text-[11px] text-slate-400 sm:max-h-56">
          {formattedJson}
        </pre>
      )}
    </div>
  );
});
LogRowItem.displayName = "LogRowItem";

// Serialised `raw` payloads are cached per log entry object so typing in the
// search box (or appending new rows) never re-stringifies the up-to-1000 history.
const rawStringCache = new WeakMap<object, string>();
function getRawHaystack(raw: unknown): string {
  if (typeof raw === "string") return raw.toLowerCase();
  if (raw && typeof raw === "object") {
    const cached = rawStringCache.get(raw as object);
    if (cached !== undefined) return cached;
    const str = (JSON.stringify(raw) ?? "").toLowerCase();
    rawStringCache.set(raw as object, str);
    return str;
  }
  return (JSON.stringify(raw) ?? "").toLowerCase();
}

interface DrawerMeta {
  drawerOpen: boolean;
  drawerHeight: number;
  focusedPane: HubState["focusedPane"];
  splitMode: boolean;
  secondaryTabId: string | null;
  activeTabId: string | null;
  sessionOrder: string[];
  sessions: Record<string, SessionSnapshot>;
}

const selectDrawer = (s: HubState): DrawerMeta => {
  if (!s.drawerOpen) {
    // Closed: don't carry the session map / order through the subscription.
    return {
      drawerOpen: false,
      drawerHeight: s.drawerHeight,
      focusedPane: s.focusedPane,
      splitMode: s.splitMode,
      secondaryTabId: s.secondaryTabId,
      activeTabId: s.activeTabId,
      sessionOrder: EMPTY_ORDER,
      sessions: EMPTY_SESSIONS,
    };
  }
  return {
    drawerOpen: true,
    drawerHeight: s.drawerHeight,
    focusedPane: s.focusedPane,
    splitMode: s.splitMode,
    secondaryTabId: s.secondaryTabId,
    activeTabId: s.activeTabId,
    sessionOrder: s.sessionOrder,
    sessions: s.sessions,
  };
};

const LogDrawerInner: React.FC = () => {
  const meta = useHubSelector(selectDrawer, shallowEqual);
  const { setDrawerOpen, setDrawerHeight, clearLogs } = useHubActions();
  const store = useHubStore();

  const [filter, setFilter] = useState<"all" | "acp" | "stderr">("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedTabOverride, setSelectedTabOverride] = useState<string | null>(null);
  const [autoScroll, setAutoScroll] = useState(true);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [expandedIds, setExpandedIds] = useState<Set<string>>(() => new Set());
  const [scrollTop, setScrollTop] = useState(0);
  const [heightVersion, setHeightVersion] = useState(0);

  const clearArmed = useArmedAction(() => {
    if (effectiveTabId) clearLogs(effectiveTabId);
  });

  const listRef = useRef<HTMLDivElement | null>(null);
  const scrollRafRef = useRef<number | null>(null);
  const measuredHeightsRef = useRef<Map<string, number>>(new Map());

  // Default to the currently focused pane's tabId unless overridden
  const defaultTabId =
    meta.focusedPane === "secondary" && meta.splitMode && meta.secondaryTabId
      ? meta.secondaryTabId
      : meta.activeTabId;

  const effectiveTabId =
    selectedTabOverride && meta.sessions[selectedTabOverride]
      ? selectedTabOverride
      : defaultTabId;

  // Subscribe only to the active tab's log slice: high-frequency appends to other
  // tabs (or unrelated store updates) keep the same array reference and bail out.
  const getLogsSnapshot = useCallback(() => {
    if (!effectiveTabId) return EMPTY_LOGS;
    return store.getState().logs[effectiveTabId] ?? EMPTY_LOGS;
  }, [store, effectiveTabId]);

  const logs = React.useSyncExternalStore(
    store.subscribe,
    getLogsSnapshot,
    getLogsSnapshot
  );

  const filtered = useMemo(() => {
    if (!meta.drawerOpen) return EMPTY_LOGS;
    const q = searchQuery.trim().toLowerCase();
    return logs.filter((entry) => {
      if (filter !== "all" && entry.category !== filter) return false;
      if (!q) return true;
      return (
        entry.summary.toLowerCase().includes(q) || getRawHaystack(entry.raw).includes(q)
      );
    });
  }, [logs, filter, searchQuery, meta.drawerOpen]);

  const stderrCount = useMemo(
    () => logs.filter((entry) => entry.category === "stderr").length,
    [logs]
  );

  useEffect(() => {
    setExpandedIds(new Set());
    measuredHeightsRef.current.clear();
    setScrollTop(0);
  }, [effectiveTabId]);

  const toggleRowExpanded = useCallback((id: string) => {
    setExpandedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
        measuredHeightsRef.current.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }, []);

  const handleMeasureHeight = useCallback((id: string, height: number) => {
    const prev = measuredHeightsRef.current.get(id);
    if (prev === undefined || Math.abs(prev - height) > 2) {
      measuredHeightsRef.current.set(id, height);
      setHeightVersion((v) => v + 1);
    }
  }, []);

  const virtualLayout = useMemo(() => {
    const count = filtered.length;
    const offsets = new Array<number>(count + 1);
    offsets[0] = 0;
    const measured = measuredHeightsRef.current;
    for (let i = 0; i < count; i += 1) {
      const id = filtered[i].id;
      const rowHeight = expandedIds.has(id)
        ? (measured.get(id) ?? LOG_ROW_EXPANDED_ESTIMATE)
        : LOG_ROW_COLLAPSED_HEIGHT;
      offsets[i + 1] = offsets[i] + rowHeight;
    }
    return { offsets, totalHeight: offsets[count] ?? 0 };
  }, [filtered, expandedIds, heightVersion]);

  const viewportHeight = Math.min(
    meta.drawerHeight,
    typeof window !== "undefined" ? Math.round(window.innerHeight * 0.6) : meta.drawerHeight
  );

  const visibleRange = useMemo(() => {
    const count = filtered.length;
    if (count === 0) {
      return { start: 0, end: 0, topSpacer: 0, bottomSpacer: 0 };
    }
    const { offsets, totalHeight } = virtualLayout;
    const rawStart = findRowIndexAtOffset(offsets, scrollTop);
    const rawEnd = findRowIndexAtOffset(offsets, scrollTop + viewportHeight) + 1;
    const start = Math.max(0, rawStart - LOG_VIRTUAL_OVERSCAN);
    const end = Math.min(count, rawEnd + LOG_VIRTUAL_OVERSCAN);
    const topSpacer = offsets[start] ?? 0;
    const bottomSpacer = Math.max(0, totalHeight - (offsets[end] ?? totalHeight));
    return { start, end, topSpacer, bottomSpacer };
  }, [filtered.length, virtualLayout, scrollTop, viewportHeight]);

  const handleListScroll = useCallback(() => {
    if (scrollRafRef.current !== null) return;
    scrollRafRef.current = requestAnimationFrame(() => {
      scrollRafRef.current = null;
      const el = listRef.current;
      if (!el) return;
      setScrollTop(el.scrollTop);
    });
  }, []);

  useEffect(() => {
    return () => {
      if (scrollRafRef.current !== null) {
        cancelAnimationFrame(scrollRafRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (!meta.drawerOpen || !autoScroll) return;
    const el = listRef.current;
    if (!el) return;
    let rafId: number | null = requestAnimationFrame(() => {
      rafId = null;
      el.scrollTop = el.scrollHeight;
      setScrollTop(el.scrollTop);
    });
    return () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
    };
  }, [filtered.length, meta.drawerOpen, autoScroll, virtualLayout.totalHeight]);

  // Drawer resize: rAF-mutate the list height during drag, commit once on release.
  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const handle = e.currentTarget;
    const startY = e.clientY;
    const startHeight = meta.drawerHeight;
    let rafId: number | null = null;
    let latest = startHeight;

    const apply = () => {
      rafId = null;
      const el = listRef.current;
      if (el) el.style.height = `${latest}px`;
    };

    const onPointerMove = (moveEvent: PointerEvent) => {
      const delta = startY - moveEvent.clientY;
      const max = Math.min(560, Math.round(window.innerHeight * 0.6));
      latest = Math.max(150, Math.min(max, Math.round(startHeight + delta)));
      if (rafId === null) rafId = requestAnimationFrame(apply);
    };

    const onPointerUp = () => {
      handle.removeEventListener("pointermove", onPointerMove);
      handle.removeEventListener("pointerup", onPointerUp);
      handle.removeEventListener("pointercancel", onPointerUp);
      if (handle.hasPointerCapture(e.pointerId)) {
        handle.releasePointerCapture(e.pointerId);
      }
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      setDrawerHeight(latest);
    };

    handle.setPointerCapture(e.pointerId);
    handle.addEventListener("pointermove", onPointerMove);
    handle.addEventListener("pointerup", onPointerUp);
    handle.addEventListener("pointercancel", onPointerUp);
  };

  const handleCopyJson = useCallback(async (id: string, raw: unknown) => {
    try {
      const str = typeof raw === "string" ? raw : JSON.stringify(raw, null, 2);
      await navigator.clipboard.writeText(str);
      setCopiedId(id);
      setTimeout(() => setCopiedId(null), 1500);
    } catch {
      // ignore
    }
  }, []);

  return (
    <div className="hmux-panel relative shrink-0 border-t select-none">
      {/* Top Resize Drag Handle when open */}
      {meta.drawerOpen && (
        <div
          onPointerDown={startResize}
          className="absolute -top-1.5 right-0 left-0 z-20 h-2.5 cursor-row-resize touch-none transition-colors hover:bg-indigo-500/60"
          title="拖拽调节日志抽屉高度"
        />
      )}

      {/* Drawer Header Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-1.5 text-xs">
        <div className="flex items-center gap-2.5">
          <button
            type="button"
            onClick={() => setDrawerOpen(!meta.drawerOpen)}
            className="flex items-center gap-1.5 font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
          >
            {meta.drawerOpen ? (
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
          {meta.drawerOpen && meta.sessionOrder.length > 1 && (
            <select
              value={effectiveTabId ?? ""}
              onChange={(e) => setSelectedTabOverride(e.target.value || null)}
              className="hmux-input rounded-md border px-2 py-0.5 text-[11px]"
            >
              {meta.sessionOrder.map((id) => {
                const s = meta.sessions[id];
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

        {meta.drawerOpen && (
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
                onClick={clearArmed.trigger}
                data-armed={clearArmed.armed}
                className="hmux-btn hmux-btn-sm hmux-btn-danger"
                title="清空当前会话的调试日志（需二次确认）"
              >
                {clearArmed.armed ? "确认清空" : "清空"}
              </button>
            )}
          </div>
        )}
      </div>

      {/* Drawer Content (virtualized list) */}
      {meta.drawerOpen && (
        <div
          ref={listRef}
          onScroll={handleListScroll}
          style={{ height: `${viewportHeight}px` }}
          className="overflow-y-auto overscroll-contain border-t border-[var(--border-subtle)] bg-[var(--bg-code)] px-4 py-2 font-mono text-[11px] text-slate-300 select-text"
        >
          {filtered.length === 0 ? (
            <div className="py-10 text-center font-sans text-xs text-slate-500">
              暂无匹配的调试日志
            </div>
          ) : (
            <div>
              {visibleRange.topSpacer > 0 && (
                <div style={{ height: `${visibleRange.topSpacer}px` }} aria-hidden="true" />
              )}
              {filtered.slice(visibleRange.start, visibleRange.end).map((entry) => (
                <LogRowItem
                  key={entry.id}
                  entry={entry}
                  expanded={expandedIds.has(entry.id)}
                  copied={copiedId === entry.id}
                  onToggle={toggleRowExpanded}
                  onCopy={handleCopyJson}
                  onMeasureHeight={handleMeasureHeight}
                />
              ))}
              {visibleRange.bottomSpacer > 0 && (
                <div style={{ height: `${visibleRange.bottomSpacer}px` }} aria-hidden="true" />
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
};

export const LogDrawer = React.memo(LogDrawerInner);
