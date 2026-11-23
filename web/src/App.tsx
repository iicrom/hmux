import { useState } from "react";
import { ChatStream } from "./components/ChatStream";
import { LogDrawer } from "./components/LogDrawer";
import { NewSessionModal } from "./components/NewSessionModal";
import { PermissionBar } from "./components/PermissionBar";
import { SidebarTree } from "./components/SidebarTree";
import { useHub } from "./store/hubStore";

export default function App() {
  const { state, sendPrompt, cancelSession, closeSession, setNewModalOpen } = useHub();
  const [input, setInput] = useState("");
  const [sendError, setSendError] = useState<string | null>(null);
  const [notifPerm, setNotifPerm] = useState<NotificationPermission | "unsupported">(
    typeof window !== "undefined" && "Notification" in window
      ? window.Notification.permission
      : "unsupported"
  );

  const activeSession = state.activeTabId ? state.sessions[state.activeTabId] : undefined;
  const activeTimeline = state.activeTabId ? (state.timelines[state.activeTabId] ?? []) : [];

  const handleRequestNotif = async () => {
    if (typeof window !== "undefined" && "Notification" in window) {
      const perm = await window.Notification.requestPermission();
      setNotifPerm(perm);
    }
  };

  const handleSend = async () => {
    if (!activeSession || !input.trim()) return;
    setSendError(null);
    const text = input;
    setInput("");
    try {
      await sendPrompt(activeSession.tab_id, text);
    } catch (err) {
      setSendError(err instanceof Error ? err.message : String(err));
    }
  };

  const canSend = activeSession?.status === "idle" && input.trim().length > 0;

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#090d16] text-slate-100">
      <SidebarTree />

      <main className="flex min-w-0 flex-1 flex-col">
        {/* Top Status Bar */}
        <header className="flex h-13 shrink-0 items-center justify-between border-b border-slate-800 bg-slate-950/70 px-5">
          {activeSession ? (
            <div className="flex min-w-0 items-center gap-3">
              <span className="font-semibold text-slate-100">{activeSession.agent_name}</span>
              <span
                className="truncate rounded bg-slate-900 px-2 py-0.5 font-mono text-xs text-slate-400"
                title={activeSession.cwd}
              >
                {activeSession.cwd}
              </span>
              {activeSession.depth === 0 ? (
                <span
                  className={`rounded px-2 py-0.5 text-xs ${
                    activeSession.collaboration_enabled
                      ? "bg-indigo-500/20 text-indigo-300"
                      : "bg-slate-800 text-slate-400"
                  }`}
                >
                  {activeSession.collaboration_enabled ? "协作已启用 (Depth 0)" : "普通项目"}
                </span>
              ) : (
                <span className="rounded bg-amber-500/20 px-2 py-0.5 text-xs text-amber-300">
                  子会话 · {activeSession.sub_agent_mode ?? "read-only"} (Depth{" "}
                  {activeSession.depth})
                </span>
              )}
              {activeSession.error_message && (
                <span className="truncate text-xs text-rose-400" title={activeSession.error_message}>
                  {activeSession.error_message}
                </span>
              )}
            </div>
          ) : (
            <div className="text-sm text-slate-400">Hmux 本地多 Agent 聚合控制台</div>
          )}

          <div className="flex shrink-0 items-center gap-2">
            {notifPerm === "default" && (
              <button
                type="button"
                onClick={() => void handleRequestNotif()}
                className="rounded-lg border border-slate-700 px-2.5 py-1 text-xs text-slate-300 hover:bg-slate-800"
              >
                开启桌面通知
              </button>
            )}
            {activeSession && (
              <>
                <button
                  type="button"
                  onClick={() => void cancelSession(activeSession.tab_id)}
                  disabled={
                    activeSession.status !== "running" &&
                    activeSession.status !== "waiting_permission"
                  }
                  className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-1 text-xs font-medium text-amber-300 hover:bg-amber-500/20 disabled:opacity-40"
                >
                  停止
                </button>
                <button
                  type="button"
                  onClick={() => void closeSession(activeSession.tab_id)}
                  className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-1 text-xs font-medium text-rose-300 hover:bg-rose-500/20"
                >
                  关闭
                </button>
              </>
            )}
          </div>
        </header>

        {/* Main Chat Area */}
        {activeSession ? (
          <>
            <ChatStream items={activeTimeline} />
            <PermissionBar tabId={activeSession.tab_id} />

            {/* Prompt Input */}
            <div className="border-t border-slate-800/80 bg-slate-950/60 px-5 py-3">
              {sendError && (
                <div className="mb-2 rounded border border-rose-500/40 bg-rose-950/40 px-3 py-1.5 text-xs text-rose-200">
                  {sendError}
                </div>
              )}
              <div className="flex items-end gap-2">
                <textarea
                  rows={2}
                  value={input}
                  onChange={(e) => setInput(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.shiftKey) {
                      e.preventDefault();
                      void handleSend();
                    }
                  }}
                  placeholder={
                    activeSession.status === "idle"
                      ? "输入消息 (Enter 发送，Shift+Enter 换行)..."
                      : `当前会话状态: ${activeSession.status}`
                  }
                  disabled={activeSession.status !== "idle"}
                  className="flex-1 resize-none rounded-xl border border-slate-700 bg-slate-900 px-3.5 py-2.5 text-sm text-slate-100 placeholder-slate-500 focus:border-indigo-500 focus:outline-none disabled:opacity-50"
                />
                <button
                  type="button"
                  disabled={!canSend}
                  onClick={() => void handleSend()}
                  className="h-10 rounded-xl bg-indigo-600 px-4 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-40"
                >
                  发送
                </button>
              </div>
            </div>
          </>
        ) : (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 text-slate-400">
            <div className="text-lg font-medium text-slate-200">
              欢迎使用 Hmux Local ACP Multiplexer
            </div>
            <p className="text-xs text-slate-500">
              在左侧边栏新建一个或多个 ACP Agent 会话，支持嵌套子代理协作与统一审批
            </p>
            <button
              type="button"
              onClick={() => setNewModalOpen(true)}
              className="mt-2 rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500"
            >
              + 新建会话
            </button>
          </div>
        )}

        <LogDrawer tabId={state.activeTabId} />
      </main>

      <NewSessionModal />
    </div>
  );
}
