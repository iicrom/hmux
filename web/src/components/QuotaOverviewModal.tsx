import React, { useMemo, useState } from "react";
import { useHub } from "../store/hubStore";
import type { AgentQuotaSnapshot, QuotaBucket, QuotaStatus } from "../types/protocol";
import { IconGauge, IconRefresh, IconSliders } from "./Icons";
import { Modal } from "./Modal";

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
  const isUsedMode = bucket.display_mode === "used";
  const remPct =
    bucket.remaining_percent ??
    (bucket.used_percent != null ? Math.max(0, Math.min(100, 100 - bucket.used_percent)) : null);
  const displayPct = isUsedMode
    ? (bucket.used_percent ??
      (bucket.remaining_percent != null ? Math.max(0, Math.min(100, 100 - bucket.remaining_percent)) : null))
    : remPct;
  const resetLabel = formatResetCountdown(bucket.resets_at_ms, bucket.resets_at);

  const amountVal = isUsedMode ? bucket.used : bucket.remaining;
  let amountLabel: string | null = null;
  if (unitLower !== "percent") {
    if (amountVal != null && bucket.limit != null) {
      amountLabel =
        unitLower === "usd" || unitLower === "$"
          ? `$${formatNum(amountVal)} / $${formatNum(bucket.limit)}`
          : `${formatNum(amountVal)} / ${formatNum(bucket.limit)} ${bucket.unit}`;
    } else if (amountVal != null) {
      amountLabel =
        unitLower === "usd" || unitLower === "$"
          ? `$${formatNum(amountVal)}`
          : `${formatNum(amountVal)} ${bucket.unit}`;
    }
  }

  return (
    <div className="min-w-0 space-y-1">
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 text-xs">
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          <span className="max-w-full truncate font-medium text-[var(--text-primary)]">
            {bucket.label}
          </span>
          {bucket.window && !bucket.label.includes(bucket.window) && (
            <span className="max-w-full truncate rounded bg-[var(--bg-panel)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-muted)]">
              {bucket.window}
            </span>
          )}
          {bucket.primary && (
            <span className="shrink-0 rounded bg-indigo-500/15 px-1.5 py-0.5 text-[10px] font-medium text-indigo-500">
              主桶
            </span>
          )}
          {bucket.models &&
            bucket.models.length > 0 &&
            bucket.models.map((m) => (
              <span
                key={m}
                className="max-w-full truncate rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-secondary)]"
              >
                {m}
              </span>
            ))}
        </div>
        <div className="flex min-w-0 flex-wrap items-center gap-2 font-mono text-[11px] text-[var(--text-secondary)]">
          {amountLabel && <span>{amountLabel}</span>}
          {displayPct != null && (
            <span className="font-semibold text-[var(--text-primary)]">
              {formatNum(displayPct)}% {isUsedMode ? "已用" : "剩余"}
            </span>
          )}
          {resetLabel && <span className="text-[var(--text-muted)]">· {resetLabel}</span>}
        </div>
      </div>

      {displayPct != null && (
        <div className="h-1.5 w-full overflow-hidden rounded-full bg-[var(--bg-panel)]">
          <div
            className={`h-full rounded-full transition-[width] ${barColorClass(remPct)}`}
            style={{ width: `${Math.max(0, Math.min(100, displayPct))}%` }}
          />
        </div>
      )}
    </div>
  );
};

