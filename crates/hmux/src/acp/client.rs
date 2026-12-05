use crate::acp::process::{AgentProcessSpec, spawn_agent_process, terminate_process_tree};
use crate::protocol::{
    AgentSessionCapabilities, SessionCost, SessionModeInfo, SessionModesSnapshot, SessionOrigin,
    SessionRestoreMode, TabStatus, TokenUsageBreakdown,
};
use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AgentCapabilities, CancelNotification, ClientCapabilities, CompleteElicitationNotification,
    ContentBlock, CreateElicitationRequest, CreateElicitationResponse, DeleteSessionRequest,
    ElicitationAction, ElicitationCapabilities, ElicitationFormCapabilities,
    ElicitationUrlCapabilities, EnvVariable, InitializeRequest, ListSessionsRequest,
    ListSessionsResponse, LoadSessionRequest, McpServer, McpServerStdio, NewSessionRequest,
    PromptRequest, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    ResumeSessionRequest, SessionConfigId, SessionConfigOption, SessionConfigOptionValue,
    SessionId, SessionModeId, SessionModeState, SetSessionConfigOptionRequest,
    SetSessionModeRequest, StopReason, TextContent,
};
use agent_client_protocol::{Agent, ByteStreams, Client, UntypedMessage};
use anyhow::{Result, bail};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, Notify, mpsc, oneshot};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

#[derive(Debug, Clone)]
pub struct TurnObserver {
    pub tx: mpsc::UnboundedSender<TurnEvent>,
}

#[derive(Debug, Clone)]
pub enum TurnEvent {
    TextChunk(String),
    Heartbeat(String),
    UsageUpdate {
        context_used: Option<u64>,
        context_window: Option<u64>,
        cost: Option<SessionCost>,
        usage: Option<TokenUsageBreakdown>,
    },
}

#[derive(Debug, Clone)]
pub enum SessionStartMode {
    New,
    Restore {
        session_id: String,
        mode: SessionRestoreMode,
    },
}

#[derive(Debug, Clone)]
pub struct SessionInitInfo {
    pub acp_session_id: String,
    pub config_options: Vec<SessionConfigOption>,
    pub session_modes: Option<SessionModesSnapshot>,
    pub origin: SessionOrigin,
    pub capabilities: AgentSessionCapabilities,
}

