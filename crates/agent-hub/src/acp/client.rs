use crate::acp::process::{AgentProcessSpec, spawn_agent_process, terminate_process_tree};
use crate::protocol::{TabStatus, TokenUsageBreakdown};
use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    CancelNotification, ClientCapabilities, CompleteElicitationNotification, ContentBlock,
    CreateElicitationRequest, CreateElicitationResponse, ElicitationAction,
    ElicitationCapabilities, ElicitationFormCapabilities, ElicitationUrlCapabilities, EnvVariable,
    InitializeRequest, McpServer, McpServerStdio, NewSessionRequest, PromptRequest,
    RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse, SessionConfigId,
    SessionConfigOption, SessionConfigOptionValue, SessionNotification,
    SetSessionConfigOptionRequest, StopReason, TextContent,
};
use agent_client_protocol::{Agent, ByteStreams, Client};
use anyhow::Result;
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
}

#[derive(Debug, Clone)]
pub struct SessionInitInfo {
    pub acp_session_id: String,
    pub config_options: Vec<SessionConfigOption>,
}

pub enum AgentCommand {
    Prompt {
        text: String,
        observer: Option<TurnObserver>,
        reply: oneshot::Sender<Result<StopReason, String>>,
    },
    SetConfigOption {
        config_id: String,
        value: SessionConfigOptionValue,
        reply: oneshot::Sender<Result<Vec<SessionConfigOption>, String>>,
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
    );
    fn on_status(
        &self,
        tab_id: &str,
        status: TabStatus,
        error: Option<String>,
        stop_reason: Option<String>,
        usage: Option<TokenUsageBreakdown>,
    );
    fn on_session_update(&self, tab_id: &str, notif: &SessionNotification, raw_json: Value);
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
}

