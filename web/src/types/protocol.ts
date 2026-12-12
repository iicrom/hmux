export type TabStatus =
  | "starting"
  | "idle"
  | "running"
  | "waiting_permission"
  | "waiting_elicitation"
  | "error"
  | "closed";

export type ThemeMode = "dark" | "light" | "system";
export type ResolvedTheme = "dark" | "light";
export type PaneTarget = "primary" | "secondary";
export type FilePreviewMode = "split" | "modal";
export type NewModalTab = "new" | "history";
export type SessionOrigin = "new" | "loaded" | "resumed";
export type SessionRestoreMode = "auto" | "load" | "resume";

export interface AgentSessionCapabilities {
  load_session: boolean;
  list_sessions: boolean;
  resume_session: boolean;
  delete_session: boolean;
}

export interface HistoricalSessionItem {
  session_id: string;
  agent_id: string;
  agent_name: string;
  cwd: string;
  title: string | null;
  updated_at: string | null;
  additional_directories?: string[];
  active_tab_id: string | null;
}

export interface ListHistoricalSessionsResponse {
  agent_id: string;
  agent_name: string;
  capabilities: AgentSessionCapabilities;
  sessions: HistoricalSessionItem[];
  next_cursor: string | null;
}

export interface SubAgentModeMapping {
  readOnly?: string | null;
  readWrite?: string | null;
}

export interface SubAgentModelConfig {
  defaultModel?: string | null;
  allowedModels?: string[] | null;
}

export interface SessionModeInfo {
  id: string;
  name: string;
  description?: string | null;
}

export interface SessionModesSnapshot {
  current_mode_id: string;
  available_modes: SessionModeInfo[];
}

export interface CollaborationConfig {
  enabled: boolean;
  allowedSubAgents?: string[] | null;
  maxDepth: number;
  maxFanOut: number;
  maxIdleSubSessions?: number;
  subAgentMode: string;
  agentSessionModes?: Record<string, SubAgentModeMapping>;
  agentModels?: Record<string, SubAgentModelConfig>;
}

export interface LoadHistoricalSessionPayload {
  agent_id: string;
  session_id: string;
  cwd: string;
  title?: string | null;
  updated_at?: string | null;
  mode?: SessionRestoreMode;
  collaboration_override?: CollaborationConfig | null;
}

export interface AgentQuotaConfig {
  command: string;
  args?: string[];
  env?: Record<string, string>;
  timeout_ms?: number | null;
  cache_ttl_secs?: number | null;
}

export type QuotaStatus =
  | "ok"
  | "warning"
  | "exhausted"
  | "unconfigured"
  | "auth_required"
  | "error";

export type QuotaErrorKind =
  | "command_not_found"
  | "timeout"
  | "command_failed"
  | "invalid_output"
  | "auth_required"
  | "unknown";

export type QuotaDisplayMode = "remaining" | "used";

export interface QuotaBucket {
  id: string;
  label: string;
  window?: string | null;
  models?: string[];
  unit: string;
  used?: number | null;
  remaining?: number | null;
  limit?: number | null;
  used_percent?: number | null;
  remaining_percent?: number | null;
  resets_at?: string | null;
  resets_at_ms?: number | null;
  primary?: boolean;
  display_mode?: QuotaDisplayMode;
}

export interface AgentQuotaSnapshot {
  agent_id: string;
  agent_name: string;
  configured: boolean;
  status: QuotaStatus;
  plan?: string | null;
  account?: string | null;
  summary?: string | null;
  message?: string | null;
  buckets: QuotaBucket[];
  extra?: unknown;
  fetched_at?: number | null;
  cached: boolean;
  stale: boolean;
  duration_ms?: number | null;
  error?: string | null;
  error_kind?: QuotaErrorKind | null;
}

export interface AgentQuotasListResponse {
  items: AgentQuotaSnapshot[];
  checked_at: number;
}

export interface TestAgentQuotaPayload {
  agent_id?: string | null;
  agent_name?: string | null;
  agent_command?: string | null;
  agent_env?: Record<string, string>;
  quota: AgentQuotaConfig;
}

