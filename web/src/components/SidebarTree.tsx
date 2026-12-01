import React, { useMemo, useRef, useState } from "react";
import {
  shallowEqual,
  useHubActions,
  useHubSelector,
  type HubState,
} from "../store/hubStore";
import type {
  AgentInfo,
  ElicitationRequestPayload,
  PermissionRequestPayload,
  SessionSnapshot,
} from "../types/protocol";
import {
  IconColumns,
  IconCpu,
  IconFolder,
  IconHistory,
  IconNetwork,
  IconPlus,
  IconSearch,
  IconSliders,
  IconStop,
  IconX,
} from "./Icons";
import { StatusDot } from "./StatusBadge";

type FilterMode = "all" | "running" | "waiting";

interface TreeNodeMeta {
  matches: boolean;
  hasDescendantRunning: boolean;
  hasDescendantWaiting: boolean;
}

interface SidebarSlice {
  sessions: Record<string, SessionSnapshot>;
  sessionOrder: string[];
  pendingPermissions: Record<string, PermissionRequestPayload[]>;
  pendingElicitations: Record<string, ElicitationRequestPayload[]>;
  activeTabId: string | null;
  secondaryTabId: string | null;
  splitMode: boolean;
  sidebarCollapsed: boolean;
  sidebarWidth: number;
  agents: AgentInfo[];
}

const EMPTY_SESSIONS: Record<string, SessionSnapshot> = {};
const EMPTY_ORDER: string[] = [];
const EMPTY_PERMS: Record<string, PermissionRequestPayload[]> = {};
const EMPTY_ELICITS: Record<string, ElicitationRequestPayload[]> = {};
const EMPTY_AGENTS: AgentInfo[] = [];

const selectSidebar = (s: HubState): SidebarSlice => {
  // While collapsed the tree is not rendered, so skip carrying heavy session/log
  // state through the store subscription (avoids re-renders during streaming).
  if (s.sidebarCollapsed) {
    return {
      sessions: EMPTY_SESSIONS,
      sessionOrder: EMPTY_ORDER,
      pendingPermissions: EMPTY_PERMS,
      pendingElicitations: EMPTY_ELICITS,
      activeTabId: null,
      secondaryTabId: null,
      splitMode: false,
      sidebarCollapsed: true,
      sidebarWidth: s.sidebarWidth,
      agents: EMPTY_AGENTS,
    };
  }
  return {
    sessions: s.sessions,
    sessionOrder: s.sessionOrder,
    pendingPermissions: s.pendingPermissions,
    pendingElicitations: s.pendingElicitations,
    activeTabId: s.activeTabId,
    secondaryTabId: s.secondaryTabId,
    splitMode: s.splitMode,
    sidebarCollapsed: false,
    sidebarWidth: s.sidebarWidth,
    agents: s.agents,
  };
};

