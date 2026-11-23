import React, { useEffect, useState } from "react";
import { useHub } from "../store/hubStore";
import type { ProjectCheckResponse } from "../types/protocol";

export const NewSessionModal: React.FC = () => {
  const { state, setNewModalOpen, createSession } = useHub();
  const [agentId, setAgentId] = useState("");
  const [cwd, setCwd] = useState("");
  const [projectCheck, setProjectCheck] = useState<ProjectCheckResponse | null>(null);
  const [checking, setChecking] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (state.agents.length > 0 && !agentId) {
      setAgentId(state.agents[0].id);
    }
  }, [state.agents, agentId]);

  useEffect(() => {
    if (!state.newModalOpen) return;
    const trimmed = cwd.trim();
    if (!trimmed) {
      setProjectCheck(null);
      return;
    }
    const timer = setTimeout(async () => {
      setChecking(true);
      try {
        const res = await fetch(`/api/projects/check?cwd=${encodeURIComponent(trimmed)}`);
        if (res.ok) {
          const data = (await res.json()) as ProjectCheckResponse;
          setProjectCheck(data);
        }
      } catch {
        // ignore transient errors
      } finally {
        setChecking(false);
      }
    }, 250);
    return () => clearTimeout(timer);
  }, [cwd, state.newModalOpen]);

  if (!state.newModalOpen) return null;

  const selectedAgent = state.agents.find((a) => a.id === agentId);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!agentId) {
      setError("请选择一个 Agent");
      return;
    }
    if (!cwd.trim()) {
      setError("请输入项目工作目录绝对路径");
      return;
    }
    setSubmitting(true);
    try {
      await createSession(agentId, cwd.trim());
      setNewModalOpen(false);
      setCwd("");
      setProjectCheck(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-xs">
      <div className="w-full max-w-lg rounded-xl border border-slate-700 bg-slate-900 p-5 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 pb-3">
          <h2 className="text-base font-semibold text-slate-100">新建 ACP 会话</h2>
          <button
            type="button"
            onClick={() => setNewModalOpen(false)}
            className="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
          >
            ✕
          </button>
        </div>

        <form onSubmit={handleSubmit} className="mt-4 space-y-4">
          <div>
            <label className="mb-1.5 block text-xs font-medium text-slate-300">
              选择 Agent
            </label>
            <select
              value={agentId}
              onChange={(e) => setAgentId(e.target.value)}
              className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-indigo-500 focus:outline-none"
            >
              {state.agents.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.name} ({a.id})
                </option>
              ))}
            </select>
            {selectedAgent && (
              <p className="mt-1.5 text-xs text-slate-400">
                {selectedAgent.description} ·{" "}
                <code className="text-slate-300">{selectedAgent.command}</code>
              </p>
            )}
          </div>

          <div>
            <label className="mb-1.5 block text-xs font-medium text-slate-300">
              工作目录绝对路径 (cwd)
            </label>
            <input
              type="text"
              value={cwd}
              onChange={(e) => setCwd(e.target.value)}
              placeholder="/Volumes/Untitled/Projects/my-repo"
              className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-slate-100 placeholder-slate-600 focus:border-indigo-500 focus:outline-none"
            />
          </div>

          {(checking || projectCheck) && (
            <div className="rounded-lg border border-slate-800 bg-slate-950/70 p-3 text-xs">
              {checking ? (
                <span className="text-slate-400">正在检测 `.agents/hub.json`...</span>
              ) : projectCheck?.error ? (
                <span className="text-rose-400">{projectCheck.error}</span>
              ) : projectCheck?.collaboration_enabled ? (
                <div className="space-y-1 text-slate-300">
                  <div className="flex items-center gap-2 font-medium text-indigo-300">
                    <span>● 已启用项目级多 Agent 协作（方案 A）</span>
                  </div>
                  <div className="text-slate-400">
                    白名单:{" "}
                    {projectCheck.allowed_sub_agents === null
                      ? "全部已注册 Agent (除自身)"
                      : projectCheck.allowed_sub_agents.length === 0
                        ? "空（禁止委派）"
                        : projectCheck.allowed_sub_agents.join(", ")}
                    {" · "}maxDepth={projectCheck.max_depth}
                    {" · "}maxFanOut={projectCheck.max_fan_out}
                    {" · "}模式={projectCheck.sub_agent_mode}
                  </div>
                </div>
              ) : (
                <span className="text-slate-400">
                  普通项目（未启用 `.agents/hub.json`，不注入 Loopback MCP）
                </span>
              )}
            </div>
          )}

          {error && (
            <div className="rounded-lg border border-rose-500/40 bg-rose-950/50 px-3 py-2 text-xs text-rose-200">
              {error}
            </div>
          )}

          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setNewModalOpen(false)}
              className="rounded-lg border border-slate-700 px-3 py-1.5 text-sm text-slate-300 hover:bg-slate-800"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="rounded-lg bg-indigo-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              {submitting ? "启动中..." : "启动会话"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
