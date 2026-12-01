import React, { useEffect, useRef, useState } from "react";
import { AgentsConfigModal } from "./components/AgentsConfigModal";
import { CommandPalette } from "./components/CommandPalette";
import { GlobalApprovalCenter } from "./components/GlobalApprovalCenter";
import { LogDrawer } from "./components/LogDrawer";
import { NewSessionModal } from "./components/NewSessionModal";
import { SessionCollaborationModal } from "./components/SessionCollaborationModal";
import { SessionPane } from "./components/SessionPane";
import { SidebarTree } from "./components/SidebarTree";
import { TopWorkspaceBar } from "./components/TopWorkspaceBar";
import { useHub } from "./store/hubStore";
import {
  handleEmacsReadlineKeyDown,
  isEditableElement,
} from "./utils/emacsReadline";

export default function App() {
  const {
    state,
    setCommandPaletteOpen,
    setNewModalOpen,
    setAgentsModalOpen,
    setSplitMode,
    setApprovalCenterOpen,
    setDrawerOpen,
    setSidebarCollapsed,
    cycleThemeMode,
  } = useHub();

  const [splitRatio, setSplitRatio] = useState(0.5);
  const stageRef = useRef<HTMLDivElement | null>(null);

  // Global keyboard shortcuts (preserving all Emacs-style Readline bindings in editable controls)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const inEditable = isEditableElement(e.target);
      const keyLower = e.key.toLowerCase();
      const code = e.code;

      // Cmd+K (macOS) or Ctrl+Shift+K (anytime) or Ctrl+K when NOT in an editable input -> Command Palette.
      // Inside inputs/textareas, Ctrl+K is strictly preserved as Emacs Readline `kill-line`.
      if (
        (e.metaKey && !e.ctrlKey && !e.altKey && keyLower === "k") ||
        (e.ctrlKey && !e.metaKey && !e.altKey && e.shiftKey && keyLower === "k") ||
        (e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && !inEditable && keyLower === "k")
      ) {
        e.preventDefault();
        setCommandPaletteOpen(!state.commandPaletteOpen);
        return;
      }

      // When focused inside an editable input/textarea, preserve all plain Alt+<key> (Meta) & Ctrl+<key>
      // bindings for Emacs Readline. Global workbench Alt shortcuts run when outside inputs or with Alt+Shift.
      if (e.altKey && !e.ctrlKey && !e.metaKey && (!inEditable || e.shiftKey)) {
        if (code === "KeyN" || keyLower === "n") {
          e.preventDefault();
          setNewModalOpen(true, "primary", null, "new");
          return;
        }
        if (code === "KeyH" || keyLower === "h") {
          e.preventDefault();
          setNewModalOpen(true, "primary", null, "history");
          return;
        }
        if (code === "KeyG" || keyLower === "g") {
          e.preventDefault();
          setAgentsModalOpen(!state.agentsModalOpen);
          return;
        }
        if (code === "KeyS" || keyLower === "s") {
          e.preventDefault();
          setSplitMode(!state.splitMode);
          return;
        }
        if (code === "KeyA" || keyLower === "a") {
          e.preventDefault();
          setApprovalCenterOpen(!state.approvalCenterOpen);
          return;
        }
        if (code === "KeyL" || keyLower === "l") {
          e.preventDefault();
          setDrawerOpen(!state.drawerOpen);
          return;
        }
        if (code === "KeyB" || keyLower === "b") {
          e.preventDefault();
          setSidebarCollapsed(!state.sidebarCollapsed);
          return;
        }
        if (code === "KeyT" || keyLower === "t") {
          e.preventDefault();
          cycleThemeMode();
          return;
        }
      }

      // Execute Emacs Readline editing bindings on any focused text <input> / <textarea>
      handleEmacsReadlineKeyDown(e);
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    state.commandPaletteOpen,
    state.agentsModalOpen,
    state.splitMode,
    state.approvalCenterOpen,
    state.drawerOpen,
    state.sidebarCollapsed,
    setCommandPaletteOpen,
    setNewModalOpen,
    setAgentsModalOpen,
    setSplitMode,
    setApprovalCenterOpen,
    setDrawerOpen,
    setSidebarCollapsed,
    cycleThemeMode,
  ]);

  const startSplitResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const container = stageRef.current;
    if (!container) return;

    const onMouseMove = (moveEvent: MouseEvent) => {
      const rect = container.getBoundingClientRect();
      if (rect.width <= 0) return;
      const ratio = (moveEvent.clientX - rect.left) / rect.width;
      setSplitRatio(Math.max(0.25, Math.min(0.75, ratio)));
    };

    const onMouseUp = () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  return (
    <div className="hmux-app-bg flex h-full w-full flex-col overflow-hidden">
      {/* Top Global Workbench Bar */}
      <TopWorkspaceBar />

      {/* Main Middle Area: Sidebar + Primary/Secondary Split Stage */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <SidebarTree />

        <main className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
          <div ref={stageRef} className="flex min-h-0 flex-1 overflow-hidden">
            {/* Primary Pane */}
            <div
              style={{
                width: state.splitMode ? `${splitRatio * 100}%` : "100%",
              }}
              className="flex h-full min-h-0 min-w-0 flex-col overflow-hidden"
            >
              <SessionPane tabId={state.activeTabId} pane="primary" />
            </div>

            {/* Split Divider & Secondary Pane */}
            {state.splitMode && (
              <>
                <div
                  onMouseDown={startSplitResize}
                  className="w-1.5 shrink-0 cursor-col-resize border-x border-[var(--border-subtle)] bg-[var(--bg-surface)] transition-colors hover:bg-indigo-500/60"
                  title="拖拽调节左右分屏比例"
                />
                <div
                  style={{ width: `${(1 - splitRatio) * 100}%` }}
                  className="flex h-full min-h-0 min-w-0 flex-col overflow-hidden"
                >
                  <SessionPane tabId={state.secondaryTabId} pane="secondary" />
                </div>
              </>
            )}
          </div>

          {/* Bottom Resizable ACP & Stderr Log Drawer */}
          <LogDrawer />
        </main>
      </div>

      {/* Overlays & Modals */}
      <GlobalApprovalCenter />
      <CommandPalette />
      <NewSessionModal />
      <SessionCollaborationModal />
      <AgentsConfigModal />
    </div>
  );
}