/// Spawn the ACP agent subprocess, connect via `agent_client_protocol::Client.v1()`,
/// perform `initialize` + `session/new`, and drive prompts/cancellations asynchronously.
pub async fn start_acp_session(
    params: SessionLaunchParams,
    callbacks: Arc<dyn SessionCallbacks>,
) -> Result<RunningSessionHandle> {
    let tab_id_stderr = params.tab_id.clone();
    let cb_stderr = callbacks.clone();
    let spawned = spawn_agent_process(&params.process_spec, move |line| {
        cb_stderr.on_stderr(&tab_id_stderr, line);
    })?;

    let pid = spawned.pid;
    let child = spawned.child.clone();
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<AgentCommand>(32);
    let close_notify = Arc::new(Notify::new());
    let (init_tx, init_rx) = oneshot::channel::<Result<SessionInitInfo, String>>();

    let active_observer: Arc<Mutex<Option<TurnObserver>>> = Arc::new(Mutex::new(None));

    let mcp_servers = build_mcp_servers(&params)?;

    let transport = ByteStreams::new(
        spawned.stdin.compat_write(),
        spawned.stdout.compat(),
    );

    let tab_id_task = params.tab_id.clone();
    let cb_task = callbacks.clone();
    let child_for_task = child.clone();
    let close_notify_task = close_notify.clone();
    let cwd = params.cwd.clone();

    tokio::spawn(async move {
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
            .name("agent-hub")
            .on_receive_notification(
                async move |notif: SessionNotification, _cx| {
                    let raw = serde_json::to_value(&notif).unwrap_or(Value::Null);
                    if let Some(obs) = observer_notif.lock().await.as_ref() {
                        match &notif.update {
                            agent_client_protocol::v1::schema::SessionUpdate::AgentMessageChunk(chunk) => {
                                if let ContentBlock::Text(text) = &chunk.content {
                                    let _ = obs.tx.send(TurnEvent::TextChunk(text.text.clone()));
                                }
                                let _ = obs.tx.send(TurnEvent::Heartbeat("streaming response".to_string()));
                            }
                            agent_client_protocol::v1::schema::SessionUpdate::ToolCall(tc) => {
                                let _ = obs.tx.send(TurnEvent::Heartbeat(format!("tool: {}", tc.title)));
                            }
                            agent_client_protocol::v1::schema::SessionUpdate::ToolCallUpdate(_) => {
                                let _ = obs.tx.send(TurnEvent::Heartbeat("tool update".to_string()));
                            }
                            _ => {
                                let _ = obs.tx.send(TurnEvent::Heartbeat("session update".to_string()));
                            }
                        }
                    }
                    cb_notif.on_session_update(&tab_notif, &notif, raw);
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_notification(
                async move |notif: CompleteElicitationNotification, _cx| {
                    cb_elicit_done.on_elicitation_complete(&tab_elicit_done, &notif);
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |req: RequestPermissionRequest, responder, cx| {
                    let request_id = uuid::Uuid::new_v4().to_string();
                    let (tx, rx) = oneshot::channel::<RequestPermissionOutcome>();
                    cb_perm.on_permission_request(&tab_perm, request_id, &req, tx);

                    // Move waiting off the dispatch loop to avoid blocking incoming updates/cancellations.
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
                        let _ = obs
                            .tx
                            .send(TurnEvent::Heartbeat("waiting for user elicitation".to_string()));
                    }
                    cb_elicit.on_elicitation_request(&tab_elicit, request_id, &req, tx);

                    // Move waiting off the dispatch loop so incoming notifications/cancellations keep flowing.
                    cx.spawn(async move {
                        let resp = rx
                            .await
                            .unwrap_or_else(|_| CreateElicitationResponse::new(ElicitationAction::Cancel));
                        responder.respond(resp)
                    })?;
                    Ok(())
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
                // Step 1: initialize with elicitation capabilities (form + url), no fs / terminal.
                let client_caps = ClientCapabilities::new().elicitation(
                    ElicitationCapabilities::new()
                        .form(ElicitationFormCapabilities::new())
                        .url(ElicitationUrlCapabilities::new()),
                );
                let init_req =
                    InitializeRequest::new(ProtocolVersion::V1).client_capabilities(client_caps);
                if let Err(err) = cx.send_request(init_req).block_task().await {
                    let msg = format!("ACP initialize failed: {err}");
                    if let Some(tx) = init_tx_opt.take() {
                        let _ = tx.send(Err(msg.clone()));
                    }
                    return Err(err);
                }

                // Step 2: session/new
                let new_req = NewSessionRequest::new(cwd.clone()).mcp_servers(mcp_servers);
                let new_resp = match cx.send_request(new_req).block_task().await {
                    Ok(resp) => resp,
                    Err(err) => {
                        let msg = format!("ACP session/new failed: {err}");
                        if let Some(tx) = init_tx_opt.take() {
                            let _ = tx.send(Err(msg.clone()));
                        }
                        return Err(err);
                    }
                };

                let acp_session_id = new_resp.session_id.clone();
                let config_options = new_resp.config_options.unwrap_or_default();
                cb_conn.on_initialized(
                    &tab_conn,
                    acp_session_id.to_string(),
                    config_options.clone(),
                );
                if let Some(tx) = init_tx_opt.take() {
                    let _ = tx.send(Ok(SessionInitInfo {
                        acp_session_id: acp_session_id.to_string(),
                        config_options,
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
                                                let usage = resp.usage.map(|u| TokenUsageBreakdown {
                                                    total_tokens: u.total_tokens,
                                                    input_tokens: u.input_tokens,
                                                    output_tokens: u.output_tokens,
                                                    thought_tokens: u.thought_tokens,
                                                    cached_read_tokens: u.cached_read_tokens,
                                                    cached_write_tokens: u.cached_write_tokens,
                                                });
                                                cb_done.on_status(&tab_done, TabStatus::Idle, None, Some(reason), usage);
                                                let _ = reply.send(Ok(resp.stop_reason));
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

        // Ensure any still-running process tree is terminated and reaped.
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
    })
}

/// Build `mcp_servers` for ACP `session/new` according to Scheme A:
/// Only inject `agent-hub mcp-relay` when `depth == 0` AND `collaboration_enabled == true`.
/// Sub-agents (`depth > 0`) and ordinary projects receive an empty list.
pub fn build_mcp_servers(params: &SessionLaunchParams) -> Result<Vec<McpServer>> {
    if params.depth > 0 || !params.collaboration_enabled {
        return Ok(Vec::new());
    }

    let exe = match &params.relay_executable {
        Some(path) => path.clone(),
        None => std::env::current_exe()?,
    };

    let server = McpServerStdio::new("agent-hub", exe)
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
