use crate::protocol::{
    InternalAgentSummary, InternalCancelDelegateRequest, InternalDelegateRequest,
    InternalDelegateStreamItem, InternalWaitSubAgentsRequest, SubAgentCompactSummary,
    SubAgentSummary,
};
use anyhow::{Context, Result};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, BufWriter, Stdout};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

#[derive(Debug, Clone)]
pub struct RelayEnv {
    pub internal_url: String,
    pub session_token: String,
    pub depth: u8,
    pub max_depth: u8,
}

impl RelayEnv {
    pub fn from_env() -> Result<Self> {
        let internal_url = std::env::var("AGENT_HUB_INTERNAL_URL")
            .context("AGENT_HUB_INTERNAL_URL is not set")?;
        let session_token = std::env::var("AGENT_HUB_SESSION_TOKEN")
            .context("AGENT_HUB_SESSION_TOKEN is not set")?;
        let depth = std::env::var("AGENT_HUB_DEPTH")
            .unwrap_or_else(|_| "0".to_string())
            .parse::<u8>()
            .unwrap_or(0);
        let max_depth = std::env::var("AGENT_HUB_MAX_DEPTH")
            .unwrap_or_else(|_| "1".to_string())
            .parse::<u8>()
            .unwrap_or(1);

        Ok(Self {
            internal_url: internal_url.trim_end_matches('/').to_string(),
            session_token,
            depth,
            max_depth,
        })
    }

    pub fn depth_limit_reached(&self) -> bool {
        self.depth >= self.max_depth
    }
}

