import React, { useEffect, useRef } from "react";
import type {
  AvailableCommand,
  SessionConfigOption,
  SessionModesSnapshot,
  SessionSnapshot,
} from "../types/protocol";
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
import {
  isSessionBusy,
  isSlashEntryEnabledForStatus,
} from "../utils/inSessionOps";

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

const BUILTIN_SLASH_SPECS: ReadonlyArray<
  Omit<SlashMenuEntry, "id" | "source" | "badge">
> = [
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
    name: "changes",
    commandText: "/changes",
    description: "打开或关闭每轮对话修改的文件变更面板 (Alt+D)",
    mode: "local_action",
  },
  {
    name: "git",
    commandText: "/git",
    description: "打开或关闭当前仓库 Git 状态与近期提交面板 (Alt+I)",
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

interface IndexedSlashEntry {
  entry: SlashMenuEntry;
  nameLower: string;
  descLower: string;
  argLower: string;
}

export interface SlashCatalog {
  baseEntries: SlashMenuEntry[];
  indexedBase: IndexedSlashEntry[];
  indexedSubByCommand: Record<string, IndexedSlashEntry[]>;
  subEntriesByCommand: Record<string, SlashMenuEntry[]>;
}

function indexEntry(entry: SlashMenuEntry): IndexedSlashEntry {
  return {
    entry,
    nameLower: entry.name.toLowerCase(),
    descLower: entry.description.toLowerCase(),
    argLower: entry.argValue ? entry.argValue.toLowerCase() : "",
  };
}

/**
 * Build the static/session-level slash command catalog once per session metadata
 * change (`available_commands`, `config_options`, `session_modes`) so typing
 * inside `/...` only runs lightweight string filtering without rebuilding entries.
 */
export function buildSlashCatalog(
  agentName: string,
  availableCommands?: AvailableCommand[],
  configOptions?: SessionConfigOption[],
  sessionModes?: SessionModesSnapshot | null
): SlashCatalog {
  const acpCommands: AvailableCommand[] = availableCommands ?? [];
  const acpNameSet = new Set(
    acpCommands.map((c) => normalizeCommandName(c.name).toLowerCase())
  );

  const baseEntries: SlashMenuEntry[] = [];
  const subEntriesByCommand: Record<string, SlashMenuEntry[]> = {};

  // 1. Agent-advertised ACP slash commands (`available_commands_update`)
  for (const cmd of acpCommands) {
    const cleanName = normalizeCommandName(cmd.name);
    if (!cleanName) continue;
    const hint = cmd.input?.hint ?? null;
    const requiresInput = Boolean(cmd.input);
    baseEntries.push({
      id: `acp:${cleanName}`,
      name: cleanName,
      commandText: `/${cleanName}`,
      description: cmd.description || `执行 ${agentName} 命令 /${cleanName}`,
      hint,
      source: "acp",
      badge: `${agentName} ACP`,
      mode: requiresInput ? "fill_input" : "send_prompt",
    });
  }

  // 2. Dynamic `/model`, `/effort`, `/mode` shortcuts backed by ACP config/modes
  const modelOpt = findModelOption(configOptions);
  if (modelOpt && !acpNameSet.has("model")) {
    const choices = flattenSelectOptions(modelOpt.options);
    const currentName =
      choices.find((c) => c.value === modelOpt.currentValue)?.name ??
      modelOpt.currentValue;
    baseEntries.push({
      id: "cfg:model",
      name: "model",
      commandText: "/model",
      description: `切换当前会话模型 (当前: ${currentName}，共 ${choices.length} 个可选)`,
      hint: "<model-id>",
      source: "config",
      badge: "模型配置",
      mode: "fill_input",
    });
    subEntriesByCommand.model = choices.map((c) => {
      const isCurrent = c.value === modelOpt.currentValue;
      return {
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
      };
    });
  }

  const effortOpt = findEffortOption(configOptions);
  if (effortOpt && !acpNameSet.has("effort")) {
    const choices = flattenSelectOptions(effortOpt.options);
    const currentName =
      choices.find((c) => c.value === effortOpt.currentValue)?.name ??
      effortOpt.currentValue;
    baseEntries.push({
      id: "cfg:effort",
      name: "effort",
      commandText: "/effort",
      description: `切换思考推理强度 Effort (当前: ${currentName})`,
      hint: choices.map((c) => c.value).join(" | "),
      source: "config",
      badge: "推理档位",
      mode: "fill_input",
    });
    subEntriesByCommand.effort = choices.map((c) => {
      const isCurrent = c.value === effortOpt.currentValue;
      return {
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
      };
    });
  }

  const nativeModes = sessionModes?.available_modes ?? [];
  const modeOpt =
    nativeModes.length === 0
      ? configOptions?.find(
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
      nativeModes.length > 0 ? sessionModes!.current_mode_id : modeOpt!.currentValue;
    const currentName =
      modeChoices.find((c) => c.value === currentModeId)?.name ?? currentModeId;

    baseEntries.push({
      id: "cfg:mode",
      name: "mode",
      commandText: "/mode",
      description: `切换当前会话 ACP Mode (当前: ${currentName}，共 ${modeChoices.length} 个可选)`,
      hint: modeChoices.map((c) => c.value).join(" | "),
      source: "config",
      badge: "会话模式",
      mode: "fill_input",
    });
    subEntriesByCommand.mode = modeChoices.map((c) => {
      const isCurrent = c.value === currentModeId;
      return {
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
      };
    });
  }

  // 3. Built-in Hmux workbench slash commands (only if not shadowed by an ACP command)
  for (const b of BUILTIN_SLASH_SPECS) {
    if (acpNameSet.has(b.name.toLowerCase())) continue;
    baseEntries.push({
      ...b,
      id: `builtin:${b.name}`,
      source: "builtin",
      badge: "工作台",
    });
  }

  const indexedBase = baseEntries.map(indexEntry);
  const indexedSubByCommand: Record<string, IndexedSlashEntry[]> = {};
  for (const [key, list] of Object.entries(subEntriesByCommand)) {
    indexedSubByCommand[key] = list.map(indexEntry);
  }

  return {
    baseEntries,
    indexedBase,
    indexedSubByCommand,
    subEntriesByCommand,
  };
}

export function filterSlashCatalog(
  catalog: SlashCatalog,
  parsed: ParsedSlashQuery | null
): SlashMenuEntry[] {
  if (!parsed) return catalog.baseEntries;

  const { cmdQuery, argQuery, hasSpaceAfterCmd } = parsed;
  if (!cmdQuery && !hasSpaceAfterCmd) {
    return catalog.baseEntries;
  }

  if (hasSpaceAfterCmd) {
    const subEntries = catalog.subEntriesByCommand[cmdQuery];
    if (subEntries) {
      if (!argQuery) return subEntries;
      const indexedSub = catalog.indexedSubByCommand[cmdQuery] ?? [];
      const out: SlashMenuEntry[] = [];
      for (const item of indexedSub) {
        if (item.argLower.includes(argQuery) || item.descLower.includes(argQuery)) {
          out.push(item.entry);
        }
      }
      return out;
    }
    const out: SlashMenuEntry[] = [];
    for (const item of catalog.indexedBase) {
      if (item.nameLower === cmdQuery) {
        out.push(item.entry);
      }
    }
    return out;
  }

  const out: SlashMenuEntry[] = [];
  for (const item of catalog.indexedBase) {
    if (item.nameLower.includes(cmdQuery) || item.descLower.includes(cmdQuery)) {
      out.push(item.entry);
    }
  }
  return out;
}

export function buildSlashEntries(
  session: SessionSnapshot,
  parsed: ParsedSlashQuery | null
): SlashMenuEntry[] {
  return filterSlashCatalog(
    buildSlashCatalog(
      session.agent_name,
      session.available_commands,
      session.config_options,
      session.session_modes
    ),
    parsed
  );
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
  if (entry.name === "mode") {
    return <IconSliders size={13} className="text-amber-500" />;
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
  const busy = isSessionBusy(session.status);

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
          {busy ? (
            <span className="rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] font-medium text-amber-700 dark:text-amber-300">
              会话执行中 · 可即时切换模式/配置
            </span>
          ) : (
            acpCount > 0 && (
              <span className="rounded bg-indigo-500/15 px-1.5 py-0.2 text-[10px] font-medium text-indigo-600 dark:text-indigo-300">
                {acpCount} 项 Agent 原生命令
              </span>
            )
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
          const enabled = isSlashEntryEnabledForStatus(entry, session.status);
          return (
            <button
              key={entry.id}
              type="button"
              data-slash-idx={idx}
              aria-disabled={!enabled}
              title={
                !enabled
                  ? entry.source === "acp"
                    ? "Agent 原生 /命令需等待当前轮次完成后发送"
                    : "当前会话状态暂不可执行此命令"
                  : undefined
              }
              onMouseEnter={() => onHighlight(idx)}
              onClick={() => onSelect(entry)}
              className={`flex min-h-9 w-full items-center justify-between gap-3 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors ${
                !enabled
                  ? active
                    ? "bg-[var(--bg-surface-hover)] text-[var(--text-muted)] opacity-70"
                    : "text-[var(--text-muted)] opacity-55 hover:bg-[var(--bg-surface-hover)]"
                  : active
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
                          active && enabled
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
                      active && enabled ? "text-indigo-100" : "text-[var(--text-muted)]"
                    }`}
                  >
                    {entry.description}
                  </div>
                </div>
              </div>

              <span
                className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium ${
                  !enabled
                    ? "bg-[var(--bg-surface)] text-[var(--text-muted)]"
                    : active
                      ? "bg-indigo-500 text-white"
                      : entry.source === "acp"
                        ? "bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                        : entry.source === "config"
                          ? "bg-sky-500/15 text-sky-600 dark:text-sky-300"
                          : "bg-[var(--bg-surface)] text-[var(--text-muted)]"
                }`}
              >
                {!enabled && entry.source === "acp" ? "空闲后发送" : entry.badge}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
};
