use crate::acp::client::{
    AgentCommand, SessionCallbacks, SessionLaunchParams, TurnEvent, TurnObserver, start_acp_session,
};
use crate::acp::process::{AgentProcessSpec, terminate_process_tree};
use crate::config::{
    AgentDefinition, CollaborationConfig, HubConfig, load_project_collaboration,
};
use crate::discovery::{
    discover_running_agents, discover_system_proxy_env, extract_user_request_text,
    merge_discovered_installed_agents, resolve_agy_session_metadata,
};
use crate::protocol::{
    AttachDiscoveredAgentRequest, DiscoveredRunningAgent, InternalAgentSummary,
    InternalDelegateStreamItem, PermissionDecisionRequest, SessionSnapshot, TabStatus, WsEnvelope,
    WsEventType,
};
use agent_client_protocol::v1::schema::{
    PermissionOptionId, RequestPermissionOutcome, RequestPermissionRequest,
    SelectedPermissionOutcome, SessionNotification,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Child;
use tokio::sync::{Mutex, Notify, RwLock, broadcast, mpsc, oneshot};

const MAX_EVENT_HISTORY_PER_TAB: usize = 2000;

struct PendingPermission {
    tab_id: String,
    tx: oneshot::Sender<RequestPermissionOutcome>,
}

struct SessionNode {
    tab_id: String,
    parent_tab_id: Option<String>,
    child_tab_ids: Vec<String>,
    agent_id: String,
    agent_name: String,
    cwd: PathBuf,
    acp_session_id: Option<String>,
    depth: u8,
    call_stack: Vec<String>,
    session_token: String,
    collaboration: CollaborationConfig,
    sub_agent_mode: Option<String>,
    status: TabStatus,
    error_message: Option<String>,
    pid: Option<u32>,
    is_external: bool,
    title: Option<String>,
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
            depth: self.depth,
            call_stack: self.call_stack.clone(),
            collaboration_enabled: self.collaboration.enabled,
            sub_agent_mode: self.sub_agent_mode.clone(),
            status: self.status,
            error_message: self.error_message.clone(),
            pid: self.pid,
            is_external: self.is_external,
            title: self.title.clone(),
        }
    }
}

pub struct SessionManager {
    config: RwLock<HubConfig>,
    internal_mcp_url: RwLock<String>,
    relay_executable: RwLock<Option<PathBuf>>,
    sessions: RwLock<HashMap<String, SessionNode>>,
    token_index: RwLock<HashMap<String, String>>,
    pending_permissions: Mutex<HashMap<String, PendingPermission>>,
    event_history: RwLock<HashMap<String, VecDeque<WsEnvelope>>>,
    ws_tx: broadcast::Sender<WsEnvelope>,
    callback_tx: mpsc::UnboundedSender<ManagerCallbackMsg>,
}