pub enum AgentCommand {
    Prompt {
        text: String,
        observer: Option<TurnObserver>,
        reply: oneshot::Sender<Result<(StopReason, Option<TokenUsageBreakdown>), String>>,
    },
    SetConfigOption {
        config_id: String,
        value: SessionConfigOptionValue,
        reply: oneshot::Sender<Result<Vec<SessionConfigOption>, String>>,
    },
    SetSessionMode {
        mode_id: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    ListSessions {
        cwd: Option<PathBuf>,
        cursor: Option<String>,
        reply: oneshot::Sender<Result<(AgentSessionCapabilities, ListSessionsResponse), String>>,
    },
    DeleteSession {
        session_id: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Cancel,
    Close,
}

pub trait SessionCallbacks: Send + Sync + 'static {
    fn on_initialized(
        &self,
        tab_id: &str,
        acp_session_id: String,
        config_options: Vec<SessionConfigOption>,
        session_modes: Option<SessionModesSnapshot>,
        origin: SessionOrigin,
        capabilities: AgentSessionCapabilities,
    );
    fn on_status(
        &self,
        tab_id: &str,
        status: TabStatus,
        error: Option<String>,
        stop_reason: Option<String>,
        usage: Option<TokenUsageBreakdown>,
    );
    fn on_session_update(&self, tab_id: &str, raw_json: Value);
    fn on_stderr(&self, tab_id: &str, line: String);
    fn on_permission_request(
        &self,
        tab_id: &str,
        request_id: String,
        req: &RequestPermissionRequest,
        responder_tx: oneshot::Sender<RequestPermissionOutcome>,
    );
    fn on_elicitation_request(
        &self,
        tab_id: &str,
        request_id: String,
        req: &CreateElicitationRequest,
        responder_tx: oneshot::Sender<CreateElicitationResponse>,
    );
    fn on_elicitation_complete(&self, tab_id: &str, notif: &CompleteElicitationNotification);
    fn on_connection_closed(&self, tab_id: &str, reason: Option<String>);
}

#[derive(Debug, Clone)]
pub struct SessionLaunchParams {
    pub tab_id: String,
    pub process_spec: AgentProcessSpec,
    pub cwd: PathBuf,
    pub start_mode: SessionStartMode,
    pub depth: u8,
    pub max_depth: u8,
    pub call_stack: Vec<String>,
    pub collaboration_enabled: bool,
    pub internal_mcp_url: String,
    pub session_token: String,
    pub relay_executable: Option<PathBuf>,
}

pub struct RunningSessionHandle {
    pub pid: Option<u32>,
    pub child: Arc<tokio::sync::Mutex<tokio::process::Child>>,
    pub cmd_tx: mpsc::Sender<AgentCommand>,
    pub close_notify: Arc<Notify>,
    pub init_rx: oneshot::Receiver<Result<SessionInitInfo, String>>,
    pub ready_tx: oneshot::Sender<()>,
}

pub fn extract_session_capabilities(caps: &AgentCapabilities) -> AgentSessionCapabilities {
    let meta_load = caps
        .session_capabilities
        .meta
        .as_ref()
        .and_then(|m| m.get("load"))
        .is_some();
    AgentSessionCapabilities {
        load_session: caps.load_session || meta_load,
        list_sessions: caps.session_capabilities.list.is_some(),
        resume_session: caps.session_capabilities.resume.is_some(),
        delete_session: caps.session_capabilities.delete.is_some(),
    }
}

fn convert_session_modes(modes: Option<SessionModeState>) -> Option<SessionModesSnapshot> {
    modes.map(|m| SessionModesSnapshot {
        current_mode_id: m.current_mode_id.to_string(),
        available_modes: m
            .available_modes
            .into_iter()
            .map(|am| SessionModeInfo {
                id: am.id.to_string(),
                name: am.name,
                description: am.description,
            })
            .collect(),
    })
}

fn default_client_capabilities() -> ClientCapabilities {
    ClientCapabilities::new().elicitation(
        ElicitationCapabilities::new()
            .form(ElicitationFormCapabilities::new())
            .url(ElicitationUrlCapabilities::new()),
    )
}

fn normalize_session_update_json(mut raw: Value) -> Value {
    if let Some(update_obj) = raw.get_mut("update").and_then(Value::as_object_mut)
        && update_obj.get("sessionUpdate").and_then(Value::as_str) == Some("tool_call")
    {
        if !update_obj.contains_key("title") {
            let fallback_title = update_obj
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Tool call")
                .to_string();
            update_obj.insert("title".to_string(), Value::String(fallback_title));
        }
        if !update_obj.contains_key("rawInput")
            && let Some(args_val) = update_obj.get("args").cloned()
        {
            update_obj.insert("rawInput".to_string(), args_val);
        }
    }
    raw
}

fn notify_turn_observer_from_raw(obs: &TurnObserver, raw: &Value) {
    let Some(update) = raw.get("update") else {
        return;
    };
    match update.get("sessionUpdate").and_then(Value::as_str) {
        Some("agent_message_chunk") => {
            if let Some(content) = update.get("content")
                && content.get("type").and_then(Value::as_str) == Some("text")
                && let Some(text) = content.get("text").and_then(Value::as_str)
            {
                let _ = obs.tx.send(TurnEvent::TextChunk(text.to_string()));
            }
            let _ = obs
                .tx
                .send(TurnEvent::Heartbeat("streaming response".to_string()));
        }
        Some("tool_call") => {
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .or_else(|| update.get("name").and_then(Value::as_str))
                .unwrap_or("tool");
            let _ = obs.tx.send(TurnEvent::Heartbeat(format!("tool: {title}")));
        }
        Some("tool_call_update") => {
            let _ = obs.tx.send(TurnEvent::Heartbeat("tool update".to_string()));
        }
        Some("usage_update") => {
            let context_used = update.get("used").and_then(Value::as_u64);
            let context_window = update
                .get("size")
                .and_then(Value::as_u64)
                .filter(|s| *s > 0);
            let cost = update
                .get("cost")
                .and_then(|v| serde_json::from_value::<SessionCost>(v.clone()).ok());
            let usage = TokenUsageBreakdown::from_json_value(update);
            let _ = obs.tx.send(TurnEvent::UsageUpdate {
                context_used,
                context_window,
                cost,
                usage,
            });
        }
        _ => {
            let _ = obs
                .tx
                .send(TurnEvent::Heartbeat("session update".to_string()));
        }
    }
}

/// Spawn the ACP agent subprocess, connect via `agent_client_protocol::Client.v1()`,
/// perform `initialize` + (`session/new` | `session/load` | `session/resume`), and drive commands asynchronously.
pub async fn start_acp_session(
    params: SessionLaunchParams,
    callbacks: Arc<dyn SessionCallbacks>,
) -> Result<RunningSessionHandle> {
    let (stderr_gate_tx, stderr_gate_rx) = tokio::sync::watch::channel(false);
    let tab_id_stderr = params.tab_id.clone();
    let cb_stderr = callbacks.clone();
    let spawned = spawn_agent_process(&params.process_spec, move |line| {
        // stderr lines emitted during startup are delivered right away
        let _ = &stderr_gate_rx;
        cb_stderr.on_stderr(&tab_id_stderr, line);
    })?;

    let pid = spawned.pid;
    let child = spawned.child.clone();
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<AgentCommand>(32);
    let close_notify = Arc::new(Notify::new());
    let (init_tx, init_rx) = oneshot::channel::<Result<SessionInitInfo, String>>();
    let (ready_tx, ready_rx) = oneshot::channel::<()>();

    let active_observer: Arc<Mutex<Option<TurnObserver>>> = Arc::new(Mutex::new(None));

    let mcp_servers = build_mcp_servers(&params)?;

    let transport = ByteStreams::new(spawned.stdin.compat_write(), spawned.stdout.compat());

    let tab_id_task = params.tab_id.clone();
    let cb_task = callbacks.clone();
    let child_for_task = child.clone();
    let close_notify_task = close_notify.clone();
    let cwd = params.cwd.clone();
    let start_mode = params.start_mode.clone();

    tokio::spawn(async move {
        // Wait until `SessionManager` has registered `SessionNode` and emitted `SessionCreated`
        // so fast replay notifications (`session/load`) never arrive out of order.
        let _ = ready_rx.await;
        let _ = stderr_gate_tx.send(true);

        let mut init_tx_opt = Some(init_tx);

        let cb_notif = cb_task.clone();
        let tab_notif = tab_id_task.clone();
        let observer_notif = active_observer.clone();

        let cb_perm = cb_task.clone();
        let tab_perm = tab_id_task.clone();

        let cb_elicit = cb_task.clone();
        let tab_elicit = tab_id_task.clone();
        let observer_elicit = active_observer.clone();

        let cb_elicit_done = cb_task.clone();
        let tab_elicit_done = tab_id_task.clone();

        let tab_conn = tab_id_task.clone();
        let cb_conn = cb_task.clone();
        let observer_conn = active_observer.clone();
        let close_conn = close_notify_task.clone();

        let conn_res = Client
            .v1()
            .name("hmux")
            .on_receive_notification(
                async move |notif: CompleteElicitationNotification, _cx| {
                    cb_elicit_done.on_elicitation_complete(&tab_elicit_done, &notif);
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_notification(
                async move |msg: UntypedMessage, _cx| {
                    if msg.method() == "session/update" {
                        let (_, params_val) = msg.into_parts();
                        let raw = normalize_session_update_json(params_val);
                        if let Some(obs) = observer_notif.lock().await.as_ref() {
                            notify_turn_observer_from_raw(obs, &raw);
                        }
                        cb_notif.on_session_update(&tab_notif, raw);
                    }
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |req: RequestPermissionRequest, responder, cx| {
                    let request_id = uuid::Uuid::new_v4().to_string();
                    let (tx, rx) = oneshot::channel::<RequestPermissionOutcome>();
                    cb_perm.on_permission_request(&tab_perm, request_id, &req, tx);

                    cx.spawn(async move {
                        let outcome = rx.await.unwrap_or(RequestPermissionOutcome::Cancelled);
                        responder.respond(RequestPermissionResponse::new(outcome))
                    })?;
                    Ok(())
                },
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_request(
                async move |req: CreateElicitationRequest, responder, cx| {
                    let request_id = uuid::Uuid::new_v4().to_string();
                    let (tx, rx) = oneshot::channel::<CreateElicitationResponse>();
                    if let Some(obs) = observer_elicit.lock().await.as_ref() {
                        let _ = obs.tx.send(TurnEvent::Heartbeat(
                            "waiting for user elicitation".to_string(),
                        ));
                    }
                    cb_elicit.on_elicitation_request(&tab_elicit, request_id, &req, tx);

                    cx.spawn(async move {
                        let resp = rx.await.unwrap_or_else(|_| {
                            CreateElicitationResponse::new(ElicitationAction::Cancel)
                        });
                        responder.respond(resp)
                    })?;
                    Ok(())
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
                // Step 1: initialize with elicitation capabilities (form + url), no fs / terminal.
                let init_req = InitializeRequest::new(ProtocolVersion::V1)
                    .client_capabilities(default_client_capabilities());
                let init_resp = match cx.send_request(init_req).block_task().await {
                    Ok(resp) => resp,
                    Err(err) => {
                        let msg = format!("ACP initialize failed: {err}");
                        if let Some(tx) = init_tx_opt.take() {
                            let _ = tx.send(Err(msg));
                        }
                        return Err(err);
                    }
                };
                let capabilities = extract_session_capabilities(&init_resp.agent_capabilities);

                // Step 2: session/new vs session/load vs session/resume
                let (acp_session_id, config_options, session_modes, origin) = match start_mode {
                    SessionStartMode::New => {
                        let new_req = NewSessionRequest::new(cwd.clone()).mcp_servers(mcp_servers);
                        match cx.send_request(new_req).block_task().await {
                            Ok(resp) => (
                                resp.session_id,
                                resp.config_options.unwrap_or_default(),
                                convert_session_modes(resp.modes),
                                SessionOrigin::New,
                            ),
                            Err(err) => {
                                let msg = format!("ACP session/new failed: {err}");
                                if let Some(tx) = init_tx_opt.take() {
                                    let _ = tx.send(Err(msg));
                                }
                                return Err(err);
                            }
                        }
                    }
                    SessionStartMode::Restore { session_id, mode } => {
                        let sid = SessionId::new(session_id);
                        let use_load = match mode {
                            SessionRestoreMode::Load => {
                                if !capabilities.load_session {
                                    let msg = "Agent does not advertise ACP 'loadSession' capability".to_string();
                                    if let Some(tx) = init_tx_opt.take() {
                                        let _ = tx.send(Err(msg.clone()));
                                    }
                                    return Err(agent_client_protocol::Error::invalid_params().data(msg));
                                }
                                true
                            }
                            SessionRestoreMode::Resume => {
                                if !capabilities.resume_session {
                                    let msg = "Agent does not advertise ACP 'sessionCapabilities.resume' capability".to_string();
                                    if let Some(tx) = init_tx_opt.take() {
                                        let _ = tx.send(Err(msg.clone()));
                                    }
                                    return Err(agent_client_protocol::Error::invalid_params().data(msg));
                                }
                                false
                            }
                            SessionRestoreMode::Auto => {
                                if capabilities.load_session {
                                    true
                                } else if capabilities.resume_session {
                                    false
                                } else {
                                    let msg = "Agent does not support ACP historical session restore (neither loadSession nor sessionCapabilities.resume advertised)".to_string();
                                    if let Some(tx) = init_tx_opt.take() {
                                        let _ = tx.send(Err(msg.clone()));
                                    }
                                    return Err(agent_client_protocol::Error::invalid_params().data(msg));
                                }
                            }
                        };

                        if use_load {
                            let load_req = LoadSessionRequest::new(sid.clone(), cwd.clone())
                                .mcp_servers(mcp_servers);
                            match cx.send_request(load_req).block_task().await {
                                Ok(resp) => (
                                    sid,
                                    resp.config_options.unwrap_or_default(),
                                    convert_session_modes(resp.modes),
                                    SessionOrigin::Loaded,
                                ),
                                Err(err) => {
                                    let msg = format!("ACP session/load failed: {err}");
                                    if let Some(tx) = init_tx_opt.take() {
                                        let _ = tx.send(Err(msg));
                                    }
                                    return Err(err);
                                }
                            }
                        } else {
                            let resume_req = ResumeSessionRequest::new(sid.clone(), cwd.clone())
                                .mcp_servers(mcp_servers);
                            match cx.send_request(resume_req).block_task().await {
                                Ok(resp) => (
                                    sid,
                                    resp.config_options.unwrap_or_default(),
                                    convert_session_modes(resp.modes),
                                    SessionOrigin::Resumed,
                                ),
                                Err(err) => {
                                    let msg = format!("ACP session/resume failed: {err}");
                                    if let Some(tx) = init_tx_opt.take() {
                                        let _ = tx.send(Err(msg));
                                    }
                                    return Err(err);
                                }
                            }
                        }
                    }
                };

                cb_conn.on_initialized(
                    &tab_conn,
                    acp_session_id.to_string(),
                    config_options.clone(),
                    session_modes.clone(),
                    origin,
                    capabilities.clone(),
                );
                if let Some(tx) = init_tx_opt.take() {
                    let _ = tx.send(Ok(SessionInitInfo {
                        acp_session_id: acp_session_id.to_string(),
                        config_options,
                        session_modes,
                        origin,
                        capabilities: capabilities.clone(),
                    }));
                }
                cb_conn.on_status(&tab_conn, TabStatus::Idle, None, None, None);

                // Step 3: command loop
                loop {
                    tokio::select! {
                        cmd = cmd_rx.recv() => {
                            match cmd {
                                Some(AgentCommand::Prompt { text, observer, reply }) => {
                                    *observer_conn.lock().await = observer;
                                    cb_conn.on_status(&tab_conn, TabStatus::Running, None, None, None);

                                    let prompt_req = PromptRequest::new(
                                        acp_session_id.clone(),
                                        vec![ContentBlock::Text(TextContent::new(text))],
                                    );
                                    let sent = cx.send_request(prompt_req);
                                    let obs_done = observer_conn.clone();
                                    let cb_done = cb_conn.clone();
                                    let tab_done = tab_conn.clone();

                                    let spawn_res = cx.spawn(async move {
                                        let result = sent.block_task().await;
                                        *obs_done.lock().await = None;
                                        match result {
                                            Ok(resp) => {
                                                let reason = format!("{:?}", resp.stop_reason);
                                                let usage = resp
                                                    .usage
                                                    .map(|u| {
                                                        TokenUsageBreakdown {
                                                            total_tokens: u.total_tokens,
                                                            input_tokens: u.input_tokens,
                                                            output_tokens: u.output_tokens,
                                                            thought_tokens: u.thought_tokens,
                                                            cached_read_tokens: u.cached_read_tokens,
                                                            cached_write_tokens: u.cached_write_tokens,
                                                        }
                                                        .normalized()
                                                    })
                                                    .filter(|u| !u.is_empty())
                                                    .or_else(|| {
                                                        resp.meta
                                                            .as_ref()
                                                            .and_then(|m| serde_json::to_value(m).ok())
                                                            .and_then(|v| {
                                                                TokenUsageBreakdown::from_json_value(&v)
                                                            })
                                                    });
                                                cb_done.on_status(
                                                    &tab_done,
                                                    TabStatus::Idle,
                                                    None,
                                                    Some(reason),
                                                    usage.clone(),
                                                );
                                                let _ = reply.send(Ok((resp.stop_reason, usage)));
                                            }
                                            Err(err) => {
                                                let msg = format!("Prompt failed: {err}");
                                                cb_done.on_status(&tab_done, TabStatus::Error, Some(msg.clone()), None, None);
                                                let _ = reply.send(Err(msg));
                                            }
                                        }
                                        Ok(())
                                    });
                                    if let Err(err) = spawn_res {
                                        *observer_conn.lock().await = None;
                                        let msg = format!("Failed to dispatch prompt: {err}");
                                        cb_conn.on_status(&tab_conn, TabStatus::Error, Some(msg), None, None);
                                    }
                                }
                                Some(AgentCommand::SetConfigOption {
                                    config_id,
                                    value,
                                    reply,
                                }) => {
                                    let req = SetSessionConfigOptionRequest::new(
                                        acp_session_id.clone(),
                                        SessionConfigId::new(config_id),
                                        value,
                                    );
                                    let sent = cx.send_request(req);
                                    let spawn_res = cx.spawn(async move {
                                        match sent.block_task().await {
                                            Ok(resp) => {
                                                let _ = reply.send(Ok(resp.config_options));
                                            }
                                            Err(err) => {
                                                let _ = reply.send(Err(format!(
                                                    "Failed to set config option: {err}"
                                                )));
                                            }
                                        }
                                        Ok(())
                                    });
                                    if let Err(err) = spawn_res {
                                        tracing::warn!(
                                            tab_id = %tab_conn,
                                            "Failed to dispatch set_config_option: {err}"
                                        );
                                    }
                                }
                                Some(AgentCommand::SetSessionMode { mode_id, reply }) => {
                                    let req = SetSessionModeRequest::new(
                                        acp_session_id.clone(),
                                        SessionModeId::new(mode_id),
                                    );
                                    let sent = cx.send_request(req);
                                    let spawn_res = cx.spawn(async move {
                                        match sent.block_task().await {
                                            Ok(_) => {
                                                let _ = reply.send(Ok(()));
                                            }
                                            Err(err) => {
                                                let _ = reply.send(Err(format!(
                                                    "Failed to set session mode: {err}"
                                                )));
                                            }
                                        }
                                        Ok(())
                                    });
                                    if let Err(err) = spawn_res {
                                        tracing::warn!(
                                            tab_id = %tab_conn,
                                            "Failed to dispatch set_session_mode: {err}"
                                        );
                                    }
                                }
                                Some(AgentCommand::ListSessions { cwd: filter_cwd, cursor, reply }) => {
                                    let caps = capabilities.clone();
                                    if !caps.list_sessions {
                                        let _ = reply.send(Ok((caps, ListSessionsResponse::new(Vec::new()))));
                                    } else {
                                        let req = ListSessionsRequest::new().cwd(filter_cwd).cursor(cursor);
                                        let sent = cx.send_request(req);
                                        let _ = cx.spawn(async move {
                                            match sent.block_task().await {
                                                Ok(resp) => {
                                                    let _ = reply.send(Ok((caps, resp)));
                                                }
                                                Err(err) => {
                                                    let _ = reply.send(Err(format!("ACP session/list failed: {err}")));
                                                }
                                            }
                                            Ok(())
                                        });
                                    }
                                }
                                Some(AgentCommand::DeleteSession { session_id, reply }) => {
                                    if !capabilities.delete_session {
                                        let _ = reply.send(Err(
                                            "Agent does not advertise ACP 'sessionCapabilities.delete' capability".to_string()
                                        ));
                                    } else {
                                        let req = DeleteSessionRequest::new(SessionId::new(session_id));
                                        let sent = cx.send_request(req);
                                        let _ = cx.spawn(async move {
                                            match sent.block_task().await {
                                                Ok(_) => {
                                                    let _ = reply.send(Ok(()));
                                                }
                                                Err(err) => {
                                                    let _ = reply.send(Err(format!("ACP session/delete failed: {err}")));
                                                }
                                            }
                                            Ok(())
                                        });
                                    }
                                }
                                Some(AgentCommand::Cancel) => {
                                    let _ = cx.send_notification(CancelNotification::new(acp_session_id.clone()));
                                }
                                Some(AgentCommand::Close) | None => {
                                    break;
                                }
                            }
                        }
                        _ = close_conn.notified() => {
                            break;
                        }
                        term = cx.terminated() => {
                            tracing::debug!(tab_id = %tab_conn, ?term, "ACP connection terminated");
                            break;
                        }
                    }
                }

                Ok(())
            })
            .await;

        terminate_process_tree(pid, Some(child_for_task)).await;

        let close_reason = match conn_res {
            Ok(()) => None,
            Err(err) => {
                let msg = format!("ACP connection error: {err}");
                cb_task.on_status(&tab_id_task, TabStatus::Error, Some(msg.clone()), None, None);
                Some(msg)
            }
        };
        cb_task.on_connection_closed(&tab_id_task, close_reason);
    });

    Ok(RunningSessionHandle {
        pid,
        child,
        cmd_tx,
        close_notify,
        init_rx,
        ready_tx,
    })
}

/// Spawn a short-lived ACP agent subprocess, run `initialize` + `session/list` (when supported),
/// and cleanly reap the process group.
pub async fn query_acp_agent_sessions(
    process_spec: AgentProcessSpec,
    cwd: Option<PathBuf>,
    cursor: Option<String>,
) -> Result<(AgentSessionCapabilities, ListSessionsResponse)> {
    let spawned = spawn_agent_process(&process_spec, |_line| {})?;
    let pid = spawned.pid;
    let child = spawned.child.clone();
    let transport = ByteStreams::new(spawned.stdin.compat_write(), spawned.stdout.compat());
    let (res_tx, res_rx) =
        oneshot::channel::<Result<(AgentSessionCapabilities, ListSessionsResponse), String>>();

    let conn_fut = async move {
        let mut tx_opt = Some(res_tx);
        let _ = Client
            .v1()
            .name("hmux")
            .on_receive_notification(
                async move |_msg: UntypedMessage, _cx| Ok(()),
                agent_client_protocol::on_receive_notification!(),
            )
            .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
                let init_req = InitializeRequest::new(ProtocolVersion::V1)
                    .client_capabilities(default_client_capabilities());
                let init_resp = match cx.send_request(init_req).block_task().await {
                    Ok(resp) => resp,
                    Err(err) => {
                        if let Some(tx) = tx_opt.take() {
                            let _ = tx.send(Err(format!("ACP initialize failed: {err}")));
                        }
                        return Err(err);
                    }
                };
                let caps = extract_session_capabilities(&init_resp.agent_capabilities);
                if !caps.list_sessions {
                    if let Some(tx) = tx_opt.take() {
                        let _ = tx.send(Ok((caps, ListSessionsResponse::new(Vec::new()))));
                    }
                    return Ok(());
                }

                let list_req = ListSessionsRequest::new().cwd(cwd).cursor(cursor);
                match cx.send_request(list_req).block_task().await {
                    Ok(resp) => {
                        if let Some(tx) = tx_opt.take() {
                            let _ = tx.send(Ok((caps, resp)));
                        }
                        Ok(())
                    }
                    Err(err) => {
                        if let Some(tx) = tx_opt.take() {
                            let _ = tx.send(Err(format!("ACP session/list failed: {err}")));
                        }
                        Err(err)
                    }
                }
            })
            .await;
    };

    let outcome = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        conn_fut.await;
        res_rx.await
    })
    .await;

    terminate_process_tree(pid, Some(child)).await;

    match outcome {
        Ok(Ok(Ok(pair))) => Ok(pair),
        Ok(Ok(Err(err_msg))) => bail!("{err_msg}"),
        Ok(Err(_)) => bail!("Agent exited before returning ACP session list"),
        Err(_) => bail!("Timed out waiting for ACP session/list response"),
    }
}

/// Spawn a short-lived ACP agent subprocess, run `initialize` + `session/delete`, and reap cleanly.
pub async fn delete_acp_agent_session(
    process_spec: AgentProcessSpec,
    session_id: String,
) -> Result<()> {
    let spawned = spawn_agent_process(&process_spec, |_line| {})?;
    let pid = spawned.pid;
    let child = spawned.child.clone();
    let transport = ByteStreams::new(spawned.stdin.compat_write(), spawned.stdout.compat());
    let (res_tx, res_rx) = oneshot::channel::<Result<(), String>>();

    let conn_fut = async move {
        let mut tx_opt = Some(res_tx);
        let _ = Client
            .v1()
            .name("hmux")
            .on_receive_notification(
                async move |_msg: UntypedMessage, _cx| Ok(()),
                agent_client_protocol::on_receive_notification!(),
            )
            .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
                let init_req = InitializeRequest::new(ProtocolVersion::V1)
                    .client_capabilities(default_client_capabilities());
                let init_resp = match cx.send_request(init_req).block_task().await {
                    Ok(resp) => resp,
                    Err(err) => {
                        if let Some(tx) = tx_opt.take() {
                            let _ = tx.send(Err(format!("ACP initialize failed: {err}")));
                        }
                        return Err(err);
                    }
                };
                let caps = extract_session_capabilities(&init_resp.agent_capabilities);
                if !caps.delete_session {
                    if let Some(tx) = tx_opt.take() {
                        let _ = tx.send(Err(
                            "Agent does not advertise ACP 'sessionCapabilities.delete' capability"
                                .to_string(),
                        ));
                    }
                    return Ok(());
                }

                let del_req = DeleteSessionRequest::new(SessionId::new(session_id));
                match cx.send_request(del_req).block_task().await {
                    Ok(_) => {
                        if let Some(tx) = tx_opt.take() {
                            let _ = tx.send(Ok(()));
                        }
                        Ok(())
                    }
                    Err(err) => {
                        if let Some(tx) = tx_opt.take() {
                            let _ = tx.send(Err(format!("ACP session/delete failed: {err}")));
                        }
                        Err(err)
                    }
                }
            })
            .await;
    };

    let outcome = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        conn_fut.await;
        res_rx.await
    })
    .await;

    terminate_process_tree(pid, Some(child)).await;

    match outcome {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(err_msg))) => bail!("{err_msg}"),
        Ok(Err(_)) => bail!("Agent exited before completing ACP session/delete"),
        Err(_) => bail!("Timed out waiting for ACP session/delete response"),
    }
}

