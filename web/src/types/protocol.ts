export type TabStatus =
  | "starting"
  | "idle"
  | "running"
  | "waiting_permission"
  | "error"
  | "closed";

export type ThemeMode = "dark" | "light" | "system";
export type ResolvedTheme = "dark" | "light";
export type PaneTarget = "primary" | "secondary";

export interface AgentInfo {
  id: string;
  name: string;
  description: string;
  command: string;
  args?: string[];
  env?: Record<string, string>;
  context_window?: number | null;
  installed?: boolean;
  resolved_path?: string | null;
}

export interface AgentUpsertPayload {
  id: string;
  name: string;
  description: string;
  command: string;
  args: string[];
  env: Record<string, string>;
  context_window: number | null;
}

export interface SessionCost {
  amount: number;
  currency: string;
}

export interface TokenUsageBreakdown {
  total_tokens: number;
  input_tokens: number;
  output_tokens: number;
  thought_tokens?: number | null;
  cached_read_tokens?: number | null;
  cached_write_tokens?: number | null;
}

export interface FsBrowseEntry {
  name: string;
  path: string;
  is_git_repo: boolean;
  has_hub_config: boolean;
}

export interface FsRootShortcut {
  name: string;
  path: string;
}

export interface FsBreadcrumb {
  name: string;
  path: string;
}

export interface FsBrowseResponse {
  current_path: string;
  parent_path: string | null;
  breadcrumbs: FsBreadcrumb[];
  entries: FsBrowseEntry[];
  roots: FsRootShortcut[];
  is_git_repo: boolean;
  has_hub_config: boolean;
}

export interface ProjectCheckResponse {
  cwd: string;
  exists: boolean;
  is_dir: boolean;
  collaboration_enabled: boolean;
  allowed_sub_agents: string[] | null;
  max_depth: number;
  max_fan_out: number;
  sub_agent_mode: string;
  error: string | null;
}

export interface SessionConfigSelectOption {
  value: string;
  name: string;
  description?: string | null;
}

export interface SessionConfigSelectGroup {
  group: string;
  name: string;
  options: SessionConfigSelectOption[];
}

export type SessionConfigOptionCategory =
  | "mode"
  | "model"
  | "model_config"
  | "speed"
  | "thought_level"
  | string;

export type SessionConfigOption =
  | {
      id: string;
      name: string;
      description?: string | null;
      category?: SessionConfigOptionCategory | null;
      type: "select";
      currentValue: string;
      options: SessionConfigSelectOption[] | SessionConfigSelectGroup[];
    }
  | {
      id: string;
      name: string;
      description?: string | null;
      category?: SessionConfigOptionCategory | null;
      type: "boolean";
      currentValue: boolean;
    };

export interface AvailableCommandInput {
  hint?: string | null;
  [key: string]: unknown;
}

export interface AvailableCommand {
  name: string;
  description: string;
  input?: AvailableCommandInput | null;
}

export interface SessionSnapshot {
  tab_id: string;
  parent_tab_id: string | null;
  child_tab_ids: string[];
  agent_id: string;
  agent_name: string;
  cwd: string;
  acp_session_id: string | null;
  depth: number;
  call_stack: string[];
  collaboration_enabled: boolean;
  sub_agent_mode: string | null;
  status: TabStatus;
  error_message: string | null;
  pid?: number | null;
  context_used?: number | null;
  context_window?: number | null;
  session_cost?: SessionCost | null;
  token_usage?: TokenUsageBreakdown | null;
  config_options?: SessionConfigOption[];
  available_commands?: AvailableCommand[];
}

export type WsEventType =
  | "session_update"
  | "session_created"
  | "session_status"
  | "permission_requested"
  | "permission_resolved"
  | "agent_stderr"
  | "session_closed";

export interface WsEnvelope<T = unknown> {
  type: WsEventType;
  tab_id: string;
  parent_tab_id: string | null;
  timestamp: number;
  payload: T;
}