export interface AgentInfo {
  id: string;
  name: string;
  description: string;
  command: string;
  args?: string[];
  env?: Record<string, string>;
  context_window?: number | null;
  allow_as_sub_agent?: boolean;
  is_antigravity?: boolean;
  sub_agent_modes?: SubAgentModeMapping;
  sub_agent_models?: SubAgentModelConfig;
  quota?: AgentQuotaConfig | null;
  quota_configured?: boolean;
  quota_command_installed?: boolean;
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
  allow_as_sub_agent?: boolean;
  sub_agent_modes?: SubAgentModeMapping | null;
  sub_agent_models?: SubAgentModelConfig | null;
  quota?: AgentQuotaConfig | null;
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

export type FsPreviewKind =
  | "text"
  | "markdown"
  | "image"
  | "svg"
  | "pdf"
  | "audio"
  | "video"
  | "binary"
  | "directory";

export interface FsPreviewDirEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
  modified_at?: number | null;
}

export interface FsPreviewResponse {
  kind: FsPreviewKind;
  path: string;
  name: string;
  parent_path: string | null;
  mime_type: string;
  language?: string | null;
  size: number;
  modified_at?: number | null;
  is_binary: boolean;
  truncated: boolean;
  truncated_bytes?: number | null;
  line_count?: number | null;
  text?: string | null;
  entries?: FsPreviewDirEntry[] | null;
}

export interface FilePreviewTarget {
  path: string;
  baseDir?: string | null;
  line?: number | null;
  endLine?: number | null;
  label?: string | null;
}

export interface FilePreviewTab {
  id: string;
  path: string;
  baseDir?: string | null;
  line?: number | null;
  endLine?: number | null;
  label: string;
  revision: number;
}

export interface ProjectCheckResponse {
  cwd: string;
  exists: boolean;
  is_dir: boolean;
  has_hub_file?: boolean;
  collaboration_enabled: boolean;
  allowed_sub_agents: string[] | null;
  max_depth: number;
  max_fan_out: number;
  max_idle_sub_sessions?: number;
  sub_agent_mode: string;
  agent_session_modes?: Record<string, SubAgentModeMapping>;
  agent_models?: Record<string, SubAgentModelConfig>;
  error: string | null;
}

export interface ProbeAgentModesResponse {
  agent_id: string;
  session_modes?: SessionModesSnapshot | null;
  config_options: SessionConfigOption[];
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
  title?: string | null;
  updated_at?: string | null;
  origin?: SessionOrigin;
  session_capabilities?: AgentSessionCapabilities;
  depth: number;
  max_depth?: number;
  call_stack: string[];
  collaboration_enabled: boolean;
  mcp_injected?: boolean;
  collaboration?: CollaborationConfig | null;
  sub_agent_mode: string | null;
  applied_session_mode?: string | null;
  applied_model?: string | null;
  session_modes?: SessionModesSnapshot | null;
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

export interface SubAgentPendingPermission {
  request_id: string;
  title: string;
  tool_call_id?: string | null;
  kind?: string | null;
  command_preview?: string | null;
  requested_at: number;
}

export interface SubAgentSummary {
  sub_session_id: string;
  parent_tab_id: string;
  agent_id: string;
  agent_name: string;
  title: string;
  prompt_preview: string;
  sub_agent_mode: string;
  applied_session_mode?: string | null;
  applied_model?: string | null;
  depth: number;
  status: TabStatus;
  process_alive: boolean;
  can_follow_up: boolean;
  turn_count: number;
  latest_activity?: string | null;
  cancel_requested?: boolean;
  pending_permissions?: SubAgentPendingPermission[];
  final_response: string;
  stop_reason?: string | null;
  error_message?: string | null;
  token_usage?: TokenUsageBreakdown | null;
  context_used?: number | null;
  context_window?: number | null;
  session_cost?: SessionCost | null;
  started_at: number;
  updated_at: number;
  ended_at?: number | null;
}

export type WsEventType =
  | "session_update"
  | "session_created"
  | "session_status"
  | "sub_agent_updated"
  | "permission_requested"
  | "permission_resolved"
  | "elicitation_requested"
  | "elicitation_resolved"
  | "elicitation_completed"
  | "approvals_synced"
  | "agent_stderr"
  | "agent_quota_updated"
  | "turn_changes_updated"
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
      sessionUpdate: "session_info_update";
      title?: string | null;
      updatedAt?: string | null;
    }
  | {
      sessionUpdate: "current_mode_update";
      currentModeId: string;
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
  approvals_version?: number;
}

