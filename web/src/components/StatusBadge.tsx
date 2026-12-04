import React from "react";
import type { TabStatus } from "../types/protocol";

/**
 * Single source of truth for status colors, shared by StatusDot and StatusPill so
 * the sidebar, session header and timeline cards cannot drift apart.
 */
export const STATUS_TONE: Record<TabStatus, { dot: string; pill: string }> = {
  idle: {
    dot: "bg-emerald-500",
    pill: "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300 border-emerald-500/30",
  },
  running: {
    dot: "bg-sky-500",
    pill: "bg-sky-500/15 text-sky-600 dark:text-sky-300 border-sky-500/30",
  },
  waiting_permission: {
    dot: "bg-amber-400 shadow-[0_0_8px_rgba(251,191,36,0.9)]",
    pill: "bg-amber-500/20 text-amber-700 dark:text-amber-300 border-amber-500/40",
  },
  waiting_elicitation: {
    dot: "bg-violet-500 shadow-[0_0_8px_rgba(139,92,246,0.9)]",
    pill: "bg-violet-500/20 text-violet-700 dark:text-violet-300 border-violet-500/40",
  },
  starting: {
    dot: "bg-indigo-400",
    pill: "bg-indigo-500/15 text-indigo-600 dark:text-indigo-300 border-indigo-500/30",
  },
  error: {
    dot: "bg-rose-500",
    pill: "bg-rose-500/15 text-rose-600 dark:text-rose-300 border-rose-500/30",
  },
  closed: {
    dot: "bg-slate-500",
    pill: "bg-slate-500/15 text-slate-600 dark:text-slate-400 border-slate-500/30",
  },
};

const STATUS_TITLE: Record<TabStatus, string> = {
  idle: "Idle (空闲就绪)",
  running: "Running (执行中)",
  waiting_permission: "Waiting Permission (等待人工审批)",
  waiting_elicitation: "Waiting Elicitation (等待用户输入/确认)",
  starting: "Starting (启动中)",
  error: "Error (异常)",
  closed: "Closed (已关闭)",
};

export function StatusDot({
  status,
  size = "md",
  className = "",
}: {
  status: TabStatus;
  size?: "sm" | "md";
  className?: string;
}) {
  const dim = size === "sm" ? "h-2 w-2" : "h-2.5 w-2.5";
  const tone = STATUS_TONE[status] ?? STATUS_TONE.closed;
  const title = STATUS_TITLE[status] ?? STATUS_TITLE.closed;

  if (status === "running") {
    return (
      <span className={`relative flex shrink-0 ${dim} ${className}`} title={title}>
        <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-sky-400 opacity-75" />
        <span className={`relative inline-flex rounded-full ${tone.dot} ${dim}`} />
      </span>
    );
  }

  const animated = status === "waiting_elicitation" || status === "starting";

  return (
    <span
      className={`inline-block shrink-0 rounded-full ${tone.dot} ${dim} ${
        animated ? "animate-pulse" : ""
      } ${className}`}
      title={title}
    />
  );
}

export function statusLabel(status: TabStatus): string {
  switch (status) {
    case "idle":
      return "就绪";
    case "running":
      return "运行中";
    case "waiting_permission":
      return "待审批";
    case "waiting_elicitation":
      return "待输入";
    case "starting":
      return "启动中";
    case "error":
      return "异常";
    case "closed":
      return "已关闭";
  }
}

export const StatusPill: React.FC<{
  status: TabStatus;
  size?: "sm" | "md";
  className?: string;
  showDot?: boolean;
}> = ({ status, size = "md", className = "", showDot = true }) => {
  const tone = STATUS_TONE[status] ?? STATUS_TONE.closed;

  return (
    <span
      className={`inline-flex min-w-[3.25rem] items-center justify-center gap-1.5 rounded-full border font-medium ${
        size === "sm" ? "px-1.5 py-0 text-[10px]" : "px-2 py-0.5 text-[11px]"
      } ${tone.pill} ${className}`}
    >
      {showDot && <StatusDot status={status} size="sm" />}
      <span>{statusLabel(status)}</span>
    </span>
  );
};
