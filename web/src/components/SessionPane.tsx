import {
  forwardRef,
  memo,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  shallowEqual,
  useHubActions,
  useHubSelector,
  useHubStore,
} from "../store/hubStore";
import { useArmedAction } from "../hooks/useArmedAction";
import type { PaneTarget, SessionSnapshot, TimelineItem } from "../types/protocol";
import { formatContextSize } from "../utils/agentFormat";
import { ChatStream } from "./ChatStream";
import { ElicitationBar } from "./ElicitationBar";
import {
  IconCheck,
  IconColumns,
  IconCopy,
  IconFileDiff,
  IconFolder,
  IconGauge,
  IconGitBranch,
  IconHistory,
  IconHmuxLogo,
  IconNetwork,
  IconPlus,
  IconSend,
  IconShieldAlert,
  IconSlashCommand,
  IconSliders,
  IconStop,
  IconSwap,
  IconX,
} from "./Icons";
import { PermissionBar } from "./PermissionBar";
import { OverflowMenu } from "./OverflowMenu";
import {
  SessionConfigBar,
  findEffortOption,
  findModelOption,
  findOptionDisplayName,
  flattenSelectOptions,
} from "./SessionConfigBar";
import {
  SlashCommandMenu,
  type SlashMenuEntry,
  buildSlashCatalog,
  filterSlashCatalog,
  normalizeCommandName,
  parseSlashQuery,
} from "./SlashCommandMenu";
import { StatusDot, StatusPill } from "./StatusBadge";
import {
  BUSY_ACP_COMMAND_BLOCKED_MESSAGE,
  BUSY_PROMPT_BLOCKED_MESSAGE,
  canMutateSessionConfig,
  canSendPrompt,
  canUseComposer,
  getConfigMutationDisabledReason,
  isExecutableLocalSlashInput,
  isSessionBusy,
  isSlashEntryEnabledForStatus,
  prioritizeSlashEntriesForStatus,
} from "../utils/inSessionOps";

const EMPTY_TIMELINE: TimelineItem[] = [];
const EMPTY_SESSIONS: SessionSnapshot[] = [];
const EMPTY_PENDING_MAP: Record<string, number> = {};

export interface SessionComposerHandle {
  handleQuickPrompt: (text: string) => void;
}

interface SessionComposerProps {
  session: SessionSnapshot;
  pane: PaneTarget;
}

