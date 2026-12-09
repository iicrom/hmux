import React, { useState } from "react";
import { useHubActions } from "../store/hubStore";
import { IconHmuxLogo } from "./Icons";

export const AuthGate: React.FC = () => {
  const { loginWithToken } = useHubActions();
  const [token, setToken] = useState("");
  const [showToken, setShowToken] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = token.trim();
    if (!trimmed) {
      setError("请输入访问令牌（Access Token）");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      await loginWithToken(trimmed);
      setToken("");
    } catch (err) {
      setError(err instanceof Error ? err.message : "访问令牌验证失败");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="hmux-app-bg flex h-full w-full items-center justify-center p-6">
      <div className="hmux-panel w-full max-w-md rounded-2xl border border-[var(--border-subtle)] p-6 shadow-2xl">
        <div className="mb-5 flex items-center gap-3">
          <div className="flex h-11 w-11 shrink-0 items-center justify-center">
            <IconHmuxLogo
              size={42}
              className="text-indigo-600 dark:text-indigo-400"
            />
          </div>
          <div>
            <h1 className="text-base font-semibold text-[var(--text-primary)]">
              Hmux 访问验证
            </h1>
            <p className="text-xs text-[var(--text-secondary)]">
              当前服务端已启用访问令牌保护，请输入令牌以继续。
            </p>
          </div>
        </div>

        <form onSubmit={handleSubmit} className="space-y-4">
          <div>
            <label
              htmlFor="hmux-auth-token"
              className="mb-1.5 block text-xs font-medium text-[var(--text-secondary)]"
            >
              Access Token
            </label>
            <div className="relative flex items-center">
              <input
                id="hmux-auth-token"
                type={showToken ? "text" : "password"}
                value={token}
                onChange={(e) => setToken(e.target.value)}
                autoFocus
                autoComplete="current-password"
                placeholder="输入启动参数 --token 或 agents.json 中的 auth_token"
                className="w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-3 py-2 pr-16 text-sm text-[var(--text-primary)] outline-none transition-colors focus:border-indigo-500"
              />
              <button
                type="button"
                onClick={() => setShowToken((v) => !v)}
                className="absolute right-2 rounded px-2 py-1 text-xs text-[var(--text-secondary)] transition-colors hover:text-[var(--text-primary)]"
              >
                {showToken ? "隐藏" : "显示"}
              </button>
            </div>
          </div>

          {error && (
            <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-400">
              {error}
            </div>
          )}

          <button
            type="submit"
            disabled={submitting}
            className="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white transition-colors hover:bg-indigo-500 disabled:cursor-not-allowed disabled:opacity-60"
          >
            {submitting ? "正在验证..." : "解锁工作台"}
          </button>
        </form>
      </div>
    </div>
  );
};
