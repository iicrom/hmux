import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useSyncExternalStore,
} from "react";
import type {
  ActiveUrlElicitation,
  AgentInfo,
  AgentQuotaSnapshot,
  AgentQuotasListResponse,
  AgentSessionCapabilities,
  AgentUpsertPayload,
  AvailableCommand,
  CollaborationConfig,
  DebugLogEntry,
  ElicitationDecisionPayload,
  ElicitationRequestPayload,
  FilePreviewMode,
  FilePreviewTab,
  FilePreviewTarget,
  GitCommitDetailResponse,
  GitDiffDetailResponse,
  GitDiffScope,
  GitLogResponse,
  GitStatusResponse,
  ListHistoricalSessionsResponse,
  LoadHistoricalSessionPayload,
  NewModalTab,
  PaneTarget,
  PendingApprovalsSnapshot,
  PendingElicitationItem,
  PendingPermissionItem,
  PermissionRequestPayload,
  ProbeAgentModesResponse,
  ProjectCheckResponse,
  ResolvedTheme,
  SessionConfigOption,
  SessionCost,
  SessionModesSnapshot,
  SessionNotificationPayload,
  SessionOrigin,
  SessionSnapshot,
  SessionTurnChangesSummary,
  SubAgentSummary,
  TabStatus,
  TestAgentQuotaPayload,
  ThemeMode,
  TimelineItem,
  TokenUsageBreakdown,
  ToolCallData,
  TurnFileDiffResponse,
  WsEnvelope,
} from "../types/protocol";

import { getBasename, normalizePreviewTabId } from "../utils/fileLinks";

const STORAGE_KEYS = {
  THEME: "hmux.theme",
  RECENT_CWDS: "hmux.recent_cwds",
  SIDEBAR_WIDTH: "hmux.sidebar_width",
  DRAWER_HEIGHT: "hmux.drawer_height",
  FILE_PREVIEW_MODE: "hmux.file_preview_mode",
  TURN_CHANGES_MODE: "hmux.turn_changes_mode",
  GIT_PANEL_MODE: "hmux.git_panel_mode",
};

function loadSavedPanelMode(key: string): FilePreviewMode {
  if (typeof window === "undefined") return "split";
  try {
    const saved = window.localStorage.getItem(key);
    if (saved === "split" || saved === "modal") return saved;
  } catch {
    // ignore storage errors
  }
  return "split";
}

function loadInitialFilePreviewMode(): FilePreviewMode {
  return loadSavedPanelMode(STORAGE_KEYS.FILE_PREVIEW_MODE);
}

function loadInitialThemeMode(): ThemeMode {
  if (typeof window === "undefined") return "dark";
  const saved = window.localStorage.getItem(STORAGE_KEYS.THEME);
  if (saved === "light" || saved === "dark" || saved === "system") {
    return saved;
  }
  return "dark";
}

function resolveTheme(mode: ThemeMode): ResolvedTheme {
  if (mode === "light" || mode === "dark") return mode;
  if (typeof window !== "undefined" && window.matchMedia) {
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  return "dark";
}

function loadRecentCwds(): string[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = window.localStorage.getItem(STORAGE_KEYS.RECENT_CWDS);
    if (!raw) return ["/Volumes/Untitled/Projects/hmux"];
    const parsed = JSON.parse(raw) as unknown;
    if (Array.isArray(parsed)) {
      const valid = parsed.filter((x): x is string => typeof x === "string" && x.trim().length > 0);
      return valid.length > 0 ? valid.slice(0, 8) : ["/Volumes/Untitled/Projects/hmux"];
    }
  } catch {
    // ignore storage errors
  }
  return ["/Volumes/Untitled/Projects/hmux"];
}

function loadNumberPref(key: string, fallback: number, min: number, max: number): number {
  if (typeof window === "undefined") return fallback;
  const val = Number(window.localStorage.getItem(key));
  if (Number.isFinite(val) && val >= min && val <= max) return val;
  return fallback;
}

export interface HubState {
  agents: AgentInfo[];
  sessions: Record<string, SessionSnapshot>;
  sessionOrder: string[];
  activeTabId: string | null;
  secondaryTabId: string | null;
  splitMode: boolean;
  focusedPane: PaneTarget;
  timelines: Record<string, TimelineItem[]>;
  pendingPermissions: Record<string, PermissionRequestPayload[]>;
  pendingElicitations: Record<string, ElicitationRequestPayload[]>;
  approvalsVersion: number;
  activeUrlElicitations: Record<string, ActiveUrlElicitation[]>;
  logs: Record<string, DebugLogEntry[]>;
  authStatus: "checking" | "required" | "authenticated";
  authRequired: boolean;
  wsConnected: boolean;
  drawerOpen: boolean;
  drawerHeight: number;
  sidebarWidth: number;
  sidebarCollapsed: boolean;
  /** Overlay sidebar visibility on drawer layouts. Ephemeral, never persisted,
   *  and independent of `sidebarCollapsed` so a phone visit cannot clobber the
   *  desktop preference. */
  mobileSidebarOpen: boolean;
  shortcutsHelpOpen: boolean;
  newModalOpen: boolean;
  newModalTargetPane: PaneTarget;
  newModalInitialAgentId: string | null;
  newModalInitialTab: NewModalTab;
  agentsModalOpen: boolean;
  agentsModalInitialAgentId: string | null;
  quotaModalOpen: boolean;
  quotasByAgent: Record<string, AgentQuotaSnapshot>;
  sessionCollabModalTabId: string | null;
  approvalCenterOpen: boolean;
  commandPaletteOpen: boolean;
  filePreviewMode: FilePreviewMode;
  filePreviewOpen: boolean;
  filePreviewTabs: FilePreviewTab[];
  activeFilePreviewTabId: string | null;
  turnChangesByTab: Record<string, SessionTurnChangesSummary>;
  gitStatusByTab: Record<string, GitStatusResponse>;
  turnChangesPanelOpen: boolean;
  turnChangesPanelMode: FilePreviewMode;
  turnChangesTabId: string | null;
  turnChangesSelectedTurnId: string | null;
  gitPanelOpen: boolean;
  gitPanelMode: FilePreviewMode;
  gitPanelTabId: string | null;
  scrollToMessageRequest: {
    tabId: string;
    messageId?: string | null;
    turnIndex?: number;
    seq: number;
  } | null;
  themeMode: ThemeMode;
  resolvedTheme: ResolvedTheme;
  recentCwds: string[];
}

const initialThemeMode = loadInitialThemeMode();

const initialState: HubState = {
  agents: [],
  sessions: {},
  sessionOrder: [],
  activeTabId: null,
  secondaryTabId: null,
  splitMode: false,
  focusedPane: "primary",
  timelines: {},
  pendingPermissions: {},
  pendingElicitations: {},
  approvalsVersion: 0,
  activeUrlElicitations: {},
  logs: {},
  authStatus: "checking",
  authRequired: false,
  wsConnected: false,
  drawerOpen: false,
  drawerHeight: loadNumberPref(STORAGE_KEYS.DRAWER_HEIGHT, 240, 150, 560),
  sidebarWidth: loadNumberPref(STORAGE_KEYS.SIDEBAR_WIDTH, 288, 220, 460),
  sidebarCollapsed: false,
  mobileSidebarOpen: false,
  shortcutsHelpOpen: false,
  newModalOpen: false,
  newModalTargetPane: "primary",
  newModalInitialAgentId: null,
  newModalInitialTab: "new",
  agentsModalOpen: false,
  agentsModalInitialAgentId: null,
  quotaModalOpen: false,
  quotasByAgent: {},
  sessionCollabModalTabId: null,
  approvalCenterOpen: false,
  commandPaletteOpen: false,
  filePreviewMode: loadInitialFilePreviewMode(),
  filePreviewOpen: false,
  filePreviewTabs: [],
  activeFilePreviewTabId: null,
  turnChangesByTab: {},
  gitStatusByTab: {},
  turnChangesPanelOpen: false,
  turnChangesPanelMode: loadSavedPanelMode(STORAGE_KEYS.TURN_CHANGES_MODE),
  turnChangesTabId: null,
  turnChangesSelectedTurnId: null,
  gitPanelOpen: false,
  gitPanelMode: loadSavedPanelMode(STORAGE_KEYS.GIT_PANEL_MODE),
  gitPanelTabId: null,
  scrollToMessageRequest: null,
  themeMode: initialThemeMode,
  resolvedTheme: resolveTheme(initialThemeMode),
  recentCwds: loadRecentCwds(),
};

type Action =
  | { type: "SET_AGENTS"; agents: AgentInfo[] }
  | { type: "HYDRATE_SESSIONS"; sessions: SessionSnapshot[] }
  | { type: "HYDRATE_TAB_EVENTS"; tabId: string; events: WsEnvelope[] }
  | {
      type: "SYNC_APPROVALS";
      snapshot: PendingApprovalsSnapshot;
      force?: boolean;
    }
  | { type: "REMOVE_PENDING_PERMISSION"; requestId: string }
  | { type: "REMOVE_PENDING_ELICITATION"; requestId: string }
  | { type: "SELECT_TAB"; tabId: string | null; pane?: PaneTarget }
  | { type: "OPEN_IN_SPLIT"; tabId: string }
  | { type: "SET_SPLIT_MODE"; enabled: boolean }
  | { type: "SWAP_PANES" }
  | { type: "SET_FOCUSED_PANE"; pane: PaneTarget }
  | {
      type: "SET_AUTH_STATE";
      authStatus: HubState["authStatus"];
      authRequired: boolean;
    }
  | { type: "SET_WS_CONNECTED"; connected: boolean }
  | { type: "SET_DRAWER_OPEN"; open: boolean }
  | { type: "SET_DRAWER_HEIGHT"; height: number }
  | { type: "SET_SIDEBAR_WIDTH"; width: number }
  | { type: "SET_SIDEBAR_COLLAPSED"; collapsed: boolean }
  | { type: "SET_MOBILE_SIDEBAR_OPEN"; open: boolean }
  | { type: "SET_SHORTCUTS_HELP_OPEN"; open: boolean }
  | {
      type: "SET_NEW_MODAL_OPEN";
      open: boolean;
      targetPane?: PaneTarget;
      initialAgentId?: string | null;
      initialTab?: NewModalTab;
    }
  | {
      type: "SET_AGENTS_MODAL_OPEN";
      open: boolean;
      initialAgentId?: string | null;
    }
  | { type: "SET_QUOTA_MODAL_OPEN"; open: boolean }
  | { type: "UPSERT_AGENT_QUOTA"; snapshot: AgentQuotaSnapshot }
  | { type: "SET_ALL_AGENT_QUOTAS"; items: AgentQuotaSnapshot[] }
  | { type: "SET_SESSION_COLLAB_MODAL_TAB_ID"; tabId: string | null }
  | { type: "SET_APPROVAL_CENTER_OPEN"; open: boolean }
  | { type: "SET_COMMAND_PALETTE_OPEN"; open: boolean }
  | { type: "OPEN_FILE_PREVIEW"; target: FilePreviewTarget }
  | { type: "SELECT_FILE_PREVIEW_TAB"; tabId: string }
  | { type: "CLOSE_FILE_PREVIEW_TAB"; tabId: string }
  | { type: "CLOSE_ALL_FILE_PREVIEWS" }
  | { type: "SET_FILE_PREVIEW_OPEN"; open: boolean }
  | { type: "SET_FILE_PREVIEW_MODE"; mode: FilePreviewMode }
  | {
      type: "SET_TURN_CHANGES_SUMMARY";
      tabId: string;
      summary: SessionTurnChangesSummary;
    }
  | {
      type: "SET_GIT_STATUS";
      tabId: string;
      status: GitStatusResponse;
    }
  | {
      type: "OPEN_TURN_CHANGES_PANEL";
      tabId: string;
      turnId?: string | null;
    }
  | { type: "SET_TURN_CHANGES_PANEL_OPEN"; open: boolean }
  | { type: "SET_TURN_CHANGES_PANEL_MODE"; mode: FilePreviewMode }
  | { type: "SET_TURN_CHANGES_SELECTED_TURN_ID"; turnId: string | null }
  | { type: "OPEN_GIT_PANEL"; tabId: string }
  | { type: "SET_GIT_PANEL_OPEN"; open: boolean }
  | { type: "SET_GIT_PANEL_MODE"; mode: FilePreviewMode }
  | {
      type: "REQUEST_SCROLL_TO_MESSAGE";
      tabId: string;
      messageId?: string | null;
      turnIndex?: number;
    }
  | {
      type: "UPDATE_FILE_PREVIEW_TAB_META";
      tabId: string;
      resolvedPath: string;
      label: string;
    }
  | { type: "SET_THEME_MODE"; mode: ThemeMode; resolved: ResolvedTheme }
  | { type: "SET_RECENT_CWDS"; cwds: string[] }
  | { type: "APPEND_USER_PROMPT"; tabId: string; text: string }
  | { type: "APPEND_ASSISTANT_MESSAGE"; tabId: string; text: string }
  | { type: "CLEAR_TIMELINE"; tabId: string }
  | { type: "SET_SESSION_CONFIG_OPTIONS"; tabId: string; configOptions: SessionConfigOption[] }
  | { type: "MERGE_SESSION_MODE_SNAPSHOT"; snapshot: SessionSnapshot }
  | { type: "MERGE_SESSION_COLLAB_SNAPSHOT"; snapshot: SessionSnapshot }
  | {
      type: "TRACK_URL_ELICITATION";
      tabId: string;
      item: ActiveUrlElicitation;
    }
  | {
      type: "DISMISS_URL_ELICITATION";
      tabId: string;
      elicitationId: string;
    }
  | { type: "CLEAR_LOGS"; tabId: string }
  | { type: "WS_EVENT"; envelope: WsEnvelope }
  | { type: "WS_EVENT_BATCH"; envelopes: WsEnvelope[] };

let seqCounter = 0;
function nextId(prefix: string): string {
  seqCounter += 1;
  return `${prefix}-${Date.now()}-${seqCounter}`;
}

function appendLog(
  logs: Record<string, DebugLogEntry[]>,
  tabId: string,
  entry: DebugLogEntry
): Record<string, DebugLogEntry[]> {
  const existing = logs[tabId] ?? [];
  const next = existing.length >= 1000 ? existing.slice(existing.length - 999) : existing;
  return {
    ...logs,
    [tabId]: [...next, entry],
  };
}

