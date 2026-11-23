import React, { useEffect, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import type { PlanEntry, TimelineItem } from "../types/protocol";
import { ToolCard } from "./ToolCard";

const ThoughtBlock: React.FC<{ text: string }> = ({ text }) => {
  const [open, setOpen] = useState(false);
  return (
    <div className="rounded-lg border border-slate-800/90 bg-slate-900/50 text-xs">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-slate-400 hover:text-slate-200"
      >
        <span>{open ? "▾" : "▸"}</span>
        <span>思考过程</span>
      </button>
      {open && (
        <div className="border-t border-slate-800/70 px-3 py-2 whitespace-pre-wrap text-slate-400">
          {text}
        </div>
      )}
    </div>
  );
};

const PlanCard: React.FC<{ entries: PlanEntry[]; markdown?: string }> = ({
  entries,
  markdown,
}) => {
  const completed = entries.filter((e) => e.status === "completed").length;
  const pct = entries.length > 0 ? Math.round((completed / entries.length) * 100) : 0;

  return (
    <div className="rounded-lg border border-indigo-500/30 bg-indigo-950/20 p-3 text-xs">
      <div className="mb-2 flex items-center justify-between">
        <span className="font-semibold text-indigo-300">执行计划</span>
        {entries.length > 0 && (
          <span className="text-slate-400">
            {completed}/{entries.length} ({pct}%)
          </span>
        )}
      </div>
      {entries.length > 0 && (
        <>
          <div className="mb-2.5 h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
            <div
              className="h-full bg-indigo-500 transition-all"
              style={{ width: `${pct}%` }}
            />
          </div>
          <ul className="space-y-1">
            {entries.map((entry, idx) => (
              <li key={idx} className="flex items-start gap-2 text-slate-300">
                <span className="mt-0.5">
                  {entry.status === "completed"
                    ? "✓"
                    : entry.status === "in_progress"
                      ? "◐"
                      : "○"}
                </span>
                <span
                  className={
                    entry.status === "completed" ? "line-through text-slate-500" : ""
                  }
                >
                  {entry.content}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
      {markdown && <div className="markdown-body mt-2 text-slate-300">{markdown}</div>}
    </div>
  );
};

export const ChatStream: React.FC<{ items: TimelineItem[] }> = ({ items }) => {
  const endRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    endRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [items.length, items[items.length - 1]]);

  if (items.length === 0) {
    return (
      <div className="flex flex-1 items-center justify-center text-sm text-slate-500">
        在下方输入指令，开始与当前 ACP Agent 对话
      </div>
    );
  }

  return (
    <div className="flex-1 space-y-3 overflow-y-auto px-5 py-4">
      {items.map((item) => {
        switch (item.kind) {
          case "user":
            return (
              <div key={item.id} className="flex justify-end">
                <div className="max-w-3xl rounded-xl bg-indigo-600/25 px-4 py-2.5 text-sm text-slate-100 ring-1 ring-indigo-500/30 whitespace-pre-wrap">
                  {item.text}
                </div>
              </div>
            );
          case "assistant":
            return (
              <div
                key={item.id}
                className="markdown-body max-w-4xl rounded-xl border border-slate-800/80 bg-slate-900/50 px-4 py-3 text-sm leading-relaxed text-slate-200"
              >
                <ReactMarkdown remarkPlugins={[remarkGfm]}>{item.text}</ReactMarkdown>
              </div>
            );
          case "thought":
            return <ThoughtBlock key={item.id} text={item.text} />;
          case "tool":
            return <ToolCard key={item.id} tool={item.tool} />;
          case "plan":
            return (
              <PlanCard key={item.id} entries={item.entries} markdown={item.markdown} />
            );
        }
      })}
      <div ref={endRef} />
    </div>
  );
};
