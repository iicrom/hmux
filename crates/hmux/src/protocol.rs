use crate::config::{
    AgentQuotaConfig, CollaborationConfig, SubAgentModeMapping, SubAgentModelConfig,
};
use agent_client_protocol::v1::schema::{
    AvailableCommand, ElicitationContentValue, SessionConfigOption, SessionConfigOptionValue,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TabStatus {
    Starting,
    Idle,
    Running,
    WaitingPermission,
    WaitingElicitation,
    Error,
    Closed,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionOrigin {
    #[default]
    New,
    Loaded,
    Resumed,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionRestoreMode {
    /// Prefer `session/load` (with history replay), falling back to `session/resume` if needed.
    #[default]
    Auto,
    /// Require `session/load` (with history replay).
    Load,
    /// Require `session/resume` (without history replay).
    Resume,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSessionCapabilities {
    pub load_session: bool,
    pub list_sessions: bool,
    pub resume_session: bool,
    pub delete_session: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionCost {
    pub amount: f64,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct TokenUsageBreakdown {
    pub total_tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_read_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_write_tokens: Option<u64>,
}

impl TokenUsageBreakdown {
    pub fn is_empty(&self) -> bool {
        self.total_tokens == 0
            && self.input_tokens == 0
            && self.output_tokens == 0
            && self.thought_tokens.unwrap_or(0) == 0
            && self.cached_read_tokens.unwrap_or(0) == 0
            && self.cached_write_tokens.unwrap_or(0) == 0
    }

    pub fn normalized(mut self) -> Self {
        if self.total_tokens == 0 {
            let base = self
                .input_tokens
                .saturating_add(self.output_tokens)
                .saturating_add(self.thought_tokens.unwrap_or(0));
            if base > 0 {
                self.total_tokens = base;
            } else {
                self.total_tokens = self
                    .cached_read_tokens
                    .unwrap_or(0)
                    .saturating_add(self.cached_write_tokens.unwrap_or(0));
            }
        }
        self
    }

    pub fn accumulate(&mut self, other: &Self) {
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        if let Some(v) = other.thought_tokens {
            self.thought_tokens = Some(self.thought_tokens.unwrap_or(0).saturating_add(v));
        }
        if let Some(v) = other.cached_read_tokens {
            self.cached_read_tokens = Some(self.cached_read_tokens.unwrap_or(0).saturating_add(v));
        }
        if let Some(v) = other.cached_write_tokens {
            self.cached_write_tokens =
                Some(self.cached_write_tokens.unwrap_or(0).saturating_add(v));
        }
    }

    fn parse_object(obj: &serde_json::Map<String, Value>) -> Option<Self> {
        let get_u64 = |keys: &[&str]| -> Option<u64> {
            keys.iter()
                .find_map(|k| obj.get(*k).and_then(Value::as_u64))
        };
        let total_tokens = get_u64(&["totalTokens", "total_tokens"]).unwrap_or(0);
        let input_tokens =
            get_u64(&["inputTokens", "input_tokens", "promptTokens", "prompt_tokens"])
                .unwrap_or(0);
        let output_tokens = get_u64(&[
            "outputTokens",
            "output_tokens",
            "completionTokens",
            "completion_tokens",
        ])
        .unwrap_or(0);
        let thought_tokens = get_u64(&[
            "thoughtTokens",
            "thought_tokens",
            "reasoningTokens",
            "reasoning_tokens",
        ]);
        let cached_read_tokens = get_u64(&[
            "cachedReadTokens",
            "cached_read_tokens",
            "cacheReadInputTokens",
            "cache_read_input_tokens",
            "cacheReadTokens",
            "cache_read_tokens",
        ]);
        let cached_write_tokens = get_u64(&[
            "cachedWriteTokens",
            "cached_write_tokens",
            "cacheCreationInputTokens",
            "cache_creation_input_tokens",
            "cacheWriteTokens",
            "cache_write_tokens",
        ]);

        let breakdown = Self {
            total_tokens,
            input_tokens,
            output_tokens,
            thought_tokens,
            cached_read_tokens,
            cached_write_tokens,
        }
        .normalized();

        if breakdown.is_empty() {
            None
        } else {
            Some(breakdown)
        }
    }

    /// Extract a non-empty `TokenUsageBreakdown` from an arbitrary ACP JSON payload
    /// (`usage_update`, `PromptResponse._meta`, or nested `usage` / `tokenUsage` objects).
    pub fn from_json_value(val: &Value) -> Option<Self> {
        let obj = val.as_object()?;
        if let Some(parsed) = Self::parse_object(obj) {
            return Some(parsed);
        }
        for key in ["usage", "tokenUsage", "token_usage"] {
            if let Some(sub) = obj.get(key).and_then(Value::as_object)
                && let Some(parsed) = Self::parse_object(sub)
            {
                return Some(parsed);
            }
        }
        if let Some(meta) = obj.get("_meta").and_then(Value::as_object) {
            if let Some(parsed) = Self::parse_object(meta) {
                return Some(parsed);
            }
            for key in ["usage", "tokenUsage", "token_usage"] {
                if let Some(sub) = meta.get(key).and_then(Value::as_object)
                    && let Some(parsed) = Self::parse_object(sub)
                {
                    return Some(parsed);
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionModeInfo {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionModesSnapshot {
    pub current_mode_id: String,
    pub available_modes: Vec<SessionModeInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetSessionModePayload {
    pub mode_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub tab_id: String,
    pub parent_tab_id: Option<String>,
    pub child_tab_ids: Vec<String>,
    pub agent_id: String,
    pub agent_name: String,
    pub cwd: PathBuf,
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub origin: SessionOrigin,
    #[serde(default)]
    pub session_capabilities: AgentSessionCapabilities,
    pub depth: u8,
    #[serde(default)]
    pub max_depth: u8,
    pub call_stack: Vec<String>,
    pub collaboration_enabled: bool,
    #[serde(default)]
    pub mcp_injected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collaboration: Option<CollaborationConfig>,
    pub sub_agent_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_session_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_modes: Option<SessionModesSnapshot>,
    pub status: TabStatus,
    pub error_message: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub context_used: Option<u64>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub session_cost: Option<SessionCost>,
    #[serde(default)]
    pub token_usage: Option<TokenUsageBreakdown>,
    #[serde(default)]
    pub config_options: Vec<SessionConfigOption>,
    #[serde(default)]
    pub available_commands: Vec<AvailableCommand>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WsEventType {
    SessionUpdate,
    SessionCreated,
    SessionStatus,
    SubAgentUpdated,
    PermissionRequested,
    PermissionResolved,
    ElicitationRequested,
    ElicitationResolved,
    ElicitationCompleted,
    ApprovalsSynced,
    AgentStderr,
    AgentQuotaUpdated,
    TurnChangesUpdated,
    SessionClosed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsEnvelope {
    #[serde(rename = "type")]
    pub event_type: WsEventType,
    pub tab_id: String,
    pub parent_tab_id: Option<String>,
    pub timestamp: u64,
    pub payload: Value,
}

impl WsEnvelope {
    pub fn new(
        event_type: WsEventType,
        tab_id: impl Into<String>,
        parent_tab_id: Option<String>,
        payload: Value,
    ) -> Self {
        Self {
            event_type,
            tab_id: tab_id.into(),
            parent_tab_id,
            timestamp: now_millis(),
            payload,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSessionRequest {
    pub agent_id: String,
    pub cwd: PathBuf,
    #[serde(default)]
    pub collaboration_override: Option<CollaborationConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadHistoricalSessionRequest {
    pub agent_id: String,
    pub session_id: String,
    pub cwd: PathBuf,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub mode: SessionRestoreMode,
    #[serde(default)]
    pub collaboration_override: Option<CollaborationConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalSessionItem {
    pub session_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub cwd: PathBuf,
    pub title: Option<String>,
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_directories: Vec<PathBuf>,
    pub active_tab_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListHistoricalSessionsResponse {
    pub agent_id: String,
    pub agent_name: String,
    pub capabilities: AgentSessionCapabilities,
    pub sessions: Vec<HistoricalSessionItem>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendPromptRequest {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConfigOptionInputValue {
    Bool(bool),
    Str(String),
}

impl From<ConfigOptionInputValue> for SessionConfigOptionValue {
    fn from(val: ConfigOptionInputValue) -> Self {
        match val {
            ConfigOptionInputValue::Bool(b) => SessionConfigOptionValue::boolean(b),
            ConfigOptionInputValue::Str(s) => SessionConfigOptionValue::value_id(s),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetConfigOptionRequest {
    pub config_id: String,
    pub value: ConfigOptionInputValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum PermissionDecisionRequest {
    Selected { option_id: String },
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ElicitationDecisionRequest {
    Accept {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<BTreeMap<String, ElicitationContentValue>>,
    },
    Decline,
    Cancel,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PendingApprovalsSnapshot {
    pub version: u64,
    #[serde(default)]
    pub permissions: BTreeMap<String, Vec<Value>>,
    #[serde(default)]
    pub elicitations: BTreeMap<String, Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectCheckResponse {
    pub cwd: PathBuf,
    pub exists: bool,
    pub is_dir: bool,
    #[serde(default)]
    pub has_hub_file: bool,
    pub collaboration_enabled: bool,
    pub allowed_sub_agents: Option<Vec<String>>,
    pub max_depth: u8,
    pub max_fan_out: usize,
    #[serde(default)]
    pub max_idle_sub_sessions: usize,
    pub sub_agent_mode: String,
    #[serde(default)]
    pub agent_session_modes: HashMap<String, SubAgentModeMapping>,
    #[serde(default)]
    pub agent_models: HashMap<String, SubAgentModelConfig>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveProjectCollaborationRequest {
    pub cwd: PathBuf,
    pub collaboration: CollaborationConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateSessionCollaborationRequest {
    pub collaboration: CollaborationConfig,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QuotaStatus {
    Ok,
    Warning,
    Exhausted,
    Unconfigured,
    AuthRequired,
    Error,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QuotaErrorKind {
    CommandNotFound,
    Timeout,
    CommandFailed,
    InvalidOutput,
    AuthRequired,
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QuotaDisplayMode {
    #[default]
    Remaining,
    Used,
}

impl QuotaDisplayMode {
    pub fn is_remaining(&self) -> bool {
        matches!(self, Self::Remaining)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QuotaBucket {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at_ms: Option<u64>,
    #[serde(default)]
    pub primary: bool,
    #[serde(default, skip_serializing_if = "QuotaDisplayMode::is_remaining")]
    pub display_mode: QuotaDisplayMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentQuotaSnapshot {
    pub agent_id: String,
    pub agent_name: String,
    pub configured: bool,
    pub status: QuotaStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub buckets: Vec<QuotaBucket>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<u64>,
    #[serde(default)]
    pub cached: bool,
    #[serde(default)]
    pub stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<QuotaErrorKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentQuotasListResponse {
    pub items: Vec<AgentQuotaSnapshot>,
    pub checked_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestAgentQuotaRequest {
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub agent_name: Option<String>,
    #[serde(default)]
    pub agent_command: Option<String>,
    #[serde(default)]
    pub agent_env: Option<HashMap<String, String>>,
    pub quota: AgentQuotaConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InternalAgentQuotaBrief {
    pub status: QuotaStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buckets: Vec<QuotaBucket>,
    #[serde(default)]
    pub stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl From<&AgentQuotaSnapshot> for InternalAgentQuotaBrief {
    fn from(s: &AgentQuotaSnapshot) -> Self {
        Self {
            status: s.status,
            plan: s.plan.clone(),
            summary: s.summary.clone(),
            buckets: s.buckets.clone(),
            stale: s.stale,
            fetched_at: s.fetched_at,
            error: s.error.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalAgentSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub max_mode: String,
    #[serde(default)]
    pub configured_session_modes: SubAgentModeMapping,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_models: Option<Vec<String>>,
    #[serde(default)]
    pub quota_configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota: Option<InternalAgentQuotaBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalDelegateRequest {
    pub agent_id: String,
    pub prompt: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub sub_session_id: Option<String>,
    #[serde(default)]
    pub auto_close: bool,
    #[serde(default)]
    pub client_request_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalCancelDelegateRequest {
    pub client_request_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InternalWaitSubAgentsRequest {
    #[serde(default)]
    pub sub_session_ids: Vec<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubAgentPendingPermission {
    pub request_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_preview: Option<String>,
    pub requested_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubAgentSummary {
    pub sub_session_id: String,
    pub parent_tab_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub title: String,
    pub prompt_preview: String,
    pub sub_agent_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_session_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_model: Option<String>,
    pub depth: u8,
    pub status: TabStatus,
    pub process_alive: bool,
    pub can_follow_up: bool,
    pub turn_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_activity: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cancel_requested: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_permissions: Vec<SubAgentPendingPermission>,
    #[serde(default)]
    pub final_response: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_usage: Option<TokenUsageBreakdown>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_cost: Option<SessionCost>,
    pub started_at: u64,
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
}

/// Compact sub-agent summary returned by `list_sub_sessions` and `close_sub_agent` to avoid
/// bloating LLM context with full `final_response` bodies. Call `get_sub_agent` for full output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubAgentCompactSummary {
    pub sub_session_id: String,
    pub parent_tab_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub title: String,
    pub prompt_preview: String,
    pub sub_agent_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_session_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_model: Option<String>,
    pub depth: u8,
    pub status: TabStatus,
    pub process_alive: bool,
    pub can_follow_up: bool,
    pub turn_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_activity: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cancel_requested: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_permissions: Vec<SubAgentPendingPermission>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub response_preview: String,
    pub response_length: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub response_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_usage: Option<TokenUsageBreakdown>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_cost: Option<SessionCost>,
    pub started_at: u64,
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InternalDelegateStreamItem {
    Heartbeat {
        message: String,
    },
    Result {
        sub_session_id: String,
        final_response: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        applied_session_mode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        applied_model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token_usage: Option<TokenUsageBreakdown>,
    },
    WaitCompleted {
        timed_out: bool,
        settled: Vec<SubAgentSummary>,
        waiting_approval: Vec<SubAgentSummary>,
        running: Vec<SubAgentSummary>,
    },
    Error {
        message: String,
    },
}

fn deserialize_double_option<'de, T, D>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentUpsertRequest {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub allow_as_sub_agent: Option<bool>,
    #[serde(default)]
    pub sub_agent_modes: Option<SubAgentModeMapping>,
    #[serde(default)]
    pub sub_agent_models: Option<SubAgentModelConfig>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub quota: Option<Option<AgentQuotaConfig>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProbeAgentModesRequest {
    #[serde(default)]
    pub cwd: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeAgentModesResponse {
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_modes: Option<SessionModesSnapshot>,
    #[serde(default)]
    pub config_options: Vec<SessionConfigOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsBrowseEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_git_repo: bool,
    pub has_hub_config: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsRootShortcut {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsBreadcrumb {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsBrowseResponse {
    pub current_path: PathBuf,
    pub parent_path: Option<PathBuf>,
    pub breadcrumbs: Vec<FsBreadcrumb>,
    pub entries: Vec<FsBrowseEntry>,
    pub roots: Vec<FsRootShortcut>,
    pub is_git_repo: bool,
    pub has_hub_config: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsMkdirRequest {
    pub parent_path: PathBuf,
    pub name: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FsPreviewKind {
    Text,
    Markdown,
    Image,
    Svg,
    Pdf,
    Audio,
    Video,
    Binary,
    Directory,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsPreviewDirEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsPreviewResponse {
    pub kind: FsPreviewKind,
    pub path: PathBuf,
    pub name: String,
    pub parent_path: Option<PathBuf>,
    pub mime_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<u64>,
    pub is_binary: bool,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<FsPreviewDirEntry>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfoResponse {
    pub service: String,
    pub version: String,
    pub pid: u32,
    pub bind_addr: String,
    #[serde(default)]
    pub lan_urls: Vec<String>,
    #[serde(default)]
    pub auth_required: bool,
    pub started_at: u64,
    pub active_sessions: usize,
    pub root_sessions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStatusResponse {
    pub service: String,
    pub auth_required: bool,
    pub authenticated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthLoginRequest {
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerRuntimeInfo {
    pub pid: u32,
    pub bind_addr: String,
    pub http_base_url: String,
    pub ws_url: String,
    #[serde(default)]
    pub lan_urls: Vec<String>,
    #[serde(default)]
    pub auth_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_token: Option<String>,
    pub control_token: String,
    pub config_path: PathBuf,
    pub started_at: u64,
    pub version: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChangeSource {
    GitSnapshot,
    AcpToolCall,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TurnChangeStatus {
    Running,
    Completed,
    Cancelled,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TurnFileChangeSummary {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub additions: usize,
    pub deletions: usize,
    #[serde(default)]
    pub is_binary: bool,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub has_snapshot: bool,
    pub source: ChangeSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TurnChangeRecord {
    pub turn_id: String,
    pub turn_index: u32,
    pub prompt_preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_id: Option<String>,
    pub status: TurnChangeStatus,
    pub source: ChangeSource,
    pub started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
    #[serde(default)]
    pub files: Vec<TurnFileChangeSummary>,
    pub total_additions: usize,
    pub total_deletions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionTurnChangesSummary {
    pub tab_id: String,
    pub is_git_repo: bool,
    pub tracking_mode: ChangeSource,
    #[serde(default)]
    pub turns: Vec<TurnChangeRecord>,
    #[serde(default)]
    pub cumulative_files: Vec<TurnFileChangeSummary>,
    pub cumulative_additions: usize,
    pub cumulative_deletions: usize,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnFileDiffResponse {
    pub turn_id: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub additions: usize,
    pub deletions: usize,
    #[serde(default)]
    pub is_binary: bool,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub unified_diff: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_text: Option<String>,
    #[serde(default)]
    pub snapshot_truncated: bool,
    pub source: ChangeSource,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GitDiffScope {
    Staged,
    Unstaged,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitStatusFile {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub scope: GitDiffScope,
    #[serde(default)]
    pub index_status: String,
    #[serde(default)]
    pub worktree_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitStatusResponse {
    pub is_git_repo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default)]
    pub detached: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_oid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_short_oid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    #[serde(default)]
    pub ahead: u32,
    #[serde(default)]
    pub behind: u32,
    #[serde(default)]
    pub staged: Vec<GitStatusFile>,
    #[serde(default)]
    pub unstaged: Vec<GitStatusFile>,
    #[serde(default)]
    pub untracked: Vec<GitStatusFile>,
    #[serde(default)]
    pub conflicted: Vec<GitStatusFile>,
    pub total_dirty: usize,
    pub checked_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitDiffDetailResponse {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub additions: usize,
    pub deletions: usize,
    #[serde(default)]
    pub is_binary: bool,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub unified_diff: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_text: Option<String>,
    #[serde(default)]
    pub full_text_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitCommitSummary {
    pub oid: String,
    pub short_oid: String,
    pub subject: String,
    pub author_name: String,
    pub author_email: String,
    pub timestamp: i64,
    pub relative_time: String,
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitLogResponse {
    pub is_git_repo: bool,
    #[serde(default)]
    pub commits: Vec<GitCommitSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitCommitFileSummary {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub additions: usize,
    pub deletions: usize,
    #[serde(default)]
    pub is_binary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitCommitDetailResponse {
    pub commit: GitCommitSummary,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub files: Vec<GitCommitFileSummary>,
    pub total_additions: usize,
    pub total_deletions: usize,
}