function finalizeTrailingThought(
  list: TimelineItem[],
  endedAt: number
): TimelineItem[] {
  if (list.length === 0) return list;
  const last = list[list.length - 1];
  if (last.kind !== "thought" || last.endedAt !== undefined) {
    return list;
  }
  const copy = [...list];
  copy[copy.length - 1] = {
    ...last,
    endedAt: Math.max(endedAt, last.updatedAt ?? last.timestamp),
  };
  return copy;
}

function ensureSubagentTimelineItem(
  timelines: Record<string, TimelineItem[]>,
  parentTabId: string,
  childSnap: SessionSnapshot,
  timestamp: number
): Record<string, TimelineItem[]> {
  const list = timelines[parentTabId] ?? [];
  if (list.some((item) => item.kind === "subagent" && item.childTabId === childSnap.tab_id)) {
    return timelines;
  }
  return {
    ...timelines,
    [parentTabId]: [
      ...list,
      {
        id: nextId("subagent"),
        kind: "subagent",
        childTabId: childSnap.tab_id,
        agentId: childSnap.agent_id,
        agentName: childSnap.agent_name,
        subAgentMode: childSnap.sub_agent_mode,
        timestamp,
      },
    ],
  };
}

function extractModelFromConfigOptions(opts: SessionConfigOption[]): string | undefined {
  const opt = opts.find(
    (o) =>
      o.type === "select" &&
      (o.category === "model" || o.id.toLowerCase() === "model")
  );
  if (opt && opt.type === "select" && opt.currentValue.trim()) {
    return opt.currentValue.trim();
  }
  return undefined;
}

function sameSessionCost(
  a: SessionCost | null | undefined,
  b: SessionCost | null | undefined
): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return a.amount === b.amount && a.currency === b.currency;
}

function removePendingItemById<T extends { request_id: string }>(
  map: Record<string, T[]>,
  requestId: string,
  preferredTabId?: string
): Record<string, T[]> {
  if (!requestId) return map;
  if (preferredTabId && map[preferredTabId]?.some((item) => item.request_id === requestId)) {
    const filtered = map[preferredTabId].filter((item) => item.request_id !== requestId);
    const next = { ...map };
    if (filtered.length > 0) {
      next[preferredTabId] = filtered;
    } else {
      delete next[preferredTabId];
    }
    return next;
  }
  let changed = false;
  const next: Record<string, T[]> = {};
  for (const [tid, list] of Object.entries(map)) {
    if (!list || list.length === 0) continue;
    if (list.some((item) => item.request_id === requestId)) {
      changed = true;
      const filtered = list.filter((item) => item.request_id !== requestId);
      if (filtered.length > 0) {
        next[tid] = filtered;
      }
    } else {
      next[tid] = list;
    }
  }
  return changed ? next : map;
}

function applyApprovalsSnapshot(
  state: HubState,
  snapshot: PendingApprovalsSnapshot | null | undefined,
  force = false
): HubState {
  if (!snapshot || typeof snapshot !== "object") return state;
  const snapVersion =
    typeof snapshot.version === "number" && Number.isFinite(snapshot.version)
      ? snapshot.version
      : 0;
  if (!force && snapVersion < state.approvalsVersion) {
    return state;
  }

  const nextPermissions: Record<string, PermissionRequestPayload[]> = {};
  if (snapshot.permissions && typeof snapshot.permissions === "object") {
    for (const [tid, list] of Object.entries(snapshot.permissions)) {
      if (Array.isArray(list) && list.length > 0) {
        nextPermissions[tid] = list;
      }
    }
  }

  const nextElicitations: Record<string, ElicitationRequestPayload[]> = {};
  if (snapshot.elicitations && typeof snapshot.elicitations === "object") {
    for (const [tid, list] of Object.entries(snapshot.elicitations)) {
      if (Array.isArray(list) && list.length > 0) {
        nextElicitations[tid] = list;
      }
    }
  }

  return {
    ...state,
    pendingPermissions: nextPermissions,
    pendingElicitations: nextElicitations,
    approvalsVersion: force ? snapVersion : Math.max(state.approvalsVersion, snapVersion),
  };
}

