use crate::acp::client::{
    AgentCommand, SessionCallbacks, SessionInitInfo, SessionLaunchParams, SessionStartMode,
    TurnEvent, TurnObserver, delete_acp_agent_session, probe_acp_agent_modes,
    query_acp_agent_sessions, start_acp_session,
};
use crate::acp::process::{AgentProcessSpec, terminate_process_tree};
use crate::config::{
    AgentDefinition, CollaborationConfig, HubConfig, SubAgentModelConfig, default_hmux_dir,
    is_antigravity_agent, is_mode_within_ceiling, load_project_collaboration,
    normalize_sub_agent_mode, runtime_dir_for_config, save_global_config,
};
use crate::discovery::discover_system_proxy_env;
use crate::git_ops;
use crate::protocol::{
    AgentQuotaSnapshot, AgentQuotasListResponse, AgentSessionCapabilities,
    ElicitationDecisionRequest, GitCommitDetailResponse, GitDiffDetailResponse, GitDiffScope,
    GitLogResponse, GitStatusResponse, HistoricalSessionItem, InternalAgentQuotaBrief,
    InternalAgentSummary, InternalDelegateRequest, InternalDelegateStreamItem,
    InternalWaitSubAgentsRequest, ListHistoricalSessionsResponse, LoadHistoricalSessionRequest,
    PendingApprovalsSnapshot, PermissionDecisionRequest, ProbeAgentModesResponse, SessionCost,
    SessionModesSnapshot, SessionOrigin, SessionSnapshot, SessionTurnChangesSummary,
    SubAgentCompactSummary, SubAgentPendingPermission, SubAgentSummary, TabStatus,
    TestAgentQuotaRequest, TokenUsageBreakdown, TurnChangeStatus, TurnFileDiffResponse,
    WsEnvelope, WsEventType, now_millis,
};
use crate::quota::{QuotaManager, QuotaQueryContext};
use crate::turn_changes::TurnChangesManager;
use agent_client_protocol::v1::schema::{
    AvailableCommand, CompleteElicitationNotification, CreateElicitationRequest,
    CreateElicitationResponse, ElicitationAcceptAction, ElicitationAction, PermissionOptionId,
    RequestPermissionOutcome, RequestPermissionRequest, SelectedPermissionOutcome,
    SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory, SessionConfigOptionValue,
    SessionConfigSelectOptions,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::process::Child;
use tokio::sync::{Mutex, Notify, RwLock, broadcast, mpsc, oneshot};

const MAX_EVENT_HISTORY_PER_TAB: usize = 10_000;

fn paths_equivalent(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

struct PendingPermission {
    tab_id: String,
    seq: u64,
    payload: Value,
    tx: oneshot::Sender<RequestPermissionOutcome>,
}

struct PendingElicitation {
    tab_id: String,
    seq: u64,
    payload: Value,
    tx: oneshot::Sender<CreateElicitationResponse>,
}

fn is_model_config_option(opt: &SessionConfigOption) -> bool {
    opt.category == Some(SessionConfigOptionCategory::Model)
        || opt.id.to_string().eq_ignore_ascii_case("model")
}

fn find_model_config_option(options: &[SessionConfigOption]) -> Option<(String, String, Vec<String>)> {
    let opt = options.iter().find(|o| is_model_config_option(o))?;
    let SessionConfigKind::Select(sel) = &opt.kind else {
        return None;
    };
    let mut vals = Vec::new();
    match &sel.options {
        SessionConfigSelectOptions::Ungrouped(items) => {
            vals.extend(items.iter().map(|i| i.value.to_string()));
        }
        SessionConfigSelectOptions::Grouped(groups) => {
            for g in groups {
                vals.extend(g.options.iter().map(|i| i.value.to_string()));
            }
        }
        _ => {}
    }
    Some((opt.id.to_string(), sel.current_value.to_string(), vals))
}

fn current_model_from_options(options: &[SessionConfigOption]) -> Option<String> {
    find_model_config_option(options)
        .map(|(_, cur, _)| cur)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn filter_config_options_for_allowed_models(
    options: &[SessionConfigOption],
    allowed_models: Option<&[String]>,
) -> Vec<SessionConfigOption> {
    let Some(wl) = allowed_models else {
        return options.to_vec();
    };
    options
        .iter()
        .map(|opt| {
            let mut cloned = opt.clone();
            if is_model_config_option(&cloned)
                && let SessionConfigKind::Select(sel) = &mut cloned.kind
            {
                match &mut sel.options {
                    SessionConfigSelectOptions::Ungrouped(items) => {
                        items.retain(|item| {
                            let val = item.value.to_string();
                            wl.iter().any(|allowed| allowed.eq_ignore_ascii_case(&val))
                        });
                    }
                    SessionConfigSelectOptions::Grouped(groups) => {
                        for g in groups.iter_mut() {
                            g.options.retain(|item| {
                                let val = item.value.to_string();
                                wl.iter().any(|allowed| allowed.eq_ignore_ascii_case(&val))
                            });
                        }
                        groups.retain(|g| !g.options.is_empty());
                    }
                    _ => {}
                }
            }
            cloned
        })
        .collect()
}

struct SessionNode {
    tab_id: String,
    parent_tab_id: Option<String>,
    child_tab_ids: Vec<String>,
    agent_id: String,
    agent_name: String,
    cwd: PathBuf,
    acp_session_id: Option<String>,
    title: Option<String>,
    updated_at: Option<String>,
    origin: SessionOrigin,
    session_capabilities: AgentSessionCapabilities,
    depth: u8,
    call_stack: Vec<String>,
    session_token: String,
    collaboration: CollaborationConfig,
    mcp_injected: bool,
    sub_agent_mode: Option<String>,
    applied_session_mode: Option<String>,
    sub_agent_model_policy: Option<SubAgentModelConfig>,
    applied_model: Option<String>,
    session_modes: Option<SessionModesSnapshot>,
    status: TabStatus,
    pre_wait_status: Option<TabStatus>,
    error_message: Option<String>,
    pid: Option<u32>,
    context_used: Option<u64>,
    context_window: Option<u64>,
    session_cost: Option<SessionCost>,
    token_usage: Option<TokenUsageBreakdown>,
    prompt_token_usage: Option<TokenUsageBreakdown>,
    update_token_usage: Option<TokenUsageBreakdown>,
    config_options: Vec<SessionConfigOption>,
    available_commands: Vec<AvailableCommand>,
    last_active_ms: u64,
    child: Option<Arc<Mutex<Child>>>,
    cmd_tx: Option<mpsc::Sender<AgentCommand>>,
    close_notify: Option<Arc<Notify>>,
}

impl SessionNode {
    fn effective_token_usage(&self) -> Option<TokenUsageBreakdown> {
        if let Some(u) = &self.prompt_token_usage
            && !u.is_empty()
        {
            return Some(u.clone());
        }
        if let Some(u) = &self.update_token_usage
            && !u.is_empty()
        {
            return Some(u.clone());
        }
        if let Some(u) = &self.token_usage
            && !u.is_empty()
        {
            return Some(u.clone());
        }
        None
    }

    fn visible_config_options(&self) -> Vec<SessionConfigOption> {
        if self.depth > 0 {
            let allowed = self
                .sub_agent_model_policy
                .as_ref()
                .and_then(|p| p.allowed_models.as_deref());
            filter_config_options_for_allowed_models(&self.config_options, allowed)
        } else {
            self.config_options.clone()
        }
    }

    fn snapshot(&self) -> SessionSnapshot {
        SessionSnapshot {
            tab_id: self.tab_id.clone(),
            parent_tab_id: self.parent_tab_id.clone(),
            child_tab_ids: self.child_tab_ids.clone(),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            cwd: self.cwd.clone(),
            acp_session_id: self.acp_session_id.clone(),
            title: self.title.clone(),
            updated_at: self.updated_at.clone(),
            origin: self.origin,
            session_capabilities: self.session_capabilities.clone(),
            depth: self.depth,
            max_depth: self.collaboration.max_depth,
            call_stack: self.call_stack.clone(),
            collaboration_enabled: self.collaboration.enabled,
            mcp_injected: self.mcp_injected,
            collaboration: Some(self.collaboration.clone()),
            sub_agent_mode: self.sub_agent_mode.clone(),
            applied_session_mode: self.applied_session_mode.clone(),
            applied_model: self.applied_model.clone(),
            session_modes: self.session_modes.clone(),
            status: self.status,
            error_message: self.error_message.clone(),
            pid: self.pid,
            context_used: self.context_used,
            context_window: self.context_window,
            session_cost: self.session_cost.clone(),
            token_usage: self.effective_token_usage(),
            config_options: self.visible_config_options(),
            available_commands: self.available_commands.clone(),
        }
    }
}

const SUB_AGENT_RESPONSE_PREVIEW_MAX_CHARS: usize = 260;

fn truncate_response_preview(response: &str, max_chars: usize) -> (String, usize, bool) {
    let total_chars = response.chars().count();
    if total_chars <= max_chars {
        (response.to_string(), total_chars, false)
    } else {
        let mut preview: String = response.chars().take(max_chars).collect();
        preview.push_str("...");
        (preview, total_chars, true)
    }
}

fn extract_command_preview(raw_input: Option<&Value>) -> Option<String> {
    let val = raw_input?;
    let candidate = match val {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Object(map) => {
            let mut found = None;
            for key in ["command", "cmd", "script", "path", "file_path", "filePath"] {
                if let Some(v) = map.get(key) {
                    if let Some(s) = v.as_str() {
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            found = Some(trimmed.to_string());
                            break;
                        }
                    } else if let Some(arr) = v.as_array() {
                        let joined = arr
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" ");
                        let trimmed = joined.trim();
                        if !trimmed.is_empty() {
                            found = Some(trimmed.to_string());
                            break;
                        }
                    }
                }
            }
            found.or_else(|| {
                if map.is_empty() {
                    None
                } else {
                    serde_json::to_string(val).ok()
                }
            })
        }
        _ => None,
    }?;
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return None;
    }
    let count = trimmed.chars().count();
    if count <= 200 {
        Some(trimmed.to_string())
    } else {
        let mut s: String = trimmed.chars().take(200).collect();
        s.push_str("...");
        Some(s)
    }
}

