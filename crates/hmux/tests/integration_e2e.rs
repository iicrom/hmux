use hmux::config::{AgentDefinition, HubConfig, SubAgentModeMapping, SubAgentModelConfig};
use hmux::manager::SessionManager;
use hmux::protocol::WsEnvelope;
use hmux::server::build_router;
use futures::StreamExt;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio_tungstenite::connect_async;

const MOCK_AGENT_PY: &str = r#"#!/usr/bin/env python3
import json
import os
import subprocess
import sys
import threading
import time

log_dir = os.environ["MOCK_LOG_DIR"]
agent_tag = os.environ["MOCK_AGENT_TAG"]
pid_file = os.path.join(log_dir, f"{agent_tag}_{os.getpid()}.pid")
with open(pid_file, "w") as f:
    f.write(str(os.getpid()))

write_lock = threading.Lock()
cancelled_sessions = set()
pending_permissions = {}
mcp_servers_seen = []
configured_models = [m.strip() for m in os.environ.get("MOCK_MODELS", "").split(",") if m.strip()] or [
    "model-alpha",
    "model-beta",
]
mock_config_state = {"model": configured_models[0], "effort": "medium"}

def build_mock_config_options():
    return [
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": mock_config_state["model"],
            "options": [
                {"value": m, "name": m.replace("-", " ").title()}
                for m in configured_models
            ],
        },
        {
            "id": "effort",
            "name": "Effort",
            "category": "thought_level",
            "type": "select",
            "currentValue": mock_config_state["effort"],
            "options": [
                {"value": "low", "name": "Low"},
                {"value": "medium", "name": "Medium"},
                {"value": "high", "name": "High"},
            ],
        },
    ]

def send(obj):
    line = json.dumps(obj)
    with write_lock:
        sys.stdout.write(line + "\n")
        sys.stdout.flush()

def log_event(name, data):
    path = os.path.join(log_dir, f"{agent_tag}_events.jsonl")
    with open(path, "a") as f:
        f.write(json.dumps({"event": name, "data": data, "env": {
            "depth": os.environ.get("AGENT_HUB_DEPTH"),
            "max_depth": os.environ.get("AGENT_HUB_MAX_DEPTH"),
            "token": os.environ.get("AGENT_HUB_SESSION_TOKEN"),
            "call_stack": os.environ.get("AGENT_HUB_CALL_STACK"),
            "internal_url": os.environ.get("AGENT_HUB_INTERNAL_URL"),
        }}) + "\n")

def handle_prompt(req_id, params):
    session_id = params["sessionId"]
    prompt_blocks = params.get("prompt", [])
    text = "".join(b.get("text", "") for b in prompt_blocks if b.get("type") == "text")
    log_event("prompt", {"sessionId": session_id, "text": text})

    sys.stderr.write(f"[{agent_tag}] stderr: received prompt\n")
    sys.stderr.flush()

    send({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": session_id,
            "update": {
                "sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": f"Thinking about: {text[:40]}"}
            }
        }
    })

    if "PARALLEL_PERM_AND_TOOL" in text:
        perm_req_id = f"perm-par-{req_id}"
        ev = threading.Event()
        holder = {"result": None}
        pending_permissions[perm_req_id] = (ev, holder)
        send({
            "jsonrpc": "2.0",
            "id": perm_req_id,
            "method": "session/request_permission",
            "params": {
                "sessionId": session_id,
                "toolCall": {
                    "toolCallId": "tc-shell-1",
                    "title": "Run cargo test",
                    "kind": "execute",
                    "status": "pending",
                    "rawInput": {"command": "cargo test --workspace"}
                },
                "options": [
                    {"optionId": "allow_1", "name": "Allow Once", "kind": "allow_once"},
                    {"optionId": "reject_1", "name": "Reject", "kind": "reject_once"}
                ]
            }
        })
        time.sleep(0.05)
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "tool_call",
                    "toolCallId": "tc-search-1",
                    "title": "Search codebase",
                    "kind": "search",
                    "status": "completed"
                }
            }
        })
        ev.wait(timeout=15)
        outcome = (holder["result"] or {}).get("outcome", {})
        if session_id in cancelled_sessions or outcome.get("outcome") == "cancelled":
            cancelled_sessions.discard(session_id)
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "cancelled"}})
        else:
            send({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": session_id,
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": f"approved:{outcome.get('optionId')}"}
                    }
                }
            })
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        return

    if "LONG_RESPONSE" in text:
        body = "L" * 1200
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": body}
                }
            }
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        return

    if "QODER_ZERO_USAGE" in text:
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "usage_update",
                    "used": 18500,
                    "size": 200000
                }
            }
        })
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "qoder done"}
                }
            }
        })
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "stopReason": "end_turn",
                "usage": {
                    "totalTokens": 0,
                    "inputTokens": 0,
                    "outputTokens": 0,
                    "cachedReadTokens": 0,
                    "cachedWriteTokens": 0
                }
            }
        })
        return

    if "META_USAGE_ZERO_PROMPT" in text:
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "usage_update",
                    "used": 1550,
                    "size": 200000,
                    "_meta": {
                        "usage": {
                            "inputTokens": 1200,
                            "outputTokens": 350,
                            "cachedReadTokens": 400
                        }
                    }
                }
            }
        })
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "meta usage done"}
                }
            }
        })
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "stopReason": "end_turn",
                "usage": {
                    "totalTokens": 0,
                    "inputTokens": 0,
                    "outputTokens": 0,
                    "cachedReadTokens": 0,
                    "cachedWriteTokens": 0
                }
            }
        })
        return

    if "ASK_PERMISSION" in text:
        perm_req_id = f"perm-{req_id}"
        ev = threading.Event()
        holder = {"result": None}
        pending_permissions[perm_req_id] = (ev, holder)
        send({
            "jsonrpc": "2.0",
            "id": perm_req_id,
            "method": "session/request_permission",
            "params": {
                "sessionId": session_id,
                "toolCall": {
                    "toolCallId": "tc-1",
                    "title": "Write test file",
                    "kind": "edit",
                    "status": "pending"
                },
                "options": [
                    {"optionId": "allow_1", "name": "Allow Once", "kind": "allow_once"},
                    {"optionId": "reject_1", "name": "Reject", "kind": "reject_once"}
                ]
            }
        })
        ev.wait(timeout=15)
        outcome = (holder["result"] or {}).get("outcome", {})
        reply_text = f"permission_outcome={outcome.get('outcome')}:{outcome.get('optionId')}"
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": reply_text}
                }
            }
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        return

    if "ASK_ELICITATION_FORM" in text:
        elic_req_id = f"elic-form-{req_id}"
        ev = threading.Event()
        holder = {"result": None}
        pending_permissions[elic_req_id] = (ev, holder)
        send({
            "jsonrpc": "2.0",
            "id": elic_req_id,
            "method": "elicitation/create",
            "params": {
                "sessionId": session_id,
                "mode": "form",
                "message": "Configure deployment target",
                "requestedSchema": {
                    "type": "object",
                    "title": "Deployment Config",
                    "properties": {
                        "env": {
                            "type": "string",
                            "title": "Environment",
                            "oneOf": [
                                {"const": "staging", "title": "Staging"},
                                {"const": "prod", "title": "Production"}
                            ]
                        },
                        "replicas": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 10,
                            "default": 2
                        },
                        "dryRun": {
                            "type": "boolean",
                            "default": False
                        },
                        "features": {
                            "type": "array",
                            "items": {
                                "type": "string",
                                "enum": ["metrics", "tracing", "canary"]
                            }
                        }
                    },
                    "required": ["env", "replicas"]
                }
            }
        })
        ev.wait(timeout=15)
        res_obj = holder["result"] or {}
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "elicitation_form_result=" + json.dumps(res_obj, sort_keys=True)}
                }
            }
        })
        if session_id in cancelled_sessions:
            cancelled_sessions.discard(session_id)
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "cancelled"}})
        else:
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        return

    if "ASK_ELICITATION_URL" in text:
        elic_req_id = f"elic-url-{req_id}"
        ev = threading.Event()
        holder = {"result": None}
        pending_permissions[elic_req_id] = (ev, holder)
        send({
            "jsonrpc": "2.0",
            "id": elic_req_id,
            "method": "elicitation/create",
            "params": {
                "sessionId": session_id,
                "toolCallId": "tc-oauth-1",
                "mode": "url",
                "elicitationId": "elic-oauth-1",
                "url": "https://example.com/oauth/authorize",
                "message": "Complete OAuth sign-in in browser"
            }
        })
        ev.wait(timeout=15)
        res_obj = holder["result"] or {}
        if res_obj.get("action") == "accept":
            send({
                "jsonrpc": "2.0",
                "method": "elicitation/complete",
                "params": {
                    "elicitationId": "elic-oauth-1"
                }
            })
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "elicitation_url_result=" + json.dumps(res_obj, sort_keys=True)}
                }
            }
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        return

    if "SLOW_WAIT" in text:
        for _ in range(200):
            if session_id in cancelled_sessions:
                cancelled_sessions.discard(session_id)
                send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "cancelled"}})
                return
            time.sleep(0.05)
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        return

    if "DELEGATE_MCP" in text:
        assert len(mcp_servers_seen) == 1, f"Expected 1 MCP server, got {mcp_servers_seen}"
        srv = mcp_servers_seen[0]
        mcp_env = os.environ.copy()
        for item in srv.get("env", []):
            mcp_env[item["name"]] = item["value"]
        proc = subprocess.Popen(
            [srv["command"]] + srv.get("args", []),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=mcp_env,
        )
        def mcp_rpc(mid, method, mparams=None):
            msg = {"jsonrpc": "2.0", "id": mid, "method": method}
            if mparams is not None:
                msg["params"] = mparams
            proc.stdin.write(json.dumps(msg) + "\n")
            proc.stdin.flush()
            progress_events = []
            while True:
                line = proc.stdout.readline()
                if not line:
                    raise RuntimeError("MCP relay closed stdout unexpectedly")
                parsed = json.loads(line)
                if parsed.get("method") == "notifications/progress":
                    progress_events.append(parsed)
                    continue
                if parsed.get("id") == mid:
                    return parsed, progress_events

        mcp_rpc(1, "initialize", {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "mock"}})
        proc.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
        proc.stdin.flush()

        tools_resp, _ = mcp_rpc(2, "tools/list", {})
        agents_resp, _ = mcp_rpc(3, "tools/call", {"name": "list_agents", "arguments": {}})
        delegate_resp, progress = mcp_rpc(4, "tools/call", {
            "name": "delegate_task",
            "arguments": {"agent_id": "codex", "prompt": "Inspect repo safely"},
            "_meta": {"progressToken": "tok-1"}
        })
        proc.stdin.close()
        proc.wait(timeout=5)

        summary = {
            "tools": [t["name"] for t in tools_resp["result"]["tools"]],
            "list_agents": json.loads(agents_resp["result"]["content"][0]["text"]),
            "delegate": json.loads(delegate_resp["result"]["content"][0]["text"]),
            "progress_count": len(progress),
        }
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": json.dumps(summary)}
                }
            }
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        return

    if "REPORT_USAGE" in text:
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "usage_update",
                    "used": 42000,
                    "size": 200000,
                    "cost": {"amount": 0.15, "currency": "USD"}
                }
            }
        })
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": f"[{agent_tag}] usage reported"}
                }
            }
        })
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "stopReason": "end_turn",
                "usage": {
                    "totalTokens": 42000,
                    "inputTokens": 40000,
                    "outputTokens": 2000
                }
            }
        })
        return

    if "MOCK_SLEEP:" in text:
        try:
            dur = float(text.split("MOCK_SLEEP:", 1)[1].split()[0])
        except Exception:
            dur = 1.0
        elapsed = 0.0
        while elapsed < dur:
            if session_id in cancelled_sessions:
                cancelled_sessions.discard(session_id)
                send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "cancelled"}})
                return
            time.sleep(0.05)
            elapsed += 0.05

    cur_mode = mock_mode_state.get("current")
    mode_prefix = f"|mode={cur_mode}" if cur_mode else ""
    model_prefix = (
        f"|model={mock_config_state['model']}"
        if os.environ.get("MOCK_REPORT_MODEL") == "1"
        else ""
    )
    send({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": session_id,
            "update": {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": f"[{agent_tag}{mode_prefix}{model_prefix}] echo: {text}"}
            }
        }
    })
    done_res = {"stopReason": "end_turn"}
    if os.environ.get("MOCK_USAGE") == "1":
        done_res["usage"] = {"totalTokens": 150, "inputTokens": 100, "outputTokens": 50}
    send({"jsonrpc": "2.0", "id": req_id, "result": done_res})

mock_mode_state = {"current": None}

for raw_line in sys.stdin:
    line = raw_line.strip()
    if not line:
        continue
    msg = json.loads(line)
    # Response to our outgoing request (e.g. session/request_permission)
    if "method" not in msg and "id" in msg:
        rid = msg["id"]
        if rid in pending_permissions:
            ev, holder = pending_permissions.pop(rid)
            holder["result"] = msg.get("result")
            ev.set()
        continue

    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}

    if method == "initialize":
        log_event("initialize", params)
        caps = {}
        hist_caps_mode = os.environ.get("MOCK_HISTORY_CAPS", "")
        if hist_caps_mode == "full":
            caps = {
                "loadSession": True,
                "sessionCapabilities": {
                    "list": {},
                    "resume": {},
                    "delete": {}
                }
            }
        elif hist_caps_mode == "resume_only":
            caps = {
                "loadSession": False,
                "sessionCapabilities": {
                    "list": {},
                    "resume": {}
                }
            }
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": 1,
                "agentCapabilities": caps,
                "agentInfo": {"name": agent_tag, "version": "0.1"}
            }
        })
    elif method == "session/list":
        log_event("session/list", params)
        hist_file = os.environ.get("MOCK_HISTORY_FILE", "")
        items = []
        if hist_file and os.path.exists(hist_file):
            with open(hist_file, "r") as f:
                items = json.load(f)
        if os.environ.get("MOCK_IGNORE_LIST_CWD") != "1" and params.get("cwd"):
            items = [x for x in items if x.get("cwd") == params.get("cwd")]
        page_size = int(os.environ.get("MOCK_PAGE_SIZE", "0"))
        cursor = params.get("cursor")
        start = int(cursor) if cursor else 0
        if page_size > 0:
            sliced = items[start:start + page_size]
            next_cursor = str(start + page_size) if (start + page_size) < len(items) else None
        else:
            sliced = items[start:]
            next_cursor = None
        result = {"sessions": sliced}
        if next_cursor is not None:
            result["nextCursor"] = next_cursor
        send({"jsonrpc": "2.0", "id": req_id, "result": result})
    elif method == "session/delete":
        log_event("session/delete", params)
        sid = params.get("sessionId")
        hist_file = os.environ.get("MOCK_HISTORY_FILE", "")
        if hist_file and os.path.exists(hist_file):
            with open(hist_file, "r") as f:
                items = json.load(f)
            items = [x for x in items if x.get("sessionId") != sid]
            with open(hist_file, "w") as f:
                json.dump(items, f)
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
    elif method == "session/load":
        mcp_servers_seen = params.get("mcpServers", [])
        log_event("session/load", params)
        sid = params["sessionId"]
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "user_message_chunk",
                    "messageId": "hist-u-1",
                    "content": {"type": "text", "text": "Fix login bug"}
                }
            }
        })
        # Also exercise loose tool_call without `title` field (real-world agent compatibility)
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "tool_call",
                    "toolCallId": "hist-tc-1",
                    "name": "read_auth_rs",
                    "args": {"path": "src/auth.rs"},
                    "status": "completed"
                }
            }
        })
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": "hist-a-1",
                    "content": {"type": "text", "text": "Historical reply: fixed auth token check."}
                }
            }
        })
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "session_info_update",
                    "title": "Auth Token Fix (Updated)",
                    "updatedAt": "2026-11-26T15:00:00Z"
                }
            }
        })
        res_obj = {}
        if os.environ.get("MOCK_CONFIG_OPTIONS") == "1":
            res_obj["configOptions"] = build_mock_config_options()
        send({"jsonrpc": "2.0", "id": req_id, "result": res_obj})
    elif method == "session/resume":
        mcp_servers_seen = params.get("mcpServers", [])
        log_event("session/resume", params)
        res_obj = {}
        if os.environ.get("MOCK_CONFIG_OPTIONS") == "1":
            res_obj["configOptions"] = build_mock_config_options()
        send({"jsonrpc": "2.0", "id": req_id, "result": res_obj})
    elif method == "session/new":
        mcp_servers_seen = params.get("mcpServers", [])
        log_event("session/new", params)
        slow_delay = float(os.environ.get("MOCK_SLOW_NEW_SEC", "0"))
        if slow_delay > 0:
            time.sleep(slow_delay)
        result = {"sessionId": f"sess-{agent_tag}-{os.getpid()}"}
        if os.environ.get("MOCK_MODES"):
            modes = [m.strip() for m in os.environ["MOCK_MODES"].split(",") if m.strip()]
            if modes:
                cur_m = os.environ.get("MOCK_INITIAL_MODE", modes[0])
                mock_mode_state["current"] = cur_m
                result["modes"] = {
                    "currentModeId": cur_m,
                    "availableModes": [
                        {"id": m, "name": m.upper(), "description": f"Mode {m}"}
                        for m in modes
                    ],
                }
        if os.environ.get("MOCK_CONFIG_OPTIONS") == "1":
            mock_config_state["model"] = configured_models[0]
            mock_config_state["effort"] = "medium"
            result["configOptions"] = build_mock_config_options()
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": result
        })
        if os.environ.get("MOCK_AVAILABLE_COMMANDS") == "1":
            send({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": result["sessionId"],
                    "update": {
                        "sessionUpdate": "available_commands_update",
                        "availableCommands": [
                            {
                                "name": "review",
                                "description": "Review current git changes"
                            },
                            {
                                "name": "plan",
                                "description": "Create an implementation plan",
                                "input": {"hint": "<task description>"}
                            }
                        ]
                    }
                }
            })
    elif method == "session/set_config_option":
        log_event("session/set_config_option", params)
        cid = params.get("configId")
        val = params.get("value")
        if cid == "model" and val in configured_models:
            mock_config_state["model"] = val
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"configOptions": build_mock_config_options()}
            })
        elif cid == "effort" and val in ("low", "medium", "high"):
            mock_config_state["effort"] = val
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"configOptions": build_mock_config_options()}
            })
        else:
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32602, "message": f"Invalid config option: {cid}={val}"}
            })
    elif method == "session/set_mode":
        log_event("session/set_mode", params)
        mode_id = params.get("modeId")
        allowed = [m.strip() for m in os.environ.get("MOCK_MODES", "").split(",") if m.strip()]
        if allowed and mode_id in allowed:
            mock_mode_state["current"] = mode_id
            send({"jsonrpc": "2.0", "id": req_id, "result": {}})
            sid = params.get("sessionId")
            if sid:
                send({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": sid,
                        "update": {
                            "sessionUpdate": "current_mode_update",
                            "currentModeId": mode_id,
                        }
                    }
                })
        else:
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32602, "message": f"Invalid modeId: {mode_id}"}
            })
    elif method == "session/prompt":
        t = threading.Thread(target=handle_prompt, args=(req_id, params), daemon=True)
        t.start()
    elif method == "session/cancel":
        sid = params.get("sessionId")
        if sid:
            cancelled_sessions.add(sid)
        log_event("session/cancel", params)
"#;

fn write_mock_agent_script(dir: &Path) -> PathBuf {
    let script = dir.join("mock_agent.py");
    std::fs::write(&script, MOCK_AGENT_PY).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
    }
    script
}

fn read_recorded_events(log_dir: &Path, tag: &str) -> Vec<Value> {
    let path = log_dir.join(format!("{tag}_events.jsonl"));
    if !path.exists() {
        return Vec::new();
    }
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn read_recorded_pids(log_dir: &Path) -> Vec<i32> {
    let mut pids = Vec::new();
    for entry in std::fs::read_dir(log_dir).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) == Some("pid")
            && let Ok(raw) = std::fs::read_to_string(&p)
            && let Ok(pid) = raw.trim().parse::<i32>()
        {
            pids.push(pid);
        }
    }
    pids
}