function applyWsEnvelope(
  state: HubState,
  envelope: WsEnvelope,
  isReplay = false
): HubState {
  const { tab_id, type, timestamp, payload } = envelope;

  switch (type) {
    case "session_created": {
      const snap = payload as SessionSnapshot;
      const existing = state.sessions[snap.tab_id];
      // Prevent a late `session_created` snapshot with status="starting" from overwriting
      // a session that has already transitioned to "idle" or "running" via `session_status`.
      const mergedSnap: SessionSnapshot = existing
        ? {
            ...existing,
            ...snap,
            status:
              snap.status === "starting" && existing.status !== "starting"
                ? existing.status
                : snap.status,
            acp_session_id: snap.acp_session_id ?? existing.acp_session_id,
            title: snap.title ?? existing.title,
            updated_at: snap.updated_at ?? existing.updated_at,
            origin: snap.origin ?? existing.origin,
            session_capabilities:
              snap.session_capabilities ?? existing.session_capabilities,
            max_depth: snap.max_depth ?? existing.max_depth,
            collaboration_enabled:
              snap.collaboration_enabled ?? existing.collaboration_enabled,
            mcp_injected: snap.mcp_injected ?? existing.mcp_injected,
            collaboration:
              snap.collaboration !== undefined ? snap.collaboration : existing.collaboration,
            applied_session_mode:
              snap.applied_session_mode !== undefined
                ? snap.applied_session_mode
                : existing.applied_session_mode,
            applied_model:
              snap.applied_model !== undefined
                ? snap.applied_model
                : existing.applied_model,
            session_modes:
              snap.session_modes !== undefined ? snap.session_modes : existing.session_modes,
            error_message: snap.error_message ?? existing.error_message,
            config_options:
              snap.config_options && snap.config_options.length > 0
                ? snap.config_options
                : (existing.config_options ?? []),
            available_commands:
              snap.available_commands && snap.available_commands.length > 0
                ? snap.available_commands
                : (existing.available_commands ?? []),
          }
        : snap;
      const sessions = { ...state.sessions, [snap.tab_id]: mergedSnap };
      let timelines = state.timelines;

      if (snap.parent_tab_id) {
        if (sessions[snap.parent_tab_id]) {
          const parent = sessions[snap.parent_tab_id];
          if (!parent.child_tab_ids.includes(snap.tab_id)) {
            sessions[snap.parent_tab_id] = {
              ...parent,
              child_tab_ids: [...parent.child_tab_ids, snap.tab_id],
            };
          }
        }
        timelines = ensureSubagentTimelineItem(
          timelines,
          snap.parent_tab_id,
          snap,
          timestamp
        );
      }

      const sessionOrder = state.sessionOrder.includes(snap.tab_id)
        ? state.sessionOrder
        : [...state.sessionOrder, snap.tab_id];
      const activeTabId =
        state.activeTabId ?? (snap.parent_tab_id === null ? snap.tab_id : state.activeTabId);

      // If split mode is open without a secondary tab, and a child session spawns for activeTabId, auto-populate secondary pane
      const secondaryTabId =
        state.splitMode && !state.secondaryTabId && snap.parent_tab_id === activeTabId
          ? snap.tab_id
          : state.secondaryTabId;

      return {
        ...state,
        sessions,
        sessionOrder,
        activeTabId,
        secondaryTabId,
        timelines,
      };
    }

    case "session_status": {
      const p = payload as {
        status: TabStatus;
        acp_session_id?: string | null;
        title?: string | null;
        updated_at?: string | null;
        origin?: SessionOrigin;
        session_capabilities?: AgentSessionCapabilities;
        collaboration_enabled?: boolean;
        mcp_injected?: boolean;
        max_depth?: number;
        collaboration?: CollaborationConfig | null;
        applied_session_mode?: string | null;
        applied_model?: string | null;
        session_modes?: SessionModesSnapshot | null;
        error_message?: string | null;
        stop_reason?: string | null;
        context_used?: number | null;
        context_window?: number | null;
        token_usage?: TokenUsageBreakdown | null;
        config_options?: SessionConfigOption[];
        available_commands?: AvailableCommand[];
      };
      const existing = state.sessions[tab_id];
      const sessions = existing
        ? {
            ...state.sessions,
            [tab_id]: {
              ...existing,
              status: p.status,
              acp_session_id: p.acp_session_id ?? existing.acp_session_id,
              title: p.title !== undefined ? p.title : existing.title,
              updated_at:
                p.updated_at !== undefined ? p.updated_at : existing.updated_at,
              origin: p.origin ?? existing.origin,
              session_capabilities:
                p.session_capabilities ?? existing.session_capabilities,
              collaboration_enabled:
                p.collaboration_enabled !== undefined
                  ? p.collaboration_enabled
                  : existing.collaboration_enabled,
              mcp_injected:
                p.mcp_injected !== undefined ? p.mcp_injected : existing.mcp_injected,
              max_depth: p.max_depth !== undefined ? p.max_depth : existing.max_depth,
              collaboration:
                p.collaboration !== undefined ? p.collaboration : existing.collaboration,
              applied_session_mode:
                p.applied_session_mode !== undefined
                  ? p.applied_session_mode
                  : existing.applied_session_mode,
              applied_model:
                p.applied_model !== undefined
                  ? p.applied_model
                  : existing.applied_model,
              session_modes:
                p.session_modes !== undefined ? p.session_modes : existing.session_modes,
              error_message:
                p.error_message ?? (p.status === "error" ? existing.error_message : null),
              context_used:
                p.context_used !== undefined ? p.context_used : existing.context_used,
              context_window:
                p.context_window !== undefined ? p.context_window : existing.context_window,
              token_usage:
                p.token_usage !== undefined ? p.token_usage : existing.token_usage,
              config_options:
                p.config_options !== undefined
                  ? p.config_options
                  : existing.config_options,
              available_commands:
                p.available_commands !== undefined
                  ? p.available_commands
                  : existing.available_commands,
            },
          }
        : state.sessions;
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `status -> ${p.status}${p.stop_reason ? ` (${p.stop_reason})` : ""}`,
        raw: envelope,
      });
      const activeUrlElicitations =
        p.status === "idle" || p.status === "error" || p.status === "closed"
          ? { ...state.activeUrlElicitations, [tab_id]: [] }
          : state.activeUrlElicitations;
      let pendingPermissions = state.pendingPermissions;
      let pendingElicitations = state.pendingElicitations;
      if (!isReplay && (p.status === "error" || p.status === "closed")) {
        if ((pendingPermissions[tab_id]?.length ?? 0) > 0) {
          pendingPermissions = { ...pendingPermissions };
          delete pendingPermissions[tab_id];
        }
        if ((pendingElicitations[tab_id]?.length ?? 0) > 0) {
          pendingElicitations = { ...pendingElicitations };
          delete pendingElicitations[tab_id];
        }
      }
      let timelines = state.timelines;
      if (p.status !== "running") {
        const prevList = state.timelines[tab_id];
        if (prevList && prevList.length > 0) {
          const nextList = finalizeTrailingThought(prevList, timestamp);
          if (nextList !== prevList) {
            timelines = { ...state.timelines, [tab_id]: nextList };
          }
        }
      }
      return {
        ...state,
        sessions,
        timelines,
        pendingPermissions,
        pendingElicitations,
        activeUrlElicitations,
        logs,
      };
    }

    case "sub_agent_updated": {
      const summary = payload as SubAgentSummary;
      const list = state.timelines[tab_id] ?? [];
      const idx = list.findIndex(
        (item) => item.kind === "subagent" && item.childTabId === summary.sub_session_id
      );
      const nextItem: TimelineItem =
        idx >= 0
          ? {
              ...(list[idx] as Extract<TimelineItem, { kind: "subagent" }>),
              agentId: summary.agent_id,
              agentName: summary.agent_name,
              subAgentMode: summary.sub_agent_mode,
              summary,
            }
          : {
              id: nextId("subagent"),
              kind: "subagent",
              childTabId: summary.sub_session_id,
              agentId: summary.agent_id,
              agentName: summary.agent_name,
              subAgentMode: summary.sub_agent_mode,
              summary,
              timestamp: summary.started_at || timestamp,
            };
      const nextList =
        idx >= 0 ? list.map((it, i) => (i === idx ? nextItem : it)) : [...list, nextItem];
      const timelines = { ...state.timelines, [tab_id]: nextList };
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `sub_agent_updated: ${summary.agent_name} (${summary.status}${summary.process_alive ? "" : ", released"})`,
        raw: payload,
      });
      return { ...state, timelines, logs };
    }

    case "session_update": {
      const notif = payload as SessionNotificationPayload;
      const update = notif?.update;
      let timelines = state.timelines;
      let sessions = state.sessions;
      let logs = state.logs;

      if (update) {
        const kind = update.sessionUpdate;

        if (kind === "usage_update") {
          const usageUpd = update as {
            used?: number;
            size?: number;
            cost?: SessionCost | null;
          };
          const existing = state.sessions[tab_id];
          if (existing) {
            const nextUsed =
              typeof usageUpd.used === "number" ? usageUpd.used : existing.context_used;
            const nextWindow =
              typeof usageUpd.size === "number" && usageUpd.size > 0
                ? usageUpd.size
                : existing.context_window;
            const nextCost =
              usageUpd.cost !== undefined ? usageUpd.cost : existing.session_cost;
            if (
              nextUsed !== existing.context_used ||
              nextWindow !== existing.context_window ||
              !sameSessionCost(nextCost, existing.session_cost)
            ) {
              sessions = {
                ...state.sessions,
                [tab_id]: {
                  ...existing,
                  context_used: nextUsed,
                  context_window: nextWindow,
                  session_cost: nextCost,
                },
              };
            }
          }
        } else if (kind === "config_option_update") {
          const cfgUpd = update as { configOptions?: SessionConfigOption[] };
          const existing = state.sessions[tab_id];
          if (existing && Array.isArray(cfgUpd.configOptions)) {
            const nextModel = extractModelFromConfigOptions(cfgUpd.configOptions);
            const nextAppliedModel = nextModel ?? existing.applied_model;
            if (
              cfgUpd.configOptions !== existing.config_options ||
              nextAppliedModel !== existing.applied_model
            ) {
              sessions = {
                ...state.sessions,
                [tab_id]: {
                  ...existing,
                  config_options: cfgUpd.configOptions,
                  applied_model: nextAppliedModel,
                },
              };
            }
          }
        } else if (kind === "available_commands_update") {
          const cmdUpd = update as { availableCommands?: AvailableCommand[] };
          const existing = state.sessions[tab_id];
          if (
            existing &&
            Array.isArray(cmdUpd.availableCommands) &&
            cmdUpd.availableCommands !== existing.available_commands
          ) {
            sessions = {
              ...state.sessions,
              [tab_id]: {
                ...existing,
                available_commands: cmdUpd.availableCommands,
              },
            };
          }
        } else if (kind === "current_mode_update") {
          const modeUpd = update as { currentModeId?: string };
          const existing = state.sessions[tab_id];
          if (existing && typeof modeUpd.currentModeId === "string") {
            const modeId = modeUpd.currentModeId;
            const nextAppliedMode =
              existing.depth > 0 ? modeId : existing.applied_session_mode;
            const modesChanged =
              !existing.session_modes ||
              existing.session_modes.current_mode_id !== modeId;
            if (nextAppliedMode !== existing.applied_session_mode || modesChanged) {
              sessions = {
                ...state.sessions,
                [tab_id]: {
                  ...existing,
                  applied_session_mode: nextAppliedMode,
                  session_modes: existing.session_modes
                    ? { ...existing.session_modes, current_mode_id: modeId }
                    : existing.session_modes,
                },
              };
            }
          }
        } else if (kind === "session_info_update") {
          const infoUpd = update as {
            title?: string | null;
            updatedAt?: string | null;
          };
          const existing = state.sessions[tab_id];
          if (existing) {
            const nextTitle =
              infoUpd.title === undefined
                ? existing.title
                : infoUpd.title === null || infoUpd.title.trim() === ""
                  ? null
                  : infoUpd.title.trim();
            const nextUpdatedAt =
              infoUpd.updatedAt === undefined ? existing.updated_at : infoUpd.updatedAt;
            if (nextTitle !== existing.title || nextUpdatedAt !== existing.updated_at) {
              sessions = {
                ...state.sessions,
                [tab_id]: {
                  ...existing,
                  title: nextTitle,
                  updated_at: nextUpdatedAt,
                },
              };
            }
          }
        } else {
          const baseList = state.timelines[tab_id] ?? [];
          let list: TimelineItem[] | null = null;
          const ensureList = (): TimelineItem[] => {
            if (list === null) {
              list = baseList.slice();
              return list;
            }
            return list;
          };

          if (kind === "agent_message_chunk") {
            const upd = update as {
              messageId?: string;
              content?: { text?: string };
            };
            const text = upd.content?.text ?? "";
            const msgId = typeof upd.messageId === "string" ? upd.messageId : undefined;
            if (text) {
              const l = ensureList();
              const last = l[l.length - 1];
              if (last && last.kind === "thought" && last.endedAt === undefined) {
                l[l.length - 1] = {
                  ...last,
                  endedAt: Math.max(timestamp, last.updatedAt ?? last.timestamp),
                };
              }
              const currentLast = l[l.length - 1];
              const canMerge =
                currentLast &&
                currentLast.kind === "assistant" &&
                (!currentLast.messageId || !msgId || currentLast.messageId === msgId);
              if (canMerge) {
                l[l.length - 1] = {
                  ...currentLast,
                  text: currentLast.text + text,
                  messageId: currentLast.messageId ?? msgId,
                };
              } else {
                l.push({
                  id: nextId("msg"),
                  kind: "assistant",
                  text,
                  timestamp,
                  messageId: msgId,
                });
              }
            }
          } else if (kind === "agent_thought_chunk") {
            const upd = update as {
              messageId?: string;
              content?: { text?: string };
            };
            const text = upd.content?.text ?? "";
            const msgId = typeof upd.messageId === "string" ? upd.messageId : undefined;
            if (text) {
              const l = ensureList();
              const last = l[l.length - 1];
              const canMerge =
                last &&
                last.kind === "thought" &&
                (!last.messageId || !msgId || last.messageId === msgId);
              if (canMerge) {
                l[l.length - 1] = {
                  ...last,
                  text: last.text + text,
                  updatedAt: timestamp,
                  messageId: last.messageId ?? msgId,
                };
              } else {
                l.push({
                  id: nextId("thought"),
                  kind: "thought",
                  text,
                  timestamp,
                  updatedAt: timestamp,
                  messageId: msgId,
                });
              }
            }
          } else if (kind === "user_message_chunk") {
            const upd = update as {
              messageId?: string;
              _hmuxLocalPrompt?: boolean;
              content?: { text?: string };
            };
            const text = upd.content?.text ?? "";
            const msgId = typeof upd.messageId === "string" ? upd.messageId : undefined;
            const isHmuxLocal = Boolean(upd._hmuxLocalPrompt);
            if (text) {
              const l = ensureList();
              const prevLast = l[l.length - 1];
              if (prevLast && prevLast.kind === "thought" && prevLast.endedAt === undefined) {
                l[l.length - 1] = {
                  ...prevLast,
                  endedAt: Math.max(timestamp, prevLast.updatedAt ?? prevLast.timestamp),
                };
              }
              const last = l[l.length - 1];
              if (!isReplay && last && last.kind === "user" && last.local && last.text === text) {
                // Deduplicate optimistic local prompt when echoed by Hmux or ACP agent
                l[l.length - 1] = {
                  ...last,
                  local: false,
                  messageId: msgId ?? last.messageId,
                };
              } else if (isHmuxLocal) {
                l.push({
                  id: nextId("user"),
                  kind: "user",
                  text,
                  timestamp,
                  messageId: msgId,
                });
              } else if (
                last &&
                last.kind === "user" &&
                !last.local &&
                ((last.messageId && msgId && last.messageId === msgId) ||
                  (!last.messageId && !msgId))
              ) {
                l[l.length - 1] = {
                  ...last,
                  text: last.text + text,
                  messageId: last.messageId ?? msgId,
                };
              } else {
                l.push({
                  id: nextId("user"),
                  kind: "user",
                  text,
                  timestamp,
                  messageId: msgId,
                });
              }
            }
          } else if (kind === "tool_call") {
            const tc = update as unknown as ToolCallData;
            const l = ensureList();
            const last = l[l.length - 1];
            if (last && last.kind === "thought" && last.endedAt === undefined) {
              l[l.length - 1] = {
                ...last,
                endedAt: Math.max(timestamp, last.updatedAt ?? last.timestamp),
              };
            }
            const idx = l.findIndex(
              (item) => item.kind === "tool" && item.tool.toolCallId === tc.toolCallId
            );
            if (idx >= 0) {
              const prev = l[idx] as Extract<TimelineItem, { kind: "tool" }>;
              l[idx] = { ...prev, tool: { ...prev.tool, ...tc } };
            } else {
              l.push({ id: nextId("tool"), kind: "tool", tool: tc, timestamp });
            }
          } else if (kind === "tool_call_update") {
            const upd = update as unknown as Partial<ToolCallData> & { toolCallId: string };
            const l = ensureList();
            const last = l[l.length - 1];
            if (last && last.kind === "thought" && last.endedAt === undefined) {
              l[l.length - 1] = {
                ...last,
                endedAt: Math.max(timestamp, last.updatedAt ?? last.timestamp),
              };
            }
            const idx = l.findIndex(
              (item) => item.kind === "tool" && item.tool.toolCallId === upd.toolCallId
            );
            if (idx >= 0) {
              const prev = l[idx] as Extract<TimelineItem, { kind: "tool" }>;
              l[idx] = {
                ...prev,
                tool: {
                  ...prev.tool,
                  ...upd,
                  content: upd.content ?? prev.tool.content,
                  locations: upd.locations ?? prev.tool.locations,
                },
              };
            } else {
              l.push({
                id: nextId("tool"),
                kind: "tool",
                tool: {
                  ...upd,
                  title: upd.title ?? upd.name ?? "Tool call",
                },
                timestamp,
              });
            }
          } else if (kind === "plan") {
            const l = ensureList();
            const last = l[l.length - 1];
            if (last && last.kind === "thought" && last.endedAt === undefined) {
              l[l.length - 1] = {
                ...last,
                endedAt: Math.max(timestamp, last.updatedAt ?? last.timestamp),
              };
            }
            const entries = (update as { entries?: [] }).entries ?? [];
            const idx = l.findIndex((item) => item.kind === "plan");
            if (idx >= 0) {
              l[idx] = { id: l[idx].id, kind: "plan", entries, timestamp };
            } else {
              l.push({ id: nextId("plan"), kind: "plan", entries, timestamp });
            }
          } else if (kind === "plan_update") {
            const plan = (update as {
              plan?: { type?: string; entries?: []; content?: string };
            }).plan;
            if (plan) {
              const l = ensureList();
              const last = l[l.length - 1];
              if (last && last.kind === "thought" && last.endedAt === undefined) {
                l[l.length - 1] = {
                  ...last,
                  endedAt: Math.max(timestamp, last.updatedAt ?? last.timestamp),
                };
              }
              const idx = l.findIndex((item) => item.kind === "plan");
              const item: TimelineItem = {
                id: idx >= 0 ? l[idx].id : nextId("plan"),
                kind: "plan",
                entries: plan.entries ?? [],
                markdown: plan.content,
                timestamp,
              };
              if (idx >= 0) l[idx] = item;
              else l.push(item);
            }
          }

          if (list !== null) {
            timelines = { ...state.timelines, [tab_id]: list };
          }
        }

        const highFrequency =
          kind === "agent_message_chunk" ||
          kind === "agent_thought_chunk" ||
          kind === "user_message_chunk" ||
          kind === "usage_update";
        if (!highFrequency) {
          logs = appendLog(state.logs, tab_id, {
            id: nextId("log"),
            category: "acp",
            timestamp,
            summary: `session/update: ${kind}`,
            raw: payload,
          });
        }
      } else {
        logs = appendLog(state.logs, tab_id, {
          id: nextId("log"),
          category: "acp",
          timestamp,
          summary: "session/update",
          raw: payload,
        });
      }

      if (
        sessions === state.sessions &&
        timelines === state.timelines &&
        logs === state.logs
      ) {
        return state;
      }
      return { ...state, sessions, timelines, logs };
    }

    case "permission_requested": {
      const req = payload as PermissionRequestPayload;
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `permission_requested (${req.request_id})`,
        raw: payload,
      });
      if (isReplay) {
        return { ...state, logs };
      }
      const nextVersion = Math.max(
        state.approvalsVersion,
        typeof req.approvals_version === "number" ? req.approvals_version : 0
      );
      const existing = state.pendingPermissions[tab_id] ?? [];
      if (existing.some((p) => p.request_id === req.request_id)) {
        return nextVersion === state.approvalsVersion
          ? state
          : { ...state, approvalsVersion: nextVersion };
      }
      if (typeof window !== "undefined" && "Notification" in window) {
        if (window.Notification.permission === "granted") {
          const title = req.is_read_only_subagent
            ? "只读子代理请求权限"
            : "Agent 请求权限确认";
          const toolTitle = req.toolCall?.title ?? req.tool_call?.title ?? "Tool operation";
          new window.Notification(title, { body: toolTitle });
        }
      }
      return {
        ...state,
        pendingPermissions: {
          ...state.pendingPermissions,
          [tab_id]: [...existing, req],
        },
        approvalsVersion: nextVersion,
        logs,
      };
    }

    case "permission_resolved": {
      const p = payload as { request_id: string; approvals_version?: number };
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `permission_resolved (${p.request_id})`,
        raw: payload,
      });
      if (isReplay) {
        return { ...state, logs };
      }
      const nextPermissions = removePendingItemById(
        state.pendingPermissions,
        p.request_id,
        tab_id
      );
      const nextVersion = Math.max(
        state.approvalsVersion,
        typeof p.approvals_version === "number" ? p.approvals_version : 0
      );
      return {
        ...state,
        pendingPermissions: nextPermissions,
        approvalsVersion: nextVersion,
        logs,
      };
    }

    case "elicitation_requested": {
      const req = payload as ElicitationRequestPayload;
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `elicitation_requested (${req.mode}, ${req.request_id})`,
        raw: payload,
      });
      if (isReplay) {
        return { ...state, logs };
      }
      const nextVersion = Math.max(
        state.approvalsVersion,
        typeof req.approvals_version === "number" ? req.approvals_version : 0
      );
      const existing = state.pendingElicitations[tab_id] ?? [];
      if (existing.some((item) => item.request_id === req.request_id)) {
        return nextVersion === state.approvalsVersion
          ? state
          : { ...state, approvalsVersion: nextVersion };
      }
      if (typeof window !== "undefined" && "Notification" in window) {
        if (window.Notification.permission === "granted") {
          const title = req.mode === "url" ? "Agent 请求打开外部链接" : "Agent 请求补充信息";
          new window.Notification(title, { body: req.message });
        }
      }
      return {
        ...state,
        pendingElicitations: {
          ...state.pendingElicitations,
          [tab_id]: [...existing, req],
        },
        approvalsVersion: nextVersion,
        logs,
      };
    }

    case "elicitation_resolved": {
      const p = payload as { request_id: string; approvals_version?: number };
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `elicitation_resolved (${p.request_id})`,
        raw: payload,
      });
      if (isReplay) {
        return { ...state, logs };
      }
      const nextElicitations = removePendingItemById(
        state.pendingElicitations,
        p.request_id,
        tab_id
      );
      const nextVersion = Math.max(
        state.approvalsVersion,
        typeof p.approvals_version === "number" ? p.approvals_version : 0
      );
      return {
        ...state,
        pendingElicitations: nextElicitations,
        approvalsVersion: nextVersion,
        logs,
      };
    }

    case "approvals_synced": {
      return applyApprovalsSnapshot(state, payload as PendingApprovalsSnapshot, true);
    }

    case "elicitation_completed": {
      const p = payload as { elicitationId?: string };
      const eid = p.elicitationId;
      const activeList = state.activeUrlElicitations[tab_id] ?? [];
      const filtered = eid
        ? activeList.filter((u) => u.elicitationId !== eid)
        : [];
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `elicitation/complete (${eid ?? "done"})`,
        raw: payload,
      });
      return {
        ...state,
        activeUrlElicitations: {
          ...state.activeUrlElicitations,
          [tab_id]: filtered,
        },
        logs,
      };
    }

    case "agent_stderr": {
      const p = payload as { line: string };
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "stderr",
        timestamp,
        summary: p.line,
        raw: p.line,
      });
      return { ...state, logs };
    }

    case "agent_quota_updated": {
      const snap = payload as AgentQuotaSnapshot | null;
      if (!snap || typeof snap.agent_id !== "string") return state;
      return {
        ...state,
        quotasByAgent: {
          ...state.quotasByAgent,
          [snap.agent_id]: snap,
        },
      };
    }

    case "turn_changes_updated": {
      const summary = payload as SessionTurnChangesSummary | null;
      if (!summary || typeof summary.tab_id !== "string") return state;
      return {
        ...state,
        turnChangesByTab: {
          ...state.turnChangesByTab,
          [summary.tab_id]: summary,
        },
      };
    }

    case "session_closed": {
      const sessions = { ...state.sessions };
      delete sessions[tab_id];
      for (const key of Object.keys(sessions)) {
        if (sessions[key].child_tab_ids.includes(tab_id)) {
          sessions[key] = {
            ...sessions[key],
            child_tab_ids: sessions[key].child_tab_ids.filter((id) => id !== tab_id),
          };
        }
      }
      const sessionOrder = state.sessionOrder.filter((id) => id !== tab_id);
      const activeTabId =
        state.activeTabId === tab_id
          ? (state.secondaryTabId && state.secondaryTabId !== tab_id
              ? state.secondaryTabId
              : (sessionOrder[0] ?? null))
          : state.activeTabId;
      const secondaryTabId =
        state.secondaryTabId === tab_id || state.secondaryTabId === activeTabId
          ? null
          : state.secondaryTabId;
      const pendingPermissions = { ...state.pendingPermissions };
      delete pendingPermissions[tab_id];
      const pendingElicitations = { ...state.pendingElicitations };
      delete pendingElicitations[tab_id];
      const activeUrlElicitations = { ...state.activeUrlElicitations };
      delete activeUrlElicitations[tab_id];
      const timelines = { ...state.timelines };
      delete timelines[tab_id];
      const logs = { ...state.logs };
      delete logs[tab_id];
      return {
        ...state,
        sessions,
        sessionOrder,
        activeTabId,
        secondaryTabId,
        pendingPermissions,
        pendingElicitations,
        activeUrlElicitations,
        timelines,
        logs,
      };
    }

    default:
      return state;
  }
}