export interface ContentBlock {
  type: string;
  text?: string;
  data?: string;
  mimeType?: string;
  uri?: string;
  name?: string;
}

export interface ToolCallLocation {
  path: string;
  line?: number | null;
}

export type ToolCallContentItem =
  | {
      type: "content";
      content: ContentBlock;
    }
  | {
      type: "diff";
      path: string;
      oldText?: string | null;
      newText: string;
    }
  | {
      type: "terminal";
      terminalId: string;
    }
  | {
      type: string;
      [key: string]: unknown;
    };

export interface ToolCallData {
  toolCallId: string;
  title: string;
  name?: string | null;
  kind?: string;
  status?: "pending" | "in_progress" | "completed" | "failed" | string;
  content?: ToolCallContentItem[];
  locations?: ToolCallLocation[];
  rawInput?: unknown;
  rawOutput?: unknown;
}

export interface PlanEntry {
  content: string;
  priority: "high" | "medium" | "low" | string;
  status: "pending" | "in_progress" | "completed" | string;
}

export type SessionUpdatePayload =
  | {
      sessionUpdate: "agent_message_chunk" | "agent_thought_chunk" | "user_message_chunk";
      content: ContentBlock;
    }
  | ({ sessionUpdate: "tool_call" } & ToolCallData)
  | ({ sessionUpdate: "tool_call_update"; toolCallId: string } & Partial<ToolCallData>)
  | {
      sessionUpdate: "plan";
      entries: PlanEntry[];
    }
  | {
      sessionUpdate: "plan_update";
      plan: {
        type: "items" | "markdown";
        planId: string;
        entries?: PlanEntry[];
        content?: string;
        path?: string;
      };
    }
  | {
      sessionUpdate: "usage_update";
      used: number;
      size: number;
      cost?: SessionCost | null;
    }
  | {
      sessionUpdate: "config_option_update";
      configOptions: SessionConfigOption[];
    }
  | {
      sessionUpdate: "available_commands_update";
      availableCommands: AvailableCommand[];
    }
  | {
      sessionUpdate: string;
      [key: string]: unknown;
    };

export interface SessionNotificationPayload {
  sessionId?: string;
  update?: SessionUpdatePayload;
}

export type PermissionOptionKind =
  | "allow_once"
  | "allow_always"
  | "reject_once"
  | "reject_always";

export interface PermissionOption {
  optionId: string;
  name: string;
  kind: PermissionOptionKind | string;
}

export interface PermissionRequestPayload {
  request_id: string;
  sessionId?: string;
  session_id?: string;
  toolCall?: Partial<ToolCallData> & { toolCallId: string };
  tool_call?: Partial<ToolCallData> & { toolCallId: string };
  options: PermissionOption[];
  is_read_only_subagent: boolean;
}

export interface PendingPermissionItem {
  tabId: string;
  session: SessionSnapshot | undefined;
  parentSession: SessionSnapshot | undefined;
  request: PermissionRequestPayload;
}

export type TimelineItem =
  | {
      id: string;
      kind: "user";
      text: string;
      timestamp: number;
    }
  | {
      id: string;
      kind: "assistant";
      text: string;
      timestamp: number;
    }
  | {
      id: string;
      kind: "thought";
      text: string;
      timestamp: number;
    }
  | {
      id: string;
      kind: "tool";
      tool: ToolCallData;
      timestamp: number;
    }
  | {
      id: string;
      kind: "plan";
      entries: PlanEntry[];
      markdown?: string;
      timestamp: number;
    }
  | {
      id: string;
      kind: "subagent";
      childTabId: string;
      agentId: string;
      agentName: string;
      subAgentMode: string | null;
      timestamp: number;
    };

export interface DebugLogEntry {
  id: string;
  category: "acp" | "stderr";
  timestamp: number;
  summary: string;
  raw: unknown;
}