export interface PendingPermissionItem {
  tabId: string;
  session: SessionSnapshot | undefined;
  parentSession: SessionSnapshot | undefined;
  request: PermissionRequestPayload;
}

export interface ElicitationEnumOption {
  const: string;
  title: string;
  description?: string | null;
}

export interface ElicitationStringProperty {
  type: "string";
  title?: string | null;
  description?: string | null;
  minLength?: number | null;
  maxLength?: number | null;
  pattern?: string | null;
  format?: "email" | "uri" | "date" | "date-time" | string | null;
  default?: string | null;
  enum?: string[] | null;
  oneOf?: ElicitationEnumOption[] | null;
}

export interface ElicitationNumberProperty {
  type: "number" | "integer";
  title?: string | null;
  description?: string | null;
  minimum?: number | null;
  maximum?: number | null;
  default?: number | null;
}

export interface ElicitationBooleanProperty {
  type: "boolean";
  title?: string | null;
  description?: string | null;
  default?: boolean | null;
}

export type ElicitationMultiSelectItems =
  | {
      type: "string";
      enum: string[];
    }
  | {
      type?: undefined;
      anyOf: ElicitationEnumOption[];
    }
  | {
      type: string;
      [key: string]: unknown;
    };

export interface ElicitationArrayProperty {
  type: "array";
  title?: string | null;
  description?: string | null;
  minItems?: number | null;
  maxItems?: number | null;
  items: ElicitationMultiSelectItems;
  default?: string[] | null;
}

export interface ElicitationOtherProperty {
  type: string;
  title?: string | null;
  description?: string | null;
  [key: string]: unknown;
}

export type ElicitationPropertySchema =
  | ElicitationStringProperty
  | ElicitationNumberProperty
  | ElicitationBooleanProperty
  | ElicitationArrayProperty
  | ElicitationOtherProperty;

export interface ElicitationSchema {
  type?: "object" | string;
  title?: string | null;
  description?: string | null;
  properties?: Record<string, ElicitationPropertySchema>;
  required?: string[] | null;
}

export type ElicitationContentValue = string | number | boolean | string[];

export interface ElicitationRequestPayload {
  request_id: string;
  mode: "form" | "url" | string;
  message: string;
  sessionId?: string;
  toolCallId?: string | null;
  requestId?: string | number;
  requestedSchema?: ElicitationSchema;
  elicitationId?: string;
  url?: string;
  is_read_only_subagent: boolean;
  approvals_version?: number;
  [key: string]: unknown;
}

export interface PendingApprovalsSnapshot {
  version: number;
  permissions: Record<string, PermissionRequestPayload[]>;
  elicitations: Record<string, ElicitationRequestPayload[]>;
  reason?: string | null;
}

export type ElicitationDecisionPayload =
  | {
      action: "accept";
      content?: Record<string, ElicitationContentValue>;
    }
  | {
      action: "decline";
    }
  | {
      action: "cancel";
    };

export interface PendingElicitationItem {
  tabId: string;
  session: SessionSnapshot | undefined;
  parentSession: SessionSnapshot | undefined;
  request: ElicitationRequestPayload;
}

export interface ActiveUrlElicitation {
  elicitationId: string;
  url: string;
  message: string;
  acceptedAt: number;
}