function reducer(state: HubState, action: Action): HubState {
  switch (action.type) {
    case "SET_AGENTS":
      return { ...state, agents: action.agents };

    case "HYDRATE_SESSIONS": {
      const sessions: Record<string, SessionSnapshot> = {};
      const order: string[] = [];
      for (const s of action.sessions) {
        sessions[s.tab_id] = s;
        order.push(s.tab_id);
      }
      const activeTabId =
        state.activeTabId && sessions[state.activeTabId]
          ? state.activeTabId
          : (order[0] ?? null);
      const secondaryTabId =
        state.secondaryTabId && sessions[state.secondaryTabId]
          ? state.secondaryTabId
          : null;
      let pendingPermissions = state.pendingPermissions;
      for (const tid of Object.keys(pendingPermissions)) {
        if (!sessions[tid]) {
          if (pendingPermissions === state.pendingPermissions) {
            pendingPermissions = { ...state.pendingPermissions };
          }
          delete pendingPermissions[tid];
        }
      }
      let pendingElicitations = state.pendingElicitations;
      for (const tid of Object.keys(pendingElicitations)) {
        if (!sessions[tid]) {
          if (pendingElicitations === state.pendingElicitations) {
            pendingElicitations = { ...state.pendingElicitations };
          }
          delete pendingElicitations[tid];
        }
      }
      return {
        ...state,
        sessions,
        sessionOrder: order,
        activeTabId,
        secondaryTabId,
        pendingPermissions,
        pendingElicitations,
      };
    }

    case "HYDRATE_TAB_EVENTS": {
      let next: HubState = {
        ...state,
        timelines: { ...state.timelines, [action.tabId]: [] },
        logs: { ...state.logs, [action.tabId]: [] },
        activeUrlElicitations: { ...state.activeUrlElicitations, [action.tabId]: [] },
      };
      for (const env of action.events) {
        if (env.type !== "session_created" && env.type !== "session_closed") {
          next = applyWsEnvelope(next, env, true);
        }
      }
      // Also ensure any known child sessions of this tab appear as subagent items
      const session = next.sessions[action.tabId];
      if (session && session.child_tab_ids.length > 0) {
        for (const childId of session.child_tab_ids) {
          const childSnap = next.sessions[childId];
          if (childSnap) {
            next = {
              ...next,
              timelines: ensureSubagentTimelineItem(
                next.timelines,
                action.tabId,
                childSnap,
                Date.now()
              ),
            };
          }
        }
      }
      return next;
    }

    case "SYNC_APPROVALS":
      return applyApprovalsSnapshot(state, action.snapshot, Boolean(action.force));

    case "REMOVE_PENDING_PERMISSION": {
      const nextPermissions = removePendingItemById(
        state.pendingPermissions,
        action.requestId
      );
      if (nextPermissions === state.pendingPermissions) return state;
      return { ...state, pendingPermissions: nextPermissions };
    }

    case "REMOVE_PENDING_ELICITATION": {
      const nextElicitations = removePendingItemById(
        state.pendingElicitations,
        action.requestId
      );
      if (nextElicitations === state.pendingElicitations) return state;
      return { ...state, pendingElicitations: nextElicitations };
    }

    case "SELECT_TAB": {
      const targetPane = action.pane ?? "primary";
      if (targetPane === "secondary") {
        return {
          ...state,
          splitMode: true,
          secondaryTabId: action.tabId,
          focusedPane: "secondary",
        };
      }
      return {
        ...state,
        activeTabId: action.tabId,
        focusedPane: "primary",
      };
    }

    case "OPEN_IN_SPLIT": {
      const nextPreviewOpen =
        state.filePreviewOpen && state.filePreviewMode === "split"
          ? false
          : state.filePreviewOpen;
      if (!state.activeTabId) {
        return {
          ...state,
          activeTabId: action.tabId,
          splitMode: true,
          secondaryTabId: null,
          focusedPane: "primary",
          filePreviewOpen: nextPreviewOpen,
        };
      }
      if (state.activeTabId === action.tabId) {
        // Pick another candidate for secondary if possible, or open split with same/null
        const candidate =
          state.sessions[action.tabId]?.child_tab_ids[0] ??
          state.sessions[action.tabId]?.parent_tab_id ??
          state.sessionOrder.find((id) => id !== action.tabId) ??
          null;
        return {
          ...state,
          splitMode: true,
          secondaryTabId: candidate,
          focusedPane: "secondary",
          filePreviewOpen: nextPreviewOpen,
        };
      }
      return {
        ...state,
        splitMode: true,
        secondaryTabId: action.tabId,
        focusedPane: "secondary",
        filePreviewOpen: nextPreviewOpen,
      };
    }

    case "SET_SPLIT_MODE": {
      if (!action.enabled) {
        return {
          ...state,
          splitMode: false,
          focusedPane: "primary",
        };
      }
      let secondary = state.secondaryTabId;
      if (!secondary || !state.sessions[secondary] || secondary === state.activeTabId) {
        const active = state.activeTabId ? state.sessions[state.activeTabId] : undefined;
        secondary =
          active?.child_tab_ids[0] ??
          active?.parent_tab_id ??
          state.sessionOrder.find((id) => id !== state.activeTabId) ??
          null;
      }
      return {
        ...state,
        splitMode: true,
        secondaryTabId: secondary,
      };
    }

    case "SWAP_PANES": {
      if (!state.splitMode || !state.secondaryTabId) return state;
      return {
        ...state,
        activeTabId: state.secondaryTabId,
        secondaryTabId: state.activeTabId,
      };
    }

    case "SET_FOCUSED_PANE":
      if (state.focusedPane === action.pane) return state;
      return { ...state, focusedPane: action.pane };

    case "SET_WS_CONNECTED":
      return { ...state, wsConnected: action.connected };

    case "SET_DRAWER_OPEN":
      return { ...state, drawerOpen: action.open };

    case "SET_DRAWER_HEIGHT":
      return { ...state, drawerHeight: action.height };

    case "SET_SIDEBAR_WIDTH":
      return { ...state, sidebarWidth: action.width };

    case "SET_SIDEBAR_COLLAPSED":
      return { ...state, sidebarCollapsed: action.collapsed };

    case "SET_MOBILE_SIDEBAR_OPEN":
      if (state.mobileSidebarOpen === action.open) return state;
      return { ...state, mobileSidebarOpen: action.open };

    case "SET_SHORTCUTS_HELP_OPEN":
      if (state.shortcutsHelpOpen === action.open) return state;
      return { ...state, shortcutsHelpOpen: action.open };

    case "SET_NEW_MODAL_OPEN":
      return {
        ...state,
        newModalOpen: action.open,
        newModalTargetPane: action.targetPane ?? "primary",
        newModalInitialAgentId: action.open ? (action.initialAgentId ?? null) : null,
        newModalInitialTab: action.open
          ? (action.initialTab ?? state.newModalInitialTab ?? "new")
          : state.newModalInitialTab,
      };

    case "SET_AGENTS_MODAL_OPEN":
      return {
        ...state,
        agentsModalOpen: action.open,
        agentsModalInitialAgentId: action.open ? (action.initialAgentId ?? null) : null,
      };

    case "SET_QUOTA_MODAL_OPEN":
      return {
        ...state,
        quotaModalOpen: action.open,
      };

    case "UPSERT_AGENT_QUOTA":
      return {
        ...state,
        quotasByAgent: {
          ...state.quotasByAgent,
          [action.snapshot.agent_id]: action.snapshot,
        },
      };

    case "SET_ALL_AGENT_QUOTAS": {
      const next: Record<string, AgentQuotaSnapshot> = {};
      for (const item of action.items) {
        next[item.agent_id] = item;
      }
      return {
        ...state,
        quotasByAgent: next,
      };
    }

    case "SET_SESSION_COLLAB_MODAL_TAB_ID":
      return {
        ...state,
        sessionCollabModalTabId: action.tabId,
      };

    case "SET_APPROVAL_CENTER_OPEN":
      return { ...state, approvalCenterOpen: action.open };

    case "SET_COMMAND_PALETTE_OPEN":
      return { ...state, commandPaletteOpen: action.open };

    case "OPEN_FILE_PREVIEW": {
      const { target } = action;
      const cleanPath = target.path.trim();
      if (!cleanPath) return state;
      const tabId = normalizePreviewTabId(cleanPath, target.baseDir);
      const label = (target.label && target.label.trim()) || getBasename(cleanPath);
      const existingIdx = state.filePreviewTabs.findIndex(
        (t) => t.id === tabId || t.path === cleanPath
      );
      if (existingIdx >= 0) {
        const existing = state.filePreviewTabs[existingIdx];
        const updated: FilePreviewTab = {
          ...existing,
          path: cleanPath,
          baseDir: target.baseDir !== undefined ? target.baseDir : existing.baseDir,
          line: target.line !== undefined ? target.line : existing.line,
          endLine: target.endLine !== undefined ? target.endLine : target.line !== undefined ? null : existing.endLine,
          label: label || existing.label,
          revision: existing.revision + 1,
        };
        const nextTabs = state.filePreviewTabs.map((t, i) =>
          i === existingIdx ? updated : t
        );
        return {
          ...state,
          filePreviewOpen: true,
          turnChangesPanelOpen: false,
          gitPanelOpen: false,
          filePreviewTabs: nextTabs,
          activeFilePreviewTabId: existing.id,
        };
      }
      const nextTab: FilePreviewTab = {
        id: tabId,
        path: cleanPath,
        baseDir: target.baseDir ?? null,
        line: target.line ?? null,
        endLine: target.endLine ?? null,
        label,
        revision: 1,
      };
      return {
        ...state,
        filePreviewOpen: true,
        turnChangesPanelOpen: false,
        gitPanelOpen: false,
        filePreviewTabs: [...state.filePreviewTabs, nextTab],
        activeFilePreviewTabId: nextTab.id,
      };
    }

    case "SELECT_FILE_PREVIEW_TAB": {
      if (!state.filePreviewTabs.some((t) => t.id === action.tabId)) return state;
      return {
        ...state,
        filePreviewOpen: true,
        activeFilePreviewTabId: action.tabId,
      };
    }

    case "CLOSE_FILE_PREVIEW_TAB": {
      const idx = state.filePreviewTabs.findIndex((t) => t.id === action.tabId);
      if (idx < 0) return state;
      const nextTabs = state.filePreviewTabs.filter((t) => t.id !== action.tabId);
      if (nextTabs.length === 0) {
        return {
          ...state,
          filePreviewOpen: false,
          filePreviewTabs: [],
          activeFilePreviewTabId: null,
        };
      }
      const nextActive =
        state.activeFilePreviewTabId === action.tabId
          ? nextTabs[Math.min(idx, nextTabs.length - 1)].id
          : state.activeFilePreviewTabId;
      return {
        ...state,
        filePreviewTabs: nextTabs,
        activeFilePreviewTabId: nextActive,
      };
    }

    case "CLOSE_ALL_FILE_PREVIEWS":
      return {
        ...state,
        filePreviewOpen: false,
        filePreviewTabs: [],
        activeFilePreviewTabId: null,
      };

    case "SET_FILE_PREVIEW_OPEN": {
      const nextOpen = action.open && state.filePreviewTabs.length > 0;
      return {
        ...state,
        filePreviewOpen: nextOpen,
        turnChangesPanelOpen: nextOpen ? false : state.turnChangesPanelOpen,
        gitPanelOpen: nextOpen ? false : state.gitPanelOpen,
      };
    }

    case "SET_FILE_PREVIEW_MODE":
      return {
        ...state,
        filePreviewMode: action.mode,
      };

    case "SET_TURN_CHANGES_SUMMARY":
      return {
        ...state,
        turnChangesByTab: {
          ...state.turnChangesByTab,
          [action.tabId]: action.summary,
        },
      };

    case "SET_GIT_STATUS":
      return {
        ...state,
        gitStatusByTab: {
          ...state.gitStatusByTab,
          [action.tabId]: action.status,
        },
      };

    case "OPEN_TURN_CHANGES_PANEL":
      return {
        ...state,
        turnChangesPanelOpen: true,
        gitPanelOpen: false,
        filePreviewOpen: false,
        turnChangesTabId: action.tabId,
        turnChangesSelectedTurnId:
          action.turnId !== undefined ? action.turnId : state.turnChangesSelectedTurnId,
      };

    case "SET_TURN_CHANGES_PANEL_OPEN":
      return {
        ...state,
        turnChangesPanelOpen: action.open,
        gitPanelOpen: action.open ? false : state.gitPanelOpen,
        filePreviewOpen: action.open ? false : state.filePreviewOpen,
      };

    case "SET_TURN_CHANGES_PANEL_MODE":
      return { ...state, turnChangesPanelMode: action.mode };

    case "SET_TURN_CHANGES_SELECTED_TURN_ID":
      return { ...state, turnChangesSelectedTurnId: action.turnId };

    case "OPEN_GIT_PANEL":
      return {
        ...state,
        gitPanelOpen: true,
        turnChangesPanelOpen: false,
        filePreviewOpen: false,
        gitPanelTabId: action.tabId,
      };

    case "SET_GIT_PANEL_OPEN":
      return {
        ...state,
        gitPanelOpen: action.open,
        turnChangesPanelOpen: action.open ? false : state.turnChangesPanelOpen,
        filePreviewOpen: action.open ? false : state.filePreviewOpen,
      };

    case "SET_GIT_PANEL_MODE":
      return { ...state, gitPanelMode: action.mode };

    case "REQUEST_SCROLL_TO_MESSAGE":
      return {
        ...state,
        scrollToMessageRequest: {
          tabId: action.tabId,
          messageId: action.messageId ?? null,
          turnIndex: action.turnIndex,
          seq: (state.scrollToMessageRequest?.seq ?? 0) + 1,
        },
      };

    case "UPDATE_FILE_PREVIEW_TAB_META": {
      const idx = state.filePreviewTabs.findIndex((t) => t.id === action.tabId);
      if (idx < 0) return state;
      const existing = state.filePreviewTabs[idx];
      if (
        existing.path === action.resolvedPath &&
        existing.label === action.label &&
        existing.baseDir === null
      ) {
        return state;
      }
      // If another tab already exists for this canonical path, keep tabs distinct only if needed
      const nextTabs = state.filePreviewTabs.map((t, i) =>
        i === idx
          ? {
              ...t,
              path: action.resolvedPath,
              baseDir: null,
              label: action.label || t.label,
            }
          : t
      );
      return {
        ...state,
        filePreviewTabs: nextTabs,
      };
    }

    case "SET_THEME_MODE":
      return {
        ...state,
        themeMode: action.mode,
        resolvedTheme: action.resolved,
      };

    case "SET_RECENT_CWDS":
      return { ...state, recentCwds: action.cwds };

    case "APPEND_USER_PROMPT": {
      const list = state.timelines[action.tabId] ?? [];
      return {
        ...state,
        timelines: {
          ...state.timelines,
          [action.tabId]: [
            ...list,
            {
              id: nextId("user"),
              kind: "user",
              text: action.text,
              timestamp: Date.now(),
              local: true,
            },
          ],
        },
      };
    }

    case "APPEND_ASSISTANT_MESSAGE": {
      const list = state.timelines[action.tabId] ?? [];
      return {
        ...state,
        timelines: {
          ...state.timelines,
          [action.tabId]: [
            ...list,
            {
              id: nextId("msg"),
              kind: "assistant",
              text: action.text,
              timestamp: Date.now(),
            },
          ],
        },
      };
    }

    case "CLEAR_TIMELINE":
      return {
        ...state,
        timelines: { ...state.timelines, [action.tabId]: [] },
      };

    case "SET_SESSION_CONFIG_OPTIONS": {
      const existing = state.sessions[action.tabId];
      if (!existing) return state;
      const nextModel = extractModelFromConfigOptions(action.configOptions);
      return {
        ...state,
        sessions: {
          ...state.sessions,
          [action.tabId]: {
            ...existing,
            config_options: action.configOptions,
            applied_model: nextModel ?? existing.applied_model,
          },
        },
      };
    }

    case "MERGE_SESSION_MODE_SNAPSHOT": {
      const snap = action.snapshot;
      const existing = state.sessions[snap.tab_id];
      return {
        ...state,
        sessions: {
          ...state.sessions,
          [snap.tab_id]: existing
            ? {
                ...existing,
                session_modes:
                  snap.session_modes !== undefined ? snap.session_modes : existing.session_modes,
                applied_session_mode:
                  snap.applied_session_mode !== undefined
                    ? snap.applied_session_mode
                    : existing.applied_session_mode,
                config_options:
                  snap.config_options && snap.config_options.length > 0
                    ? snap.config_options
                    : existing.config_options,
                applied_model:
                  snap.applied_model !== undefined ? snap.applied_model : existing.applied_model,
              }
            : snap,
        },
      };
    }

    case "MERGE_SESSION_COLLAB_SNAPSHOT": {
      const snap = action.snapshot;
      const existing = state.sessions[snap.tab_id];
      return {
        ...state,
        sessions: {
          ...state.sessions,
          [snap.tab_id]: existing
            ? {
                ...existing,
                collaboration:
                  snap.collaboration !== undefined ? snap.collaboration : existing.collaboration,
                collaboration_enabled: snap.collaboration_enabled,
                mcp_injected: snap.mcp_injected,
                max_depth: snap.max_depth,
                sub_agent_mode: snap.sub_agent_mode,
              }
            : snap,
        },
      };
    }

    case "TRACK_URL_ELICITATION": {
      const existing = state.activeUrlElicitations[action.tabId] ?? [];
      const filtered = existing.filter(
        (u) => u.elicitationId !== action.item.elicitationId
      );
      return {
        ...state,
        activeUrlElicitations: {
          ...state.activeUrlElicitations,
          [action.tabId]: [...filtered, action.item],
        },
      };
    }

    case "DISMISS_URL_ELICITATION": {
      const existing = state.activeUrlElicitations[action.tabId] ?? [];
      return {
        ...state,
        activeUrlElicitations: {
          ...state.activeUrlElicitations,
          [action.tabId]: existing.filter(
            (u) => u.elicitationId !== action.elicitationId
          ),
        },
      };
    }

    case "CLEAR_LOGS":
      return {
        ...state,
        logs: { ...state.logs, [action.tabId]: [] },
      };

    case "WS_EVENT":
      return applyWsEnvelope(state, action.envelope, false);

    case "SET_AUTH_STATE":
      return {
        ...state,
        authStatus: action.authStatus,
        authRequired: action.authRequired,
        wsConnected: action.authStatus === "authenticated" ? state.wsConnected : false,
        approvalsVersion: action.authStatus === "authenticated" ? state.approvalsVersion : 0,
      };

    case "WS_EVENT_BATCH": {
      let next = state;
      for (const envelope of action.envelopes) {
        next = applyWsEnvelope(next, envelope, false);
      }
      return next;
    }

    default:
      return state;
  }
}

