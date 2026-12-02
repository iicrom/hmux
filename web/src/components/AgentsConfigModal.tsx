import React, { useEffect, useMemo, useState } from "react";
import { useHub } from "../store/hubStore";
import type {
  AgentInfo,
  AgentQuotaConfig,
  AgentQuotaSnapshot,
  ProbeAgentModesResponse,
  SubAgentModeMapping,
  SubAgentModelConfig,
} from "../types/protocol";
import { QuotaBucketRow } from "./QuotaOverviewModal";
import {
  IconCheck,
  IconCpu,
  IconGauge,
  IconPlus,
  IconRefresh,
  IconShieldAlert,
  IconSliders,
  IconSparkles,
  IconTrash,
  IconX,
} from "./Icons";
import { findModelOption, flattenSelectOptions } from "./SessionConfigBar";
import { formatContextSize, parseModelList } from "../utils/agentFormat";

export { formatContextSize, parseModelList } from "../utils/agentFormat";

function isAntigravityLike(id: string, command: string): boolean {
  const i = id.trim().toLowerCase();
  if (i === "agy" || i === "antigravity") return true;
  const stem = command.trim().split(/[/\\]/).pop()?.replace(/\.[^.]+$/, "").toLowerCase() ?? "";
  return stem === "agy" || stem === "antigravity" || stem === "antigravity-cli";
}

const SUB_AGENT_MODE_PRESETS: Array<{ label: string; readOnly: string; readWrite: string }> = [
  { label: "Claude", readOnly: "plan", readWrite: "acceptEdits" },
  { label: "Codex", readOnly: "read-only", readWrite: "auto" },
  { label: "OpenCode", readOnly: "plan", readWrite: "build" },
];

interface EnvRow {
  key: string;
  value: string;
}

const CONTEXT_WINDOW_PRESETS = [
  { label: "128K", value: 128_000 },
  { label: "200K", value: 200_000 },
  { label: "256K", value: 256_000 },
  { label: "1M", value: 1_000_000 },
];

function splitArgs(raw: string): string[] {
  const result: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw[i];
    if (quote) {
      if (ch === quote) {
        quote = null;
      } else {
        current += ch;
      }
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (/\s/.test(ch)) {
      if (current.length > 0) {
        result.push(current);
        current = "";
      }
    } else {
      current += ch;
    }
  }
  if (current.length > 0) {
    result.push(current);
  }
  return result;
}

function joinArgs(args?: string[]): string {
  if (!args || args.length === 0) return "";
  return args
    .map((a) => (/\s/.test(a) ? `"${a}"` : a))
    .join(" ");
}

function slugifyAgentId(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 32);
}