#[derive(Debug, Deserialize)]
struct JsonRpcIncoming {
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

pub fn build_server_instructions(env: &RelayEnv) -> Option<String> {
    // Layer 1 defense: if depth >= max_depth, omit instructions so child has zero context pollution.
    if env.depth_limit_reached() {
        return None;
    }

    Some(format!(
        "hmux provides sub-agent collaboration tools for this session (delegation depth {}/{}).\n\
         Workflow guidelines:\n\
         - Call `list_agents` first if you do not yet know the allowed `agent_id`s, active permission ceiling (`read-only` vs `read-write`), model policy (`default_model` / `allowed_models`), or current quota (`include_quota: true`).\n\
         - Use `delegate_task` for a single sequential task whose result you need before continuing. For multiple independent tasks, fan out with `start_sub_agent`, block with `wait_sub_agents` (never poll `get_sub_agent` in a loop), and read full outputs with `get_sub_agent`.\n\
         - Sub-agents do not share your conversation history: make each `prompt` self-contained (relevant files, goals, constraints) and set a concise `title`. Pass `sub_session_id` to continue an idle sub-agent's context.\n\
         - Use `mode: \"read-only\"` for research, analysis, or review; only request `mode: \"read-write\"` when edits or state-changing commands are needed and allowed by the session ceiling.\n\
         - Set `auto_close: true` for one-shot tasks, or call `close_sub_agent` once a retained sub-agent is no longer needed; use `cancel_sub_agent` to abort a stuck or unneeded running turn.",
        env.depth, env.max_depth
    ))
}

pub fn build_initialize_payload(env: &RelayEnv, requested_version: Option<&str>) -> Value {
    let protocol_version = match requested_version.unwrap_or("2024-11-05") {
        v @ ("2024-11-05" | "2025-03-26" | "2025-06-18") => v,
        _ => "2024-11-05",
    };

    let mut payload = json!({
        "protocolVersion": protocol_version,
        "capabilities": {
            "tools": {
                "listChanged": false
            }
        },
        "serverInfo": {
            "name": "hmux",
            "version": env!("CARGO_PKG_VERSION")
        }
    });

    if let Some(instructions) = build_server_instructions(env) {
        payload["instructions"] = Value::String(instructions);
    }

    payload
}

pub fn build_tools_list_payload(env: &RelayEnv) -> Value {
    // Layer 1 defense: if depth >= max_depth, expose zero tools so child has zero context pollution.
    if env.depth_limit_reached() {
        return json!({ "tools": [] });
    }

    json!({
        "tools": [
            {
                "name": "list_agents",
                "description": "Call first before delegating to inspect allowed sub-agents for this session, including mode ceiling, configured ACP session modes, sub-agent default_model / allowed_models policy, and optional account quota status.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "include_quota": {
                            "type": "boolean",
                            "description": "If true, query and attach current account quota snapshot for each allowed sub-agent (uses server TTL cache unless refresh_quota is also true)."
                        },
                        "refresh_quota": {
                            "type": "boolean",
                            "description": "When include_quota is true, bypass the server TTL cache to fetch fresh quota."
                        }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "delegate_task",
                "description": "Synchronously delegate a single task (or follow-up turn via sub_session_id) to an allowed sub-agent and wait for its turn to complete. Sub-agents do not share your conversation history, so write a self-contained prompt. Prefer start_sub_agent + wait_sub_agents when running multiple independent tasks in parallel, and set auto_close=true for one-shot tasks.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "agent_id": {
                            "type": "string",
                            "description": "ID of the sub-agent to invoke"
                        },
                        "prompt": {
                            "type": "string",
                            "description": "Self-contained prompt/instructions for the sub-agent (include relevant paths, goals, and constraints)"
                        },
                        "title": {
                            "type": "string",
                            "description": "Optional short title displayed on the UI sub-agent card"
                        },
                        "mode": {
                            "type": "string",
                            "enum": ["read-only", "read-write"],
                            "description": "Optional permission mode within the session's allowed ceiling (use 'read-only' for analysis/review; 'read-write' only when edits are required)"
                        },
                        "model": {
                            "type": "string",
                            "description": "Optional model ID for the sub-agent (must satisfy allowed_models whitelist if configured; defaults to default_model when omitted)"
                        },
                        "sub_session_id": {
                            "type": "string",
                            "description": "Optional existing sub_session_id from a previous delegation to send a follow-up"
                        },
                        "auto_close": {
                            "type": "boolean",
                            "description": "If true, close the sub-agent subprocess immediately after this turn while keeping its result"
                        }
                    },
                    "required": ["agent_id", "prompt"],
                    "additionalProperties": false
                }
            },
            {
                "name": "start_sub_agent",
                "description": "Non-blocking: start a sub-agent task or follow-up turn in the background and immediately return its sub_session_id for parallel fan-out. Sub-agents do not share your conversation history, so write a self-contained prompt. Synchronize with wait_sub_agents rather than polling get_sub_agent in a loop, and set auto_close=true for one-shot tasks.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "agent_id": {
                            "type": "string",
                            "description": "ID of the sub-agent to start"
                        },
                        "prompt": {
                            "type": "string",
                            "description": "Self-contained prompt/instructions for the sub-agent (include relevant paths, goals, and constraints)"
                        },
                        "title": {
                            "type": "string",
                            "description": "Optional short title displayed on the UI sub-agent card"
                        },
                        "mode": {
                            "type": "string",
                            "enum": ["read-only", "read-write"],
                            "description": "Optional permission mode within the session's allowed ceiling (use 'read-only' for analysis/review; 'read-write' only when edits are required)"
                        },
                        "model": {
                            "type": "string",
                            "description": "Optional model ID for the sub-agent (must satisfy allowed_models whitelist if configured; defaults to default_model when omitted)"
                        },
                        "sub_session_id": {
                            "type": "string",
                            "description": "Optional existing idle sub_session_id to send a follow-up turn"
                        },
                        "auto_close": {
                            "type": "boolean",
                            "description": "If true, close the sub-agent subprocess after the turn settles while retaining its summary"
                        }
                    },
                    "required": ["agent_id", "prompt"],
                    "additionalProperties": false
                }
            },
            {
                "name": "wait_sub_agents",
                "description": "Wait until at least one running sub-agent completes or requires user approval, or until timeout_ms elapses. Prefer this over polling get_sub_agent in a loop; if waiting_approval is returned, notify the user or wait again after approval.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sub_session_ids": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Optional list of sub_session_ids to wait on (omit or empty for all child sub-agents)"
                        },
                        "timeout_ms": {
                            "type": "integer",
                            "minimum": 1000,
                            "maximum": 300000,
                            "description": "Wait timeout in milliseconds (default 30000)"
                        }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "get_sub_agent",
                "description": "Inspect the current status, full final_response, and token usage of a sub-agent without blocking. Use after wait_sub_agents or list_sub_sessions to read full output; avoid calling in a polling loop.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sub_session_id": {
                            "type": "string",
                            "description": "The sub_session_id to inspect"
                        }
                    },
                    "required": ["sub_session_id"],
                    "additionalProperties": false
                }
            },
            {
                "name": "list_sub_sessions",
                "description": "List all sub-agent sessions spawned by the current session with compact status summaries and truncated response previews (useful for reusing an idle sub_session_id or finding idle sub-agents to close; use get_sub_agent for full final_response).",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            },
            {
                "name": "cancel_sub_agent",
                "description": "Cancel the currently running turn of a sub-agent and reject any pending approval requests (keeps the sub-session alive for inspection or follow-up until closed).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sub_session_id": {
                            "type": "string",
                            "description": "The sub_session_id to cancel"
                        }
                    },
                    "required": ["sub_session_id"],
                    "additionalProperties": false
                }
            },
            {
                "name": "close_sub_agent",
                "description": "Terminate a sub-agent subprocess to free resources while preserving its settled summary (returns a compact status summary). Call when a retained sub-agent is no longer needed for follow-up turns.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sub_session_id": {
                            "type": "string",
                            "description": "The sub_session_id to close"
                        }
                    },
                    "required": ["sub_session_id"],
                    "additionalProperties": false
                }
            }
        ]
    })
}