/// Spawn a short-lived ACP agent subprocess, run `initialize` + `session/new` (without prompts
/// or MCP servers) to discover supported ACP session modes and config options, then reap cleanly.
pub async fn probe_acp_agent_modes(
    process_spec: AgentProcessSpec,
    cwd: PathBuf,
) -> Result<(Option<SessionModesSnapshot>, Vec<SessionConfigOption>)> {
    let spawned = spawn_agent_process(&process_spec, |_line| {})?;
    let pid = spawned.pid;
    let child = spawned.child.clone();
    let transport = ByteStreams::new(spawned.stdin.compat_write(), spawned.stdout.compat());
    let (res_tx, res_rx) =
        oneshot::channel::<Result<(Option<SessionModesSnapshot>, Vec<SessionConfigOption>), String>>();

    let conn_fut = async move {
        let mut tx_opt = Some(res_tx);
        let _ = Client
            .v1()
            .name("hmux")
            .on_receive_notification(
                async move |_msg: UntypedMessage, _cx| Ok(()),
                agent_client_protocol::on_receive_notification!(),
            )
            .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
                let init_req = InitializeRequest::new(ProtocolVersion::V1)
                    .client_capabilities(default_client_capabilities());
                if let Err(err) = cx.send_request(init_req).block_task().await {
                    if let Some(tx) = tx_opt.take() {
                        let _ = tx.send(Err(format!("ACP initialize failed: {err}")));
                    }
                    return Err(err);
                }

                let new_req = NewSessionRequest::new(cwd).mcp_servers(Vec::new());
                match cx.send_request(new_req).block_task().await {
                    Ok(resp) => {
                        let modes = convert_session_modes(resp.modes);
                        let cfg_opts = resp.config_options.unwrap_or_default();
                        if let Some(tx) = tx_opt.take() {
                            let _ = tx.send(Ok((modes, cfg_opts)));
                        }
                        Ok(())
                    }
                    Err(err) => {
                        if let Some(tx) = tx_opt.take() {
                            let _ = tx.send(Err(format!("ACP session/new failed: {err}")));
                        }
                        Err(err)
                    }
                }
            })
            .await;
    };

    let outcome = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        conn_fut.await;
        res_rx.await
    })
    .await;

    terminate_process_tree(pid, Some(child)).await;

    match outcome {
        Ok(Ok(Ok(pair))) => Ok(pair),
        Ok(Ok(Err(err_msg))) => bail!("{err_msg}"),
        Ok(Err(_)) => bail!("Agent exited before returning ACP session modes"),
        Err(_) => bail!("Timed out waiting for ACP session modes probe"),
    }
}