fn is_pid_alive(pid: i32) -> bool {
    #[cfg(unix)]
    {
        use rustix::process::{Pid, test_kill_process};
        if let Some(p) = Pid::from_raw(pid) {
            return test_kill_process(p).is_ok();
        }
        false
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

async fn start_test_server(
    agents: Vec<AgentDefinition>,
) -> (
    String,
    Arc<SessionManager>,
    tokio::task::JoinHandle<()>,
) {
    let cfg = HubConfig {
        bind: "127.0.0.1:0".to_string(),
        auth_token: None,
        agents,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let manager = SessionManager::new(cfg, format!("{base_url}/internal/mcp"));
    manager
        .set_relay_executable(Some(PathBuf::from(env!("CARGO_BIN_EXE_hmux"))))
        .await;
    let app = build_router(manager.clone(), None);
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (base_url, manager, handle)
}

#[tokio::test]
async fn phase2_and_3_acp_lifecycle_permissions_cancel_and_no_orphans() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("ordinary_project");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();

    let script = write_mock_agent_script(temp.path());

    let mut env_a = HashMap::new();
    env_a.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_a.insert("MOCK_AGENT_TAG".to_string(), "agent_a".to_string());

    let mut env_b = HashMap::new();
    env_b.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_b.insert("MOCK_AGENT_TAG".to_string(), "agent_b".to_string());

    let agents = vec![
        AgentDefinition {
            id: "agent_a".to_string(),
            name: "Agent A".to_string(),
            description: "Mock A".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_a,
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "agent_b".to_string(),
            name: "Agent B".to_string(),
            description: "Mock B".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_b,
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "missing_bin".to_string(),
            name: "Missing".to_string(),
            description: "Missing".to_string(),
            command: "/definitely/does/not/exist/hmux-missing-binary".to_string(),
            args: vec![],
            env: HashMap::new(),
            context_window: None,
            ..Default::default()
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // Connect WebSocket
    let ws_url = format!("{}/ws", base_url.replace("http://", "ws://"));
    let (mut ws, _) = connect_async(&ws_url).await.unwrap();

    // Verify NotFound executable error message is clear
    let missing_resp = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "missing_bin", "cwd": project_dir }))
        .send()
        .await
        .unwrap();
    assert!(!missing_resp.status().is_success());
    let missing_body: Value = missing_resp.json().await.unwrap();
    assert!(
        missing_body["error"]
            .as_str()
            .unwrap()
            .contains("not found"),
        "Expected clear NotFound error, got {missing_body}"
    );

    // Create two concurrent sessions
    let s1: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "agent_a", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let s2: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "agent_b", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let tab1 = s1["tab_id"].as_str().unwrap().to_string();
    let tab2 = s2["tab_id"].as_str().unwrap().to_string();
    assert!(!s1["collaboration_enabled"].as_bool().unwrap());

    // Verify initialize had fs/terminal disabled and ordinary project received mcpServers: []
    let evs_a = read_recorded_events(&log_dir, "agent_a");
    let init_ev = evs_a.iter().find(|e| e["event"] == "initialize").unwrap();
    let caps = &init_ev["data"]["clientCapabilities"];
    assert_eq!(caps["terminal"], json!(false));
    assert_eq!(caps["fs"]["readTextFile"], json!(false));
    assert_eq!(caps["fs"]["writeTextFile"], json!(false));
    assert_eq!(caps["elicitation"], json!({ "form": {}, "url": {} }));

    let new_ev = evs_a.iter().find(|e| e["event"] == "session/new").unwrap();
    assert_eq!(new_ev["data"]["mcpServers"], json!([]));

    // Trigger permission flow on tab1 and slow wait + cancel on tab2 concurrently
    let resp_p1 = client
        .post(format!("{base_url}/api/sessions/{tab1}/prompt"))
        .json(&json!({ "text": "ASK_PERMISSION please" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_p1.status(), reqwest::StatusCode::ACCEPTED);

    let resp_p2 = client
        .post(format!("{base_url}/api/sessions/{tab2}/prompt"))
        .json(&json!({ "text": "SLOW_WAIT" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_p2.status(), reqwest::StatusCode::ACCEPTED);

    // Wait for permission_requested event on WS for tab1
    let mut perm_request_id = None;
    let mut saw_stderr_tab1 = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(msg))) = tokio::time::timeout(Duration::from_millis(500), ws.next()).await
            && let tokio_tungstenite::tungstenite::Message::Text(txt) = msg
        {
            let env: WsEnvelope = serde_json::from_str(&txt).unwrap();
            if env.tab_id == tab1 && matches!(env.event_type, hmux::protocol::WsEventType::AgentStderr) {
                saw_stderr_tab1 = true;
            }
            if env.tab_id == tab1
                && matches!(env.event_type, hmux::protocol::WsEventType::PermissionRequested)
            {
                perm_request_id = env.payload["request_id"].as_str().map(str::to_string);
                break;
            }
        }
    }
    let req_id = perm_request_id.expect("Did not receive permission_requested on WebSocket");
    assert!(saw_stderr_tab1, "Expected agent_stderr event for tab1");

    // Approve permission
    let approve_resp = client
        .post(format!("{base_url}/api/permissions/{req_id}"))
        .json(&json!({ "outcome": "selected", "option_id": "allow_1" }))
        .send()
        .await
        .unwrap();
    assert!(approve_resp.status().is_success());

    // Cancel tab2 while it is in SLOW_WAIT
    let cancel_resp = client
        .post(format!("{base_url}/api/sessions/{tab2}/cancel"))
        .send()
        .await
        .unwrap();
    assert!(cancel_resp.status().is_success());

    // Wait for tab1 and tab2 to reach Idle via WS
    let mut tab1_idle = false;
    let mut tab2_idle = false;
    let deadline2 = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline2 && !(tab1_idle && tab2_idle) {
        if let Ok(Some(Ok(msg))) = tokio::time::timeout(Duration::from_millis(500), ws.next()).await
            && let tokio_tungstenite::tungstenite::Message::Text(txt) = msg
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && matches!(env.event_type, hmux::protocol::WsEventType::SessionStatus)
            && env.payload["status"] == json!("idle")
        {
            if env.tab_id == tab1 {
                tab1_idle = true;
            } else if env.tab_id == tab2 {
                tab2_idle = true;
            }
        }
    }
    assert!(tab1_idle, "tab1 did not return to idle after permission approval");
    assert!(tab2_idle, "tab2 did not return to idle after cancel");

    // Verify in-memory event history captured tab1's permission_outcome response
    let events_tab1: Vec<WsEnvelope> = client
        .get(format!("{base_url}/api/sessions/{tab1}/events"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let joined = serde_json::to_string(&events_tab1).unwrap();
    assert!(joined.contains("permission_outcome=selected:allow_1"));

    // Shutdown all and verify zero orphan subprocesses
    let pids = read_recorded_pids(&log_dir);
    assert_eq!(pids.len(), 2);
    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in pids {
        assert!(!is_pid_alive(pid), "Orphan process {pid} still alive!");
    }

    server_handle.abort();
}

#[tokio::test]
async fn phase4_collaboration_mcp_relay_and_anti_recursion() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("collab_project");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(project_dir.join(".agents")).unwrap();
    std::fs::write(
        project_dir.join(".agents/hub.json"),
        r#"{
            "collaboration": {
                "enabled": true,
                "allowedSubAgents": ["codex"],
                "maxDepth": 1,
                "maxFanOut": 1,
                "subAgentMode": "read-only"
            }
        }"#,
    )
    .unwrap();

    let script = write_mock_agent_script(temp.path());

    let mut env_claude = HashMap::new();
    env_claude.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_claude.insert("MOCK_AGENT_TAG".to_string(), "claude".to_string());

    let mut env_codex = HashMap::new();
    env_codex.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_codex.insert("MOCK_AGENT_TAG".to_string(), "codex".to_string());

    let mut env_agy = HashMap::new();
    env_agy.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_agy.insert("MOCK_AGENT_TAG".to_string(), "agy".to_string());

    let agents = vec![
        AgentDefinition {
            id: "claude".to_string(),
            name: "Claude Code".to_string(),
            description: "Main".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_claude,
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "codex".to_string(),
            name: "Codex CLI".to_string(),
            description: "Reviewer".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_codex,
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "agy".to_string(),
            name: "Antigravity CLI".to_string(),
            description: "Analyzer".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_agy,
            context_window: None,
            allow_as_sub_agent: false,
            sub_agent_modes: SubAgentModeMapping::default(),
            sub_agent_models: SubAgentModelConfig::default(),
            quota: None,
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // Start root claude session
    let root: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "claude", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let root_tab_id = root["tab_id"].as_str().unwrap().to_string();
    assert_eq!(root["collaboration_enabled"], json!(true));

    // Trigger DELEGATE_MCP which runs real `hmux mcp-relay` over stdio
    let prompt_resp = client
        .post(format!("{base_url}/api/sessions/{root_tab_id}/prompt"))
        .json(&json!({ "text": "DELEGATE_MCP" }))
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_resp.status(), reqwest::StatusCode::ACCEPTED);

    // Wait for root session to become idle after delegation completes
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let root_snap = sessions.iter().find(|s| s["tab_id"] == root_tab_id).unwrap();
        if root_snap["status"] == "idle" && !root_snap["child_tab_ids"].as_array().unwrap().is_empty() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Timed out waiting for delegation completion"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // Inspect child session created by delegation
    let sessions: Vec<Value> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let child_snap = sessions
        .iter()
        .find(|s| s["parent_tab_id"] == root_tab_id)
        .expect("Expected nested child session");
    assert_eq!(child_snap["agent_id"], "codex");
    assert_eq!(child_snap["depth"], 1);
    assert_eq!(child_snap["sub_agent_mode"], "read-only");
    assert_eq!(child_snap["call_stack"], json!(["claude", "codex"]));

    // Verify child received mcpServers: [] and read-only prompt prefix
    let codex_events = read_recorded_events(&log_dir, "codex");
    let codex_new = codex_events.iter().find(|e| e["event"] == "session/new").unwrap();
    assert_eq!(codex_new["data"]["mcpServers"], json!([]));
    assert_eq!(codex_new["env"]["depth"], "1");
    assert_eq!(codex_new["env"]["max_depth"], "1");
    let codex_prompt = codex_events.iter().find(|e| e["event"] == "prompt").unwrap();
    assert!(
        codex_prompt["data"]["text"]
            .as_str()
            .unwrap()
            .contains("[Read-Only Sub-Agent Mode]")
    );

    // Verify root events contain delegation summary & progress heartbeats
    let claude_events = read_recorded_events(&log_dir, "claude");
    let claude_new = claude_events.iter().find(|e| e["event"] == "session/new").unwrap();
    assert_eq!(claude_new["data"]["mcpServers"].as_array().unwrap().len(), 1);
    let root_token = claude_new["env"]["token"].as_str().unwrap().to_string();
    let child_token = codex_new["env"]["token"].as_str().unwrap().to_string();

    let root_ws_events: Vec<WsEnvelope> = client
        .get(format!("{base_url}/api/sessions/{root_tab_id}/events"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ws_joined = serde_json::to_string(&root_ws_events).unwrap();
    assert!(ws_joined.contains("list_agents"));
    assert!(ws_joined.contains("delegate_task"));
    assert!(ws_joined.contains("[codex] echo:"));

    // Layer-1 Anti-Recursion: run real `hmux mcp-relay` with depth=1, max_depth=1
    let mut relay_child = Command::new(env!("CARGO_BIN_EXE_hmux"))
        .arg("mcp-relay")
        .env("AGENT_HUB_INTERNAL_URL", format!("{base_url}/internal/mcp"))
        .env("AGENT_HUB_SESSION_TOKEN", &child_token)
        .env("AGENT_HUB_DEPTH", "1")
        .env("AGENT_HUB_MAX_DEPTH", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut relay_in = relay_child.stdin.take().unwrap();
    let mut relay_out = BufReader::new(relay_child.stdout.take().unwrap()).lines();
    relay_in
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\"}}\n")
        .await
        .unwrap();
    relay_in
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{}}\n")
        .await
        .unwrap();
    relay_in.flush().await.unwrap();
    drop(relay_in);
    let init_line = relay_out.next_line().await.unwrap().unwrap();
    let init_val: Value = serde_json::from_str(&init_line).unwrap();
    assert!(init_val["result"].get("instructions").is_none());
    let tools_line = relay_out.next_line().await.unwrap().unwrap();
    let tools_val: Value = serde_json::from_str(&tools_line).unwrap();
    assert_eq!(tools_val["result"]["tools"], json!([]));
    let _ = relay_child.wait().await;

    // Layer-2 Anti-Recursion: using child_token directly against Bridge MUST return 403
    let child_delegate_attempt = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &child_token)
        .json(&json!({ "agent_id": "agy", "prompt": "try escalate" }))
        .send()
        .await
        .unwrap();
    assert_eq!(child_delegate_attempt.status(), reqwest::StatusCode::FORBIDDEN);

    // Allowlist check: root delegating to non-whitelisted "agy" MUST return 403
    let disallowed_attempt = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({ "agent_id": "agy", "prompt": "not allowed" }))
        .send()
        .await
        .unwrap();
    assert_eq!(disallowed_attempt.status(), reqwest::StatusCode::FORBIDDEN);

    // Cycle check: root delegating to self "claude" MUST return 403
    let self_attempt = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({ "agent_id": "claude", "prompt": "self loop" }))
        .send()
        .await
        .unwrap();
    assert_eq!(self_attempt.status(), reqwest::StatusCode::FORBIDDEN);

    // maxFanOut check: maxFanOut counts only concurrently active children.
    // Start a slow turn on the existing idle codex child so 1 child is active,
    // then creating a 2nd child MUST return 429 TOO_MANY_REQUESTS.
    let child_id = child_snap["tab_id"].as_str().unwrap().to_string();
    let keep_busy = client
        .post(format!("{base_url}/internal/mcp/start"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "codex",
            "sub_session_id": child_id,
            "prompt": "MOCK_SLEEP:5.0 keep active"
        }))
        .send()
        .await
        .unwrap();
    assert!(keep_busy.status().is_success());

    let fanout_attempt = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({ "agent_id": "codex", "prompt": "second child" }))
        .send()
        .await
        .unwrap();
    assert_eq!(fanout_attempt.status(), reqwest::StatusCode::TOO_MANY_REQUESTS);

    // Shutdown all and ensure zero orphan processes
    let pids = read_recorded_pids(&log_dir);
    assert_eq!(pids.len(), 2);
    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in pids {
        assert!(!is_pid_alive(pid), "Orphan process {pid} still alive!");
    }

    server_handle.abort();
}