async fn write_jsonrpc_line(writer: &Arc<Mutex<BufWriter<Stdout>>>, msg: &Value) -> Result<()> {
    let serialized = serde_json::to_string(msg)?;
    let mut guard = writer.lock().await;
    guard.write_all(serialized.as_bytes()).await?;
    guard.write_all(b"\n").await?;
    guard.flush().await?;
    Ok(())
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn jsonrpc_err(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
}

struct InFlightCall {
    handle: JoinHandle<()>,
    cancel_delegate_id: Option<String>,
}

async fn send_cancel_delegate_request(
    http: &reqwest::Client,
    env: &RelayEnv,
    client_request_id: String,
) {
    let url = format!("{}/cancel_request", env.internal_url);
    let _ = http
        .post(&url)
        .timeout(Duration::from_secs(2))
        .header("X-Hub-Token", &env.session_token)
        .json(&InternalCancelDelegateRequest { client_request_id })
        .send()
        .await;
}

pub async fn run_mcp_relay() -> Result<()> {
    let env = RelayEnv::from_env()?;
    let http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .context("Failed to build HTTP client for mcp-relay")?;

    let stdout_writer = Arc::new(Mutex::new(BufWriter::new(tokio::io::stdout())));
    let in_flight: Arc<Mutex<HashMap<String, InFlightCall>>> =
        Arc::new(Mutex::new(HashMap::new()));

    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let incoming: JsonRpcIncoming = match serde_json::from_str(trimmed) {
            Ok(msg) => msg,
            Err(err) => {
                tracing::warn!(error = %err, "Ignoring invalid JSON-RPC line on mcp-relay stdin");
                continue;
            }
        };

        let Some(id) = incoming.id else {
            // Notification
            if incoming.method == "notifications/cancelled"
                && let Some(req_id) = incoming.params.get("requestId")
            {
                let key = req_id.to_string();
                let (has_entry, maybe_crid) = {
                    let guard = in_flight.lock().await;
                    match guard.get(&key) {
                        Some(entry) => (true, entry.cancel_delegate_id.clone()),
                        None => (false, None),
                    }
                };
                if has_entry {
                    if let Some(crid) = maybe_crid {
                        let http_c = http.clone();
                        let env_c = env.clone();
                        let in_flight_c = in_flight.clone();
                        let writer_c = stdout_writer.clone();
                        let req_id_clone = req_id.clone();
                        tokio::spawn(async move {
                            send_cancel_delegate_request(&http_c, &env_c, crid).await;
                            tokio::time::sleep(Duration::from_millis(2500)).await;
                            if let Some(entry) = in_flight_c.lock().await.remove(&key) {
                                entry.handle.abort();
                                let err_resp =
                                    jsonrpc_err(req_id_clone, -32800, "Request cancelled");
                                let _ = write_jsonrpc_line(&writer_c, &err_resp).await;
                            }
                        });
                    } else if let Some(entry) = in_flight.lock().await.remove(&key) {
                        entry.handle.abort();
                        let err_resp = jsonrpc_err(req_id.clone(), -32800, "Request cancelled");
                        let _ = write_jsonrpc_line(&stdout_writer, &err_resp).await;
                    }
                }
            }
            continue;
        };

        match incoming.method.as_str() {
            "initialize" => {
                let requested_version = incoming
                    .params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str());
                let payload = build_initialize_payload(&env, requested_version);
                write_jsonrpc_line(&stdout_writer, &jsonrpc_ok(id, payload)).await?;
            }
            "ping" => {
                write_jsonrpc_line(&stdout_writer, &jsonrpc_ok(id, json!({}))).await?;
            }
            "tools/list" => {
                let payload = build_tools_list_payload(&env);
                write_jsonrpc_line(&stdout_writer, &jsonrpc_ok(id, payload)).await?;
            }
            "tools/call" => {
                let id_key = id.to_string();
                let is_sync_delegate = incoming
                    .params
                    .get("name")
                    .and_then(|v| v.as_str())
                    == Some("delegate_task");
                let cancel_delegate_id = is_sync_delegate.then(|| id_key.clone());

                let env_c = env.clone();
                let http_c = http.clone();
                let writer_c = stdout_writer.clone();
                let params = incoming.params;
                let in_flight_c = in_flight.clone();
                let id_key_done = id_key.clone();

                let handle = tokio::spawn(async move {
                    let resp = handle_tool_call(&env_c, &http_c, &writer_c, id, params).await;
                    let _ = write_jsonrpc_line(&writer_c, &resp).await;
                    in_flight_c.lock().await.remove(&id_key_done);
                });
                in_flight.lock().await.insert(
                    id_key,
                    InFlightCall {
                        handle,
                        cancel_delegate_id,
                    },
                );
            }
            other => {
                let resp = jsonrpc_err(id, -32601, format!("Method not found: {other}"));
                write_jsonrpc_line(&stdout_writer, &resp).await?;
            }
        }
    }

    // Abort any remaining in-flight tasks on stdin EOF and propagate cancellations.
    let pending: Vec<InFlightCall> = {
        let mut guard = in_flight.lock().await;
        guard.drain().map(|(_, v)| v).collect()
    };
    for entry in pending {
        entry.handle.abort();
        if let Some(crid) = entry.cancel_delegate_id {
            send_cancel_delegate_request(&http, &env, crid).await;
        }
    }

    Ok(())
}

