import React, { useEffect, useMemo, useState } from "react";
import { useHub } from "../store/hubStore";
import {
  IconColumns,
  IconFileCode,
  IconFileDiff,
  IconGauge,
  IconGitBranch,
  IconHistory,
  IconKeyboard,
  IconMoon,
  IconNetwork,
  IconPanelRight,
  IconPlus,
  IconSearch,
  IconShieldAlert,
  IconSliders,
  IconSparkles,
  IconSun,
  IconSwap,
  IconTerminal,
  IconTrash,
} from "./Icons";
import { flattenSelectOptions } from "./SessionConfigBar";
import { normalizeCommandName } from "./SlashCommandMenu";
import { StatusDot } from "./StatusBadge";
import {
  canMutateSessionConfig,
  canSendPrompt,
} from "../utils/inSessionOps";

interface CommandItem {
  id: string;
  category: string;
  title: string;
  subtitle?: string;
  icon: React.ReactNode;
  action: () => void;
}

export const CommandPalette: React.FC = () => {
  const {
    state,
    allPendingPermissions,
    allPendingElicitations,
    setCommandPaletteOpen,
    selectTab,
    openInSplit,
    setSplitMode,
    swapPanes,
    setNewModalOpen,
    setAgentsModalOpen,
    setQuotaModalOpen,
    setSessionCollabModalTabId,
    setApprovalCenterOpen,
    setDrawerOpen,
    setShortcutsHelpOpen,
    setFilePreviewMode,
    setFilePreviewOpen,
    closeAllFilePreviews,
    openTurnChangesPanel,
    setTurnChangesPanelOpen,
    openGitPanel,
    setGitPanelOpen,
    cycleThemeMode,
    setSidebarCollapsed,
    sendPrompt,
    setSessionMode,
    setConfigOption,
    cancelSession,
    clearTimeline,
  } = useHub();

  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);

  useEffect(() => {
    if (state.commandPaletteOpen) {
      setQuery("");
      setSelectedIndex(0);
    }
  }, [state.commandPaletteOpen]);

  const commands = useMemo<CommandItem[]>(() => {
    const list: CommandItem[] = [];

    // 1. Pending permissions & elicitations quick actions
    const pendingTotal = allPendingPermissions.length + allPendingElicitations.length;
    if (pendingTotal > 0) {
      list.push({
        id: "open-approval-center",
        category: "审批",
        title: `打开跨会话全局审批与交互中心 (${pendingTotal} 项待处理)`,
        subtitle: "一键处理所有主会话与子代理的权限审批及 Elicitation 请求",
        icon: <IconShieldAlert size={15} className="text-amber-500" />,
        action: () => setApprovalCenterOpen(true),
      });
    }

    // 2. Active sessions switching & split view
    for (const id of state.sessionOrder) {
      const s = state.sessions[id];
      if (!s) continue;
      const folder = s.cwd.split("/").filter(Boolean).pop() || s.cwd;
      const titleSuffix = s.title ? ` · ${s.title}` : "";
      list.push({
        id: `switch-${s.tab_id}`,
        category: "会话切换",
        title: `切换主屏至: ${s.agent_name} (${folder})${titleSuffix}`,
        subtitle: `${s.depth > 0 ? `子代理 D${s.depth} · ` : ""}${s.cwd}`,
        icon: <StatusDot status={s.status} />,
        action: () => selectTab(s.tab_id, "primary"),
      });

      list.push({
        id: `split-${s.tab_id}`,
        category: "分屏对比",
        title: `在右侧副屏并列打开: ${s.agent_name} (${folder})${titleSuffix}`,
        subtitle: `同屏对比查看 ${s.cwd}`,
        icon: <IconColumns size={14} className="text-indigo-500" />,
        action: () => openInSplit(s.tab_id),
      });
    }

    // 3. Global Workbench Commands
    list.push({
      id: "new-session",
      category: "工作台命令",
      title: "新建 ACP Agent 会话",
      subtitle: "选择本地 Agent 与工作目录启动新会话 (Alt+N)",
      icon: <IconPlus size={15} className="text-indigo-500" />,
      action: () => setNewModalOpen(true, "primary", null, "new"),
    });

    list.push({
      id: "history-sessions",
      category: "工作台命令",
      title: "打开 ACP 历史会话浏览器 (加载 / 恢复历史对话)",
      subtitle: "通过 ACP session/list 查询并用 session/load 或 session/resume 恢复历史会话 (Alt+H)",
      icon: <IconHistory size={15} className="text-indigo-500" />,
      action: () => setNewModalOpen(true, "primary", null, "history"),
    });

    list.push({
      id: "agent-quotas",
      category: "工作台命令",
      title: "查看全局 Agent 额度总览 (Quota)",
      subtitle: "按需查询各 Agent 上游账户剩余额度、重置时间与刷新状态 (Alt+Q)",
      icon: <IconGauge size={15} className="text-indigo-500" />,
      action: () => setQuotaModalOpen(true),
    });

    list.push({
      id: "manage-agents",
      category: "工作台命令",
      title: "打开 Agents 配置菜单 (添加 / 编辑 / Context Window)",
      subtitle: "管理本地 ACP Agent 命令、参数、环境变量与 Context Window (Alt+G)",
      icon: <IconSliders size={15} className="text-indigo-500" />,
      action: () => setAgentsModalOpen(true),
    });

    list.push({
      id: "shortcuts-help",
      category: "工作台命令",
      title: "查看键盘快捷键",
      subtitle: "列出全局、工作台与输入框的全部快捷键 (?)",
      icon: <IconKeyboard size={15} className="text-indigo-500" />,
      action: () => setShortcutsHelpOpen(true),
    });

    list.push({
      id: "toggle-turn-changes",
      category: "工作台命令",
      title: state.turnChangesPanelOpen ? "关闭每轮文件变更面板" : "打开每轮文件变更面板",
      subtitle: "按对话轮次或会话累计查看修改的文件内容与 Diff (Alt+D)",
      icon: <IconFileDiff size={15} className="text-indigo-500" />,
      action: () => {
        if (state.turnChangesPanelOpen) {
          setTurnChangesPanelOpen(false);
        } else if (state.activeTabId) {
          openTurnChangesPanel(state.activeTabId);
        }
      },
    });

    list.push({
      id: "toggle-git-panel",
      category: "工作台命令",
      title: state.gitPanelOpen ? "关闭 Git 状态面板" : "打开 Git 状态与提交历史面板",
      subtitle: "查看当前会话仓库的分支、工作区状态、Diff 与近期提交 (Alt+I)",
      icon: <IconGitBranch size={15} className="text-emerald-500" />,
      action: () => {
        if (state.gitPanelOpen) {
          setGitPanelOpen(false);
        } else if (state.activeTabId) {
          openGitPanel(state.activeTabId);
        }
      },
    });

    list.push({
      id: "toggle-split",
      category: "工作台命令",
      title: state.splitMode ? "关闭双屏并列视图" : "开启左右双屏并列视图",
      subtitle: "将主会话与子代理左右并排对比 (Alt+S)",
      icon: <IconColumns size={15} />,
      action: () => setSplitMode(!state.splitMode),
    });

    if (state.splitMode && state.secondaryTabId) {
      list.push({
        id: "swap-panes",
        category: "工作台命令",
        title: "交换主屏与副屏会话",
        subtitle: "左右互换当前展示的两个会话",
        icon: <IconSwap size={15} />,
        action: () => swapPanes(),
      });
    }

    list.push({
      id: "toggle-file-preview-mode",
      category: "工作台命令",
      title: `切换文件预览方式 (当前: ${state.filePreviewMode === "split" ? "工作台分屏" : "居中弹窗"})`,
      subtitle: "选择点击工具或 Markdown 文件链接时在右侧分屏停靠，或以弹窗打开",
      icon: <IconPanelRight size={15} className="text-indigo-500" />,
      action: () =>
        setFilePreviewMode(state.filePreviewMode === "split" ? "modal" : "split"),
    });

    if (state.filePreviewTabs.length > 0) {
      list.push({
        id: "toggle-file-preview-open",
        category: "工作台命令",
        title: state.filePreviewOpen
          ? "收起文件预览面板"
          : `重新打开文件预览 (${state.filePreviewTabs.length} 个标签)`,
        subtitle: "保留已打开的文件预览标签页并快速切换显隐",
        icon: <IconFileCode size={15} className="text-indigo-500" />,
        action: () => setFilePreviewOpen(!state.filePreviewOpen),
      });
      list.push({
        id: "close-all-file-previews",
        category: "工作台命令",
        title: "关闭全部文件预览标签页",
        subtitle: `清空当前打开的 ${state.filePreviewTabs.length} 个文件预览`,
        icon: <IconTrash size={15} className="text-amber-500" />,
        action: () => closeAllFilePreviews(),
      });
    }

    list.push({
      id: "toggle-theme",
      category: "工作台命令",
      title: `切换 明亮 / 暗黑 主题 (当前: ${state.resolvedTheme === "dark" ? "暗黑 Dark" : "明亮 Light"})`,
      subtitle: "一键切换自适应工作台配色 (Alt+T)",
      icon:
        state.resolvedTheme === "dark" ? (
          <IconSun size={15} className="text-amber-400" />
        ) : (
          <IconMoon size={15} className="text-indigo-500" />
        ),
      action: () => cycleThemeMode(),
    });

    list.push({
      id: "toggle-drawer",
      category: "工作台命令",
      title: state.drawerOpen ? "收起底部 ACP 调试日志抽屉" : "展开底部 ACP 调试日志抽屉",
      subtitle: "查看实时 ACP JSON 事件流与 Stderr 输出 (Alt+L)",
      icon: <IconTerminal size={15} />,
      action: () => setDrawerOpen(!state.drawerOpen),
    });

    list.push({
      id: "toggle-sidebar",
      category: "工作台命令",
      title: state.sidebarCollapsed ? "展开左侧会话树栏" : "收起左侧会话树栏",
      subtitle: "释放更多水平空间给双屏并列视图 (Alt+B)",
      icon: <IconNetwork size={15} />,
      action: () => setSidebarCollapsed(!state.sidebarCollapsed),
    });

    if (state.activeTabId && state.sessions[state.activeTabId]) {
      const active = state.sessions[state.activeTabId];

      // Expose ACP Mode switches (supported both when idle and mid-turn)
      if (canMutateSessionConfig(active.status)) {
        const nativeModes = active.session_modes?.available_modes ?? [];
        if (nativeModes.length > 0) {
          const currentModeId = active.session_modes?.current_mode_id;
          for (const m of nativeModes) {
            const isCurrent = m.id === currentModeId;
            list.push({
              id: `acp-mode-${active.tab_id}-${m.id}`,
              category: "ACP 会话模式",
              title: `/mode ${m.id} · ${m.name}${isCurrent ? " (当前)" : ""}`,
              subtitle:
                m.description ||
                `通过 ACP session/set_mode 将 ${active.agent_name} 切换至 ${m.name} 模式`,
              icon: <IconSliders size={15} className="text-amber-500" />,
              action: () => {
                if (!isCurrent) {
                  void setSessionMode(active.tab_id, m.id);
                }
              },
            });
          }
        } else {
          const modeOpt = active.config_options?.find(
            (o): o is Extract<typeof o, { type: "select" }> =>
              o.type === "select" && (o.category === "mode" || o.id === "mode")
          );
          if (modeOpt) {
            for (const c of flattenSelectOptions(modeOpt.options)) {
              const isCurrent = c.value === modeOpt.currentValue;
              list.push({
                id: `acp-mode-${active.tab_id}-${c.value}`,
                category: "ACP 会话模式",
                title: `/mode ${c.value} · ${c.name}${isCurrent ? " (当前)" : ""}`,
                subtitle:
                  c.description ||
                  `通过 ACP session/set_config_option 将 ${active.agent_name} 切换至 ${c.name} 模式`,
                icon: <IconSliders size={15} className="text-amber-500" />,
                action: () => {
                  if (!isCurrent) {
                    void setConfigOption(active.tab_id, modeOpt.id, c.value);
                  }
                },
              });
            }
          }
        }
      }

      // Expose ACP slash commands of the active session in Command Palette
      const promptAllowed = canSendPrompt(active.status);
      for (const cmd of active.available_commands ?? []) {
        const clean = normalizeCommandName(cmd.name);
        if (!clean) continue;
        const baseDesc = cmd.description || `向 ${active.agent_name} 发送 /${clean}`;
        list.push({
          id: `acp-cmd-${active.tab_id}-${clean}`,
          category: `${active.agent_name} /命令`,
          title: `/${clean}${cmd.input?.hint ? ` ${cmd.input.hint}` : ""}`,
          subtitle: promptAllowed ? baseDesc : `${baseDesc}（等待当前轮次完成后可发送）`,
          icon: <IconSparkles size={15} className="text-indigo-500" />,
          action: () => {
            if (promptAllowed) {
              void sendPrompt(active.tab_id, `/${clean}`);
            }
          },
        });
      }

      if (active.depth === 0) {
        list.push({
          id: "edit-active-collab",
          category: "会话控制",
          title: `/collab edit · 编辑当前会话 Sub-Agent 协作配置 (${active.agent_name})`,
          subtitle: "调整允许委派的 Sub-Agent 白名单、权限上限、并发/深度及模型策略",
          icon: <IconNetwork size={15} className="text-indigo-500" />,
          action: () => setSessionCollabModalTabId(active.tab_id),
        });
      }

      list.push({
        id: "clear-active-timeline",
        category: "会话控制",
        title: `/clear · 清空当前会话本地消息视图 (${active.agent_name})`,
        subtitle: "仅清理前端时间线消息展示，不关闭后台 ACP 进程",
        icon: <IconTrash size={15} className="text-amber-500" />,
        action: () => clearTimeline(active.tab_id),
      });

      if (
        active.status === "running" ||
        active.status === "waiting_permission" ||
        active.status === "waiting_elicitation"
      ) {
        list.push({
          id: "cancel-active",
          category: "会话控制",
          title: `/stop · 停止当前会话 (${active.agent_name})`,
          subtitle: "发送 session/cancel 并级联取消所有活跃子代理",
          icon: <IconShieldAlert size={15} className="text-rose-500" />,
          action: () => void cancelSession(active.tab_id),
        });
      }
    }

    return list;
  }, [
    allPendingPermissions.length,
    allPendingElicitations.length,
    state.sessionOrder,
    state.sessions,
    state.splitMode,
    state.secondaryTabId,
    state.resolvedTheme,
    state.drawerOpen,
    state.sidebarCollapsed,
    state.activeTabId,
    setApprovalCenterOpen,
    selectTab,
    openInSplit,
    setNewModalOpen,
    setAgentsModalOpen,
    setQuotaModalOpen,
    setSessionCollabModalTabId,
    setSplitMode,
    swapPanes,
    cycleThemeMode,
    setDrawerOpen,
    setSidebarCollapsed,
    sendPrompt,
    setSessionMode,
    setConfigOption,
    cancelSession,
    clearTimeline,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands;
    return commands.filter(
      (c) =>
        c.title.toLowerCase().includes(q) ||
        c.category.toLowerCase().includes(q) ||
        (c.subtitle && c.subtitle.toLowerCase().includes(q))
    );
  }, [commands, query]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  if (!state.commandPaletteOpen) return null;

  const executeItem = (item: CommandItem | undefined) => {
    if (!item) return;
    setCommandPaletteOpen(false);
    item.action();
  };

  return (
    <div
      onClick={() => setCommandPaletteOpen(false)}
      className="fixed inset-0 z-50 flex items-start justify-center bg-[var(--bg-backdrop)] p-3 pt-[max(0.75rem,var(--safe-top))] backdrop-blur-xs max-sm:backdrop-blur-none sm:p-4 sm:pt-20"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          const isCtrlOnly = e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
          if (e.key === "ArrowDown" || (isCtrlOnly && e.key.toLowerCase() === "n")) {
            e.preventDefault();
            setSelectedIndex((i) => (filtered.length > 0 ? (i + 1) % filtered.length : 0));
          } else if (
            e.key === "ArrowUp" ||
            (isCtrlOnly && e.key.toLowerCase() === "p")
          ) {
            e.preventDefault();
            setSelectedIndex((i) =>
              filtered.length > 0 ? (i - 1 + filtered.length) % filtered.length : 0
            );
          } else if (e.key === "Enter") {
            e.preventDefault();
            executeItem(filtered[selectedIndex]);
          } else if (
            e.key === "Escape" ||
            (isCtrlOnly && e.key.toLowerCase() === "g")
          ) {
            e.preventDefault();
            setCommandPaletteOpen(false);
          }
        }}
        className="hmux-float flex max-h-[calc(100dvh-1.5rem)] w-full max-w-xl flex-col overflow-hidden rounded-2xl border"
      >
        <div className="flex shrink-0 items-center border-b border-[var(--border-subtle)] px-3.5 py-2.5">
          <IconSearch size={16} className="mr-2.5 shrink-0 text-[var(--text-muted)]" />
          <input
            type="text"
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="输入命令、Agent 名称或工作目录快速跳转..."
            className="min-w-0 flex-1 bg-transparent text-sm text-[var(--text-primary)] placeholder-[var(--text-muted)] focus:outline-none"
          />
          <kbd className="hmux-kbd ml-2 shrink-0">ESC</kbd>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto p-2">
          {filtered.length === 0 ? (
            <div className="py-8 text-center text-xs text-[var(--text-muted)]">
              未找到匹配的命令或会话
            </div>
          ) : (
            filtered.map((item, idx) => {
              const active = idx === selectedIndex;
              return (
                <button
                  key={item.id}
                  type="button"
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={() => executeItem(item)}
                  className={`flex w-full items-center justify-between gap-3 rounded-xl px-3 py-2 text-left text-xs transition-colors ${
                    active
                      ? "bg-indigo-600 text-white"
                      : "text-[var(--text-primary)] hover:bg-[var(--bg-surface)]"
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span className="shrink-0">{item.icon}</span>
                    <div className="min-w-0">
                      <div className="truncate font-medium">{item.title}</div>
                      {item.subtitle && (
                        <div
                          className={`truncate text-[11px] ${
                            active ? "text-indigo-100" : "text-[var(--text-muted)]"
                          }`}
                        >
                          {item.subtitle}
                        </div>
                      )}
                    </div>
                  </div>
                  <span
                    className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium ${
                      active
                        ? "bg-indigo-500 text-white"
                        : "bg-[var(--bg-surface)] text-[var(--text-muted)]"
                    }`}
                  >
                    {item.category}
                  </span>
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
};
