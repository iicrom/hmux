use crate::acp::client::{
    AgentCommand, SessionCallbacks, SessionInitInfo, SessionLaunchParams, SessionStartMode,
    TurnEvent, TurnObserver, delete_acp_agent_session, query_acp_agent_sessions,
    start_acp_session,
};
use crate::acp::process::{AgentProcessSpec, terminate_process_tree};
use crate::config::{
    AgentDefinition, CollaborationConfig, HubConfig, load_project_collaboration, save_global_config,
};
use crate::discovery::discover_system_proxy_env;
use crate::protocol::{
    AgentSessionCapabilities, ElicitationDecisionRequest, HistoricalSessionItem,
    InternalAgentSummary, InternalDelegateStreamItem, ListHistoricalSessionsResponse,
    LoadHistoricalSessionRequest, PermissionDecisionRequest, SessionCost, SessionOrigin,
    SessionSnapshot, TabStatus, TokenUsageBreakdown, WsEnvelope, WsEventType,
};
use agent_client_protocol::v1::schema::{
    AvailableCommand, CompleteElicitationNotification, CreateElicitationRequest,
    CreateElicitationResponse, ElicitationAcceptAction, ElicitationAction, PermissionOptionId,
    RequestPermissionOutcome, RequestPermissionRequest, SelectedPermissionOutcome,
    SessionConfigOption, SessionConfigOptionValue,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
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
    tx: oneshot::Sender<RequestPermissionOutcome>,
}

struct PendingElicitation {
    tab_id: String,
    tx: oneshot::Sender<CreateElicitationResponse>,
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
    sub_agent_mode: Option<String>,
    status: TabStatus,
    pre_wait_status: Option<TabStatus>,
    error_message: Option<String>,
    pid: Option<u32>,
    context_used: Option<u64>,
    context_window: Option<u64>,
    session_cost: Option<SessionCost>,
    token_usage: Option<TokenUsageBreakdown>,
    config_options: Vec<SessionConfigOption>,
    available_commands: Vec<AvailableCommand>,
    child: Option<Arc<Mutex<Child>>>,
    cmd_tx: Option<mpsc::Sender<AgentCommand>>,
    close_notify: Option<Arc<Notify>>,
}

impl SessionNode {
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
            call_stack: self.call_stack.clone(),
            collaboration_enabled: self.collaboration.enabled,
            sub_agent_mode: self.sub_agent_mode.clone(),
            status: self.status,
            error_message: self.error_message.clone(),
            pid: self.pid,
            context_used: self.context_used,
            context_window: self.context_window,
            session_cost: self.session_cost.clone(),
            token_usage: self.token_usage.clone(),
            config_options: self.config_options.clone(),
            available_commands: self.available_commands.clone(),
        }
    }
}

pub struct SessionManager {
    config: RwLock<HubConfig>,
    config_path: RwLock<Option<PathBuf>>,
    internal_mcp_url: RwLock<String>,
    relay_executable: RwLock<Option<PathBuf>>,
    sessions: RwLock<HashMap<String, SessionNode>>,
    token_index: RwLock<HashMap<String, String>>,
    pending_permissions: Mutex<HashMap<String, PendingPermission>>,
    pending_elicitations: Mutex<HashMap<String, PendingElicitation>>,
    event_history: RwLock<HashMap<String, VecDeque<WsEnvelope>>>,
    ws_tx: broadcast::Sender<WsEnvelope>,
    callback_tx: mpsc::UnboundedSender<ManagerCallbackMsg>,
}

