import React, { useEffect, useState } from "react";
import { useHub } from "../store/hubStore";
import type { CollaborationConfig } from "../types/protocol";
import {
  CollaborationConfigFields,
  buildCleanCollaborationConfig,
  initAllowedModelInputs,
} from "./CollaborationConfigFields";
import { IconNetwork, IconX } from "./Icons";

export const SessionCollaborationModal: React.FC = () => {
  const {
    state,
    setSessionCollabModalTabId,
    updateSessionCollaboration,
    saveProjectCollaboration,
    appendLocalAssistantMessage,
  } = useHub();

  const tabId = state.sessionCollabModalTabId;
  const session = tabId ? state.sessions[tabId] : undefined;

  const [draft, setDraft] = useState<CollaborationConfig>({
    enabled: false,
    allowedSubAgents: null,
    maxDepth: 1,
    maxFanOut: 3,
    maxIdleSubSessions: 6,
    subAgentMode: "read-only",
    agentModels: {},
  });
  const [allowedModelInputs, setAllowedModelInputs] = useState<
    Record<string, string>
  >({});
  const [alsoSaveProject, setAlsoSaveProject] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [savingProject, setSavingProject] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    if (!tabId || !session) return;
    const base = session.collaboration ?? {
      enabled: session.collaboration_enabled,
      allowedSubAgents: null,
      maxDepth: session.max_depth ?? 1,
      maxFanOut: 3,
      maxIdleSubSessions: 6,
      subAgentMode:
        session.sub_agent_mode === "read-write" ? "read-write" : "read-only",
      agentSessionModes: {},
      agentModels: {},
    };
    setDraft(base);
    setAllowedModelInputs(initAllowedModelInputs(base.agentModels));
    setAlsoSaveProject(false);
    setError(null);
    setNotice(null);
  }, [tabId, session?.tab_id]);

  if (!tabId || !session) return null;

  const mcpInjected = Boolean(
    session.mcp_injected ?? session.collaboration_enabled
  );
  const isChildSession = session.depth > 0;
  const canApplyLive =
    !isChildSession && (mcpInjected || !draft.enabled);

  const handleClose = () => {
    setSessionCollabModalTabId(null);
  };

  const handleApplyLive = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!canApplyLive) return;
    setSubmitting(true);
    setError(null);
    setNotice(null);
    try {
      const payload = buildCleanCollaborationConfig(draft);
      const updated = await updateSessionCollaboration(session.tab_id, payload);
      if (alsoSaveProject) {
        await saveProjectCollaboration(session.cwd, payload);
      }
      const allowedLabel = updated.collaboration?.allowedSubAgents
        ? updated.collaboration.allowedSubAgents.join(", ") || "(无)"
        : "全部合规 Agent";
      appendLocalAssistantMessage(
        session.tab_id,
        `已更新当前会话 Sub-Agent 协作配置：**${
          updated.collaboration_enabled ? "已启用" : "已暂停"
        }** · 模式 \`${
          updated.collaboration?.subAgentMode ?? "read-only"
        }\` · maxDepth=${updated.max_depth ?? 1} · maxFanOut=${
          updated.collaboration?.maxFanOut ?? 3
        } · 白名单: ${allowedLabel}${
          alsoSaveProject ? "（已同步保存至 `.agents/hub.json`）" : ""
        }`
      );
      setSessionCollabModalTabId(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleSaveProjectOnly = async () => {
    setSavingProject(true);
    setError(null);
    setNotice(null);
    try {
      const payload = buildCleanCollaborationConfig(draft);
      await saveProjectCollaboration(session.cwd, payload);
      setNotice("已写入项目 .agents/hub.json（新建或重载主会话将默认使用此配置）");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingProject(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--bg-backdrop)] p-4 backdrop-blur-xs"
      onClick={handleClose}
    >
      <form
        onSubmit={handleApplyLive}
        onClick={(e) => e.stopPropagation()}
        className="hmux-float flex max-h-[90vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border"
      >
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-4">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-indigo-500/15 text-indigo-600 dark:text-indigo-300">
              <IconNetwork size={16} />
            </div>
            <div>
              <h2 className="text-sm font-bold text-[var(--text-primary)]">
                编辑会话 Sub-Agent 协作配置
              </h2>
              <p className="font-mono text-[11px] text-[var(--text-muted)]">
                {session.agent_name} · {session.cwd}
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={handleClose}
            className="rounded-lg p-1.5 text-[var(--text-muted)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
          >
            <IconX size={16} />
          </button>
        </div>

        <div className="flex-1 space-y-3 overflow-y-auto px-5 py-4">
          <div
            className={`rounded-xl border px-3.5 py-2.5 text-xs ${
              mcpInjected
                ? "border-indigo-500/40 bg-indigo-500/12 text-indigo-800 dark:text-indigo-200"
                : "border-amber-500/40 bg-amber-500/12 text-amber-800 dark:text-amber-200"
            }`}
          >
            {mcpInjected ? (
              <>
                <div className="font-semibold">
                  Loopback MCP (`hmux`) 已在启动时注入当前主会话
                </div>
                <div className="mt-0.5 text-[11px] leading-relaxed opacity-95">
                  对授权白名单、权限上限 (`read-only` / `read-write`)、并发/驻留上限、模型白名单或“暂停/恢复委派”的修改会
                  <strong>立即生效</strong>，对后续子代理查询与委派立即生效。
                </div>
              </>
            ) : (
              <>
                <div className="font-semibold">
                  当前会话以“独立会话”启动，进程未挂载 Loopback MCP 工具
                </div>
                <div className="mt-0.5 text-[11px] leading-relaxed opacity-95">
                  ACP 协议仅在创建/恢复会话时声明 MCP 服务器，无法向已在运行的独立进程热注入 MCP。
                  您可以先将协作配置写入{" "}
                  <code className="font-mono font-semibold">.agents/hub.json</code>{" "}
                  （或开启参数），并在“新建/恢复会话”中启动新主会话生效。
                </div>
              </>
            )}
          </div>

          {isChildSession ? (
            <div className="rounded-xl border border-rose-500/40 bg-rose-500/12 px-3.5 py-2.5 text-xs text-rose-700 dark:text-rose-200">
              Sub-Agent 子会话 (Depth {session.depth}) 受安全隔离保护，不允许修改或提权父级协作策略。
            </div>
          ) : (
            <div className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] p-3.5">
              <CollaborationConfigFields
                value={draft}
                onChange={(next) => {
                  setDraft(next);
                  setError(null);
                }}
                agents={state.agents}
                allowedModelInputs={allowedModelInputs}
                onAllowedModelInputChange={(id, raw) =>
                  setAllowedModelInputs((prev) => ({ ...prev, [id]: raw }))
                }
                enableLabel={
                  mcpInjected
                    ? "允许当前会话委派 Sub-Agent（取消勾选可临时暂停委派）"
                    : "为项目配置启用 Sub-Agent MCP 注入（需新建会话生效）"
                }
                maxDepthNote={
                  mcpInjected
                    ? "注：maxDepth 调整会影响后续新派生的 D1+ 子代理是否继续注入 MCP（当前 D0 主会话工具始终可用）。"
                    : null
                }
              />
            </div>
          )}

          {!isChildSession && mcpInjected && (
            <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-[var(--text-secondary)]">
              <input
                type="checkbox"
                checked={alsoSaveProject}
                onChange={(e) => setAlsoSaveProject(e.target.checked)}
                className="h-3.5 w-3.5 rounded accent-indigo-600"
              />
              <span>
                同时写入工作区 <code className="font-mono">.agents/hub.json</code>
              </span>
            </label>
          )}

          {error && (
            <div className="rounded-xl border border-rose-500/40 bg-rose-500/12 px-3 py-2 text-xs text-rose-700 dark:text-rose-200">
              ⚠ {error}
            </div>
          )}
          {notice && (
            <div className="rounded-xl border border-emerald-500/40 bg-emerald-500/12 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200">
              ✓ {notice}
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] bg-[var(--bg-panel)] px-5 py-3">
          {!isChildSession ? (
            <button
              type="button"
              disabled={savingProject || submitting}
              onClick={() => void handleSaveProjectOnly()}
              className="rounded-xl border border-indigo-500/45 bg-indigo-500/12 px-3 py-1.5 text-xs font-semibold text-indigo-700 hover:bg-indigo-500/20 disabled:opacity-45 dark:text-indigo-200"
            >
              {savingProject ? "保存中..." : "仅保存到 .agents/hub.json"}
            </button>
          ) : (
            <span />
          )}

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleClose}
              className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-3.5 py-1.5 text-xs font-medium text-[var(--text-primary)] hover:bg-[var(--bg-surface-hover)]"
            >
              取消
            </button>
            {!isChildSession && (
              <button
                type="submit"
                disabled={submitting || !canApplyLive}
                title={
                  !canApplyLive
                    ? "当前会话未注入 Loopback MCP，无法热启用；可点击左侧“保存到 .agents/hub.json”后新建会话"
                    : "立即应用到当前运行中的会话"
                }
                className="rounded-xl bg-indigo-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:cursor-not-allowed disabled:opacity-45"
              >
                {submitting ? "应用中..." : "应用到当前会话"}
              </button>
            )}
          </div>
        </div>
      </form>
    </div>
  );
};
