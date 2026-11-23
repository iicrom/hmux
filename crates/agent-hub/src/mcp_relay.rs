use crate::protocol::{InternalAgentSummary, InternalDelegateRequest, InternalDelegateStreamItem};
use anyhow::{Context, Result};
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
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

pub fn build_tools_list_payload(env: &RelayEnv) -> Value {
    // Layer 1 defense: if depth >= max_depth, expose zero tools so child has zero context pollution.
    if env.depth_limit_reached() {
        return json!({ "tools": [] });
    }

    json!({
        "tools": [
            {
                "name": "list_agents",
                "description": "List available sub-agents allowed for delegation in the current project.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            },
            {
                "name": "delegate_task",
                "description": "Delegate a task to an allowed sub-agent and wait for its turn to complete.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "agent_id": {
                            "type": "string",
                            "description": "ID of the sub-agent to invoke"
                        },
                        "prompt": {
                            "type": "string",
                            "description": "Prompt/instructions for the sub-agent"
                        },
                        "sub_session_id": {
                            "type": "string",
                            "description": "Optional existing sub_session_id from a previous delegation to send a follow-up"
                        }
                    },
                    "required": ["agent_id", "prompt"],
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

pub async fn run_mcp_relay() -> Result<()> {
    let env = RelayEnv::from_env()?;
    let http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .context("Failed to build HTTP client for mcp-relay")?;

    let stdout_writer = Arc::new(Mutex::new(BufWriter::new(tokio::io::stdout())));
    let in_flight: Arc<Mutex<HashMap<String, JoinHandle<()>>>> =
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
                if let Some(handle) = in_flight.lock().await.remove(&key) {
                    handle.abort();
                }
            }
            continue;
        };

        match incoming.method.as_str() {
            "initialize" => {
                let requested_version = incoming
                    .params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("2024-11-05");
                let protocol_version = match requested_version {
                    "2024-11-05" | "2025-03-26" | "2025-06-18" => requested_version,
                    _ => "2024-11-05",
                };
                let resp = jsonrpc_ok(
                    id,
                    json!({
                        "protocolVersion": protocol_version,
                        "capabilities": {
                            "tools": {
                                "listChanged": false
                            }
                        },
                        "serverInfo": {
                            "name": "agent-hub",
                            "version": env!("CARGO_PKG_VERSION")
                        }
                    }),
                );
                write_jsonrpc_line(&stdout_writer, &resp).await?;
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
                in_flight.lock().await.insert(id_key, handle);
            }
            other => {
                let resp = jsonrpc_err(id, -32601, format!("Method not found: {other}"));
                write_jsonrpc_line(&stdout_writer, &resp).await?;
            }
        }
    }

    // Abort any remaining in-flight tasks on stdin EOF.
    let mut guard = in_flight.lock().await;
    for (_, handle) in guard.drain() {
        handle.abort();
    }

    Ok(())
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

    match tool_name {
        "list_agents" => {
            if env.depth_limit_reached() {
                return mcp_tool_error(id, "Recursion depth limit reached; no sub-agents available");
            }
            let url = format!("{}/agents", env.internal_url);
            let res = http
                .get(&url)
                .header("X-Hub-Token", &env.session_token)
                .send()
                .await;

            match res {
                Ok(resp) if resp.status().is_success() => {
                    match resp.json::<Vec<InternalAgentSummary>>().await {
                        Ok(agents) => {
                            let text = serde_json::to_string_pretty(&agents).unwrap_or_default();
                            mcp_tool_ok(id, text)
                        }
                        Err(err) => mcp_tool_error(id, format!("Failed to decode agents list: {err}")),
                    }
                }
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    mcp_tool_error(id, format!("Bridge rejected list_agents ({status}): {body}"))
                }
                Err(err) => mcp_tool_error(id, format!("Failed to reach bridge: {err}")),
            }
        }
        "delegate_task" => {
            if env.depth_limit_reached() {
                return mcp_tool_error(id, "Recursion depth limit reached; delegation denied");
            }
            let req_body: InternalDelegateRequest = match serde_json::from_value(args) {
                Ok(r) => r,
                Err(err) => return jsonrpc_err(id, -32602, format!("Invalid arguments: {err}")),
            };

            let url = format!("{}/delegate", env.internal_url);
            let res = http
                .post(&url)
                .header("X-Hub-Token", &env.session_token)
                .json(&req_body)
                .send()
                .await;

            let resp = match res {
                Ok(r) => r,
                Err(err) => return mcp_tool_error(id, format!("Failed to contact bridge: {err}")),
            };

            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return mcp_tool_error(id, format!("Delegation rejected ({status}): {body}"));
            }

            let mut stream = resp.bytes_stream();
            let mut buffer = String::new();
            let mut progress_count: u64 = 0;

            while let Some(chunk_res) = stream.next().await {
                let chunk = match chunk_res {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        return mcp_tool_error(id, format!("Stream interrupted during delegate_task: {err}"));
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
                        } => {
                            let payload = json!({
                                "sub_session_id": sub_session_id,
                                "final_response": final_response,
                                "status": status,
                            });
                            return mcp_tool_ok(
                                id,
                                serde_json::to_string(&payload).unwrap_or_default(),
                            );
                        }
                        InternalDelegateStreamItem::Error { message } => {
                            return mcp_tool_error(id, message);
                        }
                    }
                }
            }

            mcp_tool_error(id, "Bridge closed delegation stream before returning a result")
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
            ..child_env
        };
        let list = build_tools_list_payload(&root_env);
        let tools = list["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0]["name"], "list_agents");
        assert_eq!(tools[1]["name"], "delegate_task");
    }
}