export const AgentsConfigModal: React.FC = () => {
  const {
    state,
    setAgentsModalOpen,
    setNewModalOpen,
    addAgent,
    updateAgent,
    deleteAgent,
    probeAgentModes,
    testAgentQuota,
  } = useHub();

  // "new" means creating a brand new agent; otherwise holds the selected agent id
  const [mode, setMode] = useState<"new" | string>("new");
  const [id, setId] = useState("");
  const [idTouched, setIdTouched] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [command, setCommand] = useState("");
  const [argsText, setArgsText] = useState("");
  const [contextWindowText, setContextWindowText] = useState("200000");
  const [envRows, setEnvRows] = useState<EnvRow[]>([]);
  const [allowAsSubAgent, setAllowAsSubAgent] = useState(true);
  const [allowSubTouched, setAllowSubTouched] = useState(false);
  const [readOnlyMode, setReadOnlyMode] = useState("");
  const [readWriteMode, setReadWriteMode] = useState("");
  const [subDefaultModel, setSubDefaultModel] = useState("");
  const [subAllowedModelsText, setSubAllowedModelsText] = useState("");
  const [probingModes, setProbingModes] = useState(false);
  const [probeResult, setProbeResult] = useState<ProbeAgentModesResponse | null>(null);
  const [probeError, setProbeError] = useState<string | null>(null);

  const [quotaExpanded, setQuotaExpanded] = useState(false);
  const [quotaCommand, setQuotaCommand] = useState("");
  const [quotaArgsText, setQuotaArgsText] = useState("");
  const [quotaTimeoutText, setQuotaTimeoutText] = useState("10000");
  const [quotaCacheTtlText, setQuotaCacheTtlText] = useState("60");
  const [quotaEnvRows, setQuotaEnvRows] = useState<EnvRow[]>([]);
  const [testingQuota, setTestingQuota] = useState(false);
  const [quotaTestResult, setQuotaTestResult] = useState<AgentQuotaSnapshot | null>(null);
  const [quotaTestError, setQuotaTestError] = useState<string | null>(null);

  const [saving, setSaving] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const loadAgentIntoForm = (agent: AgentInfo) => {
    setMode(agent.id);
    setId(agent.id);
    setIdTouched(true);
    setName(agent.name);
    setDescription(agent.description ?? "");
    setCommand(agent.command);
    setArgsText(joinArgs(agent.args));
    setContextWindowText(
      agent.context_window && agent.context_window > 0
        ? String(agent.context_window)
        : ""
    );
    setAllowAsSubAgent(
      agent.allow_as_sub_agent ?? !isAntigravityLike(agent.id, agent.command)
    );
    setAllowSubTouched(true);
    setReadOnlyMode(agent.sub_agent_modes?.readOnly ?? "");
    setReadWriteMode(agent.sub_agent_modes?.readWrite ?? "");
    setSubDefaultModel(agent.sub_agent_models?.defaultModel ?? "");
    setSubAllowedModelsText((agent.sub_agent_models?.allowedModels ?? []).join(", "));
    setProbeResult(null);
    setProbeError(null);
    setQuotaCommand(agent.quota?.command ?? "");
    setQuotaArgsText(joinArgs(agent.quota?.args));
    setQuotaTimeoutText(
      agent.quota?.timeout_ms != null ? String(agent.quota.timeout_ms) : "10000"
    );
    setQuotaCacheTtlText(
      agent.quota?.cache_ttl_secs != null ? String(agent.quota.cache_ttl_secs) : "60"
    );
    setQuotaEnvRows(
      Object.entries(agent.quota?.env ?? {}).map(([key, value]) => ({ key, value }))
    );
    setQuotaExpanded(Boolean(agent.quota?.command));
    setQuotaTestResult(null);
    setQuotaTestError(null);
    const entries = Object.entries(agent.env ?? {}).map(([key, value]) => ({
      key,
      value,
    }));
    setEnvRows(entries);
    setConfirmDelete(false);
    setError(null);
    setNotice(null);
  };

  const resetToNewForm = () => {
    setMode("new");
    setId("");
    setIdTouched(false);
    setName("");
    setDescription("");
    setCommand("");
    setArgsText("");
    setContextWindowText("200000");
    setAllowAsSubAgent(true);
    setAllowSubTouched(false);
    setReadOnlyMode("");
    setReadWriteMode("");
    setSubDefaultModel("");
    setSubAllowedModelsText("");
    setProbeResult(null);
    setProbeError(null);
    setQuotaCommand("");
    setQuotaArgsText("");
    setQuotaTimeoutText("10000");
    setQuotaCacheTtlText("60");
    setQuotaEnvRows([]);
    setQuotaExpanded(false);
    setQuotaTestResult(null);
    setQuotaTestError(null);
    setEnvRows([]);
    setConfirmDelete(false);
    setError(null);
    setNotice(null);
  };

  useEffect(() => {
    if (!state.agentsModalOpen) return;
    if (state.agents.length > 0) {
      const targetAgent =
        (state.agentsModalInitialAgentId
          ? state.agents.find((a) => a.id === state.agentsModalInitialAgentId)
          : undefined) ?? state.agents[0];
      loadAgentIntoForm(targetAgent);
    } else {
      resetToNewForm();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state.agentsModalOpen, state.agentsModalInitialAgentId]);

  useEffect(() => {
    if (!state.agentsModalOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setAgentsModalOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [state.agentsModalOpen, setAgentsModalOpen]);

  const selectedAgent = useMemo(
    () => (mode === "new" ? null : state.agents.find((a) => a.id === mode) ?? null),
    [mode, state.agents]
  );

  const isCreating = mode === "new";
  const isCurrentAntigravity = isAntigravityLike(id, command);
  const parsedAllowedModels = useMemo(
    () => parseModelList(subAllowedModelsText),
    [subAllowedModelsText]
  );
  const probedModels = useMemo(() => {
    const opt = findModelOption(probeResult?.config_options);
    return opt ? flattenSelectOptions(opt.options) : [];
  }, [probeResult]);

  useEffect(() => {
    if (!state.agentsModalOpen || !isCreating || allowSubTouched) return;
    setAllowAsSubAgent(!isAntigravityLike(id, command));
  }, [state.agentsModalOpen, isCreating, allowSubTouched, id, command]);

  if (!state.agentsModalOpen) return null;

  const handleNameChange = (val: string) => {
    setName(val);
    if (isCreating && !idTouched) {
      setId(slugifyAgentId(val));
    }
  };

  const buildDraftQuotaConfig = (): { config: AgentQuotaConfig | null; error?: string } => {
    const cmd = quotaCommand.trim();
    const args = splitArgs(quotaArgsText);
    const qEnv: Record<string, string> = {};
    for (const row of quotaEnvRows) {
      const k = row.key.trim();
      if (k) qEnv[k] = row.value;
    }
    if (!cmd) {
      if (args.length > 0 || Object.keys(qEnv).length > 0) {
        return { config: null, error: "已填写额度命令参数或环境变量，请补充额度查询命令" };
      }
      return { config: null };
    }
    let timeoutMs: number | null = null;
    if (quotaTimeoutText.trim()) {
      const n = Number(quotaTimeoutText.trim());
      if (!Number.isFinite(n) || n < 1000 || n > 60000 || !Number.isInteger(n)) {
        return { config: null, error: "额度查询超时须为 1000 ~ 60000 之间的整数（毫秒）" };
      }
      timeoutMs = n;
    }
    let cacheTtlSecs: number | null = null;
    if (quotaCacheTtlText.trim()) {
      const n = Number(quotaCacheTtlText.trim());
      if (!Number.isFinite(n) || n < 0 || n > 3600 || !Number.isInteger(n)) {
        return { config: null, error: "额度缓存 TTL 须为 0 ~ 3600 之间的整数（秒）" };
      }
      cacheTtlSecs = n;
    }
    return {
      config: {
        command: cmd,
        args,
        env: qEnv,
        timeout_ms: timeoutMs,
        cache_ttl_secs: cacheTtlSecs,
      },
    };
  };

  const handleTestQuota = async () => {
    setQuotaTestError(null);
    setQuotaTestResult(null);
    const built = buildDraftQuotaConfig();
    if (built.error) {
      setQuotaTestError(built.error);
      return;
    }
    if (!built.config) {
      setQuotaTestError("请先填写额度查询命令后再测试");
      return;
    }
    const envObj: Record<string, string> = {};
    for (const row of envRows) {
      const k = row.key.trim();
      if (k) envObj[k] = row.value;
    }
    setTestingQuota(true);
    try {
      const snap = await testAgentQuota({
        agent_id: id.trim() || null,
        agent_name: name.trim() || null,
        agent_command: command.trim() || null,
        agent_env: envObj,
        quota: built.config,
      });
      setQuotaTestResult(snap);
    } catch (err) {
      setQuotaTestError(err instanceof Error ? err.message : String(err));
    } finally {
      setTestingQuota(false);
    }
  };

  const handleProbeModes = async () => {
    if (isCreating) return;
    setProbingModes(true);
    setProbeError(null);
    try {
      const resp = await probeAgentModes(mode);
      setProbeResult(resp);
    } catch (err) {
      setProbeError(err instanceof Error ? err.message : String(err));
    } finally {
      setProbingModes(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);

    const trimmedId = id.trim();
    const trimmedName = name.trim();
    const trimmedCommand = command.trim();

    if (!trimmedId) {
      setError("请输入 Agent ID（仅支持英文字母、数字、- 和 _）");
      return;
    }
    if (!/^[a-zA-Z0-9_-]+$/.test(trimmedId)) {
      setError("Agent ID 仅支持英文字母、数字、短横线 (-) 和下划线 (_)");
      return;
    }
    if (!trimmedName) {
      setError("请输入显示名称");
      return;
    }
    if (!trimmedCommand) {
      setError("请输入可执行命令或绝对路径");
      return;
    }

    let parsedContextWindow: number | null = null;
    const cwTrimmed = contextWindowText.trim();
    if (cwTrimmed.length > 0) {
      const n = Number(cwTrimmed);
      if (!Number.isFinite(n) || n <= 0 || !Number.isInteger(n)) {
        setError("Context Window 必须为正整数（Token 数量）或留空");
        return;
      }
      parsedContextWindow = n;
    }

    const envObj: Record<string, string> = {};
    for (const row of envRows) {
      const k = row.key.trim();
      if (k) {
        envObj[k] = row.value;
      }
    }

    const roMode = readOnlyMode.trim();
    const rwMode = readWriteMode.trim();
    const subAgentModes: SubAgentModeMapping = {
      readOnly: roMode || null,
      readWrite: rwMode || null,
    };

    const defModel = subDefaultModel.trim();
    const allowedList = parseModelList(subAllowedModelsText);
    if (
      defModel &&
      allowedList.length > 0 &&
      !allowedList.some((m) => m.toLowerCase() === defModel.toLowerCase())
    ) {
      setError("Sub-Agent 默认模型必须包含在可用模型白名单内");
      return;
    }
    const subAgentModels: SubAgentModelConfig = {
      defaultModel: defModel || null,
      allowedModels: allowedList.length > 0 ? allowedList : null,
    };

    const quotaBuilt = buildDraftQuotaConfig();
    if (quotaBuilt.error) {
      setError(quotaBuilt.error);
      return;
    }

    const payload = {
      id: trimmedId,
      name: trimmedName,
      description: description.trim(),
      command: trimmedCommand,
      args: splitArgs(argsText),
      env: envObj,
      context_window: parsedContextWindow,
      allow_as_sub_agent: allowAsSubAgent,
      sub_agent_modes: subAgentModes,
      sub_agent_models: subAgentModels,
      quota: quotaBuilt.config,
    };

    setSaving(true);
    try {
      if (isCreating) {
        const created = await addAgent(payload);
        loadAgentIntoForm(created);
        setNotice(`已添加 Agent「${created.name}」并持久化到 agents.json`);
      } else {
        const updated = await updateAgent(mode, payload);
        loadAgentIntoForm(updated);
        setNotice(`已保存「${updated.name}」配置并同步到 agents.json`);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (isCreating) return;
    setError(null);
    setNotice(null);
    setSaving(true);
    try {
      const deletedId = mode;
      await deleteAgent(deletedId);
      const remaining = state.agents.filter((a) => a.id !== deletedId);
      if (remaining.length > 0) {
        loadAgentIntoForm(remaining[0]);
      } else {
        resetToNewForm();
      }
      setNotice(`已删除 Agent「${deletedId}」`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
      setConfirmDelete(false);
    }
  };

  return (
    <div
      onClick={() => setAgentsModalOpen(false)}
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--bg-backdrop)] p-4 backdrop-blur-xs"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="hmux-float flex max-h-[88vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border"
      >
        {/* Modal Header */}
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <span className="flex h-8 w-8 items-center justify-center rounded-xl bg-indigo-500/15 text-indigo-500">
              <IconSliders size={16} />
            </span>
            <div>
              <h2 className="text-sm font-bold text-[var(--text-primary)]">
                Agents 配置管理
              </h2>
              <p className="text-[11px] text-[var(--text-muted)]">
                新增、编辑或移除本地 ACP 编程 Agent，配置将实时写入{" "}
                <code className="font-mono">~/.hmux/agents.json</code>
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setAgentsModalOpen(false)}
            className="rounded-lg p-1.5 text-[var(--text-muted)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
          >
            <IconX size={16} />
          </button>
        </div>

        {/* Body: Left Agent List + Right Form */}
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden md:flex-row">
          {/* Left Master List */}
          <div className="flex w-full shrink-0 flex-col border-b border-[var(--border-subtle)] bg-[var(--bg-panel-alt)] md:w-72 md:border-r md:border-b-0">
            <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-3.5 py-2.5">
              <span className="text-xs font-semibold text-[var(--text-secondary)]">
                已注册 ({state.agents.length})
              </span>
              <button
                type="button"
                onClick={resetToNewForm}
                className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium transition-colors ${
                  isCreating
                    ? "bg-indigo-600 text-white shadow-xs"
                    : "bg-indigo-500/15 text-indigo-600 hover:bg-indigo-500/25 dark:text-indigo-300"
                }`}
              >
                <IconPlus size={13} />
                <span>添加 Agent</span>
              </button>
            </div>

            <div className="max-h-48 flex-1 space-y-1.5 overflow-y-auto p-2.5 md:max-h-none">
              {state.agents.length === 0 ? (
                <div className="rounded-xl border border-dashed border-[var(--border-default)] p-4 text-center text-xs text-[var(--text-muted)]">
                  暂无已配置的 Agent，点击上方「添加 Agent」新建
                </div>
              ) : (
                state.agents.map((a) => {
                  const active = mode === a.id;
                  const installed = a.installed !== false;
                  return (
                    <button
                      key={a.id}
                      type="button"
                      onClick={() => loadAgentIntoForm(a)}
                      className={`w-full rounded-xl border p-2.5 text-left transition-all ${
                        active
                          ? "border-indigo-500 bg-[var(--bg-active)] ring-1 ring-indigo-500/40"
                          : "border-[var(--border-default)] bg-[var(--bg-panel)] hover:border-[var(--border-strong)]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-1.5">
                        <span className="truncate text-xs font-bold text-[var(--text-primary)]">
                          {a.name}
                        </span>
                        <span
                          className={`shrink-0 rounded px-1.5 py-0.2 text-[10px] font-medium ${
                            installed
                              ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                              : "bg-amber-500/15 text-amber-600 dark:text-amber-300"
                          }`}
                        >
                          {installed ? "已就绪" : "未安装"}
                        </span>
                      </div>
                      <div className="mt-1 flex flex-wrap items-center gap-1.5">
                        <span className="rounded bg-[var(--bg-surface)] px-1.5 py-0.2 font-mono text-[10px] text-[var(--text-muted)]">
                          {a.id}
                        </span>
                        {a.allow_as_sub_agent === false && (
                          <span className="rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] font-medium text-amber-600 dark:text-amber-300">
                            禁子代理
                          </span>
                        )}
                        {(a.sub_agent_models?.defaultModel ||
                          (a.sub_agent_models?.allowedModels?.length ?? 0) > 0) && (
                          <span
                            className="rounded bg-emerald-500/10 px-1.5 py-0.2 font-mono text-[10px] text-emerald-600 dark:text-emerald-300"
                            title={`默认模型: ${a.sub_agent_models?.defaultModel ?? "未指定"} | 白名单: ${
                              a.sub_agent_models?.allowedModels?.join(", ") ?? "未限制"
                            }`}
                          >
                            {a.sub_agent_models?.defaultModel
                              ? `模型:${a.sub_agent_models.defaultModel}`
                              : `白名单:${a.sub_agent_models?.allowedModels?.length ?? 0}`}
                          </span>
                        )}
                        {a.context_window && a.context_window > 0 && (
                          <span className="inline-flex items-center gap-0.5 rounded bg-indigo-500/10 px-1.5 py-0.2 font-mono text-[10px] text-indigo-600 dark:text-indigo-300">
                            <IconGauge size={10} />
                            <span>{formatContextSize(a.context_window)}</span>
                          </span>
                        )}
                      </div>
                      <div className="mt-1 truncate font-mono text-[10px] text-[var(--text-muted)]">
                        {a.command} {joinArgs(a.args)}
                      </div>
                    </button>
                  );
                })
              )}
            </div>
          </div>

          {/* Right Form Editor */}
          <form
            onSubmit={(e) => void handleSubmit(e)}
            className="flex min-h-0 flex-1 flex-col overflow-y-auto p-5"
          >
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <IconCpu size={15} className="text-indigo-500" />
                <h3 className="text-sm font-bold text-[var(--text-primary)]">
                  {isCreating ? "添加新的 ACP Agent" : `编辑 Agent: ${selectedAgent?.name ?? mode}`}
                </h3>
              </div>

              {!isCreating && selectedAgent && (
                <div className="flex items-center gap-1.5 text-[11px]">
                  {selectedAgent.installed !== false ? (
                    <span className="inline-flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 font-medium text-emerald-600 dark:text-emerald-300">
                      <IconCheck size={11} />
                      <span>已找到: {selectedAgent.resolved_path ?? selectedAgent.command}</span>
                    </span>
                  ) : (
                    <span className="rounded-full border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 font-medium text-amber-600 dark:text-amber-300">
                      未在 PATH 中找到命令: {selectedAgent.command}
                    </span>
                  )}
                </div>
              )}
            </div>

            <div className="space-y-3.5 text-xs">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                    显示名称 *
                  </label>
                  <input
                    type="text"
                    value={name}
                    onChange={(e) => handleNameChange(e.target.value)}
                    placeholder="例如: OpenCode / Gemini CLI"
                    className="hmux-input w-full rounded-xl border px-3 py-2 text-xs"
                  />
                </div>

                <div>
                  <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                    Agent ID *{" "}
                    <span className="font-normal text-[var(--text-muted)]">
                      ({isCreating ? "唯一标识" : "不可修改"})
                    </span>
                  </label>
                  <input
                    type="text"
                    value={id}
                    disabled={!isCreating}
                    onChange={(e) => {
                      setIdTouched(true);
                      setId(e.target.value);
                    }}
                    placeholder="例如: opencode"
                    className="hmux-input w-full rounded-xl border px-3 py-2 font-mono text-xs disabled:opacity-60"
                  />
                </div>
              </div>

              <div>
                <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                  描述说明
                </label>
                <input
                  type="text"
                  value={description}
                  onChange={(e) => setDescription(e.target.value)}
                  placeholder="简要描述该 Agent 的擅长领域，也会展示在协作 subagent 列表"
                  className="hmux-input w-full rounded-xl border px-3 py-2 text-xs"
                />
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                <div className="sm:col-span-2">
                  <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                    可执行命令 / 绝对路径 *
                  </label>
                  <input
                    type="text"
                    value={command}
                    onChange={(e) => setCommand(e.target.value)}
                    placeholder="例如: opencode 或 /usr/local/bin/claude-agent-acp"
                    className="hmux-input w-full rounded-xl border px-3 py-2 font-mono text-xs"
                  />
                </div>

                <div>
                  <label className="mb-1 block font-semibold text-[var(--text-secondary)]">
                    启动参数 (Args)
                  </label>
                  <input
                    type="text"
                    value={argsText}
                    onChange={(e) => setArgsText(e.target.value)}
                    placeholder="例如: acp --stdio"
                    className="hmux-input w-full rounded-xl border px-3 py-2 font-mono text-xs"
                  />
                </div>
              </div>

              {/* Context Window Configuration */}
              <div>
                <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
                  <label className="flex items-center gap-1.5 font-semibold text-[var(--text-secondary)]">
                    <IconGauge size={13} className="text-indigo-500" />
                    <span>Context Window 大小 (Tokens)</span>
                  </label>
                  <div className="flex flex-wrap items-center gap-1">
                    {CONTEXT_WINDOW_PRESETS.map((preset) => (
                      <button
                        key={preset.value}
                        type="button"
                        onClick={() => setContextWindowText(String(preset.value))}
                        className={`rounded-md border px-2 py-0.5 font-mono text-[10px] transition-colors ${
                          contextWindowText === String(preset.value)
                            ? "border-indigo-500 bg-indigo-500/15 font-semibold text-indigo-600 dark:text-indigo-300"
                            : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        {preset.label}
                      </button>
                    ))}
                    <button
                      type="button"
                      onClick={() => setContextWindowText("")}
                      className="rounded-md border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[10px] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                    >
                      自动
                    </button>
                  </div>
                </div>
                <input
                  type="number"
                  min={1000}
                  step={1000}
                  value={contextWindowText}
                  onChange={(e) => setContextWindowText(e.target.value)}
                  placeholder="留空则优先采用 ACP 协议实时返回的 Context Window"
                  className="hmux-input w-full rounded-xl border px-3 py-2 font-mono text-xs"
                />
                <p className="mt-1 text-[11px] text-[var(--text-muted)]">
                  会话中将结合此上限与 ACP <code className="font-mono">usage_update</code>{" "}
                  实时展示上下文占用进度条。
                </p>
              </div>

              {/* Sub-Agent Collaboration, Mode Mapping & Model Policy */}
              <div className="space-y-3 rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel-alt)] p-3.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 font-semibold text-[var(--text-primary)]">
                    <IconSparkles size={13} className="text-indigo-500" />
                    <span>Sub-Agent 协作权限、Mode 映射与模型策略</span>
                  </div>
                  {!isCreating && (
                    <button
                      type="button"
                      disabled={probingModes}
                      onClick={() => void handleProbeModes()}
                      className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/40 bg-indigo-500/10 px-2.5 py-1 text-[11px] font-medium text-indigo-600 transition-colors hover:bg-indigo-500/20 disabled:opacity-50 dark:text-indigo-300"
                    >
                      <IconRefresh size={11} className={probingModes ? "animate-spin" : ""} />
                      <span>{probingModes ? "探测中..." : "探测 Mode 与模型"}</span>
                    </button>
                  )}
                </div>

                <label className="flex cursor-pointer items-start gap-2 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] p-2.5">
                  <input
                    type="checkbox"
                    checked={allowAsSubAgent}
                    onChange={(e) => {
                      setAllowSubTouched(true);
                      setAllowAsSubAgent(e.target.checked);
                    }}
                    className="mt-0.5 h-3.5 w-3.5 rounded accent-indigo-600"
                  />
                  <div className="text-[11px] leading-relaxed">
                    <div className="font-semibold text-[var(--text-primary)]">
                      允许被其他 Agent 作为 Sub-Agent 委派调用 (allow_as_sub_agent)
                    </div>
                    <div className="text-[var(--text-muted)]">
                      关闭后该 Agent 仍可由用户手动启动作为主会话，但不会出现在子代理{" "}
                      <code className="font-mono">list_agents</code> 中，也不会接受自动委派。
                    </div>
                  </div>
                </label>

                {isCurrentAntigravity && (
                  <div className="flex items-start gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-700 dark:text-amber-300">
                    <IconShieldAlert size={15} className="mt-0.5 shrink-0" />
                    <div>
                      <strong>Antigravity 合规提示：</strong>{" "}
                      {allowAsSubAgent
                        ? "您已手动允许 Antigravity (agy) 作为 Sub-Agent 调用，请自行确认符合相关平台用户协议与条款限制。"
                        : "为防止违反平台用户协议，Antigravity (agy) 默认禁止作为 Sub-Agent 使用；作为用户直接启动的主会话 (Depth 0) 不受影响。"}
                    </div>
                  </div>
                )}

                <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                  <div>
                    <label className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
                      只读映射 ACP Mode (readOnly)
                    </label>
                    <input
                      type="text"
                      value={readOnlyMode}
                      onChange={(e) => setReadOnlyMode(e.target.value)}
                      placeholder="例如 plan / read-only"
                      className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
                      读写映射 ACP Mode (readWrite)
                    </label>
                    <input
                      type="text"
                      value={readWriteMode}
                      onChange={(e) => setReadWriteMode(e.target.value)}
                      placeholder="例如 acceptEdits / auto / build"
                      className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                    />
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                  <span className="text-[var(--text-muted)]">常用预设:</span>
                  {SUB_AGENT_MODE_PRESETS.map((p) => (
                    <button
                      key={p.label}
                      type="button"
                      onClick={() => {
                        setReadOnlyMode(p.readOnly);
                        setReadWriteMode(p.readWrite);
                      }}
                      className="rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 font-mono text-[var(--text-secondary)] hover:border-indigo-500/40 hover:text-[var(--text-primary)]"
                    >
                      {p.label}: {p.readOnly} / {p.readWrite}
                    </button>
                  ))}
                  <button
                    type="button"
                    onClick={() => {
                      setReadOnlyMode("");
                      setReadWriteMode("");
                    }}
                    className="rounded border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  >
                    清空 (回退人工审批)
                  </button>
                </div>

                {/* Sub-Agent Model Whitelist & Default Model */}
                <div className="space-y-2 border-t border-[var(--border-subtle)] pt-2.5">
                  <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                    <div>
                      <label className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
                        Sub-Agent 默认模型 (defaultModel)
                      </label>
                      <input
                        type="text"
                        value={subDefaultModel}
                        onChange={(e) => setSubDefaultModel(e.target.value)}
                        placeholder="留空则跟随 Agent 自身默认模型"
                        className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                      />
                    </div>
                    <div>
                      <div className="mb-1 flex items-center justify-between">
                        <label className="text-[11px] font-medium text-[var(--text-secondary)]">
                          Sub-Agent 可用模型白名单 (allowedModels)
                        </label>
                        {(subDefaultModel.trim() || parsedAllowedModels.length > 0) && (
                          <button
                            type="button"
                            onClick={() => {
                              setSubDefaultModel("");
                              setSubAllowedModelsText("");
                            }}
                            className="text-[10px] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                          >
                            清空模型策略
                          </button>
                        )}
                      </div>
                      <input
                        type="text"
                        value={subAllowedModelsText}
                        onChange={(e) => setSubAllowedModelsText(e.target.value)}
                        placeholder="逗号分隔，如 claude-sonnet-4, gpt-5-codex (留空不限制)"
                        className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                      />
                    </div>
                  </div>
                  {parsedAllowedModels.length > 0 && (
                    <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                      <span className="text-[var(--text-muted)]">已设白名单:</span>
                      {parsedAllowedModels.map((m) => {
                        const isDef = subDefaultModel.trim().toLowerCase() === m.toLowerCase();
                        return (
                          <span
                            key={m}
                            className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 font-mono ${
                              isDef
                                ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-600 dark:text-indigo-300"
                                : "border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-secondary)]"
                            }`}
                          >
                            <button
                              type="button"
                              onClick={() => setSubDefaultModel(m)}
                              title="点击设为 Sub-Agent 默认模型"
                              className="hover:underline"
                            >
                              {m}
                              {isDef ? " (默认)" : ""}
                            </button>
                            <button
                              type="button"
                              onClick={() =>
                                setSubAllowedModelsText(
                                  parsedAllowedModels.filter((x) => x !== m).join(", ")
                                )
                              }
                              title="从白名单移除"
                              className="text-[var(--text-muted)] hover:text-rose-500"
                            >
                              ×
                            </button>
                          </span>
                        );
                      })}
                    </div>
                  )}
                </div>

                {probeError && (
                  <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-500">
                    探测失败: {probeError}
                  </div>
                )}

                {probeResult && (
                  <div className="space-y-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-2.5 text-[11px]">
                    <div className="font-medium text-[var(--text-secondary)]">
                      探测结果 (点击填入只读 / 读写映射与 Sub-Agent 模型策略):
                    </div>
                    {probeResult.session_modes?.available_modes?.length ? (
                      <div className="flex flex-wrap gap-1.5">
                        {probeResult.session_modes.available_modes.map((m) => (
                          <div
                            key={m.id}
                            className="inline-flex items-center gap-1 rounded border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-0.5"
                            title={m.description ?? m.name}
                          >
                            <span className="font-mono font-semibold text-[var(--text-primary)]">
                              {m.id}
                            </span>
                            <button
                              type="button"
                              onClick={() => setReadOnlyMode(m.id)}
                              className="rounded bg-indigo-500/15 px-1 text-[10px] text-indigo-600 hover:bg-indigo-500/25 dark:text-indigo-300"
                            >
                              设为只读
                            </button>
                            <button
                              type="button"
                              onClick={() => setReadWriteMode(m.id)}
                              className="rounded bg-emerald-500/15 px-1 text-[10px] text-emerald-600 hover:bg-emerald-500/25 dark:text-emerald-300"
                            >
                              设为读写
                            </button>
                          </div>
                        ))}
                      </div>
                    ) : (
                      <div className="text-[var(--text-muted)]">
                        该 Agent 未在 ACP Session 初始化中返回 `modes` 列表；Sub-Agent 将自动回退标准权限审批流。
                      </div>
                    )}

                    {probedModels.length > 0 && (
                      <div className="space-y-1 border-t border-[var(--border-subtle)] pt-2">
                        <div className="text-[10px] font-medium text-[var(--text-secondary)]">
                          可用模型 ({probedModels.length} 项):
                        </div>
                        <div className="flex flex-wrap gap-1.5">
                          {probedModels.map((m) => {
                            const inWhitelist = parsedAllowedModels.some(
                              (w) => w.toLowerCase() === m.value.toLowerCase()
                            );
                            const isDefault =
                              subDefaultModel.trim().toLowerCase() === m.value.toLowerCase();
                            return (
                              <div
                                key={m.value}
                                className="inline-flex items-center gap-1 rounded border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-0.5"
                                title={m.description ?? m.name}
                              >
                                <span className="font-mono font-semibold text-[var(--text-primary)]">
                                  {m.value}
                                </span>
                                <button
                                  type="button"
                                  onClick={() => {
                                    setSubDefaultModel(m.value);
                                    if (parsedAllowedModels.length > 0 && !inWhitelist) {
                                      setSubAllowedModelsText(
                                        [...parsedAllowedModels, m.value].join(", ")
                                      );
                                    }
                                  }}
                                  className={`rounded px-1 text-[10px] ${
                                    isDefault
                                      ? "bg-indigo-600 text-white"
                                      : "bg-indigo-500/15 text-indigo-600 hover:bg-indigo-500/25 dark:text-indigo-300"
                                  }`}
                                >
                                  {isDefault ? "默认" : "设为默认"}
                                </button>
                                <button
                                  type="button"
                                  onClick={() => {
                                    const next = inWhitelist
                                      ? parsedAllowedModels.filter(
                                          (w) => w.toLowerCase() !== m.value.toLowerCase()
                                        )
                                      : [...parsedAllowedModels, m.value];
                                    setSubAllowedModelsText(next.join(", "));
                                  }}
                                  className={`rounded px-1 text-[10px] ${
                                    inWhitelist
                                      ? "bg-emerald-600 text-white"
                                      : "bg-emerald-500/15 text-emerald-600 hover:bg-emerald-500/25 dark:text-emerald-300"
                                  }`}
                                >
                                  {inWhitelist ? "✓ 白名单" : "+ 白名单"}
                                </button>
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </div>

              {/* Environment Variables */}
              <div>
                <div className="mb-1.5 flex items-center justify-between">
                  <label className="font-semibold text-[var(--text-secondary)]">
                    环境变量 (Env)
                  </label>
                  <button
                    type="button"
                    onClick={() => setEnvRows((rows) => [...rows, { key: "", value: "" }])}
                    className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                  >
                    <IconPlus size={11} />
                    <span>添加变量</span>
                  </button>
                </div>

                {envRows.length === 0 ? (
                  <div className="rounded-xl border border-dashed border-[var(--border-subtle)] px-3 py-2 text-[11px] text-[var(--text-muted)]">
                    未配置额外环境变量（系统代理与 Loopback MCP 变量会自动注入）
                  </div>
                ) : (
                  <div className="space-y-1.5">
                    {envRows.map((row, idx) => (
                      <div key={idx} className="flex items-center gap-2">
                        <input
                          type="text"
                          value={row.key}
                          onChange={(e) => {
                            const val = e.target.value;
                            setEnvRows((prev) =>
                              prev.map((r, i) => (i === idx ? { ...r, key: val } : r))
                            );
                          }}
                          placeholder="KEY"
                          className="hmux-input w-2/5 rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                        />
                        <span className="text-[var(--text-muted)]">=</span>
                        <input
                          type="text"
                          value={row.value}
                          onChange={(e) => {
                            const val = e.target.value;
                            setEnvRows((prev) =>
                              prev.map((r, i) => (i === idx ? { ...r, value: val } : r))
                            );
                          }}
                          placeholder="VALUE"
                          className="hmux-input flex-1 rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                        />
                        <button
                          type="button"
                          onClick={() =>
                            setEnvRows((prev) => prev.filter((_, i) => i !== idx))
                          }
                          className="rounded-lg p-1.5 text-[var(--text-muted)] hover:bg-rose-500/10 hover:text-rose-500"
                          title="删除此环境变量"
                        >
                          <IconTrash size={13} />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {/* External Quota Query Command Section */}
              <div className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)]/45 p-3">
                <div className="flex items-center justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => setQuotaExpanded((v) => !v)}
                    className="flex items-center gap-2 text-left text-xs font-medium text-[var(--text-primary)]"
                  >
                    <IconGauge size={14} className="text-indigo-500" />
                    <span>额度查询命令（Quota，可选）</span>
                    {quotaCommand.trim() && (
                      <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-600 dark:text-emerald-400">
                        已配置
                      </span>
                    )}
                  </button>
                  <div className="flex items-center gap-1.5">
                    {quotaExpanded && (
                      <button
                        type="button"
                        disabled={testingQuota}
                        onClick={() => void handleTestQuota()}
                        className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/35 bg-indigo-500/10 px-2.5 py-1 text-[11px] font-medium text-indigo-600 hover:bg-indigo-500/20 disabled:opacity-50 dark:text-indigo-300"
                      >
                        <IconRefresh size={11} className={testingQuota ? "animate-spin" : ""} />
                        <span>{testingQuota ? "测试中..." : "测试查询"}</span>
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => setQuotaExpanded((v) => !v)}
                      className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-0.5 text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                    >
                      {quotaExpanded ? "收起" : "展开"}
                    </button>
                  </div>
                </div>

                {quotaExpanded && (
                  <div className="mt-3 space-y-3 border-t border-[var(--border-subtle)] pt-3">
                    <p className="text-[11px] text-[var(--text-muted)]">
                      直接 exec 外部命令（不经 shell），自动继承系统代理与当前 Agent 环境变量，stdout 输出标准 JSON（支持统一 buckets[] 分桶与未保存草稿直测）。
                    </p>

                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                      <div>
                        <label className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
                          查询命令 (command)
                        </label>
                        <input
                          type="text"
                          value={quotaCommand}
                          onChange={(e) => setQuotaCommand(e.target.value)}
                          placeholder="/Users/you/.hmux/scripts/claude-quota"
                          className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                        />
                      </div>
                      <div>
                        <label className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
                          命令参数 (args，空格分隔)
                        </label>
                        <input
                          type="text"
                          value={quotaArgsText}
                          onChange={(e) => setQuotaArgsText(e.target.value)}
                          placeholder="--format hmux"
                          className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                        />
                      </div>
                    </div>

                    <div className="grid grid-cols-2 gap-2.5">
                      <div>
                        <label className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
                          超时 (timeout_ms, 1000~60000)
                        </label>
                        <input
                          type="number"
                          min={1000}
                          max={60000}
                          value={quotaTimeoutText}
                          onChange={(e) => setQuotaTimeoutText(e.target.value)}
                          className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                        />
                      </div>
                      <div>
                        <label className="mb-1 block text-[11px] font-medium text-[var(--text-secondary)]">
                          缓存 TTL (cache_ttl_secs, 0~3600)
                        </label>
                        <input
                          type="number"
                          min={0}
                          max={3600}
                          value={quotaCacheTtlText}
                          onChange={(e) => setQuotaCacheTtlText(e.target.value)}
                          className="hmux-input w-full rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                        />
                      </div>
                    </div>

                    <div>
                      <div className="mb-1.5 flex items-center justify-between">
                        <span className="text-[11px] font-medium text-[var(--text-secondary)]">
                          额度命令专属环境变量 (quota.env)
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            setQuotaEnvRows((rows) => [...rows, { key: "", value: "" }])
                          }
                          className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2 py-0.5 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                        >
                          <IconPlus size={11} />
                          <span>添加变量</span>
                        </button>
                      </div>
                      {quotaEnvRows.length > 0 && (
                        <div className="space-y-1.5">
                          {quotaEnvRows.map((row, idx) => (
                            <div key={idx} className="flex items-center gap-2">
                              <input
                                type="text"
                                value={row.key}
                                onChange={(e) => {
                                  const val = e.target.value;
                                  setQuotaEnvRows((prev) =>
                                    prev.map((r, i) => (i === idx ? { ...r, key: val } : r))
                                  );
                                }}
                                placeholder="KEY"
                                className="hmux-input w-2/5 rounded-lg border px-2.5 py-1 font-mono text-xs"
                              />
                              <span className="text-[var(--text-muted)]">=</span>
                              <input
                                type="text"
                                value={row.value}
                                onChange={(e) => {
                                  const val = e.target.value;
                                  setQuotaEnvRows((prev) =>
                                    prev.map((r, i) => (i === idx ? { ...r, value: val } : r))
                                  );
                                }}
                                placeholder="VALUE"
                                className="hmux-input flex-1 rounded-lg border px-2.5 py-1 font-mono text-xs"
                              />
                              <button
                                type="button"
                                onClick={() =>
                                  setQuotaEnvRows((prev) => prev.filter((_, i) => i !== idx))
                                }
                                className="rounded-lg p-1 text-[var(--text-muted)] hover:bg-rose-500/10 hover:text-rose-500"
                              >
                                <IconTrash size={12} />
                              </button>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>

                    {quotaTestError && (
                      <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-500">
                        {quotaTestError}
                      </div>
                    )}

                    {quotaTestResult && (
                      <div className="space-y-2 rounded-xl border border-[var(--border-default)] bg-[var(--bg-panel)] p-3">
                        <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                          <span className="font-semibold text-[var(--text-primary)]">
                            测试结果 · status={quotaTestResult.status}
                            {quotaTestResult.plan ? ` · ${quotaTestResult.plan}` : ""}
                          </span>
                          {quotaTestResult.duration_ms != null && (
                            <span className="font-mono text-[var(--text-muted)]">
                              {quotaTestResult.duration_ms}ms
                            </span>
                          )}
                        </div>
                        {quotaTestResult.buckets.length > 0 && (
                          <div className="space-y-2">
                            {quotaTestResult.buckets.map((b) => (
                              <QuotaBucketRow key={b.id} bucket={b} />
                            ))}
                          </div>
                        )}
                        {quotaTestResult.error && (
                          <div className="rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 font-mono text-[11px] text-rose-500">
                            {quotaTestResult.error}
                          </div>
                        )}
                        {!quotaTestResult.error &&
                          quotaTestResult.buckets.length === 0 &&
                          (quotaTestResult.summary || quotaTestResult.message) && (
                            <div className="text-[11px] text-[var(--text-secondary)]">
                              {quotaTestResult.summary || quotaTestResult.message}
                            </div>
                          )}
                      </div>
                    )}
                  </div>
                )}
              </div>

              {error && (
                <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
                  {error}
                </div>
              )}

              {notice && (
                <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/40 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-600 dark:text-emerald-300">
                  <span>{notice}</span>
                  <button
                    type="button"
                    onClick={() => {
                      const targetAgentId = mode !== "new" ? mode : undefined;
                      setAgentsModalOpen(false);
                      setNewModalOpen(true, "primary", targetAgentId);
                    }}
                    className="shrink-0 rounded-lg bg-emerald-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-emerald-500"
                  >
                    立即启动会话
                  </button>
                </div>
              )}
            </div>

            {/* Footer Actions */}
            <div className="mt-5 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-4">
              <div>
                {!isCreating && (
                  confirmDelete ? (
                    <div className="flex items-center gap-2">
                      <span className="text-xs font-medium text-rose-500">
                        确认移除 {mode}？
                      </span>
                      <button
                        type="button"
                        disabled={saving}
                        onClick={() => void handleDelete()}
                        className="rounded-lg bg-rose-600 px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
                      >
                        确认删除
                      </button>
                      <button
                        type="button"
                        onClick={() => setConfirmDelete(false)}
                        className="rounded-lg border border-[var(--border-default)] px-2.5 py-1.5 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-surface)]"
                      >
                        取消
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setConfirmDelete(true)}
                      className="inline-flex items-center gap-1 rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-500 hover:bg-rose-500/20"
                    >
                      <IconTrash size={13} />
                      <span>删除此 Agent</span>
                    </button>
                  )
                )}
              </div>

              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setAgentsModalOpen(false)}
                  className="rounded-xl border border-[var(--border-default)] bg-[var(--bg-surface)] px-3.5 py-2 text-xs font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)]"
                >
                  关闭
                </button>
                <button
                  type="submit"
                  disabled={saving}
                  className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-xs hover:bg-indigo-500 disabled:opacity-50"
                >
                  {saving ? "保存中..." : isCreating ? "添加 Agent" : "保存修改"}
                </button>
              </div>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
};