/// Build `mcp_servers` for ACP `session/new` / `session/load` / `session/resume` according to Scheme A:
/// Only inject `hmux mcp-relay` when `collaboration_enabled == true` AND `depth < max_depth`.
/// Sessions at depth ceiling (`depth >= max_depth`) and ordinary projects receive an empty list.
pub fn build_mcp_servers(params: &SessionLaunchParams) -> Result<Vec<McpServer>> {
    if !params.collaboration_enabled || params.depth >= params.max_depth {
        return Ok(Vec::new());
    }

    let exe = match &params.relay_executable {
        Some(path) => path.clone(),
        None => std::env::current_exe()?,
    };

    let server = McpServerStdio::new("hmux", exe)
        .args(vec!["mcp-relay".to_string()])
        .env(vec![
            EnvVariable::new("AGENT_HUB_INTERNAL_URL", &params.internal_mcp_url),
            EnvVariable::new("AGENT_HUB_SESSION_TOKEN", &params.session_token),
            EnvVariable::new("AGENT_HUB_DEPTH", params.depth.to_string()),
            EnvVariable::new("AGENT_HUB_MAX_DEPTH", params.max_depth.to_string()),
            EnvVariable::new("AGENT_HUB_CALL_STACK", params.call_stack.join(",")),
        ]);

    Ok(vec![McpServer::Stdio(server)])
}