#[derive(Deserialize)]
struct SubSessionIdArg {
    sub_session_id: String,
}

fn parse_sub_session_id(args: Value, id: &Value) -> std::result::Result<String, Value> {
    let parsed: SubSessionIdArg = serde_json::from_value(args)
        .map_err(|err| jsonrpc_err(id.clone(), -32602, format!("Invalid arguments: {err}")))?;
    let trimmed = parsed.sub_session_id.trim().to_string();
    if trimmed.is_empty() {
        return Err(jsonrpc_err(
            id.clone(),
            -32602,
            "sub_session_id cannot be empty",
        ));
    }
    Ok(trimmed)
}

async fn execute_bridge_json<T>(
    req: reqwest::RequestBuilder,
    token: &str,
    id: Value,
    action_label: &str,
) -> Value
where
    T: serde::de::DeserializeOwned + Serialize,
{
    let res = req.header("X-Hub-Token", token).send().await;
    match res {
        Ok(resp) if resp.status().is_success() => match resp.json::<T>().await {
            Ok(decoded) => mcp_tool_ok(
                id,
                serde_json::to_string_pretty(&decoded).unwrap_or_default(),
            ),
            Err(err) => mcp_tool_error(id, format!("Failed to decode {action_label} response: {err}")),
        },
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            mcp_tool_error(id, format!("{action_label} rejected ({status}): {body}"))
        }
        Err(err) => mcp_tool_error(id, format!("Failed to reach bridge: {err}")),
    }
}