enum ManagerCallbackMsg {
    Initialized {
        tab_id: String,
        acp_session_id: String,
        config_options: Vec<SessionConfigOption>,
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
        let (ws_tx, _) = broadcast::channel(1024);
        let (callback_tx, mut callback_rx) = mpsc::unbounded_channel::<ManagerCallbackMsg>();
        let manager = Arc::new(Self {
            config: RwLock::new(config),
            config_path: RwLock::new(None),
            internal_mcp_url: RwLock::new(internal_mcp_url),
            relay_executable: RwLock::new(None),
            sessions: RwLock::new(HashMap::new()),
            token_index: RwLock::new(HashMap::new()),
            pending_permissions: Mutex::new(HashMap::new()),
            pending_elicitations: Mutex::new(HashMap::new()),
            event_history: RwLock::new(HashMap::new()),
            ws_tx,
            callback_tx,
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

    async fn handle_callback_msg(&self, msg: ManagerCallbackMsg) {
        match msg {
            ManagerCallbackMsg::Initialized {
                tab_id,
                acp_session_id,
                config_options,
                origin,
                capabilities,
            } => {
                let mut sessions = self.sessions.write().await;
                if let Some(node) = sessions.get_mut(&tab_id) {
                    node.acp_session_id = Some(acp_session_id);
                    node.config_options = config_options;
                    node.origin = origin;
                    node.session_capabilities = capabilities;
                    if node.status == TabStatus::Starting {
                        node.status = TabStatus::Idle;
                    }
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
                    parent_tab_id,
                    acp_session_id,
                    title,
                    updated_at,
                    origin,
                    session_capabilities,
                    context_used,
                    context_window,
                    token_usage,
                    config_options,
                    available_commands,
                ) = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        node.status = status;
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
                        if let Some(u) = usage {
                            node.token_usage = Some(u);
                        }
                        (
                            node.parent_tab_id.clone(),
                            node.acp_session_id.clone(),
                            node.title.clone(),
                            node.updated_at.clone(),
                            node.origin,
                            node.session_capabilities.clone(),
                            node.context_used,
                            node.context_window,
                            node.token_usage.clone(),
                            node.config_options.clone(),
                            node.available_commands.clone(),
                        )
                    } else {
                        return;
                    }
                };
                self.emit_event(WsEnvelope::new(
                    WsEventType::SessionStatus,
                    tab_id,
                    parent_tab_id,
                    json!({
                        "status": status,
                        "acp_session_id": acp_session_id,
                        "title": title,
                        "updated_at": updated_at,
                        "origin": origin,
                        "session_capabilities": session_capabilities,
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
            }
            ManagerCallbackMsg::SessionUpdate { tab_id, raw_json } => {
                let parent_tab_id = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        if let Some(update) = raw_json.get("update") {
                            let update_kind =
                                update.get("sessionUpdate").and_then(|v| v.as_str());
                            if update_kind == Some("usage_update") {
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
                            } else if update_kind == Some("config_option_update")
                                && let Some(opts_val) = update.get("configOptions")
                                && let Ok(opts) = serde_json::from_value::<Vec<SessionConfigOption>>(
                                    opts_val.clone(),
                                )
                            {
                                node.config_options = opts;
                            } else if update_kind == Some("available_commands_update")
                                && let Some(cmds_val) = update.get("availableCommands")
                                && let Ok(cmds) = serde_json::from_value::<Vec<AvailableCommand>>(
                                    cmds_val.clone(),
                                )
                            {
                                node.available_commands = cmds;
                            } else if update_kind == Some("session_info_update") {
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
                        node.parent_tab_id.clone()
                    } else {
                        None
                    }
                };
                self.emit_event(WsEnvelope::new(
                    WsEventType::SessionUpdate,
                    tab_id,
                    parent_tab_id,
                    raw_json,
                ))
                .await;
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
                {
                    let mut map = self.pending_permissions.lock().await;
                    map.insert(
                        request_id.clone(),
                        PendingPermission {
                            tab_id: tab_id.clone(),
                            tx: responder_tx,
                        },
                    );
                }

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
                        (
                            node.parent_tab_id.clone(),
                            node.sub_agent_mode.as_deref() == Some("read-only"),
                        )
                    } else {
                        (None, false)
                    }
                };

                let mut payload = match req_json {
                    Value::Object(map) => map,
                    _ => serde_json::Map::new(),
                };
                payload.insert("request_id".to_string(), Value::String(request_id));
                payload.insert(
                    "is_read_only_subagent".to_string(),
                    Value::Bool(is_read_only_subagent),
                );

                self.emit_event(WsEnvelope::new(
                    WsEventType::PermissionRequested,
                    tab_id.clone(),
                    parent_tab_id.clone(),
                    Value::Object(payload),
                ))
                .await;

                self.emit_event(WsEnvelope::new(
                    WsEventType::SessionStatus,
                    tab_id,
                    parent_tab_id,
                    json!({ "status": TabStatus::WaitingPermission }),
                ))
                .await;
            }
            ManagerCallbackMsg::ElicitationRequest {
                tab_id,
                request_id,
                req_json,
                responder_tx,
            } => {
                {
                    let mut map = self.pending_elicitations.lock().await;
                    map.insert(
                        request_id.clone(),
                        PendingElicitation {
                            tab_id: tab_id.clone(),
                            tx: responder_tx,
                        },
                    );
                }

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
                        (
                            node.parent_tab_id.clone(),
                            node.sub_agent_mode.as_deref() == Some("read-only"),
                            node.status,
                        )
                    } else {
                        (None, false, TabStatus::WaitingElicitation)
                    }
                };

                let mut payload = match req_json {
                    Value::Object(map) => map,
                    _ => serde_json::Map::new(),
                };
                payload.insert("request_id".to_string(), Value::String(request_id));
                payload.insert(
                    "is_read_only_subagent".to_string(),
                    Value::Bool(is_read_only_subagent),
                );

                self.emit_event(WsEnvelope::new(
                    WsEventType::ElicitationRequested,
                    tab_id.clone(),
                    parent_tab_id.clone(),
                    Value::Object(payload),
                ))
                .await;

                self.emit_event(WsEnvelope::new(
                    WsEventType::SessionStatus,
                    tab_id,
                    parent_tab_id,
                    json!({ "status": effective_status }),
                ))
                .await;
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
                        tab_id,
                        parent_tab_id,
                        json!({
                            "status": status,
                            "error_message": reason,
                        }),
                    ))
                    .await;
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
        *self.config_path.write().await = path;
    }

    pub async fn list_agents(&self) -> Vec<AgentDefinition> {
        self.config.read().await.agents.clone()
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
        Ok(())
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
                return res.map_err(|err_msg| anyhow::anyhow!("{err_msg}"));
            }
        }