#[tokio::test]
async fn phase3_and_4_cascade_cancel_close_and_project_check() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("collab_project");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(project_dir.join(".agents")).unwrap();
    std::fs::write(
        project_dir.join(".agents/hub.json"),
        r#"{
            "collaboration": {
                "enabled": true,
                "allowedSubAgents": ["codex"],
                "maxDepth": 5,
                "maxFanOut": 3,
                "subAgentMode": "read-only"
            }
        }"#,
    )
    .unwrap();

    let script = write_mock_agent_script(temp.path());

    let mut env_claude = HashMap::new();
    env_claude.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_claude.insert("MOCK_AGENT_TAG".to_string(), "claude".to_string());

    let mut env_codex = HashMap::new();
    env_codex.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_codex.insert("MOCK_AGENT_TAG".to_string(), "codex".to_string());

    let agents = vec![
        AgentDefinition {
            id: "claude".to_string(),
            name: "Claude Code".to_string(),
            description: "Main".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_claude,
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "codex".to_string(),
            name: "Codex CLI".to_string(),
            description: "Reviewer".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_codex,
            context_window: None,
            ..Default::default()
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // Test GET /api/projects/check
    let check: Value = client
        .get(format!("{base_url}/api/projects/check"))
        .query(&[("cwd", project_dir.to_str().unwrap())])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(check["collaboration_enabled"], true);
    assert_eq!(check["max_depth"], 3);
    assert_eq!(check["sub_agent_mode"], "read-only");

    // Start root session
    let root: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "claude", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let root_tab_id = root["tab_id"].as_str().unwrap().to_string();

    let claude_events = read_recorded_events(&log_dir, "claude");
    let claude_new = claude_events.iter().find(|e| e["event"] == "session/new").unwrap();
    let root_token = claude_new["env"]["token"].as_str().unwrap().to_string();

    // Start a long-running child delegation via /internal/mcp/delegate (SLOW_WAIT)
    let delegate_client = client.clone();
    let delegate_url = format!("{base_url}/internal/mcp/delegate");
    let delegate_task = tokio::spawn(async move {
        let resp = delegate_client
            .post(&delegate_url)
            .header("X-Hub-Token", &root_token)
            .json(&json!({ "agent_id": "codex", "prompt": "SLOW_WAIT" }))
            .send()
            .await
            .unwrap();
        resp.text().await.unwrap()
    });

    // Wait for child session to be created and running
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let child_tab_id = loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(child) = sessions.iter().find(|s| s["parent_tab_id"] == root_tab_id)
            && child["status"] == "running"
        {
            break child["tab_id"].as_str().unwrap().to_string();
        }
        assert!(tokio::time::Instant::now() < deadline, "Child never started running");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    // Cascade Cancel on root -> child should receive session/cancel and finish with status=cancelled
    let cancel_res = client
        .post(format!("{base_url}/api/sessions/{root_tab_id}/cancel"))
        .send()
        .await
        .unwrap();
    assert!(cancel_res.status().is_success());

    let stream_text = tokio::time::timeout(Duration::from_secs(10), delegate_task)
        .await
        .expect("Delegation did not finish after cascade cancel")
        .unwrap();
    assert!(
        stream_text.contains(r#""status":"cancelled""#),
        "Expected cancelled result in stream: {stream_text}"
    );

    // Cascade Close on root -> both root and child removed and processes killed
    let del_res = client
        .delete(format!("{base_url}/api/sessions/{root_tab_id}"))
        .send()
        .await
        .unwrap();
    assert!(del_res.status().is_success());

    let remaining: Vec<Value> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(remaining.is_empty(), "Expected 0 sessions after cascade close, got {remaining:?}");
    let _ = child_tab_id;

    let pids = read_recorded_pids(&log_dir);
    assert_eq!(pids.len(), 2);
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in pids {
        assert!(!is_pid_alive(pid), "Orphan process {pid} still alive after cascade close!");
    }

    let _ = manager;
    server_handle.abort();
}

#[tokio::test]
async fn phase5_static_web_dir_serving() {
    let temp = TempDir::new().unwrap();
    std::fs::write(
        temp.path().join("index.html"),
        "<!doctype html><html><body>Hmux Test UI</body></html>",
    )
    .unwrap();

    let cfg = HubConfig::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let manager = SessionManager::new(cfg, format!("{base_url}/internal/mcp"));
    let app = build_router(manager, Some(temp.path().to_path_buf()));
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let body = client
        .get(format!("{base_url}/"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(body.contains("Hmux Test UI"));

    handle.abort();
}

#[tokio::test]
async fn slow_session_new_does_not_block_session_creation() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("slow_project");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();

    let script = write_mock_agent_script(temp.path());

    let mut env_slow = HashMap::new();
    env_slow.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_slow.insert("MOCK_AGENT_TAG".to_string(), "slow_agent".to_string());
    env_slow.insert("MOCK_SLOW_NEW_SEC".to_string(), "1.3".to_string());

    let agents = vec![AgentDefinition {
        id: "slow_agent".to_string(),
        name: "Slow Agent".to_string(),
        description: "Simulates slow session/new".to_string(),
        command: script.display().to_string(),
        args: vec![],
        env: env_slow,
        context_window: None,
        ..Default::default()
    }];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. POST /api/sessions returns fast (~600ms) with status="starting" instead of hanging
    let t0 = tokio::time::Instant::now();
    let snap: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "slow_agent", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let elapsed = t0.elapsed();
    assert!(
        elapsed < Duration::from_millis(1150),
        "Expected non-blocking session creation return, took {elapsed:?}"
    );
    assert_eq!(snap["status"], "starting");
    let tab_id = snap["tab_id"].as_str().unwrap().to_string();

    // 2. Sending a prompt while still "starting" queues cleanly and executes once ready
    let prompt_res = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "queued during startup" }))
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_res.status(), reqwest::StatusCode::ACCEPTED);

    // Wait for background session/new + queued prompt turn to complete
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let events: Vec<WsEnvelope> = client
            .get(format!("{base_url}/api/sessions/{tab_id}/events"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let joined = serde_json::to_string(&events).unwrap();
        if joined.contains("[slow_agent] echo: queued during startup") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Queued prompt on slow-starting session did not complete in time"
        );
        tokio::time::sleep(Duration::from_millis(80)).await;
    }

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn agent_crud_persistence_fs_browse_and_context_window() {
    let temp = TempDir::new().unwrap();
    let cfg_path = temp.path().join("agents.json");
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("repo_ctx");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(project_dir.join(".git")).unwrap();
    std::fs::create_dir_all(project_dir.join("sub_folder")).unwrap();
    let script = write_mock_agent_script(temp.path());

    let (base_url, manager, server_handle) = start_test_server(vec![]).await;
    manager.set_config_path(Some(cfg_path.clone())).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. Create agent via POST /api/agents with context_window
    let mut env_map = HashMap::new();
    env_map.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_map.insert("MOCK_AGENT_TAG".to_string(), "custom_ctx".to_string());

    let create_res = client
        .post(format!("{base_url}/api/agents"))
        .json(&json!({
            "id": "custom_ctx",
            "name": "Custom Agent",
            "description": "Added via frontend API",
            "command": script.display().to_string(),
            "args": [],
            "env": env_map,
            "context_window": 128000
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_res.status(), reqwest::StatusCode::CREATED);
    let created: Value = create_res.json().await.unwrap();
    assert_eq!(created["id"], "custom_ctx");
    assert_eq!(created["context_window"], 128000);
    assert_eq!(created["installed"], true);

    // Verify persisted to agents.json
    let persisted_cfg = hmux::config::load_or_create_global_config(&cfg_path).unwrap();
    assert_eq!(persisted_cfg.agents.len(), 1);
    assert_eq!(persisted_cfg.agents[0].context_window, Some(128000));

    // Duplicate ID returns 409 Conflict
    let dup_res = client
        .post(format!("{base_url}/api/agents"))
        .json(&json!({
            "id": "custom_ctx",
            "name": "Dup",
            "command": "echo"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(dup_res.status(), reqwest::StatusCode::CONFLICT);

    // 2. Update agent via PUT /api/agents/{id}
    let update_res = client
        .put(format!("{base_url}/api/agents/custom_ctx"))
        .json(&json!({
            "name": "Custom Agent Updated",
            "description": "Updated desc",
            "command": script.display().to_string(),
            "args": [],
            "env": env_map,
            "context_window": 256000
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(update_res.status(), reqwest::StatusCode::OK);
    let updated: Value = update_res.json().await.unwrap();
    assert_eq!(updated["name"], "Custom Agent Updated");
    assert_eq!(updated["context_window"], 256000);

    // 3. Filesystem browse & mkdir endpoints
    let browse: Value = client
        .get(format!("{base_url}/api/fs/browse"))
        .query(&[("path", temp.path().to_str().unwrap())])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let entries = browse["entries"].as_array().unwrap();
    let repo_entry = entries.iter().find(|e| e["name"] == "repo_ctx").unwrap();
    assert_eq!(repo_entry["is_git_repo"], true);

    let mkdir_res = client
        .post(format!("{base_url}/api/fs/mkdir"))
        .json(&json!({
            "parent_path": project_dir,
            "name": "created_via_dialog"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(mkdir_res.status(), reqwest::StatusCode::CREATED);
    assert!(project_dir.join("created_via_dialog").is_dir());

    // 4. Context Window tracking via usage_update & PromptResponse.usage
    let snap: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "custom_ctx", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(snap["context_window"], 256000);
    let tab_id = snap["tab_id"].as_str().unwrap().to_string();

    let prompt_res = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "REPORT_USAGE" }))
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_res.status(), reqwest::StatusCode::ACCEPTED);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let current = sessions.iter().find(|s| s["tab_id"] == tab_id).unwrap();
        if current["context_used"] == 42000
            && current["context_window"] == 200000
            && current["token_usage"]["input_tokens"] == 40000
        {
            assert_eq!(current["session_cost"]["amount"], 0.15);
            assert_eq!(current["session_cost"]["currency"], "USD");
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Context window usage_update did not reflect in SessionSnapshot: {current:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // 5. Delete agent via DELETE /api/agents/{id}
    let del_res = client
        .delete(format!("{base_url}/api/agents/custom_ctx"))
        .send()
        .await
        .unwrap();
    assert_eq!(del_res.status(), reqwest::StatusCode::OK);
    let persisted_after = hmux::config::load_or_create_global_config(&cfg_path).unwrap();
    assert!(persisted_after.agents.is_empty());

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn session_config_options_model_and_effort_roundtrip() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("repo_cfg");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();
    let script = write_mock_agent_script(temp.path());

    let mut env_map = HashMap::new();
    env_map.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_map.insert("MOCK_AGENT_TAG".to_string(), "cfg_agent".to_string());
    env_map.insert("MOCK_CONFIG_OPTIONS".to_string(), "1".to_string());

    let agents = vec![AgentDefinition {
        id: "cfg_agent".to_string(),
        name: "Config Agent".to_string(),
        description: "Test model & effort config options".to_string(),
        command: script.display().to_string(),
        args: vec![],
        env: env_map,
        context_window: None,
        ..Default::default()
    }];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let ws_url = format!("{}/ws", base_url.replace("http://", "ws://"));
    let (mut ws_stream, _) = connect_async(&ws_url).await.unwrap();

    let snap: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "cfg_agent", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tab_id = snap["tab_id"].as_str().unwrap().to_string();
    let initial_opts = snap["config_options"].as_array().unwrap();
    assert_eq!(initial_opts.len(), 2);
    assert_eq!(initial_opts[0]["id"], "model");
    assert_eq!(initial_opts[0]["currentValue"], "model-alpha");
    assert_eq!(initial_opts[1]["id"], "effort");
    assert_eq!(initial_opts[1]["currentValue"], "medium");

    // Switch model
    let model_res = client
        .post(format!("{base_url}/api/sessions/{tab_id}/config"))
        .json(&json!({ "config_id": "model", "value": "model-beta" }))
        .send()
        .await
        .unwrap();
    assert_eq!(model_res.status(), reqwest::StatusCode::OK);
    let model_body: Value = model_res.json().await.unwrap();
    assert_eq!(model_body["config_options"][0]["currentValue"], "model-beta");

    // Switch effort
    let effort_res = client
        .post(format!("{base_url}/api/sessions/{tab_id}/config"))
        .json(&json!({ "config_id": "effort", "value": "high" }))
        .send()
        .await
        .unwrap();
    assert_eq!(effort_res.status(), reqwest::StatusCode::OK);
    let effort_body: Value = effort_res.json().await.unwrap();
    assert_eq!(effort_body["config_options"][1]["currentValue"], "high");

    // Verify invalid value returns 400 and preserves previous values
    let invalid_res = client
        .post(format!("{base_url}/api/sessions/{tab_id}/config"))
        .json(&json!({ "config_id": "effort", "value": "invalid-val" }))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid_res.status(), reqwest::StatusCode::BAD_REQUEST);

    // Verify GET /api/sessions reflects updated model and effort
    let sessions: Vec<Value> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let current = sessions.iter().find(|s| s["tab_id"] == tab_id).unwrap();
    assert_eq!(current["config_options"][0]["currentValue"], "model-beta");
    assert_eq!(current["config_options"][1]["currentValue"], "high");

    // Verify WS broadcast received config_option_update
    let mut saw_effort_update = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(500), ws_stream.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && env.payload["update"]["sessionUpdate"] == "config_option_update"
            && env.payload["update"]["configOptions"][1]["currentValue"] == "high"
        {
            saw_effort_update = true;
            break;
        }
    }
    assert!(saw_effort_update, "Expected config_option_update WS event");

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn available_commands_update_is_tracked_in_session_snapshot_and_prompted() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("repo_cmds");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();
    let script = write_mock_agent_script(temp.path());

    let mut env_map = HashMap::new();
    env_map.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_map.insert("MOCK_AGENT_TAG".to_string(), "cmd_agent".to_string());
    env_map.insert("MOCK_AVAILABLE_COMMANDS".to_string(), "1".to_string());

    let agents = vec![AgentDefinition {
        id: "cmd_agent".to_string(),
        name: "Slash Cmd Agent".to_string(),
        description: "Test ACP available_commands_update".to_string(),
        command: script.display().to_string(),
        args: vec![],
        env: env_map,
        context_window: None,
        ..Default::default()
    }];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let snap: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "cmd_agent", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tab_id = snap["tab_id"].as_str().unwrap().to_string();

    // Wait for available_commands_update notification to populate SessionSnapshot
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let current = sessions.iter().find(|s| s["tab_id"] == tab_id).unwrap();
        let cmds = current["available_commands"].as_array().unwrap();
        if cmds.len() == 2 {
            assert_eq!(cmds[0]["name"], "review");
            assert_eq!(cmds[0]["description"], "Review current git changes");
            assert_eq!(cmds[1]["name"], "plan");
            assert_eq!(cmds[1]["input"]["hint"], "<task description>");
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "available_commands did not populate in SessionSnapshot: {current:?}"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    // Send a slash command prompt and verify the agent receives `/plan build feature`
    let prompt_res = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "/plan build feature" }))
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_res.status(), reqwest::StatusCode::ACCEPTED);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let events = read_recorded_events(&log_dir, "cmd_agent");
        if events
            .iter()
            .any(|e| e["event"] == "prompt" && e["data"]["text"] == "/plan build feature")
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Slash command prompt was not received by mock agent"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn acp_elicitation_form_url_decline_and_cancel_roundtrip() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("repo_elic");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();
    let script = write_mock_agent_script(temp.path());

    let mut env_map = HashMap::new();
    env_map.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_map.insert("MOCK_AGENT_TAG".to_string(), "elic_agent".to_string());

    let agents = vec![AgentDefinition {
        id: "elic_agent".to_string(),
        name: "Elicitation Agent".to_string(),
        description: "Test ACP elicitation/create & elicitation/complete".to_string(),
        command: script.display().to_string(),
        args: vec![],
        env: env_map,
        context_window: None,
        ..Default::default()
    }];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let ws_url = format!("{}/ws", base_url.replace("http://", "ws://"));
    let (mut ws, _) = connect_async(&ws_url).await.unwrap();

    let snap: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "elic_agent", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tab_id = snap["tab_id"].as_str().unwrap().to_string();

    // 1. Form mode accept with structured typed content
    let p1 = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "ASK_ELICITATION_FORM" }))
        .send()
        .await
        .unwrap();
    assert_eq!(p1.status(), reqwest::StatusCode::ACCEPTED);

    let mut form_req_id = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && matches!(
                env.event_type,
                hmux::protocol::WsEventType::ElicitationRequested
            )
        {
            assert_eq!(env.payload["mode"], "form");
            assert_eq!(env.payload["message"], "Configure deployment target");
            assert_eq!(
                env.payload["requestedSchema"]["properties"]["replicas"]["type"],
                "integer"
            );
            form_req_id = env.payload["request_id"].as_str().map(str::to_string);
            break;
        }
    }
    let form_req_id = form_req_id.expect("Did not receive form elicitation_requested");

    // Session status must reflect waiting_elicitation
    let sessions_waiting: Vec<Value> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let cur = sessions_waiting
        .iter()
        .find(|s| s["tab_id"] == tab_id)
        .unwrap();
    assert_eq!(cur["status"], "waiting_elicitation");

    let resolve_form = client
        .post(format!("{base_url}/api/elicitations/{form_req_id}"))
        .json(&json!({
            "action": "accept",
            "content": {
                "env": "staging",
                "replicas": 4,
                "dryRun": true,
                "features": ["metrics", "tracing"]
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resolve_form.status(), reqwest::StatusCode::OK);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut saw_form_resolved = false;
    let mut saw_idle = false;
    while tokio::time::Instant::now() < deadline && !(saw_form_resolved && saw_idle) {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
        {
            if matches!(
                env.event_type,
                hmux::protocol::WsEventType::ElicitationResolved
            ) && env.payload["request_id"] == form_req_id
            {
                saw_form_resolved = true;
            }
            if matches!(
                env.event_type,
                hmux::protocol::WsEventType::SessionStatus
            ) && env.payload["status"] == "idle"
            {
                saw_idle = true;
            }
        }
    }
    assert!(saw_form_resolved && saw_idle);

    // 2. Form mode decline
    let p_decline = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "ASK_ELICITATION_FORM" }))
        .send()
        .await
        .unwrap();
    assert_eq!(p_decline.status(), reqwest::StatusCode::ACCEPTED);

    let mut decline_req_id = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && matches!(
                env.event_type,
                hmux::protocol::WsEventType::ElicitationRequested
            )
        {
            decline_req_id = env.payload["request_id"].as_str().map(str::to_string);
            break;
        }
    }
    let decline_req_id = decline_req_id.expect("Did not receive 2nd form elicitation_requested");

    let resolve_decline = client
        .post(format!("{base_url}/api/elicitations/{decline_req_id}"))
        .json(&json!({ "action": "decline" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resolve_decline.status(), reqwest::StatusCode::OK);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut saw_decline_idle = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && matches!(
                env.event_type,
                hmux::protocol::WsEventType::SessionStatus
            )
            && env.payload["status"] == "idle"
        {
            saw_decline_idle = true;
            break;
        }
    }
    assert!(saw_decline_idle);

    // 3. URL mode accept + elicitation/complete notification
    let p2 = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "ASK_ELICITATION_URL" }))
        .send()
        .await
        .unwrap();
    assert_eq!(p2.status(), reqwest::StatusCode::ACCEPTED);

    let mut url_req_id = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && matches!(
                env.event_type,
                hmux::protocol::WsEventType::ElicitationRequested
            )
        {
            assert_eq!(env.payload["mode"], "url");
            assert_eq!(env.payload["elicitationId"], "elic-oauth-1");
            assert_eq!(env.payload["url"], "https://example.com/oauth/authorize");
            assert_eq!(env.payload["toolCallId"], "tc-oauth-1");
            url_req_id = env.payload["request_id"].as_str().map(str::to_string);
            break;
        }
    }
    let url_req_id = url_req_id.expect("Did not receive url elicitation_requested");

    let resolve_url = client
        .post(format!("{base_url}/api/elicitations/{url_req_id}"))
        .json(&json!({ "action": "accept" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resolve_url.status(), reqwest::StatusCode::OK);

    let mut saw_completed_notif = false;
    let mut saw_url_idle = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline && !(saw_completed_notif && saw_url_idle) {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
        {
            if matches!(
                env.event_type,
                hmux::protocol::WsEventType::ElicitationCompleted
            ) && env.payload["elicitationId"] == "elic-oauth-1"
            {
                saw_completed_notif = true;
            }
            if matches!(
                env.event_type,
                hmux::protocol::WsEventType::SessionStatus
            ) && env.payload["status"] == "idle"
            {
                saw_url_idle = true;
            }
        }
    }
    assert!(saw_completed_notif && saw_url_idle);

    // 4. Cancel session while waiting on elicitation -> automatically resolves with `cancel`
    let p3 = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "ASK_ELICITATION_FORM" }))
        .send()
        .await
        .unwrap();
    assert_eq!(p3.status(), reqwest::StatusCode::ACCEPTED);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut pending_cancel_id = None;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && matches!(
                env.event_type,
                hmux::protocol::WsEventType::ElicitationRequested
            )
        {
            pending_cancel_id = env.payload["request_id"].as_str().map(str::to_string);
            break;
        }
    }
    assert!(pending_cancel_id.is_some());

    let cancel_res = client
        .post(format!("{base_url}/api/sessions/{tab_id}/cancel"))
        .send()
        .await
        .unwrap();
    assert!(cancel_res.status().is_success());

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut saw_cancel_idle = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws.next()).await
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && matches!(
                env.event_type,
                hmux::protocol::WsEventType::SessionStatus
            )
            && env.payload["status"] == "idle"
        {
            saw_cancel_idle = true;
            break;
        }
    }
    assert!(saw_cancel_idle);

    let history: Vec<WsEnvelope> = client
        .get(format!("{base_url}/api/sessions/{tab_id}/events"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let history_str = serde_json::to_string(&history).unwrap();
    assert!(history_str.contains(r#"\"replicas\": 4"#) || history_str.contains(r#"\"replicas\":4"#));
    assert!(history_str.contains(r#"\"env\": \"staging\""#) || history_str.contains(r#"\"env\":\"staging\""#));
    assert!(history_str.contains(r#"\"action\": \"decline\""#) || history_str.contains(r#"\"action\":\"decline\""#));
    assert!(history_str.contains("elicitation_url_result="));
    assert!(history_str.contains(r#"\"action\": \"cancel\""#) || history_str.contains(r#"\"action\":\"cancel\""#));

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn acp_historical_sessions_list_load_resume_delete_and_no_orphans() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let proj_a = temp.path().join("proj_a");
    let proj_b = temp.path().join("proj_b");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(proj_a.join(".agents")).unwrap();
    std::fs::create_dir_all(&proj_b).unwrap();

    // Enable Scheme A collaboration on proj_a to verify session/load also injects Loopback MCP
    std::fs::write(
        proj_a.join(".agents/hub.json"),
        r#"{ "collaboration": { "enabled": true, "maxDepth": 1, "maxFanOut": 2 } }"#,
    )
    .unwrap();

    let proj_a_canon = std::fs::canonicalize(&proj_a).unwrap();
    let proj_b_canon = std::fs::canonicalize(&proj_b).unwrap();

    let hist_file = temp.path().join("history.json");
    let initial_history = json!([
        {
            "sessionId": "hist-sess-1",
            "cwd": proj_a_canon,
            "title": "Auth Token Fix",
            "updatedAt": "2026-11-26T14:00:00Z"
        },
        {
            "sessionId": "hist-sess-2",
            "cwd": proj_b_canon,
            "title": "Refactor UI Layout",
            "updatedAt": "2026-11-26T13:00:00Z"
        },
        {
            "sessionId": "hist-sess-3",
            "cwd": proj_a_canon,
            "title": "Old Draft Session",
            "updatedAt": "2026-11-25T10:00:00Z"
        }
    ]);
    std::fs::write(&hist_file, serde_json::to_string(&initial_history).unwrap()).unwrap();

    let script = write_mock_agent_script(temp.path());

    let mut env_full = HashMap::new();
    env_full.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_full.insert("MOCK_AGENT_TAG".to_string(), "hist_full".to_string());
    env_full.insert("MOCK_HISTORY_CAPS".to_string(), "full".to_string());
    env_full.insert("MOCK_HISTORY_FILE".to_string(), hist_file.display().to_string());
    env_full.insert("MOCK_IGNORE_LIST_CWD".to_string(), "1".to_string());
    env_full.insert("MOCK_PAGE_SIZE".to_string(), "2".to_string());
    env_full.insert("MOCK_CONFIG_OPTIONS".to_string(), "1".to_string());

    let mut env_resume_only = HashMap::new();
    env_resume_only.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    env_resume_only.insert("MOCK_AGENT_TAG".to_string(), "hist_resume".to_string());
    env_resume_only.insert("MOCK_HISTORY_CAPS".to_string(), "resume_only".to_string());
    env_resume_only.insert("MOCK_HISTORY_FILE".to_string(), hist_file.display().to_string());

    let agents = vec![
        AgentDefinition {
            id: "hist_full".to_string(),
            name: "History Full Agent".to_string(),
            description: "Supports list/load/resume/delete".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_full,
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "hist_resume".to_string(),
            name: "Resume Only Agent".to_string(),
            description: "Supports list/resume only".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: env_resume_only,
            context_window: None,
            ..Default::default()
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let ws_url = format!("{}/ws", base_url.replace("http://", "ws://"));
    let (mut ws, _) = connect_async(&ws_url).await.unwrap();

    // 1. Cold-start `GET /api/agents/hist_full/history` with pagination (page 1 + page 2)
    let page1: Value = client
        .get(format!("{base_url}/api/agents/hist_full/history"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page1["capabilities"]["load_session"], json!(true));
    assert_eq!(page1["capabilities"]["list_sessions"], json!(true));
    assert_eq!(page1["capabilities"]["resume_session"], json!(true));
    assert_eq!(page1["capabilities"]["delete_session"], json!(true));
    assert_eq!(page1["sessions"].as_array().unwrap().len(), 2);
    let next_cursor = page1["next_cursor"].as_str().expect("expected next_cursor");

    let page2: Value = client
        .get(format!(
            "{base_url}/api/agents/hist_full/history?cursor={next_cursor}"
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page2["sessions"].as_array().unwrap().len(), 1);
    assert!(page2["next_cursor"].is_null());

    // Verify server-side cwd filtering even when agent ignores `params.cwd`
    let filtered_b: Value = client
        .get(format!("{base_url}/api/agents/hist_full/history"))
        .query(&[("cwd", proj_b.display().to_string())])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let b_sessions = filtered_b["sessions"].as_array().unwrap();
    assert_eq!(b_sessions.len(), 1);
    assert_eq!(b_sessions[0]["session_id"], json!("hist-sess-2"));

    // Verify short-lived list subprocesses were cleanly reaped
    tokio::time::sleep(Duration::from_millis(150)).await;
    for pid in read_recorded_pids(&log_dir) {
        assert!(
            !is_pid_alive(pid),
            "Short-lived session/list subprocess {pid} leaked!"
        );
    }

    // 2. Load `hist-sess-1` via `POST /api/sessions/load` (auto -> uses `session/load`)
    let load_res = client
        .post(format!("{base_url}/api/sessions/load"))
        .json(&json!({
            "agent_id": "hist_full",
            "session_id": "hist-sess-1",
            "cwd": proj_a_canon,
            "title": "Auth Token Fix",
            "mode": "auto"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(load_res.status(), reqwest::StatusCode::CREATED);
    let loaded_snap: Value = load_res.json().await.unwrap();
    let tab_id = loaded_snap["tab_id"].as_str().unwrap().to_string();
    assert_eq!(loaded_snap["acp_session_id"], json!("hist-sess-1"));
    assert_eq!(loaded_snap["origin"], json!("loaded"));
    assert_eq!(loaded_snap["collaboration_enabled"], json!(true));
    assert!(!loaded_snap["config_options"].as_array().unwrap().is_empty());

    // Wait until session_info_update & idle status have settled
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    while tokio::time::Instant::now() < deadline {
        let sessions_now: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(s) = sessions_now.iter().find(|s| s["tab_id"] == tab_id)
            && s["status"] == json!("idle")
            && s["title"] == json!("Auth Token Fix (Updated)")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Verify event history captured `SessionCreated` FIRST, followed by replayed chunks & normalized tool_call
    let loaded_events: Vec<WsEnvelope> = client
        .get(format!("{base_url}/api/sessions/{tab_id}/events"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        matches!(
            loaded_events[0].event_type,
            hmux::protocol::WsEventType::SessionCreated
        ),
        "SessionCreated must precede all replayed session/load updates"
    );
    let events_json = serde_json::to_string(&loaded_events).unwrap();
    assert!(events_json.contains("Fix login bug"));
    assert!(events_json.contains("read_auth_rs"));
    assert!(events_json.contains("Historical reply: fixed auth token check."));
    assert!(events_json.contains("Auth Token Fix (Updated)"));

    // Verify Scheme A MCP server was injected into `session/load`
    let rec_full = read_recorded_events(&log_dir, "hist_full");
    let load_ev = rec_full
        .iter()
        .find(|e| e["event"] == "session/load")
        .expect("expected session/load event");
    assert_eq!(load_ev["data"]["mcpServers"].as_array().unwrap().len(), 1);

    // 3. Duplicate-open protection: loading `hist-sess-1` again returns the same `tab_id`
    let dup_snap: Value = client
        .post(format!("{base_url}/api/sessions/load"))
        .json(&json!({
            "agent_id": "hist_full",
            "session_id": "hist-sess-1",
            "cwd": proj_a_canon,
            "mode": "auto"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(dup_snap["tab_id"], json!(tab_id));

    // Warm `GET /api/agents/hist_full/history` reuses the active connection and marks `active_tab_id`
    let warm_list: Value = client
        .get(format!("{base_url}/api/agents/hist_full/history"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let item1 = warm_list["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["session_id"] == json!("hist-sess-1"))
        .unwrap();
    assert_eq!(item1["active_tab_id"], json!(tab_id));

    // 4. Send a follow-up prompt on the loaded historical session
    let follow_res = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "Add unit tests for auth" }))
        .send()
        .await
        .unwrap();
    assert_eq!(follow_res.status(), reqwest::StatusCode::ACCEPTED);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    let mut saw_followup_reply = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(300), ws.next()).await
            && txt.contains("[hist_full] echo: Add unit tests for auth")
        {
            saw_followup_reply = true;
            break;
        }
    }
    assert!(saw_followup_reply, "Loaded session failed to process follow-up prompt");

    // 5. Deleting an active open session is rejected with 409 Conflict; deleting an inactive one succeeds
    let del_active = client
        .delete(format!(
            "{base_url}/api/agents/hist_full/history/hist-sess-1"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(del_active.status(), reqwest::StatusCode::CONFLICT);

    let del_inactive = client
        .delete(format!(
            "{base_url}/api/agents/hist_full/history/hist-sess-3"
        ))
        .send()
        .await
        .unwrap();
    assert!(del_inactive.status().is_success());

    let after_del_disk: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(&hist_file).unwrap()).unwrap();
    assert!(!after_del_disk.iter().any(|x| x["sessionId"] == json!("hist-sess-3")));

    // 6. Resume-only agent automatically falls back to `session/resume` on `mode: "auto"` (and rejects `mode: "load"`)
    let reject_strict_load = client
        .post(format!("{base_url}/api/sessions/load"))
        .json(&json!({
            "agent_id": "hist_resume",
            "session_id": "hist-sess-2",
            "cwd": proj_b_canon,
            "mode": "load"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(reject_strict_load.status(), reqwest::StatusCode::BAD_REQUEST);

    let resume_res = client
        .post(format!("{base_url}/api/sessions/load"))
        .json(&json!({
            "agent_id": "hist_resume",
            "session_id": "hist-sess-2",
            "cwd": proj_b_canon,
            "title": "Refactor UI Layout",
            "mode": "auto"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resume_res.status(), reqwest::StatusCode::CREATED);
    let resumed_snap: Value = resume_res.json().await.unwrap();
    assert_eq!(resumed_snap["origin"], json!("resumed"));
    assert_eq!(resumed_snap["title"], json!("Refactor UI Layout"));

    let rec_resume = read_recorded_events(&log_dir, "hist_resume");
    assert!(rec_resume.iter().any(|e| e["event"] == "session/resume"));

    // 7. Shutdown all and verify zero orphan subprocesses
    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in read_recorded_pids(&log_dir) {
        assert!(!is_pid_alive(pid), "Orphan process {pid} still alive!");
    }

    server_handle.abort();
}

#[tokio::test]
async fn daemon_start_ls_and_kill_server_lifecycle() {
    let temp = TempDir::new().unwrap();
    let cfg_dir = temp.path().join("hmux_runtime");
    let log_dir = temp.path().join("mock_logs");
    let proj_dir = temp.path().join("proj");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&proj_dir).unwrap();

    let script = write_mock_agent_script(temp.path());
    let cfg_path = cfg_dir.join("agents.json");

    let cfg = HubConfig {
        bind: "127.0.0.1:0".to_string(),
        auth_token: None,
        agents: vec![AgentDefinition {
            id: "claude".to_string(),
            name: "Claude Code".to_string(),
            description: "Mock daemon agent".to_string(),
            command: "python3".to_string(),
            args: vec![script.display().to_string()],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "daemon_claude".to_string()),
            ]),
            context_window: Some(200_000),
            ..Default::default()
        }],
    };
    hmux::config::save_global_config(&cfg_path, &cfg).unwrap();

    let bin = env!("CARGO_BIN_EXE_hmux");

    // 1. Start detached background daemon via `hmux start-server`
    let start_out = Command::new(bin)
        .arg("start-server")
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .await
        .unwrap();
    assert!(
        start_out.status.success(),
        "start-server failed: stderr={}",
        String::from_utf8_lossy(&start_out.stderr)
    );
    let start_stdout = String::from_utf8_lossy(&start_out.stdout);
    assert!(
        start_stdout.contains("hmux-server running"),
        "Unexpected start-server output: {start_stdout}"
    );

    let state_path = hmux::config::server_state_path(&cfg_path);
    assert!(state_path.exists(), "server.json should exist");
    let runtime: hmux::protocol::ServerRuntimeInfo =
        serde_json::from_str(&std::fs::read_to_string(&state_path).unwrap()).unwrap();
    assert!(is_pid_alive(runtime.pid as i32));

    // 2. Create a live ACP session via HTTP REST API against the daemon
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let create_res = client
        .post(format!("{}/api/sessions", runtime.http_base_url))
        .json(&json!({ "agent_id": "claude", "cwd": proj_dir }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_res.status(), reqwest::StatusCode::CREATED);

    // 3. Query active session tree via `hmux ls`
    let ls_out = Command::new(bin)
        .arg("ls")
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .await
        .unwrap();
    assert!(ls_out.status.success());
    let ls_stdout = String::from_utf8_lossy(&ls_out.stdout);
    assert!(
        ls_stdout.contains("sessions=1") && ls_stdout.contains("Claude Code"),
        "Unexpected ls output: {ls_stdout}"
    );

    // 4. Stop background daemon via `hmux kill-server` and verify cascading cleanup
    let kill_out = Command::new(bin)
        .arg("kill-server")
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .await
        .unwrap();
    assert!(
        kill_out.status.success(),
        "kill-server failed: stderr={}",
        String::from_utf8_lossy(&kill_out.stderr)
    );
    let kill_stdout = String::from_utf8_lossy(&kill_out.stdout);
    assert!(
        kill_stdout.contains("hmux-server stopped"),
        "Unexpected kill-server output: {kill_stdout}"
    );

    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(!state_path.exists(), "server.json should be removed");
    assert!(
        !is_pid_alive(runtime.pid as i32),
        "Daemon process {} still alive",
        runtime.pid
    );
    for pid in read_recorded_pids(&log_dir) {
        assert!(!is_pid_alive(pid), "Orphan mock agent process {pid} still alive!");
    }
}

#[tokio::test]
async fn antigravity_agy_disabled_as_sub_agent_by_default_but_allowed_as_root() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("agy_gate_proj");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(project_dir.join(".agents")).unwrap();
    std::fs::write(
        project_dir.join(".agents/hub.json"),
        r#"{
            "collaboration": {
                "enabled": true,
                "allowedSubAgents": ["agy", "codex"],
                "maxDepth": 1,
                "maxFanOut": 2
            }
        }"#,
    )
    .unwrap();

    // 1. Verify legacy agents.json without `allow_as_sub_agent` defaults `agy` -> false, `codex` -> true.
    let legacy_cfg_path = temp.path().join("legacy_agents.json");
    std::fs::write(
        &legacy_cfg_path,
        r#"{
            "bind": "127.0.0.1:4321",
            "agents": [
                { "id": "agy", "name": "Antigravity CLI", "command": "agy", "args": ["acp"] },
                { "id": "codex", "name": "Codex CLI", "command": "codex-acp" }
            ]
        }"#,
    )
    .unwrap();
    let loaded_legacy = hmux::config::load_or_create_global_config(&legacy_cfg_path).unwrap();
    assert!(!loaded_legacy.find_agent("agy").unwrap().allow_as_sub_agent);
    assert!(loaded_legacy.find_agent("codex").unwrap().allow_as_sub_agent);

    let script = write_mock_agent_script(temp.path());
    let make_env = |tag: &str| {
        HashMap::from([
            ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
            ("MOCK_AGENT_TAG".to_string(), tag.to_string()),
        ])
    };
    let agents = vec![
        AgentDefinition {
            id: "claude".to_string(),
            name: "Claude Code".to_string(),
            description: "Main".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: make_env("claude"),
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "codex".to_string(),
            name: "Codex CLI".to_string(),
            description: "Worker".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: make_env("codex"),
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "agy".to_string(),
            name: "Antigravity CLI".to_string(),
            description: "Root only by default".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: make_env("agy"),
            context_window: None,
            allow_as_sub_agent: false,
            sub_agent_modes: SubAgentModeMapping::default(),
            sub_agent_models: SubAgentModelConfig::default(),
            quota: None,
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let listed: Vec<Value> = client
        .get(format!("{base_url}/api/agents"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let agy_info = listed.iter().find(|a| a["id"] == "agy").unwrap();
    assert_eq!(agy_info["allow_as_sub_agent"], json!(false));

    // 2. Human root session (depth == 0) using `agy` MUST still be allowed
    let agy_root_resp = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "agy", "cwd": project_dir }))
        .send()
        .await
        .unwrap();
    assert_eq!(agy_root_resp.status(), reqwest::StatusCode::CREATED);
    let agy_root: Value = agy_root_resp.json().await.unwrap();
    assert_eq!(agy_root["depth"], 0);
    client
        .delete(format!("{base_url}/api/sessions/{}", agy_root["tab_id"].as_str().unwrap()))
        .send()
        .await
        .unwrap();

    // 3. Root `claude` sees only `codex` in `/internal/mcp/agents` (`agy` blocked at depth > 0)
    let root: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "claude", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let root_token = loop {
        let evs = read_recorded_events(&log_dir, "claude");
        if let Some(ev) = evs.iter().find(|e| e["event"] == "session/new")
            && let Some(t) = ev["env"]["token"].as_str()
        {
            break t.to_string();
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    let mcp_agents: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mcp_agents.len(), 1);
    assert_eq!(mcp_agents[0]["id"], "codex");

    for ep in ["delegate", "start"] {
        let blocked = client
            .post(format!("{base_url}/internal/mcp/{ep}"))
            .header("X-Hub-Token", &root_token)
            .json(&json!({ "agent_id": "agy", "prompt": "should be rejected" }))
            .send()
            .await
            .unwrap();
        assert_eq!(blocked.status(), reqwest::StatusCode::FORBIDDEN);
    }

    // 4. Explicitly opt-in `allow_as_sub_agent: true` via PUT /api/agents/agy unlocks delegation
    let upd_resp = client
        .put(format!("{base_url}/api/agents/agy"))
        .json(&json!({
            "id": "agy",
            "name": "Antigravity CLI",
            "description": "Opted in",
            "command": script.display().to_string(),
            "args": [],
            "env": make_env("agy"),
            "context_window": null,
            "allow_as_sub_agent": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(upd_resp.status(), reqwest::StatusCode::OK);

    let mcp_agents_after: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(mcp_agents_after.iter().any(|a| a["id"] == "agy"));

    let ok_start = client
        .post(format!("{base_url}/internal/mcp/start"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({ "agent_id": "agy", "prompt": "explicitly allowed" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_start.status(), reqwest::StatusCode::OK);

    let _ = root;
    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in read_recorded_pids(&log_dir) {
        assert!(!is_pid_alive(pid), "Orphan PID {pid} left behind!");
    }
    server_handle.abort();
}


#[tokio::test]
async fn native_acp_session_modes_probe_switch_subagent_apply_and_fallback() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("modes_proj");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(project_dir.join(".agents")).unwrap();
    std::fs::write(
        project_dir.join(".agents/hub.json"),
        r#"{
            "collaboration": {
                "enabled": true,
                "allowedSubAgents": ["mode_agent", "plain_agent"],
                "maxDepth": 1,
                "maxFanOut": 2,
                "subAgentMode": "read-write"
            }
        }"#,
    )
    .unwrap();

    let script = write_mock_agent_script(temp.path());
    let agents = vec![
        AgentDefinition {
            id: "claude".to_string(),
            name: "Root".to_string(),
            description: "Root".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "claude".to_string()),
            ]),
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "mode_agent".to_string(),
            name: "Mode Agent".to_string(),
            description: "Supports native ACP modes".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "mode_agent".to_string()),
                ("MOCK_MODES".to_string(), "default,plan,acceptEdits".to_string()),
            ]),
            context_window: None,
            allow_as_sub_agent: true,
            sub_agent_modes: SubAgentModeMapping {
                read_only: Some("plan".to_string()),
                read_write: Some("acceptEdits".to_string()),
            },
            sub_agent_models: SubAgentModelConfig::default(),
            quota: None,
        },
        AgentDefinition {
            id: "plain_agent".to_string(),
            name: "Plain Agent".to_string(),
            description: "No ACP modes".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "plain_agent".to_string()),
            ]),
            context_window: None,
            ..Default::default()
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. Probe modes endpoint
    let probe: Value = client
        .post(format!("{base_url}/api/agents/mode_agent/probe-modes"))
        .json(&json!({ "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let avail = probe["session_modes"]["available_modes"].as_array().unwrap();
    assert_eq!(avail.len(), 3);
    assert!(avail.iter().any(|m| m["id"] == "plan"));

    // 2. Root session live mode switching via POST /api/sessions/{tab_id}/mode
    let direct: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "mode_agent", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let direct_tid = direct["tab_id"].as_str().unwrap().to_string();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if sessions
            .iter()
            .find(|s| s["tab_id"] == direct_tid)
            .is_some_and(|s| s["status"] == "idle")
        {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    let switched: Value = client
        .post(format!("{base_url}/api/sessions/{direct_tid}/mode"))
        .json(&json!({ "mode_id": "acceptEdits" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(switched["session_modes"]["current_mode_id"], "acceptEdits");
    client
        .delete(format!("{base_url}/api/sessions/{direct_tid}"))
        .send()
        .await
        .unwrap();

    // 3. Sub-agent native session/set_mode application vs prompt-prefix fallback
    let _root: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "claude", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let root_token = loop {
        let evs = read_recorded_events(&log_dir, "claude");
        if let Some(ev) = evs.iter().find(|e| e["event"] == "session/new")
            && let Some(t) = ev["env"]["token"].as_str()
        {
            break t.to_string();
        }
        assert!(tokio::time::Instant::now() < deadline + Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    let mode_stream = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "mode_agent",
            "title": "Inspect Repo",
            "mode": "read-only",
            "prompt": "Check structure"
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(mode_stream.contains(r#""applied_session_mode":"plan""#), "{mode_stream}");
    assert!(mode_stream.contains("|mode=plan]"), "{mode_stream}");
    let mode_events = read_recorded_events(&log_dir, "mode_agent");
    assert!(
        mode_events
            .iter()
            .any(|e| e["event"] == "session/set_mode" && e["data"]["modeId"] == "plan")
    );

    let plain_stream = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "plain_agent",
            "mode": "read-only",
            "prompt": "Inspect fallback"
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(plain_stream.contains(r#""status":"completed""#), "{plain_stream}");
    let plain_events = read_recorded_events(&log_dir, "plain_agent");
    assert!(plain_events.iter().any(|e| {
        e["event"] == "prompt"
            && e["data"]["text"]
                .as_str()
                .is_some_and(|t| t.contains("[Read-Only Sub-Agent Mode]"))
    }));

    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in read_recorded_pids(&log_dir) {
        assert!(!is_pid_alive(pid), "Orphan PID {pid} left behind!");
    }
    server_handle.abort();
}


#[tokio::test]
async fn async_sub_agents_parallel_wait_lru_idle_eviction_and_mcp_cancel_propagation() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("async_lru_proj");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();
    let script = write_mock_agent_script(temp.path());

    let agents = vec![
        AgentDefinition {
            id: "claude".to_string(),
            name: "Claude Root".to_string(),
            description: "Root".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "claude".to_string()),
            ]),
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "worker".to_string(),
            name: "Parallel Worker".to_string(),
            description: "Worker".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "worker".to_string()),
                ("MOCK_USAGE".to_string(), "1".to_string()),
            ]),
            context_window: None,
            ..Default::default()
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let ws_url = format!("{}/ws", base_url.replace("http://", "ws://"));
    let (mut ws, _) = connect_async(&ws_url).await.unwrap();

    // 1. Ephemeral collaboration_override (NO .agents/hub.json written) with maxIdleSubSessions=1
    let root: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "agent_id": "claude",
            "cwd": project_dir,
            "collaboration_override": {
                "enabled": true,
                "maxDepth": 1,
                "maxFanOut": 2,
                "maxIdleSubSessions": 1,
                "subAgentMode": "read-write"
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!project_dir.join(".agents/hub.json").exists());
    assert_eq!(root["collaboration_enabled"], json!(true));

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let root_token = loop {
        let evs = read_recorded_events(&log_dir, "claude");
        if let Some(ev) = evs.iter().find(|e| e["event"] == "session/new")
            && let Some(t) = ev["env"]["token"].as_str()
        {
            break t.to_string();
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    // 2. Start 2 parallel async workers and wait for both
    let s1: Value = client
        .post(format!("{base_url}/internal/mcp/start"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "title": "Task One",
            "prompt": "MOCK_SLEEP:0.35 one"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let s2: Value = client
        .post(format!("{base_url}/internal/mcp/start"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "title": "Task Two",
            "prompt": "MOCK_SLEEP:0.35 two"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id1 = s1["sub_session_id"].as_str().unwrap().to_string();
    let id2 = s2["sub_session_id"].as_str().unwrap().to_string();

    let mut pending_ids = vec![id1.clone(), id2.clone()];
    let mut settled_all: Vec<Value> = Vec::new();
    while !pending_ids.is_empty() {
        let wait_body = client
            .post(format!("{base_url}/internal/mcp/wait"))
            .header("X-Hub-Token", &root_token)
            .json(&json!({ "sub_session_ids": pending_ids, "timeout_ms": 10000 }))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let wait_done = wait_body
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|v| v["type"] == "wait_completed")
            .expect("Expected wait_completed item");
        assert_eq!(wait_done["timed_out"], false);
        for item in wait_done["settled"].as_array().unwrap() {
            settled_all.push(item.clone());
        }
        pending_ids = wait_done["running"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["sub_session_id"].as_str().map(str::to_string))
            .collect();
    }
    assert_eq!(settled_all.len(), 2);

    // 3. LRU idle eviction with maxIdleSubSessions=1 leaves 1 process_alive=false with preserved summary
    let evict_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let sub_list = loop {
        let list: Vec<Value> = client
            .get(format!("{base_url}/internal/mcp/sub_sessions"))
            .header("X-Hub-Token", &root_token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let dead = list.iter().filter(|x| x["process_alive"] == false).count();
        let alive = list.iter().filter(|x| x["process_alive"] == true).count();
        if dead == 1 && alive == 1 {
            break list;
        }
        assert!(tokio::time::Instant::now() < evict_deadline, "LRU never evicted: {list:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let evicted = sub_list.iter().find(|x| x["process_alive"] == false).unwrap();
    assert!(evicted.get("final_response").is_none());
    assert!(!evicted["response_preview"].as_str().unwrap().is_empty());
    assert!(evicted["response_length"].as_u64().unwrap() > 0);
    let evicted_id = evicted["sub_session_id"].as_str().unwrap();
    let fetched_evicted: Value = client
        .get(format!("{base_url}/internal/mcp/sub_sessions/{evicted_id}"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(fetched_evicted["process_alive"], false);
    assert!(!fetched_evicted["final_response"].as_str().unwrap().is_empty());
    assert_eq!(fetched_evicted["token_usage"]["total_tokens"], 150);

    // Observe `sub_agent_updated` over WS for eviction
    let mut saw_sub_agent_updated = false;
    let ws_deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < ws_deadline {
        match tokio::time::timeout_at(ws_deadline, ws.next()).await {
            Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt)))) => {
                if let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
                    && matches!(env.event_type, hmux::protocol::WsEventType::SubAgentUpdated)
                    && env.payload["process_alive"] == false
                {
                    saw_sub_agent_updated = true;
                    break;
                }
            }
            Ok(Some(_)) => continue,
            _ => break,
        }
    }
    assert!(saw_sub_agent_updated, "Expected sub_agent_updated WS event after LRU eviction");

    // 4. Close the remaining live child explicitly -> process_alive=false, summary kept
    let alive_id = sub_list
        .iter()
        .find(|x| x["process_alive"] == true)
        .unwrap()["sub_session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let closed_summary: Value = client
        .post(format!("{base_url}/internal/mcp/sub_sessions/{alive_id}/close"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(closed_summary["process_alive"], false);

    // 5. Sync delegate_task MCP notifications/cancelled propagation via real hmux mcp-relay
    let mut relay = Command::new(env!("CARGO_BIN_EXE_hmux"))
        .arg("mcp-relay")
        .env("AGENT_HUB_INTERNAL_URL", format!("{base_url}/internal/mcp"))
        .env("AGENT_HUB_SESSION_TOKEN", &root_token)
        .env("AGENT_HUB_DEPTH", "0")
        .env("AGENT_HUB_MAX_DEPTH", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut relay_in = relay.stdin.take().unwrap();
    let mut relay_out = BufReader::new(relay.stdout.take().unwrap()).lines();
    relay_in
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\"}}\n")
        .await
        .unwrap();
    relay_in
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"tools/call\",\"params\":{\"name\":\"delegate_task\",\"arguments\":{\"agent_id\":\"worker\",\"prompt\":\"MOCK_SLEEP:10.0 cancel_me\"}}}\n")
        .await
        .unwrap();
    relay_in.flush().await.unwrap();
    let init_line = relay_out.next_line().await.unwrap().unwrap();
    let init_val: Value = serde_json::from_str(&init_line).unwrap();
    let instructions = init_val["result"]["instructions"]
        .as_str()
        .expect("mcp-relay initialize should include instructions when below depth limit");
    assert!(instructions.contains("list_agents"));
    assert!(instructions.contains("wait_sub_agents"));

    // Wait until a `worker` child enters `running`
    let run_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if sessions
            .iter()
            .any(|s| s["agent_id"] == "worker" && s["status"] == "running")
        {
            break;
        }
        assert!(tokio::time::Instant::now() < run_deadline);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    relay_in
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":99}}\n")
        .await
        .unwrap();
    relay_in.flush().await.unwrap();

    let call_resp_line = loop {
        let l = tokio::time::timeout(Duration::from_secs(5), relay_out.next_line())
            .await
            .expect("mcp-relay did not settle after notifications/cancelled")
            .unwrap()
            .unwrap();
        if l.contains(r#""id":99"#) {
            break l;
        }
    };
    assert!(call_resp_line.contains("cancelled"), "Expected cancelled result: {call_resp_line}");
    drop(relay_in);
    let _ = relay.wait().await;

    let worker_events = read_recorded_events(&log_dir, "worker");
    assert!(worker_events.iter().any(|e| e["event"] == "session/cancel"));

    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in read_recorded_pids(&log_dir) {
        assert!(!is_pid_alive(pid), "Orphan PID {pid} left behind!");
    }
    server_handle.abort();
}


#[tokio::test]
async fn project_collab_put_api_and_multi_depth_delegation_guardrails() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("multi_depth_proj");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();
    let script = write_mock_agent_script(temp.path());

    let make_agent = |id: &str| AgentDefinition {
        id: id.to_string(),
        name: format!("Agent {id}"),
        description: id.to_string(),
        command: script.display().to_string(),
        args: vec![],
        env: HashMap::from([
            ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
            ("MOCK_AGENT_TAG".to_string(), id.to_string()),
        ]),
        context_window: None,
        ..Default::default()
    };

    let (base_url, manager, server_handle) = start_test_server(vec![
        make_agent("agent_a"),
        make_agent("agent_b"),
        make_agent("agent_c"),
    ])
    .await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. PUT /api/projects/collaboration writes .agents/hub.json with maxDepth=2
    let put_resp: Value = client
        .put(format!("{base_url}/api/projects/collaboration"))
        .json(&json!({
            "cwd": project_dir,
            "collaboration": {
                "enabled": true,
                "maxDepth": 2,
                "maxFanOut": 2,
                "maxIdleSubSessions": 4,
                "subAgentMode": "read-write"
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(project_dir.join(".agents/hub.json").is_file());
    assert_eq!(put_resp["has_hub_file"], true);
    assert_eq!(put_resp["max_depth"], 2);

    // 2. Start root agent_a (D0) -> start agent_b (D1, read-only)
    let root_a: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "agent_a", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let token_a = loop {
        let evs = read_recorded_events(&log_dir, "agent_a");
        if let Some(ev) = evs.iter().find(|e| e["event"] == "session/new")
            && let Some(t) = ev["env"]["token"].as_str()
        {
            break t.to_string();
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    let b_summary: Value = client
        .post(format!("{base_url}/internal/mcp/start"))
        .header("X-Hub-Token", &token_a)
        .json(&json!({
            "agent_id": "agent_b",
            "mode": "read-only",
            "prompt": "step 1"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let b_id = b_summary["sub_session_id"].as_str().unwrap().to_string();
    client
        .post(format!("{base_url}/internal/mcp/wait"))
        .header("X-Hub-Token", &token_a)
        .json(&json!({ "sub_session_ids": [&b_id], "timeout_ms": 5000 }))
        .send()
        .await
        .unwrap();

    let ev_b = read_recorded_events(&log_dir, "agent_b");
    let b_new = ev_b.iter().find(|e| e["event"] == "session/new").unwrap();
    assert_eq!(b_new["data"]["mcpServers"].as_array().unwrap().len(), 1);
    assert_eq!(b_new["env"]["depth"], "1");
    assert_eq!(b_new["env"]["max_depth"], "2");
    let token_b = b_new["env"]["token"].as_str().unwrap().to_string();

    // 3. Cycle guard: agent_b (stack ["agent_a", "agent_b"]) cannot call back to agent_a
    let cycle_resp = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &token_b)
        .json(&json!({ "agent_id": "agent_a", "mode": "read-only", "prompt": "cycle" }))
        .send()
        .await
        .unwrap();
    assert_eq!(cycle_resp.status(), reqwest::StatusCode::FORBIDDEN);

    // 4. Mode ceiling inheritance: read-only agent_b cannot spawn read-write agent_c
    let escalate_resp = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &token_b)
        .json(&json!({ "agent_id": "agent_c", "mode": "read-write", "prompt": "escalate" }))
        .send()
        .await
        .unwrap();
    assert_eq!(escalate_resp.status(), reqwest::StatusCode::FORBIDDEN);

    // 5. Read-only agent_c at D2 succeeds with mcpServers == [] and is blocked from D3
    let c_summary: Value = client
        .post(format!("{base_url}/internal/mcp/start"))
        .header("X-Hub-Token", &token_b)
        .json(&json!({ "agent_id": "agent_c", "mode": "read-only", "prompt": "leaf" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let c_id = c_summary["sub_session_id"].as_str().unwrap().to_string();
    client
        .post(format!("{base_url}/internal/mcp/wait"))
        .header("X-Hub-Token", &token_b)
        .json(&json!({ "sub_session_ids": [&c_id], "timeout_ms": 5000 }))
        .send()
        .await
        .unwrap();

    let ev_c = read_recorded_events(&log_dir, "agent_c");
    let c_new = ev_c.iter().find(|e| e["event"] == "session/new").unwrap();
    assert_eq!(c_new["data"]["mcpServers"], json!([]));
    assert_eq!(c_new["env"]["depth"], "2");
    let token_c = c_new["env"]["token"].as_str().unwrap().to_string();

    let sessions: Vec<Value> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let c_snap = sessions.iter().find(|s| s["tab_id"] == c_id).unwrap();
    assert_eq!(c_snap["call_stack"], json!(["agent_a", "agent_b", "agent_c"]));

    let leaf_delegate = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &token_c)
        .json(&json!({ "agent_id": "agent_a", "prompt": "exceed maxDepth" }))
        .send()
        .await
        .unwrap();
    assert_eq!(leaf_delegate.status(), reqwest::StatusCode::FORBIDDEN);
    let _ = root_a;

    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in read_recorded_pids(&log_dir) {
        assert!(!is_pid_alive(pid), "Orphan PID {pid} left behind!");
    }
    server_handle.abort();
}


#[tokio::test]
async fn sub_agent_model_whitelist_and_default_model_e2e() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("model_policy_proj");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();
    let script = write_mock_agent_script(temp.path());

    let agents = vec![
        AgentDefinition {
            id: "claude".to_string(),
            name: "Root Coordinator".to_string(),
            description: "Root".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "claude".to_string()),
            ]),
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "worker".to_string(),
            name: "Model Worker".to_string(),
            description: "Worker with multiple models".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "worker".to_string()),
                ("MOCK_CONFIG_OPTIONS".to_string(), "1".to_string()),
                (
                    "MOCK_MODELS".to_string(),
                    "model-alpha,model-beta,model-gamma".to_string(),
                ),
                ("MOCK_REPORT_MODEL".to_string(), "1".to_string()),
            ]),
            context_window: None,
            allow_as_sub_agent: true,
            sub_agent_modes: SubAgentModeMapping::default(),
            sub_agent_models: SubAgentModelConfig {
                default_model: Some("model-beta".to_string()),
                allowed_models: Some(vec![
                    "model-beta".to_string(),
                    "model-gamma".to_string(),
                ]),
            },
            quota: None,
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. PUT /api/agents rejects defaultModel outside allowedModels with 400
    let bad_put = client
        .put(format!("{base_url}/api/agents/worker"))
        .json(&json!({
            "id": "worker",
            "name": "Model Worker",
            "description": "Worker",
            "command": script.display().to_string(),
            "args": [],
            "env": {
                "MOCK_LOG_DIR": log_dir.display().to_string(),
                "MOCK_AGENT_TAG": "worker",
                "MOCK_CONFIG_OPTIONS": "1",
                "MOCK_MODELS": "model-alpha,model-beta,model-gamma",
                "MOCK_REPORT_MODEL": "1"
            },
            "context_window": null,
            "allow_as_sub_agent": true,
            "sub_agent_models": {
                "defaultModel": "model-alpha",
                "allowedModels": ["model-beta", "model-gamma"]
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_put.status(), reqwest::StatusCode::BAD_REQUEST);

    // Valid PUT round-trips sub_agent_models
    let ok_put = client
        .put(format!("{base_url}/api/agents/worker"))
        .json(&json!({
            "id": "worker",
            "name": "Model Worker",
            "description": "Worker",
            "command": script.display().to_string(),
            "args": [],
            "env": {
                "MOCK_LOG_DIR": log_dir.display().to_string(),
                "MOCK_AGENT_TAG": "worker",
                "MOCK_CONFIG_OPTIONS": "1",
                "MOCK_MODELS": "model-alpha,model-beta,model-gamma",
                "MOCK_REPORT_MODEL": "1"
            },
            "context_window": null,
            "allow_as_sub_agent": true,
            "sub_agent_models": {
                "defaultModel": "model-beta",
                "allowedModels": ["model-beta", "model-gamma"]
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_put.status(), reqwest::StatusCode::OK);
    let ok_put_body: Value = ok_put.json().await.unwrap();
    assert_eq!(ok_put_body["sub_agent_models"]["defaultModel"], "model-beta");
    assert_eq!(
        ok_put_body["sub_agent_models"]["allowedModels"],
        json!(["model-beta", "model-gamma"])
    );

    // 2. Root session of `worker` (depth == 0) is NOT restricted by sub-agent model policy
    let root_worker: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "worker", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let root_worker_tid = root_worker["tab_id"].as_str().unwrap().to_string();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let root_worker_snap = loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(s) = sessions.iter().find(|s| s["tab_id"] == root_worker_tid)
            && s["status"] == "idle"
        {
            break s.clone();
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };
    let root_model_opts = root_worker_snap["config_options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == "model")
        .unwrap();
    assert_eq!(root_model_opts["currentValue"], "model-alpha");
    assert_eq!(root_model_opts["options"].as_array().unwrap().len(), 3);
    client
        .delete(format!("{base_url}/api/sessions/{root_worker_tid}"))
        .send()
        .await
        .unwrap();

    // 3. Start root `claude` with collaboration enabled
    let _root: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "agent_id": "claude",
            "cwd": project_dir,
            "collaboration_override": {
                "enabled": true,
                "maxDepth": 1,
                "maxFanOut": 3,
                "subAgentMode": "read-only"
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let root_token = loop {
        let evs = read_recorded_events(&log_dir, "claude");
        if let Some(ev) = evs.iter().find(|e| e["event"] == "session/new")
            && let Some(t) = ev["env"]["token"].as_str()
        {
            break t.to_string();
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    // 4. list_agents exposes default_model and allowed_models
    let mcp_agents: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mcp_agents.len(), 1);
    assert_eq!(mcp_agents[0]["id"], "worker");
    assert_eq!(mcp_agents[0]["default_model"], "model-beta");
    assert_eq!(
        mcp_agents[0]["allowed_models"],
        json!(["model-beta", "model-gamma"])
    );

    // 5. Explicitly requesting a model outside whitelist fails immediately with 403 Forbidden
    let rejected = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "model": "model-alpha",
            "prompt": "should be rejected"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), reqwest::StatusCode::FORBIDDEN);

    // 6. Omitting `model` automatically switches sub-agent from initial model-alpha -> defaultModel (model-beta)
    let default_stream = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "title": "Default Model Run",
            "prompt": "run with default model"
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        default_stream.contains(r#""applied_model":"model-beta""#),
        "Expected applied_model=model-beta in stream: {default_stream}"
    );
    assert!(
        default_stream.contains("|model=model-beta]"),
        "Expected prompt reply to run on model-beta: {default_stream}"
    );
    let default_result = default_stream
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "result")
        .unwrap();
    let child_sub_id = default_result["sub_session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Verify GET /api/sessions exposes filtered model options on depth > 0 sub-agent
    let sessions: Vec<Value> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let child_snap = sessions.iter().find(|s| s["tab_id"] == child_sub_id).unwrap();
    assert_eq!(child_snap["applied_model"], "model-beta");
    let child_model_opts = child_snap["config_options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == "model")
        .unwrap();
    let child_opt_vals: Vec<&str> = child_model_opts["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["value"].as_str().unwrap())
        .collect();
    assert_eq!(child_opt_vals, vec!["model-beta", "model-gamma"]);

    // Direct REST POST /api/sessions/{child}/config attempting disallowed model returns 403 Forbidden
    let rest_reject = client
        .post(format!("{base_url}/api/sessions/{child_sub_id}/config"))
        .json(&json!({ "config_id": "model", "value": "model-alpha" }))
        .send()
        .await
        .unwrap();
    assert_eq!(rest_reject.status(), reqwest::StatusCode::FORBIDDEN);

    // 7. Follow-up turn on same sub_session_id switching to whitelisted `model-gamma` succeeds
    let followup_stream = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "sub_session_id": child_sub_id,
            "model": "model-gamma",
            "prompt": "switch to gamma"
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        followup_stream.contains(r#""applied_model":"model-gamma""#),
        "{followup_stream}"
    );
    assert!(
        followup_stream.contains("|model=model-gamma]"),
        "{followup_stream}"
    );

    // 8. When only allowedModels is configured (no defaultModel) and agent boots on model-alpha
    // (not in whitelist), sub-agent automatically switches to first whitelisted model.
    let project_wl_only = temp.path().join("wl_only_proj");
    std::fs::create_dir_all(&project_wl_only).unwrap();
    // Clear global defaultModel while keeping allowedModels = [model-beta, model-gamma]
    let clear_default_put = client
        .put(format!("{base_url}/api/agents/worker"))
        .json(&json!({
            "id": "worker",
            "name": "Model Worker",
            "description": "Worker",
            "command": script.display().to_string(),
            "args": [],
            "env": {
                "MOCK_LOG_DIR": log_dir.display().to_string(),
                "MOCK_AGENT_TAG": "worker",
                "MOCK_CONFIG_OPTIONS": "1",
                "MOCK_MODELS": "model-alpha,model-beta,model-gamma",
                "MOCK_REPORT_MODEL": "1"
            },
            "context_window": null,
            "allow_as_sub_agent": true,
            "sub_agent_models": {
                "defaultModel": null,
                "allowedModels": ["model-beta", "model-gamma"]
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(clear_default_put.status(), reqwest::StatusCode::OK);

    // Project overrides allowedModels to [model-gamma] (intersection with [model-beta, model-gamma] = [model-gamma])
    // AND tries to add disallowed model-alpha (must be ignored by intersection!).
    let _root2: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "agent_id": "claude",
            "cwd": project_wl_only,
            "collaboration_override": {
                "enabled": true,
                "maxDepth": 1,
                "maxFanOut": 2,
                "subAgentMode": "read-only",
                "agentModels": {
                    "worker": {
                        "allowedModels": ["model-alpha", "model-gamma"]
                    }
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let deadline2 = tokio::time::Instant::now() + Duration::from_secs(5);
    let root2_token = loop {
        let evs = read_recorded_events(&log_dir, "claude");
        let tokens: Vec<String> = evs
            .iter()
            .filter(|e| e["event"] == "session/new")
            .filter_map(|e| e["env"]["token"].as_str().map(str::to_string))
            .collect();
        if tokens.len() >= 2 {
            break tokens[1].clone();
        }
        assert!(tokio::time::Instant::now() < deadline2);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    let wl_agents: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root2_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(wl_agents[0]["allowed_models"], json!(["model-gamma"]));

    // Start async sub-agent without specifying model -> automatically switched from model-alpha to model-gamma
    let started: Value = client
        .post(format!("{base_url}/internal/mcp/start"))
        .header("X-Hub-Token", &root2_token)
        .json(&json!({
            "agent_id": "worker",
            "prompt": "auto switch to whitelisted model"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(started["applied_model"], "model-gamma");
    let started_id = started["sub_session_id"].as_str().unwrap().to_string();

    let wait_text = client
        .post(format!("{base_url}/internal/mcp/wait"))
        .header("X-Hub-Token", &root2_token)
        .json(&json!({ "sub_session_ids": [&started_id], "timeout_ms": 5000 }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(wait_text.contains("|model=model-gamma]"), "{wait_text}");

    // 9. Disjoint project whitelist leaves 0 allowed models -> hidden from list_agents & rejected with 403
    let project_disjoint = temp.path().join("disjoint_proj");
    std::fs::create_dir_all(&project_disjoint).unwrap();
    let _root3: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "agent_id": "claude",
            "cwd": project_disjoint,
            "collaboration_override": {
                "enabled": true,
                "maxDepth": 1,
                "agentModels": {
                    "worker": {
                        "allowedModels": ["model-alpha"]
                    }
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let deadline3 = tokio::time::Instant::now() + Duration::from_secs(5);
    let root3_token = loop {
        let evs = read_recorded_events(&log_dir, "claude");
        let tokens: Vec<String> = evs
            .iter()
            .filter(|e| e["event"] == "session/new")
            .filter_map(|e| e["env"]["token"].as_str().map(str::to_string))
            .collect();
        if tokens.len() >= 3 {
            break tokens[2].clone();
        }
        assert!(tokio::time::Instant::now() < deadline3);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };
    let disjoint_agents: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root3_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(disjoint_agents.is_empty());
    let disjoint_delegate = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root3_token)
        .json(&json!({ "agent_id": "worker", "prompt": "blocked" }))
        .send()
        .await
        .unwrap();
    assert_eq!(disjoint_delegate.status(), reqwest::StatusCode::FORBIDDEN);

    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in read_recorded_pids(&log_dir) {
        assert!(!is_pid_alive(pid), "Orphan PID {pid} left behind!");
    }
    server_handle.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_session_collaboration_update_e2e() {
    let temp = tempfile::tempdir().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("project");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();

    let script = write_mock_agent_script(temp.path());
    let agents = vec![
        AgentDefinition {
            id: "claude".to_string(),
            name: "Claude".to_string(),
            description: "Root Coordinator".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "claude".to_string()),
            ]),
            context_window: None,
            allow_as_sub_agent: true,
            sub_agent_modes: SubAgentModeMapping::default(),
            sub_agent_models: SubAgentModelConfig::default(),
            quota: None,
        },
        AgentDefinition {
            id: "worker".to_string(),
            name: "Worker".to_string(),
            description: "Worker A".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "worker".to_string()),
            ]),
            context_window: None,
            allow_as_sub_agent: true,
            sub_agent_modes: SubAgentModeMapping::default(),
            sub_agent_models: SubAgentModelConfig::default(),
            quota: None,
        },
        AgentDefinition {
            id: "helper".to_string(),
            name: "Helper".to_string(),
            description: "Helper B".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "helper".to_string()),
                ("MOCK_CONFIG_OPTIONS".to_string(), "1".to_string()),
                ("MOCK_MODELS".to_string(), "model-alpha,model-beta".to_string()),
                ("MOCK_REPORT_MODEL".to_string(), "1".to_string()),
            ]),
            context_window: None,
            allow_as_sub_agent: true,
            sub_agent_modes: SubAgentModeMapping::default(),
            sub_agent_models: SubAgentModelConfig::default(),
            quota: None,
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. Standalone root session (mcp_injected=false) rejects live enabling of collaboration
    let standalone: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "agent_id": "claude",
            "cwd": project_dir,
            "collaboration_override": { "enabled": false }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(standalone["mcp_injected"], false);
    assert_eq!(standalone["collaboration_enabled"], false);
    let standalone_tid = standalone["tab_id"].as_str().unwrap().to_string();

    let enable_err = client
        .put(format!("{base_url}/api/sessions/{standalone_tid}/collaboration"))
        .json(&json!({
            "collaboration": {
                "enabled": true,
                "maxDepth": 1
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(enable_err.status(), reqwest::StatusCode::BAD_REQUEST);

    client
        .delete(format!("{base_url}/api/sessions/{standalone_tid}"))
        .send()
        .await
        .unwrap();

    // 2. Collaboration-enabled root session starts restricted to ["worker"], read-only, maxDepth=1
    let root: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "agent_id": "claude",
            "cwd": project_dir,
            "collaboration_override": {
                "enabled": true,
                "allowedSubAgents": ["worker"],
                "maxDepth": 1,
                "maxFanOut": 3,
                "subAgentMode": "read-only"
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(root["mcp_injected"], true);
    assert_eq!(root["collaboration_enabled"], true);
    let root_tid = root["tab_id"].as_str().unwrap().to_string();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let root_token = loop {
        let evs = read_recorded_events(&log_dir, "claude");
        let tokens: Vec<String> = evs
            .iter()
            .filter(|e| e["event"] == "session/new")
            .filter_map(|e| e["env"]["token"].as_str().map(str::to_string))
            .collect();
        if tokens.len() >= 2 {
            break tokens[1].clone();
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    let initial_agents: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(initial_agents.len(), 1);
    assert_eq!(initial_agents[0]["id"], "worker");

    let blocked_helper = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({ "agent_id": "helper", "prompt": "blocked initially" }))
        .send()
        .await
        .unwrap();
    assert_eq!(blocked_helper.status(), reqwest::StatusCode::FORBIDDEN);

    // 3. Live update switches allowedSubAgents -> ["helper"], mode -> read-write, maxDepth -> 2, and agentModels
    let updated_resp = client
        .put(format!("{base_url}/api/sessions/{root_tid}/collaboration"))
        .json(&json!({
            "collaboration": {
                "enabled": true,
                "allowedSubAgents": ["helper"],
                "maxDepth": 2,
                "maxFanOut": 5,
                "maxIdleSubSessions": 8,
                "subAgentMode": "read-write",
                "agentModels": {
                    "helper": {
                        "defaultModel": "model-beta",
                        "allowedModels": ["model-beta"]
                    }
                }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(updated_resp.status(), reqwest::StatusCode::OK);
    let updated: Value = updated_resp.json().await.unwrap();
    assert_eq!(updated["max_depth"], 2);
    assert_eq!(updated["mcp_injected"], true);
    assert_eq!(updated["collaboration"]["subAgentMode"], "read-write");
    assert_eq!(updated["collaboration"]["maxFanOut"], 5);
    assert_eq!(updated["collaboration"]["maxIdleSubSessions"], 8);
    assert_eq!(updated["collaboration"]["allowedSubAgents"], json!(["helper"]));

    // 4. Subsequent MCP calls see the updated policy immediately
    let next_agents: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(next_agents.len(), 1);
    assert_eq!(next_agents[0]["id"], "helper");
    assert_eq!(next_agents[0]["max_mode"], "read-write");
    assert_eq!(next_agents[0]["default_model"], "model-beta");

    let blocked_worker = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({ "agent_id": "worker", "prompt": "blocked after update" }))
        .send()
        .await
        .unwrap();
    assert_eq!(blocked_worker.status(), reqwest::StatusCode::FORBIDDEN);

    let ok_helper_stream = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "helper",
            "mode": "read-write",
            "prompt": "allowed after update"
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(ok_helper_stream.contains(r#""applied_model":"model-beta""#), "{ok_helper_stream}");
    let helper_result = ok_helper_stream
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "result")
        .unwrap();
    let child_tid = helper_result["sub_session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 5. Child sub-agent session cannot modify collaboration policy (403)
    let child_update_err = client
        .put(format!("{base_url}/api/sessions/{child_tid}/collaboration"))
        .json(&json!({
            "collaboration": {
                "enabled": true,
                "maxDepth": 3
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(child_update_err.status(), reqwest::StatusCode::FORBIDDEN);

    // 6. Pause and re-enable live on mcp_injected root session
    let paused: Value = client
        .put(format!("{base_url}/api/sessions/{root_tid}/collaboration"))
        .json(&json!({
            "collaboration": {
                "enabled": false,
                "allowedSubAgents": ["helper"],
                "maxDepth": 2
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(paused["collaboration_enabled"], false);
    assert_eq!(paused["mcp_injected"], true);

    let paused_agents: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(paused_agents.is_empty());

    let resumed_resp = client
        .put(format!("{base_url}/api/sessions/{root_tid}/collaboration"))
        .json(&json!({
            "collaboration": {
                "enabled": true,
                "allowedSubAgents": ["helper"],
                "maxDepth": 2
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resumed_resp.status(), reqwest::StatusCode::OK);
    let resumed_agents: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(resumed_agents.len(), 1);
    assert_eq!(resumed_agents[0]["id"], "helper");

    manager.shutdown_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for pid in read_recorded_pids(&log_dir) {
        assert!(!is_pid_alive(pid), "Orphan PID {pid} left behind!");
    }
    server_handle.abort();
}

#[tokio::test]
async fn agent_quota_rest_ws_cache_singleflight_stale_draft_and_mcp_e2e() {
    use hmux::config::AgentQuotaConfig;
    use hmux::protocol::WsEnvelope;

    let tmp = TempDir::new().unwrap();
    let project_dir = tmp.path().join("project");
    std::fs::create_dir_all(&project_dir).unwrap();
    let log_dir = tmp.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let counter_file = tmp.path().join("quota_counter.txt");
    let fail_flag = tmp.path().join("quota_fail.flag");

    let acp_script = write_mock_agent_script(tmp.path());

    // Create a mock external quota script that records invocations, echoes env vars,
    // supports normal/warning/auth_required/error/sleep modes.
    let quota_script = tmp.path().join("mock_quota.py");
    std::fs::write(
        &quota_script,
        r#"#!/usr/bin/env python3
import json, os, sys, time

mode = sys.argv[1] if len(sys.argv) > 1 else "ok"
counter_path = os.environ.get("QUOTA_COUNTER_FILE")
fail_flag = os.environ.get("QUOTA_FAIL_FLAG")

if counter_path:
    with open(counter_path, "a", encoding="utf-8") as f:
        f.write("1\n")

if mode == "sleep":
    time.sleep(5)
    print(json.dumps({"buckets": []}))
    sys.exit(0)

if mode == "slow_ok":
    time.sleep(0.25)
    if fail_flag and os.path.exists(fail_flag):
        sys.stderr.write("upstream 503 temporary outage\n")
        sys.exit(2)
    print(json.dumps({
        "schema_version": 1,
        "plan": f"Pro-{os.environ.get('AGENT_TIER', 'std')}",
        "account": os.environ.get("QUOTA_ACCT", "user@test"),
        "buckets": [
            {
                "id": "window_5h",
                "label": "5h Window",
                "window": "5h",
                "used_percent": 82.5,
                "resets_at": "2026-12-03T10:00:00Z",
                "primary": True
            },
            {
                "id": "credits",
                "label": "Credits",
                "unit": "credits",
                "used": 1200,
                "limit": 5000
            }
        ],
        "extra": {
            "seen_agent_id": os.environ.get("HMUX_AGENT_ID"),
            "seen_schema_ver": os.environ.get("HMUX_QUOTA_SCHEMA_VERSION")
        }
    }))
    sys.exit(0)

if mode == "auth_fail":
    print(json.dumps({
        "status": "auth_required",
        "message": "Please run mock login"
    }))
    sys.exit(1)

if mode == "draft_ok":
    print(json.dumps({
        "plan": "DraftPlan",
        "buckets": [
            {"id": "daily", "remaining_percent": 65.0}
        ]
    }))
    sys.exit(0)

sys.stderr.write("unknown mode\n")
sys.exit(3)
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&quota_script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let mut agent_a_env = HashMap::new();
    agent_a_env.insert("MOCK_LOG_DIR".to_string(), log_dir.display().to_string());
    agent_a_env.insert("MOCK_AGENT_TAG".to_string(), "main".to_string());
    agent_a_env.insert("AGENT_TIER".to_string(), "max".to_string());

    let mut quota_env = HashMap::new();
    quota_env.insert(
        "QUOTA_COUNTER_FILE".to_string(),
        counter_file.display().to_string(),
    );
    quota_env.insert(
        "QUOTA_FAIL_FLAG".to_string(),
        fail_flag.display().to_string(),
    );
    quota_env.insert("QUOTA_ACCT".to_string(), "f***@hmux".to_string());

    let agents = vec![
        AgentDefinition {
            id: "main".to_string(),
            name: "Main Agent".to_string(),
            description: "Main orchestrator".to_string(),
            command: acp_script.display().to_string(),
            env: agent_a_env,
            allow_as_sub_agent: true,
            ..Default::default()
        },
        AgentDefinition {
            id: "worker".to_string(),
            name: "Worker Agent".to_string(),
            description: "Sub-agent with quota".to_string(),
            command: acp_script.display().to_string(),
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "worker".to_string()),
                ("AGENT_TIER".to_string(), "max".to_string()),
            ]),
            allow_as_sub_agent: true,
            quota: Some(AgentQuotaConfig {
                command: quota_script.display().to_string(),
                args: vec!["slow_ok".to_string()],
                env: quota_env,
                timeout_ms: Some(5_000),
                cache_ttl_secs: Some(60),
            }),
            ..Default::default()
        },
        AgentDefinition {
            id: "auth_broken".to_string(),
            name: "Auth Broken".to_string(),
            command: acp_script.display().to_string(),
            allow_as_sub_agent: false,
            quota: Some(AgentQuotaConfig {
                command: quota_script.display().to_string(),
                args: vec!["auth_fail".to_string()],
                env: HashMap::new(),
                timeout_ms: Some(5_000),
                cache_ttl_secs: Some(60),
            }),
            ..Default::default()
        },
        AgentDefinition {
            id: "slow_timeout".to_string(),
            name: "Timeout Agent".to_string(),
            command: acp_script.display().to_string(),
            allow_as_sub_agent: false,
            quota: Some(AgentQuotaConfig {
                command: quota_script.display().to_string(),
                args: vec!["sleep".to_string()],
                env: HashMap::new(),
                timeout_ms: Some(1_000),
                cache_ttl_secs: Some(60),
            }),
            ..Default::default()
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut ws_rx = manager.subscribe();

    // 1. Singleflight concurrency deduplication: 4 parallel requests for `worker` execute script once!
    let futs = (0..4).map(|_| {
        let c = client.clone();
        let u = format!("{base_url}/api/agents/worker/quota");
        async move { c.get(u).send().await.unwrap().json::<Value>().await.unwrap() }
    });
    let results = futures::future::join_all(futs).await;
    for res in &results {
        assert_eq!(res["agent_id"], "worker");
        assert_eq!(
            res["status"], "warning",
            "17.5% remaining should auto-derive warning: {res}"
        );
        assert_eq!(res["plan"], "Pro-max");
        assert_eq!(res["account"], "f***@hmux");
        assert_eq!(res["buckets"][0]["remaining_percent"], 17.5);
        assert_eq!(res["buckets"][1]["remaining"], 3800.0);
        assert_eq!(res["buckets"][1]["remaining_percent"], 76.0);
        assert_eq!(res["extra"]["seen_agent_id"], "worker");
        assert_eq!(res["extra"]["seen_schema_ver"], "1");
    }
    let count_after_burst = std::fs::read_to_string(&counter_file)
        .unwrap()
        .lines()
        .count();
    assert_eq!(
        count_after_burst, 1,
        "Singleflight should invoke script only once"
    );

    // Verify WS broadcast fired for worker quota update.
    let mut saw_ws_quota = false;
    while let Ok(env) = ws_rx.try_recv() {
        let env: WsEnvelope = env;
        if matches!(env.event_type, hmux::protocol::WsEventType::AgentQuotaUpdated)
            && env.payload["agent_id"] == "worker"
        {
            saw_ws_quota = true;
        }
    }
    assert!(
        saw_ws_quota,
        "Expected WsEventType::AgentQuotaUpdated broadcast"
    );

    // 2. Subsequent query hits TTL cache without re-running script.
    let cached_res: Value = client
        .get(format!("{base_url}/api/agents/worker/quota"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cached_res["cached"], true);
    assert_eq!(cached_res["stale"], false);
    assert_eq!(
        std::fs::read_to_string(&counter_file)
            .unwrap()
            .lines()
            .count(),
        1
    );

    // 3. Stale-while-error fallback: make script fail and force refresh=true.
    std::fs::write(&fail_flag, "1").unwrap();
    let stale_res: Value = client
        .get(format!("{base_url}/api/agents/worker/quota?refresh=true"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(stale_res["stale"], true, "{stale_res}");
    assert_eq!(stale_res["buckets"][0]["remaining_percent"], 17.5);
    assert!(
        stale_res["error"]
            .as_str()
            .unwrap_or_default()
            .contains("503"),
        "{stale_res}"
    );
    let _ = std::fs::remove_file(&fail_flag);

    // 4. Structured non-zero exit (auth_required) & unconfigured & timeout handling.
    let auth_res: Value = client
        .get(format!("{base_url}/api/agents/auth_broken/quota"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(auth_res["status"], "auth_required", "{auth_res}");
    assert_eq!(auth_res["error_kind"], "auth_required");
    assert_eq!(auth_res["message"], "Please run mock login");

    let uncfg_res: Value = client
        .get(format!("{base_url}/api/agents/main/quota"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(uncfg_res["status"], "unconfigured");
    assert_eq!(uncfg_res["configured"], false);

    let timeout_res: Value = client
        .get(format!("{base_url}/api/agents/slow_timeout/quota"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(timeout_res["status"], "error");
    assert_eq!(timeout_res["error_kind"], "timeout");

    // 5. Draft test endpoint works without mutating cache or requiring saved config.
    let draft_res: Value = client
        .post(format!("{base_url}/api/agents/quota/test"))
        .json(&json!({
            "agent_id": "main",
            "agent_name": "Main Draft",
            "quota": {
                "command": quota_script.display().to_string(),
                "args": ["draft_ok"],
                "timeout_ms": 5000
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(draft_res["status"], "ok", "{draft_res}");
    assert_eq!(draft_res["plan"], "DraftPlan");
    assert_eq!(draft_res["buckets"][0]["remaining_percent"], 65.0);

    // 6. Batch endpoint returns all agents cleanly even with mixed error/unconfigured states.
    let batch: Value = client
        .get(format!("{base_url}/api/agents/quotas"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(batch["items"].as_array().unwrap().len(), 4);

    // 7. MCP `/internal/mcp/agents` supports `include_quota=true` scoped to allowed sub-agents.
    let root_snap: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "agent_id": "main",
            "cwd": project_dir,
            "collaboration_override": {
                "enabled": true,
                "allowedSubAgents": ["worker"],
                "maxDepth": 1,
                "maxFanOut": 2,
                "subAgentMode": "read-only"
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let _root_tid = root_snap["tab_id"].as_str().unwrap().to_string();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let root_token = loop {
        let evs = read_recorded_events(&log_dir, "main");
        if let Some(tok) = evs
            .iter()
            .filter(|e| e["event"] == "session/new")
            .find_map(|e| e["env"]["token"].as_str().map(str::to_string))
        {
            break tok;
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    // Default (include_quota=false): quota_configured=true, quota omitted.
    let mcp_no_quota: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/agents"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mcp_no_quota.len(), 1);
    assert_eq!(mcp_no_quota[0]["id"], "worker");
    assert_eq!(mcp_no_quota[0]["quota_configured"], true);
    assert!(mcp_no_quota[0].get("quota").is_none());

    // With include_quota=true&refresh_quota=true: returns normalized brief without extra.
    let mcp_with_quota: Vec<Value> = client
        .get(format!(
            "{base_url}/internal/mcp/agents?include_quota=true&refresh_quota=true"
        ))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mcp_with_quota.len(), 1);
    assert_eq!(mcp_with_quota[0]["quota"]["status"], "warning");
    assert_eq!(mcp_with_quota[0]["quota"]["plan"], "Pro-max");
    assert_eq!(
        mcp_with_quota[0]["quota"]["buckets"][0]["remaining_percent"],
        17.5
    );
    assert!(mcp_with_quota[0]["quota"].get("extra").is_none());

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn e2e_optional_auth_token_protects_api_ws_and_cookie_login() {
    use hmux::daemon::connect_remote_server;
    use hmux::server::{ServerControl, build_router_with_control};
    use hmux::tui::client::{HubApiClient, WsStreamEvent};
    use tokio::sync::{Notify, mpsc};

    let cfg = HubConfig {
        bind: "0.0.0.0:0".to_string(),
        auth_token: Some("lan-secret-42".to_string()),
        agents: vec![AgentDefinition {
            id: "claude".to_string(),
            name: "Claude Code".to_string(),
            command: "/bin/echo".to_string(),
            ..Default::default()
        }],
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let ws_url = format!("ws://{addr}/ws");

    let manager = SessionManager::new(cfg, format!("{base_url}/internal/mcp"));
    let control = ServerControl {
        bind_addr: format!("0.0.0.0:{}", addr.port()),
        lan_urls: vec![format!("http://192.168.1.42:{}", addr.port())],
        auth_token: Some("lan-secret-42".to_string()),
        started_at: hmux::protocol::now_millis(),
        control_token: None,
        shutdown_notify: Arc::new(Notify::new()),
    };
    let app = build_router_with_control(manager.clone(), None, control);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. /api/auth/status is accessible unauthenticated and reports auth_required=true, authenticated=false.
    let status_unauth: Value = client
        .get(format!("{base_url}/api/auth/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status_unauth["auth_required"], true);
    assert_eq!(status_unauth["authenticated"], false);

    // 2. Protected REST endpoints & WebSocket reject unauthenticated requests with 401.
    for path in ["/api/server/info", "/api/agents", "/api/sessions"] {
        let resp = client.get(format!("{base_url}{path}")).send().await.unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::UNAUTHORIZED, "path {path}");
    }
    assert!(connect_async(&ws_url).await.is_err());

    // 3. Bearer token and X-Hmux-Token headers grant access and return LAN metadata.
    let info_resp: Value = client
        .get(format!("{base_url}/api/server/info"))
        .header("Authorization", "Bearer lan-secret-42")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(info_resp["auth_required"], true);
    assert_eq!(
        info_resp["lan_urls"][0].as_str().unwrap(),
        format!("http://192.168.1.42:{}", addr.port())
    );

    let x_header_resp = client
        .get(format!("{base_url}/api/agents"))
        .header("X-Hmux-Token", "lan-secret-42")
        .send()
        .await
        .unwrap();
    assert_eq!(x_header_resp.status(), reqwest::StatusCode::OK);

    // 4. Web login endpoint rejects wrong token and sets HttpOnly cookie for valid token.
    let bad_login = client
        .post(format!("{base_url}/api/auth/login"))
        .json(&json!({ "token": "wrong-token" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_login.status(), reqwest::StatusCode::UNAUTHORIZED);

    let good_login = client
        .post(format!("{base_url}/api/auth/login"))
        .json(&json!({ "token": "lan-secret-42" }))
        .send()
        .await
        .unwrap();
    assert_eq!(good_login.status(), reqwest::StatusCode::OK);
    let set_cookie = good_login
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap()
        .to_string();
    assert!(set_cookie.contains("hmux_token="));
    assert!(set_cookie.contains("HttpOnly"));
    let cookie_pair = set_cookie.split(';').next().unwrap().to_string();

    let cookie_status: Value = client
        .get(format!("{base_url}/api/auth/status"))
        .header("Cookie", &cookie_pair)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cookie_status["authenticated"], true);

    let cookie_agents = client
        .get(format!("{base_url}/api/agents"))
        .header("Cookie", &cookie_pair)
        .send()
        .await
        .unwrap();
    assert_eq!(cookie_agents.status(), reqwest::StatusCode::OK);

    // 5. connect_remote_server + HubApiClient with token work over HTTP and WebSocket.
    assert!(connect_remote_server(&base_url, None).await.is_err());
    assert!(
        connect_remote_server(&base_url, Some("wrong-token"))
            .await
            .is_err()
    );
    let (remote_rt, remote_info) = connect_remote_server(&base_url, Some("lan-secret-42"))
        .await
        .unwrap();
    assert!(remote_info.auth_required);
    assert_eq!(remote_rt.auth_token.as_deref(), Some("lan-secret-42"));

    let api_client = HubApiClient::with_auth_token(
        &remote_rt.http_base_url,
        &remote_rt.ws_url,
        remote_rt.auth_token.clone(),
    )
    .unwrap();
    let agents = api_client.list_agents().await.unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].id, "claude");

    let (ws_tx, mut ws_rx) = mpsc::unbounded_channel();
    let ws_handle = api_client.spawn_ws_listener(ws_tx);
    let first_ev = tokio::time::timeout(Duration::from_secs(3), ws_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(first_ev, WsStreamEvent::Connected));

    ws_handle.abort();
    manager.shutdown_all().await;
    handle.abort();
}

#[tokio::test]
async fn e2e_lan_daemon_bind_0_0_0_0_and_remote_ls_cli() {
    use std::process::Command;

    let temp = TempDir::new().unwrap();
    let cfg_dir = temp.path().join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let cfg_path = cfg_dir.join("agents.json");
    let state_path = cfg_dir.join("server.json");

    let cfg = HubConfig {
        bind: "127.0.0.1:0".to_string(),
        auth_token: None,
        agents: vec![],
    };
    hmux::config::save_global_config(&cfg_path, &cfg).unwrap();

    let hmux_bin = env!("CARGO_BIN_EXE_hmux");

    // Start background daemon with --lan and --token; --lan upgrades 127.0.0.1:0 -> 0.0.0.0:0.
    let start_out = Command::new(hmux_bin)
        .args([
            "start-server",
            "--config",
            &cfg_path.display().to_string(),
            "--lan",
            "--token",
            "lan-e2e-tok",
        ])
        .output()
        .unwrap();
    assert!(
        start_out.status.success(),
        "start-server --lan failed: stdout={} stderr={}",
        String::from_utf8_lossy(&start_out.stdout),
        String::from_utf8_lossy(&start_out.stderr)
    );
    let start_stdout = String::from_utf8_lossy(&start_out.stdout);
    assert!(start_stdout.contains("0.0.0.0:"), "stdout={start_stdout}");
    assert!(start_stdout.contains("auth=token"), "stdout={start_stdout}");

    // Verify server.json uses local connectable loopback URL (not 0.0.0.0) while bind_addr is 0.0.0.0:<port>.
    let runtime: hmux::protocol::ServerRuntimeInfo =
        serde_json::from_str(&std::fs::read_to_string(&state_path).unwrap()).unwrap();
    assert!(runtime.bind_addr.starts_with("0.0.0.0:"));
    assert!(runtime.http_base_url.starts_with("http://127.0.0.1:"));
    assert!(runtime.ws_url.starts_with("ws://127.0.0.1:"));
    assert!(runtime.auth_required);

    // Remote `hmux ls --server <url>` without token must fail with authentication error.
    let ls_unauth = Command::new(hmux_bin)
        .args(["ls", "--server", &runtime.http_base_url])
        .output()
        .unwrap();
    assert!(!ls_unauth.status.success());
    let unauth_err = String::from_utf8_lossy(&ls_unauth.stderr);
    assert!(
        unauth_err.contains("requires authentication"),
        "stderr={unauth_err}"
    );

    // Remote `hmux ls --server <url> --token lan-e2e-tok` succeeds.
    let ls_auth = Command::new(hmux_bin)
        .args([
            "ls",
            "--server",
            &runtime.http_base_url,
            "--token",
            "lan-e2e-tok",
        ])
        .output()
        .unwrap();
    assert!(
        ls_auth.status.success(),
        "remote ls failed: stderr={}",
        String::from_utf8_lossy(&ls_auth.stderr)
    );
    let ls_stdout = String::from_utf8_lossy(&ls_auth.stdout);
    assert!(ls_stdout.contains("hmux-server running"), "stdout={ls_stdout}");
    assert!(ls_stdout.contains("0.0.0.0:"), "stdout={ls_stdout}");

    // Cleanly stop daemon.
    let kill_out = Command::new(hmux_bin)
        .args(["kill-server", "--config", &cfg_path.display().to_string()])
        .output()
        .unwrap();
    assert!(kill_out.status.success());
}

#[tokio::test]
async fn mcp_sub_agent_pending_permission_cancel_compact_and_token_usage() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("proj");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();

    let script = write_mock_agent_script(temp.path());
    let agents = vec![
        AgentDefinition {
            id: "parent".to_string(),
            name: "Parent".to_string(),
            description: "Parent agent".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "parent".to_string()),
            ]),
            context_window: None,
            ..Default::default()
        },
        AgentDefinition {
            id: "worker".to_string(),
            name: "Worker".to_string(),
            description: "Worker agent".to_string(),
            command: script.display().to_string(),
            args: vec![],
            env: HashMap::from([
                ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
                ("MOCK_AGENT_TAG".to_string(), "worker".to_string()),
                ("MOCK_USAGE".to_string(), "1".to_string()),
            ]),
            context_window: None,
            ..Default::default()
        },
    ];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let _root: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "agent_id": "parent",
            "cwd": project_dir,
            "collaboration_override": {
                "enabled": true,
                "maxDepth": 1,
                "maxFanOut": 4,
                "maxIdleSubSessions": 4,
                "subAgentMode": "read-write"
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let root_token = loop {
        let evs = read_recorded_events(&log_dir, "parent");
        if let Some(ev) = evs.iter().find(|e| e["event"] == "session/new")
            && let Some(t) = ev["env"]["token"].as_str()
        {
            break t.to_string();
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(40)).await;
    };

    // 1. Parallel tool call does NOT erase pending permission details; cancel immediately settles it.
    let perm_sub: Value = client
        .post(format!("{base_url}/internal/mcp/start"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "title": "Parallel Perm Test",
            "prompt": "PARALLEL_PERM_AND_TOOL"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let perm_sub_id = perm_sub["sub_session_id"].as_str().unwrap().to_string();

    // Wait until status is waiting_permission AND latest_activity has been overwritten by Search tool.
    let perm_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let inspected_perm = loop {
        let s: Value = client
            .get(format!("{base_url}/internal/mcp/sub_sessions/{perm_sub_id}"))
            .header("X-Hub-Token", &root_token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if s["status"] == "waiting_permission"
            && s["latest_activity"].as_str() == Some("tool: Search codebase")
        {
            break s;
        }
        assert!(
            tokio::time::Instant::now() < perm_deadline,
            "Never observed parallel tool overwrite during waiting_permission: {s:?}"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    };
    let pending_perms = inspected_perm["pending_permissions"]
        .as_array()
        .expect("pending_permissions should be present");
    assert_eq!(pending_perms.len(), 1);
    assert_eq!(pending_perms[0]["title"], "Run cargo test");
    assert_eq!(pending_perms[0]["tool_call_id"], "tc-shell-1");
    assert_eq!(pending_perms[0]["kind"], "execute");
    assert_eq!(
        pending_perms[0]["command_preview"],
        "cargo test --workspace"
    );
    assert!(!pending_perms[0]["request_id"].as_str().unwrap().is_empty());

    // wait_sub_agents also reports waiting_approval with pending_permissions intact
    let wait_perm_body = client
        .post(format!("{base_url}/internal/mcp/wait"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({ "sub_session_ids": [perm_sub_id], "timeout_ms": 5000 }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let wait_perm_done = wait_perm_body
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "wait_completed")
        .unwrap();
    assert_eq!(wait_perm_done["waiting_approval"].as_array().unwrap().len(), 1);
    assert_eq!(
        wait_perm_done["waiting_approval"][0]["pending_permissions"][0]["title"],
        "Run cargo test"
    );

    // 2. cancel_sub_agent immediately rejects pending permission and returns settled cancelled state
    let cancelled_snap: Value = client
        .post(format!(
            "{base_url}/internal/mcp/sub_sessions/{perm_sub_id}/cancel"
        ))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_ne!(
        cancelled_snap["status"], "waiting_permission",
        "cancel_sub_agent must not return stale waiting_permission snapshot: {cancelled_snap:?}"
    );
    assert!(
        cancelled_snap.get("pending_permissions").is_none(),
        "pending_permissions must be cleared after cancel: {cancelled_snap:?}"
    );
    assert_eq!(cancelled_snap["stop_reason"], "cancelled");
    assert!(cancelled_snap["ended_at"].as_u64().is_some());

    // 3. list_sub_sessions & close_sub_agent return compact previews without full final_response
    let long_body = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "title": "Long Output Task",
            "prompt": "LONG_RESPONSE"
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let long_res = long_body
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "result")
        .unwrap();
    let long_sub_id = long_res["sub_session_id"].as_str().unwrap().to_string();
    assert_eq!(long_res["final_response"].as_str().unwrap().len(), 1200);

    let sub_list: Vec<Value> = client
        .get(format!("{base_url}/internal/mcp/sub_sessions"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let long_list_entry = sub_list
        .iter()
        .find(|x| x["sub_session_id"] == long_sub_id)
        .unwrap();
    assert!(long_list_entry.get("final_response").is_none());
    assert_eq!(long_list_entry["response_length"], 1200);
    assert_eq!(long_list_entry["response_truncated"], true);
    let preview = long_list_entry["response_preview"].as_str().unwrap();
    assert!(preview.len() < 300 && preview.ends_with("..."));

    // get_sub_agent still returns the complete final_response
    let full_get: Value = client
        .get(format!("{base_url}/internal/mcp/sub_sessions/{long_sub_id}"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(full_get["final_response"].as_str().unwrap().len(), 1200);

    // close_sub_agent also returns compact summary without full final_response
    let closed_compact: Value = client
        .post(format!(
            "{base_url}/internal/mcp/sub_sessions/{long_sub_id}/close"
        ))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(closed_compact["process_alive"], false);
    assert!(closed_compact.get("final_response").is_none());
    assert_eq!(closed_compact["response_length"], 1200);
    assert_eq!(closed_compact["response_truncated"], true);

    // 4a. Qoder-style all-zero PromptResponse.usage falls back to usage_update.used
    let qoder_body = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "title": "Qoder Zero Usage",
            "prompt": "QODER_ZERO_USAGE",
            "auto_close": true
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let qoder_res = qoder_body
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "result")
        .unwrap();
    assert_eq!(qoder_res["token_usage"]["total_tokens"], 18500);
    let qoder_id = qoder_res["sub_session_id"].as_str().unwrap();
    let qoder_get: Value = client
        .get(format!("{base_url}/internal/mcp/sub_sessions/{qoder_id}"))
        .header("X-Hub-Token", &root_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(qoder_get["token_usage"]["total_tokens"], 18500);
    assert_eq!(qoder_get["context_used"], 18500);
    assert_eq!(qoder_get["context_window"], 200000);

    // 4b. Detailed usage in usage_update._meta is preserved even when PromptResponse.usage is all zeros
    let meta_body = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "title": "Meta Usage",
            "prompt": "META_USAGE_ZERO_PROMPT",
            "auto_close": true
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let meta_res = meta_body
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "result")
        .unwrap();
    assert_eq!(meta_res["token_usage"]["total_tokens"], 1550);
    assert_eq!(meta_res["token_usage"]["input_tokens"], 1200);
    assert_eq!(meta_res["token_usage"]["output_tokens"], 350);
    assert_eq!(meta_res["token_usage"]["cached_read_tokens"], 400);

    // 4c. Multi-turn sub-agent accumulates per-turn PromptResponse.usage across turns
    let turn1_body = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "title": "Multi-turn Usage",
            "prompt": "turn one"
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let turn1_res = turn1_body
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "result")
        .unwrap();
    let multi_id = turn1_res["sub_session_id"].as_str().unwrap().to_string();
    assert_eq!(turn1_res["token_usage"]["total_tokens"], 150);

    let turn2_body = client
        .post(format!("{base_url}/internal/mcp/delegate"))
        .header("X-Hub-Token", &root_token)
        .json(&json!({
            "agent_id": "worker",
            "sub_session_id": multi_id,
            "prompt": "turn two"
        }))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let turn2_res = turn2_body
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "result")
        .unwrap();
    assert_eq!(turn2_res["token_usage"]["total_tokens"], 300);
    assert_eq!(turn2_res["token_usage"]["input_tokens"], 200);
    assert_eq!(turn2_res["token_usage"]["output_tokens"], 100);

    manager.shutdown_all().await;
    server_handle.abort();
}

async fn spawn_fs_preview_server(
    auth_token: Option<&str>,
) -> (
    String,
    Arc<SessionManager>,
    tokio::task::JoinHandle<()>,
) {
    use hmux::server::{ServerControl, build_router_with_control};
    use tokio::sync::Notify;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let cfg = HubConfig {
        bind: "127.0.0.1:0".to_string(),
        auth_token: auth_token.map(str::to_string),
        agents: vec![],
    };
    let manager = SessionManager::new(cfg, format!("{base_url}/internal/mcp"));
    let control = ServerControl {
        bind_addr: format!("127.0.0.1:{}", addr.port()),
        lan_urls: vec![],
        auth_token: auth_token.map(str::to_string),
        started_at: hmux::protocol::now_millis(),
        control_token: None,
        shutdown_notify: Arc::new(Notify::new()),
    };
    let app = build_router_with_control(manager.clone(), None, control);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (base_url, manager, handle)
}

async fn fetch_preview(
    client: &reqwest::Client,
    base_url: &str,
    params: &[(&str, &str)],
) -> reqwest::Response {
    client
        .get(format!("{base_url}/api/fs/preview"))
        .query(params)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn e2e_fs_preview_text_markdown_media_and_error_paths() {
    use hmux::protocol::{FsPreviewKind, FsPreviewResponse};

    let temp = TempDir::new().unwrap();
    let (base_url, manager, server_handle) = spawn_fs_preview_server(None).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let text_content = "line one\nline two\n";
    let notes = temp.path().join("notes.txt");
    std::fs::write(&notes, text_content).unwrap();
    let markdown = temp.path().join("README.md");
    std::fs::write(&markdown, "# Title\n\nbody\n").unwrap();
    let big = temp.path().join("big.log");
    std::fs::write(&big, "x".repeat(1_048_576 + 64)).unwrap();
    let sniffed = temp.path().join("mystery.dat");
    std::fs::write(&sniffed, b"hello\x00world").unwrap();
    let png = temp.path().join("pixel.png");
    std::fs::write(&png, [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]).unwrap();
    let svg = temp.path().join("icon.svg");
    std::fs::write(&svg, "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>").unwrap();
    let spaced = temp.path().join("with space.txt");
    std::fs::write(&spaced, "spaced").unwrap();

    // Absolute text path.
    let resp = fetch_preview(
        &client,
        &base_url,
        &[("path", notes.to_str().unwrap())],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.kind, FsPreviewKind::Text);
    assert_eq!(body.mime_type, "text/plain");
    assert_eq!(body.language.as_deref(), Some("plaintext"));
    assert_eq!(body.text.as_deref(), Some(text_content));
    assert_eq!(body.line_count, Some(3));
    assert_eq!(body.size, text_content.len() as u64);
    assert!(!body.is_binary);
    assert!(!body.truncated);
    assert_eq!(body.name, "notes.txt");

    // Markdown file.
    let resp = fetch_preview(&client, &base_url, &[("path", markdown.to_str().unwrap())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.kind, FsPreviewKind::Markdown);
    assert_eq!(body.mime_type, "text/markdown");
    assert_eq!(body.language.as_deref(), Some("markdown"));

    // Relative path resolved through base_dir.
    let base = temp.path().to_str().unwrap().to_string();
    let resp = fetch_preview(
        &client,
        &base_url,
        &[("path", "notes.txt"), ("base_dir", base.as_str())],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.text.as_deref(), Some(text_content));

    // base_dir supplied as a file:// URI.
    let base_uri = format!("file://{base}");
    let resp = fetch_preview(
        &client,
        &base_url,
        &[("path", "notes.txt"), ("base_dir", base_uri.as_str())],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);

    // file:// URI (with and without localhost authority).
    let file_uri = format!("file://{}", notes.display());
    let resp = fetch_preview(&client, &base_url, &[("path", file_uri.as_str())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.text.as_deref(), Some(text_content));

    let localhost_uri = format!("file://localhost{}", notes.display());
    let resp = fetch_preview(&client, &base_url, &[("path", localhost_uri.as_str())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);

    // Percent-encoded spaces inside a file:// URI.
    let encoded = format!("file://{}", spaced.display()).replace(' ', "%20");
    let resp = fetch_preview(&client, &base_url, &[("path", encoded.as_str())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.text.as_deref(), Some("spaced"));

    // Large text file truncation.
    let resp = fetch_preview(&client, &base_url, &[("path", big.to_str().unwrap())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.kind, FsPreviewKind::Text);
    assert!(body.truncated);
    assert_eq!(body.truncated_bytes, Some(1_048_576));
    assert_eq!(body.text.as_deref().unwrap().len(), 1_048_576);

    // Binary sniffing (NUL byte in an unknown extension).
    let resp = fetch_preview(&client, &base_url, &[("path", sniffed.to_str().unwrap())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.kind, FsPreviewKind::Binary);
    assert!(body.is_binary);
    assert!(body.text.is_none());

    // Image preview.
    let resp = fetch_preview(&client, &base_url, &[("path", png.to_str().unwrap())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.kind, FsPreviewKind::Image);
    assert_eq!(body.mime_type, "image/png");
    assert!(body.is_binary);
    assert!(body.text.is_none());

    // SVG preview keeps source text for safe <img> rendering + source toggle.
    let resp = fetch_preview(&client, &base_url, &[("path", svg.to_str().unwrap())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.kind, FsPreviewKind::Svg);
    assert_eq!(body.mime_type, "image/svg+xml");
    assert_eq!(body.language.as_deref(), Some("xml"));
    assert!(!body.is_binary);
    assert!(body.text.as_deref().unwrap().contains("<svg"));

    // Missing path -> 404.
    let missing = temp.path().join("nope.txt");
    let resp = fetch_preview(&client, &base_url, &[("path", missing.to_str().unwrap())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::NOT_FOUND);

    // Relative path without base_dir -> 400.
    let resp = fetch_preview(&client, &base_url, &[("path", "notes.txt")]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"], "Relative path requires base_dir");

    // Empty path -> 400.
    let resp = fetch_preview(&client, &base_url, &[("path", "")]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST);

    // Special files (e.g. FIFOs) are not previewable.
    #[cfg(unix)]
    {
        let fifo = temp.path().join("pipe.fifo");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(status.success());
        let resp =
            fetch_preview(&client, &base_url, &[("path", fifo.to_str().unwrap())]).await;
        assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST);
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["error"], "Special files cannot be previewed");
    }

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn e2e_fs_preview_directory_entries_sorting_and_hidden_toggle() {
    use hmux::protocol::{FsPreviewKind, FsPreviewResponse};

    let temp = TempDir::new().unwrap();
    let (base_url, manager, server_handle) = spawn_fs_preview_server(None).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    std::fs::create_dir_all(temp.path().join("adir")).unwrap();
    std::fs::create_dir_all(temp.path().join("zdir")).unwrap();
    std::fs::create_dir_all(temp.path().join(".hidden_dir")).unwrap();
    std::fs::write(temp.path().join("A.txt"), "a").unwrap();
    std::fs::write(temp.path().join("b.txt"), "b").unwrap();
    std::fs::write(temp.path().join(".secret"), "s").unwrap();

    let resp = fetch_preview(&client, &base_url, &[("path", temp.path().to_str().unwrap())]).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    assert_eq!(body.kind, FsPreviewKind::Directory);
    assert_eq!(body.mime_type, "inode/directory");
    assert_eq!(body.size, 0);
    assert!(!body.is_binary);
    assert!(!body.truncated);
    assert!(body.text.is_none());
    assert!(body.line_count.is_none());
    let entries = body.entries.unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["adir", "zdir", "A.txt", "b.txt"]);
    assert!(entries[0].is_dir && entries[1].is_dir);
    assert!(!entries[2].is_dir && !entries[3].is_dir);

    let resp = fetch_preview(
        &client,
        &base_url,
        &[("path", temp.path().to_str().unwrap()), ("show_hidden", "true")],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: FsPreviewResponse = resp.json().await.unwrap();
    let entries = body.entries.unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        vec![".hidden_dir", "adir", "zdir", ".secret", "A.txt", "b.txt"]
    );

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn e2e_fs_raw_streaming_headers_and_safety() {
    let temp = TempDir::new().unwrap();
    let (base_url, manager, server_handle) = spawn_fs_preview_server(None).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let raw_content = "raw file body\n";
    let notes = temp.path().join("notes.txt");
    std::fs::write(&notes, raw_content).unwrap();
    let html = temp.path().join("page.html");
    std::fs::write(&html, "<html><script>alert(1)</script></html>").unwrap();
    let svg = temp.path().join("icon.svg");
    std::fs::write(&svg, "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>").unwrap();

    // Stream regular file bytes with hardened headers.
    let resp = client
        .get(format!("{base_url}/api/fs/raw"))
        .query(&[("path", notes.to_str().unwrap())])
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("text/plain")
    );
    assert_eq!(
        resp.headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        resp.headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-cache")
    );
    let expected_len = raw_content.len().to_string();
    assert_eq!(
        resp.headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()),
        Some(expected_len.as_str())
    );
    assert!(resp.headers().get("content-security-policy").is_none());
    let bytes = resp.bytes().await.unwrap();
    assert_eq!(&bytes[..], raw_content.as_bytes());

    // download=true sets an attachment disposition.
    let resp = client
        .get(format!("{base_url}/api/fs/raw"))
        .query(&[("path", notes.to_str().unwrap()), ("download", "true")])
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("content-disposition")
            .and_then(|v| v.to_str().ok()),
        Some("attachment; filename=\"notes.txt\"")
    );

    // Active HTML content is sandboxed so scripts can never execute.
    let resp = client
        .get(format!("{base_url}/api/fs/raw"))
        .query(&[("path", html.to_str().unwrap())])
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("text/html")
    );
    let csp = resp
        .headers()
        .get("content-security-policy")
        .and_then(|v| v.to_str().ok())
        .unwrap();
    assert!(csp.contains("sandbox"));
    assert!(csp.contains("default-src 'none'"));

    // SVG raw responses are sandboxed too.
    let resp = client
        .get(format!("{base_url}/api/fs/raw"))
        .query(&[("path", svg.to_str().unwrap())])
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("image/svg+xml")
    );
    assert!(
        resp.headers()
            .get("content-security-policy")
            .is_some()
    );

    // Directories cannot be streamed.
    let resp = client
        .get(format!("{base_url}/api/fs/raw"))
        .query(&[("path", temp.path().to_str().unwrap())])
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST);

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn e2e_fs_preview_and_raw_require_auth() {
    let temp = TempDir::new().unwrap();
    let notes = temp.path().join("notes.txt");
    std::fs::write(&notes, "protected\n").unwrap();

    let (base_url, manager, server_handle) = spawn_fs_preview_server(Some("fs-secret")).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    for endpoint in ["/api/fs/preview", "/api/fs/raw"] {
        let resp = client
            .get(format!("{base_url}{endpoint}"))
            .query(&[("path", notes.to_str().unwrap())])
            .send()
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            reqwest::StatusCode::UNAUTHORIZED,
            "endpoint {endpoint}"
        );

        let resp = client
            .get(format!("{base_url}{endpoint}"))
            .query(&[("path", notes.to_str().unwrap())])
            .header("Authorization", "Bearer fs-secret")
            .send()
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            reqwest::StatusCode::OK,
            "endpoint {endpoint}"
        );
    }

    let approvals_unauth = client
        .get(format!("{base_url}/api/approvals"))
        .send()
        .await
        .unwrap();
    assert_eq!(approvals_unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

    let approvals_auth = client
        .get(format!("{base_url}/api/approvals"))
        .header("Authorization", "Bearer fs-secret")
        .send()
        .await
        .unwrap();
    assert_eq!(approvals_auth.status(), reqwest::StatusCode::OK);

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn e2e_approvals_sync_across_frontends_and_reconnect() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("proj");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();

    let script = write_mock_agent_script(temp.path());
    let agents = vec![AgentDefinition {
        id: "agent_a".to_string(),
        name: "Agent A".to_string(),
        description: "Mock approval agent".to_string(),
        command: script.display().to_string(),
        args: vec![],
        env: HashMap::from([
            ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
            ("MOCK_AGENT_TAG".to_string(), "agent_a".to_string()),
        ]),
        context_window: None,
        ..Default::default()
    }];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let ws_url = format!("{}/ws", base_url.replace("http://", "ws://"));

    // Frontend A connects and receives an initial `approvals_synced` snapshot.
    let (mut ws_a, _) = connect_async(&ws_url).await.unwrap();
    let first_msg = tokio::time::timeout(Duration::from_secs(3), ws_a.next())
        .await
        .expect("timed out waiting for initial approvals_synced")
        .unwrap()
        .unwrap();
    let first_txt = first_msg.into_text().unwrap();
    let initial_env: WsEnvelope = serde_json::from_str(&first_txt).unwrap();
    assert!(matches!(
        initial_env.event_type,
        hmux::protocol::WsEventType::ApprovalsSynced
    ));
    assert_eq!(initial_env.payload["reason"], "connected");
    assert_eq!(initial_env.payload["permissions"], json!({}));

    // Create session and trigger a permission request.
    let snap: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "agent_a", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tab_id = snap["tab_id"].as_str().unwrap().to_string();

    let resp = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "ASK_PERMISSION please" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::ACCEPTED);

    let mut perm_request_id = None;
    let mut requested_version = 0u64;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(msg))) = tokio::time::timeout(Duration::from_millis(500), ws_a.next()).await
            && let tokio_tungstenite::tungstenite::Message::Text(txt) = msg
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && matches!(
                env.event_type,
                hmux::protocol::WsEventType::PermissionRequested
            )
        {
            perm_request_id = env.payload["request_id"].as_str().map(str::to_string);
            requested_version = env.payload["approvals_version"].as_u64().unwrap_or(0);
            break;
        }
    }
    let req_id = perm_request_id.expect("Did not receive permission_requested on WS A");
    assert!(requested_version >= 1);

    // Authoritative HTTP endpoint returns the pending approval.
    let approvals_before: Value = client
        .get(format!("{base_url}/api/approvals"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(approvals_before["version"].as_u64().unwrap(), requested_version);
    assert_eq!(
        approvals_before["permissions"][&tab_id][0]["request_id"],
        req_id
    );

    // Frontend B connects while approval is pending and immediately receives it via `approvals_synced`.
    let (mut ws_b, _) = connect_async(&ws_url).await.unwrap();
    let b_first = tokio::time::timeout(Duration::from_secs(3), ws_b.next())
        .await
        .expect("timed out waiting for WS B initial approvals_synced")
        .unwrap()
        .unwrap();
    let b_env: WsEnvelope = serde_json::from_str(&b_first.into_text().unwrap()).unwrap();
    assert!(matches!(
        b_env.event_type,
        hmux::protocol::WsEventType::ApprovalsSynced
    ));
    assert_eq!(b_env.payload["permissions"][&tab_id][0]["request_id"], req_id);

    // Frontend B resolves the approval; Frontend A must receive `permission_resolved`.
    let approve_resp = client
        .post(format!("{base_url}/api/permissions/{req_id}"))
        .json(&json!({ "outcome": "selected", "option_id": "allow_1" }))
        .send()
        .await
        .unwrap();
    assert!(approve_resp.status().is_success());

    let mut saw_resolved = false;
    let mut resolved_version = 0u64;
    let deadline2 = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline2 {
        if let Ok(Some(Ok(msg))) = tokio::time::timeout(Duration::from_millis(500), ws_a.next()).await
            && let tokio_tungstenite::tungstenite::Message::Text(txt) = msg
            && let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt)
            && env.tab_id == tab_id
            && matches!(
                env.event_type,
                hmux::protocol::WsEventType::PermissionResolved
            )
            && env.payload["request_id"] == req_id
        {
            saw_resolved = true;
            resolved_version = env.payload["approvals_version"].as_u64().unwrap_or(0);
            break;
        }
    }
    assert!(saw_resolved, "WS A did not receive permission_resolved");
    assert!(resolved_version > requested_version);

    // A stale duplicate resolution returns 404, and `/api/approvals` confirms it is gone.
    let stale_resp = client
        .post(format!("{base_url}/api/permissions/{req_id}"))
        .json(&json!({ "outcome": "selected", "option_id": "allow_1" }))
        .send()
        .await
        .unwrap();
    assert_eq!(stale_resp.status(), reqwest::StatusCode::NOT_FOUND);

    let approvals_after: Value = client
        .get(format!("{base_url}/api/approvals"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(approvals_after["version"].as_u64().unwrap(), resolved_version);
    assert_eq!(approvals_after["permissions"], json!({}));

    // A reconnecting client immediately gets an empty `approvals_synced` snapshot.
    let (mut ws_c, _) = connect_async(&ws_url).await.unwrap();
    let c_first = tokio::time::timeout(Duration::from_secs(3), ws_c.next())
        .await
        .expect("timed out waiting for WS C initial approvals_synced")
        .unwrap()
        .unwrap();
    let c_env: WsEnvelope = serde_json::from_str(&c_first.into_text().unwrap()).unwrap();
    assert!(matches!(
        c_env.event_type,
        hmux::protocol::WsEventType::ApprovalsSynced
    ));
    assert_eq!(c_env.payload["permissions"], json!({}));
    assert_eq!(c_env.payload["version"].as_u64().unwrap(), resolved_version);

    manager.shutdown_all().await;
    server_handle.abort();
}

#[tokio::test]
async fn e2e_in_session_mode_and_config_switch_during_running_turn() {
    let temp = TempDir::new().unwrap();
    let log_dir = temp.path().join("logs");
    let project_dir = temp.path().join("mid_turn_proj");
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();

    let script = write_mock_agent_script(temp.path());
    let agents = vec![AgentDefinition {
        id: "mid_turn_agent".to_string(),
        name: "Mid-Turn Agent".to_string(),
        description: "Supports ACP mode & config changes during an active turn".to_string(),
        command: script.display().to_string(),
        args: vec![],
        env: HashMap::from([
            ("MOCK_LOG_DIR".to_string(), log_dir.display().to_string()),
            ("MOCK_AGENT_TAG".to_string(), "mid_turn_agent".to_string()),
            ("MOCK_MODES".to_string(), "default,plan,acceptEdits".to_string()),
            ("MOCK_REPORT_MODEL".to_string(), "1".to_string()),
        ]),
        context_window: None,
        ..Default::default()
    }];

    let (base_url, manager, server_handle) = start_test_server(agents).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    let created: Value = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "agent_id": "mid_turn_agent", "cwd": project_dir }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tab_id = created["tab_id"].as_str().unwrap().to_string();

    // Wait for initialization to finish and reach idle with initial modes & config options
    let init_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(s) = sessions.iter().find(|s| s["tab_id"] == tab_id)
            && s["status"] == "idle"
            && s["session_modes"]["current_mode_id"] == "default"
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < init_deadline,
            "session did not reach idle with session_modes"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    // Start a long-running prompt turn so status transitions to `running`
    let prompt_resp = client
        .post(format!("{base_url}/api/sessions/{tab_id}/prompt"))
        .json(&json!({ "text": "MOCK_SLEEP:1.2 hello mid-turn" }))
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_resp.status(), reqwest::StatusCode::ACCEPTED);

    let run_deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(s) = sessions.iter().find(|s| s["tab_id"] == tab_id)
            && s["status"] == "running"
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < run_deadline,
            "session did not enter running state"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 1. Switch ACP Mode while the prompt turn is STILL running
    let mode_resp = client
        .post(format!("{base_url}/api/sessions/{tab_id}/mode"))
        .json(&json!({ "mode_id": "plan" }))
        .send()
        .await
        .unwrap();
    assert_eq!(mode_resp.status(), reqwest::StatusCode::OK);
    let mode_snap: Value = mode_resp.json().await.unwrap();
    assert_eq!(mode_snap["status"], "running");
    assert_eq!(mode_snap["session_modes"]["current_mode_id"], "plan");

    // 2. Switch ACP Config Options (model & effort) while the prompt turn is STILL running
    let model_resp = client
        .post(format!("{base_url}/api/sessions/{tab_id}/config"))
        .json(&json!({ "config_id": "model", "value": "model-beta" }))
        .send()
        .await
        .unwrap();
    assert_eq!(model_resp.status(), reqwest::StatusCode::OK);
    let model_body: Value = model_resp.json().await.unwrap();
    let cfg_opts = model_body["config_options"].as_array().unwrap();
    assert!(
        cfg_opts
            .iter()
            .any(|o| o["id"] == "model" && o["currentValue"] == "model-beta")
    );

    let effort_resp = client
        .post(format!("{base_url}/api/sessions/{tab_id}/config"))
        .json(&json!({ "config_id": "effort", "value": "high" }))
        .send()
        .await
        .unwrap();
    assert_eq!(effort_resp.status(), reqwest::StatusCode::OK);
    let effort_body: Value = effort_resp.json().await.unwrap();
    let effort_opts = effort_body["config_options"].as_array().unwrap();
    assert!(
        effort_opts
            .iter()
            .any(|o| o["id"] == "effort" && o["currentValue"] == "high")
    );

    // Wait for the running prompt turn to finish naturally
    let idle_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let sessions: Vec<Value> = client
            .get(format!("{base_url}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(s) = sessions.iter().find(|s| s["tab_id"] == tab_id)
            && s["status"] == "idle"
        {
            assert_eq!(s["session_modes"]["current_mode_id"], "plan");
            let opts = s["config_options"].as_array().unwrap();
            assert!(
                opts.iter()
                    .any(|o| o["id"] == "model" && o["currentValue"] == "model-beta")
            );
            assert!(
                opts.iter()
                    .any(|o| o["id"] == "effort" && o["currentValue"] == "high")
            );
            break;
        }
        assert!(
            tokio::time::Instant::now() < idle_deadline,
            "session did not return to idle after running turn"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Verify the echoed turn output observed the mid-turn mode & model updates
    let events: Vec<Value> = client
        .get(format!("{base_url}/api/sessions/{tab_id}/events"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let echoed = events.iter().any(|e| {
        e["payload"]["update"]["content"]["text"]
            .as_str()
            .is_some_and(|t| t.contains("mode=plan") && t.contains("model=model-beta"))
    });
    assert!(
        echoed,
        "expected agent turn reply to observe mid-turn mode=plan and model=model-beta"
    );

    manager.shutdown_all().await;
    server_handle.abort();
}