enum ManagerCallbackMsg {
    Initialized {
        tab_id: String,
        acp_session_id: String,
    },
    Status {
        tab_id: String,
        status: TabStatus,
        error: Option<String>,
        stop_reason: Option<String>,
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
    ConnectionClosed {
        tab_id: String,
        reason: Option<String>,
    },
}

impl SessionManager {
    pub fn new(mut config: HubConfig, internal_mcp_url: String) -> Arc<Self> {
        config.agents = merge_discovered_installed_agents(&config.agents);
        let (ws_tx, _) = broadcast::channel(1024);
        let (callback_tx, mut callback_rx) = mpsc::unbounded_channel::<ManagerCallbackMsg>();
        let manager = Arc::new(Self {
            config: RwLock::new(config),
            internal_mcp_url: RwLock::new(internal_mcp_url),
            relay_executable: RwLock::new(None),
            sessions: RwLock::new(HashMap::new()),
            token_index: RwLock::new(HashMap::new()),
            pending_permissions: Mutex::new(HashMap::new()),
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
            } => {
                let mut sessions = self.sessions.write().await;
                if let Some(node) = sessions.get_mut(&tab_id) {
                    node.acp_session_id = Some(acp_session_id);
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
            } => {
                let (parent_tab_id, acp_session_id) = {
                    let mut sessions = self.sessions.write().await;
                    if let Some(node) = sessions.get_mut(&tab_id) {
                        node.status = status;
                        if error.is_some() {
                            node.error_message = error.clone();
                        } else if status != TabStatus::Error {
                            node.error_message = None;
                        }
                        (node.parent_tab_id.clone(), node.acp_session_id.clone())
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
                        "error_message": error,
                        "stop_reason": stop_reason,
                    }),
                ))
                .await;
            }
            ManagerCallbackMsg::SessionUpdate { tab_id, raw_json } => {
                let parent_tab_id = self
                    .sessions
                    .read()
                    .await
                    .get(&tab_id)
                    .and_then(|n| n.parent_tab_id.clone());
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
            ManagerCallbackMsg::ConnectionClosed { tab_id, reason } => {
                let exists = self.sessions.read().await.contains_key(&tab_id);
                if !exists {
                    return;
                }
                self.cancel_pending_permissions_for_tabs(std::slice::from_ref(&tab_id))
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

    pub async fn list_agents(&self) -> Vec<AgentDefinition> {
        self.config.read().await.agents.clone()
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

    /// Create a new root (`depth = 0`) session.
    pub async fn create_root_session(
        self: &Arc<Self>,
        agent_id: &str,
        cwd: PathBuf,
    ) -> Result<SessionSnapshot> {
        if !cwd.is_absolute() {
            bail!("Working directory '{}' must be an absolute path", cwd.display());
        }
        if !cwd.exists() || !cwd.is_dir() {
            bail!("Working directory '{}' does not exist or is not a directory", cwd.display());
        }
        let collaboration = load_project_collaboration(&cwd)?;
        self.create_session_internal(agent_id, cwd, None, 0, vec![], collaboration, None)
            .await
    }

    async fn create_session_internal(
        self: &Arc<Self>,
        agent_id: &str,
        cwd: PathBuf,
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
        let session_token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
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

        let node = SessionNode {
            tab_id: tab_id.clone(),
            parent_tab_id: parent_tab_id.clone(),
            child_tab_ids: Vec::new(),
            agent_id: agent.id.clone(),
            agent_name: agent.name.clone(),
            cwd,
            acp_session_id: None,
            depth,
            call_stack,
            session_token: session_token.clone(),
            collaboration,
            sub_agent_mode,
            status: TabStatus::Starting,
            error_message: None,
            pid: handle.pid,
            is_external: false,
            title: None,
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

        // Step 2: Wait up to a short initial grace window for fast ACP agents (e.g. mock agents
        // or fast local binaries). If the agent takes longer (e.g. `agy acp` booting its language
        // server), return the `Starting` snapshot immediately for root sessions so the UI modal
        // never hangs, while the ACP handshake completes asynchronously in the background.
        let wait_budget = if depth == 0 {
            Duration::from_millis(600)
        } else {
            Duration::from_secs(45)
        };

        match tokio::time::timeout(wait_budget, &mut init_rx).await {
            Ok(Ok(Ok(acp_session_id))) => {
                let snapshot = {
                    let mut sessions = self.sessions.write().await;
                    let node = sessions
                        .get_mut(&tab_id)
                        .context("Session disappeared during startup")?;
                    node.acp_session_id = Some(acp_session_id);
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
                        Ok(Ok(acp_session_id)) => {
                            let mut sessions = mgr.sessions.write().await;
                            if let Some(node) = sessions.get_mut(&tab_bg) {
                                node.acp_session_id = Some(acp_session_id);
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
            if !node.is_external || node.child.is_some() {
                terminate_process_tree(node.pid, node.child).await;
            }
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
    /// If the session is an attached external session without an active ACP child worker yet,
    /// lazily spawns a companion ACP session in the same working directory.
    pub async fn send_prompt(self: &Arc<Self>, tab_id: &str, text: String) -> Result<()> {
        let need_companion_worker = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            match node.status {
                TabStatus::Idle | TabStatus::Starting => {}
                other => {
                    bail!("Session '{tab_id}' is currently {other:?} and cannot accept a prompt");
                }
            }
            node.cmd_tx.is_none() && node.is_external
        };

        if need_companion_worker {
            self.ensure_companion_acp_worker(tab_id).await?;
        }

        let cmd_tx = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            node.cmd_tx
                .clone()
                .context("Session command channel not ready")?
        };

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

    async fn ensure_companion_acp_worker(self: &Arc<Self>, tab_id: &str) -> Result<()> {
        let (agent_id, cwd, depth, call_stack, collaboration, session_token) = {
            let sessions = self.sessions.read().await;
            let node = sessions
                .get(tab_id)
                .with_context(|| format!("Session '{tab_id}' not found"))?;
            (
                node.agent_id.clone(),
                node.cwd.clone(),
                node.depth,
                node.call_stack.clone(),
                node.collaboration.clone(),
                node.session_token.clone(),
            )
        };

        let agent = {
            let cfg = self.config.read().await;
            cfg.find_agent(&agent_id)
                .cloned()
                .with_context(|| format!("Unknown agent '{agent_id}'"))?
        };

        let internal_url = self.internal_mcp_url.read().await.clone();
        let relay_executable = self.relay_executable.read().await.clone();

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

        let launch_params = SessionLaunchParams {
            tab_id: tab_id.to_string(),
            process_spec: AgentProcessSpec {
                agent_id: agent.id.clone(),
                command: agent.command.clone(),
                args: agent.args.clone(),
                env,
                cwd: cwd.clone(),
            },
            cwd,
            depth,
            max_depth: collaboration.max_depth,
            call_stack,
            collaboration_enabled: collaboration.enabled,
            internal_mcp_url: internal_url,
            session_token,
            relay_executable,
        };

        let callbacks: Arc<dyn SessionCallbacks> = Arc::new(ManagerCallbacks {
            manager: Arc::clone(self),
        });

        let handle = start_acp_session(launch_params, callbacks).await?;
        let mut sessions = self.sessions.write().await;
        if let Some(node) = sessions.get_mut(tab_id) {
            node.child = Some(handle.child);
            node.cmd_tx = Some(handle.cmd_tx);
            node.close_notify = Some(handle.close_notify);
        }
        Ok(())
    }

    /// Resolve a pending `session/request_permission` request.
    pub async fn resolve_permission(
        &self,
        request_id: &str,
        decision: PermissionDecisionRequest,
    ) -> Result<()> {
        let pending = {
            let mut map = self.pending_permissions.lock().await;
            map.remove(request_id)
                .with_context(|| format!("Permission request '{request_id}' not found or already resolved"))?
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

        let still_waiting = {
            let map = self.pending_permissions.lock().await;
            map.values().any(|p| p.tab_id == pending.tab_id)
        };

        let parent_tab_id = {
            let mut sessions = self.sessions.write().await;
            if let Some(node) = sessions.get_mut(&pending.tab_id) {
                if !still_waiting && node.status == TabStatus::WaitingPermission {
                    node.status = TabStatus::Running;
                }
                node.parent_tab_id.clone()
            } else {
                None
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

        if !still_waiting {
            self.emit_event(WsEnvelope::new(
                WsEventType::SessionStatus,
                pending.tab_id,
                parent_tab_id,
                json!({ "status": TabStatus::Running }),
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

    /// Cascade cancel `tab_id` and all descendant child sessions.
    pub async fn cancel_session(&self, tab_id: &str) -> Result<()> {
        let subtree = self
            .collect_subtree_ids(tab_id)
            .await
            .with_context(|| format!("Session '{tab_id}' not found"))?;

        self.cancel_pending_permissions_for_tabs(&subtree).await;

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
            // Do not kill external user-launched processes unless we spawned a child handle.
            if !node.is_external || node.child.is_some() {
                let pid_to_kill = if node.is_external { None } else { node.pid };
                terminate_process_tree(pid_to_kill, node.child).await;
            }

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

    /// Discover ACP / Coding Agent processes currently running on the host system.
    pub async fn discover_running_system_agents(&self) -> Vec<DiscoveredRunningAgent> {
        let registered = self.list_agents().await;
        let (managed_pids, attached_sessions) = {
            let sessions = self.sessions.read().await;
            let mut managed = HashSet::new();
            let mut attached = Vec::new();
            for node in sessions.values() {
                if !node.is_external
                    && let Some(pid) = node.pid
                {
                    managed.insert(pid);
                }
                if node.is_external {
                    attached.push((
                        node.tab_id.clone(),
                        node.pid,
                        node.acp_session_id.clone(),
                    ));
                }
            }
            (managed, attached)
        };

        discover_running_agents(&registered, &managed_pids, &attached_sessions)
    }

    /// Attach a discovered running system agent process into Hmux as a live monitored session tab.
    pub async fn attach_discovered_agent(
        self: &Arc<Self>,
        req: AttachDiscoveredAgentRequest,
    ) -> Result<SessionSnapshot> {
        // If already attached by PID or acp_session_id, return existing tab snapshot
        {
            let sessions = self.sessions.read().await;
            for node in sessions.values() {
                if node.is_external
                    && (node.pid == Some(req.pid)
                        || (req.acp_session_id.is_some() && node.acp_session_id == req.acp_session_id))
                {
                    return Ok(node.snapshot());
                }
            }
        }

        let agent_name = {
            let cfg = self.config.read().await;
            cfg.find_agent(&req.agent_id)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| match req.agent_id.as_str() {
                    "agy" => "Antigravity CLI".to_string(),
                    "opencode" => "OpenCode CLI".to_string(),
                    "claude" => "Claude Code".to_string(),
                    "codex" => "Codex CLI".to_string(),
                    other => other.to_string(),
                })
        };

        let cwd = if req.cwd.is_absolute() && req.cwd.is_dir() {
            req.cwd
        } else {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
        };

        let collaboration = load_project_collaboration(&cwd).unwrap_or_default();
        let tab_id = uuid::Uuid::new_v4().to_string();
        let session_token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );

        let (resolved_title, transcript_path) = match req.acp_session_id.as_deref() {
            Some(sid) if req.agent_id == "agy" => resolve_agy_session_metadata(sid, Some(&cwd)),
            _ => (None, None),
        };
        let title = req.title.or(resolved_title);

        let close_notify = Arc::new(Notify::new());
        let node = SessionNode {
            tab_id: tab_id.clone(),
            parent_tab_id: None,
            child_tab_ids: Vec::new(),
            agent_id: req.agent_id.clone(),
            agent_name,
            cwd: cwd.clone(),
            acp_session_id: req.acp_session_id.clone(),
            depth: 0,
            call_stack: vec![req.agent_id.clone()],
            session_token: session_token.clone(),
            collaboration,
            sub_agent_mode: None,
            status: TabStatus::Idle,
            error_message: None,
            pid: Some(req.pid),
            is_external: true,
            title,
            child: None,
            cmd_tx: None,
            close_notify: Some(close_notify.clone()),
        };
        let snapshot = node.snapshot();

        self.sessions.write().await.insert(tab_id.clone(), node);
        self.token_index
            .write()
            .await
            .insert(session_token, tab_id.clone());

        self.emit_event(WsEnvelope::new(
            WsEventType::SessionCreated,
            tab_id.clone(),
            None,
            serde_json::to_value(&snapshot).unwrap_or(Value::Null),
        ))
        .await;

        let sid_watch = req
            .acp_session_id
            .clone()
            .unwrap_or_else(|| format!("pid-{}", req.pid));

        // Pre-populate initial transcript lines synchronously before returning so
        // immediate `/api/sessions/:id/events` hydration sees the full history right away.
        let mut initial_processed = 0usize;
        if let Some(ref path) = transcript_path
            && let Ok(raw) = tokio::fs::read_to_string(path).await
        {
            let lines: Vec<&str> = raw.lines().collect();
            for line in &lines {
                self.emit_transcript_line_as_acp(&tab_id, &sid_watch, line)
                    .await;
            }
            initial_processed = lines.len();
        }

        // Spawn a background follower task for live transcript tailing & external PID monitoring
        let mgr = Arc::clone(self);
        let tab_watch = tab_id.clone();
        let ext_pid = req.pid;
        tokio::spawn(async move {
            mgr.follow_external_agent(
                tab_watch,
                ext_pid,
                sid_watch,
                transcript_path,
                initial_processed,
                close_notify,
            )
            .await;
        });

        Ok(snapshot)
    }

    async fn follow_external_agent(
        &self,
        tab_id: String,
        ext_pid: u32,
        session_id: String,
        transcript_path: Option<PathBuf>,
        mut processed_lines: usize,
        close_notify: Arc<Notify>,
    ) {
        let mut ticker = tokio::time::interval(Duration::from_millis(1200));

        loop {
            tokio::select! {
                _ = close_notify.notified() => {
                    break;
                }
                _ = ticker.tick() => {
                    if !self.sessions.read().await.contains_key(&tab_id) {
                        break;
                    }

                    // Stream any new transcript steps from `transcript.jsonl`
                    if let Some(ref path) = transcript_path
                        && let Ok(raw) = tokio::fs::read_to_string(path).await
                    {
                        let lines: Vec<&str> = raw.lines().collect();
                        if lines.len() > processed_lines {
                            for line in &lines[processed_lines..] {
                                self.emit_transcript_line_as_acp(&tab_id, &session_id, line).await;
                            }
                            processed_lines = lines.len();
                        }
                    }

                    // Check if external process is still alive
                    #[cfg(unix)]
                    {
                        if let Some(p) = rustix::process::Pid::from_raw(ext_pid.cast_signed())
                            && rustix::process::test_kill_process(p).is_err()
                        {
                            let _ = self.callback_tx.send(ManagerCallbackMsg::Stderr {
                                tab_id: tab_id.clone(),
                                line: format!("[Hmux Discovery] 外部 Agent 进程 (PID {ext_pid}) 已退出"),
                            });
                            break;
                        }
                    }
                }
            }
        }
    }

    async fn emit_transcript_line_as_acp(&self, tab_id: &str, session_id: &str, line: &str) {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let step_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let step_idx = val.get("step_index").and_then(|v| v.as_u64()).unwrap_or(0);

        match step_type {
            "USER_INPUT" => {
                if let Some(content) = val.get("content").and_then(|v| v.as_str()) {
                    let clean_text = extract_user_request_text(content);
                    if !clean_text.is_empty() {
                        self.emit_event(WsEnvelope::new(
                            WsEventType::SessionUpdate,
                            tab_id.to_string(),
                            None,
                            json!({
                                "sessionId": session_id,
                                "update": {
                                    "sessionUpdate": "user_message_chunk",
                                    "content": {
                                        "type": "text",
                                        "text": clean_text,
                                    }
                                }
                            }),
                        ))
                        .await;
                    }
                }
            }
            "PLANNER_RESPONSE" => {
                if let Some(thinking) = val.get("thinking").and_then(|v| v.as_str())
                    && !thinking.trim().is_empty()
                {
                    self.emit_event(WsEnvelope::new(
                        WsEventType::SessionUpdate,
                        tab_id.to_string(),
                        None,
                        json!({
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "agent_thought_chunk",
                                "content": {
                                    "type": "text",
                                    "text": format!("{}\n", thinking.trim()),
                                }
                            }
                        }),
                    ))
                    .await;
                }

                if let Some(tool_calls) = val.get("tool_calls").and_then(|v| v.as_array()) {
                    for (idx, tc) in tool_calls.iter().enumerate() {
                        let name = tc.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        let args = tc.get("args").cloned().unwrap_or(Value::Null);
                        let summary = args
                            .get("toolSummary")
                            .and_then(|v| v.as_str())
                            .map(|s| s.trim_matches('"'))
                            .unwrap_or(name);
                        self.emit_event(WsEnvelope::new(
                            WsEventType::SessionUpdate,
                            tab_id.to_string(),
                            None,
                            json!({
                                "sessionId": session_id,
                                "update": {
                                    "sessionUpdate": "tool_call",
                                    "toolCallId": format!("ext-tc-{step_idx}-{idx}"),
                                    "title": format!("{name}: {summary}"),
                                    "name": name,
                                    "kind": name,
                                    "status": "completed",
                                    "rawInput": args,
                                }
                            }),
                        ))
                        .await;
                    }
                }

                if let Some(content) = val.get("content").and_then(|v| v.as_str())
                    && !content.trim().is_empty()
                {
                    self.emit_event(WsEnvelope::new(
                        WsEventType::SessionUpdate,
                        tab_id.to_string(),
                        None,
                        json!({
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "agent_message_chunk",
                                "content": {
                                    "type": "text",
                                    "text": format!("{}\n", content.trim()),
                                }
                            }
                        }),
                    ))
                    .await;
                }
            }
            _ => {}
        }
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
    pub async fn internal_list_agents(&self, token: &str) -> Result<Vec<InternalAgentSummary>, (u16, String)> {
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

        let (parent_agent_id, parent_cwd, parent_depth, parent_call_stack, collaboration, active_children_count) = {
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
            return Err((403, "Collaboration is not enabled for this project".to_string()));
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
                return Err((403, "sub_session_id does not belong to caller session".to_string()));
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
                    format!("sub_session_id '{existing_id}' is busy ({:?})", child.status),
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
                    Some(parent_tab_id.clone()),
                    parent_depth + 1,
                    parent_call_stack,
                    child_collab,
                    Some(collaboration.sub_agent_mode.clone()),
                )
                .await
                .map_err(|e| (500, format!("Failed to spawn sub-agent '{target_agent_id}': {e}")))?;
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
    fn on_initialized(&self, tab_id: &str, acp_session_id: String) {
        let _ = self
            .manager
            .callback_tx
            .send(ManagerCallbackMsg::Initialized {
                tab_id: tab_id.to_string(),
                acp_session_id,
            });
    }

    fn on_status(
        &self,
        tab_id: &str,
        status: TabStatus,
        error: Option<String>,
        stop_reason: Option<String>,
    ) {
        let _ = self.manager.callback_tx.send(ManagerCallbackMsg::Status {
            tab_id: tab_id.to_string(),
            status,
            error,
            stop_reason,
        });
    }

    fn on_session_update(&self, tab_id: &str, _notif: &SessionNotification, raw_json: Value) {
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
