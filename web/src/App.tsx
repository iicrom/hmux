import React, { Suspense, useEffect, useRef, useState } from "react";
import { AuthGate } from "./components/AuthGate";
import { GlobalApprovalCenter } from "./components/GlobalApprovalCenter";
import { LogDrawer } from "./components/LogDrawer";
import { PaneSwitcher } from "./components/PaneSwitcher";
import { SessionPane } from "./components/SessionPane";
import { SidebarTree } from "./components/SidebarTree";
import { TopWorkspaceBar } from "./components/TopWorkspaceBar";
import { useViewport } from "./hooks/useViewport";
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
const ShortcutsHelpModal = React.lazy(() =>
  import("./components/ShortcutsHelpModal").then((m) => ({ default: m.ShortcutsHelpModal }))
);
const FilePreviewPanel = React.lazy(() => import("./components/FilePreviewPanel"));
const TurnChangesPanel = React.lazy(() => import("./components/TurnChangesPanel"));
const GitStatusPanel = React.lazy(() => import("./components/GitStatusPanel"));

interface AppLayoutSlice {
  authStatus: HubState["authStatus"];
  splitMode: boolean;
  activeTabId: string | null;
  secondaryTabId: string | null;
  focusedPane: HubState["focusedPane"];
  commandPaletteOpen: boolean;
  newModalOpen: boolean;
  agentsModalOpen: boolean;
  quotaModalOpen: boolean;
  sessionCollabModalTabId: string | null;
  approvalCenterOpen: boolean;
  mobileSidebarOpen: boolean;
  shortcutsHelpOpen: boolean;
  filePreviewOpen: boolean;
  filePreviewMode: HubState["filePreviewMode"];
  turnChangesPanelOpen: boolean;
  turnChangesPanelMode: HubState["turnChangesPanelMode"];
  gitPanelOpen: boolean;
  gitPanelMode: HubState["gitPanelMode"];
}

const selectAppLayout = (s: HubState): AppLayoutSlice => ({
  authStatus: s.authStatus,
  splitMode: s.splitMode,
  activeTabId: s.activeTabId,
  secondaryTabId: s.secondaryTabId,
  focusedPane: s.focusedPane,
  commandPaletteOpen: s.commandPaletteOpen,
  newModalOpen: s.newModalOpen,
  agentsModalOpen: s.agentsModalOpen,
  quotaModalOpen: s.quotaModalOpen,
  sessionCollabModalTabId: s.sessionCollabModalTabId,
  approvalCenterOpen: s.approvalCenterOpen,
  mobileSidebarOpen: s.mobileSidebarOpen,
  shortcutsHelpOpen: s.shortcutsHelpOpen,
  filePreviewOpen: s.filePreviewOpen,
  filePreviewMode: s.filePreviewMode,
  turnChangesPanelOpen: s.turnChangesPanelOpen,
  turnChangesPanelMode: s.turnChangesPanelMode,
  gitPanelOpen: s.gitPanelOpen,
  gitPanelMode: s.gitPanelMode,
});

const SPLIT_MIN = 0.25;
const SPLIT_MAX = 0.75;

