import React, { useState } from "react";
import {
  selectAllPendingElicitations,
  selectAllPendingPermissions,
  shallowEqual,
  useHubActions,
  useHubSelector,
  type HubState,
} from "../store/hubStore";
import {
  IconBell,
  IconColumns,
  IconGauge,
  IconHistory,
  IconMonitor,
  IconMoon,
  IconPanelLeft,
  IconPlus,
  IconSearch,
  IconShieldAlert,
  IconSliders,
  IconSun,
  IconSwap,
  IconTerminal,
} from "./Icons";

interface TopBarSlice {
  wsConnected: boolean;
  splitMode: boolean;
  secondaryTabId: string | null;
  drawerOpen: boolean;
  sidebarCollapsed: boolean;
  themeMode: HubState["themeMode"];
  resolvedTheme: HubState["resolvedTheme"];
  agentsModalOpen: boolean;
  quotaModalOpen: boolean;
  quotaAlertLevel: "none" | "warning" | "exhausted";
  agentCount: number;
  rootCount: number;
  subCount: number;
  runningCount: number;
  totalSessions: number;
  pendingTotal: number;
}

const selectTopBar = (s: HubState): TopBarSlice => {
  let rootCount = 0;
  let subCount = 0;
  let runningCount = 0;
  let totalSessions = 0;
  for (const session of Object.values(s.sessions)) {
    totalSessions += 1;
    if (session.parent_tab_id === null) rootCount += 1;
    else subCount += 1;
    if (session.status === "running") runningCount += 1;
  }
  const pendingTotal =
    selectAllPendingPermissions(s).length + selectAllPendingElicitations(s).length;
  let quotaAlertLevel: "none" | "warning" | "exhausted" = "none";
  for (const snap of Object.values(s.quotasByAgent)) {
    if (snap.status === "exhausted") {
      quotaAlertLevel = "exhausted";
      break;
    }
    if (snap.status === "warning" || snap.status === "auth_required") {
      quotaAlertLevel = "warning";
    }
  }
  return {
    wsConnected: s.wsConnected,
    splitMode: s.splitMode,
    secondaryTabId: s.secondaryTabId,
    drawerOpen: s.drawerOpen,
    sidebarCollapsed: s.sidebarCollapsed,
    themeMode: s.themeMode,
    resolvedTheme: s.resolvedTheme,
    agentsModalOpen: s.agentsModalOpen,
    quotaModalOpen: s.quotaModalOpen,
    quotaAlertLevel,
    agentCount: s.agents.length,
    rootCount,
    subCount,
    runningCount,
    totalSessions,
    pendingTotal,
  };
};