export interface HubActions {
  selectTab: (tabId: string, pane?: PaneTarget) => void;
  openInSplit: (tabId: string) => void;
  setSplitMode: (enabled: boolean) => void;
  swapPanes: () => void;
  setFocusedPane: (pane: PaneTarget) => void;
  setDrawerOpen: (open: boolean) => void;
  setDrawerHeight: (height: number) => void;
  setSidebarWidth: (width: number) => void;
  setSidebarCollapsed: (collapsed: boolean) => void;
  setMobileSidebarOpen: (open: boolean) => void;
  setShortcutsHelpOpen: (open: boolean) => void;
  setNewModalOpen: (
    open: boolean,
    targetPane?: PaneTarget,
    initialAgentId?: string | null,
    initialTab?: NewModalTab
  ) => void;
  setAgentsModalOpen: (open: boolean, initialAgentId?: string | null) => void;
  setQuotaModalOpen: (open: boolean) => void;
  setSessionCollabModalTabId: (tabId: string | null) => void;
  setApprovalCenterOpen: (open: boolean) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setThemeMode: (mode: ThemeMode) => void;
  cycleThemeMode: () => void;
  addRecentCwd: (cwd: string) => void;
  removeRecentCwd: (cwd: string) => void;
  refreshAgents: () => Promise<void>;
  addAgent: (payload: AgentUpsertPayload) => Promise<AgentInfo>;
  updateAgent: (agentId: string, payload: AgentUpsertPayload) => Promise<AgentInfo>;
  deleteAgent: (agentId: string) => Promise<void>;
  fetchAgentHistory: (
    agentId: string,
    opts?: { cwd?: string; cursor?: string }
  ) => Promise<ListHistoricalSessionsResponse>;
  loadHistoricalSession: (
    payload: LoadHistoricalSessionPayload,
    targetPane?: PaneTarget
  ) => Promise<SessionSnapshot>;
  deleteHistoricalSession: (agentId: string, sessionId: string) => Promise<void>;
  createSession: (
    agentId: string,
    cwd: string,
    targetPane?: PaneTarget,
    collaborationOverride?: CollaborationConfig | null
  ) => Promise<SessionSnapshot>;
  saveProjectCollaboration: (
    cwd: string,
    collaboration: CollaborationConfig
  ) => Promise<ProjectCheckResponse>;
  updateSessionCollaboration: (
    tabId: string,
    collaboration: CollaborationConfig
  ) => Promise<SessionSnapshot>;
  probeAgentModes: (agentId: string, cwd?: string) => Promise<ProbeAgentModesResponse>;
  fetchAllAgentQuotas: (opts?: {
    refresh?: boolean;
    includeUnconfigured?: boolean;
  }) => Promise<AgentQuotasListResponse>;
  fetchAgentQuota: (agentId: string, refresh?: boolean) => Promise<AgentQuotaSnapshot>;
  testAgentQuota: (payload: TestAgentQuotaPayload) => Promise<AgentQuotaSnapshot>;
  sendPrompt: (tabId: string, text: string) => Promise<void>;
  setConfigOption: (
    tabId: string,
    configId: string,
    value: string | boolean
  ) => Promise<SessionConfigOption[]>;
  setSessionMode: (tabId: string, modeId: string) => Promise<SessionSnapshot>;
  cancelSession: (tabId: string) => Promise<void>;
  closeSession: (tabId: string) => Promise<void>;
  resolvePermission: (
    requestId: string,
    decision: { outcome: "selected"; option_id: string } | { outcome: "cancelled" }
  ) => Promise<void>;
  resolveElicitation: (
    requestId: string,
    decision: ElicitationDecisionPayload,
    tabId?: string,
    sourceRequest?: ElicitationRequestPayload
  ) => Promise<void>;
  dismissUrlElicitation: (tabId: string, elicitationId: string) => void;
  clearLogs: (tabId: string) => void;
  clearTimeline: (tabId: string) => void;
  appendLocalAssistantMessage: (tabId: string, text: string) => void;
  openFilePreview: (target: FilePreviewTarget) => void;
  selectFilePreviewTab: (tabId: string) => void;
  closeFilePreviewTab: (tabId: string) => void;
  closeAllFilePreviews: () => void;
  setFilePreviewOpen: (open: boolean) => void;
  setFilePreviewMode: (mode: FilePreviewMode) => void;
  updateFilePreviewTabMeta: (tabId: string, resolvedPath: string, label: string) => void;
  fetchTurnChanges: (tabId: string) => Promise<SessionTurnChangesSummary | null>;
  refreshTurnChanges: (tabId: string) => Promise<SessionTurnChangesSummary | null>;
  fetchTurnFileDiff: (
    tabId: string,
    turnId: string,
    path: string
  ) => Promise<TurnFileDiffResponse>;
  fetchGitStatus: (tabId: string) => Promise<GitStatusResponse | null>;
  fetchGitFileDiff: (
    tabId: string,
    path: string,
    scope: GitDiffScope
  ) => Promise<GitDiffDetailResponse>;
  fetchGitLog: (tabId: string, limit?: number) => Promise<GitLogResponse>;
  fetchGitCommitDetail: (tabId: string, oid: string) => Promise<GitCommitDetailResponse>;
  fetchGitCommitFileDiff: (
    tabId: string,
    oid: string,
    path: string
  ) => Promise<GitDiffDetailResponse>;
  openTurnChangesPanel: (tabId: string, turnId?: string | null) => void;
  setTurnChangesPanelOpen: (open: boolean) => void;
  setTurnChangesPanelMode: (mode: FilePreviewMode) => void;
  setTurnChangesSelectedTurnId: (turnId: string | null) => void;
  openGitPanel: (tabId: string) => void;
  setGitPanelOpen: (open: boolean) => void;
  setGitPanelMode: (mode: FilePreviewMode) => void;
  requestScrollToMessage: (
    tabId: string,
    opts: { messageId?: string | null; turnIndex?: number }
  ) => void;
  loginWithToken: (token: string) => Promise<void>;
  logout: () => Promise<void>;
}

export interface HubContextValue extends HubActions {
  state: HubState;
  allPendingPermissions: PendingPermissionItem[];
  allPendingElicitations: PendingElicitationItem[];
}

export interface HubStoreApi {
  getState: () => HubState;
  subscribe: (listener: () => void) => () => void;
  dispatch: (action: Action) => void;
}

interface HubStoreContextValue {
  store: HubStoreApi;
  actions: HubActions;
}

const HubStoreContext = createContext<HubStoreContextValue | null>(null);

export function useHubStore(): HubStoreApi {
  const ctx = useContext(HubStoreContext);
  if (!ctx) throw new Error("useHubStore must be used inside HubProvider");
  return ctx.store;
}

export function useHubActions(): HubActions {
  const ctx = useContext(HubStoreContext);
  if (!ctx) throw new Error("useHubActions must be used inside HubProvider");
  return ctx.actions;
}

export function shallowEqual<T>(a: T, b: T): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || a === null || typeof b !== "object" || b === null) {
    return false;
  }
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
    for (let i = 0; i < a.length; i += 1) {
      if (!Object.is(a[i], b[i])) return false;
    }
    return true;
  }
  const aObj = a as Record<string, unknown>;
  const bObj = b as Record<string, unknown>;
  const aKeys = Object.keys(aObj);
  const bKeys = Object.keys(bObj);
  if (aKeys.length !== bKeys.length) return false;
  for (const key of aKeys) {
    if (
      !Object.prototype.hasOwnProperty.call(bObj, key) ||
      !Object.is(aObj[key], bObj[key])
    ) {
      return false;
    }
  }
  return true;
}

