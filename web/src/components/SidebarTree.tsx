import React from "react";
import { useHub } from "../store/hubStore";
import type { SessionSnapshot, TabStatus } from "../types/protocol";

function StatusDot({ status }: { status: TabStatus }) {
  switch (status) {
    case "idle":
      return <span className="inline-block h-2.5 w-2.5 rounded-full bg-emerald-400" title="Idle" />;
    case "running":
      return (
        <span className="relative flex h-2.5 w-2.5" title="Running">
          <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-sky-400 opacity-75" />
          <span className="relative inline-flex h-2.5 w-2.5 rounded-full bg-sky-500" />
        </span>
      );
    case "waiting_permission":
      return (
        <span
          className="inline-block h-2.5 w-2.5 rounded-full bg-amber-400 shadow-[0_0_8px_rgba(251,191,36,0.9)]"
          title="Waiting Permission"
        />
      );
    case "error":
      return <span className="inline-block h-2.5 w-2.5 rounded-full bg-rose-500" title="Error" />;
    case "starting":
      return (
        <span className="inline-block h-2.5 w-2.5 animate-pulse rounded-full bg-slate-400" title="Starting" />
      );
    default:
      return <span className="inline-block h-2.5 w-2.5 rounded-full bg-slate-600" title="Closed" />;
  }
}

export const SidebarTree: React.FC = () => {
  const { state, selectTab, setNewModalOpen, closeSession } = useHub();

  const roots = state.sessionOrder
    .map((id) => state.sessions[id])
    .filter((s): s is SessionSnapshot => Boolean(s) && s.parent_tab_id === null);

  const hasDescendantWaiting = (node: SessionSnapshot): boolean => {
    for (const cid of node.child_tab_ids) {
      const child = state.sessions[cid];
      if (!child) continue;
      if (child.status === "waiting_permission" || hasDescendantWaiting(child)) {
        return true;
      }
    }
    return false;
  };

  const renderNode = (node: SessionSnapshot, indentLevel = 0) => {
    const isActive = state.activeTabId === node.tab_id;
    const pendingCount = (state.pendingPermissions[node.tab_id] ?? []).length;
    const childWaiting = node.parent_tab_id === null && hasDescendantWaiting(node);
    const children = node.child_tab_ids
      .map((cid) => state.sessions[cid])
      .filter((c): c is SessionSnapshot => Boolean(c));

    return (
      <div key={node.tab_id}>
        <div
          onClick={() => selectTab(node.tab_id)}
          style={{ paddingLeft: `${12 + indentLevel * 16}px` }}
          className={`group flex cursor-pointer items-center justify-between gap-2 rounded-lg py-2 pr-2 transition-colors ${
            isActive
              ? "bg-slate-800/90 text-slate-100 ring-1 ring-slate-700"
              : "text-slate-300 hover:bg-slate-800/45"
          }`}
        >
          <div className="flex min-w-0 items-center gap-2.5">
            {indentLevel > 0 && <span className="text-xs text-slate-500">↳</span>}
            <StatusDot status={node.status} />
            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <span className="truncate text-sm font-medium">{node.agent_name}</span>
                {node.depth > 0 && (
                  <span className="rounded bg-slate-700/80 px-1 py-0.5 text-[10px] text-amber-300">
                    {node.sub_agent_mode === "read-only" ? "只读子代理" : `D${node.depth}`}
                  </span>
                )}
                {node.depth === 0 && node.collaboration_enabled && (
                  <span className="rounded bg-indigo-500/20 px-1 py-0.5 text-[10px] text-indigo-300">
                    协作
                  </span>
                )}
              </div>
              <div className="truncate text-[11px] text-slate-500" title={node.cwd}>
                {node.cwd.split("/").filter(Boolean).pop() || node.cwd}
              </div>
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-1">
            {(pendingCount > 0 || childWaiting) && (
              <span
                className="rounded-full bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-amber-300 ring-1 ring-amber-400/40"
                title="等待审批"
              >
                {pendingCount > 0 ? pendingCount : "子待批"}
              </span>
            )}
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                void closeSession(node.tab_id);
              }}
              className="hidden rounded px-1 py-0.5 text-xs text-slate-400 hover:bg-slate-700 hover:text-rose-300 group-hover:inline-block"
              title="关闭会话"
            >
              ✕
            </button>
          </div>
        </div>

        {children.length > 0 && (
          <div className="mt-0.5 space-y-0.5">
            {children.map((child) => renderNode(child, indentLevel + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <aside className="flex h-full w-72 shrink-0 flex-col border-r border-slate-800 bg-slate-950/90">
      <div className="flex items-center justify-between border-b border-slate-800 px-4 py-3">
        <div>
          <div className="flex items-center gap-2">
            <span className="text-sm font-bold tracking-wide text-slate-100">HMUX</span>
            <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-400">
              V0.1
            </span>
          </div>
          <div className="mt-0.5 flex items-center gap-1.5 text-[11px] text-slate-500">
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                state.wsConnected ? "bg-emerald-400" : "bg-rose-500"
              }`}
            />
            <span>{state.wsConnected ? "WS 已连接" : "WS 重连中..."}</span>
          </div>
        </div>
        <button
          type="button"
          onClick={() => setNewModalOpen(true)}
          className="rounded-lg bg-indigo-600 px-2.5 py-1.5 text-xs font-medium text-white shadow-sm hover:bg-indigo-500"
        >
          + 新建会话
        </button>
      </div>

      <div className="flex-1 space-y-1 overflow-y-auto p-2">
        {roots.length === 0 ? (
          <div className="px-3 py-8 text-center text-xs text-slate-500">
            暂无活动会话
            <div className="mt-2">点击上方「+ 新建会话」启动本地 ACP Agent</div>
          </div>
        ) : (
          roots.map((root) => renderNode(root, 0))
        )}
      </div>
    </aside>
  );
};