const SessionComposer = memo(
  forwardRef<SessionComposerHandle, SessionComposerProps>(function SessionComposer(
    { session, pane },
    ref
  ) {
    const {
      sendPrompt,
      setConfigOption,
      setSessionMode,
      cancelSession,
      closeSession,
      clearTimeline,
      appendLocalAssistantMessage,
      setNewModalOpen,
      setSplitMode,
      setDrawerOpen,
      setAgentsModalOpen,
      setSessionCollabModalTabId,
      openTurnChangesPanel,
      setTurnChangesPanelOpen,
      openGitPanel,
      setGitPanelOpen,
    } = useHubActions();
    const store = useHubStore();

    const [input, setInput] = useState("");
    const [sendError, setSendError] = useState<string | null>(null);
    const [slashDismissed, setSlashDismissed] = useState(false);
    const [slashSelectedIndex, setSlashSelectedIndex] = useState(0);
    const textareaRef = useRef<HTMLTextAreaElement | null>(null);
    const heightRafRef = useRef<number | null>(null);

    const parsedSlash = useMemo(() => parseSlashQuery(input), [input]);
    const slashCatalog = useMemo(
      () =>
        buildSlashCatalog(
          session.agent_name,
          session.available_commands,
          session.config_options,
          session.session_modes
        ),
      [
        session.agent_name,
        session.available_commands,
        session.config_options,
        session.session_modes,
      ]
    );
    const slashEntries = useMemo(
      () =>
        parsedSlash
          ? prioritizeSlashEntriesForStatus(
              filterSlashCatalog(slashCatalog, parsedSlash),
              session.status
            )
          : [],
      [slashCatalog, parsedSlash, session.status]
    );
    const slashMenuOpen =
      Boolean(parsedSlash) && !slashDismissed && slashEntries.length > 0;

    useEffect(() => {
      setSlashSelectedIndex(0);
      setSlashDismissed(false);
    }, [input, session.tab_id]);

    useEffect(() => {
      if (
        canSendPrompt(session.status) &&
        (sendError === BUSY_PROMPT_BLOCKED_MESSAGE ||
          sendError === BUSY_ACP_COMMAND_BLOCKED_MESSAGE)
      ) {
        setSendError(null);
      }
    }, [session.status, sendError]);

    // Batch the auto-resize layout read/write into a single animation frame so
    // each keystroke does not force a synchronous reflow.
    useEffect(() => {
      const el = textareaRef.current;
      if (!el) return;
      if (heightRafRef.current !== null) cancelAnimationFrame(heightRafRef.current);
      heightRafRef.current = requestAnimationFrame(() => {
        const node = textareaRef.current;
        if (!node) return;
        node.style.height = "auto";
        node.style.height = `${Math.min(Math.max(node.scrollHeight, 36), 144)}px`;
      });
      return () => {
        if (heightRafRef.current !== null) {
          cancelAnimationFrame(heightRafRef.current);
          heightRafRef.current = null;
        }
      };
    }, [input, session.tab_id]);

    const buildHelpMarkdown = (target: SessionSnapshot): string => {
      const lines: string[] = [];
      lines.push(`### \`/\` 斜杠命令帮助 (${target.agent_name})`);
      const acpCmds = target.available_commands ?? [];
      if (acpCmds.length > 0) {
        lines.push("");
        lines.push(`**${target.agent_name} 原生 ACP 命令 (${acpCmds.length}):**`);
        for (const cmd of acpCmds) {
          const clean = normalizeCommandName(cmd.name);
          const hint = cmd.input?.hint ? ` \`${cmd.input.hint}\`` : "";
          lines.push(`- \`/${clean}\`${hint} — ${cmd.description || "Agent 命令"}`);
        }
      } else {
        lines.push("");
        lines.push(
          `*当前 Agent 暂未通过 ACP \`available_commands_update\` 广播原生命令（您仍可直接输入 \`/命令\` 发送给 ${target.agent_name}）。*`
        );
      }

      lines.push("");
      lines.push("**Hmux 工作台快捷斜杠命令 (支持会话执行中即时调用):**");
      const nativeModes = target.session_modes?.available_modes ?? [];
      const modeOpt =
        nativeModes.length === 0
          ? target.config_options?.find(
              (o): o is Extract<typeof o, { type: "select" }> =>
                o.type === "select" && (o.category === "mode" || o.id === "mode")
            )
          : undefined;
      if (nativeModes.length > 0 || modeOpt) {
        const choices = (
          nativeModes.length > 0
            ? nativeModes.map((m) => m.id)
            : flattenSelectOptions(modeOpt!.options).map((c) => c.value)
        )
          .map((v) => `\`${v}\``)
          .join(", ");
        lines.push(`- \`/mode <id>\` — 切换当前会话 ACP Mode (可选: ${choices})`);
      }
      const modelOpt = findModelOption(target.config_options);
      if (modelOpt) {
        const choices = flattenSelectOptions(modelOpt.options)
          .map((c) => `\`${c.value}\``)
          .join(", ");
        lines.push(`- \`/model <id>\` — 切换当前会话模型 (可选: ${choices})`);
      }
      const effortOpt = findEffortOption(target.config_options);
      if (effortOpt) {
        const choices = flattenSelectOptions(effortOpt.options)
          .map((c) => `\`${c.value}\``)
          .join(", ");
        lines.push(`- \`/effort <level>\` — 切换推理强度档位 (可选: ${choices})`);
      }
      lines.push("- `/clear` — 清空当前会话面板的本地消息时间线");
      lines.push("- `/stop` — 停止当前正在执行的轮次 (`session/cancel`)");
      lines.push("- `/new` — 打开新建 ACP Agent 会话弹窗");
      lines.push(
        "- `/history` — 打开当前 Agent 的 ACP 历史会话浏览器 (`session/list` / `session/load`)"
      );
      lines.push("- `/split` — 切换左右双屏并列对比视图");
      lines.push("- `/changes` — 打开或关闭每轮修改文件变更面板");
      lines.push("- `/git` — 打开或关闭当前目录 Git 状态与提交历史面板");
      lines.push("- `/logs` — 展开或收起底部 ACP 调试日志抽屉");
      lines.push("- `/agents` — 打开全局 Agents 配置管理");
      lines.push("- `/close` — 关闭当前会话并销毁进程树");
      lines.push("- `/help` — 显示本帮助信息");
      return lines.join("\n");
    };

    /**
     * Attempt to execute a built-in workbench or config slash command locally.
     * Returns true if handled locally, or false if the text should be sent to the ACP agent as a prompt.
     */
    const tryExecuteLocalSlashCommand = async (rawText: string): Promise<boolean> => {
      const trimmed = rawText.trim();
      if (!trimmed.startsWith("/")) return false;

      const afterSlash = trimmed.slice(1);
      const spaceIdx = afterSlash.search(/\s/);
      const cmdName = (
        spaceIdx === -1 ? afterSlash : afterSlash.slice(0, spaceIdx)
      ).toLowerCase();
      const argText = spaceIdx === -1 ? "" : afterSlash.slice(spaceIdx + 1).trim();

      // If the ACP agent explicitly advertised a command with this exact name, always forward to the agent!
      const acpRegistered = (session.available_commands ?? []).some(
        (c) => normalizeCommandName(c.name).toLowerCase() === cmdName
      );
      if (acpRegistered) {
        return false;
      }

      switch (cmdName) {
        case "help": {
          setInput("");
          setSendError(null);
          appendLocalAssistantMessage(session.tab_id, buildHelpMarkdown(session));
          return true;
        }
        case "clear": {
          setInput("");
          setSendError(null);
          clearTimeline(session.tab_id);
          return true;
        }
        case "stop":
        case "cancel": {
          setInput("");
          setSendError(null);
          await cancelSession(session.tab_id);
          return true;
        }
        case "new": {
          setInput("");
          setSendError(null);
          setNewModalOpen(true, pane, session.agent_id, "new");
          return true;
        }
        case "history": {
          setInput("");
          setSendError(null);
          setNewModalOpen(true, pane, session.agent_id, "history");
          return true;
        }
        case "split": {
          setInput("");
          setSendError(null);
          setSplitMode(!store.getState().splitMode);
          return true;
        }
        case "changes": {
          setInput("");
          setSendError(null);
          const s = store.getState();
          if (s.turnChangesPanelOpen && (s.turnChangesTabId ?? s.activeTabId) === session.tab_id) {
            setTurnChangesPanelOpen(false);
          } else {
            openTurnChangesPanel(session.tab_id);
          }
          return true;
        }
        case "git": {
          setInput("");
          setSendError(null);
          const s = store.getState();
          if (s.gitPanelOpen && (s.gitPanelTabId ?? s.activeTabId) === session.tab_id) {
            setGitPanelOpen(false);
          } else {
            openGitPanel(session.tab_id);
          }
          return true;
        }
        case "logs": {
          setInput("");
          setSendError(null);
          setDrawerOpen(!store.getState().drawerOpen);
          return true;
        }
        case "agents": {
          setInput("");
          setSendError(null);
          setAgentsModalOpen(true);
          return true;
        }
        case "close": {
          setInput("");
          setSendError(null);
          await closeSession(session.tab_id);
          return true;
        }
        case "collab": {
          const lowerArg = argText.toLowerCase();
          if (lowerArg === "edit" || lowerArg === "config" || lowerArg === "settings") {
            setInput("");
            setSendError(null);
            setSessionCollabModalTabId(session.tab_id);
            return true;
          }
          if (argText) {
            return false;
          }
          setInput("");
          setSendError(null);
          const stack =
            session.call_stack.length > 0 ? session.call_stack.join(" -> ") : "-";
          const collabCfg = session.collaboration;
          const allowedDesc = collabCfg?.allowedSubAgents
            ? collabCfg.allowedSubAgents.length > 0
              ? collabCfg.allowedSubAgents.map((id) => `\`${id}\``).join(", ")
              : "*(空名单 — 禁止全部)*"
            : "全部合规 Agent";
          const lines = [
            "### 当前会话协作状态",
            `- **Loopback MCP 进程注入**: ${
              (session.mcp_injected ?? session.collaboration_enabled)
                ? "已注入"
                : "未注入（独立会话）"
            }`,
            `- **Sub-Agent 委派状态**: ${
              session.collaboration_enabled ? "已启用" : "未启用/已暂停"
            }`,
            `- **层级 Depth**: \`${session.depth}\` (上限 \`${session.max_depth ?? 1}\`)`,
            `- **调用链 Call Stack**: \`${stack}\``,
            `- **逻辑 Sub-Agent 模式上限**: \`${
              collabCfg?.subAgentMode ?? session.sub_agent_mode ?? "默认"
            }\``,
            `- **并发上限 / 空闲上限**: \`maxFanOut=${collabCfg?.maxFanOut ?? 3}\` · \`maxIdle=${
              collabCfg?.maxIdleSubSessions ?? 6
            }\``,
            `- **允许的 Sub-Agent 白名单**: ${allowedDesc}`,
            `- **已应用 ACP Mode**: \`${session.applied_session_mode ?? "默认/未设置"}\``,
            `- **已应用模型**: \`${session.applied_model ?? "默认/未指定"}\``,
          ];
          if (collabCfg?.agentModels && Object.keys(collabCfg.agentModels).length > 0) {
            const modelSummary = Object.entries(collabCfg.agentModels)
              .map(([id, m]) => {
                const parts: string[] = [];
                if (m.defaultModel) parts.push(`default=${m.defaultModel}`);
                if (m.allowedModels?.length)
                  parts.push(`allow=[${m.allowedModels.join(", ")}]`);
                return `\`${id}\`(${parts.join("; ")})`;
              })
              .join(", ");
            lines.push(`- **模型策略覆盖**: ${modelSummary}`);
          }
          if (session.depth === 0) {
            lines.push(
              "",
              "*提示：点击顶栏「协作状态」徽章或输入 `/collab edit` 即可直接编辑当前会话的 Sub-Agent 配置。*"
            );
          }
          appendLocalAssistantMessage(session.tab_id, lines.join("\n"));
          return true;
        }
        case "mode": {
          const nativeModes = session.session_modes?.available_modes ?? [];
          if (nativeModes.length > 0) {
            if (!argText) {
              setInput("/mode ");
              setSlashDismissed(false);
              textareaRef.current?.focus();
              return true;
            }
            const matched = nativeModes.find(
              (m) =>
                m.id.toLowerCase() === argText.toLowerCase() ||
                m.name.toLowerCase() === argText.toLowerCase()
            );
            if (!matched) {
              setSendError(
                `未找到会话 Mode "${argText}"，可选: ${nativeModes
                  .map((m) => m.id)
                  .join(", ")}`
              );
              return true;
            }
            if (!canMutateSessionConfig(session.status)) {
              setSendError(
                getConfigMutationDisabledReason(session.status) ?? "当前状态暂不可切换会话模式"
              );
              return true;
            }
            setInput("");
            setSendError(null);
            try {
              await setSessionMode(session.tab_id, matched.id);
            } catch (err) {
              setSendError(err instanceof Error ? err.message : String(err));
            }
            return true;
          }
          const modeOpt = session.config_options?.find(
            (o): o is Extract<typeof o, { type: "select" }> =>
              o.type === "select" && (o.category === "mode" || o.id === "mode")
          );
          if (!modeOpt) {
            setSendError("当前 Agent 会话未声明可用的 Mode 列表");
            return true;
          }
          const modeChoices = flattenSelectOptions(modeOpt.options);
          if (!argText) {
            setInput("/mode ");
            setSlashDismissed(false);
            textareaRef.current?.focus();
            return true;
          }
          const matched = modeChoices.find(
            (c) =>
              c.value.toLowerCase() === argText.toLowerCase() ||
              c.name.toLowerCase() === argText.toLowerCase()
          );
          if (!matched) {
            setSendError(
              `未找到会话 Mode "${argText}"，可选: ${modeChoices
                .map((c) => c.value)
                .join(", ")}`
            );
            return true;
          }
          if (!canMutateSessionConfig(session.status)) {
            setSendError(
              getConfigMutationDisabledReason(session.status) ?? "当前状态暂不可切换会话模式"
            );
            return true;
          }
          setInput("");
          setSendError(null);
          try {
            await setConfigOption(session.tab_id, modeOpt.id, matched.value);
          } catch (err) {
            setSendError(err instanceof Error ? err.message : String(err));
          }
          return true;
        }
        case "model": {
          const modelOpt = findModelOption(session.config_options);
          if (!modelOpt) return false;
          const choices = flattenSelectOptions(modelOpt.options);
          if (!argText) {
            setInput("/model ");
            setSlashDismissed(false);
            textareaRef.current?.focus();
            return true;
          }
          const matched = choices.find(
            (c) =>
              c.value.toLowerCase() === argText.toLowerCase() ||
              c.name.toLowerCase() === argText.toLowerCase()
          );
          if (!matched) {
            setSendError(
              `未找到模型 "${argText}"，可选: ${choices.map((c) => c.value).join(", ")}`
            );
            return true;
          }
          if (!canMutateSessionConfig(session.status)) {
            setSendError(
              getConfigMutationDisabledReason(session.status) ?? "当前状态暂不可切换模型"
            );
            return true;
          }
          setInput("");
          setSendError(null);
          try {
            await setConfigOption(session.tab_id, modelOpt.id, matched.value);
          } catch (err) {
            setSendError(err instanceof Error ? err.message : String(err));
          }
          return true;
        }
        case "effort": {
          const effortOpt = findEffortOption(session.config_options);
          if (!effortOpt) return false;
          const choices = flattenSelectOptions(effortOpt.options);
          if (!argText) {
            setInput("/effort ");
            setSlashDismissed(false);
            textareaRef.current?.focus();
            return true;
          }
          const matched = choices.find(
            (c) =>
              c.value.toLowerCase() === argText.toLowerCase() ||
              c.name.toLowerCase() === argText.toLowerCase()
          );
          if (!matched) {
            setSendError(
              `未找到 Effort 档位 "${argText}"，可选: ${choices
                .map((c) => c.value)
                .join(", ")}`
            );
            return true;
          }
          if (!canMutateSessionConfig(session.status)) {
            setSendError(
              getConfigMutationDisabledReason(session.status) ?? "当前状态暂不可切换推理强度"
            );
            return true;
          }
          setInput("");
          setSendError(null);
          try {
            await setConfigOption(session.tab_id, effortOpt.id, matched.value);
          } catch (err) {
            setSendError(err instanceof Error ? err.message : String(err));
          }
          return true;
        }
        default:
          return false;
      }
    };

    const handleSelectSlashEntry = async (entry: SlashMenuEntry) => {
      if (!isSlashEntryEnabledForStatus(entry, session.status)) {
        if (entry.source === "acp" && isSessionBusy(session.status)) {
          setSendError(BUSY_ACP_COMMAND_BLOCKED_MESSAGE);
          setSlashDismissed(true);
        } else if (entry.source === "config") {
          setSendError(
            getConfigMutationDisabledReason(session.status) ?? "当前会话状态暂不可切换配置"
          );
        }
        return;
      }
      if (entry.mode === "fill_input") {
        const nextVal = `${entry.commandText} `;
        setInput(nextVal);
        setSlashDismissed(false);
        textareaRef.current?.focus();
        return;
      }
      if (entry.mode === "local_action") {
        await tryExecuteLocalSlashCommand(entry.commandText);
        return;
      }
      // mode === "send_prompt"
      setInput("");
      setSlashDismissed(true);
      await handleSend(entry.commandText);
    };

    const handleSend = async (overrideText?: string) => {
      const textToSend = (overrideText ?? input).trim();
      if (!textToSend) {
        return;
      }
      if (await tryExecuteLocalSlashCommand(textToSend)) {
        return;
      }
      if (!canSendPrompt(session.status)) {
        if (isSessionBusy(session.status)) {
          const isAcpSlash =
            textToSend.startsWith("/") &&
            (session.available_commands ?? []).some((c) => {
              const firstTok = textToSend.slice(1).split(/\s/)[0]?.toLowerCase() ?? "";
              return normalizeCommandName(c.name).toLowerCase() === firstTok;
            });
          setSendError(
            isAcpSlash ? BUSY_ACP_COMMAND_BLOCKED_MESSAGE : BUSY_PROMPT_BLOCKED_MESSAGE
          );
        }
        return;
      }
      setSendError(null);
      if (overrideText === undefined) {
        setInput("");
      }
      try {
        await sendPrompt(session.tab_id, textToSend);
      } catch (err) {
        setSendError(err instanceof Error ? err.message : String(err));
      }
    };

    // Expose a stable imperative bridge so the parent (and ChatStream's
    // memoized quick prompts) can trigger a send without re-rendering the
    // composer on every keystroke.
    const sendRef = useRef<(text?: string) => void>(() => {});
    sendRef.current = (text) => {
      void handleSend(text);
    };
    useImperativeHandle(
      ref,
      () => ({
        handleQuickPrompt: (text: string) => {
          sendRef.current(text);
        },
      }),
      []
    );

    const promptAllowed = canSendPrompt(session.status);
    const isBusy = isSessionBusy(session.status);
    const composerEditable = canUseComposer(session.status);
    const canRunLocalSlash = useMemo(
      () => isExecutableLocalSlashInput(input, session),
      [input, session]
    );
    const canSend = (promptAllowed || canRunLocalSlash) && input.trim().length > 0;

    return (
      <div className="hmux-panel relative z-20 shrink-0 border-t px-4 py-3">
        <SessionConfigBar session={session} onError={setSendError} />

        {sendError && (
          <div className="mb-2 flex items-center justify-between rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-1.5 text-xs text-rose-500">
            <span>{sendError}</span>
            <button
              type="button"
              onClick={() => setSendError(null)}
              className="ml-2 hover:opacity-75"
            >
              ✕
            </button>
          </div>
        )}

        <div
          className={`relative flex items-end gap-2 rounded-2xl border bg-[var(--bg-input)] px-2.5 py-1.5 shadow-2xs transition-[border-color,box-shadow] ${
            slashMenuOpen
              ? "border-indigo-500/70 ring-3 ring-indigo-500/15"
              : "border-[var(--border-default)] focus-within:border-[var(--border-accent)] focus-within:ring-3 focus-within:ring-[var(--accent-soft-bg)]"
          } ${!composerEditable ? "opacity-75" : ""}`}
        >
          {slashMenuOpen && (
            <SlashCommandMenu
              entries={slashEntries}
              selectedIndex={slashSelectedIndex}
              session={session}
              onHighlight={setSlashSelectedIndex}
              onSelect={(entry) => void handleSelectSlashEntry(entry)}
              onClose={() => setSlashDismissed(true)}
            />
          )}

          <button
            type="button"
            disabled={!composerEditable}
            onClick={() => {
              if (input.trim().startsWith("/")) {
                setSlashDismissed((v) => !v);
              } else {
                setInput("/");
                setSlashDismissed(false);
              }
              textareaRef.current?.focus();
            }}
            title={
              isBusy
                ? "打开 / 会话中命令菜单（支持 /mode、/model、/effort、/stop 等）"
                : (session.available_commands?.length ?? 0) > 0
                  ? `斜杠命令菜单 (${session.available_commands?.length} 项 Agent 原生命令)`
                  : "打开 / 斜杠命令菜单"
            }
            className={`group relative inline-flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-xl border px-2.5 text-xs font-semibold transition-[color,background-color,border-color,opacity,transform] duration-150 select-none disabled:cursor-not-allowed disabled:opacity-40 ${
              slashMenuOpen || input.trim().startsWith("/")
                ? "border-indigo-500/60 bg-gradient-to-b from-indigo-500/20 to-indigo-600/15 text-indigo-600 shadow-[0_1px_6px_-1px_rgba(99,102,241,0.3),inset_0_1px_0_rgba(255,255,255,0.12)] dark:border-indigo-400/50 dark:text-indigo-300"
                : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)] shadow-[inset_0_1px_0_rgba(255,255,255,0.06)] hover:border-indigo-500/45 hover:bg-indigo-500/10 hover:text-indigo-600 active:scale-95 dark:hover:text-indigo-300"
            }`}
          >
            <IconSlashCommand
              size={15}
              className="transition-transform duration-150 group-hover:scale-105"
            />
            {(session.available_commands?.length ?? 0) > 0 && (
              <span
                className={`inline-flex h-4 min-w-4 items-center justify-center rounded-full px-1 font-mono text-[10px] leading-none font-bold transition-colors ${
                  slashMenuOpen || input.trim().startsWith("/")
                    ? "bg-indigo-500 text-white"
                    : "bg-indigo-500/15 text-indigo-600 group-hover:bg-indigo-500/25 dark:bg-indigo-500/20 dark:text-indigo-300"
                }`}
              >
                {session.available_commands?.length}
              </span>
            )}
          </button>

          <textarea
            ref={textareaRef}
            rows={1}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              const isCtrlOnly =
                e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
              if (slashMenuOpen && slashEntries.length > 0) {
                if (
                  e.key === "ArrowDown" ||
                  (isCtrlOnly && e.key.toLowerCase() === "n")
                ) {
                  e.preventDefault();
                  setSlashSelectedIndex((i) => (i + 1) % slashEntries.length);
                  return;
                }
                if (
                  e.key === "ArrowUp" ||
                  (isCtrlOnly && e.key.toLowerCase() === "p")
                ) {
                  e.preventDefault();
                  setSlashSelectedIndex(
                    (i) => (i - 1 + slashEntries.length) % slashEntries.length
                  );
                  return;
                }
                if (
                  e.key === "Escape" ||
                  (isCtrlOnly && e.key.toLowerCase() === "g")
                ) {
                  e.preventDefault();
                  setSlashDismissed(true);
                  return;
                }
                if (e.key === "Tab") {
                  e.preventDefault();
                  const picked = slashEntries[slashSelectedIndex];
                  if (picked) {
                    setInput(`${picked.commandText} `);
                    setSlashDismissed(false);
                  }
                  return;
                }
                if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                  const picked = slashEntries[slashSelectedIndex];
                  if (picked && parsedSlash) {
                    // When user hasn't typed custom free-form arguments for an ACP command yet,
                    // or is selecting a specific sub-option / command from the menu:
                    const exactWithArgs =
                      parsedSlash.hasSpaceAfterCmd &&
                      parsedSlash.argQuery.length > 0 &&
                      !picked.argValue;
                    if (!exactWithArgs) {
                      e.preventDefault();
                      void handleSelectSlashEntry(picked);
                      return;
                    }
                  }
                }
              }

              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void handleSend();
              }
            }}
            placeholder={
              session.status === "idle"
                ? `发送指令给 ${session.agent_name}，输入 / 唤起命令菜单 (Enter 发送，Shift+Enter / Ctrl+J 换行)...`
                : session.status === "starting"
                  ? `Agent 正在初始化中，可先输入指令或 /命令 给 ${session.agent_name} (Enter 入队自动发送)...`
                  : session.status === "waiting_permission"
                    ? "等待权限审批中，可输入 /mode、/model、/effort、/stop 等会话中命令，或提前起草下一条指令..."
                    : session.status === "waiting_elicitation"
                      ? "等待补充信息 (Elicitation) 中，可输入 /mode、/model、/effort、/stop 等会话中命令，或提前起草下一条指令..."
                      : session.status === "running"
                        ? "Agent 执行中，可输入 /mode、/model、/effort、/stop 等会话中命令，或提前起草下一条指令..."
                        : session.status === "closed"
                          ? "当前会话已关闭"
                          : `当前会话已停止 (${session.status})`
            }
            disabled={!composerEditable}
            className="block max-h-36 min-h-9 w-full flex-1 resize-none bg-transparent px-1.5 py-2 text-sm leading-5 text-[var(--text-primary)] placeholder-[var(--text-muted)] focus:outline-none disabled:cursor-not-allowed"
          />

          {isBusy ? (
            <div className="flex shrink-0 items-center gap-1.5">
              {canRunLocalSlash && (
                <button
                  type="button"
                  onClick={() => void handleSend()}
                  title="执行会话中命令 (Enter)"
                  className="group inline-flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-xl border border-indigo-500/80 bg-gradient-to-b from-indigo-500 to-indigo-600 px-3 text-xs font-semibold text-white shadow-[0_2px_10px_-2px_rgba(79,70,229,0.55),inset_0_1px_0_rgba(255,255,255,0.22)] transition-[color,background-color,border-color,opacity,transform] duration-150 select-none hover:from-indigo-400 hover:to-indigo-500 active:scale-95"
                >
                  <IconSend
                    size={13}
                    className="transition-transform duration-150 group-hover:translate-x-0.5"
                  />
                  <span>执行</span>
                </button>
              )}
              <button
                type="button"
                onClick={() => void cancelSession(session.tab_id)}
                title="停止当前生成轮次 (session/cancel)"
                className="group inline-flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-xl border border-amber-500/50 bg-gradient-to-b from-amber-500/20 to-amber-600/15 px-3.5 text-xs font-semibold text-amber-600 shadow-[0_2px_8px_-2px_rgba(245,158,11,0.25),inset_0_1px_0_rgba(255,255,255,0.1)] transition-[color,background-color,border-color,transform] duration-150 select-none hover:border-amber-500/70 hover:from-amber-500/30 hover:to-amber-600/25 active:scale-95 dark:text-amber-300"
              >
                <IconStop
                  size={12}
                  className="transition-transform duration-150 group-hover:scale-105"
                />
                <span>停止生成</span>
              </button>
            </div>
          ) : (
            <button
              type="button"
              disabled={!canSend}
              onClick={() => void handleSend()}
              title={canSend ? "发送指令 (Enter)" : "请输入指令内容后发送"}
              className={`group inline-flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-xl border px-3.5 text-xs font-semibold transition-[color,background-color,border-color,opacity,transform] duration-150 select-none ${
                canSend
                  ? "border-indigo-500/80 bg-gradient-to-b from-indigo-500 to-indigo-600 text-white shadow-[0_2px_10px_-2px_rgba(79,70,229,0.55),inset_0_1px_0_rgba(255,255,255,0.22)] hover:from-indigo-400 hover:to-indigo-500 hover:shadow-[0_4px_14px_-2px_rgba(79,70,229,0.65)] active:scale-95"
                  : "cursor-not-allowed border-[var(--border-subtle)] bg-[var(--bg-surface)]/80 text-[var(--text-muted)] opacity-75"
              }`}
            >
              <IconSend
                size={13}
                className={`transition-transform duration-150 ${
                  canSend ? "group-hover:translate-x-0.5" : "opacity-70"
                }`}
              />
              <span>发送</span>
            </button>
          )}
        </div>
      </div>
    );
  })
);
SessionComposer.displayName = "SessionComposer";

