import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useReducer,
  useRef,
} from "react";
import type {
  AgentInfo,
  DebugLogEntry,
  PermissionRequestPayload,
  SessionNotificationPayload,
  SessionSnapshot,
  TabStatus,
  TimelineItem,
  ToolCallData,
  WsEnvelope,
} from "../types/protocol";

interface HubState {
  agents: AgentInfo[];
  sessions: Record<string, SessionSnapshot>;
  sessionOrder: string[];
  activeTabId: string | null;
  timelines: Record<string, TimelineItem[]>;
  pendingPermissions: Record<string, PermissionRequestPayload[]>;
  logs: Record<string, DebugLogEntry[]>;
  wsConnected: boolean;
  drawerOpen: boolean;
  newModalOpen: boolean;
}

const initialState: HubState = {
  agents: [],
  sessions: {},
  sessionOrder: [],
  activeTabId: null,
  timelines: {},
  pendingPermissions: {},
  logs: {},
  wsConnected: false,
  drawerOpen: false,
  newModalOpen: false,
};

type Action =
  | { type: "SET_AGENTS"; agents: AgentInfo[] }
  | { type: "HYDRATE_SESSIONS"; sessions: SessionSnapshot[] }
  | { type: "HYDRATE_TAB_EVENTS"; tabId: string; events: WsEnvelope[] }
  | { type: "SELECT_TAB"; tabId: string | null }
  | { type: "SET_WS_CONNECTED"; connected: boolean }
  | { type: "SET_DRAWER_OPEN"; open: boolean }
  | { type: "SET_NEW_MODAL_OPEN"; open: boolean }
  | { type: "APPEND_USER_PROMPT"; tabId: string; text: string }
  | { type: "CLEAR_LOGS"; tabId: string }
  | { type: "WS_EVENT"; envelope: WsEnvelope };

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

