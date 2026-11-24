use serde::{Deserialize, Serialize};
use serde_json::Value;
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
    Error,
    Closed,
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
    pub depth: u8,
    pub call_stack: Vec<String>,
    pub collaboration_enabled: bool,
    pub sub_agent_mode: Option<String>,
    pub status: TabStatus,
    pub error_message: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub is_external: bool,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredRunningAgent {
    pub pid: u32,
    pub agent_id: String,
    pub agent_name: String,
    pub command: String,
    pub cwd: PathBuf,
    pub elapsed: String,
    pub acp_session_id: Option<String>,
    pub title: Option<String>,
    pub listening_ports: Vec<u16>,
    pub has_live_transcript: bool,
    pub attached_tab_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachDiscoveredAgentRequest {
    pub pid: u32,
    pub agent_id: String,
    pub cwd: PathBuf,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WsEventType {
    SessionUpdate,
    SessionCreated,
    SessionStatus,
    PermissionRequested,
    PermissionResolved,
    AgentStderr,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendPromptRequest {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum PermissionDecisionRequest {
    Selected { option_id: String },
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectCheckResponse {
    pub cwd: PathBuf,
    pub exists: bool,
    pub is_dir: bool,
    pub collaboration_enabled: bool,
    pub allowed_sub_agents: Option<Vec<String>>,
    pub max_depth: u8,
    pub max_fan_out: usize,
    pub sub_agent_mode: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalAgentSummary {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalDelegateRequest {
    pub agent_id: String,
    pub prompt: String,
    #[serde(default)]
    pub sub_session_id: Option<String>,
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
    },
    Error {
        message: String,
    },
}