const TopWorkspaceBarInner: React.FC = () => {
  const bar = useHubSelector(selectTopBar, shallowEqual);
  const {
    setSidebarCollapsed,
    setSplitMode,
    swapPanes,
    setNewModalOpen,
    setAgentsModalOpen,
    setQuotaModalOpen,
    setApprovalCenterOpen,
    setCommandPaletteOpen,
    setDrawerOpen,
    setThemeMode,
  } = useHubActions();

  const [notifPerm, setNotifPerm] = useState<NotificationPermission | "unsupported">(
    typeof window !== "undefined" && "Notification" in window
      ? window.Notification.permission
      : "unsupported"
  );

  const handleRequestNotif = async () => {
    if (typeof window !== "undefined" && "Notification" in window) {
      const perm = await window.Notification.requestPermission();
      setNotifPerm(perm);
    }
  };

  const { rootCount, subCount, runningCount, pendingTotal, totalSessions } = bar;

  return (
    <header className="hmux-panel relative z-30 flex h-12 shrink-0 items-center justify-between border-b px-3 select-none">
      {/* Left: Brand, Sidebar Toggle, WS state & Stats */}
      <div className="flex items-center gap-2.5">
        <button
          type="button"
          onClick={() => setSidebarCollapsed(!bar.sidebarCollapsed)}
          className="rounded-lg p-1.5 text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
          title={bar.sidebarCollapsed ? "展开会话侧栏 (Alt+B)" : "收起会话侧栏 (Alt+B)"}
        >
          <IconPanelLeft size={16} />
        </button>

        <div className="flex items-center gap-2">
          <div className="flex h-6 w-6 items-center justify-center rounded-md bg-indigo-600 text-xs font-bold text-white shadow-xs">
            H
          </div>
          <span className="text-sm font-bold tracking-tight text-[var(--text-primary)]">
            HMUX
          </span>
          <span className="rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[10px] font-medium text-[var(--text-muted)]">
            ACP Multiplexer
          </span>
        </div>

        {/* WebSocket connection status */}
        <div
          className={`ml-1 flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium ${
            bar.wsConnected
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
              : "border-rose-500/30 bg-rose-500/10 text-rose-600 dark:text-rose-400"
          }`}
        >
          <span
            className={`h-1.5 w-1.5 rounded-full ${
              bar.wsConnected ? "bg-emerald-500" : "animate-ping bg-rose-500"
            }`}
          />
          <span>{bar.wsConnected ? "已连接" : "重连中"}</span>
        </div>

        {/* Quick fleet counters */}
        {totalSessions > 0 && (
          <div className="hidden items-center gap-2 border-l border-[var(--border-subtle)] pl-3 text-xs text-[var(--text-muted)] md:flex">
            <span>
              主会话 <strong className="text-[var(--text-primary)]">{rootCount}</strong>
            </span>
            {subCount > 0 && (
              <span>
                · 子代理 <strong className="text-indigo-500">{subCount}</strong>
              </span>
            )}
            {runningCount > 0 && (
              <span className="text-sky-500">
                · <strong>{runningCount}</strong> 运行中
              </span>
            )}
          </div>
        )}
      </div>

      {/* Center: Command Palette Search Trigger */}
      <div className="hidden max-w-xs flex-1 px-4 sm:block">
        <button
          type="button"
          onClick={() => setCommandPaletteOpen(true)}
          className="flex w-full items-center justify-between rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-3 py-1.5 text-xs text-[var(--text-muted)] transition-colors hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
        >
          <span className="flex items-center gap-2 truncate">
            <IconSearch size={13} />
            <span className="truncate">搜索会话、切换分屏、快捷命令...</span>
          </span>
          <kbd className="ml-2 shrink-0 rounded border border-[var(--border-default)] bg-[var(--bg-panel)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-secondary)]">
            ⌘K
          </kbd>
        </button>
      </div>

      {/* Right: Global Approval Center, Split View, Log Drawer, Theme Switcher, New Session */}
      <div className="flex items-center gap-1.5">
        {/* Global Approval Center Button */}
        <button
          type="button"
          onClick={() => setApprovalCenterOpen(true)}
          className={`flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-all ${
            pendingTotal > 0
              ? "animate-pulse border-amber-500/60 bg-amber-500/15 text-amber-600 shadow-[0_0_12px_rgba(245,158,11,0.25)] dark:text-amber-300"
              : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
          }`}
          title="跨会话全局审批中心 (Alt+A)"
        >
          <IconShieldAlert size={14} />
          <span className="hidden sm:inline">审批中心</span>
          <span
            className={`rounded-full px-1.5 py-0.2 text-[10px] font-bold ${
              pendingTotal > 0
                ? "bg-amber-500 text-slate-950"
                : "bg-[var(--bg-panel)] text-[var(--text-muted)]"
            }`}
          >
            {pendingTotal}
          </span>
        </button>

        {/* Split-View Toggle */}
        <div className="flex items-center rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5">
          <button
            type="button"
            onClick={() => setSplitMode(!bar.splitMode)}
            className={`flex items-center gap-1.5 rounded-md px-2 py-1 text-xs font-medium transition-colors ${
              bar.splitMode
                ? "bg-indigo-600 text-white shadow-xs"
                : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
            title="切换左右分屏并列视图 (Alt+S)"
          >
            <IconColumns size={14} />
            <span className="hidden lg:inline">{bar.splitMode ? "双屏并列" : "分屏"}</span>
          </button>
          {bar.splitMode && bar.secondaryTabId && (
            <button
              type="button"
              onClick={swapPanes}
              className="ml-0.5 rounded-md p-1 text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
              title="交换主屏与副屏会话"
            >
              <IconSwap size={13} />
            </button>
          )}
        </div>

        {/* Log Drawer Toggle */}
        <button
          type="button"
          onClick={() => setDrawerOpen(!bar.drawerOpen)}
          className={`flex items-center gap-1 rounded-lg border px-2 py-1.5 text-xs font-medium transition-colors ${
            bar.drawerOpen
              ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
              : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
          }`}
          title="切换底部 ACP & Stderr 调试日志抽屉 (Alt+L)"
        >
          <IconTerminal size={14} />
          <span className="hidden xl:inline">日志</span>
        </button>

        {/* Quota Overview Button */}
        <button
          type="button"
          onClick={() => setQuotaModalOpen(true)}
          className={`relative flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors ${
            bar.quotaModalOpen
              ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
              : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
          }`}
          title="查看全局 Agent 额度总览 (Alt+Q)"
        >
          <IconGauge size={14} />
          <span className="hidden lg:inline">额度</span>
          {bar.quotaAlertLevel !== "none" && (
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                bar.quotaAlertLevel === "exhausted" ? "bg-rose-500" : "bg-amber-500"
              }`}
            />
          )}
        </button>

        {/* Agents Config Menu Button */}
        <button
          type="button"
          onClick={() => setAgentsModalOpen(true)}
          className={`flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors ${
            bar.agentsModalOpen
              ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
              : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
          }`}
          title="管理与新增 ACP Agents 配置 (Alt+G)"
        >
          <IconSliders size={14} />
          <span className="hidden lg:inline">Agents</span>
          <span className="rounded bg-[var(--bg-panel)] px-1 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
            {bar.agentCount}
          </span>
        </button>

        {/* Desktop Notifications permission button */}
        {notifPerm === "default" && (
          <button
            type="button"
            onClick={() => void handleRequestNotif()}
            className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
            title="开启浏览器桌面审批通知"
          >
            <IconBell size={14} />
          </button>
        )}

        {/* Dual-Theme Segmented Switcher (Light / Dark / System) */}
        <div
          className="flex items-center rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5"
          title="切换明亮 / 暗黑 / 跟随系统主题 (Alt+T)"
        >
          <button
            type="button"
            onClick={() => setThemeMode("light")}
            className={`rounded-md p-1 transition-colors ${
              bar.themeMode === "light"
                ? "bg-[var(--bg-panel)] text-amber-500 shadow-xs"
                : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
            }`}
            title="明亮主题 (Light)"
          >
            <IconSun size={14} />
          </button>
          <button
            type="button"
            onClick={() => setThemeMode("dark")}
            className={`rounded-md p-1 transition-colors ${
              bar.themeMode === "dark"
                ? "bg-[var(--bg-panel)] text-indigo-400 shadow-xs"
                : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
            }`}
            title="暗黑主题 (Dark)"
          >
            <IconMoon size={14} />
          </button>
          <button
            type="button"
            onClick={() => setThemeMode("system")}
            className={`rounded-md p-1 transition-colors ${
              bar.themeMode === "system"
                ? "bg-[var(--bg-panel)] text-indigo-500 shadow-xs"
                : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
            }`}
            title="跟随系统外观 (System)"
          >
            <IconMonitor size={14} />
          </button>
        </div>

        {/* Historical Sessions CTA */}
        <button
          type="button"
          onClick={() => setNewModalOpen(true, "primary", null, "history")}
          className="flex items-center gap-1.5 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2.5 py-1.5 text-xs font-medium text-[var(--text-secondary)] transition-colors hover:border-indigo-500/40 hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
          title="浏览并恢复 ACP 历史会话 (Alt+H)"
        >
          <IconHistory size={14} className="text-indigo-500" />
          <span className="hidden md:inline">历史会话</span>
        </button>

        {/* New Session CTA */}
        <button
          type="button"
          onClick={() => setNewModalOpen(true, "primary", null, "new")}
          className="flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs transition-colors hover:bg-indigo-500"
          title="新建 ACP 会话 (Alt+N)"
        >
          <IconPlus size={14} />
          <span className="hidden sm:inline">新建会话</span>
        </button>
      </div>
    </header>
  );
};

export const TopWorkspaceBar = React.memo(TopWorkspaceBarInner);