function applyWsEnvelope(
  state: HubState,
  envelope: WsEnvelope,
  isReplay = false
): HubState {
  const { tab_id, type, timestamp, payload } = envelope;

  switch (type) {
    case "session_created": {
      const snap = payload as SessionSnapshot;
      const sessions = { ...state.sessions, [snap.tab_id]: snap };
      if (snap.parent_tab_id && sessions[snap.parent_tab_id]) {
        const parent = sessions[snap.parent_tab_id];
        if (!parent.child_tab_ids.includes(snap.tab_id)) {
          sessions[snap.parent_tab_id] = {
            ...parent,
            child_tab_ids: [...parent.child_tab_ids, snap.tab_id],
          };
        }
      }
      const sessionOrder = state.sessionOrder.includes(snap.tab_id)
        ? state.sessionOrder
        : [...state.sessionOrder, snap.tab_id];
      const activeTabId =
        state.activeTabId ?? (snap.parent_tab_id === null ? snap.tab_id : state.activeTabId);
      return {
        ...state,
        sessions,
        sessionOrder,
        activeTabId,
      };
    }

    case "session_status": {
      const p = payload as {
        status: TabStatus;
        error_message?: string | null;
        stop_reason?: string | null;
      };
      const existing = state.sessions[tab_id];
      const sessions = existing
        ? {
            ...state.sessions,
            [tab_id]: {
              ...existing,
              status: p.status,
              error_message: p.error_message ?? (p.status === "error" ? existing.error_message : null),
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
      return { ...state, sessions, logs };
    }

    case "session_update": {
      const notif = payload as SessionNotificationPayload;
      const update = notif?.update;
      let timelines = state.timelines;
      if (update) {
        const list = [...(state.timelines[tab_id] ?? [])];
        const kind = update.sessionUpdate;

        if (kind === "agent_message_chunk") {
          const text = (update as { content?: { text?: string } }).content?.text ?? "";
          if (text) {
            const last = list[list.length - 1];
            if (last && last.kind === "assistant") {
              list[list.length - 1] = { ...last, text: last.text + text };
            } else {
              list.push({ id: nextId("msg"), kind: "assistant", text, timestamp });
            }
          }
        } else if (kind === "agent_thought_chunk") {
          const text = (update as { content?: { text?: string } }).content?.text ?? "";
          if (text) {
            const last = list[list.length - 1];
            if (last && last.kind === "thought") {
              list[list.length - 1] = { ...last, text: last.text + text };
            } else {
              list.push({ id: nextId("thought"), kind: "thought", text, timestamp });
            }
          }
        } else if (kind === "user_message_chunk") {
          const text = (update as { content?: { text?: string } }).content?.text ?? "";
          if (text) {
            list.push({ id: nextId("user"), kind: "user", text, timestamp });
          }
        } else if (kind === "tool_call") {
          const tc = update as unknown as ToolCallData;
          const idx = list.findIndex(
            (item) => item.kind === "tool" && item.tool.toolCallId === tc.toolCallId
          );
          if (idx >= 0) {
            const prev = list[idx] as Extract<TimelineItem, { kind: "tool" }>;
            list[idx] = { ...prev, tool: { ...prev.tool, ...tc } };
          } else {
            list.push({ id: nextId("tool"), kind: "tool", tool: tc, timestamp });
          }
        } else if (kind === "tool_call_update") {
          const upd = update as unknown as Partial<ToolCallData> & { toolCallId: string };
          const idx = list.findIndex(
            (item) => item.kind === "tool" && item.tool.toolCallId === upd.toolCallId
          );
          if (idx >= 0) {
            const prev = list[idx] as Extract<TimelineItem, { kind: "tool" }>;
            list[idx] = {
              ...prev,
              tool: {
                ...prev.tool,
                ...upd,
                content: upd.content ?? prev.tool.content,
                locations: upd.locations ?? prev.tool.locations,
              },
            };
          } else {
            list.push({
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
          const entries = (update as { entries?: [] }).entries ?? [];
          const idx = list.findIndex((item) => item.kind === "plan");
          if (idx >= 0) {
            list[idx] = { id: list[idx].id, kind: "plan", entries, timestamp };
          } else {
            list.push({ id: nextId("plan"), kind: "plan", entries, timestamp });
          }
        } else if (kind === "plan_update") {
          const plan = (update as {
            plan?: { type?: string; entries?: []; content?: string };
          }).plan;
          if (plan) {
            const idx = list.findIndex((item) => item.kind === "plan");
            const item: TimelineItem = {
              id: idx >= 0 ? list[idx].id : nextId("plan"),
              kind: "plan",
              entries: plan.entries ?? [],
              markdown: plan.content,
              timestamp,
            };
            if (idx >= 0) list[idx] = item;
            else list.push(item);
          }
        }

        timelines = { ...state.timelines, [tab_id]: list };
      }

      const summary = update?.sessionUpdate ? `session/update: ${update.sessionUpdate}` : "session/update";
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary,
        raw: payload,
      });

      return { ...state, timelines, logs };
    }

    case "permission_requested": {
      const req = payload as PermissionRequestPayload;
      const existing = state.pendingPermissions[tab_id] ?? [];
      if (existing.some((p) => p.request_id === req.request_id)) {
        return state;
      }
      if (!isReplay && typeof window !== "undefined" && "Notification" in window) {
        if (window.Notification.permission === "granted") {
          const title = req.is_read_only_subagent
            ? "只读子代理请求权限"
            : "Agent 请求权限确认";
          const toolTitle = req.toolCall?.title ?? req.tool_call?.title ?? "Tool operation";
          new window.Notification(title, { body: toolTitle });
        }
      }
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `permission_requested (${req.request_id})`,
        raw: payload,
      });
      return {
        ...state,
        pendingPermissions: {
          ...state.pendingPermissions,
          [tab_id]: [...existing, req],
        },
        logs,
      };
    }

    case "permission_resolved": {
      const p = payload as { request_id: string };
      const existing = state.pendingPermissions[tab_id] ?? [];
      const filtered = existing.filter((item) => item.request_id !== p.request_id);
      const logs = appendLog(state.logs, tab_id, {
        id: nextId("log"),
        category: "acp",
        timestamp,
        summary: `permission_resolved (${p.request_id})`,
        raw: payload,
      });
      return {
        ...state,
        pendingPermissions: {
          ...state.pendingPermissions,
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
        state.activeTabId === tab_id ? (sessionOrder[0] ?? null) : state.activeTabId;
      const pendingPermissions = { ...state.pendingPermissions };
      delete pendingPermissions[tab_id];
      return {
        ...state,
        sessions,
        sessionOrder,
        activeTabId,
        pendingPermissions,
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
      return { ...state, sessions, sessionOrder: order, activeTabId };
    }
    case "HYDRATE_TAB_EVENTS": {
      let next: HubState = {
        ...state,
        timelines: { ...state.timelines, [action.tabId]: [] },
        logs: { ...state.logs, [action.tabId]: [] },
        pendingPermissions: { ...state.pendingPermissions, [action.tabId]: [] },
      };
      for (const env of action.events) {
        if (env.type !== "session_created" && env.type !== "session_closed") {
          next = applyWsEnvelope(next, env, true);
        }
      }
      return next;
    }
    case "SELECT_TAB":
      return { ...state, activeTabId: action.tabId };
    case "SET_WS_CONNECTED":
      return { ...state, wsConnected: action.connected };
    case "SET_DRAWER_OPEN":
      return { ...state, drawerOpen: action.open };
    case "SET_NEW_MODAL_OPEN":
      return { ...state, newModalOpen: action.open };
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
            },
          ],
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
    default:
      return state;
  }
}

interface HubContextValue {
  state: HubState;
  selectTab: (tabId: string) => void;
  setDrawerOpen: (open: boolean) => void;
  setNewModalOpen: (open: boolean) => void;
  createSession: (agentId: string, cwd: string) => Promise<SessionSnapshot>;
  sendPrompt: (tabId: string, text: string) => Promise<void>;
  cancelSession: (tabId: string) => Promise<void>;
  closeSession: (tabId: string) => Promise<void>;
  resolvePermission: (
    requestId: string,
    decision: { outcome: "selected"; option_id: string } | { outcome: "cancelled" }
  ) => Promise<void>;
  clearLogs: (tabId: string) => void;
}

const HubContext = createContext<HubContextValue | null>(null);

export function HubProvider({ children }: { children: React.ReactNode }) {
  const [state, dispatch] = useReducer(reducer, initialState);
  const hydratedTabsRef = useRef<Set<string>>(new Set());

  const hydrateTabEvents = useCallback(async (tabId: string) => {
    if (hydratedTabsRef.current.has(tabId)) return;
    hydratedTabsRef.current.add(tabId);
    try {
      const res = await fetch(`/api/sessions/${encodeURIComponent(tabId)}/events`);
      if (res.ok) {
        const events = (await res.json()) as WsEnvelope[];
        dispatch({ type: "HYDRATE_TAB_EVENTS", tabId, events });
      }
    } catch {
      hydratedTabsRef.current.delete(tabId);
    }
  }, []);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const [agentsRes, sessionsRes] = await Promise.all([
          fetch("/api/agents"),
          fetch("/api/sessions"),
        ]);
        if (!active) return;
        if (agentsRes.ok) {
          const agents = (await agentsRes.json()) as AgentInfo[];
          dispatch({ type: "SET_AGENTS", agents });
        }
        if (sessionsRes.ok) {
          const sessions = (await sessionsRes.json()) as SessionSnapshot[];
          dispatch({ type: "HYDRATE_SESSIONS", sessions });
          for (const s of sessions) {
            void hydrateTabEvents(s.tab_id);
          }
        }
      } catch {
        // Initial fetch failure will recover on WS reconnect.
      }
    })();

    return () => {
      active = false;
    };
  }, [hydrateTabEvents]);

  useEffect(() => {
    let closedByCleanup = false;
    let ws: WebSocket | null = null;
    let retryTimer: ReturnType<typeof setTimeout> | null = null;
    let retryMs = 500;

    const connect = () => {
      if (closedByCleanup) return;
      const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
      ws = new WebSocket(`${proto}//${window.location.host}/ws`);

      ws.onopen = () => {
        retryMs = 500;
        dispatch({ type: "SET_WS_CONNECTED", connected: true });
      };

      ws.onmessage = (evt) => {
        try {
          const envelope = JSON.parse(evt.data as string) as WsEnvelope;
          if (envelope.type === "session_created") {
            hydratedTabsRef.current.add(envelope.tab_id);
          }
          dispatch({ type: "WS_EVENT", envelope });
        } catch {
          // Ignore malformed frame
        }
      };

      ws.onclose = () => {
        dispatch({ type: "SET_WS_CONNECTED", connected: false });
        if (!closedByCleanup) {
          retryTimer = setTimeout(connect, retryMs);
          retryMs = Math.min(retryMs * 2, 5000);
        }
      };

      ws.onerror = () => {
        ws?.close();
      };
    };

    connect();

    return () => {
      closedByCleanup = true;
      if (retryTimer) clearTimeout(retryTimer);
      ws?.close();
    };
  }, []);

  const selectTab = useCallback(
    (tabId: string) => {
      dispatch({ type: "SELECT_TAB", tabId });
      void hydrateTabEvents(tabId);
    },
    [hydrateTabEvents]
  );

  const setDrawerOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_DRAWER_OPEN", open });
  }, []);

  const setNewModalOpen = useCallback((open: boolean) => {
    dispatch({ type: "SET_NEW_MODAL_OPEN", open });
  }, []);

  const createSession = useCallback(async (agentId: string, cwd: string) => {
    const res = await fetch("/api/sessions", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ agent_id: agentId, cwd }),
    });
    const body = (await res.json()) as SessionSnapshot & { error?: string };
    if (!res.ok) {
      throw new Error(body.error ?? `Failed to create session (${res.status})`);
    }
    hydratedTabsRef.current.add(body.tab_id);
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
    dispatch({ type: "SELECT_TAB", tabId: body.tab_id });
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
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? `Failed to resolve permission (${res.status})`);
      }
    },
    []
  );

  const clearLogs = useCallback((tabId: string) => {
    dispatch({ type: "CLEAR_LOGS", tabId });
  }, []);

  return (
    <HubContext.Provider
      value={{
        state,
        selectTab,
        setDrawerOpen,
        setNewModalOpen,
        createSession,
        sendPrompt,
        cancelSession,
        closeSession,
        resolvePermission,
        clearLogs,
      }}
    >
      {children}
    </HubContext.Provider>
  );
}

export function useHub(): HubContextValue {
  const ctx = useContext(HubContext);
  if (!ctx) throw new Error("useHub must be used inside HubProvider");
  return ctx;
}