#[allow(clippy::too_many_arguments)]
async fn consume_bridge_ndjson_stream<B: Serialize>(
    env: &RelayEnv,
    http: &reqwest::Client,
    writer: &Arc<Mutex<BufWriter<Stdout>>>,
    id: Value,
    endpoint: &str,
    body: &B,
    progress_token: Option<Value>,
    action_label: &str,
) -> Value {
    let url = format!("{}{}", env.internal_url, endpoint);
    let res = http
        .post(&url)
        .header("X-Hub-Token", &env.session_token)
        .json(body)
        .send()
        .await;

    let resp = match res {
        Ok(r) => r,
        Err(err) => return mcp_tool_error(id, format!("Failed to contact bridge: {err}")),
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return mcp_tool_error(id, format!("{action_label} rejected ({status}): {body}"));
    }

    let mut stream = resp.bytes_stream();
    let mut buffer = String::new();
    let mut progress_count: u64 = 0;

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(bytes) => bytes,
            Err(err) => {
                return mcp_tool_error(
                    id,
                    format!("Stream interrupted during {action_label}: {err}"),
                );
            }
        };
        buffer.push_str(&String::from_utf8_lossy(&chunk));

        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim().to_string();
            buffer.drain(..=pos);
            if line.is_empty() {
                continue;
            }

            let item: InternalDelegateStreamItem = match serde_json::from_str(&line) {
                Ok(item) => item,
                Err(err) => {
                    tracing::warn!(error = %err, %line, "Invalid NDJSON line from bridge");
                    continue;
                }
            };

            match item {
                InternalDelegateStreamItem::Heartbeat { message } => {
                    progress_count += 1;
                    if let Some(token) = &progress_token {
                        let notif = json!({
                            "jsonrpc": "2.0",
                            "method": "notifications/progress",
                            "params": {
                                "progressToken": token,
                                "progress": progress_count,
                                "message": message,
                            }
                        });
                        let _ = write_jsonrpc_line(writer, &notif).await;
                    }
                }
                InternalDelegateStreamItem::Result {
                    sub_session_id,
                    final_response,
                    status,
                    applied_session_mode,
                    applied_model,
                    token_usage,
                } => {
                    let mut payload = json!({
                        "sub_session_id": sub_session_id,
                        "final_response": final_response,
                        "status": status,
                    });
                    if let Some(mode) = applied_session_mode {
                        payload["applied_session_mode"] = Value::String(mode);
                    }
                    if let Some(model) = applied_model {
                        payload["applied_model"] = Value::String(model);
                    }
                    if let Some(usage) = token_usage
                        && let Ok(v) = serde_json::to_value(usage)
                    {
                        payload["token_usage"] = v;
                    }
                    return mcp_tool_ok(id, serde_json::to_string(&payload).unwrap_or_default());
                }
                InternalDelegateStreamItem::WaitCompleted {
                    timed_out,
                    settled,
                    waiting_approval,
                    running,
                } => {
                    let payload = json!({
                        "timed_out": timed_out,
                        "settled": settled,
                        "waiting_approval": waiting_approval,
                        "running": running,
                    });
                    return mcp_tool_ok(id, serde_json::to_string(&payload).unwrap_or_default());
                }
                InternalDelegateStreamItem::Error { message } => {
                    return mcp_tool_error(id, message);
                }
            }
        }
    }

    mcp_tool_error(
        id,
        format!("Bridge closed {action_label} stream before returning a result"),
    )
}

