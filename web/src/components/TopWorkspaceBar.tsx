import React, { useState } from "react";
import { useViewport } from "../hooks/useViewport";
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
  IconFileCode,
  IconGauge,
  IconHistory,
  IconKeyboard,
  IconMenu,
  IconMonitor,
  IconMoon,
  IconPanelLeft,
  IconPanelRight,
  IconPlus,
  IconSearch,
  IconShieldAlert,
  IconSliders,
  IconSun,
  IconSwap,
  IconTerminal,
} from "./Icons";
import { OverflowMenu } from "./OverflowMenu";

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
  filePreviewMode: HubState["filePreviewMode"];
  filePreviewOpen: boolean;
  filePreviewTabCount: number;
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
    filePreviewMode: s.filePreviewMode,
    filePreviewOpen: s.filePreviewOpen,
    filePreviewTabCount: s.filePreviewTabs.length,
  };
};

interface OverflowItem {
  id: string;
  label: string;
  shortcut?: string;
  icon: React.ReactNode;
  onSelect: () => void;
  active?: boolean;
  badge?: React.ReactNode;
}

const TopWorkspaceBarInner: React.FC = () => {
  const bar = useHubSelector(selectTopBar, shallowEqual);
  const viewport = useViewport();
  const {
    setSidebarCollapsed,
    setMobileSidebarOpen,
    setSplitMode,
    swapPanes,
    setNewModalOpen,
    setAgentsModalOpen,
    setQuotaModalOpen,
    setApprovalCenterOpen,
    setCommandPaletteOpen,
    setDrawerOpen,
    setThemeMode,
    setShortcutsHelpOpen,
    setFilePreviewMode,
    setFilePreviewOpen,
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
  const isDrawerLayout = viewport.isDrawerLayout;

  const toggleSidebar = () => {
    if (isDrawerLayout) setMobileSidebarOpen(true);
    else setSidebarCollapsed(!bar.sidebarCollapsed);
  };

  const overflowItems: OverflowItem[] = [
    {
      id: "palette",
      label: "命令面板",
      shortcut: "⌘K",
      icon: <IconSearch size={14} />,
      onSelect: () => setCommandPaletteOpen(true),
    },
    {
      id: "split",
      label: bar.splitMode ? "关闭分屏" : "开启分屏",
      shortcut: "⌥S",
      icon: <IconColumns size={14} />,
      active: bar.splitMode,
      onSelect: () => setSplitMode(!bar.splitMode),
    },
    {
      id: "logs",
      label: bar.drawerOpen ? "收起日志抽屉" : "展开日志抽屉",
      shortcut: "⌥L",
      icon: <IconTerminal size={14} />,
      active: bar.drawerOpen,
      onSelect: () => setDrawerOpen(!bar.drawerOpen),
    },
    ...(bar.filePreviewTabCount > 0
      ? [
          {
            id: "toggle-file-preview-open",
            label: bar.filePreviewOpen
              ? "收起文件预览"
              : `重新打开文件预览 (${bar.filePreviewTabCount})`,
            icon: <IconFileCode size={14} />,
            active: bar.filePreviewOpen,
            onSelect: () => setFilePreviewOpen(!bar.filePreviewOpen),
          },
        ]
      : []),
    {
      id: "file-preview-mode",
      label:
        bar.filePreviewMode === "split"
          ? "文件预览方式：工作台分屏 → 切换弹窗"
          : "文件预览方式：弹窗 → 切换工作台分屏",
      icon: <IconPanelRight size={14} />,
      active: bar.filePreviewMode === "split",
      onSelect: () =>
        setFilePreviewMode(bar.filePreviewMode === "split" ? "modal" : "split"),
    },
    {
      id: "quota",
      label: "额度总览",
      shortcut: "⌥Q",
      icon: <IconGauge size={14} />,
      active: bar.quotaModalOpen,
      badge:
        bar.quotaAlertLevel !== "none" ? (
          <span
            className={`h-1.5 w-1.5 shrink-0 rounded-full ${
              bar.quotaAlertLevel === "exhausted" ? "bg-rose-500" : "bg-amber-500"
            }`}
          />
        ) : undefined,
      onSelect: () => setQuotaModalOpen(true),
    },
    {
      id: "agents",
      label: "Agents 配置",
      shortcut: "⌥G",
      icon: <IconSliders size={14} />,
      active: bar.agentsModalOpen,
      badge: <span className="hmux-kbd shrink-0">{bar.agentCount}</span>,
      onSelect: () => setAgentsModalOpen(true),
    },
    {
      id: "history",
      label: "历史会话",
      shortcut: "⌥H",
      icon: <IconHistory size={14} />,
      onSelect: () => setNewModalOpen(true, "primary", null, "history"),
    },
    {
      id: "theme-light",
      label: "明亮主题",
      shortcut: "⌥T",
      icon: <IconSun size={14} />,
      active: bar.themeMode === "light",
      onSelect: () => setThemeMode("light"),
    },
    {
      id: "theme-dark",
      label: "暗黑主题",
      icon: <IconMoon size={14} />,
      active: bar.themeMode === "dark",
      onSelect: () => setThemeMode("dark"),
    },
    {
      id: "theme-system",
      label: "跟随系统外观",
      icon: <IconMonitor size={14} />,
      active: bar.themeMode === "system",
      onSelect: () => setThemeMode("system"),
    },
    ...(notifPerm === "default"
      ? [
          {
            id: "notif",
            label: "开启桌面审批通知",
            icon: <IconBell size={14} />,
            onSelect: () => void handleRequestNotif(),
          },
        ]
      : []),
    {
      id: "shortcuts",
      label: "键盘快捷键",
      shortcut: "?",
      icon: <IconKeyboard size={14} />,
      onSelect: () => setShortcutsHelpOpen(true),
    },
  ];

  return (
    <header className="hmux-panel relative z-30 flex h-12 shrink-0 items-center justify-between gap-2 border-b px-2 select-none sm:px-3">
      {/* Left: Brand, Sidebar Toggle, WS state & Stats */}
      <div className="flex min-w-0 shrink-0 items-center gap-2 sm:gap-2.5">
        <button
          type="button"
          onClick={toggleSidebar}
          className="hmux-btn hmux-btn-icon hmux-btn-ghost"
          title={
            isDrawerLayout
              ? "打开会话侧栏 (Alt+B)"
              : bar.sidebarCollapsed
                ? "展开会话侧栏 (Alt+B)"
                : "收起会话侧栏 (Alt+B)"
          }
          aria-label="切换会话侧栏"
        >
          {isDrawerLayout ? <IconMenu size={16} /> : <IconPanelLeft size={16} />}
        </button>

        <div className="flex min-w-0 items-center gap-2">
          <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-indigo-600 text-xs font-bold text-white shadow-xs">
            H
          </div>
          <span className="text-sm font-bold tracking-tight whitespace-nowrap text-[var(--text-primary)]">
            HMUX
          </span>
          <span className="hidden shrink-0 rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[10px] font-medium whitespace-nowrap text-[var(--text-muted)] 2xl:inline-block">
            ACP Multiplexer
          </span>
        </div>

        {/* WebSocket connection status */}
        <div
          className={`flex shrink-0 items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium whitespace-nowrap ${
            bar.wsConnected
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
              : "border-rose-500/30 bg-rose-500/10 text-rose-600 dark:text-rose-400"
          }`}
          title={bar.wsConnected ? "WebSocket 已连接" : "WebSocket 重连中"}
        >
          <span
            className={`h-1.5 w-1.5 shrink-0 rounded-full ${
              bar.wsConnected ? "bg-emerald-500" : "animate-ping bg-rose-500"
            }`}
          />
          <span className="hidden xs:inline">{bar.wsConnected ? "已连接" : "重连中"}</span>
        </div>

        {/* Quick fleet counters */}
        {totalSessions > 0 && (
          <div className="hidden shrink-0 items-center gap-2 border-l border-[var(--border-subtle)] pl-3 text-xs whitespace-nowrap text-[var(--text-muted)] xl:flex">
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
      <div className="hidden min-w-0 max-w-xs flex-1 px-2 sm:block">
        <button
          type="button"
          onClick={() => setCommandPaletteOpen(true)}
          className="flex w-full items-center justify-between rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-3 py-1.5 text-xs text-[var(--text-muted)] transition-colors hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
        >
          <span className="flex min-w-0 items-center gap-2 truncate">
            <IconSearch size={13} className="shrink-0" />
            <span className="truncate">搜索会话、切换分屏、快捷命令...</span>
          </span>
          <kbd className="hmux-kbd ml-2 shrink-0">⌘K</kbd>
        </button>
      </div>

      {/* Right: Global Approval Center, Split View, Log Drawer, Theme Switcher, New Session */}
      <div className="flex shrink-0 items-center gap-1 sm:gap-1.5">
        {/* Global Approval Center Button */}
        <button
          type="button"
          onClick={() => setApprovalCenterOpen(true)}
          className={`hmux-btn hmux-btn-md ${
            pendingTotal > 0
              ? "animate-pulse border-amber-500/60 bg-amber-500/15 text-amber-600 shadow-[0_0_12px_rgba(245,158,11,0.25)] dark:text-amber-300"
              : "hmux-btn-secondary"
          }`}
          title="跨会话全局审批中心 (Alt+A)"
          aria-label={`审批中心，${pendingTotal} 项待处理`}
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
        <div className="hidden items-center rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5 md:flex">
          <button
            type="button"
            onClick={() => setSplitMode(!bar.splitMode)}
            className={`flex items-center gap-1.5 rounded-md px-2 py-1 text-xs font-medium transition-colors ${
              bar.splitMode
                ? "bg-indigo-600 text-white shadow-xs"
                : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
            title="切换左右分屏并列视图 (Alt+S)"
            aria-label="切换左右分屏"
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
              aria-label="交换主屏与副屏会话"
            >
              <IconSwap size={13} />
            </button>
          )}
        </div>

        {/* File Preview quick toggle (visible once any preview tab exists) */}
        {bar.filePreviewTabCount > 0 && (
          <button
            type="button"
            onClick={() => setFilePreviewOpen(!bar.filePreviewOpen)}
            className={`hmux-btn hmux-btn-md hidden lg:flex ${
              bar.filePreviewOpen
                ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                : "hmux-btn-secondary"
            }`}
            title={
              bar.filePreviewOpen
                ? "收起文件预览面板"
                : `展开文件预览 (${bar.filePreviewTabCount} 个已打开文件)`
            }
            aria-label="切换文件预览"
          >
            <IconFileCode size={14} />
            <span className="hidden xl:inline">预览</span>
            <span className="rounded bg-[var(--bg-panel)] px-1 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
              {bar.filePreviewTabCount}
            </span>
          </button>
        )}

        {/* Log Drawer Toggle */}
        <button
          type="button"
          onClick={() => setDrawerOpen(!bar.drawerOpen)}
          className={`hmux-btn hmux-btn-md hidden lg:flex ${
            bar.drawerOpen
              ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
              : "hmux-btn-secondary"
          }`}
          title="切换底部 ACP & Stderr 调试日志抽屉 (Alt+L)"
          aria-label="切换日志抽屉"
        >
          <IconTerminal size={14} />
          <span className="hidden xl:inline">日志</span>
        </button>

        {/* Quota Overview Button */}
        <button
          type="button"
          onClick={() => setQuotaModalOpen(true)}
          className={`hmux-btn hmux-btn-md hidden lg:flex ${
            bar.quotaModalOpen
              ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
              : "hmux-btn-secondary"
          }`}
          title="查看全局 Agent 额度总览 (Alt+Q)"
          aria-label="额度总览"
        >
          <IconGauge size={14} />
          <span className="hidden xl:inline">额度</span>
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
          className={`hmux-btn hmux-btn-md hidden lg:flex ${
            bar.agentsModalOpen
              ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
              : "hmux-btn-secondary"
          }`}
          title="管理与新增 ACP Agents 配置 (Alt+G)"
          aria-label="Agents 配置"
        >
          <IconSliders size={14} />
          <span className="hidden xl:inline">Agents</span>
          <span className="rounded bg-[var(--bg-panel)] px-1 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
            {bar.agentCount}
          </span>
        </button>

        {/* Desktop Notifications permission button */}
        {notifPerm === "default" && (
          <button
            type="button"
            onClick={() => void handleRequestNotif()}
            className="hmux-btn hmux-btn-icon hmux-btn-secondary hidden lg:flex"
            title="开启浏览器桌面审批通知"
            aria-label="开启浏览器桌面审批通知"
          >
            <IconBell size={14} />
          </button>
        )}

        {/* Dual-Theme Segmented Switcher (Light / Dark / System) */}
        <div
          className="hidden items-center rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-0.5 md:flex"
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
            aria-label="明亮主题"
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
            aria-label="暗黑主题"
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
            aria-label="跟随系统外观"
          >
            <IconMonitor size={14} />
          </button>
        </div>

        {/* Historical Sessions CTA */}
        <button
          type="button"
          onClick={() => setNewModalOpen(true, "primary", null, "history")}
          className="hmux-btn hmux-btn-md hmux-btn-secondary hidden xl:flex"
          title="浏览并恢复 ACP 历史会话 (Alt+H)"
        >
          <IconHistory size={14} className="text-indigo-500" />
          <span>历史会话</span>
        </button>

        {/* Keyboard Shortcuts Help */}
        <button
          type="button"
          onClick={() => setShortcutsHelpOpen(true)}
          className="hmux-btn hmux-btn-icon hmux-btn-secondary hidden xl:flex"
          title="键盘快捷键 (?)"
          aria-label="键盘快捷键"
        >
          <IconKeyboard size={15} />
        </button>

        {/* New Session CTA */}
        <button
          type="button"
          onClick={() => setNewModalOpen(true, "primary", null, "new")}
          className="hmux-btn hmux-btn-md hmux-btn-primary"
          title="新建 ACP 会话 (Alt+N)"
          aria-label="新建会话"
        >
          <IconPlus size={14} />
          <span className="hidden sm:inline">新建会话</span>
        </button>

        <OverflowMenu items={overflowItems} className="xl:hidden" />
      </div>
    </header>
  );
};

export const TopWorkspaceBar = React.memo(TopWorkspaceBarInner);
