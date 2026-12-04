import React, { Suspense, useEffect, useRef, useState } from "react";
import { AuthGate } from "./components/AuthGate";
import { GlobalApprovalCenter } from "./components/GlobalApprovalCenter";
import { LogDrawer } from "./components/LogDrawer";
import { SessionPane } from "./components/SessionPane";
import { SidebarTree } from "./components/SidebarTree";
import { TopWorkspaceBar } from "./components/TopWorkspaceBar";
import {
  shallowEqual,
  useHubActions,
  useHubSelector,
  useHubStore,
  type HubState,
} from "./store/hubStore";
import {
  handleEmacsReadlineKeyDown,
  isEditableElement,
} from "./utils/emacsReadline";

// Heavy overlays are code-split and only mounted while their trigger is open,
// keeping the initial bundle lean and the streaming hot-path render tree small.
const CommandPalette = React.lazy(() =>
  import("./components/CommandPalette").then((m) => ({ default: m.CommandPalette }))
);
const NewSessionModal = React.lazy(() =>
  import("./components/NewSessionModal").then((m) => ({ default: m.NewSessionModal }))
);
const SessionCollaborationModal = React.lazy(() =>
  import("./components/SessionCollaborationModal").then((m) => ({
    default: m.SessionCollaborationModal,
  }))
);
const AgentsConfigModal = React.lazy(() =>
  import("./components/AgentsConfigModal").then((m) => ({ default: m.AgentsConfigModal }))
);
const QuotaOverviewModal = React.lazy(() =>
  import("./components/QuotaOverviewModal").then((m) => ({ default: m.QuotaOverviewModal }))
);

interface AppLayoutSlice {
  authStatus: HubState["authStatus"];
  splitMode: boolean;
  activeTabId: string | null;
  secondaryTabId: string | null;
  commandPaletteOpen: boolean;
  newModalOpen: boolean;
  agentsModalOpen: boolean;
  quotaModalOpen: boolean;
  sessionCollabModalTabId: string | null;
}

const selectAppLayout = (s: HubState): AppLayoutSlice => ({
  authStatus: s.authStatus,
  splitMode: s.splitMode,
  activeTabId: s.activeTabId,
  secondaryTabId: s.secondaryTabId,
  commandPaletteOpen: s.commandPaletteOpen,
  newModalOpen: s.newModalOpen,
  agentsModalOpen: s.agentsModalOpen,
  quotaModalOpen: s.quotaModalOpen,
  sessionCollabModalTabId: s.sessionCollabModalTabId,
});