interface AgentQuotaCardItem {
  agentId: string;
  agentName: string;
  configured: boolean;
  snapshot: AgentQuotaSnapshot | null;
}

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
  const [agentErrors, setAgentErrors] = useState<Record<string, string | null>>({});
  const [error, setError] = useState<string | null>(null);
  const [showUnconfigured, setShowUnconfigured] = useState(false);

  const items = useMemo<AgentQuotaCardItem[]>(() => {
    return state.agents.map((agent) => {
      const configured = Boolean(agent.quota_configured ?? agent.quota);
      const rawSnap = state.quotasByAgent[agent.id];
      const snapshot = configured && rawSnap?.configured ? rawSnap : null;
      return {
        agentId: agent.id,
        agentName: agent.name,
        configured,
        snapshot,
      };
    });
  }, [state.agents, state.quotasByAgent]);

  const configuredItems = useMemo(() => items.filter((item) => item.configured), [items]);
  const unconfiguredItems = useMemo(() => items.filter((item) => !item.configured), [items]);

  if (!state.quotaModalOpen) return null;

  const handleRefreshAll = async () => {
    setLoadingAll(true);
    setError(null);
    setAgentErrors({});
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
    setAgentErrors((prev) => ({ ...prev, [agentId]: null }));
    setError(null);
    try {
      await fetchAgentQuota(agentId, true);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setAgentErrors((prev) => ({ ...prev, [agentId]: msg }));
    } finally {
      setRefreshingIds((prev) => ({ ...prev, [agentId]: false }));
    }
  };

  const openAgentConfig = (agentId: string) => {
    setQuotaModalOpen(false);
    setAgentsModalOpen(true, agentId);
  };

  return (
    <Modal
      onClose={() => setQuotaModalOpen(false)}
      title="Agent 额度总览"
      description="打开窗口不会自动刷新，请按需手动查询或刷新单个 Agent 额度"
      icon={<IconGauge size={17} />}
      size="xl"
      bodyClassName="space-y-4"
      headerActions={
        configuredItems.length > 0 ? (
          <button
            type="button"
            disabled={loadingAll}
            onClick={() => void handleRefreshAll()}
            className="hmux-btn hmux-btn-sm hmux-btn-secondary"
            title="绕过服务端缓存强制刷新全部 Agent 额度"
          >
            <IconRefresh size={13} className={loadingAll ? "animate-spin" : ""} />
            <span>{loadingAll ? "刷新中..." : "全部刷新"}</span>
          </button>
        ) : undefined
      }
    >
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
            className="hmux-btn hmux-btn-md hmux-btn-primary mt-4"
          >
            <IconSliders size={13} />
            <span>前往 Agents 配置</span>
          </button>
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          {configuredItems.map((item) => {
            const snap = item.snapshot;
            const requestError = agentErrors[item.agentId] ?? null;
            const isBusy = Boolean(refreshingIds[item.agentId]) || loadingAll;
            const meta = snap
              ? statusMeta(snap.status)
              : isBusy
                ? {
                    label: "查询中...",
                    badgeClass:
                      "border-indigo-500/35 bg-indigo-500/10 text-indigo-600 dark:text-indigo-300",
                    dotClass: "bg-indigo-500 animate-pulse",
                  }
                : requestError
                  ? statusMeta("error")
                  : {
                      label: "未查询",
                      badgeClass:
                        "border-[var(--border-default)] bg-[var(--bg-panel)] text-[var(--text-muted)]",
                      dotClass: "bg-[var(--text-muted)]",
                    };
            const age = formatRelativeAge(snap?.fetched_at);
            const displayError = requestError ?? snap?.error ?? null;
            return (
              <div
                key={item.agentId}
                className="min-w-0 rounded-2xl border border-[var(--border-default)] bg-[var(--bg-surface)] p-4"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="max-w-full truncate text-sm font-semibold text-[var(--text-primary)]">
                      {item.agentName}
                    </span>
                    <span className="max-w-full truncate font-mono text-[11px] text-[var(--text-muted)]">
                      {item.agentId}
                    </span>
                    <span
                      className={`inline-flex shrink-0 items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium ${meta.badgeClass}`}
                    >
                      <span className={`h-1.5 w-1.5 rounded-full ${meta.dotClass}`} />
                      <span>{meta.label}</span>
                    </span>
                    {snap?.plan && (
                      <span className="max-w-full truncate rounded-md border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)]">
                        {snap.plan}
                      </span>
                    )}
                    {snap?.account && (
                      <span className="max-w-full truncate text-[11px] text-[var(--text-muted)]">
                        {snap.account}
                      </span>
                    )}
                    {snap?.stale && (
                      <span className="shrink-0 rounded-md border border-amber-500/40 bg-amber-500/10 px-1.5 py-0.5 text-[10px] font-medium text-amber-500">
                        旧缓存 (Stale)
                      </span>
                    )}
                  </div>

                  <div className="flex shrink-0 items-center gap-1.5">
                    {age && (
                      <span className="text-[11px] text-[var(--text-muted)]">
                        {age}
                        {snap?.cached && !snap.stale ? " · 缓存" : ""}
                      </span>
                    )}
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => void handleRefreshOne(item.agentId)}
                      className="hmux-btn hmux-btn-sm hmux-btn-secondary"
                      title={snap ? "强制刷新此 Agent 额度" : "手动查询此 Agent 额度"}
                    >
                      <IconRefresh size={12} className={isBusy ? "animate-spin" : ""} />
                      <span>{isBusy ? "刷新中..." : snap ? "刷新" : "查询"}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => openAgentConfig(item.agentId)}
                      className="hmux-btn hmux-btn-icon hmux-btn-secondary"
                      title="编辑此 Agent 额度配置"
                    >
                      <IconSliders size={12} />
                    </button>
                  </div>
                </div>

                {snap ? (
                  <>
                    {snap.buckets.length > 0 ? (
                      <div className="mt-3 space-y-2.5">
                        {snap.buckets.map((bucket) => (
                          <QuotaBucketRow key={bucket.id} bucket={bucket} />
                        ))}
                      </div>
                    ) : (
                      snap.summary && (
                        <div className="mt-2 text-xs text-[var(--text-secondary)]">
                          {snap.summary}
                        </div>
                      )
                    )}

                    {displayError && (
                      <div className="mt-3 break-words rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-2 font-mono text-[11px] text-rose-500">
                        {displayError}
                      </div>
                    )}
                    {!displayError && snap.message && (
                      <div className="mt-2.5 break-words text-xs text-[var(--text-muted)]">
                        {snap.message}
                      </div>
                    )}
                  </>
                ) : displayError ? (
                  <div className="mt-3 break-words rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-2 font-mono text-[11px] text-rose-500">
                    {displayError}
                  </div>
                ) : (
                  <div className="mt-3 rounded-xl border border-dashed border-[var(--border-subtle)] bg-[var(--bg-panel)]/40 px-3 py-2.5 text-xs text-[var(--text-muted)]">
                    {isBusy
                      ? "正在查询此 Agent 额度..."
                      : "尚未查询，点击右上角「查询」手动获取此 Agent 当前额度。"}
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
            className="flex w-full items-center justify-between gap-2 px-4 py-2.5 text-left text-xs font-medium text-[var(--text-muted)] hover:text-[var(--text-primary)]"
          >
            <span className="min-w-0">未配置额度查询的 Agent ({unconfiguredItems.length})</span>
            <span className="shrink-0">{showUnconfigured ? "收起" : "展开"}</span>
          </button>
          {showUnconfigured && (
            <div className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)]">
              {unconfiguredItems.map((item) => (
                <div
                  key={item.agentId}
                  className="flex flex-wrap items-center justify-between gap-2 px-4 py-2 text-xs"
                >
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="max-w-full truncate font-medium text-[var(--text-secondary)]">
                      {item.agentName}
                    </span>
                    <span className="max-w-full truncate font-mono text-[11px] text-[var(--text-muted)]">
                      {item.agentId}
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => openAgentConfig(item.agentId)}
                    className="hmux-btn hmux-btn-sm hmux-btn-secondary shrink-0"
                  >
                    去配置
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </Modal>
  );
};
