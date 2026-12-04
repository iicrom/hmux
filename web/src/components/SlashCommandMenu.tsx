import React, { useEffect, useRef } from "react";
import type { AvailableCommand, SessionSnapshot } from "../types/protocol";
import {
  IconBrain,
  IconColumns,
  IconCpu,
  IconHistory,
  IconPlus,
  IconSlashCommand,
  IconSliders,
  IconSparkles,
  IconStop,
  IconTerminal,
  IconTrash,
  IconX,
} from "./Icons";
import {
  findEffortOption,
  findModelOption,
  flattenSelectOptions,
} from "./SessionConfigBar";

export interface SlashMenuEntry {
  id: string;
  /** Command trigger name without leading slash, e.g. "review" or "clear" */
  name: string;
  /** Optional argument value when selecting a sub-option like "/model claude-sonnet-4" */
  argValue?: string;
  /** Full text inserted or executed, e.g. "/review" or "/model model-beta" */
  commandText: string;
  description: string;
  hint?: string | null;
  source: "acp" | "config" | "builtin";
  badge: string;
  /**
   * How choosing this item from the popup behaves:
   * - "send_prompt": sends `commandText` immediately as a prompt to the ACP agent
   * - "fill_input": fills `commandText + " "` into the composer textarea so user can type arguments
   * - "local_action": executes a local workbench or config action immediately
   */
  mode: "send_prompt" | "fill_input" | "local_action";
}

export interface ParsedSlashQuery {
  raw: string;
  cmdQuery: string;
  argQuery: string;
  hasSpaceAfterCmd: boolean;
}

/**
 * Parse the composer input if it starts with `/` on a single line.
 * Returns null if the input does not begin with `/`.
 */
export function parseSlashQuery(input: string): ParsedSlashQuery | null {
  const trimmedLeft = input.replace(/^\s+/, "");
  if (!trimmedLeft.startsWith("/")) return null;
  // Only show slash autocomplete while editing the first line
  if (trimmedLeft.includes("\n")) return null;

  const afterSlash = trimmedLeft.slice(1);
  const firstSpaceIdx = afterSlash.search(/\s/);
  if (firstSpaceIdx === -1) {
    return {
      raw: trimmedLeft,
      cmdQuery: afterSlash.toLowerCase(),
      argQuery: "",
      hasSpaceAfterCmd: false,
    };
  }
  return {
    raw: trimmedLeft,
    cmdQuery: afterSlash.slice(0, firstSpaceIdx).toLowerCase(),
    argQuery: afterSlash.slice(firstSpaceIdx + 1).trim().toLowerCase(),
    hasSpaceAfterCmd: true,
  };
}

export function normalizeCommandName(raw: string): string {
  return raw.trim().replace(/^\/+/, "");
}