export default function App() {
  const layout = useHubSelector(selectAppLayout, shallowEqual);
  const actions = useHubActions();
  const store = useHubStore();

  const [splitRatio, setSplitRatio] = useState(0.5);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const primaryPaneRef = useRef<HTMLDivElement | null>(null);
  const secondaryPaneRef = useRef<HTMLDivElement | null>(null);

  // Global keyboard shortcuts (preserving all Emacs-style Readline bindings in editable controls).
  // Flags are read from the store snapshot inside the handler, so this listener registers once.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const s = store.getState();
      if (s.authStatus !== "authenticated") return;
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
        actions.setCommandPaletteOpen(!s.commandPaletteOpen);
        return;
      }

      // When focused inside an editable input/textarea, preserve all plain Alt+<key> (Meta) & Ctrl+<key>
      // bindings for Emacs Readline. Global workbench Alt shortcuts run when outside inputs or with Alt+Shift.
      if (e.altKey && !e.ctrlKey && !e.metaKey && (!inEditable || e.shiftKey)) {
        if (code === "KeyN" || keyLower === "n") {
          e.preventDefault();
          actions.setNewModalOpen(true, "primary", null, "new");
          return;
        }
        if (code === "KeyH" || keyLower === "h") {
          e.preventDefault();
          actions.setNewModalOpen(true, "primary", null, "history");
          return;
        }
        if (code === "KeyG" || keyLower === "g") {
          e.preventDefault();
          actions.setAgentsModalOpen(!s.agentsModalOpen);
          return;
        }
        if (code === "KeyQ" || keyLower === "q") {
          e.preventDefault();
          actions.setQuotaModalOpen(!s.quotaModalOpen);
          return;
        }
        if (code === "KeyS" || keyLower === "s") {
          e.preventDefault();
          actions.setSplitMode(!s.splitMode);
          return;
        }
        if (code === "KeyA" || keyLower === "a") {
          e.preventDefault();
          actions.setApprovalCenterOpen(!s.approvalCenterOpen);
          return;
        }
        if (code === "KeyL" || keyLower === "l") {
          e.preventDefault();
          actions.setDrawerOpen(!s.drawerOpen);
          return;
        }
        if (code === "KeyB" || keyLower === "b") {
          e.preventDefault();
          actions.setSidebarCollapsed(!s.sidebarCollapsed);
          return;
        }
        if (code === "KeyT" || keyLower === "t") {
          e.preventDefault();
          actions.cycleThemeMode();
          return;
        }
      }

      // Execute Emacs Readline editing bindings on any focused text <input> / <textarea>
      handleEmacsReadlineKeyDown(e);
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [store, actions]);

  // Split resize: mutate pane DOM widths directly via rAF during the drag and
  // commit the final ratio to React state only once on mouseup (zero re-renders while dragging).
  const startSplitResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const container = stageRef.current;
    if (!container) return;

    let rafId: number | null = null;
    let latestRatio = splitRatio;

    const apply = () => {
      rafId = null;
      if (primaryPaneRef.current) {
        primaryPaneRef.current.style.width = `${latestRatio * 100}%`;
      }
      if (secondaryPaneRef.current) {
        secondaryPaneRef.current.style.width = `${(1 - latestRatio) * 100}%`;
      }
    };

    const onMouseMove = (moveEvent: MouseEvent) => {
      const rect = container.getBoundingClientRect();
      if (rect.width <= 0) return;
      const ratio = (moveEvent.clientX - rect.left) / rect.width;
      latestRatio = Math.max(0.25, Math.min(0.75, ratio));
      if (rafId === null) rafId = requestAnimationFrame(apply);
    };

    const onMouseUp = () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      setSplitRatio(latestRatio);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  if (layout.authStatus === "checking") {
    return (
      <div className="hmux-app-bg flex h-full w-full items-center justify-center text-xs text-[var(--text-secondary)]">
        Connecting to Hmux...
      </div>
    );
  }

  if (layout.authStatus === "required") {
    return <AuthGate />;
  }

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
              ref={primaryPaneRef}
              style={{
                width: layout.splitMode ? `${splitRatio * 100}%` : "100%",
              }}
              className="flex h-full min-h-0 min-w-0 flex-col overflow-hidden"
            >
              <SessionPane tabId={layout.activeTabId} pane="primary" />
            </div>

            {/* Split Divider & Secondary Pane */}
            {layout.splitMode && (
              <>
                <div
                  onMouseDown={startSplitResize}
                  className="w-1.5 shrink-0 cursor-col-resize border-x border-[var(--border-subtle)] bg-[var(--bg-surface)] transition-colors hover:bg-indigo-500/60"
                  title="拖拽调节左右分屏比例"
                />
                <div
                  ref={secondaryPaneRef}
                  style={{ width: `${(1 - splitRatio) * 100}%` }}
                  className="flex h-full min-h-0 min-w-0 flex-col overflow-hidden"
                >
                  <SessionPane tabId={layout.secondaryTabId} pane="secondary" />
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
      <Suspense fallback={null}>
        {layout.commandPaletteOpen && <CommandPalette />}
      </Suspense>
      <Suspense fallback={null}>
        {layout.newModalOpen && <NewSessionModal />}
      </Suspense>
      <Suspense fallback={null}>
        {layout.sessionCollabModalTabId !== null && <SessionCollaborationModal />}
      </Suspense>
      <Suspense fallback={null}>
        {layout.agentsModalOpen && <AgentsConfigModal />}
      </Suspense>
      <Suspense fallback={null}>
        {layout.quotaModalOpen && <QuotaOverviewModal />}
      </Suspense>
    </div>
  );
}