export function useHubSelector<T>(
  selector: (state: HubState) => T,
  isEqual?: (a: T, b: T) => boolean
): T {
  const store = useHubStore();
  const lastStateRef = useRef<HubState | null>(null);
  const lastSelectorRef = useRef<((state: HubState) => T) | null>(null);
  const lastSelectedRef = useRef<T | null>(null);
  const hasValueRef = useRef(false);

  const getSnapshot = useCallback((): T => {
    const state = store.getState();
    if (
      hasValueRef.current &&
      lastStateRef.current === state &&
      lastSelectorRef.current === selector
    ) {
      return lastSelectedRef.current as T;
    }
    const next = selector(state);
    lastStateRef.current = state;
    lastSelectorRef.current = selector;
    if (
      hasValueRef.current &&
      (isEqual
        ? isEqual(lastSelectedRef.current as T, next)
        : Object.is(lastSelectedRef.current, next))
    ) {
      return lastSelectedRef.current as T;
    }
    hasValueRef.current = true;
    lastSelectedRef.current = next;
    return next;
  }, [store, selector, isEqual]);

  return useSyncExternalStore(store.subscribe, getSnapshot, getSnapshot);
}

const pendingPermissionsCache = new WeakMap<
  Record<string, PermissionRequestPayload[]>,
  { sessions: Record<string, SessionSnapshot>; result: PendingPermissionItem[] }
>();

export function selectAllPendingPermissions(state: HubState): PendingPermissionItem[] {
  const cached = pendingPermissionsCache.get(state.pendingPermissions);
  if (cached && cached.sessions === state.sessions) {
    return cached.result;
  }
  const items: PendingPermissionItem[] = [];
  for (const [tabId, list] of Object.entries(state.pendingPermissions)) {
    if (!list || list.length === 0) continue;
    const session = state.sessions[tabId];
    const parentSession = session?.parent_tab_id
      ? state.sessions[session.parent_tab_id]
      : undefined;
    for (const request of list) {
      items.push({ tabId, session, parentSession, request });
    }
  }
  pendingPermissionsCache.set(state.pendingPermissions, {
    sessions: state.sessions,
    result: items,
  });
  return items;
}

const pendingElicitationsCache = new WeakMap<
  Record<string, ElicitationRequestPayload[]>,
  { sessions: Record<string, SessionSnapshot>; result: PendingElicitationItem[] }
>();

export function selectAllPendingElicitations(
  state: HubState
): PendingElicitationItem[] {
  const cached = pendingElicitationsCache.get(state.pendingElicitations);
  if (cached && cached.sessions === state.sessions) {
    return cached.result;
  }
  const items: PendingElicitationItem[] = [];
  for (const [tabId, list] of Object.entries(state.pendingElicitations)) {
    if (!list || list.length === 0) continue;
    const session = state.sessions[tabId];
    const parentSession = session?.parent_tab_id
      ? state.sessions[session.parent_tab_id]
      : undefined;
    for (const request of list) {
      items.push({ tabId, session, parentSession, request });
    }
  }
  pendingElicitationsCache.set(state.pendingElicitations, {
    sessions: state.sessions,
    result: items,
  });
  return items;
}

function ThemeSynchronizer() {
  const store = useHubStore();
  const themeMode = useHubSelector((s) => s.themeMode);
  const resolvedTheme = useHubSelector((s) => s.resolvedTheme);

  useEffect(() => {
    const apply = (mode: ThemeMode) => {
      const resolved = resolveTheme(mode);
      const root = document.documentElement;
      if (resolved === "dark") {
        root.classList.add("dark");
        root.classList.remove("light");
        root.style.colorScheme = "dark";
      } else {
        root.classList.add("light");
        root.classList.remove("dark");
        root.style.colorScheme = "light";
      }
      if (resolved !== store.getState().resolvedTheme) {
        store.dispatch({ type: "SET_THEME_MODE", mode, resolved });
      }
    };

    apply(themeMode);

    if (themeMode === "system" && typeof window !== "undefined" && window.matchMedia) {
      const mql = window.matchMedia("(prefers-color-scheme: dark)");
      const handler = () => apply("system");
      mql.addEventListener("change", handler);
      return () => mql.removeEventListener("change", handler);
    }
  }, [themeMode, resolvedTheme, store]);

  return null;
}