export default function App() {
  const layout = useHubSelector(selectAppLayout, shallowEqual);
  const actions = useHubActions();
  const store = useHubStore();
  const viewport = useViewport();

  const [splitRatio, setSplitRatio] = useState(0.5);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const primaryPaneRef = useRef<HTMLDivElement | null>(null);
  const secondaryPaneRef = useRef<HTMLDivElement | null>(null);

  // The keydown listener is registered once and reads viewport from a ref so a
  // breakpoint change never re-registers it.
  const viewportRef = useRef(viewport);
  viewportRef.current = viewport;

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

      // `?` opens the shortcut reference. Gated on !inEditable so it can never
      // swallow a character while typing, and Shift+Slash is untouched by the
      // Readline Ctrl branch (which bails on shiftKey).
      if (
        !inEditable &&
        !e.metaKey &&
        !e.ctrlKey &&
        !e.altKey &&
        (e.key === "?" || (e.shiftKey && code === "Slash"))
      ) {
        const otherOverlayOpen =
          s.commandPaletteOpen ||
          s.newModalOpen ||
          s.agentsModalOpen ||
          s.quotaModalOpen ||
          s.sessionCollabModalTabId !== null ||
          s.approvalCenterOpen ||
          s.mobileSidebarOpen ||
          (s.filePreviewOpen && (s.filePreviewMode === "modal" || !viewportRef.current.isSplitCapable)) ||
          (s.turnChangesPanelOpen && (s.turnChangesPanelMode === "modal" || !viewportRef.current.isSplitCapable)) ||
          (s.gitPanelOpen && (s.gitPanelMode === "modal" || !viewportRef.current.isSplitCapable));
        if (!otherOverlayOpen) {
          e.preventDefault();
          actions.setShortcutsHelpOpen(!s.shortcutsHelpOpen);
          return;
        }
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
          // The overlay drawer and the docked sidebar keep separate state so a
          // phone visit never rewrites the desktop preference.
          if (viewportRef.current.isDrawerLayout) {
            actions.setMobileSidebarOpen(!s.mobileSidebarOpen);
          } else {
            actions.setSidebarCollapsed(!s.sidebarCollapsed);
          }
          return;
        }
        if (code === "KeyT" || keyLower === "t") {
          e.preventDefault();
          actions.cycleThemeMode();
          return;
        }
        if (code === "KeyD" || keyLower === "d") {
          e.preventDefault();
          if (s.turnChangesPanelOpen) {
            actions.setTurnChangesPanelOpen(false);
          } else if (s.activeTabId) {
            actions.openTurnChangesPanel(s.activeTabId);
          }
          return;
        }
        if (code === "KeyI" || keyLower === "i") {
          e.preventDefault();
          if (s.gitPanelOpen) {
            actions.setGitPanelOpen(false);
          } else if (s.activeTabId) {
            actions.openGitPanel(s.activeTabId);
          }
          return;
        }
      }

      // Execute Emacs Readline editing bindings on any focused text <input> / <textarea>
      handleEmacsReadlineKeyDown(e);
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [store, actions]);

  // Leaving drawer layout must not leave an overlay covering the stage.
  useEffect(() => {
    actions.setMobileSidebarOpen(false);
  }, [viewport.isDrawerLayout, actions]);

  // Split resize: mutate pane DOM widths directly via rAF during the drag and
  // commit the final ratio to React state only once on release (zero re-renders while dragging).
  const startSplitResize = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const container = stageRef.current;
    if (!container) return;
    const handle = e.currentTarget;
    handle.setPointerCapture(e.pointerId);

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

    const onPointerMove = (moveEvent: PointerEvent) => {
      const rect = container.getBoundingClientRect();
      if (rect.width <= 0) return;
      const ratio = (moveEvent.clientX - rect.left) / rect.width;
      latestRatio = Math.max(SPLIT_MIN, Math.min(SPLIT_MAX, ratio));
      if (rafId === null) rafId = requestAnimationFrame(apply);
    };

    const finish = () => {
      handle.removeEventListener("pointermove", onPointerMove);
      handle.removeEventListener("pointerup", finish);
      handle.removeEventListener("pointercancel", finish);
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      setSplitRatio(latestRatio);
    };

    handle.addEventListener("pointermove", onPointerMove);
    handle.addEventListener("pointerup", finish);
    handle.addEventListener("pointercancel", finish);
  };

  const nudgeSplit = (delta: number) => {
    setSplitRatio((prev) => Math.max(SPLIT_MIN, Math.min(SPLIT_MAX, prev + delta)));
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

  // Narrow layouts show one pane at a time and let the switcher flip between
  // them, instead of squeezing two transcripts into ~180px each.
  const dockTurnChangesInSplit =
    layout.turnChangesPanelOpen &&
    layout.turnChangesPanelMode === "split" &&
    viewport.isSplitCapable &&
    !layout.approvalCenterOpen;
  const showTurnChangesModal = layout.turnChangesPanelOpen && !dockTurnChangesInSplit;

  const dockGitInSplit =
    layout.gitPanelOpen &&
    layout.gitPanelMode === "split" &&
    viewport.isSplitCapable &&
    !layout.approvalCenterOpen &&
    !dockTurnChangesInSplit;
  const showGitModal = layout.gitPanelOpen && !dockGitInSplit;

  const dockPreviewInSplit =
    layout.filePreviewOpen &&
    layout.filePreviewMode === "split" &&
    viewport.isSplitCapable &&
    !layout.approvalCenterOpen &&
    !dockTurnChangesInSplit &&
    !dockGitInSplit;
  const showPreviewModal = layout.filePreviewOpen && !dockPreviewInSplit;
  const showBothPanes =
    dockTurnChangesInSplit ||
    dockGitInSplit ||
    dockPreviewInSplit ||
    (layout.splitMode && viewport.isSplitCapable);
  const visiblePane = layout.splitMode ? layout.focusedPane : "primary";

  return (
    <div className="hmux-app-bg flex h-full w-full flex-col overflow-hidden">
      {/* Top Global Workbench Bar */}
      <TopWorkspaceBar />

      {/* Main Middle Area: Sidebar + Primary/Secondary Split Stage */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <SidebarTree variant={viewport.isDrawerLayout ? "drawer" : "docked"} />

        <main className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
          <div ref={stageRef} className="flex min-h-0 flex-1 overflow-hidden">
            {showBothPanes ? (
              <>
                {/* Primary Pane */}
                <div
                  ref={primaryPaneRef}
                  style={{ width: `${splitRatio * 100}%` }}
                  className="flex h-full min-h-0 min-w-0 flex-col overflow-hidden"
                >
                  <SessionPane tabId={layout.activeTabId} pane="primary" />
                </div>

                {/* Split Divider */}
                <div
                  role="separator"
                  aria-orientation="vertical"
                  aria-label="左右分屏比例"
                  aria-valuenow={Math.round(splitRatio * 100)}
                  aria-valuemin={SPLIT_MIN * 100}
                  aria-valuemax={SPLIT_MAX * 100}
                  tabIndex={0}
                  onPointerDown={startSplitResize}
                  onKeyDown={(e) => {
                    if (e.key === "ArrowLeft") {
                      e.preventDefault();
                      nudgeSplit(-0.02);
                    } else if (e.key === "ArrowRight") {
                      e.preventDefault();
                      nudgeSplit(0.02);
                    } else if (e.key === "Home") {
                      e.preventDefault();
                      setSplitRatio(SPLIT_MIN);
                    } else if (e.key === "End") {
                      e.preventDefault();
                      setSplitRatio(SPLIT_MAX);
                    }
                  }}
                  className="relative w-1.5 shrink-0 cursor-col-resize touch-none border-x border-[var(--border-subtle)] bg-[var(--bg-surface)] transition-colors after:absolute after:inset-y-0 after:-inset-x-1.5 after:content-[''] hover:bg-indigo-500/60 focus-visible:bg-indigo-500/60"
                  title="拖拽或使用 ←/→ 调节左右分屏比例"
                />

                {/* Secondary Pane (either docked File Preview or Secondary Session) */}
                <div
                  ref={secondaryPaneRef}
                  style={{ width: `${(1 - splitRatio) * 100}%` }}
                  className="flex h-full min-h-0 min-w-0 flex-col overflow-hidden"
                >
                  {dockTurnChangesInSplit ? (
                    <Suspense
                      fallback={
                        <div className="flex flex-1 items-center justify-center bg-[var(--bg-panel)] text-xs text-[var(--text-muted)]">
                          正在加载轮次变更面板…
                        </div>
                      }
                    >
                      <TurnChangesPanel variant="split" canDock={viewport.isSplitCapable} />
                    </Suspense>
                  ) : dockGitInSplit ? (
                    <Suspense
                      fallback={
                        <div className="flex flex-1 items-center justify-center bg-[var(--bg-panel)] text-xs text-[var(--text-muted)]">
                          正在加载 Git 状态面板…
                        </div>
                      }
                    >
                      <GitStatusPanel variant="split" canDock={viewport.isSplitCapable} />
                    </Suspense>
                  ) : dockPreviewInSplit ? (
                    <Suspense
                      fallback={
                        <div className="flex flex-1 items-center justify-center bg-[var(--bg-panel)] text-xs text-[var(--text-muted)]">
                          正在加载文件预览…
                        </div>
                      }
                    >
                      <FilePreviewPanel variant="split" canDock={viewport.isSplitCapable} />
                    </Suspense>
                  ) : (
                    <SessionPane tabId={layout.secondaryTabId} pane="secondary" />
                  )}
                </div>
              </>
            ) : (
              <div className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
                {layout.splitMode && <PaneSwitcher />}
                <SessionPane
                  tabId={
                    visiblePane === "secondary" ? layout.secondaryTabId : layout.activeTabId
                  }
                  pane={visiblePane}
                />
              </div>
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
      <Suspense fallback={null}>
        {layout.shortcutsHelpOpen && <ShortcutsHelpModal />}
      </Suspense>
      <Suspense fallback={null}>
        {showPreviewModal && (
          <FilePreviewPanel variant="modal" canDock={viewport.isSplitCapable} />
        )}
      </Suspense>
      <Suspense fallback={null}>
        {showTurnChangesModal && (
          <TurnChangesPanel variant="modal" canDock={viewport.isSplitCapable} />
        )}
      </Suspense>
      <Suspense fallback={null}>
        {showGitModal && (
          <GitStatusPanel variant="modal" canDock={viewport.isSplitCapable} />
        )}
      </Suspense>
    </div>
  );
}