fn extract_pending_permission_summary(
    request_id: &str,
    req_json: &Value,
    requested_at: u64,
) -> SubAgentPendingPermission {
    let tool_call = req_json
        .get("toolCall")
        .or_else(|| req_json.get("tool_call"));
    let title = tool_call
        .and_then(|tc| tc.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Tool operation")
        .to_string();
    let tool_call_id = tool_call
        .and_then(|tc| tc.get("toolCallId").or_else(|| tc.get("tool_call_id")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let kind = tool_call
        .and_then(|tc| tc.get("kind"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let command_preview = extract_command_preview(
        tool_call.and_then(|tc| tc.get("rawInput").or_else(|| tc.get("raw_input"))),
    );
    SubAgentPendingPermission {
        request_id: request_id.to_string(),
        title,
        tool_call_id,
        kind,
        command_preview,
        requested_at,
    }
}

#[derive(Debug, Clone)]
struct SubAgentRecord {
    sub_session_id: String,
    parent_tab_id: String,
    agent_id: String,
    agent_name: String,
    title: String,
    prompt_preview: String,
    sub_agent_mode: String,
    applied_session_mode: Option<String>,
    applied_model: Option<String>,
    depth: u8,
    status: TabStatus,
    process_alive: bool,
    turn_count: u32,
    latest_activity: Option<String>,
    cancel_requested: bool,
    pending_permissions: Vec<SubAgentPendingPermission>,
    final_response: String,
    stop_reason: Option<String>,
    error_message: Option<String>,
    accumulated_prompt_usage: Option<TokenUsageBreakdown>,
    update_token_usage: Option<TokenUsageBreakdown>,
    context_used: Option<u64>,
    context_window: Option<u64>,
    session_cost: Option<SessionCost>,
    started_at: u64,
    updated_at: u64,
    ended_at: Option<u64>,
    settled_unreported: bool,
}

impl SubAgentRecord {
    fn effective_token_usage(&self) -> Option<TokenUsageBreakdown> {
        if let Some(u) = &self.accumulated_prompt_usage
            && !u.is_empty()
        {
            return Some(u.clone());
        }
        if let Some(u) = &self.update_token_usage
            && !u.is_empty()
        {
            return Some(u.clone());
        }
        if let Some(used) = self.context_used
            && used > 0
        {
            return Some(TokenUsageBreakdown {
                total_tokens: used,
                input_tokens: 0,
                output_tokens: 0,
                thought_tokens: None,
                cached_read_tokens: None,
                cached_write_tokens: None,
            });
        }
        None
    }

    fn to_summary(&self) -> SubAgentSummary {
        SubAgentSummary {
            sub_session_id: self.sub_session_id.clone(),
            parent_tab_id: self.parent_tab_id.clone(),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            title: self.title.clone(),
            prompt_preview: self.prompt_preview.clone(),
            sub_agent_mode: self.sub_agent_mode.clone(),
            applied_session_mode: self.applied_session_mode.clone(),
            applied_model: self.applied_model.clone(),
            depth: self.depth,
            status: self.status,
            process_alive: self.process_alive,
            can_follow_up: self.process_alive && self.status == TabStatus::Idle,
            turn_count: self.turn_count,
            latest_activity: self.latest_activity.clone(),
            cancel_requested: self.cancel_requested,
            pending_permissions: self.pending_permissions.clone(),
            final_response: self.final_response.clone(),
            stop_reason: self.stop_reason.clone(),
            error_message: self.error_message.clone(),
            token_usage: self.effective_token_usage(),
            context_used: self.context_used,
            context_window: self.context_window,
            session_cost: self.session_cost.clone(),
            started_at: self.started_at,
            updated_at: self.updated_at,
            ended_at: self.ended_at,
        }
    }

    fn to_compact_summary(&self) -> SubAgentCompactSummary {
        let (response_preview, response_length, response_truncated) =
            truncate_response_preview(&self.final_response, SUB_AGENT_RESPONSE_PREVIEW_MAX_CHARS);
        SubAgentCompactSummary {
            sub_session_id: self.sub_session_id.clone(),
            parent_tab_id: self.parent_tab_id.clone(),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            title: self.title.clone(),
            prompt_preview: self.prompt_preview.clone(),
            sub_agent_mode: self.sub_agent_mode.clone(),
            applied_session_mode: self.applied_session_mode.clone(),
            applied_model: self.applied_model.clone(),
            depth: self.depth,
            status: self.status,
            process_alive: self.process_alive,
            can_follow_up: self.process_alive && self.status == TabStatus::Idle,
            turn_count: self.turn_count,
            latest_activity: self.latest_activity.clone(),
            cancel_requested: self.cancel_requested,
            pending_permissions: self.pending_permissions.clone(),
            response_preview,
            response_length,
            response_truncated,
            stop_reason: self.stop_reason.clone(),
            error_message: self.error_message.clone(),
            token_usage: self.effective_token_usage(),
            context_used: self.context_used,
            context_window: self.context_window,
            session_cost: self.session_cost.clone(),
            started_at: self.started_at,
            updated_at: self.updated_at,
            ended_at: self.ended_at,
        }
    }
}

fn summarize_prompt_title(prompt: &str, explicit_title: Option<&str>) -> (String, String) {
    let preview: String = prompt.trim().chars().take(180).collect();
    if let Some(t) = explicit_title.map(str::trim).filter(|s| !s.is_empty()) {
        return (t.chars().take(80).collect(), preview);
    }
    let first_line = prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Sub-agent task");
    let title: String = first_line.chars().take(64).collect();
    (title, preview)
}

pub struct SessionManager {
    config: RwLock<HubConfig>,
    config_path: RwLock<Option<PathBuf>>,
    internal_mcp_url: RwLock<String>,
    relay_executable: RwLock<Option<PathBuf>>,
    sessions: RwLock<HashMap<String, SessionNode>>,
    token_index: RwLock<HashMap<String, String>>,
    sub_agent_records: RwLock<HashMap<String, SubAgentRecord>>,
    in_flight_delegates: Mutex<HashMap<(String, String), String>>,
    sub_agent_watch_tx: tokio::sync::watch::Sender<u64>,
    pending_permissions: Mutex<HashMap<String, PendingPermission>>,
    pending_elicitations: Mutex<HashMap<String, PendingElicitation>>,
    approvals_seq: AtomicU64,
    approvals_version: AtomicU64,
    event_history: RwLock<HashMap<String, VecDeque<WsEnvelope>>>,
    ws_tx: broadcast::Sender<WsEnvelope>,
    callback_tx: mpsc::UnboundedSender<ManagerCallbackMsg>,
    quota_manager: QuotaManager,
    turn_changes: Arc<TurnChangesManager>,
}

enum ManagerCallbackMsg {
    Initialized {
        tab_id: String,
        acp_session_id: String,
        config_options: Vec<SessionConfigOption>,
        session_modes: Option<SessionModesSnapshot>,
        origin: SessionOrigin,
        capabilities: AgentSessionCapabilities,
    },
    Status {
        tab_id: String,
        status: TabStatus,
        error: Option<String>,
        stop_reason: Option<String>,
        usage: Option<TokenUsageBreakdown>,
    },
    SessionUpdate {
        tab_id: String,
        raw_json: Value,
    },
    Stderr {
        tab_id: String,
        line: String,
    },
    PermissionRequest {
        tab_id: String,
        request_id: String,
        req_json: Value,
        responder_tx: oneshot::Sender<RequestPermissionOutcome>,
    },
    ElicitationRequest {
        tab_id: String,
        request_id: String,
        req_json: Value,
        responder_tx: oneshot::Sender<CreateElicitationResponse>,
    },
    ElicitationComplete {
        tab_id: String,
        elicitation_id: String,
        raw_json: Value,
    },
    ConnectionClosed {
        tab_id: String,
        reason: Option<String>,
    },
}

impl SessionManager {
    pub fn new(config: HubConfig, internal_mcp_url: String) -> Arc<Self> {
        let (ws_tx, _) = broadcast::channel(4096);
        let (callback_tx, mut callback_rx) = mpsc::unbounded_channel::<ManagerCallbackMsg>();
        let (sub_agent_watch_tx, _) = tokio::sync::watch::channel(0u64);
        let manager = Arc::new(Self {
            config: RwLock::new(config),
            config_path: RwLock::new(None),
            internal_mcp_url: RwLock::new(internal_mcp_url),
            relay_executable: RwLock::new(None),
            sessions: RwLock::new(HashMap::new()),
            token_index: RwLock::new(HashMap::new()),
            sub_agent_records: RwLock::new(HashMap::new()),
            in_flight_delegates: Mutex::new(HashMap::new()),
            sub_agent_watch_tx,
            pending_permissions: Mutex::new(HashMap::new()),
            pending_elicitations: Mutex::new(HashMap::new()),
            approvals_seq: AtomicU64::new(0),
            approvals_version: AtomicU64::new(0),
            event_history: RwLock::new(HashMap::new()),
            ws_tx,
            callback_tx,
            quota_manager: QuotaManager::new(),
            turn_changes: Arc::new(TurnChangesManager::new(
                default_hmux_dir().unwrap_or_else(|_| PathBuf::from(".")),
            )),
        });

        let mgr_weak = Arc::downgrade(&manager);
        tokio::spawn(async move {
            while let Some(msg) = callback_rx.recv().await {
                let Some(mgr) = mgr_weak.upgrade() else {
                    break;
                };
                mgr.handle_callback_msg(msg).await;
            }
        });

        manager
    }

    fn bump_sub_agent_watch(&self) {
        self.sub_agent_watch_tx.send_modify(|v| *v = v.wrapping_add(1));
    }

    fn next_approval_seq(&self) -> u64 {
        self.approvals_seq.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn bump_approvals_version(&self) -> u64 {
        self.approvals_version.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub async fn list_pending_approvals(&self, reason: Option<&str>) -> PendingApprovalsSnapshot {
        for _ in 0..4 {
            let v_before = self.approvals_version.load(Ordering::Acquire);
            let mut perm_by_tab: BTreeMap<String, Vec<(u64, Value)>> = BTreeMap::new();
            {
                let map = self.pending_permissions.lock().await;
                for item in map.values() {
                    perm_by_tab
                        .entry(item.tab_id.clone())
                        .or_default()
                        .push((item.seq, item.payload.clone()));
                }
            }
            let mut elicit_by_tab: BTreeMap<String, Vec<(u64, Value)>> = BTreeMap::new();
            {
                let map = self.pending_elicitations.lock().await;
                for item in map.values() {
                    elicit_by_tab
                        .entry(item.tab_id.clone())
                        .or_default()
                        .push((item.seq, item.payload.clone()));
                }
            }
            let v_after = self.approvals_version.load(Ordering::Acquire);
            if v_before == v_after || v_before > v_after {
                let permissions = perm_by_tab
                    .into_iter()
                    .map(|(tab_id, mut list)| {
                        list.sort_by_key(|(seq, _)| *seq);
                        (tab_id, list.into_iter().map(|(_, p)| p).collect())
                    })
                    .collect();
                let elicitations = elicit_by_tab
                    .into_iter()
                    .map(|(tab_id, mut list)| {
                        list.sort_by_key(|(seq, _)| *seq);
                        (tab_id, list.into_iter().map(|(_, p)| p).collect())
                    })
                    .collect();
                return PendingApprovalsSnapshot {
                    version: v_before,
                    permissions,
                    elicitations,
                    reason: reason.map(str::to_string),
                };
            }
        }

        // Fallback if under extreme churn: take a conservative version bound (v_before).
        let version = self.approvals_version.load(Ordering::Acquire);
        let mut perm_by_tab: BTreeMap<String, Vec<(u64, Value)>> = BTreeMap::new();
        {
            let map = self.pending_permissions.lock().await;
            for item in map.values() {
                perm_by_tab
                    .entry(item.tab_id.clone())
                    .or_default()
                    .push((item.seq, item.payload.clone()));
            }
        }
        let mut elicit_by_tab: BTreeMap<String, Vec<(u64, Value)>> = BTreeMap::new();
        {
            let map = self.pending_elicitations.lock().await;
            for item in map.values() {
                elicit_by_tab
                    .entry(item.tab_id.clone())
                    .or_default()
                    .push((item.seq, item.payload.clone()));
            }
        }
        let permissions = perm_by_tab
            .into_iter()
            .map(|(tab_id, mut list)| {
                list.sort_by_key(|(seq, _)| *seq);
                (tab_id, list.into_iter().map(|(_, p)| p).collect())
            })
            .collect();
        let elicitations = elicit_by_tab
            .into_iter()
            .map(|(tab_id, mut list)| {
                list.sort_by_key(|(seq, _)| *seq);
                (tab_id, list.into_iter().map(|(_, p)| p).collect())
            })
            .collect();
        PendingApprovalsSnapshot {
            version,
            permissions,
            elicitations,
            reason: reason.map(str::to_string),
        }
    }

    async fn emit_sub_agent_updated(&self, sub_session_id: &str) {
        let summary_opt = {
            let mut records = self.sub_agent_records.write().await;
            let Some(rec) = records.get_mut(sub_session_id) else {
                return;
            };
            if let Some(node) = self.sessions.read().await.get(sub_session_id) {
                rec.applied_session_mode = node.applied_session_mode.clone();
                if node.applied_model.is_some() {
                    rec.applied_model = node.applied_model.clone();
                }
                if node.context_used.is_some() {
                    rec.context_used = node.context_used;
                }
                if node.context_window.is_some() {
                    rec.context_window = node.context_window;
                }
                if node.session_cost.is_some() {
                    rec.session_cost = node.session_cost.clone();
                }
                if let Some(u) = &node.update_token_usage
                    && !u.is_empty()
                {
                    rec.update_token_usage = Some(u.clone());
                }
            }
            Some(rec.to_summary())
        };
        if let Some(summary) = summary_opt {
            self.emit_event(WsEnvelope::new(
                WsEventType::SubAgentUpdated,
                summary.parent_tab_id.clone(),
                None,
                serde_json::to_value(&summary).unwrap_or(Value::Null),
            ))
            .await;
        }
        self.bump_sub_agent_watch();
    }

    async fn handle_callback_msg(&self, msg: ManagerCallbackMsg) {
        match msg {
            ManagerCallbackMsg::Initialized {
                tab_id,
                acp_session_id,
                config_options,
                session_modes,
                origin,
                capabilities,
            } => {
                let (agent_id, parent_tab_id) = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        node.acp_session_id = Some(acp_session_id.clone());
                        node.config_options = config_options;
                        if let Some(m) = current_model_from_options(&node.config_options) {
                            node.applied_model = Some(m);
                        }
                        node.session_modes = session_modes;
                        node.origin = origin;
                        node.session_capabilities = capabilities;
                        node.last_active_ms = now_millis();
                        if node.status == TabStatus::Starting {
                            node.status = TabStatus::Idle;
                        }
                        (Some(node.agent_id.clone()), node.parent_tab_id.clone())
                    } else {
                        (None, None)
                    }
                };
                if let Some(aid) = agent_id
                    && let Some(summary) = self
                        .turn_changes
                        .on_session_initialized(&tab_id, &aid, &acp_session_id)
                        .await
                {
                    self.emit_turn_changes_updated(&tab_id, parent_tab_id, &summary);
                }
            }
            ManagerCallbackMsg::Status {
                tab_id,
                status,
                error,
                stop_reason,
                usage,
            } => {
                let (
                    agent_id,
                    parent_tab_id,
                    acp_session_id,
                    title,
                    updated_at,
                    origin,
                    session_capabilities,
                    session_modes,
                    applied_session_mode,
                    applied_model,
                    collaboration_enabled,
                    mcp_injected,
                    max_depth,
                    collaboration,
                    context_used,
                    context_window,
                    token_usage,
                    config_options,
                    available_commands,
                ) = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        node.status = status;
                        node.last_active_ms = now_millis();
                        if !matches!(
                            status,
                            TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                        ) {
                            node.pre_wait_status = None;
                        }
                        if error.is_some() {
                            node.error_message = error.clone();
                        } else if status != TabStatus::Error {
                            node.error_message = None;
                        }
                        if let Some(u) = usage
                            && !u.is_empty()
                        {
                            match &mut node.prompt_token_usage {
                                Some(acc) => acc.accumulate(&u),
                                None => node.prompt_token_usage = Some(u),
                            }
                        }
                        node.token_usage = node.effective_token_usage();
                        (
                            node.agent_id.clone(),
                            node.parent_tab_id.clone(),
                            node.acp_session_id.clone(),
                            node.title.clone(),
                            node.updated_at.clone(),
                            node.origin,
                            node.session_capabilities.clone(),
                            node.session_modes.clone(),
                            node.applied_session_mode.clone(),
                            node.applied_model.clone(),
                            node.collaboration.enabled,
                            node.mcp_injected,
                            node.collaboration.max_depth,
                            node.collaboration.clone(),
                            node.context_used,
                            node.context_window,
                            node.effective_token_usage(),
                            node.visible_config_options(),
                            node.available_commands.clone(),
                        )
                    } else {
                        return;
                    }
                };
                if stop_reason.is_some() {
                    self.quota_manager.mark_dirty(&agent_id).await;
                }
                self.emit_event(WsEnvelope::new(
                    WsEventType::SessionStatus,
                    tab_id.clone(),
                    parent_tab_id.clone(),
                    json!({
                        "status": status,
                        "acp_session_id": acp_session_id,
                        "title": title,
                        "updated_at": updated_at,
                        "origin": origin,
                        "session_capabilities": session_capabilities,
                        "session_modes": session_modes,
                        "applied_session_mode": applied_session_mode,
                        "applied_model": applied_model,
                        "collaboration_enabled": collaboration_enabled,
                        "mcp_injected": mcp_injected,
                        "max_depth": max_depth,
                        "collaboration": collaboration,
                        "error_message": error,
                        "stop_reason": stop_reason,
                        "context_used": context_used,
                        "context_window": context_window,
                        "token_usage": token_usage,
                        "config_options": config_options,
                        "available_commands": available_commands,
                    }),
                ))
                .await;

                if matches!(status, TabStatus::Idle | TabStatus::Error | TabStatus::Closed)
                    || stop_reason.is_some()
                {
                    let final_turn_status = if stop_reason
                        .as_deref()
                        .is_some_and(|r| r.to_ascii_lowercase().contains("cancel"))
                    {
                        TurnChangeStatus::Cancelled
                    } else if status == TabStatus::Error {
                        TurnChangeStatus::Error
                    } else {
                        TurnChangeStatus::Completed
                    };
                    if let Some(summary) = self
                        .turn_changes
                        .finish_turn(&tab_id, final_turn_status)
                        .await
                    {
                        self.emit_turn_changes_updated(&tab_id, parent_tab_id, &summary);
                    }
                }

                // Keep sub-agent records in sync for non-completion status transitions (e.g. Running/Error).
                let should_emit = {
                    let mut records = self.sub_agent_records.write().await;
                    if let Some(rec) = records.get_mut(&tab_id) {
                        let mut changed = false;
                        if context_used.is_some() && rec.context_used != context_used {
                            rec.context_used = context_used;
                            changed = true;
                        }
                        if context_window.is_some() && rec.context_window != context_window {
                            rec.context_window = context_window;
                            changed = true;
                        }
                        if status == TabStatus::Running && rec.status != TabStatus::Running {
                            rec.status = TabStatus::Running;
                            rec.updated_at = now_millis();
                            changed = true;
                        } else if status == TabStatus::Error && rec.status != TabStatus::Error {
                            rec.status = TabStatus::Error;
                            rec.error_message = error;
                            rec.updated_at = now_millis();
                            changed = true;
                        }
                        changed
                    } else {
                        false
                    }
                };
                if should_emit {
                    self.emit_sub_agent_updated(&tab_id).await;
                }
            }
            ManagerCallbackMsg::SessionUpdate {
                tab_id,
                mut raw_json,
            } => {
                let (parent_tab_id, model_changed_sub) = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        node.last_active_ms = now_millis();
                        let mut model_changed_sub = false;
                        if let Some(update) = raw_json.get_mut("update") {
                            let update_kind = update
                                .get("sessionUpdate")
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            if update_kind.as_deref() == Some("usage_update") {
                                if let Some(used) = update.get("used").and_then(|v| v.as_u64()) {
                                    node.context_used = Some(used);
                                }
                                if let Some(size) = update.get("size").and_then(|v| v.as_u64())
                                    && size > 0
                                {
                                    node.context_window = Some(size);
                                }
                                if let Some(cost_val) = update.get("cost")
                                    && let Ok(cost) =
                                        serde_json::from_value::<SessionCost>(cost_val.clone())
                                {
                                    node.session_cost = Some(cost);
                                }
                                if let Some(parsed_usage) =
                                    TokenUsageBreakdown::from_json_value(update)
                                {
                                    node.update_token_usage = Some(parsed_usage);
                                    node.token_usage = node.effective_token_usage();
                                }
                            } else if update_kind.as_deref() == Some("config_option_update")
                                && let Some(opts_val) = update.get("configOptions")
                                && let Ok(opts) = serde_json::from_value::<Vec<SessionConfigOption>>(
                                    opts_val.clone(),
                                )
                            {
                                node.config_options = opts;
                                if let Some(m) = current_model_from_options(&node.config_options) {
                                    if node.applied_model.as_deref() != Some(m.as_str())
                                        && node.depth > 0
                                    {
                                        model_changed_sub = true;
                                    }
                                    node.applied_model = Some(m);
                                }
                                if node.depth > 0
                                    && node
                                        .sub_agent_model_policy
                                        .as_ref()
                                        .and_then(|p| p.allowed_models.as_ref())
                                        .is_some()
                                    && let Some(obj) = update.as_object_mut()
                                    && let Ok(filtered_val) =
                                        serde_json::to_value(node.visible_config_options())
                                {
                                    obj.insert("configOptions".to_string(), filtered_val);
                                }
                            } else if update_kind.as_deref() == Some("current_mode_update")
                                && let Some(mode_id) =
                                    update.get("currentModeId").and_then(|v| v.as_str())
                            {
                                if let Some(modes) = node.session_modes.as_mut() {
                                    modes.current_mode_id = mode_id.to_string();
                                }
                                if node.depth > 0 {
                                    node.applied_session_mode = Some(mode_id.to_string());
                                }
                            } else if update_kind.as_deref() == Some("available_commands_update")
                                && let Some(cmds_val) = update.get("availableCommands")
                                && let Ok(cmds) = serde_json::from_value::<Vec<AvailableCommand>>(
                                    cmds_val.clone(),
                                )
                            {
                                node.available_commands = cmds;
                            } else if update_kind.as_deref() == Some("session_info_update") {
                                if let Some(title_val) = update.get("title") {
                                    if title_val.is_null() {
                                        node.title = None;
                                    } else if let Some(s) = title_val.as_str() {
                                        let trimmed = s.trim();
                                        node.title = if trimmed.is_empty() {
                                            None
                                        } else {
                                            Some(trimmed.to_string())
                                        };
                                    }
                                }
                                if let Some(upd_val) = update.get("updatedAt") {
                                    if upd_val.is_null() {
                                        node.updated_at = None;
                                    } else if let Some(s) = upd_val.as_str() {
                                        node.updated_at = Some(s.to_string());
                                    }
                                }
                            }
                        }
                        (node.parent_tab_id.clone(), model_changed_sub)
                    } else {
                        (None, false)
                    }
                };
                let tc_outcome = self
                    .turn_changes
                    .on_acp_session_update(&tab_id, &raw_json)
                    .await;
                self.emit_event(WsEnvelope::new(
                    WsEventType::SessionUpdate,
                    tab_id.clone(),
                    parent_tab_id.clone(),
                    raw_json,
                ))
                .await;
                if let Some(summary) = tc_outcome.updated_summary {
                    self.emit_turn_changes_updated(&tab_id, parent_tab_id.clone(), &summary);
                }
                if tc_outcome.should_live_refresh {
                    let tc = Arc::clone(&self.turn_changes);
                    let ws_tx = self.ws_tx.clone();
                    let tab_bg = tab_id.clone();
                    let parent_bg = parent_tab_id;
                    tokio::spawn(async move {
                        if let Some(summary) = tc.refresh_running_turn(&tab_bg).await {
                            let _ = ws_tx.send(WsEnvelope::new(
                                WsEventType::TurnChangesUpdated,
                                tab_bg,
                                parent_bg,
                                serde_json::to_value(&summary).unwrap_or(Value::Null),
                            ));
                        }
                    });
                }
                if model_changed_sub {
                    self.emit_sub_agent_updated(&tab_id).await;
                }
            }
            ManagerCallbackMsg::Stderr { tab_id, line } => {
                let parent_tab_id = self
                    .sessions
                    .read()
                    .await
                    .get(&tab_id)
                    .and_then(|n| n.parent_tab_id.clone());
                self.emit_event(WsEnvelope::new(
                    WsEventType::AgentStderr,
                    tab_id,
                    parent_tab_id,
                    json!({ "line": line }),
                ))
                .await;
            }
            ManagerCallbackMsg::PermissionRequest {
                tab_id,
                request_id,
                req_json,
                responder_tx,
            } => {
                let (parent_tab_id, is_read_only_subagent) = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        if !matches!(
                            node.status,
                            TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                        ) {
                            node.pre_wait_status = Some(node.status);
                        }
                        node.status = TabStatus::WaitingPermission;
                        node.last_active_ms = now_millis();
                        (
                            node.parent_tab_id.clone(),
                            node.sub_agent_mode.as_deref() == Some("read-only"),
                        )
                    } else {
                        (None, false)
                    }
                };

                let perm_requested_at = now_millis();
                let perm_summary =
                    extract_pending_permission_summary(&request_id, &req_json, perm_requested_at);
                let tool_title = perm_summary.title.clone();

                let mut payload = match req_json {
                    Value::Object(map) => map,
                    _ => serde_json::Map::new(),
                };
                payload.insert("request_id".to_string(), Value::String(request_id.clone()));
                payload.insert(
                    "is_read_only_subagent".to_string(),
                    Value::Bool(is_read_only_subagent),
                );
                let stored_payload = Value::Object(payload.clone());

                let approvals_version = {
                    let mut map = self.pending_permissions.lock().await;
                    map.insert(
                        request_id.clone(),
                        PendingPermission {
                            tab_id: tab_id.clone(),
                            seq: self.next_approval_seq(),
                            payload: stored_payload,
                            tx: responder_tx,
                        },
                    );
                    self.bump_approvals_version()
                };
                payload.insert("approvals_version".to_string(), json!(approvals_version));

                self.emit_event(WsEnvelope::new(
                    WsEventType::PermissionRequested,
                    tab_id.clone(),
                    parent_tab_id.clone(),
                    Value::Object(payload),
                ))
                .await;

                self.emit_event(WsEnvelope::new(
                    WsEventType::SessionStatus,
                    tab_id.clone(),
                    parent_tab_id,
                    json!({ "status": TabStatus::WaitingPermission }),
                ))
                .await;

                let is_sub = {
                    let mut records = self.sub_agent_records.write().await;
                    if let Some(rec) = records.get_mut(&tab_id) {
                        rec.status = TabStatus::WaitingPermission;
                        rec.latest_activity = Some(format!("waiting permission: {tool_title}"));
                        rec.pending_permissions
                            .retain(|p| p.request_id != request_id);
                        rec.pending_permissions.push(perm_summary);
                        rec.updated_at = perm_requested_at;
                        true
                    } else {
                        false
                    }
                };
                if is_sub {
                    self.emit_sub_agent_updated(&tab_id).await;
                }
            }
            ManagerCallbackMsg::ElicitationRequest {
                tab_id,
                request_id,
                req_json,
                responder_tx,
            } => {
                let (parent_tab_id, is_read_only_subagent, effective_status) = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        if !matches!(
                            node.status,
                            TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                        ) {
                            node.pre_wait_status = Some(node.status);
                        }
                        if node.status != TabStatus::WaitingPermission {
                            node.status = TabStatus::WaitingElicitation;
                        }
                        node.last_active_ms = now_millis();
                        (
                            node.parent_tab_id.clone(),
                            node.sub_agent_mode.as_deref() == Some("read-only"),
                            node.status,
                        )
                    } else {
                        (None, false, TabStatus::WaitingElicitation)
                    }
                };

                let elicit_msg = req_json
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Input required")
                    .to_string();

                let mut payload = match req_json {
                    Value::Object(map) => map,
                    _ => serde_json::Map::new(),
                };
                payload.insert("request_id".to_string(), Value::String(request_id.clone()));
                payload.insert(
                    "is_read_only_subagent".to_string(),
                    Value::Bool(is_read_only_subagent),
                );
                let stored_payload = Value::Object(payload.clone());

                let approvals_version = {
                    let mut map = self.pending_elicitations.lock().await;
                    map.insert(
                        request_id,
                        PendingElicitation {
                            tab_id: tab_id.clone(),
                            seq: self.next_approval_seq(),
                            payload: stored_payload,
                            tx: responder_tx,
                        },
                    );
                    self.bump_approvals_version()
                };
                payload.insert("approvals_version".to_string(), json!(approvals_version));

                self.emit_event(WsEnvelope::new(
                    WsEventType::ElicitationRequested,
                    tab_id.clone(),
                    parent_tab_id.clone(),
                    Value::Object(payload),
                ))
                .await;

                self.emit_event(WsEnvelope::new(
                    WsEventType::SessionStatus,
                    tab_id.clone(),
                    parent_tab_id,
                    json!({ "status": effective_status }),
                ))
                .await;

                let is_sub = {
                    let mut records = self.sub_agent_records.write().await;
                    if let Some(rec) = records.get_mut(&tab_id) {
                        rec.status = effective_status;
                        rec.latest_activity = Some(format!("waiting elicitation: {elicit_msg}"));
                        rec.updated_at = now_millis();
                        true
                    } else {
                        false
                    }
                };
                if is_sub {
                    self.emit_sub_agent_updated(&tab_id).await;
                }
            }
            ManagerCallbackMsg::ElicitationComplete {
                tab_id,
                elicitation_id,
                raw_json,
            } => {
                let parent_tab_id = self
                    .sessions
                    .read()
                    .await
                    .get(&tab_id)
                    .and_then(|n| n.parent_tab_id.clone());

                let mut payload = match raw_json {
                    Value::Object(map) => map,
                    _ => serde_json::Map::new(),
                };
                payload
                    .entry("elicitationId".to_string())
                    .or_insert_with(|| Value::String(elicitation_id));

                self.emit_event(WsEnvelope::new(
                    WsEventType::ElicitationCompleted,
                    tab_id,
                    parent_tab_id,
                    Value::Object(payload),
                ))
                .await;
            }
            ManagerCallbackMsg::ConnectionClosed { tab_id, reason } => {
                let exists = self.sessions.read().await.contains_key(&tab_id);
                if !exists {
                    return;
                }
                self.cancel_pending_permissions_for_tabs(std::slice::from_ref(&tab_id))
                    .await;
                self.cancel_pending_elicitations_for_tabs(std::slice::from_ref(&tab_id))
                    .await;

                let parent_tab_id = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        if reason.is_some() {
                            node.status = TabStatus::Error;
                            node.error_message = reason.clone();
                        } else if node.status != TabStatus::Closed {
                            node.status = TabStatus::Closed;
                        }
                        Some((node.status, node.parent_tab_id.clone()))
                    } else {
                        None
                    }
                };

                if let Some((status, parent_tab_id)) = parent_tab_id {
                    self.emit_event(WsEnvelope::new(
                        WsEventType::SessionStatus,
                        tab_id.clone(),
                        parent_tab_id,
                        json!({
                            "status": status,
                            "error_message": reason,
                        }),
                    ))
                    .await;

                    let is_sub = {
                        let mut records = self.sub_agent_records.write().await;
                        if let Some(rec) = records.get_mut(&tab_id) {
                            rec.process_alive = false;
                            rec.status = status;
                            if reason.is_some() {
                                rec.error_message = reason;
                                rec.settled_unreported = true;
                            }
                            rec.updated_at = now_millis();
                            rec.ended_at.get_or_insert_with(now_millis);
                            true
                        } else {
                            false
                        }
                    };
                    if is_sub {
                        self.emit_sub_agent_updated(&tab_id).await;
                    }
                }
            }
        }
    }

    pub async fn set_internal_mcp_url(&self, url: String) {
        *self.internal_mcp_url.write().await = url;
    }

    #[allow(dead_code)]
    pub async fn set_relay_executable(&self, path: Option<PathBuf>) {
        *self.relay_executable.write().await = path;
    }

    pub fn subscribe(&self) -> broadcast::Receiver<WsEnvelope> {
        self.ws_tx.subscribe()
    }

    pub async fn set_config_path(&self, path: Option<PathBuf>) {
        let runtime_dir = path
            .as_deref()
            .map(runtime_dir_for_config)
            .unwrap_or_else(|| default_hmux_dir().unwrap_or_else(|_| PathBuf::from(".")));
        self.turn_changes.set_runtime_dir(runtime_dir).await;
        *self.config_path.write().await = path;
    }

    fn emit_turn_changes_updated(
        &self,
        tab_id: &str,
        parent_tab_id: Option<String>,
        summary: &SessionTurnChangesSummary,
    ) {
        self.broadcast_global_event(WsEnvelope::new(
            WsEventType::TurnChangesUpdated,
            tab_id.to_string(),
            parent_tab_id,
            serde_json::to_value(summary).unwrap_or(Value::Null),
        ));
    }

    async fn session_cwd(&self, tab_id: &str) -> Result<PathBuf> {
        self.sessions
            .read()
            .await
            .get(tab_id)
            .map(|n| n.cwd.clone())
            .with_context(|| format!("Session '{tab_id}' not found"))
    }

    pub async fn get_session_turn_changes(
        &self,
        tab_id: &str,
    ) -> Result<SessionTurnChangesSummary> {
        if let Some(summary) = self.turn_changes.get_summary(tab_id).await {
            return Ok(summary);
        }
        let (agent_id, cwd, depth, acp_session_id) = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            (
                node.agent_id.clone(),
                node.cwd.clone(),
                node.depth,
                node.acp_session_id.clone(),
            )
        };
        Ok(self
            .turn_changes
            .register_session(tab_id, &agent_id, cwd, depth, acp_session_id)
            .await)
    }

    pub async fn refresh_session_turn_changes(
        &self,
        tab_id: &str,
    ) -> Result<SessionTurnChangesSummary> {
        let parent_tab_id = self
            .sessions
            .read()
            .await
            .get(tab_id)
            .with_context(|| format!("Session '{tab_id}' not found"))?
            .parent_tab_id
            .clone();
        if let Some(summary) = self.turn_changes.refresh_running_turn(tab_id).await {
            self.emit_turn_changes_updated(tab_id, parent_tab_id, &summary);
            return Ok(summary);
        }
        self.get_session_turn_changes(tab_id).await
    }

    pub async fn get_session_turn_file_diff(
        &self,
        tab_id: &str,
        turn_id: &str,
        path: &str,
    ) -> Result<TurnFileDiffResponse> {
        self.turn_changes.get_file_diff(tab_id, turn_id, path).await
    }

    pub async fn get_session_git_status(&self, tab_id: &str) -> Result<GitStatusResponse> {
        let cwd = self.session_cwd(tab_id).await?;
        git_ops::get_git_status(&cwd).await
    }

    pub async fn get_session_git_file_diff(
        &self,
        tab_id: &str,
        path: &str,
        scope: GitDiffScope,
    ) -> Result<GitDiffDetailResponse> {
        let cwd = self.session_cwd(tab_id).await?;
        git_ops::get_git_file_diff(&cwd, path, scope).await
    }

    pub async fn get_session_git_log(
        &self,
        tab_id: &str,
        limit: usize,
    ) -> Result<GitLogResponse> {
        let cwd = self.session_cwd(tab_id).await?;
        git_ops::get_git_log(&cwd, limit).await
    }

    pub async fn get_session_git_commit_detail(
        &self,
        tab_id: &str,
        oid: &str,
    ) -> Result<GitCommitDetailResponse> {
        let cwd = self.session_cwd(tab_id).await?;
        git_ops::get_git_commit_detail(&cwd, oid).await
    }

    pub async fn get_session_git_commit_file_diff(
        &self,
        tab_id: &str,
        oid: &str,
        path: &str,
    ) -> Result<GitDiffDetailResponse> {
        let cwd = self.session_cwd(tab_id).await?;
        git_ops::get_git_commit_file_diff(&cwd, oid, path).await
    }

    pub async fn list_agents(&self) -> Vec<AgentDefinition> {
        self.config.read().await.agents.clone()
    }

    pub async fn get_agent_definition(&self, agent_id: &str) -> Option<AgentDefinition> {
        self.config.read().await.find_agent(agent_id).cloned()
    }

    /// Probe an ACP agent's advertised `session_modes` and `config_options` without sending prompts.
    pub async fn probe_agent_modes(
        &self,
        agent_id: &str,
        cwd: Option<PathBuf>,
    ) -> Result<ProbeAgentModesResponse> {
        let agent = {
            let cfg = self.config.read().await;
            cfg.find_agent(agent_id)
                .cloned()
                .with_context(|| format!("Unknown agent '{agent_id}'"))?
        };

        // Reuse already initialized live session info if available.
        {
            let sessions = self.sessions.read().await;
            if let Some(node) = sessions.values().find(|n| {
                n.agent_id == agent.id
                    && n.acp_session_id.is_some()
                    && !matches!(n.status, TabStatus::Closed | TabStatus::Error)
            }) {
                return Ok(ProbeAgentModesResponse {
                    agent_id: agent.id,
                    session_modes: node.session_modes.clone(),
                    config_options: node.config_options.clone(),
                });
            }
        }

        if let Some(ref p) = cwd
            && (!p.is_absolute() || !p.is_dir())
        {
            bail!(
                "Working directory '{}' must be an existing absolute directory",
                p.display()
            );
        }

        let spec = self.build_standalone_agent_process_spec(&agent, cwd.as_deref());
        let probe_cwd = spec.cwd.clone();
        let (session_modes, config_options) = probe_acp_agent_modes(spec, probe_cwd).await?;
        Ok(ProbeAgentModesResponse {
            agent_id: agent.id,
            session_modes,
            config_options,
        })
    }

    pub async fn add_agent(&self, req: AgentDefinition) -> Result<AgentDefinition> {
        let agent = req.normalized_and_validated()?;
        let mut cfg = self.config.write().await;
        if cfg.agents.iter().any(|a| a.id == agent.id) {
            bail!("Agent '{}' already exists", agent.id);
        }
        let mut next_cfg = cfg.clone();
        next_cfg.agents.push(agent.clone());
        if let Some(path) = self.config_path.read().await.as_ref() {
            save_global_config(path, &next_cfg)?;
        }
        *cfg = next_cfg;
        Ok(agent)
    }

    pub async fn update_agent(&self, agent_id: &str, mut req: AgentDefinition) -> Result<AgentDefinition> {
        req.id = agent_id.to_string();
        let agent = req.normalized_and_validated()?;
        let mut cfg = self.config.write().await;
        let idx = cfg
            .agents
            .iter()
            .position(|a| a.id == agent_id)
            .with_context(|| format!("Agent '{agent_id}' not found"))?;
        let mut next_cfg = cfg.clone();
        next_cfg.agents[idx] = agent.clone();
        if let Some(path) = self.config_path.read().await.as_ref() {
            save_global_config(path, &next_cfg)?;
        }
        *cfg = next_cfg;
        drop(cfg);
        self.quota_manager.invalidate(agent_id).await;
        Ok(agent)
    }

    pub async fn delete_agent(&self, agent_id: &str) -> Result<()> {
        let mut cfg = self.config.write().await;
        if !cfg.agents.iter().any(|a| a.id == agent_id) {
            bail!("Agent '{agent_id}' not found");
        }
        let mut next_cfg = cfg.clone();
        next_cfg.agents.retain(|a| a.id != agent_id);
        if let Some(path) = self.config_path.read().await.as_ref() {
            save_global_config(path, &next_cfg)?;
        }
        *cfg = next_cfg;
        drop(cfg);
        self.quota_manager.invalidate(agent_id).await;
        Ok(())
    }

    fn broadcast_global_event(&self, envelope: WsEnvelope) {
        let _ = self.ws_tx.send(envelope);
    }

    fn emit_quota_updated(&self, snapshot: &AgentQuotaSnapshot) {
        self.broadcast_global_event(WsEnvelope::new(
            WsEventType::AgentQuotaUpdated,
            String::new(),
            None,
            serde_json::to_value(snapshot).unwrap_or(Value::Null),
        ));
    }

    pub async fn query_agent_quota(
        &self,
        agent_id: &str,
        refresh: bool,
    ) -> Result<AgentQuotaSnapshot> {
        let agent = {
            let cfg = self.config.read().await;
            cfg.find_agent(agent_id)
                .cloned()
                .with_context(|| format!("Unknown agent '{agent_id}'"))?
        };
        let (snapshot, refreshed) = self.quota_manager.query_agent(&agent, refresh).await;
        if refreshed {
            self.emit_quota_updated(&snapshot);
        }
        Ok(snapshot)
    }

    pub async fn query_all_agent_quotas(
        &self,
        refresh: bool,
        include_unconfigured: bool,
    ) -> AgentQuotasListResponse {
        let agents: Vec<AgentDefinition> = {
            let cfg = self.config.read().await;
            cfg.agents
                .iter()
                .filter(|a| include_unconfigured || a.quota.is_some())
                .cloned()
                .collect()
        };
        let results = self.quota_manager.query_agents(&agents, refresh).await;
        let mut items = Vec::with_capacity(results.len());
        for (snap, refreshed) in results {
            if refreshed {
                self.emit_quota_updated(&snap);
            }
            items.push(snap);
        }
        AgentQuotasListResponse {
            items,
            checked_at: now_millis(),
        }
    }

    pub async fn test_agent_quota_draft(
        &self,
        req: TestAgentQuotaRequest,
    ) -> Result<AgentQuotaSnapshot> {
        let normalized_quota = req
            .quota
            .normalized_and_validated()?
            .context("Quota command cannot be empty")?;

        let existing = if let Some(ref aid) = req.agent_id {
            self.get_agent_definition(aid).await
        } else {
            None
        };

        let ctx = QuotaQueryContext {
            agent_id: req
                .agent_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| existing.as_ref().map(|a| a.id.clone()))
                .unwrap_or_else(|| "draft".to_string()),
            agent_name: req
                .agent_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| existing.as_ref().map(|a| a.name.clone()))
                .unwrap_or_else(|| "Draft Agent".to_string()),
            agent_command: req
                .agent_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| existing.as_ref().map(|a| a.command.clone()))
                .unwrap_or_default(),
            agent_env: req
                .agent_env
                .or_else(|| existing.as_ref().map(|a| a.env.clone()))
                .unwrap_or_default(),
        };

        Ok(self.quota_manager.test_draft(&ctx, &normalized_quota).await)
    }

    pub async fn list_sessions(&self) -> Vec<SessionSnapshot> {
        let sessions = self.sessions.read().await;
        sessions.values().map(SessionNode::snapshot).collect()
    }

    pub async fn get_session_events(&self, tab_id: &str) -> Result<Vec<WsEnvelope>> {
        if !self.sessions.read().await.contains_key(tab_id) {
            bail!("Session '{tab_id}' not found");
        }
        let history = self.event_history.read().await;
        Ok(history
            .get(tab_id)
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default())
    }

    async fn emit_event(&self, envelope: WsEnvelope) {
        {
            let mut history = self.event_history.write().await;
            let q = history
                .entry(envelope.tab_id.clone())
                .or_insert_with(VecDeque::new);
            if q.len() >= MAX_EVENT_HISTORY_PER_TAB {
                q.pop_front();
            }
            q.push_back(envelope.clone());
        }
        let _ = self.ws_tx.send(envelope);
    }

    fn build_standalone_agent_process_spec(
        &self,
        agent: &AgentDefinition,
        preferred_cwd: Option<&Path>,
    ) -> AgentProcessSpec {
        let mut env = discover_system_proxy_env();
        for (k, v) in &agent.env {
            env.insert(k.clone(), v.clone());
        }
        let spawn_cwd = preferred_cwd
            .filter(|p| p.is_absolute() && p.is_dir())
            .map(Path::to_path_buf)
            .or_else(dirs::home_dir)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));

        AgentProcessSpec {
            agent_id: agent.id.clone(),
            command: agent.command.clone(),
            args: agent.args.clone(),
            env,
            cwd: spawn_cwd,
        }
    }

    async fn find_active_cmd_tx_for_agent(&self, agent_id: &str) -> Option<mpsc::Sender<AgentCommand>> {
        let sessions = self.sessions.read().await;
        sessions
            .values()
            .find(|n| {
                n.agent_id == agent_id
                    && n.acp_session_id.is_some()
                    && !matches!(
                        n.status,
                        TabStatus::Starting | TabStatus::Error | TabStatus::Closed
                    )
            })
            .and_then(|n| n.cmd_tx.clone())
    }

    /// List historical sessions for an ACP agent via `session/list` (reusing a live connection if
    /// available, or spawning a short-lived ACP subprocess otherwise).
    pub async fn list_historical_sessions(
        &self,
        agent_id: &str,
        cwd: Option<PathBuf>,
        cursor: Option<String>,
    ) -> Result<ListHistoricalSessionsResponse> {
        let agent = {
            let cfg = self.config.read().await;
            cfg.find_agent(agent_id)
                .cloned()
                .with_context(|| format!("Unknown agent '{agent_id}'"))?
        };

        if let Some(ref p) = cwd
            && !p.is_absolute()
        {
            bail!(
                "Working directory '{}' must be an absolute path",
                p.display()
            );
        }

        let clean_cursor = cursor
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut reused_result = None;
        if let Some(cmd_tx) = self.find_active_cmd_tx_for_agent(agent_id).await {
            let (reply_tx, reply_rx) = oneshot::channel();
            if cmd_tx
                .send(AgentCommand::ListSessions {
                    cwd: cwd.clone(),
                    cursor: clean_cursor.clone(),
                    reply: reply_tx,
                })
                .await
                .is_ok()
                && let Ok(Ok(res)) = tokio::time::timeout(Duration::from_secs(8), reply_rx).await
            {
                reused_result = Some(res);
            }
        }

        let (capabilities, list_resp) = match reused_result {
            Some(Ok(pair)) => pair,
            Some(Err(err_msg)) => bail!("{err_msg}"),
            None => {
                let spec = self.build_standalone_agent_process_spec(&agent, cwd.as_deref());
                query_acp_agent_sessions(spec, cwd.clone(), clean_cursor).await?
            }
        };

        let active_by_acp_id: HashMap<String, String> = {
            let sessions = self.sessions.read().await;
            sessions
                .values()
                .filter(|n| {
                    n.agent_id == agent.id
                        && n.parent_tab_id.is_none()
                        && !matches!(n.status, TabStatus::Closed | TabStatus::Error)
                })
                .filter_map(|n| {
                    n.acp_session_id
                        .as_ref()
                        .map(|sid| (sid.clone(), n.tab_id.clone()))
                })
                .collect()
        };

        let mut items: Vec<HistoricalSessionItem> = list_resp
            .sessions
            .into_iter()
            .filter(|info| match &cwd {
                Some(filter_cwd) => paths_equivalent(&info.cwd, filter_cwd),
                None => true,
            })
            .map(|info| {
                let sid = info.session_id.to_string();
                let active_tab_id = active_by_acp_id.get(&sid).cloned();
                HistoricalSessionItem {
                    session_id: sid,
                    agent_id: agent.id.clone(),
                    agent_name: agent.name.clone(),
                    cwd: info.cwd,
                    title: info.title,
                    updated_at: info.updated_at,
                    additional_directories: info.additional_directories,
                    active_tab_id,
                }
            })
            .collect();

        if list_resp.next_cursor.is_none() {
            items.sort_by(|a, b| match (&b.updated_at, &a.updated_at) {
                (Some(bu), Some(au)) => bu.cmp(au),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            });
        }

        Ok(ListHistoricalSessionsResponse {
            agent_id: agent.id,
            agent_name: agent.name,
            capabilities,
            sessions: items,
            next_cursor: list_resp.next_cursor,
        })
    }

    /// Delete a historical session from an ACP agent via `session/delete`.
    pub async fn delete_historical_session(&self, agent_id: &str, session_id: &str) -> Result<()> {
        let trimmed_sid = session_id.trim();
        if trimmed_sid.is_empty() {
            bail!("session_id cannot be empty");
        }

        let agent = {
            let cfg = self.config.read().await;
            cfg.find_agent(agent_id)
                .cloned()
                .with_context(|| format!("Unknown agent '{agent_id}'"))?
        };

        {
            let sessions = self.sessions.read().await;
            if sessions.values().any(|n| {
                n.agent_id == agent_id
                    && n.acp_session_id.as_deref() == Some(trimmed_sid)
                    && n.status != TabStatus::Closed
            }) {
                bail!(
                    "Session '{trimmed_sid}' is currently open in an active tab; close the tab first"
                );
            }
        }

        if let Some(cmd_tx) = self.find_active_cmd_tx_for_agent(agent_id).await {
            let (reply_tx, reply_rx) = oneshot::channel();
            if cmd_tx
                .send(AgentCommand::DeleteSession {
                    session_id: trimmed_sid.to_string(),
                    reply: reply_tx,
                })
                .await
                .is_ok()
                && let Ok(Ok(res)) = tokio::time::timeout(Duration::from_secs(8), reply_rx).await
            {
                let res = res.map_err(|err_msg| anyhow::anyhow!("{err_msg}"));
                if res.is_ok() {
                    self.turn_changes
                        .delete_persisted_session(agent_id, trimmed_sid)
                        .await;
                }
                return res;
            }
        }

        let spec = self.build_standalone_agent_process_spec(&agent, None);
        let res = delete_acp_agent_session(spec, trimmed_sid.to_string()).await;
        if res.is_ok() {
            self.turn_changes
                .delete_persisted_session(agent_id, trimmed_sid)
                .await;
        }
        res
    }

    /// Load or resume an existing historical ACP root session (`depth = 0`).
    /// If the exact `(agent_id, session_id)` is already open in an active tab, returns that tab snapshot.
    pub async fn load_historical_session(
        self: &Arc<Self>,
        req: LoadHistoricalSessionRequest,
    ) -> Result<SessionSnapshot> {
        let session_id = req.session_id.trim().to_string();
        if session_id.is_empty() {
            bail!("session_id cannot be empty");
        }
        if !req.cwd.is_absolute() {
            bail!(
                "Working directory '{}' must be an absolute path",
                req.cwd.display()
            );
        }
        if !req.cwd.exists() || !req.cwd.is_dir() {
            bail!(
                "Working directory '{}' does not exist or is not a directory",
                req.cwd.display()
            );
        }

        // Prevent duplicate live tabs for the exact same ACP session ID.
        {
            let sessions = self.sessions.read().await;
            if let Some(existing) = sessions.values().find(|n| {
                n.agent_id == req.agent_id
                    && n.parent_tab_id.is_none()
                    && n.acp_session_id.as_deref() == Some(session_id.as_str())
                    && !matches!(n.status, TabStatus::Closed | TabStatus::Error)
            }) {
                return Ok(existing.snapshot());
            }
        }

        let collaboration = match req.collaboration_override {
            Some(mut cfg) => {
                cfg.sanitize_and_clamp()?;
                cfg
            }
            None => load_project_collaboration(&req.cwd)?,
        };
        let initial_title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        self.create_session_internal(
            &req.agent_id,
            req.cwd,
            SessionStartMode::Restore {
                session_id,
                mode: req.mode,
            },
            initial_title,
            req.updated_at,
            None,
            0,
            vec![],
            collaboration,
            None,
            None,
        )
        .await
    }

    /// Create a new root (`depth = 0`) session.
    pub async fn create_root_session(
        self: &Arc<Self>,
        agent_id: &str,
        cwd: PathBuf,
        collaboration_override: Option<CollaborationConfig>,
    ) -> Result<SessionSnapshot> {
        if !cwd.is_absolute() {
            bail!(
                "Working directory '{}' must be an absolute path",
                cwd.display()
            );
        }
        if !cwd.exists() || !cwd.is_dir() {
            bail!(
                "Working directory '{}' does not exist or is not a directory",
                cwd.display()
            );
        }
        let collaboration = match collaboration_override {
            Some(mut cfg) => {
                cfg.sanitize_and_clamp()?;
                cfg
            }
            None => load_project_collaboration(&cwd)?,
        };
        self.create_session_internal(
            agent_id,
            cwd,
            SessionStartMode::New,
            None,
            None,
            None,
            0,
            vec![],
            collaboration,
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_session_internal(
        self: &Arc<Self>,
        agent_id: &str,
        cwd: PathBuf,
        start_mode: SessionStartMode,
        initial_title: Option<String>,
        initial_updated_at: Option<String>,
        parent_tab_id: Option<String>,
        depth: u8,
        parent_call_stack: Vec<String>,
        collaboration: CollaborationConfig,
        sub_agent_mode: Option<String>,
        sub_agent_model_policy: Option<SubAgentModelConfig>,
    ) -> Result<SessionSnapshot> {
        let agent = {
            let cfg = self.config.read().await;
            cfg.find_agent(agent_id)
                .cloned()
                .with_context(|| format!("Unknown agent '{agent_id}'"))?
        };

        let tab_id = uuid::Uuid::new_v4().to_string();
        let session_token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let mut call_stack = parent_call_stack;
        call_stack.push(agent.id.clone());

        let internal_url = self.internal_mcp_url.read().await.clone();
        let relay_executable = self.relay_executable.read().await.clone();

        // Unified environment variables injected for every ACP child process.
        // Also auto-inherit system/running-agent proxy variables if not explicitly set,
        // preventing cloud-backed ACP agents (like `agy acp`) from hanging on network timeouts.
        let mut env = discover_system_proxy_env();
        for (k, v) in &agent.env {
            env.insert(k.clone(), v.clone());
        }
        env.insert("AGENT_HUB_INTERNAL_URL".to_string(), internal_url.clone());
        env.insert("AGENT_HUB_SESSION_TOKEN".to_string(), session_token.clone());
        env.insert("AGENT_HUB_DEPTH".to_string(), depth.to_string());
        env.insert(
            "AGENT_HUB_MAX_DEPTH".to_string(),
            collaboration.max_depth.to_string(),
        );
        env.insert("AGENT_HUB_CALL_STACK".to_string(), call_stack.join(","));

        let (initial_acp_session_id, initial_origin, is_restore) = match &start_mode {
            SessionStartMode::New => (None, SessionOrigin::New, false),
            SessionStartMode::Restore { session_id, mode } => {
                let origin = match mode {
                    crate::protocol::SessionRestoreMode::Resume => SessionOrigin::Resumed,
                    _ => SessionOrigin::Loaded,
                };
                (Some(session_id.clone()), origin, true)
            }
        };

        let launch_params = SessionLaunchParams {
            tab_id: tab_id.clone(),
            process_spec: AgentProcessSpec {
                agent_id: agent.id.clone(),
                command: agent.command.clone(),
                args: agent.args.clone(),
                env,
                cwd: cwd.clone(),
            },
            cwd: cwd.clone(),
            start_mode,
            depth,
            max_depth: collaboration.max_depth,
            call_stack: call_stack.clone(),
            collaboration_enabled: collaboration.enabled,
            internal_mcp_url: internal_url,
            session_token: session_token.clone(),
            relay_executable,
        };

        let callbacks: Arc<dyn SessionCallbacks> = Arc::new(ManagerCallbacks {
            manager: Arc::clone(self),
        });

        let mcp_injected =
            launch_params.collaboration_enabled && launch_params.depth < launch_params.max_depth;

        // Step 1: Synchronously spawn the process so missing binaries fail immediately (<1ms)
        // and `pid`, `child`, `cmd_tx`, `close_notify` are owned by `SessionNode` from the start.
        let handle = start_acp_session(launch_params, callbacks).await?;
        let mut init_rx = handle.init_rx;
        let ready_tx = handle.ready_tx;

        let node = SessionNode {
            tab_id: tab_id.clone(),
            parent_tab_id: parent_tab_id.clone(),
            child_tab_ids: Vec::new(),
            agent_id: agent.id.clone(),
            agent_name: agent.name.clone(),
            cwd: cwd.clone(),
            acp_session_id: initial_acp_session_id.clone(),
            title: initial_title,
            updated_at: initial_updated_at,
            origin: initial_origin,
            session_capabilities: AgentSessionCapabilities::default(),
            depth,
            call_stack,
            session_token: session_token.clone(),
            collaboration,
            mcp_injected,
            sub_agent_mode,
            applied_session_mode: None,
            sub_agent_model_policy,
            applied_model: None,
            session_modes: None,
            status: TabStatus::Starting,
            pre_wait_status: None,
            error_message: None,
            pid: handle.pid,
            context_used: None,
            context_window: agent.context_window,
            session_cost: None,
            token_usage: None,
            prompt_token_usage: None,
            update_token_usage: None,
            config_options: Vec::new(),
            available_commands: Vec::new(),
            last_active_ms: now_millis(),
            child: Some(handle.child),
            cmd_tx: Some(handle.cmd_tx),
            close_notify: Some(handle.close_notify),
        };
        let initial_snapshot = node.snapshot();

        {
            let mut sessions = self.sessions.write().await;
            if let Some(pid) = &parent_tab_id
                && let Some(parent) = sessions.get_mut(pid)
            {
                parent.child_tab_ids.push(tab_id.clone());
            }
            sessions.insert(tab_id.clone(), node);
        }
        self.token_index
            .write()
            .await
            .insert(session_token.clone(), tab_id.clone());

        let initial_changes = self
            .turn_changes
            .register_session(&tab_id, &agent.id, cwd, depth, initial_acp_session_id)
            .await;

        self.emit_event(WsEnvelope::new(
            WsEventType::SessionCreated,
            tab_id.clone(),
            parent_tab_id.clone(),
            serde_json::to_value(&initial_snapshot).unwrap_or(Value::Null),
        ))
        .await;
        if !initial_changes.turns.is_empty() {
            self.emit_turn_changes_updated(&tab_id, parent_tab_id.clone(), &initial_changes);
        }

        // Release the ACP handshake/replay gate now that `SessionNode` and `SessionCreated` are committed.
        let _ = ready_tx.send(());

        // Step 2: Wait up to a short initial grace window for fast ACP agents. If the agent takes
        // longer (e.g. booting its language server or replaying a huge history), return `Starting`
        // immediately for root sessions so the UI never hangs while replay streams over WebSocket.
        let wait_budget = if depth > 0 {
            Duration::from_secs(45)
        } else if is_restore {
            Duration::from_millis(1500)
        } else {
            Duration::from_millis(600)
        };

        match tokio::time::timeout(wait_budget, &mut init_rx).await {
            Ok(Ok(Ok(SessionInitInfo {
                acp_session_id,
                config_options,
                session_modes,
                origin,
                capabilities,
            }))) => {
                let (snapshot, aid) = {
                    let mut sessions = self.sessions.write().await;
                    let node = sessions
                        .get_mut(&tab_id)
                        .context("Session disappeared during startup")?;
                    node.acp_session_id = Some(acp_session_id.clone());
                    node.config_options = config_options;
                    if let Some(m) = current_model_from_options(&node.config_options) {
                        node.applied_model = Some(m);
                    }
                    node.session_modes = session_modes;
                    node.origin = origin;
                    node.session_capabilities = capabilities;
                    node.last_active_ms = now_millis();
                    if node.status == TabStatus::Starting {
                        node.status = TabStatus::Idle;
                    }
                    (node.snapshot(), node.agent_id.clone())
                };
                if let Some(summary) = self
                    .turn_changes
                    .on_session_initialized(&tab_id, &aid, &acp_session_id)
                    .await
                {
                    self.emit_turn_changes_updated(&tab_id, parent_tab_id.clone(), &summary);
                }
                Ok(snapshot)
            }
            Ok(Ok(Err(err_msg))) => {
                self.cleanup_failed_session(&tab_id, &parent_tab_id, &session_token)
                    .await;
                bail!("{err_msg}");
            }
            Ok(Err(_closed)) => {
                self.cleanup_failed_session(&tab_id, &parent_tab_id, &session_token)
                    .await;
                bail!("Agent exited before completing ACP session initialization");
            }
            Err(_elapsed) => {
                // Handshake is still in progress in the background task; spawn a watcher
                // to update `acp_session_id` or mark error when `init_rx` eventually resolves.
                let mgr = Arc::clone(self);
                let tab_bg = tab_id.clone();
                let parent_bg = parent_tab_id.clone();
                tokio::spawn(async move {
                    match init_rx.await {
                        Ok(Ok(SessionInitInfo {
                            acp_session_id,
                            config_options,
                            session_modes,
                            origin,
                            capabilities,
                        })) => {
                            let aid = {
                                let mut sessions = mgr.sessions.write().await;
                                if let Some(node) = sessions.get_mut(&tab_bg) {
                                    node.acp_session_id = Some(acp_session_id.clone());
                                    node.config_options = config_options;
                                    if let Some(m) = current_model_from_options(&node.config_options)
                                    {
                                        node.applied_model = Some(m);
                                    }
                                    node.session_modes = session_modes;
                                    node.origin = origin;
                                    node.session_capabilities = capabilities;
                                    node.last_active_ms = now_millis();
                                    if node.status == TabStatus::Starting {
                                        node.status = TabStatus::Idle;
                                    }
                                    Some(node.agent_id.clone())
                                } else {
                                    None
                                }
                            };
                            if let Some(aid) = aid
                                && let Some(summary) = mgr
                                    .turn_changes
                                    .on_session_initialized(&tab_bg, &aid, &acp_session_id)
                                    .await
                            {
                                mgr.emit_turn_changes_updated(&tab_bg, parent_bg.clone(), &summary);
                            }
                        }
                        Ok(Err(err_msg)) => {
                            {
                                let mut sessions = mgr.sessions.write().await;
                                if let Some(node) = sessions.get_mut(&tab_bg) {
                                    node.status = TabStatus::Error;
                                    node.error_message = Some(err_msg.clone());
                                }
                            }
                            mgr.emit_event(WsEnvelope::new(
                                WsEventType::SessionStatus,
                                tab_bg,
                                parent_bg,
                                json!({
                                    "status": TabStatus::Error,
                                    "error_message": err_msg,
                                }),
                            ))
                            .await;
                        }
                        Err(_) => {}
                    }
                });

                let snapshot = {
                    let sessions = self.sessions.read().await;
                    sessions
                        .get(&tab_id)
                        .map(SessionNode::snapshot)
                        .unwrap_or(initial_snapshot)
                };
                Ok(snapshot)
            }
        }
    }

    async fn cleanup_failed_session(
        &self,
        tab_id: &str,
        parent_tab_id: &Option<String>,
        session_token: &str,
    ) {
        self.token_index.write().await.remove(session_token);
        let removed = {
            let mut sessions = self.sessions.write().await;
            if let Some(pid) = parent_tab_id
                && let Some(parent) = sessions.get_mut(pid)
            {
                parent.child_tab_ids.retain(|id| id != tab_id);
            }
            sessions.remove(tab_id)
        };
        if let Some(node) = removed {
            if let Some(notify) = node.close_notify {
                notify.notify_waiters();
            }
            terminate_process_tree(node.pid, node.child).await;
        }
        self.event_history.write().await.remove(tab_id);
        self.emit_event(WsEnvelope::new(
            WsEventType::SessionClosed,
            tab_id.to_string(),
            parent_tab_id.clone(),
            json!({ "reason": "startup_failed" }),
        ))
        .await;
    }

    /// Send a prompt turn to an existing Idle or Starting session (non-blocking for REST clients).
    pub async fn send_prompt(self: &Arc<Self>, tab_id: &str, text: String) -> Result<()> {
        let (cmd_tx, parent_tab_id) = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            let tx = node
                .cmd_tx
                .clone()
                .context("Session command channel not ready")?;
            (tx, node.parent_tab_id.clone())
        };

        let prompt_msg_id = format!("hmux-user-{}", uuid::Uuid::new_v4());
        if let Some(summary) = self
            .turn_changes
            .begin_turn(tab_id, &text, Some(prompt_msg_id.clone()))
            .await
        {
            self.emit_turn_changes_updated(tab_id, parent_tab_id.clone(), &summary);
        }

        self.emit_event(WsEnvelope::new(
            WsEventType::SessionUpdate,
            tab_id.to_string(),
            parent_tab_id,
            json!({
                "update": {
                    "sessionUpdate": "user_message_chunk",
                    "messageId": prompt_msg_id,
                    "_hmuxLocalPrompt": true,
                    "content": {
                        "type": "text",
                        "text": text.clone(),
                    }
                }
            }),
        ))
        .await;

        let (reply_tx, _reply_rx) = oneshot::channel();
        cmd_tx
            .send(AgentCommand::Prompt {
                text,
                observer: None,
                reply: reply_tx,
            })
            .await
            .map_err(|_| anyhow::anyhow!("Session '{tab_id}' command loop closed"))?;
        Ok(())
    }

    /// Update an ACP session configuration option (e.g. model, thought_level / effort, mode).
    pub async fn set_config_option(
        &self,
        tab_id: &str,
        config_id: String,
        mut value: SessionConfigOptionValue,
    ) -> Result<Vec<SessionConfigOption>> {
        let (cmd_tx, is_model_req, requested_model_val) = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            if node.status == TabStatus::Closed || node.status == TabStatus::Error {
                bail!("Session '{tab_id}' is not active ({:?})", node.status);
            }
            let is_model_req = config_id.eq_ignore_ascii_case("model")
                || node
                    .config_options
                    .iter()
                    .any(|o| o.id.to_string() == config_id && is_model_config_option(o));
            let mut req_model_val = value.as_value_id().map(|v| v.to_string());
            if is_model_req
                && node.depth > 0
                && let Some(policy) = &node.sub_agent_model_policy
            {
                let raw_val = req_model_val
                    .as_deref()
                    .context("Sub-agent model value must be a string")?;
                let canonical = policy
                    .resolve_allowed_entry(raw_val)
                    .map_err(|err| anyhow::anyhow!("Sub-agent model rejected: {err}"))?;
                let resolved_val = find_model_config_option(&node.config_options)
                    .and_then(|(_, _, avail)| {
                        avail
                            .iter()
                            .find(|v| v.as_str() == canonical)
                            .or_else(|| avail.iter().find(|v| v.eq_ignore_ascii_case(&canonical)))
                            .cloned()
                    })
                    .unwrap_or(canonical);
                req_model_val = Some(resolved_val.clone());
                value = SessionConfigOptionValue::value_id(resolved_val);
            }
            let tx = node
                .cmd_tx
                .clone()
                .context("Session command channel not ready")?;
            (tx, is_model_req, req_model_val)
        };

        let (reply_tx, reply_rx) = oneshot::channel();
        cmd_tx
            .send(AgentCommand::SetConfigOption {
                config_id,
                value,
                reply: reply_tx,
            })
            .await
            .map_err(|_| anyhow::anyhow!("Session '{tab_id}' command loop closed"))?;

        let updated = tokio::time::timeout(Duration::from_secs(15), reply_rx)
            .await
            .map_err(|_| anyhow::anyhow!("Timed out waiting for ACP session/set_config_option"))?
            .map_err(|_| anyhow::anyhow!("Session '{tab_id}' closed before updating config"))?
            .map_err(|err_msg| anyhow::anyhow!("{err_msg}"))?;

        let (parent_tab_id, visible_options, is_sub) = {
            let mut sessions = self.sessions.write().await;
            if let Some(node) = sessions.get_mut(tab_id) {
                node.config_options = updated.clone();
                if let Some(m) = current_model_from_options(&node.config_options) {
                    node.applied_model = Some(m);
                } else if is_model_req
                    && let Some(req_m) = requested_model_val
                {
                    node.applied_model = Some(req_m);
                }
                node.last_active_ms = now_millis();
                if node.depth > 0
                    && let Some(mode_val) = updated.iter().find_map(|opt| {
                        if opt.category == Some(SessionConfigOptionCategory::Mode)
                            || opt.id.to_string() == "mode"
                        {
                            match &opt.kind {
                                SessionConfigKind::Select(sel) => Some(sel.current_value.to_string()),
                                _ => None,
                            }
                        } else {
                            None
                        }
                    })
                {
                    node.applied_session_mode = Some(mode_val);
                }
                (
                    node.parent_tab_id.clone(),
                    node.visible_config_options(),
                    node.depth > 0,
                )
            } else {
                (None, updated, false)
            }
        };

        self.emit_event(WsEnvelope::new(
            WsEventType::SessionUpdate,
            tab_id,
            parent_tab_id,
            json!({
                "update": {
                    "sessionUpdate": "config_option_update",
                    "configOptions": visible_options.clone(),
                }
            }),
        ))
        .await;

        if is_sub {
            self.emit_sub_agent_updated(tab_id).await;
        }

        Ok(visible_options)
    }

    /// Update the native ACP session mode (`session/set_mode`) or fallback `mode` config option.
    pub async fn set_session_mode(
        &self,
        tab_id: &str,
        mode_id: String,
    ) -> Result<SessionSnapshot> {
        let trimmed = mode_id.trim();
        if trimmed.is_empty() {
            bail!("mode_id cannot be empty");
        }

        let (cmd_tx, session_modes, config_options) = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            if node.status == TabStatus::Closed || node.status == TabStatus::Error {
                bail!("Session '{tab_id}' is not active ({:?})", node.status);
            }
            (
                node.cmd_tx
                    .clone()
                    .context("Session command channel not ready")?,
                node.session_modes.clone(),
                node.config_options.clone(),
            )
        };

        if let Some(modes) = session_modes
            && let Some(found) = modes
                .available_modes
                .iter()
                .find(|m| m.id == trimmed)
                .or_else(|| {
                    modes
                        .available_modes
                        .iter()
                        .find(|m| m.id.eq_ignore_ascii_case(trimmed))
                })
        {
            let resolved_id = found.id.clone();
            let (reply_tx, reply_rx) = oneshot::channel();
            cmd_tx
                .send(AgentCommand::SetSessionMode {
                    mode_id: resolved_id.clone(),
                    reply: reply_tx,
                })
                .await
                .map_err(|_| anyhow::anyhow!("Session '{tab_id}' command loop closed"))?;

            tokio::time::timeout(Duration::from_secs(15), reply_rx)
                .await
                .map_err(|_| anyhow::anyhow!("Timed out waiting for ACP session/set_mode"))?
                .map_err(|_| anyhow::anyhow!("Session '{tab_id}' closed before setting mode"))?
                .map_err(|err_msg| anyhow::anyhow!("{err_msg}"))?;

            let (parent_tab_id, snapshot) = {
                let mut sessions = self.sessions.write().await;
                let node = sessions
                    .get_mut(tab_id)
                    .with_context(|| format!("Session '{tab_id}' disappeared"))?;
                node.last_active_ms = now_millis();
                if let Some(m) = node.session_modes.as_mut() {
                    m.current_mode_id = resolved_id.clone();
                }
                if node.depth > 0 {
                    node.applied_session_mode = Some(resolved_id.clone());
                }
                (node.parent_tab_id.clone(), node.snapshot())
            };

            self.emit_event(WsEnvelope::new(
                WsEventType::SessionUpdate,
                tab_id,
                parent_tab_id,
                json!({
                    "update": {
                        "sessionUpdate": "current_mode_update",
                        "currentModeId": resolved_id,
                    }
                }),
            ))
            .await;

            return Ok(snapshot);
        }

        // Fallback: check `config_options` for `category == Mode` or `id == "mode"`.
        if let Some(opt) = config_options
            .iter()
            .find(|o| o.category == Some(SessionConfigOptionCategory::Mode))
            .or_else(|| config_options.iter().find(|o| o.id.to_string() == "mode"))
            && let SessionConfigKind::Select(sel) = &opt.kind
        {
            let mut choices: Vec<String> = Vec::new();
            match &sel.options {
                SessionConfigSelectOptions::Ungrouped(items) => {
                    choices.extend(items.iter().map(|i| i.value.to_string()));
                }
                SessionConfigSelectOptions::Grouped(groups) => {
                    for g in groups {
                        choices.extend(g.options.iter().map(|i| i.value.to_string()));
                    }
                }
                _ => {}
            }
            if let Some(matched) = choices
                .iter()
                .find(|v| v.as_str() == trimmed)
                .or_else(|| choices.iter().find(|v| v.eq_ignore_ascii_case(trimmed)))
                .cloned()
            {
                let _ = self
                    .set_config_option(
                        tab_id,
                        opt.id.to_string(),
                        SessionConfigOptionValue::value_id(matched),
                    )
                    .await?;
                let sessions = self.sessions.read().await;
                let node = sessions
                    .get(tab_id)
                    .with_context(|| format!("Session '{tab_id}' disappeared"))?;
                return Ok(node.snapshot());
            }
        }

        bail!("Agent does not support or advertise session mode '{trimmed}'")
    }

    pub async fn update_session_collaboration(
        &self,
        tab_id: &str,
        mut next: CollaborationConfig,
    ) -> Result<SessionSnapshot> {
        next.sanitize_and_clamp()?;
        let (parent_tab_id, snapshot) = {
            let mut sessions = self.sessions.write().await;
            let node = sessions
                .get_mut(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            if node.status == TabStatus::Closed || node.status == TabStatus::Error {
                bail!(
                    "Session '{tab_id}' is not active (status={:?})",
                    node.status
                );
            }
            if node.depth > 0 {
                bail!("Sub-agent sessions cannot modify collaboration policy");
            }
            if !node.mcp_injected && next.enabled {
                bail!(
                    "Cannot enable Sub-Agent collaboration on an existing session started without Loopback MCP injection; save to project config and start a new session instead"
                );
            }
            node.collaboration = next;
            node.last_active_ms = now_millis();
            (node.parent_tab_id.clone(), node.snapshot())
        };

        self.emit_event(WsEnvelope::new(
            WsEventType::SessionStatus,
            tab_id.to_string(),
            parent_tab_id,
            json!({
                "status": snapshot.status,
                "collaboration_enabled": snapshot.collaboration_enabled,
                "mcp_injected": snapshot.mcp_injected,
                "max_depth": snapshot.max_depth,
                "collaboration": snapshot.collaboration,
            }),
        ))
        .await;

        Ok(snapshot)
    }

    async fn try_apply_sub_agent_mode(&self, tab_id: &str, target_mode_id: &str) -> Option<String> {
        match self
            .set_session_mode(tab_id, target_mode_id.to_string())
            .await
        {
            Ok(snap) => {
                let applied = snap
                    .applied_session_mode
                    .or_else(|| snap.session_modes.map(|m| m.current_mode_id))
                    .unwrap_or_else(|| target_mode_id.to_string());
                let mut sessions = self.sessions.write().await;
                if let Some(node) = sessions.get_mut(tab_id) {
                    node.applied_session_mode = Some(applied.clone());
                }
                Some(applied)
            }
            Err(err) => {
                tracing::debug!(
                    tab_id = %tab_id,
                    target_mode = %target_mode_id,
                    error = %err,
                    "Sub-agent did not apply configured session mode; falling back to standard permission flow"
                );
                None
            }
        }
    }

    /// Resolve a pending `session/request_permission` request.
    pub async fn resolve_permission(
        &self,
        request_id: &str,
        decision: PermissionDecisionRequest,
    ) -> Result<()> {
        let (pending, approvals_version) = {
            let mut map = self.pending_permissions.lock().await;
            let pending = map.remove(request_id).with_context(|| {
                format!("Permission request '{request_id}' not found or already resolved")
            })?;
            let version = self.bump_approvals_version();
            (pending, version)
        };

        let acp_outcome = match &decision {
            PermissionDecisionRequest::Selected { option_id } => {
                RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(
                    PermissionOptionId::new(option_id.clone()),
                ))
            }
            PermissionDecisionRequest::Cancelled => RequestPermissionOutcome::Cancelled,
        };

        let _ = pending.tx.send(acp_outcome);

        let still_waiting_perm = {
            let map = self.pending_permissions.lock().await;
            map.values().any(|p| p.tab_id == pending.tab_id)
        };
        let still_waiting_elicit = {
            let map = self.pending_elicitations.lock().await;
            map.values().any(|p| p.tab_id == pending.tab_id)
        };

        let (parent_tab_id, updated_status) = {
            let mut sessions = self.sessions.write().await;
            if let Some(node) = sessions.get_mut(&pending.tab_id) {
                let next_status = if matches!(
                    node.status,
                    TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                ) {
                    if still_waiting_perm {
                        node.status = TabStatus::WaitingPermission;
                        None
                    } else if still_waiting_elicit {
                        node.status = TabStatus::WaitingElicitation;
                        Some(TabStatus::WaitingElicitation)
                    } else {
                        let restored = node.pre_wait_status.take().unwrap_or(TabStatus::Running);
                        node.status = restored;
                        Some(restored)
                    }
                } else {
                    None
                };
                (node.parent_tab_id.clone(), next_status)
            } else {
                (None, None)
            }
        };

        self.emit_event(WsEnvelope::new(
            WsEventType::PermissionResolved,
            pending.tab_id.clone(),
            parent_tab_id.clone(),
            json!({
                "request_id": request_id,
                "outcome": decision,
                "approvals_version": approvals_version,
            }),
        ))
        .await;

        if let Some(next_status) = updated_status {
            self.emit_event(WsEnvelope::new(
                WsEventType::SessionStatus,
                pending.tab_id.clone(),
                parent_tab_id,
                json!({ "status": next_status }),
            ))
            .await;
        }

        let is_sub = {
            let mut records = self.sub_agent_records.write().await;
            if let Some(rec) = records.get_mut(&pending.tab_id) {
                let prev_len = rec.pending_permissions.len();
                rec.pending_permissions
                    .retain(|p| p.request_id != request_id);
                let removed = rec.pending_permissions.len() != prev_len;
                if let Some(next_status) = updated_status {
                    rec.status = next_status;
                    rec.latest_activity = Some(match next_status {
                        TabStatus::WaitingPermission => "waiting permission".to_string(),
                        TabStatus::WaitingElicitation => "waiting elicitation".to_string(),
                        _ => "permission resolved".to_string(),
                    });
                    rec.updated_at = now_millis();
                    true
                } else if removed {
                    rec.updated_at = now_millis();
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if is_sub {
            self.emit_sub_agent_updated(&pending.tab_id).await;
        }

        Ok(())
    }

    /// Resolve a pending `elicitation/create` request (`accept`, `decline`, or `cancel`).
    pub async fn resolve_elicitation(
        &self,
        request_id: &str,
        decision: ElicitationDecisionRequest,
    ) -> Result<()> {
        let (pending, approvals_version) = {
            let mut map = self.pending_elicitations.lock().await;
            let pending = map.remove(request_id).with_context(|| {
                format!("Elicitation request '{request_id}' not found or already resolved")
            })?;
            let version = self.bump_approvals_version();
            (pending, version)
        };

        let acp_action = match &decision {
            ElicitationDecisionRequest::Accept { content } => ElicitationAction::Accept(
                ElicitationAcceptAction::new().content(content.clone()),
            ),
            ElicitationDecisionRequest::Decline => ElicitationAction::Decline,
            ElicitationDecisionRequest::Cancel => ElicitationAction::Cancel,
        };

        let _ = pending
            .tx
            .send(CreateElicitationResponse::new(acp_action));

        let still_waiting_perm = {
            let map = self.pending_permissions.lock().await;
            map.values().any(|p| p.tab_id == pending.tab_id)
        };
        let still_waiting_elicit = {
            let map = self.pending_elicitations.lock().await;
            map.values().any(|p| p.tab_id == pending.tab_id)
        };

        let (parent_tab_id, updated_status) = {
            let mut sessions = self.sessions.write().await;
            if let Some(node) = sessions.get_mut(&pending.tab_id) {
                let next_status = if matches!(
                    node.status,
                    TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                ) {
                    if still_waiting_perm {
                        node.status = TabStatus::WaitingPermission;
                        Some(TabStatus::WaitingPermission)
                    } else if still_waiting_elicit {
                        node.status = TabStatus::WaitingElicitation;
                        None
                    } else {
                        let restored = node.pre_wait_status.take().unwrap_or(TabStatus::Running);
                        node.status = restored;
                        Some(restored)
                    }
                } else {
                    None
                };
                (node.parent_tab_id.clone(), next_status)
            } else {
                (None, None)
            }
        };

        self.emit_event(WsEnvelope::new(
            WsEventType::ElicitationResolved,
            pending.tab_id.clone(),
            parent_tab_id.clone(),
            json!({
                "request_id": request_id,
                "decision": decision,
                "approvals_version": approvals_version,
            }),
        ))
        .await;

        if let Some(next_status) = updated_status {
            self.emit_event(WsEnvelope::new(
                WsEventType::SessionStatus,
                pending.tab_id.clone(),
                parent_tab_id,
                json!({ "status": next_status }),
            ))
            .await;

            let is_sub = {
                let mut records = self.sub_agent_records.write().await;
                if let Some(rec) = records.get_mut(&pending.tab_id) {
                    rec.status = next_status;
                    rec.latest_activity = Some(match next_status {
                        TabStatus::WaitingPermission => "waiting permission".to_string(),
                        TabStatus::WaitingElicitation => "waiting elicitation".to_string(),
                        _ => "elicitation resolved".to_string(),
                    });
                    rec.updated_at = now_millis();
                    true
                } else {
                    false
                }
            };
            if is_sub {
                self.emit_sub_agent_updated(&pending.tab_id).await;
            }
        }

        Ok(())
    }

    async fn collect_subtree_ids(&self, root_tab_id: &str) -> Option<Vec<String>> {
        let sessions = self.sessions.read().await;
        if !sessions.contains_key(root_tab_id) {
            return None;
        }
        let mut order = Vec::new();
        let mut stack = vec![root_tab_id.to_string()];
        while let Some(id) = stack.pop() {
            order.push(id.clone());
            if let Some(node) = sessions.get(&id) {
                for child in &node.child_tab_ids {
                    stack.push(child.clone());
                }
            }
        }
        Some(order)
    }

    async fn cancel_pending_permissions_for_tabs(&self, tab_ids: &[String]) {
        let (cancelled_items, approvals_version): (Vec<(String, PendingPermission)>, u64) = {
            let mut map = self.pending_permissions.lock().await;
            let keys: Vec<String> = map
                .iter()
                .filter(|(_, v)| tab_ids.contains(&v.tab_id))
                .map(|(k, _)| k.clone())
                .collect();
            let mut out = Vec::with_capacity(keys.len());
            for k in keys {
                if let Some(v) = map.remove(&k) {
                    out.push((k, v));
                }
            }
            let version = if out.is_empty() {
                self.approvals_version.load(Ordering::Acquire)
            } else {
                self.bump_approvals_version()
            };
            (out, version)
        };

        let mut affected_sub_tabs = Vec::new();
        if !cancelled_items.is_empty() {
            let mut records = self.sub_agent_records.write().await;
            for (request_id, pending) in &cancelled_items {
                if let Some(rec) = records.get_mut(&pending.tab_id) {
                    let prev_len = rec.pending_permissions.len();
                    rec.pending_permissions
                        .retain(|p| p.request_id != *request_id);
                    if rec.pending_permissions.len() != prev_len
                        && !affected_sub_tabs.contains(&pending.tab_id)
                    {
                        rec.updated_at = now_millis();
                        affected_sub_tabs.push(pending.tab_id.clone());
                    }
                }
            }
        }

        for (request_id, pending) in cancelled_items {
            let _ = pending.tx.send(RequestPermissionOutcome::Cancelled);
            let parent_tab_id = self
                .sessions
                .read()
                .await
                .get(&pending.tab_id)
                .and_then(|n| n.parent_tab_id.clone());
            self.emit_event(WsEnvelope::new(
                WsEventType::PermissionResolved,
                pending.tab_id,
                parent_tab_id,
                json!({
                    "request_id": request_id,
                    "outcome": PermissionDecisionRequest::Cancelled,
                    "approvals_version": approvals_version,
                }),
            ))
            .await;
        }

        for sub_id in affected_sub_tabs {
            self.emit_sub_agent_updated(&sub_id).await;
        }
    }

    async fn cancel_pending_elicitations_for_tabs(&self, tab_ids: &[String]) {
        let (cancelled_items, approvals_version): (Vec<(String, PendingElicitation)>, u64) = {
            let mut map = self.pending_elicitations.lock().await;
            let keys: Vec<String> = map
                .iter()
                .filter(|(_, v)| tab_ids.contains(&v.tab_id))
                .map(|(k, _)| k.clone())
                .collect();
            let mut out = Vec::with_capacity(keys.len());
            for k in keys {
                if let Some(v) = map.remove(&k) {
                    out.push((k, v));
                }
            }
            let version = if out.is_empty() {
                self.approvals_version.load(Ordering::Acquire)
            } else {
                self.bump_approvals_version()
            };
            (out, version)
        };

        for (request_id, pending) in cancelled_items {
            let _ = pending
                .tx
                .send(CreateElicitationResponse::new(ElicitationAction::Cancel));
            let parent_tab_id = self
                .sessions
                .read()
                .await
                .get(&pending.tab_id)
                .and_then(|n| n.parent_tab_id.clone());
            self.emit_event(WsEnvelope::new(
                WsEventType::ElicitationResolved,
                pending.tab_id,
                parent_tab_id,
                json!({
                    "request_id": request_id,
                    "decision": ElicitationDecisionRequest::Cancel,
                    "approvals_version": approvals_version,
                }),
            ))
            .await;
        }
    }

    /// Cascade cancel `tab_id` and all descendant child sessions.
    pub async fn cancel_session(&self, tab_id: &str) -> Result<()> {
        let subtree = self
            .collect_subtree_ids(tab_id)
            .await
            .with_context(|| format!("Session '{tab_id}' not found"))?;

        self.cancel_pending_permissions_for_tabs(&subtree).await;
        self.cancel_pending_elicitations_for_tabs(&subtree).await;

        // Transition any sessions that were blocked on permission/elicitation back out of the
        // waiting state immediately so REST/WS/MCP snapshots reflect the cancellation without lag.
        let mut status_transitions: Vec<(String, Option<String>, TabStatus)> = Vec::new();
        let cmd_txs: Vec<mpsc::Sender<AgentCommand>> = {
            let mut sessions = self.sessions.write().await;
            let mut txs = Vec::new();
            for id in &subtree {
                if let Some(node) = sessions.get_mut(id) {
                    if matches!(
                        node.status,
                        TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                    ) {
                        let restored = node.pre_wait_status.take().unwrap_or(TabStatus::Running);
                        node.status = restored;
                        node.last_active_ms = now_millis();
                        status_transitions.push((
                            node.tab_id.clone(),
                            node.parent_tab_id.clone(),
                            restored,
                        ));
                    }
                    if let Some(tx) = node.cmd_tx.clone() {
                        txs.push(tx);
                    }
                }
            }
            txs
        };

        for (tid, parent_tid, next_status) in status_transitions {
            self.emit_event(WsEnvelope::new(
                WsEventType::SessionStatus,
                tid,
                parent_tid,
                json!({ "status": next_status }),
            ))
            .await;
        }

        let updated_sub_ids: Vec<String> = {
            let mut records = self.sub_agent_records.write().await;
            let now = now_millis();
            let mut out = Vec::new();
            for id in &subtree {
                if let Some(rec) = records.get_mut(id) {
                    let mut changed = !rec.pending_permissions.is_empty();
                    rec.pending_permissions.clear();
                    if matches!(
                        rec.status,
                        TabStatus::Starting
                            | TabStatus::Running
                            | TabStatus::WaitingPermission
                            | TabStatus::WaitingElicitation
                    ) {
                        if matches!(
                            rec.status,
                            TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                        ) {
                            rec.status = TabStatus::Running;
                        }
                        rec.cancel_requested = true;
                        rec.latest_activity = Some("cancelling".to_string());
                        rec.updated_at = now;
                        changed = true;
                    }
                    if changed {
                        out.push(id.clone());
                    }
                }
            }
            out
        };
        for id in updated_sub_ids {
            self.emit_sub_agent_updated(&id).await;
        }

        for tx in cmd_txs {
            let _ = tx.send(AgentCommand::Cancel).await;
        }
        Ok(())
    }

    async fn close_subtree_internal(
        &self,
        tab_id: &str,
        preserve_records: bool,
        reason: &str,
    ) -> Result<()> {
        let mut subtree = match self.collect_subtree_ids(tab_id).await {
            Some(ids) => ids,
            None => {
                if preserve_records && self.sub_agent_records.read().await.contains_key(tab_id) {
                    return Ok(());
                }
                bail!("Session '{tab_id}' not found");
            }
        };

        // Close children first, then target node.
        subtree.reverse();
        self.cancel_pending_permissions_for_tabs(&subtree).await;
        self.cancel_pending_elicitations_for_tabs(&subtree).await;

        let mut removed_nodes = Vec::new();
        {
            let mut sessions = self.sessions.write().await;
            let mut tokens = self.token_index.write().await;

            // Detach target from its parent if it had one.
            if let Some(parent_id) = sessions.get(tab_id).and_then(|n| n.parent_tab_id.clone())
                && let Some(parent) = sessions.get_mut(&parent_id)
            {
                parent.child_tab_ids.retain(|id| id != tab_id);
            }

            for id in &subtree {
                if let Some(mut node) = sessions.remove(id) {
                    node.status = TabStatus::Closed;
                    tokens.remove(&node.session_token);
                    removed_nodes.push(node);
                }
            }
        }

        for node in removed_nodes {
            if let Some(tx) = node.cmd_tx {
                let _ = tx.try_send(AgentCommand::Close);
            }
            if let Some(notify) = node.close_notify {
                notify.notify_waiters();
            }
            terminate_process_tree(node.pid, node.child).await;

            self.event_history.write().await.remove(&node.tab_id);
            let _ = self.ws_tx.send(WsEnvelope::new(
                WsEventType::SessionClosed,
                node.tab_id,
                node.parent_tab_id,
                json!({ "reason": reason }),
            ));
        }

        if preserve_records {
            let mut updated_ids = Vec::new();
            {
                let mut records = self.sub_agent_records.write().await;
                let now = now_millis();
                for id in &subtree {
                    if let Some(rec) = records.get_mut(id) {
                        rec.process_alive = false;
                        rec.cancel_requested = false;
                        rec.pending_permissions.clear();
                        rec.updated_at = now;
                        rec.ended_at.get_or_insert(now);
                        if matches!(
                            rec.status,
                            TabStatus::Starting
                                | TabStatus::Running
                                | TabStatus::WaitingPermission
                                | TabStatus::WaitingElicitation
                        ) {
                            rec.status = TabStatus::Closed;
                            rec.latest_activity = Some(reason.to_string());
                            rec.settled_unreported = true;
                        }
                        updated_ids.push(id.clone());
                    }
                }
            }
            for id in updated_ids {
                self.emit_sub_agent_updated(&id).await;
            }
        } else {
            {
                let mut records = self.sub_agent_records.write().await;
                for id in &subtree {
                    records.remove(id);
                }
            }
            self.bump_sub_agent_watch();
        }

        for id in &subtree {
            let _ = self
                .turn_changes
                .finish_turn(id, TurnChangeStatus::Cancelled)
                .await;
            self.turn_changes.remove_tab(id).await;
        }

        Ok(())
    }

    async fn close_sub_session_preserving_record(
        &self,
        child_tab_id: &str,
        reason: &str,
    ) -> Result<()> {
        self.close_subtree_internal(child_tab_id, true, reason)
            .await
    }

    /// Cascade close `tab_id` and all descendant sessions, killing process groups.
    pub async fn close_session(&self, tab_id: &str) -> Result<()> {
        let is_child = self
            .sessions
            .read()
            .await
            .get(tab_id)
            .and_then(|n| n.parent_tab_id.as_ref())
            .is_some();
        self.close_subtree_internal(tab_id, is_child, "closed_by_user")
            .await
    }

    /// Terminate all live sessions on server shutdown (`Ctrl+C` / `SIGTERM`).
    pub async fn shutdown_all(&self) {
        let root_ids: Vec<String> = {
            let sessions = self.sessions.read().await;
            sessions
                .values()
                .filter(|n| n.parent_tab_id.is_none())
                .map(|n| n.tab_id.clone())
                .collect()
        };
        for id in root_ids {
            let _ = self.close_session(&id).await;
        }
        // Sweep any stragglers if a root was already missing.
        let remaining: Vec<String> = self.sessions.read().await.keys().cloned().collect();
        for id in remaining {
            let _ = self.close_session(&id).await;
        }
    }

    // ---- Internal Loopback MCP Gatekeeping & Delegation ----

    async fn authenticate_internal_token(&self, token: &str) -> Result<String, (u16, String)> {
        self.token_index
            .read()
            .await
            .get(token)
            .cloned()
            .ok_or((401, "Invalid or expired session token".to_string()))
    }

    /// Keep at most `max_allowed_idle` live idle/errored sub-agent processes under
    /// `parent_tab_id`, evicting the oldest LRU children while preserving their summaries.
    async fn enforce_idle_sub_session_cap(
        &self,
        parent_tab_id: &str,
        max_allowed_idle: usize,
        protect_newest_id: Option<&str>,
    ) {
        let mut candidates: Vec<(String, u64, bool)> = {
            let sessions = self.sessions.read().await;
            let Some(parent) = sessions.get(parent_tab_id) else {
                return;
            };
            let records = self.sub_agent_records.read().await;
            parent
                .child_tab_ids
                .iter()
                .filter_map(|cid| {
                    let node = sessions.get(cid)?;
                    let is_idle = matches!(node.status, TabStatus::Idle | TabStatus::Error)
                        || records
                            .get(cid)
                            .is_some_and(|r| matches!(r.status, TabStatus::Idle | TabStatus::Error));
                    if !is_idle {
                        return None;
                    }
                    let is_newest = protect_newest_id == Some(cid.as_str());
                    Some((cid.clone(), node.last_active_ms, is_newest))
                })
                .collect()
        };

        let excess = candidates.len().saturating_sub(max_allowed_idle);
        if excess == 0 {
            return;
        }
        candidates.sort_by_key(|(_, ts, is_newest)| (*is_newest, *ts));
        for (evict_id, _, _) in candidates.into_iter().take(excess) {
            let _ = self
                .close_sub_session_preserving_record(&evict_id, "lru_evicted")
                .await;
        }
    }

    /// Authenticate and return eligible sub-agents for `list_agents`.
    pub async fn internal_list_agents(
        &self,
        token: &str,
        include_quota: bool,
        refresh_quota: bool,
    ) -> Result<Vec<InternalAgentSummary>, (u16, String)> {
        let tab_id = self.authenticate_internal_token(token).await?;

        let (agent_id, depth, call_stack, collaboration, caller_sub_mode) = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(&tab_id)
                .ok_or((401, "Session no longer exists".to_string()))?;
            (
                node.agent_id.clone(),
                node.depth,
                node.call_stack.clone(),
                node.collaboration.clone(),
                node.sub_agent_mode.clone(),
            )
        };

        if !collaboration.enabled || depth >= collaboration.max_depth {
            return Ok(Vec::new());
        }

        let effective_max_mode = if caller_sub_mode.as_deref() == Some("read-only") {
            "read-only".to_string()
        } else {
            collaboration.sub_agent_mode.clone()
        };

        let (allowed_defs, mut summaries): (Vec<AgentDefinition>, Vec<InternalAgentSummary>) = {
            let cfg = self.config.read().await;
            let allowed = collaboration.allowed_agents_for(&agent_id, &cfg.agents, &call_stack);
            let mut defs = Vec::new();
            let mut list = Vec::new();
            for a in allowed {
                let model_policy = collaboration.resolve_sub_agent_model_policy(a);
                if model_policy
                    .allowed_models
                    .as_ref()
                    .is_some_and(|wl| wl.is_empty())
                {
                    continue;
                }
                defs.push(a.clone());
                list.push(InternalAgentSummary {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    description: a.description.clone(),
                    max_mode: effective_max_mode.clone(),
                    configured_session_modes: crate::config::SubAgentModeMapping {
                        read_only: collaboration.resolve_target_session_mode(a, "read-only"),
                        read_write: collaboration.resolve_target_session_mode(a, "read-write"),
                    },
                    default_model: model_policy.default_model,
                    allowed_models: model_policy.allowed_models,
                    quota_configured: a.quota.is_some(),
                    quota: None,
                });
            }
            (defs, list)
        };

        if include_quota && !allowed_defs.is_empty() {
            let results = self
                .quota_manager
                .query_agents(&allowed_defs, refresh_quota)
                .await;
            for (summary, (snap, refreshed)) in summaries.iter_mut().zip(results.into_iter()) {
                if refreshed {
                    self.emit_quota_updated(&snap);
                }
                summary.quota = Some(InternalAgentQuotaBrief::from(&snap));
            }
        }

        Ok(summaries)
    }

    async fn apply_sub_agent_model_policy(
        &self,
        child_tab_id: &str,
        target_agent_id: &str,
        is_new_child: bool,
        requested_model: Option<&str>,
        policy: &SubAgentModelConfig,
    ) -> Result<Option<String>, (u16, String)> {
        let (config_options, current_model) = {
            let sessions = self.sessions.read().await;
            let node = sessions.get(child_tab_id).ok_or((
                500,
                format!("Sub-agent session '{child_tab_id}' disappeared"),
            ))?;
            (
                node.config_options.clone(),
                current_model_from_options(&node.config_options).or_else(|| node.applied_model.clone()),
            )
        };

        let target_model: Option<String> = if let Some(req_m) = requested_model {
            Some(req_m.to_string())
        } else if is_new_child && let Some(dm) = &policy.default_model {
            Some(dm.clone())
        } else if let Some(wl) = &policy.allowed_models {
            let cur_allowed = current_model
                .as_deref()
                .is_some_and(|c| policy.resolve_allowed_entry(c).is_ok());
            if cur_allowed {
                None
            } else {
                Some(
                    policy
                        .default_model
                        .clone()
                        .unwrap_or_else(|| wl[0].clone()),
                )
            }
        } else {
            None
        };

        let Some(target_m) = target_model else {
            return Ok(current_model);
        };

        if let Some((cfg_id, cur_val, avail_vals)) = find_model_config_option(&config_options) {
            let resolved_val = if !avail_vals.is_empty() {
                let matched = avail_vals
                    .iter()
                    .find(|v| v.as_str() == target_m)
                    .or_else(|| avail_vals.iter().find(|v| v.eq_ignore_ascii_case(&target_m)))
                    .cloned();
                match matched {
                    Some(m) => m,
                    None => {
                        if is_new_child {
                            let _ = self
                                .close_subtree_internal(child_tab_id, false, "model_rejected")
                                .await;
                        }
                        return Err((
                            400,
                            format!(
                                "Sub-agent '{}' does not support model '{}' (advertised: {})",
                                target_agent_id,
                                target_m,
                                avail_vals.join(", ")
                            ),
                        ));
                    }
                }
            } else {
                target_m.clone()
            };

            if cur_val == resolved_val {
                let mut sessions = self.sessions.write().await;
                if let Some(node) = sessions.get_mut(child_tab_id) {
                    node.applied_model = Some(resolved_val.clone());
                }
                return Ok(Some(resolved_val));
            }

            match self
                .set_config_option(
                    child_tab_id,
                    cfg_id,
                    SessionConfigOptionValue::value_id(resolved_val.clone()),
                )
                .await
            {
                Ok(updated) => {
                    let applied = current_model_from_options(&updated).unwrap_or(resolved_val);
                    return Ok(Some(applied));
                }
                Err(err) => {
                    if is_new_child {
                        let _ = self
                            .close_subtree_internal(child_tab_id, false, "model_rejected")
                            .await;
                    }
                    return Err((
                        400,
                        format!(
                            "Failed to apply model '{}' on sub-agent '{}': {err}",
                            target_m, target_agent_id
                        ),
                    ));
                }
            }
        }

        match self
            .set_config_option(
                child_tab_id,
                "model".to_string(),
                SessionConfigOptionValue::value_id(target_m.clone()),
            )
            .await
        {
            Ok(updated) => {
                let applied = current_model_from_options(&updated).unwrap_or_else(|| target_m.clone());
                let mut sessions = self.sessions.write().await;
                if let Some(node) = sessions.get_mut(child_tab_id) {
                    node.applied_model = Some(applied.clone());
                }
                Ok(Some(applied))
            }
            Err(err) => {
                if is_new_child {
                    let _ = self
                        .close_subtree_internal(child_tab_id, false, "model_rejected")
                        .await;
                }
                Err((
                    400,
                    format!(
                        "Failed to apply model '{}' on sub-agent '{}': {err}",
                        target_m, target_agent_id
                    ),
                ))
            }
        }
    }

    async fn spawn_or_reuse_and_start_turn(
        self: &Arc<Self>,
        token: &str,
        req: InternalDelegateRequest,
        stream_tx: Option<mpsc::UnboundedSender<InternalDelegateStreamItem>>,
    ) -> Result<SubAgentSummary, (u16, String)> {
        let parent_tab_id = self.authenticate_internal_token(token).await?;

        if req.prompt.trim().is_empty() {
            return Err((400, "prompt cannot be empty".to_string()));
        }

        let (
            parent_agent_id,
            parent_cwd,
            parent_depth,
            parent_call_stack,
            collaboration,
            caller_sub_mode,
            active_running_count,
        ) = {
            let sessions = self.sessions.read().await;
            let parent = sessions
                .get(&parent_tab_id)
                .ok_or((401, "Caller session no longer exists".to_string()))?;

            let mut running_count = 0usize;
            for cid in &parent.child_tab_ids {
                if let Some(c) = sessions.get(cid)
                    && matches!(
                        c.status,
                        TabStatus::Starting
                            | TabStatus::Running
                            | TabStatus::WaitingPermission
                            | TabStatus::WaitingElicitation
                    )
                {
                    running_count += 1;
                }
            }
            (
                parent.agent_id.clone(),
                parent.cwd.clone(),
                parent.depth,
                parent.call_stack.clone(),
                parent.collaboration.clone(),
                parent.sub_agent_mode.clone(),
                running_count,
            )
        };

        if !collaboration.enabled {
            return Err((
                403,
                "Collaboration is not enabled for this project".to_string(),
            ));
        }
        if parent_depth >= collaboration.max_depth {
            return Err((
                403,
                format!(
                    "Recursion depth limit reached (depth={} >= maxDepth={})",
                    parent_depth, collaboration.max_depth
                ),
            ));
        }

        let target_agent = {
            let cfg = self.config.read().await;
            let target = cfg
                .find_agent(&req.agent_id)
                .cloned()
                .ok_or((404, format!("Unknown agent '{}'", req.agent_id)))?;
            if !target.allow_as_sub_agent {
                let extra = if is_antigravity_agent(&target.id, &target.command) {
                    " (Antigravity is disabled as a sub-agent by default to comply with user agreements)"
                } else {
                    ""
                };
                return Err((
                    403,
                    format!(
                        "Agent '{}' is disabled for sub-agent delegation (allow_as_sub_agent=false){extra}",
                        req.agent_id
                    ),
                ));
            }
            if !collaboration.is_sub_agent_allowed(
                &parent_agent_id,
                &req.agent_id,
                &cfg.agents,
                &parent_call_stack,
            ) {
                return Err((
                    403,
                    format!(
                        "Sub-agent '{}' is not allowed (not in allowedSubAgents or already in call_stack)",
                        req.agent_id
                    ),
                ));
            }
            target
        };

        let model_policy = collaboration.resolve_sub_agent_model_policy(&target_agent);
        if model_policy
            .allowed_models
            .as_ref()
            .is_some_and(|wl| wl.is_empty())
        {
            return Err((
                403,
                format!(
                    "No allowed models remain for sub-agent '{}' after applying model whitelist",
                    req.agent_id
                ),
            ));
        }

        let requested_model = match req.model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw_m) => {
                let resolved = model_policy
                    .resolve_allowed_entry(raw_m)
                    .map_err(|msg| (403, format!("Sub-agent '{}': {msg}", req.agent_id)))?;
                Some(resolved)
            }
            None => None,
        };

        let effective_ceiling = if caller_sub_mode.as_deref() == Some("read-only") {
            "read-only".to_string()
        } else {
            collaboration.sub_agent_mode.clone()
        };

        if active_running_count >= collaboration.max_fan_out {
            return Err((
                429,
                format!(
                    "maxFanOut limit reached ({} concurrently active sub-agents >= maxFanOut={})",
                    active_running_count, collaboration.max_fan_out
                ),
            ));
        }

        let is_new_child = req.sub_session_id.is_none();
        let (title, prompt_preview) =
            summarize_prompt_title(&req.prompt, req.title.as_deref());

        let (child_tab_id, logical_mode, narrowed_existing, existing_applied_mode) =
            if let Some(existing_id) = req.sub_session_id.clone() {
                let requested_mode_norm = match req.mode.as_deref() {
                    Some(raw) => {
                        let norm = normalize_sub_agent_mode(raw)
                            .map_err(|e| (400, e.to_string()))?;
                        if !is_mode_within_ceiling(&norm, &effective_ceiling) {
                            return Err((
                                403,
                                format!(
                                    "Requested mode '{norm}' exceeds session subAgentMode ceiling '{effective_ceiling}'"
                                ),
                            ));
                        }
                        Some(norm)
                    }
                    None => None,
                };

                let mut sessions = self.sessions.write().await;
                let Some(child) = sessions.get_mut(&existing_id) else {
                    drop(sessions);
                    let records = self.sub_agent_records.read().await;
                    if let Some(rec) = records.get(&existing_id) {
                        if rec.parent_tab_id != parent_tab_id {
                            return Err((
                                403,
                                "sub_session_id does not belong to caller session".to_string(),
                            ));
                        }
                        return Err((
                            410,
                            format!(
                                "sub_session_id '{existing_id}' process has been closed or evicted; omit sub_session_id to start a new sub-agent"
                            ),
                        ));
                    }
                    return Err((404, format!("sub_session_id '{existing_id}' not found")));
                };

                if child.parent_tab_id.as_deref() != Some(&parent_tab_id) {
                    return Err((
                        403,
                        "sub_session_id does not belong to caller session".to_string(),
                    ));
                }
                if child.agent_id != req.agent_id {
                    return Err((
                        400,
                        format!(
                            "sub_session_id '{existing_id}' belongs to agent '{}', not '{}'",
                            child.agent_id, req.agent_id
                        ),
                    ));
                }
                if child.status != TabStatus::Idle {
                    return Err((
                        409,
                        format!(
                            "sub_session_id '{existing_id}' is busy ({:?})",
                            child.status
                        ),
                    ));
                }

                let prev_mode = child
                    .sub_agent_mode
                    .clone()
                    .unwrap_or_else(|| "read-only".to_string());
                let next_mode = match requested_mode_norm {
                    Some(m) => {
                        if !is_mode_within_ceiling(&m, &prev_mode) {
                            return Err((
                                403,
                                format!(
                                    "Cannot escalate existing '{prev_mode}' sub-session to '{m}'"
                                ),
                            ));
                        }
                        m
                    }
                    None => {
                        if is_mode_within_ceiling(&prev_mode, &effective_ceiling) {
                            prev_mode.clone()
                        } else {
                            effective_ceiling.clone()
                        }
                    }
                };
                let narrowed = prev_mode != "read-only" && next_mode == "read-only";
                if narrowed {
                    child.sub_agent_mode = Some("read-only".to_string());
                }
                child.sub_agent_model_policy = Some(model_policy.clone());
                child.last_active_ms = now_millis();
                (
                    existing_id,
                    next_mode,
                    narrowed,
                    child.applied_session_mode.clone(),
                )
            } else {
                let logical_mode = match req.mode.as_deref() {
                    Some(raw) => {
                        let norm = normalize_sub_agent_mode(raw)
                            .map_err(|e| (400, e.to_string()))?;
                        if !is_mode_within_ceiling(&norm, &effective_ceiling) {
                            return Err((
                                403,
                                format!(
                                    "Requested mode '{norm}' exceeds session subAgentMode ceiling '{effective_ceiling}'"
                                ),
                            ));
                        }
                        norm
                    }
                    None => effective_ceiling.clone(),
                };

                // Enforce maxIdleSubSessions via LRU eviction before spawning a new child.
                self.enforce_idle_sub_session_cap(
                    &parent_tab_id,
                    collaboration.max_idle_sub_sessions.saturating_sub(1),
                    None,
                )
                .await;

                let mut child_collab = collaboration.clone();
                child_collab.sub_agent_mode = logical_mode.clone();
                if parent_depth + 1 >= collaboration.max_depth {
                    child_collab.enabled = false;
                }

                let child_snap = self
                    .create_session_internal(
                        &req.agent_id,
                        parent_cwd,
                        SessionStartMode::New,
                        Some(title.clone()),
                        None,
                        Some(parent_tab_id.clone()),
                        parent_depth + 1,
                        parent_call_stack,
                        child_collab,
                        Some(logical_mode.clone()),
                        Some(model_policy.clone()),
                    )
                    .await
                    .map_err(|e| {
                        (
                            500,
                            format!("Failed to spawn sub-agent '{}': {e}", req.agent_id),
                        )
                    })?;
                (child_snap.tab_id, logical_mode, false, None)
            };

        let target_session_mode =
            collaboration.resolve_target_session_mode(&target_agent, &logical_mode);
        let applied_session_mode = if let Some(target_mode_id) = target_session_mode {
            if existing_applied_mode.as_deref() == Some(target_mode_id.as_str()) {
                existing_applied_mode
            } else {
                self.try_apply_sub_agent_mode(&child_tab_id, &target_mode_id)
                    .await
                    .or(existing_applied_mode)
            }
        } else {
            existing_applied_mode
        };

        let applied_model = self
            .apply_sub_agent_model_policy(
                &child_tab_id,
                &target_agent.id,
                is_new_child,
                requested_model.as_deref(),
                &model_policy,
            )
            .await?;

        let effective_prompt =
            if (is_new_child || narrowed_existing) && logical_mode == "read-only" {
                format!(
                    "[Read-Only Sub-Agent Mode] You are operating as a read-only sub-agent. Inspect, analyze, and report only. Do NOT modify files, write patches, or execute state-mutating commands.\n\n{}",
                    req.prompt
                )
            } else {
                req.prompt.clone()
            };

        let cmd_tx = {
            let sessions = self.sessions.read().await;
            sessions
                .get(&child_tab_id)
                .and_then(|c| c.cmd_tx.clone())
                .ok_or((500, "Sub-agent command channel unavailable".to_string()))?
        };

        let now = now_millis();
        let initial_summary = {
            let mut records = self.sub_agent_records.write().await;
            let rec = records
                .entry(child_tab_id.clone())
                .or_insert_with(|| SubAgentRecord {
                    sub_session_id: child_tab_id.clone(),
                    parent_tab_id: parent_tab_id.clone(),
                    agent_id: target_agent.id.clone(),
                    agent_name: target_agent.name.clone(),
                    title: title.clone(),
                    prompt_preview: prompt_preview.clone(),
                    sub_agent_mode: logical_mode.clone(),
                    applied_session_mode: applied_session_mode.clone(),
                    applied_model: applied_model.clone(),
                    depth: parent_depth + 1,
                    status: TabStatus::Running,
                    process_alive: true,
                    turn_count: 0,
                    latest_activity: None,
                    cancel_requested: false,
                    pending_permissions: Vec::new(),
                    final_response: String::new(),
                    stop_reason: None,
                    error_message: None,
                    accumulated_prompt_usage: None,
                    update_token_usage: None,
                    context_used: None,
                    context_window: None,
                    session_cost: None,
                    started_at: now,
                    updated_at: now,
                    ended_at: None,
                    settled_unreported: false,
                });
            if req.title.as_deref().is_some_and(|s| !s.trim().is_empty()) {
                rec.title = title;
            }
            rec.prompt_preview = prompt_preview;
            rec.sub_agent_mode = logical_mode;
            rec.applied_session_mode = applied_session_mode;
            rec.applied_model = applied_model;
            rec.status = TabStatus::Running;
            rec.process_alive = true;
            rec.turn_count += 1;
            rec.latest_activity = Some("starting turn".to_string());
            rec.cancel_requested = false;
            rec.pending_permissions.clear();
            rec.final_response.clear();
            rec.stop_reason = None;
            rec.error_message = None;
            rec.updated_at = now;
            rec.ended_at = None;
            rec.settled_unreported = false;
            rec.to_summary()
        };
        self.emit_sub_agent_updated(&child_tab_id).await;

        let delegate_key = req
            .client_request_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|rid| (parent_tab_id.clone(), rid.to_string()));
        if let Some(key) = &delegate_key {
            self.in_flight_delegates
                .lock()
                .await
                .insert(key.clone(), child_tab_id.clone());
        }

        if let Some(summary) = self
            .turn_changes
            .begin_turn(&child_tab_id, &req.prompt, None)
            .await
        {
            self.emit_turn_changes_updated(
                &child_tab_id,
                Some(parent_tab_id.clone()),
                &summary,
            );
        }

        let (turn_tx, mut turn_rx) = mpsc::unbounded_channel::<TurnEvent>();
        let (reply_tx, mut reply_rx) = oneshot::channel();

        if cmd_tx
            .send(AgentCommand::Prompt {
                text: effective_prompt,
                observer: Some(TurnObserver { tx: turn_tx }),
                reply: reply_tx,
            })
            .await
            .is_err()
        {
            if let Some(key) = &delegate_key {
                self.in_flight_delegates.lock().await.remove(key);
            }
            {
                let mut records = self.sub_agent_records.write().await;
                if let Some(rec) = records.get_mut(&child_tab_id) {
                    rec.status = TabStatus::Error;
                    rec.error_message = Some("Failed to send prompt to sub-agent".to_string());
                    rec.updated_at = now_millis();
                    rec.ended_at = Some(now_millis());
                    rec.settled_unreported = true;
                }
            }
            self.emit_sub_agent_updated(&child_tab_id).await;
            return Err((500, "Failed to send prompt to sub-agent".to_string()));
        }

        let mgr = Arc::clone(self);
        let child_for_task = child_tab_id.clone();
        let parent_for_task = parent_tab_id.clone();
        let max_idle_cap = collaboration.max_idle_sub_sessions;
        let auto_close = req.auto_close;
        let mut opt_stream_tx = stream_tx;

        tokio::spawn(async move {
            let mut final_response = String::new();
            let mut turn_update_usage: Option<TokenUsageBreakdown> = None;
            let mut turn_context_used: Option<u64> = None;
            let mut turn_context_window: Option<u64> = None;
            let mut turn_cost: Option<SessionCost> = None;
            let mut keepalive = tokio::time::interval(std::time::Duration::from_secs(5));
            keepalive.tick().await;
            let mut last_activity_emit_ms = 0u64;

            loop {
                tokio::select! {
                    maybe_evt = turn_rx.recv() => {
                        match maybe_evt {
                            Some(TurnEvent::TextChunk(chunk)) => {
                                final_response.push_str(&chunk);
                            }
                            Some(TurnEvent::UsageUpdate {
                                context_used,
                                context_window,
                                cost,
                                usage,
                            }) => {
                                if let Some(u) = context_used {
                                    turn_context_used = Some(u);
                                }
                                if let Some(w) = context_window {
                                    turn_context_window = Some(w);
                                }
                                if let Some(c) = cost {
                                    turn_cost = Some(c);
                                }
                                if let Some(u) = usage
                                    && !u.is_empty()
                                {
                                    turn_update_usage = Some(u);
                                }
                            }
                            Some(TurnEvent::Heartbeat(msg)) => {
                                if let Some(tx) = &opt_stream_tx {
                                    let _ = tx.send(InternalDelegateStreamItem::Heartbeat { message: msg.clone() });
                                }
                                let now = now_millis();
                                let important = msg.starts_with("tool:") || msg.starts_with("waiting");
                                let changed = {
                                    let mut records = mgr.sub_agent_records.write().await;
                                    if let Some(rec) = records.get_mut(&child_for_task) {
                                        rec.latest_activity = Some(msg);
                                        rec.updated_at = now;
                                        important || now.saturating_sub(last_activity_emit_ms) >= 300
                                    } else {
                                        false
                                    }
                                };
                                if changed {
                                    last_activity_emit_ms = now;
                                    mgr.emit_sub_agent_updated(&child_for_task).await;
                                }
                            }
                            None => {}
                        }
                    }
                    _ = async {
                        if let Some(tx) = &opt_stream_tx {
                            tx.closed().await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    }, if opt_stream_tx.is_some() => {
                        opt_stream_tx = None;
                        let _ = mgr.cancel_session(&child_for_task).await;
                    }
                    res = &mut reply_rx => {
                        while let Ok(evt) = turn_rx.try_recv() {
                            match evt {
                                TurnEvent::TextChunk(chunk) => {
                                    final_response.push_str(&chunk);
                                }
                                TurnEvent::UsageUpdate {
                                    context_used,
                                    context_window,
                                    cost,
                                    usage,
                                } => {
                                    if let Some(u) = context_used {
                                        turn_context_used = Some(u);
                                    }
                                    if let Some(w) = context_window {
                                        turn_context_window = Some(w);
                                    }
                                    if let Some(c) = cost {
                                        turn_cost = Some(c);
                                    }
                                    if let Some(u) = usage
                                        && !u.is_empty()
                                    {
                                        turn_update_usage = Some(u);
                                    }
                                }
                                TurnEvent::Heartbeat(_) => {}
                            }
                        }
                        if let Some(key) = &delegate_key {
                            mgr.in_flight_delegates.lock().await.remove(key);
                        }

                        let finish_ms = now_millis();
                        let (
                            applied_mode_now,
                            applied_model_now,
                            node_context_used,
                            node_context_window,
                            node_cost,
                            node_update_usage,
                        ) = {
                            let mut sessions = mgr.sessions.write().await;
                            if let Some(node) = sessions.get_mut(&child_for_task) {
                                node.last_active_ms = finish_ms;
                                if let Some(u) = turn_context_used {
                                    node.context_used = Some(u);
                                }
                                if let Some(w) = turn_context_window {
                                    node.context_window = Some(w);
                                }
                                if let Some(c) = &turn_cost {
                                    node.session_cost = Some(c.clone());
                                }
                                if let Some(u) = &turn_update_usage {
                                    node.update_token_usage = Some(u.clone());
                                }
                                (
                                    node.applied_session_mode.clone(),
                                    node.applied_model.clone(),
                                    node.context_used,
                                    node.context_window,
                                    node.session_cost.clone(),
                                    node.update_token_usage.clone(),
                                )
                            } else {
                                (None, None, None, None, None, None)
                            }
                        };

                        let merged_context_used = turn_context_used.or(node_context_used);
                        let merged_context_window = turn_context_window.or(node_context_window);
                        let merged_cost = turn_cost.or(node_cost);
                        let merged_update_usage = turn_update_usage.or(node_update_usage);

                        let stream_outcome = match res {
                            Ok(Ok((stop_reason, prompt_usage))) => {
                                let (status_str, effective_usage) = {
                                    let mut records = mgr.sub_agent_records.write().await;
                                    if let Some(rec) = records.get_mut(&child_for_task) {
                                        let was_cancelled = matches!(
                                            stop_reason,
                                            agent_client_protocol::v1::schema::StopReason::Cancelled
                                        ) || rec.cancel_requested;
                                        let status_str = if was_cancelled {
                                            "cancelled"
                                        } else {
                                            "completed"
                                        };
                                        rec.status = TabStatus::Idle;
                                        rec.cancel_requested = false;
                                        rec.pending_permissions.clear();
                                        rec.final_response = final_response.clone();
                                        rec.stop_reason = Some(status_str.to_string());
                                        rec.error_message = None;
                                        rec.applied_session_mode = applied_mode_now
                                            .clone()
                                            .or(rec.applied_session_mode.clone());
                                        rec.applied_model =
                                            applied_model_now.clone().or(rec.applied_model.clone());
                                        if let Some(u) = prompt_usage
                                            && !u.is_empty()
                                        {
                                            match &mut rec.accumulated_prompt_usage {
                                                Some(acc) => acc.accumulate(&u),
                                                None => rec.accumulated_prompt_usage = Some(u),
                                            }
                                        }
                                        if let Some(u) = merged_update_usage
                                            && !u.is_empty()
                                        {
                                            rec.update_token_usage = Some(u);
                                        }
                                        if let Some(u) = merged_context_used {
                                            rec.context_used = Some(u);
                                        }
                                        if let Some(w) = merged_context_window {
                                            rec.context_window = Some(w);
                                        }
                                        if let Some(c) = merged_cost {
                                            rec.session_cost = Some(c);
                                        }
                                        rec.latest_activity = Some(status_str.to_string());
                                        rec.updated_at = finish_ms;
                                        rec.ended_at = Some(finish_ms);
                                        rec.settled_unreported = true;
                                        (status_str.to_string(), rec.effective_token_usage())
                                    } else {
                                        let status_str = match stop_reason {
                                            agent_client_protocol::v1::schema::StopReason::Cancelled => "cancelled",
                                            _ => "completed",
                                        };
                                        (
                                            status_str.to_string(),
                                            prompt_usage.or(merged_update_usage),
                                        )
                                    }
                                };
                                Ok((status_str, applied_mode_now, applied_model_now, effective_usage))
                            }
                            Ok(Err(err_msg)) => {
                                {
                                    let mut records = mgr.sub_agent_records.write().await;
                                    if let Some(rec) = records.get_mut(&child_for_task) {
                                        rec.status = TabStatus::Error;
                                        rec.cancel_requested = false;
                                        rec.pending_permissions.clear();
                                        rec.final_response = final_response.clone();
                                        rec.error_message = Some(err_msg.clone());
                                        if let Some(u) = merged_update_usage
                                            && !u.is_empty()
                                        {
                                            rec.update_token_usage = Some(u);
                                        }
                                        if let Some(u) = merged_context_used {
                                            rec.context_used = Some(u);
                                        }
                                        if let Some(w) = merged_context_window {
                                            rec.context_window = Some(w);
                                        }
                                        if let Some(c) = merged_cost {
                                            rec.session_cost = Some(c);
                                        }
                                        rec.latest_activity = Some("error".to_string());
                                        rec.updated_at = finish_ms;
                                        rec.ended_at = Some(finish_ms);
                                        rec.settled_unreported = true;
                                    }
                                }
                                Err(err_msg)
                            }
                            Err(_) => {
                                let msg = "Sub-agent terminated before completing turn".to_string();
                                {
                                    let mut records = mgr.sub_agent_records.write().await;
                                    if let Some(rec) = records.get_mut(&child_for_task) {
                                        rec.status = TabStatus::Error;
                                        rec.process_alive = false;
                                        rec.cancel_requested = false;
                                        rec.pending_permissions.clear();
                                        rec.final_response = final_response.clone();
                                        rec.error_message = Some(msg.clone());
                                        rec.latest_activity = Some("terminated".to_string());
                                        rec.updated_at = finish_ms;
                                        rec.ended_at = Some(finish_ms);
                                        rec.settled_unreported = true;
                                    }
                                }
                                Err(msg)
                            }
                        };

                        if auto_close {
                            let _ = mgr
                                .close_sub_session_preserving_record(&child_for_task, "auto_closed")
                                .await;
                        } else {
                            mgr.emit_sub_agent_updated(&child_for_task).await;
                            mgr.enforce_idle_sub_session_cap(
                                &parent_for_task,
                                max_idle_cap,
                                Some(&child_for_task),
                            )
                            .await;
                        }

                        if let Some(tx) = &opt_stream_tx {
                            match stream_outcome {
                                Ok((status_str, applied_mode, applied_model, token_usage)) => {
                                    let _ = tx.send(InternalDelegateStreamItem::Result {
                                        sub_session_id: child_for_task,
                                        final_response,
                                        status: status_str,
                                        applied_session_mode: applied_mode,
                                        applied_model,
                                        token_usage,
                                    });
                                }
                                Err(message) => {
                                    let _ = tx.send(InternalDelegateStreamItem::Error { message });
                                }
                            }
                        }
                        break;
                    }
                    _ = keepalive.tick() => {
                        if let Some(tx) = &opt_stream_tx {
                            let _ = tx.send(InternalDelegateStreamItem::Heartbeat {
                                message: "sub-agent working".to_string(),
                            });
                        }
                    }
                }
            }
        });

        Ok(initial_summary)
    }

    /// Synchronous delegation returning NDJSON heartbeats and final result.
    pub async fn internal_delegate_task(
        self: &Arc<Self>,
        token: &str,
        req: InternalDelegateRequest,
    ) -> Result<mpsc::UnboundedReceiver<InternalDelegateStreamItem>, (u16, String)> {
        let (stream_tx, stream_rx) = mpsc::unbounded_channel::<InternalDelegateStreamItem>();
        self.spawn_or_reuse_and_start_turn(token, req, Some(stream_tx))
            .await?;
        Ok(stream_rx)
    }

    /// Cancel an in-flight synchronous `delegate_task` by `client_request_id`.
    pub async fn internal_cancel_delegate_request(
        &self,
        token: &str,
        client_request_id: &str,
    ) -> Result<(), (u16, String)> {
        let parent_tab_id = self.authenticate_internal_token(token).await?;
        let trimmed = client_request_id.trim().to_string();
        if trimmed.is_empty() {
            return Err((400, "client_request_id cannot be empty".to_string()));
        }
        let child_tab_id = {
            let map = self.in_flight_delegates.lock().await;
            map.get(&(parent_tab_id, trimmed)).cloned()
        };
        if let Some(cid) = child_tab_id {
            let _ = self.cancel_session(&cid).await;
        }
        Ok(())
    }

    /// Non-blocking start of a sub-agent task or follow-up turn.
    pub async fn internal_start_sub_agent(
        self: &Arc<Self>,
        token: &str,
        req: InternalDelegateRequest,
    ) -> Result<SubAgentSummary, (u16, String)> {
        self.spawn_or_reuse_and_start_turn(token, req, None).await
    }

    async fn collect_wait_snapshot(
        &self,
        parent_tab_id: &str,
        filter_ids: &[String],
        consume_settled: bool,
    ) -> Result<(Vec<SubAgentSummary>, Vec<SubAgentSummary>, Vec<SubAgentSummary>), (u16, String)> {
        let mut records = self.sub_agent_records.write().await;

        if !filter_ids.is_empty() {
            for id in filter_ids {
                match records.get(id) {
                    Some(rec) if rec.parent_tab_id == parent_tab_id => {}
                    Some(_) => {
                        return Err((
                            403,
                            format!("sub_session_id '{id}' does not belong to caller session"),
                        ));
                    }
                    None => {
                        return Err((404, format!("sub_session_id '{id}' not found")));
                    }
                }
            }
        }

        let mut matching_keys: Vec<String> = records
            .values()
            .filter(|rec| {
                rec.parent_tab_id == parent_tab_id
                    && (filter_ids.is_empty() || filter_ids.iter().any(|id| id == &rec.sub_session_id))
            })
            .map(|rec| rec.sub_session_id.clone())
            .collect();
        matching_keys.sort_by_key(|k| records.get(k).map(|r| r.started_at).unwrap_or(0));

        let mut settled = Vec::new();
        let mut waiting_approval = Vec::new();
        let mut running = Vec::new();

        for key in matching_keys {
            if let Some(rec) = records.get_mut(&key) {
                if rec.settled_unreported {
                    settled.push(rec.to_summary());
                    if consume_settled {
                        rec.settled_unreported = false;
                    }
                } else if matches!(
                    rec.status,
                    TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                ) {
                    waiting_approval.push(rec.to_summary());
                } else if matches!(rec.status, TabStatus::Starting | TabStatus::Running) {
                    running.push(rec.to_summary());
                }
            }
        }

        Ok((settled, waiting_approval, running))
    }

    /// Wait until at least one targeted sub-agent settles or awaits user approval, or timeout expires.
    pub async fn internal_wait_sub_agents(
        self: &Arc<Self>,
        token: &str,
        req: InternalWaitSubAgentsRequest,
    ) -> Result<mpsc::UnboundedReceiver<InternalDelegateStreamItem>, (u16, String)> {
        let parent_tab_id = self.authenticate_internal_token(token).await?;
        let timeout_ms = req.timeout_ms.unwrap_or(30_000).clamp(1_000, 300_000);
        let filter_ids: Vec<String> = req
            .sub_session_ids
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        // Validate ownership / existence eagerly before spawning stream.
        let (settled, waiting_approval, running) = self
            .collect_wait_snapshot(&parent_tab_id, &filter_ids, true)
            .await?;

        let (stream_tx, stream_rx) = mpsc::unbounded_channel::<InternalDelegateStreamItem>();
        if !settled.is_empty() || !waiting_approval.is_empty() || running.is_empty() {
            let _ = stream_tx.send(InternalDelegateStreamItem::WaitCompleted {
                timed_out: false,
                settled,
                waiting_approval,
                running,
            });
            return Ok(stream_rx);
        }

        let mgr = Arc::clone(self);
        let mut watch_rx = self.sub_agent_watch_tx.subscribe();
        tokio::spawn(async move {
            let deadline = tokio::time::sleep(Duration::from_millis(timeout_ms));
            tokio::pin!(deadline);
            let mut keepalive = tokio::time::interval(Duration::from_secs(5));
            keepalive.tick().await;

            loop {
                tokio::select! {
                    res = watch_rx.changed() => {
                        if res.is_err() {
                            break;
                        }
                        if let Ok((settled, waiting_approval, running)) =
                            mgr.collect_wait_snapshot(&parent_tab_id, &filter_ids, true).await
                            && (!settled.is_empty() || !waiting_approval.is_empty() || running.is_empty())
                        {
                            let _ = stream_tx.send(InternalDelegateStreamItem::WaitCompleted {
                                timed_out: false,
                                settled,
                                waiting_approval,
                                running,
                            });
                            break;
                        }
                    }
                    _ = keepalive.tick() => {
                        let (_, _, running) = mgr
                            .collect_wait_snapshot(&parent_tab_id, &filter_ids, false)
                            .await
                            .unwrap_or_default();
                        let _ = stream_tx.send(InternalDelegateStreamItem::Heartbeat {
                            message: format!("waiting on {} sub-agent(s)", running.len()),
                        });
                    }
                    _ = &mut deadline => {
                        match mgr.collect_wait_snapshot(&parent_tab_id, &filter_ids, true).await {
                            Ok((settled, waiting_approval, running)) => {
                                let timed_out = settled.is_empty() && waiting_approval.is_empty() && !running.is_empty();
                                let _ = stream_tx.send(InternalDelegateStreamItem::WaitCompleted {
                                    timed_out,
                                    settled,
                                    waiting_approval,
                                    running,
                                });
                            }
                            Err((_, msg)) => {
                                let _ = stream_tx.send(InternalDelegateStreamItem::Error { message: msg });
                            }
                        }
                        break;
                    }
                }
            }
        });

        Ok(stream_rx)
    }

    pub async fn internal_get_sub_agent(
        &self,
        token: &str,
        sub_session_id: &str,
    ) -> Result<SubAgentSummary, (u16, String)> {
        let parent_tab_id = self.authenticate_internal_token(token).await?;
        let records = self.sub_agent_records.read().await;
        let rec = records
            .get(sub_session_id)
            .ok_or((404, format!("sub_session_id '{sub_session_id}' not found")))?;
        if rec.parent_tab_id != parent_tab_id {
            return Err((
                403,
                "sub_session_id does not belong to caller session".to_string(),
            ));
        }
        Ok(rec.to_summary())
    }

    pub async fn internal_list_sub_sessions(
        &self,
        token: &str,
    ) -> Result<Vec<SubAgentCompactSummary>, (u16, String)> {
        let parent_tab_id = self.authenticate_internal_token(token).await?;
        let records = self.sub_agent_records.read().await;
        let mut items: Vec<SubAgentCompactSummary> = records
            .values()
            .filter(|rec| rec.parent_tab_id == parent_tab_id)
            .map(SubAgentRecord::to_compact_summary)
            .collect();
        items.sort_by_key(|item| item.started_at);
        Ok(items)
    }

    pub async fn internal_cancel_sub_agent(
        &self,
        token: &str,
        sub_session_id: &str,
    ) -> Result<SubAgentSummary, (u16, String)> {
        let parent_tab_id = self.authenticate_internal_token(token).await?;
        let was_active = {
            let records = self.sub_agent_records.read().await;
            let rec = records
                .get(sub_session_id)
                .ok_or((404, format!("sub_session_id '{sub_session_id}' not found")))?;
            if rec.parent_tab_id != parent_tab_id {
                return Err((
                    403,
                    "sub_session_id does not belong to caller session".to_string(),
                ));
            }
            matches!(
                rec.status,
                TabStatus::Starting
                    | TabStatus::Running
                    | TabStatus::WaitingPermission
                    | TabStatus::WaitingElicitation
            )
        };

        let mut watch_rx = self.sub_agent_watch_tx.subscribe();
        if self.sessions.read().await.contains_key(sub_session_id) {
            let _ = self.cancel_session(sub_session_id).await;
        }

        if was_active {
            let deadline = tokio::time::Instant::now() + Duration::from_millis(500);
            loop {
                let settled = {
                    let records = self.sub_agent_records.read().await;
                    records.get(sub_session_id).is_none_or(|rec| {
                        !rec.process_alive
                            || !matches!(
                                rec.status,
                                TabStatus::Starting
                                    | TabStatus::Running
                                    | TabStatus::WaitingPermission
                                    | TabStatus::WaitingElicitation
                            )
                    })
                };
                if settled {
                    break;
                }
                match tokio::time::timeout_at(deadline, watch_rx.changed()).await {
                    Ok(Ok(())) => continue,
                    _ => break,
                }
            }
        }

        self.internal_get_sub_agent(token, sub_session_id).await
    }

    pub async fn internal_close_sub_agent(
        &self,
        token: &str,
        sub_session_id: &str,
    ) -> Result<SubAgentCompactSummary, (u16, String)> {
        let parent_tab_id = self.authenticate_internal_token(token).await?;
        {
            let records = self.sub_agent_records.read().await;
            let rec = records
                .get(sub_session_id)
                .ok_or((404, format!("sub_session_id '{sub_session_id}' not found")))?;
            if rec.parent_tab_id != parent_tab_id {
                return Err((
                    403,
                    "sub_session_id does not belong to caller session".to_string(),
                ));
            }
        }
        let _ = self
            .close_sub_session_preserving_record(sub_session_id, "closed_by_parent")
            .await;
        let records = self.sub_agent_records.read().await;
        let rec = records
            .get(sub_session_id)
            .ok_or((404, format!("sub_session_id '{sub_session_id}' not found")))?;
        Ok(rec.to_compact_summary())
    }
}