export function buildSlashEntries(
  session: SessionSnapshot,
  parsed: ParsedSlashQuery | null
): SlashMenuEntry[] {
  const acpCommands: AvailableCommand[] = session.available_commands ?? [];
  const acpNameSet = new Set(
    acpCommands.map((c) => normalizeCommandName(c.name).toLowerCase())
  );

  const entries: SlashMenuEntry[] = [];

  // 1. Agent-advertised ACP slash commands (`available_commands_update`)
  for (const cmd of acpCommands) {
    const cleanName = normalizeCommandName(cmd.name);
    if (!cleanName) continue;
    const hint = cmd.input?.hint ?? null;
    const requiresInput = Boolean(cmd.input);
    entries.push({
      id: `acp:${cleanName}`,
      name: cleanName,
      commandText: `/${cleanName}`,
      description: cmd.description || `执行 ${session.agent_name} 命令 /${cleanName}`,
      hint,
      source: "acp",
      badge: `${session.agent_name} ACP`,
      mode: requiresInput ? "fill_input" : "send_prompt",
    });
  }

  // 2. Dynamic `/model` and `/effort` shortcuts backed by ACP `config_options`
  const modelOpt = findModelOption(session.config_options);
  if (modelOpt && !acpNameSet.has("model")) {
    const choices = flattenSelectOptions(modelOpt.options);
    const isTypingModelArgs =
      parsed && parsed.cmdQuery === "model" && parsed.hasSpaceAfterCmd;

    if (isTypingModelArgs) {
      for (const c of choices) {
        const isCurrent = c.value === modelOpt.currentValue;
        entries.push({
          id: `cfg:model:${c.value}`,
          name: "model",
          argValue: c.value,
          commandText: `/model ${c.value}`,
          description: `${c.name}${isCurrent ? " (当前使用中)" : ""}${
            c.description ? ` — ${c.description}` : ""
          }`,
          source: "config",
          badge: isCurrent ? "当前模型" : "切换模型",
          mode: "local_action",
        });
      }
    } else {
      const currentName =
        choices.find((c) => c.value === modelOpt.currentValue)?.name ??
        modelOpt.currentValue;
      entries.push({
        id: "cfg:model",
        name: "model",
        commandText: "/model",
        description: `切换当前会话模型 (当前: ${currentName}，共 ${choices.length} 个可选)`,
        hint: "<model-id>",
        source: "config",
        badge: "模型配置",
        mode: "fill_input",
      });
    }
  }

  const effortOpt = findEffortOption(session.config_options);
  if (effortOpt && !acpNameSet.has("effort")) {
    const choices = flattenSelectOptions(effortOpt.options);
    const isTypingEffortArgs =
      parsed && parsed.cmdQuery === "effort" && parsed.hasSpaceAfterCmd;

    if (isTypingEffortArgs) {
      for (const c of choices) {
        const isCurrent = c.value === effortOpt.currentValue;
        entries.push({
          id: `cfg:effort:${c.value}`,
          name: "effort",
          argValue: c.value,
          commandText: `/effort ${c.value}`,
          description: `推理强度: ${c.name}${isCurrent ? " (当前使用中)" : ""}${
            c.description ? ` — ${c.description}` : ""
          }`,
          source: "config",
          badge: isCurrent ? "当前档位" : "切换 Effort",
          mode: "local_action",
        });
      }
    } else {
      const currentName =
        choices.find((c) => c.value === effortOpt.currentValue)?.name ??
        effortOpt.currentValue;
      entries.push({
        id: "cfg:effort",
        name: "effort",
        commandText: "/effort",
        description: `切换思考推理强度 Effort (当前: ${currentName})`,
        hint: choices.map((c) => c.value).join(" | "),
        source: "config",
        badge: "推理档位",
        mode: "fill_input",
      });
    }
  }

  const nativeModes = session.session_modes?.available_modes ?? [];
  const modeOpt =
    nativeModes.length === 0
      ? session.config_options?.find(
          (o): o is Extract<typeof o, { type: "select" }> =>
            o.type === "select" && (o.category === "mode" || o.id === "mode")
        )
      : undefined;
  if ((nativeModes.length > 0 || modeOpt) && !acpNameSet.has("mode")) {
    const modeChoices =
      nativeModes.length > 0
        ? nativeModes.map((m) => ({ value: m.id, name: m.name, description: m.description }))
        : flattenSelectOptions(modeOpt!.options);
    const currentModeId =
      nativeModes.length > 0
        ? session.session_modes!.current_mode_id
        : modeOpt!.currentValue;
    const isTypingModeArgs =
      parsed && parsed.cmdQuery === "mode" && parsed.hasSpaceAfterCmd;

    if (isTypingModeArgs) {
      for (const c of modeChoices) {
        const isCurrent = c.value === currentModeId;
        entries.push({
          id: `cfg:mode:${c.value}`,
          name: "mode",
          argValue: c.value,
          commandText: `/mode ${c.value}`,
          description: `${c.name}${isCurrent ? " (当前模式)" : ""}${
            c.description ? ` — ${c.description}` : ""
          }`,
          source: "config",
          badge: isCurrent ? "当前 Mode" : "切换 Mode",
          mode: "local_action",
        });
      }
    } else {
      const currentName =
        modeChoices.find((c) => c.value === currentModeId)?.name ?? currentModeId;
      entries.push({
        id: "cfg:mode",
        name: "mode",
        commandText: "/mode",
        description: `切换当前会话 ACP Mode (当前: ${currentName}，共 ${modeChoices.length} 个可选)`,
        hint: modeChoices.map((c) => c.value).join(" | "),
        source: "config",
        badge: "会话模式",
        mode: "fill_input",
      });
    }
  }

  // 3. Built-in Hmux workbench slash commands (only if not shadowed by an ACP command of the same name)
  const builtins: Array<Omit<SlashMenuEntry, "id" | "source" | "badge">> = [
    {
      name: "help",
      commandText: "/help",
      description: "在对话流中显示当前会话可用的 Agent /命令 与工作台快捷命令清单",
      mode: "local_action",
    },
    {
      name: "collab",
      commandText: "/collab",
      description: "查看当前会话协作策略（输入 /collab edit 可直接弹窗修改配置）",
      mode: "local_action",
    },
    {
      name: "clear",
      commandText: "/clear",
      description: "清空当前会话面板的本地消息时间线视图 (不销毁后台 ACP 会话)",
      mode: "local_action",
    },
    {
      name: "stop",
      commandText: "/stop",
      description: "停止当前正在执行的轮次 (发送 session/cancel 并级联取消子代理)",
      mode: "local_action",
    },
    {
      name: "new",
      commandText: "/new",
      description: "打开新建 ACP Agent 会话弹窗",
      mode: "local_action",
    },
    {
      name: "history",
      commandText: "/history",
      description: "浏览并加载当前 Agent 的 ACP 历史会话 (session/list & session/load)",
      mode: "local_action",
    },
    {
      name: "split",
      commandText: "/split",
      description: "切换左右双屏并列对比视图",
      mode: "local_action",
    },
    {
      name: "logs",
      commandText: "/logs",
      description: "展开或收起底部 ACP JSON 事件流与 Stderr 调试抽屉",
      mode: "local_action",
    },
    {
      name: "agents",
      commandText: "/agents",
      description: "打开全局 Agents 配置管理弹窗",
      mode: "local_action",
    },
    {
      name: "close",
      commandText: "/close",
      description: "关闭当前会话并销毁对应的 ACP 进程树",
      mode: "local_action",
    },
  ];

  for (const b of builtins) {
    if (acpNameSet.has(b.name.toLowerCase())) continue;
    entries.push({
      ...b,
      id: `builtin:${b.name}`,
      source: "builtin",
      badge: "工作台",
    });
  }

  if (!parsed) return entries;

  // Filter based on parsed query
  const { cmdQuery, argQuery, hasSpaceAfterCmd } = parsed;
  if (!cmdQuery && !hasSpaceAfterCmd) {
    return entries;
  }

  return entries.filter((item) => {
    const itemName = item.name.toLowerCase();
    if (hasSpaceAfterCmd) {
      // User already typed `/cmd `: match commands whose name equals cmdQuery
      if (itemName !== cmdQuery) return false;
      if (!argQuery) return true;
      if (item.argValue) {
        return (
          item.argValue.toLowerCase().includes(argQuery) ||
          item.description.toLowerCase().includes(argQuery)
        );
      }
      return true;
    }
    return (
      itemName.includes(cmdQuery) ||
      item.description.toLowerCase().includes(cmdQuery)
    );
  });
}

