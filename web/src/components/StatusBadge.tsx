import React from "react";
import type { TabStatus } from "../types/protocol";

export function StatusDot({
  status,
  size = "md",
}: {
  status: TabStatus;
  size?: "sm" | "md";
}) {
  const dim = size === "sm" ? "h-2 w-2" : "h-2.5 w-2.5";

  switch (status) {
    case "idle":
      return (
        <span
          className={`inline-block shrink-0 rounded-full bg-emerald-500 ${dim}`}
          title="Idle (空闲就绪)"
        />
      );
    case "running":
      return (
        <span className={`relative flex shrink-0 ${dim}`} title="Running (执行中)">
          <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-sky-400 opacity-75" />
          <span className={`relative inline-flex rounded-full bg-sky-500 ${dim}`} />
        </span>
      );
    case "waiting_permission":
      return (
        <span
          className={`inline-block shrink-0 rounded-full bg-amber-400 shadow-[0_0_8px_rgba(251,191,36,0.9)] ${dim}`}
          title="Waiting Permission (等待人工审批)"
        />
      );
    case "waiting_elicitation":
      return (
        <span
          className={`inline-block shrink-0 animate-pulse rounded-full bg-violet-500 shadow-[0_0_8px_rgba(139,92,246,0.9)] ${dim}`}
          title="Waiting Elicitation (等待用户输入/确认)"
        />
      );
    case "error":
      return (
        <span
          className={`inline-block shrink-0 rounded-full bg-rose-500 ${dim}`}
          title="Error (异常)"
        />
      );
    case "starting":
      return (
        <span
          className={`inline-block shrink-0 animate-pulse rounded-full bg-indigo-400 ${dim}`}
          title="Starting (启动中)"
        />
      );
    default:
      return (
        <span
          className={`inline-block shrink-0 rounded-full bg-slate-500 ${dim}`}
          title="Closed (已关闭)"
        />
      );
  }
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

export const StatusPill: React.FC<{ status: TabStatus }> = ({ status }) => {
  const styleMap: Record<TabStatus, string> = {
    idle: "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300 border-emerald-500/30",
    running: "bg-sky-500/15 text-sky-600 dark:text-sky-300 border-sky-500/30",
    waiting_permission:
      "bg-amber-500/20 text-amber-700 dark:text-amber-300 border-amber-500/40",
    waiting_elicitation:
      "bg-violet-500/20 text-violet-700 dark:text-violet-300 border-violet-500/40",
    starting: "bg-indigo-500/15 text-indigo-600 dark:text-indigo-300 border-indigo-500/30",
    error: "bg-rose-500/15 text-rose-600 dark:text-rose-300 border-rose-500/30",
    closed: "bg-slate-500/15 text-slate-600 dark:text-slate-400 border-slate-500/30",
  };

  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium ${styleMap[status]}`}
    >
      <StatusDot status={status} size="sm" />
      <span>{statusLabel(status)}</span>
    </span>
  );
};