async fn handle_tool_call(
    env: &RelayEnv,
    http: &reqwest::Client,
    writer: &Arc<Mutex<BufWriter<Stdout>>>,
    id: Value,
    params: Value,
) -> Value {
    let tool_name = params
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let progress_token = params
        .get("_meta")
        .and_then(|m| m.get("progressToken"))
        .cloned();

    if env.depth_limit_reached()
        && matches!(
            tool_name,
            "list_agents"
                | "delegate_task"
                | "start_sub_agent"
                | "wait_sub_agents"
                | "get_sub_agent"
                | "list_sub_sessions"
                | "cancel_sub_agent"
                | "close_sub_agent"
        )
    {
        return mcp_tool_error(id, "Recursion depth limit reached; collaboration denied");
    }

    match tool_name {
        "list_agents" => {
            let include_quota = args
                .get("include_quota")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let refresh_quota = args
                .get("refresh_quota")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let mut url = format!("{}/agents", env.internal_url);
            if include_quota {
                url.push_str(&format!(
                    "?include_quota=true&refresh_quota={}",
                    if refresh_quota { "true" } else { "false" }
                ));
            }
            execute_bridge_json::<Vec<InternalAgentSummary>>(
                http.get(&url),
                &env.session_token,
                id,
                "list_agents",
            )
            .await
        }
        "delegate_task" => {
            let mut req_body: InternalDelegateRequest = match serde_json::from_value(args) {
                Ok(r) => r,
                Err(err) => return jsonrpc_err(id, -32602, format!("Invalid arguments: {err}")),
            };
            req_body.client_request_id = Some(id.to_string());
            consume_bridge_ndjson_stream(
                env,
                http,
                writer,
                id,
                "/delegate",
                &req_body,
                progress_token,
                "delegate_task",
            )
            .await
        }
        "start_sub_agent" => {
            let req_body: InternalDelegateRequest = match serde_json::from_value(args) {
                Ok(r) => r,
                Err(err) => return jsonrpc_err(id, -32602, format!("Invalid arguments: {err}")),
            };
            let url = format!("{}/start", env.internal_url);
            execute_bridge_json::<SubAgentSummary>(
                http.post(&url).json(&req_body),
                &env.session_token,
                id,
                "start_sub_agent",
            )
            .await
        }
        "wait_sub_agents" => {
            let req_body: InternalWaitSubAgentsRequest = match serde_json::from_value(args) {
                Ok(r) => r,
                Err(err) => return jsonrpc_err(id, -32602, format!("Invalid arguments: {err}")),
            };
            consume_bridge_ndjson_stream(
                env,
                http,
                writer,
                id,
                "/wait",
                &req_body,
                progress_token,
                "wait_sub_agents",
            )
            .await
        }
        "get_sub_agent" => {
            let sub_session_id = match parse_sub_session_id(args, &id) {
                Ok(s) => s,
                Err(err_resp) => return err_resp,
            };
            let url = format!("{}/sub_sessions/{sub_session_id}", env.internal_url);
            execute_bridge_json::<SubAgentSummary>(
                http.get(&url),
                &env.session_token,
                id,
                "get_sub_agent",
            )
            .await
        }
        "list_sub_sessions" => {
            let url = format!("{}/sub_sessions", env.internal_url);
            execute_bridge_json::<Vec<SubAgentCompactSummary>>(
                http.get(&url),
                &env.session_token,
                id,
                "list_sub_sessions",
            )
            .await
        }
        "cancel_sub_agent" => {
            let sub_session_id = match parse_sub_session_id(args, &id) {
                Ok(s) => s,
                Err(err_resp) => return err_resp,
            };
            let url = format!("{}/sub_sessions/{sub_session_id}/cancel", env.internal_url);
            execute_bridge_json::<SubAgentSummary>(
                http.post(&url),
                &env.session_token,
                id,
                "cancel_sub_agent",
            )
            .await
        }
        "close_sub_agent" => {
            let sub_session_id = match parse_sub_session_id(args, &id) {
                Ok(s) => s,
                Err(err_resp) => return err_resp,
            };
            let url = format!("{}/sub_sessions/{sub_session_id}/close", env.internal_url);
            execute_bridge_json::<SubAgentCompactSummary>(
                http.post(&url),
                &env.session_token,
                id,
                "close_sub_agent",
            )
            .await
        }
        other => jsonrpc_err(id, -32601, format!("Unknown tool: {other}")),
    }
}

