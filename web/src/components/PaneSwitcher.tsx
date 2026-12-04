import React from "react";
import {
  shallowEqual,
  useHubActions,
  useHubSelector,
  type HubState,
} from "../store/hubStore";
import type { PaneTarget, TabStatus } from "../types/protocol";
import { IconSwap, IconX } from "./Icons";
import { StatusDot } from "./StatusBadge";

interface PaneSwitcherSlice {
  activeTabId: string | null;
  secondaryTabId: string | null;
  focusedPane: PaneTarget;
  primaryStatus: TabStatus | null;
  secondaryStatus: TabStatus | null;
}

const selectPaneSwitcher = (s: HubState): PaneSwitcherSlice => ({
  activeTabId: s.activeTabId,
  secondaryTabId: s.secondaryTabId,
  focusedPane: s.focusedPane,
  primaryStatus: s.activeTabId ? (s.sessions[s.activeTabId]?.status ?? null) : null,
  secondaryStatus: s.secondaryTabId ? (s.sessions[s.secondaryTabId]?.status ?? null) : null,
});

/**
 * Shown when split mode is on but the viewport cannot fit two panes: the stage
 * renders a single pane and this rail flips which one is visible.
 */
export const PaneSwitcher: React.FC = React.memo(function PaneSwitcher() {
  const data = useHubSelector(selectPaneSwitcher, shallowEqual);
  const { setFocusedPane, swapPanes, setSplitMode } = useHubActions();

  const panes: { id: PaneTarget; label: string; status: TabStatus | null }[] = [
    { id: "primary", label: "主屏", status: data.primaryStatus },
    { id: "secondary", label: "副屏", status: data.secondaryStatus },
  ];

  return (
    <div
      role="tablist"
      aria-label="分屏会话切换"
      className="hmux-panel-alt flex shrink-0 items-center gap-1 border-b border-[var(--border-subtle)] px-2 py-1"
    >
      {panes.map((pane) => (
        <button
          key={pane.id}
          type="button"
          role="tab"
          aria-selected={data.focusedPane === pane.id}
          onClick={() => setFocusedPane(pane.id)}
          className={`hmux-btn hmux-btn-sm flex-1 ${
            data.focusedPane === pane.id ? "hmux-btn-primary" : "hmux-btn-ghost"
          }`}
        >
          {pane.status && <StatusDot status={pane.status} size="sm" />}
          <span>{pane.label}</span>
        </button>
      ))}

      <button
        type="button"
        onClick={swapPanes}
        disabled={!data.secondaryTabId}
        className="hmux-btn hmux-btn-icon hmux-btn-ghost"
        title="交换主屏与副屏会话"
        aria-label="交换主屏与副屏会话"
      >
        <IconSwap size={13} />
      </button>
      <button
        type="button"
        onClick={() => setSplitMode(false)}
        className="hmux-btn hmux-btn-icon hmux-btn-ghost"
        title="退出分屏模式"
        aria-label="退出分屏模式"
      >
        <IconX size={14} />
      </button>
    </div>
  );
});
