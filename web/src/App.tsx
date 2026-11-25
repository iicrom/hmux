import React, { useEffect, useRef, useState } from "react";
import { AgentsConfigModal } from "./components/AgentsConfigModal";
import { CommandPalette } from "./components/CommandPalette";
import { GlobalApprovalCenter } from "./components/GlobalApprovalCenter";
import { LogDrawer } from "./components/LogDrawer";
import { NewSessionModal } from "./components/NewSessionModal";
import { SessionPane } from "./components/SessionPane";
import { SidebarTree } from "./components/SidebarTree";
import { TopWorkspaceBar } from "./components/TopWorkspaceBar";
import { useHub } from "./store/hubStore";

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

  // Global keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      // Cmd+K or Ctrl+K -> Command Palette
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setCommandPaletteOpen(!state.commandPaletteOpen);
        return;
      }

      // Alt+N -> New Session Modal
      if (e.altKey && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setNewModalOpen(true, "primary");
        return;
      }

      // Alt+G -> Agents Config Modal
      if (e.altKey && e.key.toLowerCase() === "g") {
        e.preventDefault();
        setAgentsModalOpen(!state.agentsModalOpen);
        return;
      }

      // Alt+S -> Toggle Split View
      if (e.altKey && e.key.toLowerCase() === "s") {
        e.preventDefault();
        setSplitMode(!state.splitMode);
        return;
      }

      // Alt+A -> Toggle Global Approval Center
      if (e.altKey && e.key.toLowerCase() === "a") {
        e.preventDefault();
        setApprovalCenterOpen(!state.approvalCenterOpen);
        return;
      }

      // Alt+L -> Toggle Log Drawer
      if (e.altKey && e.key.toLowerCase() === "l") {
        e.preventDefault();
        setDrawerOpen(!state.drawerOpen);
        return;
      }

      // Alt+B -> Toggle Sidebar
      if (e.altKey && e.key.toLowerCase() === "b") {
        e.preventDefault();
        setSidebarCollapsed(!state.sidebarCollapsed);
        return;
      }

      // Alt+T -> Cycle Light/Dark Theme
      if (e.altKey && e.key.toLowerCase() === "t") {
        e.preventDefault();
        cycleThemeMode();
      }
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
      <AgentsConfigModal />
    </div>
  );
}