struct ManagerCallbacks {
    manager: Arc<SessionManager>,
}

impl SessionCallbacks for ManagerCallbacks {
    fn on_initialized(
        &self,
        tab_id: &str,
        acp_session_id: String,
        config_options: Vec<SessionConfigOption>,
        session_modes: Option<SessionModesSnapshot>,
        origin: SessionOrigin,
        capabilities: AgentSessionCapabilities,
    ) {
        let _ = self
            .manager
            .callback_tx
            .send(ManagerCallbackMsg::Initialized {
                tab_id: tab_id.to_string(),
                acp_session_id,
                config_options,
                session_modes,
                origin,
                capabilities,
            });
    }

    fn on_status(
        &self,
        tab_id: &str,
        status: TabStatus,
        error: Option<String>,
        stop_reason: Option<String>,
        usage: Option<TokenUsageBreakdown>,
    ) {
        let _ = self.manager.callback_tx.send(ManagerCallbackMsg::Status {
            tab_id: tab_id.to_string(),
            status,
            error,
            stop_reason,
            usage,
        });
    }

    fn on_session_update(&self, tab_id: &str, raw_json: Value) {
        let _ = self
            .manager
            .callback_tx
            .send(ManagerCallbackMsg::SessionUpdate {
                tab_id: tab_id.to_string(),
                raw_json,
            });
    }