export function HubProvider({ children }: { children: React.ReactNode }) {
  const storeRef = useRef<HubStoreApi | null>(null);
  if (storeRef.current === null) {
    let currentState = initialState;
    const listeners = new Set<() => void>();
    const store: HubStoreApi = {
      getState: () => currentState,
      subscribe: (listener) => {
        listeners.add(listener);
        return () => {
          listeners.delete(listener);
        };
      },
      dispatch: (action) => {
        const prev = currentState;
        const next = reducer(prev, action);
        if (next !== prev) {
          currentState = next;
          for (const listener of listeners) listener();
        }
      },
    };
    storeRef.current = store;
  }
  const store = storeRef.current as HubStoreApi;
  const dispatch = store.dispatch;
  const hydratedTabsRef = useRef<Set<string>>(new Set());
  const authStatus = useSyncExternalStore(
    store.subscribe,
    () => store.getState().authStatus,
    () => store.getState().authStatus
  );

  const checkAuthStatus = useCallback(async (): Promise<boolean> => {
    try {
      const res = await fetch("/api/auth/status");
      if (!res.ok) return false;
      const data = (await res.json()) as {
        auth_required?: boolean;
        authenticated?: boolean;
      };
      const authRequired = Boolean(data.auth_required);
      const authenticated = !authRequired || Boolean(data.authenticated);
      dispatch({
        type: "SET_AUTH_STATE",
        authStatus: authenticated ? "authenticated" : "required",
        authRequired,
      });
      return true;
    } catch {
      return false;
    }
  }, [dispatch]);

  useEffect(() => {
    let active = true;
    let retryTimer: ReturnType<typeof setTimeout> | null = null;

    const run = async () => {
      const ok = await checkAuthStatus();
      if (!ok && active) {
        retryTimer = setTimeout(() => {
          void run();
        }, 1000);
      }
    };

    void run();
    return () => {
      active = false;
      if (retryTimer !== null) clearTimeout(retryTimer);
    };
  }, [checkAuthStatus]);

  const hydrateTabEvents = useCallback(
    async (tabId: string, force = false) => {
      if (!force && hydratedTabsRef.current.has(tabId)) return;
      hydratedTabsRef.current.add(tabId);
      try {
        const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/events`);
        if (res.status === 401) {
          hydratedTabsRef.current.delete(tabId);
          dispatch({
            type: "SET_AUTH_STATE",
            authStatus: "required",
            authRequired: true,
          });
          return;
        }
        if (res.ok) {
          const events = (await res.json()) as WsEnvelope[];
          dispatch({ type: "HYDRATE_TAB_EVENTS", tabId, events });
        }
      } catch {
        hydratedTabsRef.current.delete(tabId);
      }
    },
    [dispatch]
  );

  const initialBootstrapOkRef = useRef(false);
  const lastSyncAtRef = useRef(0);

  const syncFromServer = useCallback(
    async (opts?: {
      includeAgents?: boolean;
      rehydrateAllTabs?: boolean;
      rehydrateVisibleTabs?: boolean;
      forceApprovals?: boolean;
    }) => {
      const includeAgents = opts?.includeAgents ?? false;
      const rehydrateAllTabs = opts?.rehydrateAllTabs ?? false;
      const rehydrateVisibleTabs = opts?.rehydrateVisibleTabs ?? false;
      const forceApprovals = opts?.forceApprovals ?? false;
      lastSyncAtRef.current = Date.now();
      try {
        const [agentsRes, sessionsRes, approvalsRes] = await Promise.all([
          includeAgents ? fetch("/api/agents") : Promise.resolve(null),
          fetch("/api/sessions"),
          fetch("/api/approvals"),
        ]);
        if (
          agentsRes?.status === 401 ||
          sessionsRes.status === 401 ||
          approvalsRes.status === 401
        ) {
          dispatch({
            type: "SET_AUTH_STATE",
            authStatus: "required",
            authRequired: true,
          });
          return;
        }
        if (agentsRes?.ok) {
          const agents = (await agentsRes.json()) as AgentInfo[];
          dispatch({ type: "SET_AGENTS", agents });
        }
        if (sessionsRes.ok) {
          const sessions = (await sessionsRes.json()) as SessionSnapshot[];
          initialBootstrapOkRef.current = true;
          dispatch({ type: "HYDRATE_SESSIONS", sessions });
          if (rehydrateAllTabs) {
            for (const s of sessions) {
              void hydrateTabEvents(s.tab_id);
            }
          } else if (rehydrateVisibleTabs) {
            hydratedTabsRef.current.clear();
            const current = store.getState();
            const visibleIds = new Set<string>();
            if (current.activeTabId && current.sessions[current.activeTabId]) {
              visibleIds.add(current.activeTabId);
            }
            if (
              current.splitMode &&
              current.secondaryTabId &&
              current.sessions[current.secondaryTabId]
            ) {
              visibleIds.add(current.secondaryTabId);
            }
            for (const tid of visibleIds) {
              void hydrateTabEvents(tid, true);
            }
          }
        }
        if (approvalsRes.ok) {
          const snapshot = (await approvalsRes.json()) as PendingApprovalsSnapshot;
          dispatch({ type: "SYNC_APPROVALS", snapshot, force: forceApprovals });
        }
      } catch {
        // Transient network failure will recover on WS reconnect or next focus.
      }
    },
    [dispatch, hydrateTabEvents, store]
  );

  useEffect(() => {
    if (authStatus !== "authenticated") {
      initialBootstrapOkRef.current = false;
      return;
    }
    void syncFromServer({
      includeAgents: true,
      rehydrateAllTabs: true,
      forceApprovals: false,
    });
  }, [authStatus, syncFromServer]);

  useEffect(() => {
    if (authStatus !== "authenticated") return;
    let closedByCleanup = false;
    let hasConnectedOnce = false;
    let ws: WebSocket | null = null;
    let retryTimer: ReturnType<typeof setTimeout> | null = null;
    let retryMs = 500;

    let pending: WsEnvelope[] = [];
    let rafId: number | null = null;
    let flushTimer: ReturnType<typeof setTimeout> | null = null;

    const cancelScheduledFlush = () => {
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      if (flushTimer !== null) {
        clearTimeout(flushTimer);
        flushTimer = null;
      }
    };

    const flush = () => {
      cancelScheduledFlush();
      if (pending.length === 0) return;
      const batch = pending;
      pending = [];
      dispatch({ type: "WS_EVENT_BATCH", envelopes: batch });
    };

    const scheduleFlush = () => {
      if (rafId !== null || flushTimer !== null) return;
      if (typeof requestAnimationFrame === "function") {
        rafId = requestAnimationFrame(() => {
          rafId = null;
          flush();
        });
      }
      flushTimer = setTimeout(() => {
        flushTimer = null;
        flush();
      }, 32);
    };

    const connect = () => {
      if (closedByCleanup) return;
      if (retryTimer !== null) {
        clearTimeout(retryTimer);
        retryTimer = null;
      }
      const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
      ws = new WebSocket(`${proto}//${window.location.host}/ws`);

      ws.onopen = () => {
        retryMs = 500;
        const isReconnect = hasConnectedOnce;
        hasConnectedOnce = true;
        dispatch({ type: "SET_WS_CONNECTED", connected: true });
        if (isReconnect || !initialBootstrapOkRef.current) {
          void syncFromServer({
            includeAgents: true,
            rehydrateVisibleTabs: isReconnect,
            rehydrateAllTabs: !initialBootstrapOkRef.current,
            forceApprovals: true,
          });
        }
      };

      ws.onmessage = (evt) => {
        try {
          const envelope = JSON.parse(evt.data as string) as WsEnvelope;
          if (envelope.type === "session_created") {
            hydratedTabsRef.current.add(envelope.tab_id);
          } else if (envelope.type === "session_closed") {
            hydratedTabsRef.current.delete(envelope.tab_id);
          }

          if (
            envelope.type === "session_update" ||
            envelope.type === "agent_stderr"
          ) {
            pending.push(envelope);
            scheduleFlush();
          } else {
            if (pending.length > 0) flush();
            dispatch({ type: "WS_EVENT", envelope });
            if (
              envelope.type === "approvals_synced" &&
              (envelope.payload as PendingApprovalsSnapshot | undefined)?.reason === "lagged"
            ) {
              void syncFromServer({
                includeAgents: false,
                rehydrateVisibleTabs: true,
                forceApprovals: false,
              });
            }
          }
        } catch {
          // Ignore malformed frame
        }
      };

      ws.onclose = () => {
        flush();
        dispatch({ type: "SET_WS_CONNECTED", connected: false });
        if (!closedByCleanup) {
          void checkAuthStatus();
          retryTimer = setTimeout(connect, retryMs);
          retryMs = Math.min(retryMs * 2, 5000);
        }
      };

      ws.onerror = () => {
        ws?.close();
      };
    };

    const handleResumeSync = () => {
      if (closedByCleanup) return;
      if (typeof document !== "undefined" && document.visibilityState === "hidden") {
        return;
      }
      if (!ws || ws.readyState === WebSocket.CLOSED) {
        retryMs = 500;
        connect();
      }
      if (Date.now() - lastSyncAtRef.current >= 1500) {
        void syncFromServer({
          includeAgents: false,
          rehydrateVisibleTabs: false,
          forceApprovals: false,
        });
      }
    };

    connect();
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", handleResumeSync);
    }
    if (typeof window !== "undefined") {
      window.addEventListener("online", handleResumeSync);
      window.addEventListener("focus", handleResumeSync);
    }

    return () => {
      closedByCleanup = true;
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", handleResumeSync);
      }
      if (typeof window !== "undefined") {
        window.removeEventListener("online", handleResumeSync);
        window.removeEventListener("focus", handleResumeSync);
      }
      cancelScheduledFlush();
      pending = [];
      if (retryTimer) clearTimeout(retryTimer);
      ws?.close();
    };
  }, [authStatus, checkAuthStatus, dispatch, syncFromServer]);

  const selectTab = useCallback(
    (tabId: string, pane: PaneTarget = "primary") => {
      dispatch({ type: "SELECT_TAB", tabId, pane });
      void hydrateTabEvents(tabId);
    },
    [hydrateTabEvents]
  );

  const openInSplit = useCallback(
    (tabId: string) => {
      dispatch({ type: "OPEN_IN_SPLIT", tabId });
      void hydrateTabEvents(tabId);
    },
    [hydrateTabEvents]
  );

  const setSplitMode = useCallback((enabled: boolean) => {
    dispatch({ type: "SET_SPLIT_MODE", enabled });
  }, []);

  const swapPanes = useCallback(() => {
    dispatch({ type: "SWAP_PANES" });
  }, []);

  const setFocusedPane = useCallback((pane: PaneTarget) => {
    dispatch({ type: "SET_FOCUSED_PANE", pane });
  }, []);

  const setDrawerOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_DRAWER_OPEN", open });
  }, []);

  const setDrawerHeight = useCallback((height: number) => {
    const clamped = Math.max(150, Math.min(560, Math.round(height)));
    try {
      window.localStorage.setItem(STORAGE_KEYS.DRAWER_HEIGHT, String(clamped));
    } catch {
      // ignore
    }
    dispatch({ type: "SET_DRAWER_HEIGHT", height: clamped });
  }, []);

  const setSidebarWidth = useCallback((width: number) => {
    const clamped = Math.max(220, Math.min(460, Math.round(width)));
    try {
      window.localStorage.setItem(STORAGE_KEYS.SIDEBAR_WIDTH, String(clamped));
    } catch {
      // ignore
    }
    dispatch({ type: "SET_SIDEBAR_WIDTH", width: clamped });
  }, []);

  const setSidebarCollapsed = useCallback((collapsed: boolean) => {
    dispatch({ type: "SET_SIDEBAR_COLLAPSED", collapsed });
  }, []);

  const setMobileSidebarOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_MOBILE_SIDEBAR_OPEN", open });
  }, []);

  const setShortcutsHelpOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_SHORTCUTS_HELP_OPEN", open });
  }, []);

  const setNewModalOpen = useCallback(
    (
      open: boolean,
      targetPane: PaneTarget = "primary",
      initialAgentId?: string | null,
      initialTab: NewModalTab = "new"
    ) => {
      dispatch({
        type: "SET_NEW_MODAL_OPEN",
        open,
        targetPane,
        initialAgentId,
        initialTab,
      });
    },
    []
  );

  const setAgentsModalOpen = useCallback(
    (open: boolean, initialAgentId?: string | null) => {
      dispatch({ type: "SET_AGENTS_MODAL_OPEN", open, initialAgentId });
    },
    []
  );

  const setQuotaModalOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_QUOTA_MODAL_OPEN", open });
  }, []);

  const setSessionCollabModalTabId = useCallback((tabId: string | null) => {
    dispatch({ type: "SET_SESSION_COLLAB_MODAL_TAB_ID", tabId });
  }, []);

  const setApprovalCenterOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_APPROVAL_CENTER_OPEN", open });
  }, []);

  const setCommandPaletteOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_COMMAND_PALETTE_OPEN", open });
  }, []);

  const setThemeMode = useCallback((mode: ThemeMode) => {
    try {
      window.localStorage.setItem(STORAGE_KEYS.THEME, mode);
    } catch {
      // ignore
    }
    dispatch({ type: "SET_THEME_MODE", mode, resolved: resolveTheme(mode) });
  }, []);

  const cycleThemeMode = useCallback(() => {
    const next: ThemeMode =
      store.getState().resolvedTheme === "dark" ? "light" : "dark";
    setThemeMode(next);
  }, [store, setThemeMode]);

  const addRecentCwd = useCallback(
    (cwd: string) => {
      const trimmed = cwd.trim();
      if (!trimmed) return;
      const current = store.getState().recentCwds;
      const next = [trimmed, ...current.filter((p) => p !== trimmed)].slice(0, 8);
      try {
        window.localStorage.setItem(STORAGE_KEYS.RECENT_CWDS, JSON.stringify(next));
      } catch {
        // ignore
      }
      dispatch({ type: "SET_RECENT_CWDS", cwds: next });
    },
    [store, dispatch]
  );

  const removeRecentCwd = useCallback(
    (cwd: string) => {
      const next = store.getState().recentCwds.filter((p) => p !== cwd);
      try {
        window.localStorage.setItem(STORAGE_KEYS.RECENT_CWDS, JSON.stringify(next));
      } catch {
        // ignore
      }
      dispatch({ type: "SET_RECENT_CWDS", cwds: next });
    },
    [store, dispatch]
  );

  const refreshAgents = useCallback(async () => {
    const res = await fetch("/api/agents");
    if (res.ok) {
      const agents = (await res.json()) as AgentInfo[];
      dispatch({ type: "SET_AGENTS", agents });
    }
  }, []);

  const addAgent = useCallback(
    async (payload: AgentUpsertPayload) => {
      const res = await fetch("/api/agents", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const body = (await res.json().catch(() => ({}))) as AgentInfo & { error?: string };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to add agent (${res.status})`);
      }
      await refreshAgents();
      return body;
    },
    [refreshAgents]
  );

  const updateAgent = useCallback(
    async (agentId: string, payload: AgentUpsertPayload) => {
      const res = await fetch(`/api/agents/${encodeURIComponent(agentId)}`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const body = (await res.json().catch(() => ({}))) as AgentInfo & { error?: string };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to update agent (${res.status})`);
      }
      await refreshAgents();
      return body;
    },
    [refreshAgents]
  );

  const deleteAgent = useCallback(
    async (agentId: string) => {
      const res = await fetch(`/api/agents/${encodeURIComponent(agentId)}`, {
        method: "DELETE",
      });
      const body = (await res.json().catch(() => ({}))) as { error?: string };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to delete agent (${res.status})`);
      }
      await refreshAgents();
    },
    [refreshAgents]
  );

  const fetchAgentHistory = useCallback(
    async (agentId: string, opts?: { cwd?: string; cursor?: string }) => {
      const params = new URLSearchParams();
      if (opts?.cwd && opts.cwd.trim()) {
        params.set("cwd", opts.cwd.trim());
      }
      if (opts?.cursor && opts.cursor.trim()) {
        params.set("cursor", opts.cursor.trim());
      }
      const qs = params.toString();
      const url = `/api/agents/${encodeURIComponent(agentId)}/history${qs ? `?${qs}` : ""}`;
      const res = await fetch(url);
      const body = (await res.json().catch(() => ({}))) as ListHistoricalSessionsResponse & {
        error?: string;
      };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to list historical sessions (${res.status})`);
      }
      return body;
    },
    []
  );

  const loadHistoricalSession = useCallback(
    async (payload: LoadHistoricalSessionPayload, targetPane: PaneTarget = "primary") => {
      const res = await fetch("/api/sessions/load", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const body = (await res.json().catch(() => ({}))) as SessionSnapshot & { error?: string };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to load historical session (${res.status})`);
      }
      addRecentCwd(payload.cwd);
      dispatch({
        type: "WS_EVENT",
        envelope: {
          type: "session_created",
          tab_id: body.tab_id,
          parent_tab_id: body.parent_tab_id,
          timestamp: Date.now(),
          payload: body,
        },
      });
      dispatch({ type: "SELECT_TAB", tabId: body.tab_id, pane: targetPane });
      if (!hydratedTabsRef.current.has(body.tab_id)) {
        void hydrateTabEvents(body.tab_id);
      }
      return body;
    },
    [addRecentCwd, hydrateTabEvents]
  );

  const deleteHistoricalSession = useCallback(async (agentId: string, sessionId: string) => {
    const res = await fetch(
      `/api/agents/${encodeURIComponent(agentId)}/history/${encodeURIComponent(sessionId)}`,
      { method: "DELETE" }
    );
    const body = (await res.json().catch(() => ({}))) as { error?: string };
    if (!res.ok) {
      throw new Error(body.error ?? `Failed to delete historical session (${res.status})`);
    }
  }, []);

  const createSession = useCallback(
    async (
      agentId: string,
      cwd: string,
      targetPane: PaneTarget = "primary",
      collaborationOverride?: CollaborationConfig | null
    ) => {
      const res = await fetch("/api/sessions", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          agent_id: agentId,
          cwd,
          ...(collaborationOverride ? { collaboration_override: collaborationOverride } : {}),
        }),
      });
      const body = (await res.json()) as SessionSnapshot & { error?: string };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to create session (${res.status})`);
      }
      addRecentCwd(cwd);
      dispatch({
        type: "WS_EVENT",
        envelope: {
          type: "session_created",
          tab_id: body.tab_id,
          parent_tab_id: body.parent_tab_id,
          timestamp: Date.now(),
          payload: body,
        },
      });
      dispatch({ type: "SELECT_TAB", tabId: body.tab_id, pane: targetPane });
      if (!hydratedTabsRef.current.has(body.tab_id)) {
        void hydrateTabEvents(body.tab_id);
      }
      return body;
    },
    [addRecentCwd, hydrateTabEvents]
  );

  const saveProjectCollaboration = useCallback(
    async (cwd: string, collaboration: CollaborationConfig) => {
      const res = await fetch("/api/projects/collaboration", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ cwd, collaboration }),
      });
      const body = (await res.json().catch(() => ({}))) as ProjectCheckResponse & {
        error?: string;
      };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to save project collaboration (${res.status})`);
      }
      return body;
    },
    []
  );

  const updateSessionCollaboration = useCallback(
    async (tabId: string, collaboration: CollaborationConfig) => {
      const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/collaboration`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ collaboration }),
      });
      const body = (await res.json().catch(() => ({}))) as SessionSnapshot & {
        error?: string;
      };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to update session collaboration (${res.status})`);
      }
      dispatch({ type: "MERGE_SESSION_COLLAB_SNAPSHOT", snapshot: body });
      return body;
    },
    []
  );

  const probeAgentModes = useCallback(async (agentId: string, cwd?: string) => {
    const trimmed = cwd?.trim();
    const res = await fetch(`/api/agents/${encodeURIComponent(agentId)}/probe-modes`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(trimmed ? { cwd: trimmed } : {}),
    });
    const body = (await res.json().catch(() => ({}))) as ProbeAgentModesResponse & {
      error?: string;
    };
    if (!res.ok) {
      throw new Error(body.error ?? `Failed to probe agent modes (${res.status})`);
    }
    return body;
  }, []);

  const fetchAllAgentQuotas = useCallback(
    async (opts?: { refresh?: boolean; includeUnconfigured?: boolean }) => {
      const params = new URLSearchParams();
      if (opts?.refresh) params.set("refresh", "true");
      if (opts?.includeUnconfigured === false) params.set("include_unconfigured", "false");
      const qs = params.toString();
      const res = await fetch(`/api/agents/quotas${qs ? `?${qs}` : ""}`);
      const body = (await res.json().catch(() => ({}))) as AgentQuotasListResponse & {
        error?: string;
      };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to fetch agent quotas (${res.status})`);
      }
      dispatch({ type: "SET_ALL_AGENT_QUOTAS", items: body.items ?? [] });
      return body;
    },
    []
  );

  const fetchAgentQuota = useCallback(async (agentId: string, refresh = false) => {
    const res = await fetch(
      `/api/agents/${encodeURIComponent(agentId)}/quota${refresh ? "?refresh=true" : ""}`
    );
    const body = (await res.json().catch(() => ({}))) as AgentQuotaSnapshot & { error?: string };
    if (!res.ok) {
      throw new Error(body.error ?? `Failed to fetch agent quota (${res.status})`);
    }
    dispatch({ type: "UPSERT_AGENT_QUOTA", snapshot: body });
    return body;
  }, []);

  const testAgentQuota = useCallback(async (payload: TestAgentQuotaPayload) => {
    const res = await fetch("/api/agents/quota/test", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const body = (await res.json().catch(() => ({}))) as AgentQuotaSnapshot & { error?: string };
    if (!res.ok) {
      throw new Error(body.error ?? `Failed to test quota command (${res.status})`);
    }
    return body;
  }, []);

  const setSessionMode = useCallback(async (tabId: string, modeId: string) => {
    const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/mode`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ mode_id: modeId }),
    });
    const body = (await res.json().catch(() => ({}))) as SessionSnapshot & { error?: string };
    if (!res.ok) {
      throw new Error(body.error ?? `Failed to set session mode (${res.status})`);
    }
    dispatch({ type: "MERGE_SESSION_MODE_SNAPSHOT", snapshot: body });
    return body;
  }, []);

  const sendPrompt = useCallback(async (tabId: string, text: string) => {
    dispatch({ type: "APPEND_USER_PROMPT", tabId, text });
    const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/prompt`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ text }),
    });
    if (!res.ok) {
      const body = (await res.json().catch(() => ({}))) as { error?: string };
      throw new Error(body.error ?? `Failed to send prompt (${res.status})`);
    }
  }, []);

  const setConfigOption = useCallback(
    async (tabId: string, configId: string, value: string | boolean) => {
      const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/config`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ config_id: configId, value }),
      });
      const body = (await res.json().catch(() => ({}))) as {
        config_options?: SessionConfigOption[];
        error?: string;
      };
      if (!res.ok) {
        throw new Error(body.error ?? `Failed to update config option (${res.status})`);
      }
      const configOptions = body.config_options ?? [];
      dispatch({ type: "SET_SESSION_CONFIG_OPTIONS", tabId, configOptions });
      return configOptions;
    },
    []
  );

  const cancelSession = useCallback(async (tabId: string) => {
    await fetch(`/api/sessions/${encodeURIComponent(tabId)}/cancel`, {
      method: "POST",
    });
  }, []);

  const closeSession = useCallback(async (tabId: string) => {
    await fetch(`/api/sessions/${encodeURIComponent(tabId)}`, {
      method: "DELETE",
    });
  }, []);

  const resolvePermission = useCallback(
    async (
      requestId: string,
      decision: { outcome: "selected"; option_id: string } | { outcome: "cancelled" }
    ) => {
      const res = await fetch(`/api/permissions/${encodeURIComponent(requestId)}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(decision),
      });
      if (res.status === 404) {
        // Already resolved or cancelled on another frontend — remove stale entry
        // and reconcile sessions/approvals with the server instead of getting stuck.
        dispatch({ type: "REMOVE_PENDING_PERMISSION", requestId });
        void syncFromServer({
          includeAgents: false,
          rehydrateVisibleTabs: false,
          forceApprovals: false,
        });
        return;
      }
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `Failed to resolve permission (${res.status})`);
      }
      dispatch({ type: "REMOVE_PENDING_PERMISSION", requestId });
    },
    [dispatch, syncFromServer]
  );

  const resolveElicitation = useCallback(
    async (
      requestId: string,
      decision: ElicitationDecisionPayload,
      tabId?: string,
      sourceRequest?: ElicitationRequestPayload
    ) => {
      const res = await fetch(`/api/elicitations/${encodeURIComponent(requestId)}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(decision),
      });
      if (res.status === 404) {
        // Already resolved or cancelled on another frontend — remove stale entry
        // and reconcile sessions/approvals with the server instead of getting stuck.
        dispatch({ type: "REMOVE_PENDING_ELICITATION", requestId });
        void syncFromServer({
          includeAgents: false,
          rehydrateVisibleTabs: false,
          forceApprovals: false,
        });
        return;
      }
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `Failed to resolve elicitation (${res.status})`);
      }
      dispatch({ type: "REMOVE_PENDING_ELICITATION", requestId });
      if (
        decision.action === "accept" &&
        tabId &&
        sourceRequest?.mode === "url" &&
        sourceRequest.elicitationId &&
        sourceRequest.url
      ) {
        dispatch({
          type: "TRACK_URL_ELICITATION",
          tabId,
          item: {
            elicitationId: sourceRequest.elicitationId,
            url: sourceRequest.url,
            message: sourceRequest.message,
            acceptedAt: Date.now(),
          },
        });
      }
    },
    [dispatch, syncFromServer]
  );

  const dismissUrlElicitation = useCallback((tabId: string, elicitationId: string) => {
    dispatch({ type: "DISMISS_URL_ELICITATION", tabId, elicitationId });
  }, []);

  const clearLogs = useCallback((tabId: string) => {
    dispatch({ type: "CLEAR_LOGS", tabId });
  }, []);

  const clearTimeline = useCallback((tabId: string) => {
    dispatch({ type: "CLEAR_TIMELINE", tabId });
  }, []);

  const appendLocalAssistantMessage = useCallback((tabId: string, text: string) => {
    dispatch({ type: "APPEND_ASSISTANT_MESSAGE", tabId, text });
  }, []);

  const openFilePreview = useCallback((target: FilePreviewTarget) => {
    dispatch({ type: "OPEN_FILE_PREVIEW", target });
  }, []);

  const selectFilePreviewTab = useCallback((tabId: string) => {
    dispatch({ type: "SELECT_FILE_PREVIEW_TAB", tabId });
  }, []);

  const closeFilePreviewTab = useCallback((tabId: string) => {
    dispatch({ type: "CLOSE_FILE_PREVIEW_TAB", tabId });
  }, []);

  const closeAllFilePreviews = useCallback(() => {
    dispatch({ type: "CLOSE_ALL_FILE_PREVIEWS" });
  }, []);

  const setFilePreviewOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_FILE_PREVIEW_OPEN", open });
  }, []);

  const setFilePreviewMode = useCallback((mode: FilePreviewMode) => {
    try {
      window.localStorage.setItem(STORAGE_KEYS.FILE_PREVIEW_MODE, mode);
    } catch {
      // ignore storage errors
    }
    dispatch({ type: "SET_FILE_PREVIEW_MODE", mode });
  }, []);

  const updateFilePreviewTabMeta = useCallback(
    (tabId: string, resolvedPath: string, label: string) => {
      dispatch({ type: "UPDATE_FILE_PREVIEW_TAB_META", tabId, resolvedPath, label });
    },
    []
  );

  const fetchTurnChanges = useCallback(
    async (tabId: string): Promise<SessionTurnChangesSummary | null> => {
      try {
        const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/changes`);
        if (!res.ok) return null;
        const summary = (await res.json()) as SessionTurnChangesSummary;
        dispatch({ type: "SET_TURN_CHANGES_SUMMARY", tabId, summary });
        return summary;
      } catch {
        return null;
      }
    },
    []
  );

  const refreshTurnChanges = useCallback(
    async (tabId: string): Promise<SessionTurnChangesSummary | null> => {
      try {
        const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/changes/refresh`, {
          method: "POST",
        });
        if (!res.ok) return null;
        const summary = (await res.json()) as SessionTurnChangesSummary;
        dispatch({ type: "SET_TURN_CHANGES_SUMMARY", tabId, summary });
        return summary;
      } catch {
        return null;
      }
    },
    []
  );

  const fetchTurnFileDiff = useCallback(
    async (tabId: string, turnId: string, path: string): Promise<TurnFileDiffResponse> => {
      const params = new URLSearchParams({ turn_id: turnId, path });
      const res = await fetch(
        `/api/sessions/${encodeURIComponent(tabId)}/changes/diff?${params.toString()}`
      );
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `加载文件 Diff 失败 (${res.status})`);
      }
      return (await res.json()) as TurnFileDiffResponse;
    },
    []
  );

  const fetchGitStatus = useCallback(
    async (tabId: string): Promise<GitStatusResponse | null> => {
      try {
        const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/git/status`);
        if (!res.ok) return null;
        const status = (await res.json()) as GitStatusResponse;
        dispatch({ type: "SET_GIT_STATUS", tabId, status });
        return status;
      } catch {
        return null;
      }
    },
    []
  );

  const fetchGitFileDiff = useCallback(
    async (tabId: string, path: string, scope: GitDiffScope): Promise<GitDiffDetailResponse> => {
      const params = new URLSearchParams({ path, scope });
      const res = await fetch(
        `/api/sessions/${encodeURIComponent(tabId)}/git/diff?${params.toString()}`
      );
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `加载 Git Diff 失败 (${res.status})`);
      }
      return (await res.json()) as GitDiffDetailResponse;
    },
    []
  );

  const fetchGitLog = useCallback(
    async (tabId: string, limit = 30): Promise<GitLogResponse> => {
      const params = new URLSearchParams({ limit: String(limit) });
      const res = await fetch(
        `/api/sessions/${encodeURIComponent(tabId)}/git/log?${params.toString()}`
      );
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `加载 Git 提交历史失败 (${res.status})`);
      }
      return (await res.json()) as GitLogResponse;
    },
    []
  );

  const fetchGitCommitDetail = useCallback(
    async (tabId: string, oid: string): Promise<GitCommitDetailResponse> => {
      const res = await fetch(
        `/api/sessions/${encodeURIComponent(tabId)}/git/commits/${encodeURIComponent(oid)}`
      );
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `加载 Commit 详情失败 (${res.status})`);
      }
      return (await res.json()) as GitCommitDetailResponse;
    },
    []
  );

  const fetchGitCommitFileDiff = useCallback(
    async (tabId: string, oid: string, path: string): Promise<GitDiffDetailResponse> => {
      const params = new URLSearchParams({ path });
      const res = await fetch(
        `/api/sessions/${encodeURIComponent(tabId)}/git/commits/${encodeURIComponent(oid)}/diff?${params.toString()}`
      );
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `加载 Commit 文件 Diff 失败 (${res.status})`);
      }
      return (await res.json()) as GitDiffDetailResponse;
    },
    []
  );

  const openTurnChangesPanel = useCallback((tabId: string, turnId?: string | null) => {
    dispatch({ type: "OPEN_TURN_CHANGES_PANEL", tabId, turnId });
  }, []);

  const setTurnChangesPanelOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_TURN_CHANGES_PANEL_OPEN", open });
  }, []);

  const setTurnChangesPanelMode = useCallback((mode: FilePreviewMode) => {
    try {
      window.localStorage.setItem(STORAGE_KEYS.TURN_CHANGES_MODE, mode);
    } catch {
      // ignore storage errors
    }
    dispatch({ type: "SET_TURN_CHANGES_PANEL_MODE", mode });
  }, []);

  const setTurnChangesSelectedTurnId = useCallback((turnId: string | null) => {
    dispatch({ type: "SET_TURN_CHANGES_SELECTED_TURN_ID", turnId });
  }, []);

  const openGitPanel = useCallback((tabId: string) => {
    dispatch({ type: "OPEN_GIT_PANEL", tabId });
  }, []);

  const setGitPanelOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_GIT_PANEL_OPEN", open });
  }, []);

  const setGitPanelMode = useCallback((mode: FilePreviewMode) => {
    try {
      window.localStorage.setItem(STORAGE_KEYS.GIT_PANEL_MODE, mode);
    } catch {
      // ignore storage errors
    }
    dispatch({ type: "SET_GIT_PANEL_MODE", mode });
  }, []);

  const requestScrollToMessage = useCallback(
    (tabId: string, opts: { messageId?: string | null; turnIndex?: number }) => {
      dispatch({
        type: "REQUEST_SCROLL_TO_MESSAGE",
        tabId,
        messageId: opts.messageId,
        turnIndex: opts.turnIndex,
      });
    },
    []
  );

  const loginWithToken = useCallback(
    async (token: string) => {
      const res = await fetch("/api/auth/login", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ token }),
      });
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `Authentication failed (${res.status})`);
      }
      const data = (await res.json().catch(() => ({}))) as { auth_required?: boolean };
      hydratedTabsRef.current.clear();
      dispatch({
        type: "SET_AUTH_STATE",
        authStatus: "authenticated",
        authRequired: Boolean(data.auth_required ?? true),
      });
    },
    [dispatch]
  );

  const logout = useCallback(async () => {
    await fetch("/api/auth/logout", { method: "POST" }).catch(() => {});
    hydratedTabsRef.current.clear();
    dispatch({
      type: "SET_AUTH_STATE",
      authStatus: "required",
      authRequired: true,
    });
  }, [dispatch]);

  const actions = useMemo<HubActions>(
    () => ({
      selectTab,
      openInSplit,
      setSplitMode,
      swapPanes,
      setFocusedPane,
      setDrawerOpen,
      setDrawerHeight,
      setSidebarWidth,
      setSidebarCollapsed,
      setMobileSidebarOpen,
      setShortcutsHelpOpen,
      setNewModalOpen,
      setAgentsModalOpen,
      setQuotaModalOpen,
      setSessionCollabModalTabId,
      setApprovalCenterOpen,
      setCommandPaletteOpen,
      setThemeMode,
      cycleThemeMode,
      addRecentCwd,
      removeRecentCwd,
      refreshAgents,
      addAgent,
      updateAgent,
      deleteAgent,
      fetchAgentHistory,
      loadHistoricalSession,
      deleteHistoricalSession,
      createSession,
      saveProjectCollaboration,
      updateSessionCollaboration,
      probeAgentModes,
      fetchAllAgentQuotas,
      fetchAgentQuota,
      testAgentQuota,
      sendPrompt,
      setConfigOption,
      setSessionMode,
      cancelSession,
      closeSession,
      resolvePermission,
      resolveElicitation,
      dismissUrlElicitation,
      clearLogs,
      clearTimeline,
      appendLocalAssistantMessage,
      openFilePreview,
      selectFilePreviewTab,
      closeFilePreviewTab,
      closeAllFilePreviews,
      setFilePreviewOpen,
      setFilePreviewMode,
      updateFilePreviewTabMeta,
      fetchTurnChanges,
      refreshTurnChanges,
      fetchTurnFileDiff,
      fetchGitStatus,
      fetchGitFileDiff,
      fetchGitLog,
      fetchGitCommitDetail,
      fetchGitCommitFileDiff,
      openTurnChangesPanel,
      setTurnChangesPanelOpen,
      setTurnChangesPanelMode,
      setTurnChangesSelectedTurnId,
      openGitPanel,
      setGitPanelOpen,
      setGitPanelMode,
      requestScrollToMessage,
      loginWithToken,
      logout,
    }),
    [
      selectTab,
      openInSplit,
      setSplitMode,
      swapPanes,
      setFocusedPane,
      setDrawerOpen,
      setDrawerHeight,
      setSidebarWidth,
      setSidebarCollapsed,
      setMobileSidebarOpen,
      setShortcutsHelpOpen,
      setNewModalOpen,
      setAgentsModalOpen,
      setQuotaModalOpen,
      setSessionCollabModalTabId,
      setApprovalCenterOpen,
      setCommandPaletteOpen,
      setThemeMode,
      cycleThemeMode,
      addRecentCwd,
      removeRecentCwd,
      refreshAgents,
      addAgent,
      updateAgent,
      deleteAgent,
      fetchAgentHistory,
      loadHistoricalSession,
      deleteHistoricalSession,
      createSession,
      saveProjectCollaboration,
      updateSessionCollaboration,
      probeAgentModes,
      fetchAllAgentQuotas,
      fetchAgentQuota,
      testAgentQuota,
      sendPrompt,
      setConfigOption,
      setSessionMode,
      cancelSession,
      closeSession,
      resolvePermission,
      resolveElicitation,
      dismissUrlElicitation,
      clearLogs,
      clearTimeline,
      appendLocalAssistantMessage,
      openFilePreview,
      selectFilePreviewTab,
      closeFilePreviewTab,
      closeAllFilePreviews,
      setFilePreviewOpen,
      setFilePreviewMode,
      updateFilePreviewTabMeta,
      fetchTurnChanges,
      refreshTurnChanges,
      fetchTurnFileDiff,
      fetchGitStatus,
      fetchGitFileDiff,
      fetchGitLog,
      fetchGitCommitDetail,
      fetchGitCommitFileDiff,
      openTurnChangesPanel,
      setTurnChangesPanelOpen,
      setTurnChangesPanelMode,
      setTurnChangesSelectedTurnId,
      openGitPanel,
      setGitPanelOpen,
      setGitPanelMode,
      requestScrollToMessage,
      loginWithToken,
      logout,
    ]
  );

  const contextValue = useMemo<HubStoreContextValue>(
    () => ({ store, actions }),
    [store, actions]
  );

  return (
    <HubStoreContext.Provider value={contextValue}>
      <ThemeSynchronizer />
      {children}
    </HubStoreContext.Provider>
  );
}

export function useHub(): HubContextValue {
  const store = useHubStore();
  const actions = useHubActions();
  const state = useSyncExternalStore(store.subscribe, store.getState, store.getState);
  const allPendingPermissions = selectAllPendingPermissions(state);
  const allPendingElicitations = selectAllPendingElicitations(state);
  return useMemo<HubContextValue>(
    () => ({
      ...actions,
      state,
      allPendingPermissions,
      allPendingElicitations,
    }),
    [actions, state, allPendingPermissions, allPendingElicitations]
  );
}