export type TimelineItem =
  | {
      id: string;
      kind: "user";
      text: string;
      timestamp: number;
      messageId?: string;
      local?: boolean;
    }
  | {
      id: string;
      kind: "assistant";
      text: string;
      timestamp: number;
      messageId?: string;
    }
  | {
      id: string;
      kind: "thought";
      text: string;
      timestamp: number;
      updatedAt?: number;
      endedAt?: number;
      messageId?: string;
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
      summary?: SubAgentSummary;
      timestamp: number;
    };

export interface DebugLogEntry {
  id: string;
  category: "acp" | "stderr";
  timestamp: number;
  summary: string;
  raw: unknown;
}

export type ChangeSource = "git_snapshot" | "acp_tool_call";

export type FileChangeStatus =
  | "added"
  | "modified"
  | "deleted"
  | "renamed"
  | "untracked"
  | "conflicted";

export type TurnChangeStatus = "running" | "completed" | "cancelled" | "error";

export interface TurnFileChangeSummary {
  path: string;
  old_path?: string | null;
  status: FileChangeStatus;
  additions: number;
  deletions: number;
  is_binary?: boolean;
  truncated?: boolean;
  has_snapshot?: boolean;
  source: ChangeSource;
}

export interface TurnChangeRecord {
  turn_id: string;
  turn_index: number;
  prompt_preview: string;
  user_message_id?: string | null;
  status: TurnChangeStatus;
  source: ChangeSource;
  started_at: number;
  ended_at?: number | null;
  files: TurnFileChangeSummary[];
  total_additions: number;
  total_deletions: number;
}

export interface SessionTurnChangesSummary {
  tab_id: string;
  is_git_repo: boolean;
  tracking_mode: ChangeSource;
  turns: TurnChangeRecord[];
  cumulative_files: TurnFileChangeSummary[];
  cumulative_additions: number;
  cumulative_deletions: number;
  updated_at: number;
}

export interface TurnFileDiffResponse {
  turn_id: string;
  path: string;
  old_path?: string | null;
  status: FileChangeStatus;
  additions: number;
  deletions: number;
  is_binary?: boolean;
  truncated?: boolean;
  language?: string | null;
  unified_diff: string;
  snapshot_text?: string | null;
  snapshot_truncated?: boolean;
  source: ChangeSource;
}

export type GitDiffScope = "staged" | "unstaged" | "untracked" | "conflicted";

export interface GitStatusFile {
  path: string;
  old_path?: string | null;
  status: FileChangeStatus;
  scope: GitDiffScope;
  index_status: string;
  worktree_status: string;
}

export interface GitStatusResponse {
  is_git_repo: boolean;
  repo_root?: string | null;
  branch?: string | null;
  detached?: boolean;
  head_oid?: string | null;
  head_short_oid?: string | null;
  head_subject?: string | null;
  upstream?: string | null;
  ahead: number;
  behind: number;
  staged: GitStatusFile[];
  unstaged: GitStatusFile[];
  untracked: GitStatusFile[];
  conflicted: GitStatusFile[];
  total_dirty: number;
  checked_at: number;
}

export interface GitDiffDetailResponse {
  path: string;
  old_path?: string | null;
  status: FileChangeStatus;
  additions: number;
  deletions: number;
  is_binary?: boolean;
  truncated?: boolean;
  language?: string | null;
  unified_diff: string;
  full_text?: string | null;
  full_text_truncated?: boolean;
}

export interface GitCommitSummary {
  oid: string;
  short_oid: string;
  subject: string;
  author_name: string;
  author_email: string;
  timestamp: number;
  relative_time: string;
  files_changed: number;
  insertions: number;
  deletions: number;
}

export interface GitLogResponse {
  is_git_repo: boolean;
  commits: GitCommitSummary[];
}

export interface GitCommitFileSummary {
  path: string;
  old_path?: string | null;
  status: FileChangeStatus;
  additions: number;
  deletions: number;
  is_binary?: boolean;
}

export interface GitCommitDetailResponse {
  commit: GitCommitSummary;
  body: string;
  files: GitCommitFileSummary[];
  total_additions: number;
  total_deletions: number;
}
