import React, { useMemo, useState } from "react";
import { useHub } from "../store/hubStore";
import type { SessionSnapshot } from "../types/protocol";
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

export const SidebarTree: React.FC = () => {
  const {
    state,
    selectTab,
    openInSplit,
    setNewModalOpen,
    setAgentsModalOpen,
    cancelSession,
    closeSession,
    setSidebarWidth,
  } = useHub();

  const [query, setQuery] = useState("");
  const [filterMode, setFilterMode] = useState<FilterMode>("all");

  const roots = useMemo(() => {
    return state.sessionOrder
      .map((id) => state.sessions[id])
      .filter((s): s is SessionSnapshot => Boolean(s) && s.parent_tab_id === null);
  }, [state.sessionOrder, state.sessions]);

  const hasDescendantWaiting = (node: SessionSnapshot): boolean => {
    for (const cid of node.child_tab_ids) {
      const child = state.sessions[cid];
      if (!child) continue;
      const childPending =
        (state.pendingPermissions[cid] ?? []).length > 0 ||
        (state.pendingElicitations[cid] ?? []).length > 0;
      if (
        child.status === "waiting_permission" ||
        child.status === "waiting_elicitation" ||
        childPending ||
        hasDescendantWaiting(child)
      ) {
        return true;
      }
    }
    return false;
  };

  const hasDescendantRunning = (node: SessionSnapshot): boolean => {
    for (const cid of node.child_tab_ids) {
      const child = state.sessions[cid];
      if (!child) continue;
      if (child.status === "running" || hasDescendantRunning(child)) {
        return true;
      }
    }
    return false;
  };

  const nodeMatchesFilter = (node: SessionSnapshot): boolean => {
    const q = query.trim().toLowerCase();
    const selfTextMatch =
      !q ||
      node.agent_name.toLowerCase().includes(q) ||
      node.agent_id.toLowerCase().includes(q) ||
      node.cwd.toLowerCase().includes(q) ||
      node.tab_id.toLowerCase().includes(q) ||
      Boolean(node.title && node.title.toLowerCase().includes(q)) ||
      Boolean(node.acp_session_id && node.acp_session_id.toLowerCase().includes(q));

    const selfPending =
      (state.pendingPermissions[node.tab_id] ?? []).length > 0 ||
      (state.pendingElicitations[node.tab_id] ?? []).length > 0;
    const selfStatusMatch =
      filterMode === "all" ||
      (filterMode === "running" &&
        (node.status === "running" || hasDescendantRunning(node))) ||
      (filterMode === "waiting" &&
        (node.status === "waiting_permission" ||
          node.status === "waiting_elicitation" ||
          selfPending ||
          hasDescendantWaiting(node)));

    if (selfTextMatch && selfStatusMatch) return true;

    return node.child_tab_ids.some((cid) => {
      const child = state.sessions[cid];
      return child ? nodeMatchesFilter(child) : false;
    });
  };

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startWidth = state.sidebarWidth;

    const onMouseMove = (moveEvent: MouseEvent) => {
      const delta = moveEvent.clientX - startX;
      setSidebarWidth(startWidth + delta);
    };

    const onMouseUp = () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  if (state.sidebarCollapsed) {
    return null;
  }

  const renderNode = (node: SessionSnapshot, indentLevel = 0) => {
    if (!nodeMatchesFilter(node)) return null;

    const isPrimary = state.activeTabId === node.tab_id;
    const isSecondary = state.splitMode && state.secondaryTabId === node.tab_id;
    const permCount = (state.pendingPermissions[node.tab_id] ?? []).length;
    const elicitCount = (state.pendingElicitations[node.tab_id] ?? []).length;
    const pendingCount = permCount + elicitCount;
    const childWaiting = node.parent_tab_id === null && hasDescendantWaiting(node);
    const children = node.child_tab_ids
      .map((cid) => state.sessions[cid])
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

  const filteredRoots = roots.filter(nodeMatchesFilter);

  return (
    <aside
      style={{ width: `${state.sidebarWidth}px` }}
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
            {Object.keys(state.sessions).length} 会话
          </span>
        </div>
      </div>

      {/* Session Tree List */}
      <div className="min-h-0 flex-1 space-y-1 overflow-y-auto overscroll-contain p-2">
        {roots.length === 0 ? (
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
          filteredRoots.map((root) => renderNode(root, 0))
        )}
      </div>

      {/* Bottom Registered Agents Quick Bar */}
      <div className="shrink-0 border-t border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] p-2.5">
        <div className="mb-1.5 flex items-center justify-between text-[11px] text-[var(--text-muted)]">
          <span className="flex items-center gap-1 font-medium">
            <IconCpu size={12} />
            <span>已注册 Agent ({state.agents.length})</span>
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
          {state.agents.map((agent) => (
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