    fn on_stderr(&self, tab_id: &str, line: String) {
        let _ = self.manager.callback_tx.send(ManagerCallbackMsg::Stderr {
            tab_id: tab_id.to_string(),
            line,
        });
    }

    fn on_permission_request(
        &self,
        tab_id: &str,
        request_id: String,
        req: &RequestPermissionRequest,
        responder_tx: oneshot::Sender<RequestPermissionOutcome>,
    ) {
        let req_json = serde_json::to_value(req).unwrap_or(Value::Null);
        let _ = self
            .manager
            .callback_tx
            .send(ManagerCallbackMsg::PermissionRequest {
                tab_id: tab_id.to_string(),
                request_id,
                req_json,
                responder_tx,
            });
    }

    fn on_elicitation_request(
        &self,
        tab_id: &str,
        request_id: String,
        req: &CreateElicitationRequest,
        responder_tx: oneshot::Sender<CreateElicitationResponse>,
    ) {
        let req_json = serde_json::to_value(req).unwrap_or(Value::Null);
        let _ = self
            .manager
            .callback_tx
            .send(ManagerCallbackMsg::ElicitationRequest {
                tab_id: tab_id.to_string(),
                request_id,
                req_json,
                responder_tx,
            });
    }

    fn on_elicitation_complete(&self, tab_id: &str, notif: &CompleteElicitationNotification) {
        let raw_json = serde_json::to_value(notif).unwrap_or(Value::Null);
        let _ = self
            .manager
            .callback_tx
            .send(ManagerCallbackMsg::ElicitationComplete {
                tab_id: tab_id.to_string(),
                elicitation_id: notif.elicitation_id.to_string(),
                raw_json,
            });
    }

    fn on_connection_closed(&self, tab_id: &str, reason: Option<String>) {
        let _ = self
            .manager
            .callback_tx
            .send(ManagerCallbackMsg::ConnectionClosed {
                tab_id: tab_id.to_string(),
                reason,
            });
    }
}