function renderEntryIcon(entry: SlashMenuEntry) {
  if (entry.source === "acp") {
    return <IconSparkles size={13} className="text-indigo-500" />;
  }
  if (entry.name === "model") {
    return <IconCpu size={13} className="text-indigo-500" />;
  }
  if (entry.name === "effort") {
    return <IconBrain size={13} className="text-indigo-500" />;
  }
  switch (entry.name) {
    case "clear":
      return <IconTrash size={13} className="text-amber-500" />;
    case "stop":
      return <IconStop size={12} className="text-amber-500" />;
    case "new":
      return <IconPlus size={13} className="text-indigo-500" />;
    case "history":
      return <IconHistory size={13} className="text-indigo-500" />;
    case "split":
      return <IconColumns size={13} className="text-indigo-500" />;
    case "logs":
      return <IconTerminal size={13} className="text-sky-500" />;
    case "agents":
      return <IconSliders size={13} className="text-indigo-500" />;
    case "close":
      return <IconX size={13} className="text-rose-500" />;
    default:
      return <IconTerminal size={13} className="text-indigo-500" />;
  }
}

export const SlashCommandMenu: React.FC<{
  entries: SlashMenuEntry[];
  selectedIndex: number;
  session: SessionSnapshot;
  onHighlight: (index: number) => void;
  onSelect: (entry: SlashMenuEntry) => void;
  onClose: () => void;
}> = ({
  entries,
  selectedIndex,
  session,
  onHighlight,
  onSelect,
  onClose,
}) => {
  const listRef = useRef<HTMLDivElement | null>(null);
  const acpCount = (session.available_commands ?? []).length;

  useEffect(() => {
    const container = listRef.current;
    if (!container) return;
    const activeEl = container.querySelector<HTMLElement>(
      `[data-slash-idx="${selectedIndex}"]`
    );
    if (!activeEl) return;
    const elTop = activeEl.offsetTop;
    const elBottom = elTop + activeEl.offsetHeight;
    if (elTop < container.scrollTop) {
      container.scrollTop = elTop;
    } else if (elBottom > container.scrollTop + container.clientHeight) {
      container.scrollTop = elBottom - container.clientHeight;
    }
  }, [selectedIndex]);

  if (entries.length === 0) return null;

  return (
    <div
      onMouseDown={(e) => {
        // Prevent textarea blur when clicking inside menu
        e.preventDefault();
      }}
      className="hmux-float absolute right-0 bottom-full left-0 z-[var(--z-popover)] mb-2 flex max-h-[min(22rem,calc(100dvh-10rem))] flex-col overflow-hidden rounded-xl border shadow-lg"
    >
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-x-2 gap-y-1 border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] px-3 py-1.5 text-[11px]">
        <div className="flex items-center gap-2 font-semibold text-[var(--text-secondary)]">
          <span className="inline-flex h-5 w-5 items-center justify-center rounded-md border border-indigo-500/30 bg-indigo-500/15 text-indigo-500 shadow-2xs">
            <IconSlashCommand size={12} />
          </span>
          <span>斜杠命令菜单</span>
          {acpCount > 0 && (
            <span className="rounded bg-indigo-500/15 px-1.5 py-0.2 text-[10px] font-medium text-indigo-600 dark:text-indigo-300">
              {acpCount} 项 Agent 原生命令
            </span>
          )}
        </div>
        <div className="flex items-center gap-2 text-[10px] text-[var(--text-muted)]">
          <span className="hidden sm:inline">↑↓ 选择</span>
          <span className="hidden sm:inline">Tab 补全</span>
          <span className="hidden sm:inline">Enter 执行</span>
          <button
            type="button"
            onClick={onClose}
            className="ml-1 rounded px-1 hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
          >
            Esc
          </button>
        </div>
      </div>

      <div
        ref={listRef}
        className="min-h-0 flex-1 space-y-0.5 overflow-y-auto p-1.5"
      >
        {entries.map((entry, idx) => {
          const active = idx === selectedIndex;
          return (
            <button
              key={entry.id}
              type="button"
              data-slash-idx={idx}
              onMouseEnter={() => onHighlight(idx)}
              onClick={() => onSelect(entry)}
              className={`flex min-h-9 w-full items-center justify-between gap-3 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors ${
                active
                  ? "bg-indigo-600 text-white"
                  : "text-[var(--text-primary)] hover:bg-[var(--bg-surface-hover)]"
              }`}
            >
              <div className="flex min-w-0 flex-1 items-center gap-2.5">
                <span className="shrink-0">{renderEntryIcon(entry)}</span>
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="font-mono font-semibold">
                      {entry.commandText}
                    </span>
                    {entry.hint && (
                      <span
                        title={entry.hint}
                        className={`max-w-[16rem] truncate font-mono text-[11px] sm:max-w-[24rem] ${
                          active
                            ? "text-indigo-200"
                            : "text-[var(--text-muted)]"
                        }`}
                      >
                        {entry.hint}
                      </span>
                    )}
                  </div>
                  <div
                    className={`truncate text-[11px] ${
                      active ? "text-indigo-100" : "text-[var(--text-muted)]"
                    }`}
                  >
                    {entry.description}
                  </div>
                </div>
              </div>

              <span
                className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium ${
                  active
                    ? "bg-indigo-500 text-white"
                    : entry.source === "acp"
                      ? "bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                      : entry.source === "config"
                        ? "bg-sky-500/15 text-sky-600 dark:text-sky-300"
                        : "bg-[var(--bg-surface)] text-[var(--text-muted)]"
                }`}
              >
                {entry.badge}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
};
