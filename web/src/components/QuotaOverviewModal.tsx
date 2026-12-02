import React, { useEffect, useMemo, useState } from "react";
import { useHub } from "../store/hubStore";
import type { AgentQuotaSnapshot, QuotaBucket, QuotaStatus } from "../types/protocol";
import { IconGauge, IconRefresh, IconSliders, IconX } from "./Icons";

function formatRelativeAge(fetchedAt?: number | null): string | null {
  if (!fetchedAt) return null;
  const diffSec = Math.max(0, Math.floor((Date.now() - fetchedAt) / 1000));
  if (diffSec < 5) return "刚刚更新";
  if (diffSec < 60) return `${diffSec}s 前`;
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m 前`;
  const hrs = Math.floor(mins / 60);
  return `${hrs}h 前`;
}

function formatResetCountdown(resetsAtMs?: number | null, resetsAt?: string | null): string | null {
  if (resetsAtMs) {
    const diffMs = resetsAtMs - Date.now();
    if (diffMs <= 0) return "即将重置";
    const secs = Math.floor(diffMs / 1000);
    const days = Math.floor(secs / 86400);
    const hours = Math.floor((secs % 86400) / 3600);
    const mins = Math.floor((secs % 3600) / 60);
    if (days > 0) return `${days}d ${hours}h 后重置`;
    if (hours > 0) return `${hours}h ${mins}m 后重置`;
    if (mins > 0) return `${mins}m 后重置`;
    return `${secs}s 后重置`;
  }
  return resetsAt ? `重置: ${resetsAt}` : null;
}

function formatNum(n: number): string {
  if (Math.abs(n - Math.round(n)) < 1e-6) return Math.round(n).toLocaleString();
  return Number(n.toFixed(2)).toLocaleString();
}

function statusMeta(status: QuotaStatus): {
  label: string;
  badgeClass: string;
  dotClass: string;
} {
  switch (status) {
    case "ok":
      return {
        label: "正常",
        badgeClass: "border-emerald-500/30 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400",
        dotClass: "bg-emerald-500",
      };
    case "warning":
      return {
        label: "偏低",
        badgeClass: "border-amber-500/40 bg-amber-500/15 text-amber-600 dark:text-amber-300",
        dotClass: "bg-amber-500",
      };
    case "exhausted":
      return {
        label: "已耗尽",
        badgeClass: "border-rose-500/40 bg-rose-500/15 text-rose-600 dark:text-rose-400",
        dotClass: "bg-rose-500",
      };
    case "auth_required":
      return {
        label: "需重新登录",
        badgeClass: "border-amber-500/40 bg-amber-500/15 text-amber-600 dark:text-amber-300",
        dotClass: "bg-amber-500",
      };
    case "error":
      return {
        label: "查询失败",
        badgeClass: "border-rose-500/40 bg-rose-500/15 text-rose-600 dark:text-rose-400",
        dotClass: "bg-rose-500",
      };
    default:
      return {
        label: "未配置",
        badgeClass: "border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-muted)]",
        dotClass: "bg-[var(--text-muted)]",
      };
  }
}

function barColorClass(remainingPercent?: number | null): string {
  if (remainingPercent == null) return "bg-indigo-500";
  if (remainingPercent <= 0) return "bg-rose-500";
  if (remainingPercent <= 20) return "bg-amber-500";
  return "bg-emerald-500";
}

export const QuotaBucketRow: React.FC<{ bucket: QuotaBucket }> = ({ bucket }) => {
  const unitLower = (bucket.unit || "percent").toLowerCase();
  const remPct = bucket.remaining_percent ?? null;
  const resetLabel = formatResetCountdown(bucket.resets_at_ms, bucket.resets_at);

  let amountLabel: string | null = null;
  if (unitLower !== "percent") {
    if (bucket.remaining != null && bucket.limit != null) {
      amountLabel =
        unitLower === "usd" || unitLower === "$"
          ? `$${formatNum(bucket.remaining)} / $${formatNum(bucket.limit)}`
          : `${formatNum(bucket.remaining)} / ${formatNum(bucket.limit)} ${bucket.unit}`;
    } else if (bucket.remaining != null) {
      amountLabel =
        unitLower === "usd" || unitLower === "$"
          ? `$${formatNum(bucket.remaining)}`
          : `${formatNum(bucket.remaining)} ${bucket.unit}`;
    }
  }

  return (
    <div className="space-y-1">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="font-medium text-[var(--text-primary)]">{bucket.label}</span>
          {bucket.window && !bucket.label.includes(bucket.window) && (
            <span className="rounded bg-[var(--bg-panel)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-muted)]">
              {bucket.window}
            </span>
          )}
          {bucket.primary && (
            <span className="rounded bg-indigo-500/15 px-1.5 py-0.5 text-[10px] font-medium text-indigo-500">
              主桶
            </span>
          )}
          {bucket.models &&
            bucket.models.length > 0 &&
            bucket.models.map((m) => (
              <span
                key={m}
                className="rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-secondary)]"
              >
                {m}
              </span>
            ))}
        </div>
        <div className="flex items-center gap-2 font-mono text-[11px] text-[var(--text-secondary)]">
          {amountLabel && <span>{amountLabel}</span>}
          {remPct != null && (
            <span className="font-semibold text-[var(--text-primary)]">
              {formatNum(remPct)}% 剩余
            </span>
          )}
          {resetLabel && <span className="text-[var(--text-muted)]">· {resetLabel}</span>}
        </div>
      </div>

      {remPct != null && (
        <div className="h-1.5 w-full overflow-hidden rounded-full bg-[var(--bg-panel)]">
          <div
            className={`h-full rounded-full transition-all ${barColorClass(remPct)}`}
            style={{ width: `${Math.max(0, Math.min(100, remPct))}%` }}
          />
        </div>
      )}
    </div>
  );
};

export const QuotaOverviewModal: React.FC = () => {
  const {
    state,
    setQuotaModalOpen,
    setAgentsModalOpen,
    fetchAllAgentQuotas,
    fetchAgentQuota,
  } = useHub();

  const [loadingAll, setLoadingAll] = useState(false);
  const [refreshingIds, setRefreshingIds] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);
  const [showUnconfigured, setShowUnconfigured] = useState(false);

  useEffect(() => {
    if (!state.quotaModalOpen) return;
    let cancelled = false;
    setLoadingAll(true);
    setError(null);
    void fetchAllAgentQuotas({ refresh: false, includeUnconfigured: true })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : String(err));
        }
      })
      .finally(() => {
        if (!cancelled) setLoadingAll(false);
      });
    return () => {
      cancelled = true;
    };
  }, [state.quotaModalOpen, fetchAllAgentQuotas]);

  useEffect(() => {
    if (!state.quotaModalOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setQuotaModalOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [state.quotaModalOpen, setQuotaModalOpen]);

  const orderedSnapshots = useMemo<AgentQuotaSnapshot[]>(() => {
    return state.agents.map((agent) => {
      const snap = state.quotasByAgent[agent.id];
      if (snap) return snap;
      return {
        agent_id: agent.id,
        agent_name: agent.name,
        configured: Boolean(agent.quota_configured ?? agent.quota),
        status: agent.quota_configured || agent.quota ? "ok" : "unconfigured",
        buckets: [],
        cached: false,
        stale: false,
      };
    });
  }, [state.agents, state.quotasByAgent]);

  const configuredItems = useMemo(
    () => orderedSnapshots.filter((s) => s.configured),
    [orderedSnapshots]
  );
  const unconfiguredItems = useMemo(
    () => orderedSnapshots.filter((s) => !s.configured),
    [orderedSnapshots]
  );

  if (!state.quotaModalOpen) return null;

  const handleRefreshAll = async () => {
    setLoadingAll(true);
    setError(null);
    try {
      await fetchAllAgentQuotas({ refresh: true, includeUnconfigured: true });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingAll(false);
    }
  };

  const handleRefreshOne = async (agentId: string) => {
    setRefreshingIds((prev) => ({ ...prev, [agentId]: true }));
    setError(null);
    try {
      await fetchAgentQuota(agentId, true);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setRefreshingIds((prev) => ({ ...prev, [agentId]: false }));
    }
  };

  const openAgentConfig = (agentId: string) => {
    setQuotaModalOpen(false);
    setAgentsModalOpen(true, agentId);
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-xs"
      onClick={() => setQuotaModalOpen(false)}
    >
      <div
        className="hmux-panel flex max-h-[84vh] w-full max-w-3xl flex-col overflow-hidden rounded-2xl border shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-indigo-500/15 text-indigo-500">
              <IconGauge size={17} />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-[var(--text-primary)]">
                Agent 额度总览
              </h2>
              <p className="text-[11px] text-[var(--text-muted)]">
                通过 ~/.hmux/agents.json 中各 Agent 的外部命令按需查询（默认 TTL 缓存防限流）
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={loadingAll}
              onClick={() => void handleRefreshAll()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border-default)] bg-[var(--bg-surface)] px-2.5 py-1.5 text-xs font-medium text-[var(--text-secondary)] transition-colors hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-50"
              title="绕过服务端缓存强制刷新全部 Agent 额度"
            >
              <IconRefresh size={13} className={loadingAll ? "animate-spin" : ""} />
              <span>{loadingAll ? "刷新中..." : "全部刷新"}</span>
            </button>
            <button
              type="button"
              onClick={() => setQuotaModalOpen(false)}
              className="rounded-lg p-1.5 text-[var(--text-muted)] transition-colors hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
              title="关闭 (Esc)"
            >
              <IconX size={16} />
            </button>
          </div>
        </div>

        {/* Body */}
        <div className="flex-1 space-y-4 overflow-y-auto p-5">
          {error && (
            <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
              {error}
            </div>
          )}

          {configuredItems.length === 0 ? (
            <div className="rounded-2xl border border-dashed border-[var(--border-default)] bg-[var(--bg-surface)]/40 px-5 py-8 text-center">
              <div className="text-sm font-medium text-[var(--text-primary)]">
                尚未为任何 Agent 配置额度查询命令
              </div>
              <p className="mt-1 text-xs text-[var(--text-muted)]">
                可在 Agents 配置菜单中为任意 Agent 填写外部查询命令（stdout 输出标准 JSON）并一键直测。
              </p>
              <button
                type="button"
                onClick={() => {
                  setQuotaModalOpen(false);
                  setAgentsModalOpen(true);
                }}
                className="mt-4 inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3.5 py-2 text-xs font-semibold text-white hover:bg-indigo-500"
              >
                <IconSliders size={13} />
                <span>前往 Agents 配置</span>
              </button>
            </div>
          ) : (
            <div className="space-y-3">
              {configuredItems.map((item) => {
                const meta = statusMeta(item.status);
                const age = formatRelativeAge(item.fetched_at);
                const isBusy = Boolean(refreshingIds[item.agent_id]) || loadingAll;
                return (
                  <div
                    key={item.agent_id}
                    className="rounded-2xl border border-[var(--border-default)] bg-[var(--bg-surface)] p-4"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-semibold text-[var(--text-primary)]">
                          {item.agent_name}
                        </span>
                        <span className="font-mono text-[11px] text-[var(--text-muted)]">
                          {item.agent_id}
                        </span>
                        <span
                          className={`inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium ${meta.badgeClass}`}
                        >
                          <span className={`h-1.5 w-1.5 rounded-full ${meta.dotClass}`} />
                          <span>{meta.label}</span>
                        </span>
                        {item.plan && (
                          <span className="rounded-md border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)]">
                            {item.plan}
                          </span>
                        )}
                        {item.account && (
                          <span className="text-[11px] text-[var(--text-muted)]">
                            {item.account}
                          </span>
                        )}
                        {item.stale && (
                          <span className="rounded-md border border-amber-500/40 bg-amber-500/10 px-1.5 py-0.5 text-[10px] font-medium text-amber-500">
                            旧缓存 (Stale)
                          </span>
                        )}
                      </div>

                      <div className="flex items-center gap-1.5">
                        {age && (
                          <span className="text-[11px] text-[var(--text-muted)]">
                            {age}
                            {item.cached && !item.stale ? " · 缓存" : ""}
                          </span>
                        )}
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleRefreshOne(item.agent_id)}
                          className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-50"
                          title="强制刷新此 Agent 额度"
                        >
                          <IconRefresh size={12} className={isBusy ? "animate-spin" : ""} />
                        </button>
                        <button
                          type="button"
                          onClick={() => openAgentConfig(item.agent_id)}
                          className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
                          title="编辑此 Agent 额度配置"
                        >
                          <IconSliders size={12} />
                        </button>
                      </div>
                    </div>

                    {item.buckets.length > 0 ? (
                      <div className="mt-3 space-y-2.5">
                        {item.buckets.map((bucket) => (
                          <QuotaBucketRow key={bucket.id} bucket={bucket} />
                        ))}
                      </div>
                    ) : (
                      item.summary && (
                        <div className="mt-2 text-xs text-[var(--text-secondary)]">
                          {item.summary}
                        </div>
                      )
                    )}

                    {item.error && (
                      <div className="mt-3 rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-2 font-mono text-[11px] text-rose-500">
                        {item.error}
                      </div>
                    )}
                    {!item.error && item.message && (
                      <div className="mt-2.5 text-xs text-[var(--text-muted)]">
                        {item.message}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          {/* Collapsible Unconfigured Agents */}
          {unconfiguredItems.length > 0 && (
            <div className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)]/40">
              <button
                type="button"
                onClick={() => setShowUnconfigured((v) => !v)}
                className="flex w-full items-center justify-between px-4 py-2.5 text-left text-xs font-medium text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              >
                <span>未配置额度查询的 Agent ({unconfiguredItems.length})</span>
                <span>{showUnconfigured ? "收起" : "展开"}</span>
              </button>
              {showUnconfigured && (
                <div className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)]">
                  {unconfiguredItems.map((item) => (
                    <div
                      key={item.agent_id}
                      className="flex items-center justify-between px-4 py-2 text-xs"
                    >
                      <div className="flex items-center gap-2">
                        <span className="font-medium text-[var(--text-secondary)]">
                          {item.agent_name}
                        </span>
                        <span className="font-mono text-[11px] text-[var(--text-muted)]">
                          {item.agent_id}
                        </span>
                      </div>
                      <button
                        type="button"
                        onClick={() => openAgentConfig(item.agent_id)}
                        className="rounded-lg border border-[var(--border-default)] bg-[var(--bg-panel)] px-2.5 py-1 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-surface-hover)] hover:text-[var(--text-primary)]"
                      >
                        去配置
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