const SidebarTreeInner: React.FC = () => {
  const data = useHubSelector(selectSidebar, shallowEqual);
  const {
    selectTab,
    openInSplit,
    setNewModalOpen,
    setAgentsModalOpen,
    cancelSession,
    closeSession,
    setSidebarWidth,
  } = useHubActions();

  const [query, setQuery] = useState("");
  const [filterMode, setFilterMode] = useState<FilterMode>("all");
  const asideRef = useRef<HTMLElement | null>(null);

  const {
    sessions,
    sessionOrder,
    pendingPermissions,
    pendingElicitations,
    activeTabId,
    secondaryTabId,
    splitMode,
    sidebarCollapsed,
    sidebarWidth,
    agents,
  } = data;

  // Single DFS pass memoising per-node match + descendant-running/-waiting flags,
  // replacing the previous repeated full-tree recursion inside filter and render.
  const { meta: nodeMeta, rootNodes } = useMemo(() => {
    const q = query.trim().toLowerCase();
    const meta = new Map<string, TreeNodeMeta>();

    const selfPending = (id: string): boolean =>
      (pendingPermissions[id]?.length ?? 0) > 0 ||
      (pendingElicitations[id]?.length ?? 0) > 0;

    const visit = (id: string, visiting: Set<string>): TreeNodeMeta => {
      const cached = meta.get(id);
      if (cached) return cached;
      const node = sessions[id];
      if (!node) {
        const empty: TreeNodeMeta = {
          matches: false,
          hasDescendantRunning: false,
          hasDescendantWaiting: false,
        };
        meta.set(id, empty);
        return empty;
      }
      if (visiting.has(id)) {
        return { matches: false, hasDescendantRunning: false, hasDescendantWaiting: false };
      }
      visiting.add(id);

      let childMatches = false;
      let descRunning = false;
      let descWaiting = false;
      for (const cid of node.child_tab_ids) {
        const child = sessions[cid];
        if (!child) continue;
        const info = visit(cid, visiting);
        if (info.matches) childMatches = true;
        if (child.status === "running" || info.hasDescendantRunning) descRunning = true;
        if (
          child.status === "waiting_permission" ||
          child.status === "waiting_elicitation" ||
          selfPending(cid) ||
          info.hasDescendantWaiting
        ) {
          descWaiting = true;
        }
      }
      visiting.delete(id);

      const selfTextMatch =
        !q ||
        node.agent_name.toLowerCase().includes(q) ||
        node.agent_id.toLowerCase().includes(q) ||
        node.cwd.toLowerCase().includes(q) ||
        node.tab_id.toLowerCase().includes(q) ||
        Boolean(node.title && node.title.toLowerCase().includes(q)) ||
        Boolean(node.acp_session_id && node.acp_session_id.toLowerCase().includes(q));
      const selfStatusMatch =
        filterMode === "all" ||
        (filterMode === "running" && (node.status === "running" || descRunning)) ||
        (filterMode === "waiting" &&
          (node.status === "waiting_permission" ||
            node.status === "waiting_elicitation" ||
            selfPending(id) ||
            descWaiting));

      const info: TreeNodeMeta = {
        matches: (selfTextMatch && selfStatusMatch) || childMatches,
        hasDescendantRunning: descRunning,
        hasDescendantWaiting: descWaiting,
      };
      meta.set(id, info);
      return info;
    };

    const roots: { node: SessionSnapshot; info: TreeNodeMeta }[] = [];
    for (const id of sessionOrder) {
      const node = sessions[id];
      if (!node || node.parent_tab_id !== null) continue;
      roots.push({ node, info: visit(id, new Set()) });
    }
    return { meta, rootNodes: roots };
  }, [sessions, sessionOrder, pendingPermissions, pendingElicitations, query, filterMode]);

  const filteredRoots = rootNodes.filter((entry) => entry.info.matches);

  // Sidebar resize: directly mutate the aside DOM width via rAF while dragging,
  // committing (and persisting) the final width once on mouseup.
  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startWidth = sidebarWidth;
    let rafId: number | null = null;
    let latest = startWidth;

    const apply = () => {
      rafId = null;
      const el = asideRef.current;
      if (el) el.style.width = `${latest}px`;
    };

    const onMouseMove = (moveEvent: MouseEvent) => {
      const delta = moveEvent.clientX - startX;
      latest = Math.max(220, Math.min(460, Math.round(startWidth + delta)));
      if (rafId === null) rafId = requestAnimationFrame(apply);
    };

    const onMouseUp = () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      setSidebarWidth(latest);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  if (sidebarCollapsed) {
    return null;
  }

  const renderNode = (node: SessionSnapshot, indentLevel = 0) => {
    const info = nodeMeta.get(node.tab_id);
    if (!info || !info.matches) return null;

    const isPrimary = activeTabId === node.tab_id;
    const isSecondary = splitMode && secondaryTabId === node.tab_id;
    const permCount = (pendingPermissions[node.tab_id] ?? []).length;
    const elicitCount = (pendingElicitations[node.tab_id] ?? []).length;
    const pendingCount = permCount + elicitCount;
    const childWaiting = node.parent_tab_id === null && info.hasDescendantWaiting;
    const children = node.child_tab_ids
      .map((cid) => sessions[cid])
      .filter((c): c is SessionSnapshot => Boolean(c));

    const folderName = node.cwd.split("/").filter(Boolean).pop() || node.cwd;

    return (
      <div key={node.tab_id} className="select-none">
        <div
          onClick={() => selectTab(node.tab_id, "primary")}
          style={{ paddingLeft: `${10 + indentLevel * 18}px` }}
          className={`group relative flex cursor-pointer items-center justify-between gap-2 rounded-lg py-2 pr-2 transition-all ${
            isPrimary
              ? "bg-[var(--bg-active)] text-[var(--text-primary)] ring-1 ring-indigo-500/40"
              : isSecondary
                ? "bg-[var(--bg-surface)] text-[var(--text-primary)] ring-1 ring-sky-500/40"
                : "text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
          }`}
        >
          {/* Left Accent Bar for active tabs */}
          {(isPrimary || isSecondary) && (
            <span
              className={`absolute top-1.5 bottom-1.5 left-0 w-1 rounded-r ${
                isPrimary ? "bg-indigo-500" : "bg-sky-500"
              }`}
            />
          )}

          <div className="flex min-w-0 items-center gap-2">
            {indentLevel > 0 && (
              <span className="font-mono text-xs text-[var(--text-muted)]">└─</span>
            )}
            <StatusDot status={node.status} />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="truncate text-xs font-semibold">{node.agent_name}</span>

                {isPrimary && (
                  <span className="rounded bg-indigo-500/20 px-1 py-0.2 text-[10px] font-medium text-indigo-600 dark:text-indigo-300">
                    主屏
                  </span>
                )}
                {isSecondary && (
                  <span className="rounded bg-sky-500/20 px-1 py-0.2 text-[10px] font-medium text-sky-600 dark:text-sky-300">
                    副屏
                  </span>
                )}

                {node.depth > 0 ? (
                  <span className="rounded border border-amber-500/30 bg-amber-500/10 px-1 py-0.2 text-[10px] font-medium text-amber-600 dark:text-amber-300">
                    {node.sub_agent_mode === "read-only" ? "只读子代理" : `D${node.depth}`}
                    {node.applied_session_mode ? ` · ${node.applied_session_mode}` : ""}
                  </span>
                ) : (
                  <>
                    {(node.origin === "loaded" || node.origin === "resumed") && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded border border-emerald-500/30 bg-emerald-500/10 px-1 py-0.2 text-[10px] font-medium text-emerald-600 dark:text-emerald-300"
                        title={
                          node.origin === "resumed"
                            ? "通过 ACP session/resume 恢复的历史会话"
                            : "通过 ACP session/load 加载的历史会话"
                        }
                      >
                        <IconHistory size={9} />
                        <span>{node.origin === "resumed" ? "恢复" : "历史"}</span>
                      </span>
                    )}
                    {node.collaboration_enabled && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded border border-indigo-500/30 bg-indigo-500/10 px-1 py-0.2 text-[10px] font-medium text-indigo-600 dark:text-indigo-300"
                        title="已启用方案 A 项目级 Loopback MCP 协作"
                      >
                        <IconNetwork size={10} />
                        <span>协作</span>
                      </span>
                    )}
                  </>
                )}
              </div>

              {node.title && (
                <div
                  className="mt-0.5 truncate text-[11px] font-medium text-[var(--text-primary)] opacity-90"
                  title={node.title}
                >
                  {node.title}
                </div>
              )}

              <div
                className="mt-0.5 flex items-center gap-1 truncate text-[11px] text-[var(--text-muted)]"
                title={node.cwd}
              >
                <IconFolder size={11} className="shrink-0 opacity-75" />
                <span className="truncate font-mono">{folderName}</span>
                {children.length > 0 && (
                  <span className="ml-1 rounded bg-[var(--bg-surface-hover)] px-1 text-[10px]">
                    {children.length} 子会话
                  </span>
                )}
              </div>
            </div>
          </div>

          {/* Right badges & hover quick actions */}
          <div className="flex shrink-0 items-center gap-1">
            {(pendingCount > 0 || childWaiting) && (
              <span
                className={`rounded-full px-1.5 py-0.5 text-[10px] font-bold ring-1 ${
                  elicitCount > 0 && permCount === 0
                    ? "bg-violet-500/20 text-violet-600 ring-violet-500/40 dark:text-violet-300"
                    : "bg-amber-500/20 text-amber-600 ring-amber-500/40 dark:text-amber-300"
                }`}
                title="等待人工审批或输入"
              >
                {pendingCount > 0
                  ? elicitCount > 0 && permCount === 0
                    ? `${elicitCount} 待输入`
                    : `${pendingCount} 待处理`
                  : "子待处理"}
              </span>
            )}

            <div className="hidden items-center gap-0.5 group-hover:flex">
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  openInSplit(node.tab_id);
                }}
                className="rounded p-1 text-[var(--text-muted)] hover:bg-[var(--bg-surface-hover)] hover:text-indigo-500"
                title="在右侧副屏并列打开"
              >
                <IconColumns size={13} />
              </button>

              {(node.status === "running" ||
                node.status === "waiting_permission" ||
                node.status === "waiting_elicitation") && (
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    void cancelSession(node.tab_id);
                  }}
                  className="rounded p-1 text-[var(--text-muted)] hover:bg-[var(--bg-surface-hover)] hover:text-amber-500"
                  title="停止运行"
                >
                  <IconStop size={12} />
                </button>
              )}

              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  void closeSession(node.tab_id);
                }}
                className="rounded p-1 text-[var(--text-muted)] hover:bg-[var(--bg-surface-hover)] hover:text-rose-500"
                title="关闭会话"
              >
                <IconX size={13} />
              </button>
            </div>
          </div>
        </div>

        {children.length > 0 && (
          <div className="mt-0.5 space-y-0.5 border-l border-dashed border-[var(--border-default)] ml-4">
            {children.map((child) => renderNode(child, indentLevel + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <aside
      ref={asideRef}
      style={{ width: `${sidebarWidth}px` }}
      className="hmux-panel relative flex h-full min-h-0 shrink-0 flex-col overflow-hidden border-r"
    >
      {/* Search & Status Filter Bar */}
      <div className="shrink-0 space-y-2 border-b border-[var(--border-subtle)] p-2.5">
        <div className="relative">
          <IconSearch
            size={13}
            className="pointer-events-none absolute top-2.5 left-2.5 text-[var(--text-muted)]"
          />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="过滤会话、Agent 或目录..."
            className="hmux-input w-full rounded-lg border py-1.5 pr-7 pl-8 text-xs placeholder-[var(--text-muted)]"
          />
          {query && (
            <button
              type="button"
              onClick={() => setQuery("")}
              className="absolute top-2 right-2 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
            >
              <IconX size={13} />
            </button>
          )}
        </div>

        <div className="flex items-center justify-between gap-1">
          <div className="flex items-center gap-1">
            {(
              [
                { id: "all", label: "全部" },
                { id: "running", label: "运行中" },
                { id: "waiting", label: "待审批" },
              ] as const
            ).map((tab) => (
              <button
                key={tab.id}
                type="button"
                onClick={() => setFilterMode(tab.id)}
                className={`rounded-md px-2 py-0.5 text-[11px] font-medium transition-colors ${
                  filterMode === tab.id
                    ? "bg-indigo-600 text-white"
                    : "text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
                }`}
              >
                {tab.label}
              </button>
            ))}
          </div>

          <span className="text-[11px] text-[var(--text-muted)]">
            {Object.keys(sessions).length} 会话
          </span>
        </div>
      </div>

      {/* Session Tree List */}
      <div className="min-h-0 flex-1 space-y-1 overflow-y-auto overscroll-contain p-2">
        {rootNodes.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center px-4 py-10 text-center">
            <div className="mb-2 flex h-10 w-10 items-center justify-center rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-muted)]">
              <IconNetwork size={18} />
            </div>
            <div className="text-xs font-medium text-[var(--text-secondary)]">
              暂无活动 ACP 会话
            </div>
            <p className="mt-1 text-[11px] leading-relaxed text-[var(--text-muted)]">
              启动一个或多个本地编程 Agent，支持树形嵌套子代理与同屏分栏对比
            </p>
            <div className="mt-3 flex flex-wrap items-center justify-center gap-2">
              <button
                type="button"
                onClick={() => setNewModalOpen(true, "primary", null, "new")}
                className="flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-indigo-500"
              >
                <IconPlus size={13} />
                <span>新建主会话</span>
              </button>
              <button
                type="button"
                onClick={() => setNewModalOpen(true, "primary", null, "history")}
                className="flex items-center gap-1.5 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2.5 py-1.5 text-xs font-medium text-[var(--text-secondary)] hover:border-indigo-500/40 hover:text-[var(--text-primary)]"
              >
                <IconHistory size={13} className="text-indigo-500" />
                <span>历史会话</span>
              </button>
            </div>
          </div>
        ) : filteredRoots.length === 0 ? (
          <div className="py-8 text-center text-xs text-[var(--text-muted)]">
            无匹配的会话
          </div>
        ) : (
          filteredRoots.map((entry) => renderNode(entry.node, 0))
        )}
      </div>

      {/* Bottom Registered Agents Quick Bar */}
      <div className="shrink-0 border-t border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] p-2.5">
        <div className="mb-1.5 flex items-center justify-between text-[11px] text-[var(--text-muted)]">
          <span className="flex items-center gap-1 font-medium">
            <IconCpu size={12} />
            <span>已注册 Agent ({agents.length})</span>
          </span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setAgentsModalOpen(true)}
              className="inline-flex items-center gap-0.5 font-medium text-[var(--text-secondary)] hover:text-indigo-500"
              title="打开 Agents 配置菜单"
            >
              <IconSliders size={11} />
              <span>配置</span>
            </button>
            <button
              type="button"
              onClick={() => setNewModalOpen(true, "primary", null, "history")}
              className="inline-flex items-center gap-0.5 font-medium text-[var(--text-secondary)] hover:text-indigo-500"
              title="查看并恢复 ACP 历史会话 (Alt+H)"
            >
              <IconHistory size={11} />
              <span>历史</span>
            </button>
            <button
              type="button"
              onClick={() => setNewModalOpen(true, "primary", null, "new")}
              className="font-medium text-indigo-500 hover:underline"
            >
              + 启动
            </button>
          </div>
        </div>
        <div className="flex flex-wrap gap-1">
          {agents.map((agent) => (
            <button
              key={agent.id}
              type="button"
              onClick={() => setNewModalOpen(true, "primary", agent.id)}
              className="inline-flex items-center gap-1 rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] transition-colors hover:border-indigo-500/40 hover:text-[var(--text-primary)]"
              title={`${agent.name}: ${agent.description} (${agent.command})${agent.context_window ? ` · Context: ${agent.context_window.toLocaleString()}` : ""}${agent.allow_as_sub_agent === false ? " · 默认禁止作为 Sub-Agent" : ""}`}
            >
              <span>{agent.name}</span>
              {agent.allow_as_sub_agent === false && (
                <span className="rounded bg-amber-500/15 px-1 text-[9px] text-amber-600 dark:text-amber-300">
                  主
                </span>
              )}
            </button>
          ))}
        </div>
      </div>

      {/* Drag Handle to Resize Sidebar */}
      <div
        onMouseDown={startResize}
        className="absolute top-0 right-0 bottom-0 z-20 w-1 cursor-col-resize transition-colors hover:bg-indigo-500/60"
        title="拖拽调节侧栏宽度"
      />
    </aside>
  );
};

export const SidebarTree = React.memo(SidebarTreeInner);