        let spec = self.build_standalone_agent_process_spec(&agent, None);
        delete_acp_agent_session(spec, trimmed_sid.to_string()).await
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

        let collaboration = load_project_collaboration(&req.cwd)?;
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
        )
        .await
    }

    /// Create a new root (`depth = 0`) session.
    pub async fn create_root_session(
        self: &Arc<Self>,
        agent_id: &str,
        cwd: PathBuf,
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
        let collaboration = load_project_collaboration(&cwd)?;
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
            cwd,
            acp_session_id: initial_acp_session_id,
            title: initial_title,
            updated_at: initial_updated_at,
            origin: initial_origin,
            session_capabilities: AgentSessionCapabilities::default(),
            depth,
            call_stack,
            session_token: session_token.clone(),
            collaboration,
            sub_agent_mode,
            status: TabStatus::Starting,
            pre_wait_status: None,
            error_message: None,
            pid: handle.pid,
            context_used: None,
            context_window: agent.context_window,
            session_cost: None,
            token_usage: None,
            config_options: Vec::new(),
            available_commands: Vec::new(),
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

        self.emit_event(WsEnvelope::new(
            WsEventType::SessionCreated,
            tab_id.clone(),
            parent_tab_id.clone(),
            serde_json::to_value(&initial_snapshot).unwrap_or(Value::Null),
        ))
        .await;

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
                origin,
                capabilities,
            }))) => {
                let snapshot = {
                    let mut sessions = self.sessions.write().await;
                    let node = sessions
                        .get_mut(&tab_id)
                        .context("Session disappeared during startup")?;
                    node.acp_session_id = Some(acp_session_id);
                    node.config_options = config_options;
                    node.origin = origin;
                    node.session_capabilities = capabilities;
                    if node.status == TabStatus::Starting {
                        node.status = TabStatus::Idle;
                    }
                    node.snapshot()
                };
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
                            origin,
                            capabilities,
                        })) => {
                            let mut sessions = mgr.sessions.write().await;
                            if let Some(node) = sessions.get_mut(&tab_bg) {
                                node.acp_session_id = Some(acp_session_id);
                                node.config_options = config_options;
                                node.origin = origin;
                                node.session_capabilities = capabilities;
                                if node.status == TabStatus::Starting {
                                    node.status = TabStatus::Idle;
                                }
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
        value: SessionConfigOptionValue,
    ) -> Result<Vec<SessionConfigOption>> {
        let cmd_tx = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            if node.status == TabStatus::Closed || node.status == TabStatus::Error {
                bail!("Session '{tab_id}' is not active ({:?})", node.status);
            }
            node.cmd_tx
                .clone()
                .context("Session command channel not ready")?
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

        let parent_tab_id = {
            let mut sessions = self.sessions.write().await;
            if let Some(node) = sessions.get_mut(tab_id) {
                node.config_options = updated.clone();
                node.parent_tab_id.clone()
            } else {
                None
            }
        };

        self.emit_event(WsEnvelope::new(
            WsEventType::SessionUpdate,
            tab_id,
            parent_tab_id,
            json!({
                "update": {
                    "sessionUpdate": "config_option_update",
                    "configOptions": updated,
                }
            }),
        ))
        .await;

        Ok(updated)
    }

    /// Resolve a pending `session/request_permission` request.
    pub async fn resolve_permission(
        &self,
        request_id: &str,
        decision: PermissionDecisionRequest,
    ) -> Result<()> {
        let pending = {
            let mut map = self.pending_permissions.lock().await;
            map.remove(request_id).with_context(|| {
                format!("Permission request '{request_id}' not found or already resolved")
            })?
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
            }),
        ))
        .await;

        if let Some(next_status) = updated_status {
            self.emit_event(WsEnvelope::new(
                WsEventType::SessionStatus,
                pending.tab_id,
                parent_tab_id,
                json!({ "status": next_status }),
            ))
            .await;
        }

        Ok(())
    }

    /// Resolve a pending `elicitation/create` request (`accept`, `decline`, or `cancel`).
    pub async fn resolve_elicitation(
        &self,
        request_id: &str,
        decision: ElicitationDecisionRequest,
    ) -> Result<()> {
        let pending = {
            let mut map = self.pending_elicitations.lock().await;
            map.remove(request_id).with_context(|| {
                format!("Elicitation request '{request_id}' not found or already resolved")
            })?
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
            }),
        ))
        .await;

        if let Some(next_status) = updated_status {
            self.emit_event(WsEnvelope::new(
                WsEventType::SessionStatus,
                pending.tab_id,
                parent_tab_id,
                json!({ "status": next_status }),
            ))
            .await;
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
        let cancelled_items: Vec<(String, PendingPermission)> = {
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
            out
        };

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
                }),
            ))
            .await;
        }
    }

    async fn cancel_pending_elicitations_for_tabs(&self, tab_ids: &[String]) {
        let cancelled_items: Vec<(String, PendingElicitation)> = {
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
            out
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

        let cmd_txs: Vec<mpsc::Sender<AgentCommand>> = {
            let sessions = self.sessions.read().await;
            subtree
                .iter()
                .filter_map(|id| sessions.get(id).and_then(|n| n.cmd_tx.clone()))
                .collect()
        };

        for tx in cmd_txs {
            let _ = tx.send(AgentCommand::Cancel).await;
        }
        Ok(())
    }

    /// Cascade close `tab_id` and all descendant sessions, killing process groups.
    pub async fn close_session(&self, tab_id: &str) -> Result<()> {
        let mut subtree = self
            .collect_subtree_ids(tab_id)
            .await
            .with_context(|| format!("Session '{tab_id}' not found"))?;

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
                json!({ "reason": "closed_by_user" }),
            ));
        }

        Ok(())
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

    /// Layer-2 authoritative lookup by `X-Hub-Token`: list allowed sub-agents for the caller session.
    pub async fn internal_list_agents(
        &self,
        token: &str,
    ) -> Result<Vec<InternalAgentSummary>, (u16, String)> {
        let tab_id = self
            .token_index
            .read()
            .await
            .get(token)
            .cloned()
            .ok_or((401, "Invalid or expired session token".to_string()))?;

        let (agent_id, depth, call_stack, collaboration) = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(&tab_id)
                .ok_or((401, "Session no longer exists".to_string()))?;
            (
                node.agent_id.clone(),
                node.depth,
                node.call_stack.clone(),
                node.collaboration.clone(),
            )
        };

        if !collaboration.enabled || depth >= collaboration.max_depth {
            return Ok(Vec::new());
        }

        let cfg = self.config.read().await;
        let allowed = collaboration.allowed_agents_for(&agent_id, &cfg.agents, &call_stack);
        Ok(allowed
            .into_iter()
            .map(|a| InternalAgentSummary {
                id: a.id.clone(),
                name: a.name.clone(),
                description: a.description.clone(),
            })
            .collect())
    }

    /// Layer-2 authoritative validation and delegation execution, returning a streaming channel
    /// of heartbeat and final result items.
    pub async fn internal_delegate_task(
        self: &Arc<Self>,
        token: &str,
        target_agent_id: String,
        prompt: String,
        sub_session_id: Option<String>,
    ) -> Result<mpsc::UnboundedReceiver<InternalDelegateStreamItem>, (u16, String)> {
        let parent_tab_id = self
            .token_index
            .read()
            .await
            .get(token)
            .cloned()
            .ok_or((401, "Invalid or expired session token".to_string()))?;

        let (
            parent_agent_id,
            parent_cwd,
            parent_depth,
            parent_call_stack,
            collaboration,
            active_children_count,
        ) = {
            let sessions = self.sessions.read().await;
            let parent = sessions
                .get(&parent_tab_id)
                .ok_or((401, "Caller session no longer exists".to_string()))?;
            let active_children = parent
                .child_tab_ids
                .iter()
                .filter(|cid| {
                    sessions
                        .get(*cid)
                        .map(|c| c.status != TabStatus::Closed)
                        .unwrap_or(false)
                })
                .count();
            (
                parent.agent_id.clone(),
                parent.cwd.clone(),
                parent.depth,
                parent.call_stack.clone(),
                parent.collaboration.clone(),
                active_children,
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

        {
            let cfg = self.config.read().await;
            if !collaboration.is_sub_agent_allowed(
                &parent_agent_id,
                &target_agent_id,
                &cfg.agents,
                &parent_call_stack,
            ) {
                return Err((
                    403,
                    format!(
                        "Sub-agent '{target_agent_id}' is not allowed (not in allowedSubAgents or already in call_stack)"
                    ),
                ));
            }
        }

        let is_new_child = sub_session_id.is_none();
        if is_new_child && active_children_count >= collaboration.max_fan_out {
            return Err((
                429,
                format!(
                    "maxFanOut limit reached ({} active sub-agents >= maxFanOut={})",
                    active_children_count, collaboration.max_fan_out
                ),
            ));
        }

        let child_tab_id = if let Some(existing_id) = sub_session_id {
            let sessions = self.sessions.read().await;
            let child = sessions
                .get(&existing_id)
                .ok_or((404, format!("sub_session_id '{existing_id}' not found")))?;
            if child.parent_tab_id.as_deref() != Some(&parent_tab_id) {
                return Err((
                    403,
                    "sub_session_id does not belong to caller session".to_string(),
                ));
            }
            if child.agent_id != target_agent_id {
                return Err((
                    400,
                    format!(
                        "sub_session_id '{existing_id}' belongs to agent '{}', not '{target_agent_id}'",
                        child.agent_id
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
            existing_id
        } else {
            let mut child_collab = collaboration.clone();
            child_collab.enabled = false;
            let child_snap = self
                .create_session_internal(
                    &target_agent_id,
                    parent_cwd,
                    SessionStartMode::New,
                    None,
                    None,
                    Some(parent_tab_id.clone()),
                    parent_depth + 1,
                    parent_call_stack,
                    child_collab,
                    Some(collaboration.sub_agent_mode.clone()),
                )
                .await
                .map_err(|e| {
                    (
                        500,
                        format!("Failed to spawn sub-agent '{target_agent_id}': {e}"),
                    )
                })?;
            child_snap.tab_id
        };

        let effective_prompt = if is_new_child && collaboration.sub_agent_mode == "read-only" {
            format!(
                "[Read-Only Sub-Agent Mode] You are operating as a read-only sub-agent. Inspect, analyze, and report only. Do NOT modify files, write patches, or execute state-mutating commands.\n\n{prompt}"
            )
        } else {
            prompt
        };

        let cmd_tx = {
            let sessions = self.sessions.read().await;
            sessions
                .get(&child_tab_id)
                .and_then(|c| c.cmd_tx.clone())
                .ok_or((500, "Sub-agent command channel unavailable".to_string()))?
        };

        let (stream_tx, stream_rx) = mpsc::unbounded_channel::<InternalDelegateStreamItem>();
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
            return Err((500, "Failed to send prompt to sub-agent".to_string()));
        }

        tokio::spawn(async move {
            let mut final_response = String::new();
            let mut keepalive = tokio::time::interval(std::time::Duration::from_secs(5));
            keepalive.tick().await;

            loop {
                tokio::select! {
                    maybe_evt = turn_rx.recv() => {
                        match maybe_evt {
                            Some(TurnEvent::TextChunk(chunk)) => {
                                final_response.push_str(&chunk);
                            }
                            Some(TurnEvent::Heartbeat(msg)) => {
                                let _ = stream_tx.send(InternalDelegateStreamItem::Heartbeat { message: msg });
                            }
                            None => {}
                        }
                    }
                    res = &mut reply_rx => {
                        // Drain any remaining buffered text chunks before emitting Result.
                        while let Ok(evt) = turn_rx.try_recv() {
                            if let TurnEvent::TextChunk(chunk) = evt {
                                final_response.push_str(&chunk);
                            }
                        }
                        match res {
                            Ok(Ok(stop_reason)) => {
                                let status_str = match stop_reason {
                                    agent_client_protocol::v1::schema::StopReason::Cancelled => "cancelled",
                                    _ => "completed",
                                };
                                let _ = stream_tx.send(InternalDelegateStreamItem::Result {
                                    sub_session_id: child_tab_id,
                                    final_response,
                                    status: status_str.to_string(),
                                });
                            }
                            Ok(Err(err_msg)) => {
                                let _ = stream_tx.send(InternalDelegateStreamItem::Error { message: err_msg });
                            }
                            Err(_) => {
                                let _ = stream_tx.send(InternalDelegateStreamItem::Error {
                                    message: "Sub-agent terminated before completing turn".to_string(),
                                });
                            }
                        }
                        break;
                    }
                    _ = keepalive.tick() => {
                        let _ = stream_tx.send(InternalDelegateStreamItem::Heartbeat {
                            message: "sub-agent working".to_string(),
                        });
                    }
                }
            }
        });

        Ok(stream_rx)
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