fn mcp_tool_ok(id: Value, text: String) -> Value {
    jsonrpc_ok(
        id,
        json!({
            "content": [{ "type": "text", "text": text }],
            "isError": false,
        }),
    )
}

fn mcp_tool_error(id: Value, message: impl Into<String>) -> Value {
    jsonrpc_ok(
        id,
        json!({
            "content": [{ "type": "text", "text": message.into() }],
            "isError": true,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_limit_hides_all_tools() {
        let child_env = RelayEnv {
            internal_url: "http://127.0.0.1:4321/internal/mcp".to_string(),
            session_token: "tok".to_string(),
            depth: 1,
            max_depth: 1,
        };
        let list = build_tools_list_payload(&child_env);
        assert_eq!(list["tools"].as_array().unwrap().len(), 0);

        let root_env = RelayEnv {
            depth: 0,
            max_depth: 1,
            ..child_env.clone()
        };
        let list = build_tools_list_payload(&root_env);
        let tools = list["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            vec![
                "list_agents",
                "delegate_task",
                "start_sub_agent",
                "wait_sub_agents",
                "get_sub_agent",
                "list_sub_sessions",
                "cancel_sub_agent",
                "close_sub_agent",
            ]
        );

        let list_agents_tool = tools
            .iter()
            .find(|t| t["name"] == "list_agents")
            .unwrap();
        assert!(list_agents_tool["inputSchema"]["properties"]["include_quota"].is_object());
        assert!(list_agents_tool["inputSchema"]["properties"]["refresh_quota"].is_object());

        let delegate_tool = tools
            .iter()
            .find(|t| t["name"] == "delegate_task")
            .unwrap();
        assert!(delegate_tool["inputSchema"]["properties"]["model"].is_object());
        let start_tool = tools
            .iter()
            .find(|t| t["name"] == "start_sub_agent")
            .unwrap();
        assert!(start_tool["inputSchema"]["properties"]["model"].is_object());

        let nested_env = RelayEnv {
            depth: 1,
            max_depth: 2,
            ..child_env
        };
        assert_eq!(
            build_tools_list_payload(&nested_env)["tools"]
                .as_array()
                .unwrap()
                .len(),
            8
        );
    }

    #[test]
    fn initialize_payload_injects_instructions_only_below_depth_limit() {
        let base = RelayEnv {
            internal_url: "http://127.0.0.1:4321/internal/mcp".to_string(),
            session_token: "tok".to_string(),
            depth: 0,
            max_depth: 2,
        };

        let root_init = build_initialize_payload(&base, Some("2025-06-18"));
        assert_eq!(root_init["protocolVersion"], "2025-06-18");
        let instructions = root_init["instructions"]
            .as_str()
            .expect("instructions should be present when below depth limit");
        assert!(instructions.contains("delegation depth 0/2"));
        assert!(instructions.contains("list_agents"));
        assert!(instructions.contains("start_sub_agent"));
        assert!(instructions.contains("wait_sub_agents"));
        assert!(instructions.contains("close_sub_agent"));

        let fallback_init = build_initialize_payload(&base, Some("1999-01-01"));
        assert_eq!(fallback_init["protocolVersion"], "2024-11-05");
        assert!(fallback_init["instructions"].is_string());

        let ceiling_env = RelayEnv {
            depth: 2,
            max_depth: 2,
            ..base
        };
        let ceiling_init = build_initialize_payload(&ceiling_env, Some("2024-11-05"));
        assert!(
            ceiling_init.get("instructions").is_none(),
            "instructions must be omitted at depth ceiling for zero context pollution"
        );
    }
}