export const SessionPane = memo(function SessionPane({
  tabId,
  pane,
}: {
  tabId: string | null;
  pane: PaneTarget;
}) {
  const {
    selectTab,
    openInSplit,
    setSplitMode,
    swapPanes,
    setFocusedPane,
    setNewModalOpen,
    setAgentsModalOpen,
    setSessionCollabModalTabId,
    setApprovalCenterOpen,
    cancelSession,
    closeSession,
    fetchTurnChanges,
    fetchGitStatus,
    openTurnChangesPanel,
    setTurnChangesPanelOpen,
    openGitPanel,
    setGitPanelOpen,
  } = useHubActions();

  const session = useHubSelector((s) => (tabId ? s.sessions[tabId] : undefined));
  const turnChanges = useHubSelector((s) =>
    tabId ? (s.turnChangesByTab[tabId] ?? null) : null
  );
  const gitStatus = useHubSelector((s) => (tabId ? (s.gitStatusByTab[tabId] ?? null) : null));
  const turnChangesPanelOpen = useHubSelector((s) => s.turnChangesPanelOpen);
  const turnChangesTabId = useHubSelector((s) => s.turnChangesTabId);
  const gitPanelOpen = useHubSelector((s) => s.gitPanelOpen);
  const gitPanelTabId = useHubSelector((s) => s.gitPanelTabId);
  const timeline = useHubSelector((s) =>
    tabId ? (s.timelines[tabId] ?? EMPTY_TIMELINE) : EMPTY_TIMELINE
  );
  const focusedPane = useHubSelector((s) => s.focusedPane);
  const splitMode = useHubSelector((s) => s.splitMode);
  const activeTabId = useHubSelector((s) => s.activeTabId);
  const secondaryTabId = useHubSelector((s) => s.secondaryTabId);
  const agents = useHubSelector((s) => s.agents);

  const parentSession = useHubSelector((s) => {
    const sess = tabId ? s.sessions[tabId] : undefined;
    const pid = sess?.parent_tab_id;
    return pid ? s.sessions[pid] : undefined;
  });

  const childSessions = useHubSelector((s) => {
    const sess = tabId ? s.sessions[tabId] : undefined;
    if (!sess || sess.child_tab_ids.length === 0) return EMPTY_SESSIONS;
    const out: SessionSnapshot[] = [];
    for (const id of sess.child_tab_ids) {
      const c = s.sessions[id];
      if (c) out.push(c);
    }
    return out.length === 0 ? EMPTY_SESSIONS : out;
  }, shallowEqual);

  const childPendingMap = useHubSelector((s) => {
    const sess = tabId ? s.sessions[tabId] : undefined;
    if (!sess || sess.child_tab_ids.length === 0) return EMPTY_PENDING_MAP;
    const map: Record<string, number> = {};
    for (const id of sess.child_tab_ids) {
      map[id] =
        (s.pendingPermissions[id]?.length ?? 0) +
        (s.pendingElicitations[id]?.length ?? 0);
    }
    return map;
  }, shallowEqual);

  const otherSessions = useHubSelector((s) => {
    if (tabId && s.sessions[tabId]) return EMPTY_SESSIONS;
    const out: SessionSnapshot[] = [];
    for (const id of s.sessionOrder) {
      const sess = s.sessions[id];
      if (!sess) continue;
      if (pane === "secondary" && sess.tab_id === s.activeTabId) continue;
      out.push(sess);
    }
    return out.length === 0 ? EMPTY_SESSIONS : out;
  }, shallowEqual);

  const [cwdCopied, setCwdCopied] = useState(false);
  const [ctxDetailOpen, setCtxDetailOpen] = useState(false);
  const composerRef = useRef<SessionComposerHandle | null>(null);
  const ctxTriggerRef = useRef<HTMLButtonElement | null>(null);
  const ctxPopoverRef = useRef<HTMLDivElement | null>(null);

  const closeArmed = useArmedAction(() => {
    if (session) void closeSession(session.tab_id);
  });

  // Hydrate turn changes & git status when session loads or settles back to idle
  useEffect(() => {
    if (!session) return;
    void fetchTurnChanges(session.tab_id);
    void fetchGitStatus(session.tab_id);
  }, [session?.tab_id, session?.status, fetchTurnChanges, fetchGitStatus]);

  useEffect(() => {
    if (!ctxDetailOpen) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (ctxPopoverRef.current?.contains(target)) return;
      if (ctxTriggerRef.current?.contains(target)) return;
      setCtxDetailOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setCtxDetailOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [ctxDetailOpen]);

  const handleQuickPrompt = useCallback((text: string) => {
    composerRef.current?.handleQuickPrompt(text);
  }, []);

  const isFocused = focusedPane === pane;

  const handleCopyCwd = async () => {
    if (!session) return;
    try {
      await navigator.clipboard.writeText(session.cwd);
      setCwdCopied(true);
      setTimeout(() => setCwdCopied(false), 1500);
    } catch {
      // ignore
    }
  };

  // Empty Pane State
  if (!session) {
    return (
      <div
        onClick={() => setFocusedPane(pane)}
        className="flex h-full min-h-0 min-w-0 flex-1 flex-col items-center justify-center overflow-y-auto p-6 text-center"
      >
        <div className="hmux-elevated max-w-md rounded-2xl border p-6">
          {pane === "secondary" ? (
            <div className="mx-auto mb-3 flex h-11 w-11 items-center justify-center rounded-xl bg-indigo-500/15 text-indigo-500">
              <IconColumns size={20} />
            </div>
          ) : (
            <div className="mx-auto mb-3 flex h-14 w-14 items-center justify-center">
              <IconHmuxLogo
                size={52}
                className="text-indigo-600 dark:text-indigo-400"
              />
            </div>
          )}

          <h3 className="text-base font-semibold text-[var(--text-primary)]">
            {pane === "secondary"
              ? "选择或新建副屏并列会话"
              : "欢迎使用 Hmux 本地多 Agent 聚合工作台"}
          </h3>

          <p className="mt-1.5 text-xs leading-relaxed text-[var(--text-muted)]">
            {pane === "secondary"
              ? "将主会话与协作子代理（或另一个本地 Agent）左右并排同屏对比，实时观察任务委派与代码审查过程。"
              : "基于 Rust ACP SDK 构建，支持多 Agent 并行托管、项目级按需 Loopback MCP 子代理协作与全局统一审批。"}
          </p>

          {otherSessions.length > 0 && (
            <div className="mt-4 space-y-1.5 text-left">
              <div className="text-[11px] font-medium text-[var(--text-muted)]">
                选择已有会话在此屏打开:
              </div>
              <div className="max-h-44 space-y-1 overflow-y-auto">
                {otherSessions.map((s) => (
                  <button
                    key={s.tab_id}
                    type="button"
                    onClick={() => selectTab(s.tab_id, pane)}
                    className="flex w-full items-center justify-between rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-3 py-2 text-xs text-[var(--text-primary)] transition-colors hover:border-indigo-500/50 hover:bg-[var(--bg-surface-hover)]"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <StatusDot status={s.status} />
                      <span className="font-medium">{s.agent_name}</span>
                      {s.depth > 0 && (
                        <span className="rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] text-amber-500">
                          子代理
                        </span>
                      )}
                    </div>
                    <span className="truncate font-mono text-[11px] text-[var(--text-muted)]">
                      {s.cwd.split("/").filter(Boolean).pop() || s.cwd}
                    </span>
                  </button>
                ))}
              </div>
            </div>
          )}

          <div className="mt-5 flex flex-wrap items-center justify-center gap-2">
            <button
              type="button"
              onClick={() => setNewModalOpen(true, pane, null, "new")}
              className="hmux-btn hmux-btn-md hmux-btn-primary"
            >
              <IconPlus size={14} />
              <span>在此屏新建会话</span>
            </button>
            <button
              type="button"
              onClick={() => setNewModalOpen(true, pane, null, "history")}
              className="hmux-btn hmux-btn-md hmux-btn-secondary"
            >
              <IconHistory size={14} className="text-indigo-500" />
              <span>恢复历史会话</span>
            </button>
            {pane === "secondary" && (
              <button
                type="button"
                onClick={() => setSplitMode(false)}
                className="hmux-btn hmux-btn-md hmux-btn-secondary"
              >
                关闭副屏
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }

  const agentDef = agents.find((a) => a.id === session.agent_id);
  const activeModelLabel = findOptionDisplayName(
    findModelOption(session.config_options)
  );
  const activeEffortLabel = findOptionDisplayName(
    findEffortOption(session.config_options)
  );
  const contextWindow = session.context_window ?? agentDef?.context_window ?? null;
  const contextUsed =
    session.context_used ??
    (session.token_usage
      ? session.token_usage.input_tokens + session.token_usage.output_tokens
      : null);
  const contextPct =
    contextUsed !== null && contextWindow && contextWindow > 0
      ? Math.min(100, Math.round((contextUsed / contextWindow) * 100))
      : null;
  const contextBarColor =
    contextPct === null
      ? "bg-indigo-500"
      : contextPct >= 85
        ? "bg-rose-500"
        : contextPct >= 60
          ? "bg-amber-500"
          : "bg-emerald-500";

  const canStop =
    session.status === "running" ||
    session.status === "waiting_permission" ||
    session.status === "waiting_elicitation";

  return (
    <section
      onMouseDownCapture={() => {
        if (focusedPane !== pane) {
          setFocusedPane(pane);
        }
      }}
      className={`flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-x-hidden overflow-y-auto transition-colors ${
        splitMode && isFocused ? "ring-1 ring-inset ring-indigo-500/30" : ""
      }`}
    >
      {/* Session Header Bar — row 1: identity + primary actions, row 2: metadata rail */}
      <div className="hmux-panel-alt relative z-20 flex shrink-0 flex-col border-b">
        <div className="flex min-h-11 items-center justify-between gap-2 px-3 py-1.5 sm:px-4">
          <div className="flex min-w-0 items-center gap-2">
          {splitMode && (
            <span
              className={`rounded px-1.5 py-0.5 text-[10px] font-bold uppercase ${
                pane === "primary"
                  ? "bg-indigo-500/20 text-indigo-600 dark:text-indigo-300"
                  : "bg-sky-500/20 text-sky-600 dark:text-sky-300"
              }`}
            >
              {pane === "primary" ? "主屏" : "副屏"}
            </span>
          )}

          <span className="text-sm font-bold text-[var(--text-primary)]">
            {session.agent_name}
          </span>

          {session.title && (
            <span
              className="hidden min-w-0 truncate text-xs text-[var(--text-muted)] sm:inline"
              title={`会话标题: ${session.title}${
                session.acp_session_id ? ` (${session.acp_session_id})` : ""
              }`}
            >
              {session.title}
            </span>
          )}

          <StatusPill status={session.status} />
          </div>

          {/* Primary actions */}
          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                if (
                  turnChangesPanelOpen &&
                  (turnChangesTabId ?? activeTabId) === session.tab_id
                ) {
                  setTurnChangesPanelOpen(false);
                } else {
                  openTurnChangesPanel(session.tab_id);
                }
              }}
              className={`hmux-btn hmux-btn-sm ${
                turnChangesPanelOpen &&
                (turnChangesTabId ?? activeTabId) === session.tab_id
                  ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                  : "hmux-btn-secondary"
              }`}
              title="查看每轮对话修改的文件内容 (Alt+D)"
            >
              <IconFileDiff size={13} />
              <span className="hidden sm:inline">变更</span>
              {(turnChanges?.cumulative_files.length ?? 0) > 0 && (
                <span className="rounded bg-indigo-500/15 px-1 font-mono text-[10px] font-semibold text-indigo-600 dark:text-indigo-300">
                  {turnChanges!.cumulative_files.length}
                </span>
              )}
            </button>

            {gitStatus?.is_git_repo && (
              <button
                type="button"
                onClick={() => {
                  if (gitPanelOpen && (gitPanelTabId ?? activeTabId) === session.tab_id) {
                    setGitPanelOpen(false);
                  } else {
                    openGitPanel(session.tab_id);
                  }
                }}
                className={`hmux-btn hmux-btn-sm ${
                  gitPanelOpen && (gitPanelTabId ?? activeTabId) === session.tab_id
                    ? "border-emerald-500/50 bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                    : "hmux-btn-secondary"
                }`}
                title={`查看 Git 工作区状态与提交历史 (Alt+I) · 分支: ${gitStatus.branch ?? "HEAD"}`}
              >
                <IconGitBranch size={13} className="text-emerald-500" />
                <span className="hidden max-w-[96px] truncate font-mono text-[11px] md:inline">
                  {gitStatus.branch ?? "HEAD"}
                </span>
                {gitStatus.total_dirty > 0 && (
                  <span className="rounded bg-amber-500/15 px-1 font-mono text-[10px] font-semibold text-amber-600 dark:text-amber-300">
                    {gitStatus.total_dirty}
                  </span>
                )}
              </button>
            )}

            {!splitMode && (
              <button
                type="button"
                onClick={() => {
                  if (childSessions.length > 0) {
                    openInSplit(childSessions[0].tab_id);
                  } else if (parentSession) {
                    openInSplit(parentSession.tab_id);
                  } else {
                    setSplitMode(true);
                  }
                }}
                className="hmux-btn hmux-btn-sm hmux-btn-secondary"
                title="开启左右分屏并列视图"
              >
                <IconColumns size={13} />
                <span className="hidden sm:inline">分屏对比</span>
              </button>
            )}

            {splitMode && pane === "secondary" && (
              <>
                <button
                  type="button"
                  onClick={swapPanes}
                  className="hmux-btn hmux-btn-icon hmux-btn-secondary"
                  title="与主屏交换位置"
                  aria-label="与主屏交换位置"
                >
                  <IconSwap size={13} />
                </button>
                <button
                  type="button"
                  onClick={() => setSplitMode(false)}
                  className="hmux-btn hmux-btn-sm hmux-btn-secondary"
                  title="退出分屏模式"
                >
                  退出分屏
                </button>
              </>
            )}

            {canStop && (
              <button
                type="button"
                onClick={() => void cancelSession(session.tab_id)}
                className="hmux-btn hmux-btn-sm border-amber-500/40 bg-amber-500/10 text-amber-600 hover:bg-amber-500/20 dark:text-amber-300"
                title="发送 session/cancel (级联停止所有子会话)"
              >
                <IconStop size={11} />
                <span className="hidden sm:inline">停止</span>
              </button>
            )}

            <button
              type="button"
              onClick={closeArmed.trigger}
              data-armed={closeArmed.armed}
              className="hmux-btn hmux-btn-sm hmux-btn-danger"
              title="关闭当前会话并销毁进程树（需二次确认）"
            >
              <IconX size={13} />
              <span>{closeArmed.armed ? "确认关闭" : "关闭"}</span>
            </button>

            <OverflowMenu
              className="lg:hidden"
              label="更多会话操作"
              items={[
                {
                  id: "cwd",
                  label: cwdCopied ? "已复制工作目录" : "复制工作目录",
                  icon: <IconFolder size={14} />,
                  onSelect: () => void handleCopyCwd(),
                },
                {
                  id: "ctx",
                  label: "Context 用量详情",
                  icon: <IconGauge size={14} />,
                  onSelect: () => setCtxDetailOpen(true),
                },
                {
                  id: "collab",
                  label: parentSession ? "切换到父会话" : "协作配置",
                  icon: <IconNetwork size={14} />,
                  onSelect: () => {
                    if (parentSession) selectTab(parentSession.tab_id, pane);
                    else setSessionCollabModalTabId(session.tab_id);
                  },
                },
              ]}
            />
          </div>
        </div>

        {/* Metadata rail — horizontally scrollable so narrow panes never wrap into a wall of pills */}
        <div className="relative">
          <div className="hmux-scroll-x flex items-center gap-1.5 px-3 pb-1.5 sm:px-4">
          {(session.origin === "loaded" || session.origin === "resumed") && (
            <span
              className="inline-flex shrink-0 items-center gap-1 rounded-md border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[11px] font-medium text-emerald-600 dark:text-emerald-300"
              title={
                session.origin === "resumed"
                  ? `通过 ACP session/resume 恢复${
                      session.acp_session_id ? ` · ID: ${session.acp_session_id}` : ""
                    }`
                  : `通过 ACP session/load 加载历史对话${
                      session.acp_session_id ? ` · ID: ${session.acp_session_id}` : ""
                    }`
              }
            >
              <IconHistory size={11} />
              <span>{session.origin === "resumed" ? "上下文恢复" : "历史会话"}</span>
            </span>
          )}

          {activeModelLabel && (
            <span
              className="hidden shrink-0 items-center gap-1 rounded-md border border-indigo-500/25 bg-indigo-500/10 px-2 py-0.5 text-[11px] font-medium text-indigo-600 md:inline-flex dark:text-indigo-300"
              title={`当前模型: ${activeModelLabel}${
                activeEffortLabel ? ` · Effort: ${activeEffortLabel}` : ""
              }`}
            >
              <span className="max-w-[160px] truncate">{activeModelLabel}</span>
              {activeEffortLabel && (
                <span className="opacity-75">· {activeEffortLabel}</span>
              )}
            </span>
          )}

          {/* Parent Session Breadcrumb if this is a sub-agent */}
          {parentSession ? (
            <div className="flex shrink-0 items-center gap-1">
              <button
                type="button"
                onClick={() => selectTab(parentSession.tab_id, pane)}
                className="inline-flex items-center gap-1 rounded-md border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 text-[11px] font-medium text-amber-600 hover:bg-amber-500/20 dark:text-amber-300"
                title="点击切换回父会话"
              >
                <span>↑ 父会话: {parentSession.agent_name}</span>
              </button>
              <span className="rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-1.5 py-0.5 text-[10px] text-[var(--text-muted)]">
                {session.sub_agent_mode ?? "read-only"} · D{session.depth}
              </span>
              {session.applied_session_mode && (
                <span
                  className="rounded border border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0.5 font-mono text-[10px] font-medium text-emerald-600 dark:text-emerald-300"
                  title="实际通过 ACP session/set_mode 应用的模式"
                >
                  ACP: {session.applied_session_mode}
                </span>
              )}
            </div>
          ) : (
            <button
              type="button"
              onClick={() => setSessionCollabModalTabId(session.tab_id)}
              className={`inline-flex shrink-0 items-center gap-1 rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors ${
                session.collaboration_enabled
                  ? "border-indigo-500/30 bg-indigo-500/10 text-indigo-600 hover:bg-indigo-500/20 dark:text-indigo-300"
                  : (session.mcp_injected ?? false)
                    ? "border-amber-500/30 bg-amber-500/10 text-amber-700 hover:bg-amber-500/20 dark:text-amber-300"
                    : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-muted)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
              }`}
              title={
                session.collaboration_enabled
                  ? `点击编辑当前会话 Sub-Agent 协作配置 (maxDepth=${session.max_depth ?? 1})`
                  : (session.mcp_injected ?? false)
                    ? "Loopback MCP 已注入但当前已暂停委派 — 点击编辑恢复或调整"
                    : "独立 ACP 会话（未注入 MCP）— 点击查看或配置项目协作策略"
              }
            >
              <IconNetwork size={11} />
              <span>
                {session.collaboration_enabled
                  ? `协作 · D0..${session.max_depth ?? 1}`
                  : (session.mcp_injected ?? false)
                    ? "协作已暂停"
                    : "独立会话"}
              </span>
              <IconSliders size={10} className="opacity-70" />
            </button>
          )}

          {/* Copyable Working Directory Pill */}
          <button
            type="button"
            onClick={() => void handleCopyCwd()}
            className="inline-flex max-w-xs shrink-0 items-center gap-1.5 truncate rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 font-mono text-[11px] text-[var(--text-secondary)] transition-colors hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
            title={`点击复制工作目录: ${session.cwd}`}
          >
            <IconFolder size={11} className="shrink-0 opacity-70" />
            <span className="truncate">{session.cwd}</span>
            {cwdCopied ? (
              <IconCheck size={11} className="shrink-0 text-emerald-500" />
            ) : (
              <IconCopy size={10} className="shrink-0 opacity-60" />
            )}
          </button>

          {/* Context Window Pill — its detail popover renders outside the rail below */}
          <div className="shrink-0">
            <button
              ref={ctxTriggerRef}
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                setCtxDetailOpen((v) => !v);
              }}
              className="inline-flex items-center gap-1.5 rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[11px] text-[var(--text-secondary)] transition-colors hover:border-indigo-500/40 hover:text-[var(--text-primary)]"
              title="查看 Context Window 与 Token 用量详情"
            >
              <IconGauge size={11} className="shrink-0 text-indigo-500" />
              <span className="font-mono">
                {contextUsed !== null && contextWindow
                  ? `${formatContextSize(contextUsed)} / ${formatContextSize(contextWindow)}`
                  : contextWindow
                    ? `0 / ${formatContextSize(contextWindow)}`
                    : contextUsed !== null
                      ? `${formatContextSize(contextUsed)} tok`
                      : "Ctx --"}
              </span>
              {contextWindow && (
                <span className="h-1.5 w-10 overflow-hidden rounded-full bg-[var(--bg-panel)]">
                  <span
                    className={`block h-full transition-[width] duration-300 ${contextBarColor}`}
                    style={{ width: `${contextPct ?? 0}%` }}
                  />
                </span>
              )}
              {contextPct !== null && (
                <span className="font-mono text-[10px] text-[var(--text-muted)]">
                  {contextPct}%
                </span>
              )}
            </button>

          </div>

          {session.error_message && (
            <span
              className="max-w-xs shrink-0 truncate rounded bg-rose-500/15 px-2 py-0.5 text-[11px] font-medium text-rose-500"
              title={session.error_message}
            >
              {session.error_message}
            </span>
          )}
          </div>
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-y-0 right-0 w-8 bg-gradient-to-l from-[var(--bg-panel-alt)] to-transparent lg:hidden"
          />
          {ctxDetailOpen && (
            <div
              ref={ctxPopoverRef}
              onClick={(e) => e.stopPropagation()}
              className="hmux-float absolute top-full left-0 z-[var(--z-popover)] mt-1.5 w-72 max-w-[calc(100vw-1.5rem)] rounded-xl border p-3.5 text-xs"
            >
              <div className="mb-2 flex items-center justify-between">
                <span className="flex items-center gap-1.5 font-bold text-[var(--text-primary)]">
                  <IconGauge size={13} className="text-indigo-500" />
                  <span>Context Window</span>
                </span>
                <button
                  type="button"
                  onClick={() => setCtxDetailOpen(false)}
                  className="rounded p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                >
                  <IconX size={13} />
                </button>
              </div>

              {contextWindow ? (
                <>
                  <div className="mb-1 flex items-center justify-between font-mono text-[11px]">
                    <span className="text-[var(--text-secondary)]">
                      {(contextUsed ?? 0).toLocaleString()} /{" "}
                      {contextWindow.toLocaleString()} tokens
                    </span>
                    <span className="font-semibold text-[var(--text-primary)]">
                      {contextPct ?? 0}%
                    </span>
                  </div>
                  <div className="mb-2.5 h-2 w-full overflow-hidden rounded-full bg-[var(--bg-surface)]">
                    <div
                      className={`h-full transition-[width] duration-300 ${contextBarColor}`}
                      style={{ width: `${contextPct ?? 0}%` }}
                    />
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)]">
                    剩余可用:{" "}
                    <span className="font-mono text-[var(--text-secondary)]">
                      {Math.max(0, contextWindow - (contextUsed ?? 0)).toLocaleString()}
                    </span>{" "}
                    tokens
                  </div>
                </>
              ) : (
                <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
                  尚未收到 ACP <code className="font-mono">usage_update</code>{" "}
                  且当前 Agent 未配置默认 Context Window 上限。
                </p>
              )}

              {session.token_usage && (
                <div className="mt-2.5 space-y-1 border-t border-[var(--border-subtle)] pt-2 text-[11px]">
                  <div className="font-semibold text-[var(--text-secondary)]">
                    累计 Token 明细
                  </div>
                  <div className="grid grid-cols-2 gap-x-2 gap-y-0.5 font-mono text-[var(--text-muted)]">
                    <span>Input: {session.token_usage.input_tokens.toLocaleString()}</span>
                    <span>Output: {session.token_usage.output_tokens.toLocaleString()}</span>
                    {session.token_usage.thought_tokens != null && (
                      <span>
                        Thought: {session.token_usage.thought_tokens.toLocaleString()}
                      </span>
                    )}
                    {session.token_usage.cached_read_tokens != null && (
                      <span>
                        Cache Read:{" "}
                        {session.token_usage.cached_read_tokens.toLocaleString()}
                      </span>
                    )}
                  </div>
                </div>
              )}

              {session.session_cost && (
                <div className="mt-2 flex items-center justify-between border-t border-[var(--border-subtle)] pt-2 text-[11px]">
                  <span className="text-[var(--text-muted)]">会话累计费用</span>
                  <span className="font-mono font-semibold text-[var(--text-primary)]">
                    {session.session_cost.amount.toFixed(4)}{" "}
                    {session.session_cost.currency}
                  </span>
                </div>
              )}

              <button
                type="button"
                onClick={() => {
                  setCtxDetailOpen(false);
                  setAgentsModalOpen(true, session.agent_id);
                }}
                className="hmux-btn hmux-btn-md hmux-btn-secondary mt-3 w-full"
              >
                <IconSliders size={12} />
                <span>在 Agents 配置中调整窗口大小</span>
              </button>
            </div>
          )}
        </div>
      </div>

      {/* Non-blocking ACP initialization status banner */}
      {session.status === "starting" && (
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-indigo-500/30 bg-indigo-500/10 px-4 py-1.5 text-xs text-indigo-600 dark:text-indigo-300">
          <div className="flex items-center gap-2">
            <span className="h-2 w-2 animate-ping rounded-full bg-indigo-500" />
            <span>
              {session.origin === "loaded" ? (
                <>
                  正在通过 ACP 加载并回放历史会话记录 (<code>initialize</code> →{" "}
                  <code>session/load</code>)... 完成后可直接继续对话。
                </>
              ) : session.origin === "resumed" ? (
                <>
                  正在通过 ACP 恢复历史会话上下文 (<code>initialize</code> →{" "}
                  <code>session/resume</code>)... 完成后可直接继续对话。
                </>
              ) : (
                <>
                  正在后台初始化 ACP 会话 (<code>initialize</code> →{" "}
                  <code>session/new</code>)... 您可以提前输入指令，就绪后将自动发送。
                </>
              )}
            </span>
          </div>
          {session.pid && (
            <span className="shrink-0 font-mono text-[11px] opacity-80">
              PID {session.pid}
            </span>
          )}
        </div>
      )}

      {/* Sub-Agent Collaboration Fleet Strip (when parent session has child sessions) */}
      {childSessions.length > 0 && (
        <div className="flex shrink-0 items-center gap-2 overflow-x-auto border-b border-[var(--border-subtle)] bg-indigo-500/[0.05] px-4 py-1.5 text-xs">
          <span className="flex shrink-0 items-center gap-1 font-semibold text-indigo-600 dark:text-indigo-300">
            <IconNetwork size={13} />
            <span>协作子代理 ({childSessions.length}):</span>
          </span>

          <div className="flex items-center gap-1.5">
            {childSessions.map((child) => {
              const childPending = childPendingMap[child.tab_id] ?? 0;
              const isOpenInOtherPane =
                (pane === "primary" &&
                  splitMode &&
                  secondaryTabId === child.tab_id) ||
                (pane === "secondary" && activeTabId === child.tab_id);

              return (
                <div
                  key={child.tab_id}
                  className={`flex items-center gap-1.5 rounded-lg border px-2.5 py-1 transition-colors ${
                    isOpenInOtherPane
                      ? "border-indigo-500/50 bg-indigo-500/15"
                      : "border-[var(--border-default)] bg-[var(--bg-panel)]"
                  }`}
                >
                  <StatusDot status={child.status} size="sm" />
                  <button
                    type="button"
                    onClick={() => selectTab(child.tab_id, pane)}
                    className="font-medium text-[var(--text-primary)] hover:underline"
                  >
                    {child.agent_name}
                  </button>
                  <span className="text-[10px] text-[var(--text-muted)]">
                    ({child.sub_agent_mode ?? "read-only"}
                    {child.applied_session_mode ? ` · ACP:${child.applied_session_mode}` : ""})
                  </span>

                  {childPending > 0 && (
                    <button
                      type="button"
                      onClick={() => setApprovalCenterOpen(true)}
                      className="inline-flex items-center gap-0.5 rounded bg-amber-500 px-1.5 py-0.2 text-[10px] font-bold text-slate-950"
                    >
                      <IconShieldAlert size={10} />
                      <span>{childPending} 待批</span>
                    </button>
                  )}

                  {!isOpenInOtherPane && (
                    <button
                      type="button"
                      onClick={() => openInSplit(child.tab_id)}
                      className="ml-0.5 rounded p-0.5 text-indigo-500 hover:bg-indigo-500/15"
                      title="在副屏并列查看此子代理"
                    >
                      <IconColumns size={12} />
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Main Message Timeline */}
      <ChatStream
        items={timeline}
        session={session}
        onQuickPrompt={handleQuickPrompt}
      />

      {/* Floating Permission & Elicitation Bars */}
      <ElicitationBar tabId={session.tab_id} />
      <PermissionBar tabId={session.tab_id} />

      {/* Prompt Input Composer (isolated so typing never re-renders the stream) */}
      <SessionComposer ref={composerRef} session={session} pane={pane} />
    </section>
  );
});
SessionPane.displayName = "SessionPane";
