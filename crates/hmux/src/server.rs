use crate::config::{
    AgentDefinition, DEFAULT_MAX_IDLE_SUB_SESSIONS, default_sub_agent_modes_for,
    is_antigravity_agent, load_project_collaboration, project_hub_path, save_project_collaboration,
};
use crate::discovery::resolve_executable_in_path;
use crate::manager::SessionManager;
use crate::net::constant_time_eq;
use crate::protocol::{
    AgentUpsertRequest, AuthLoginRequest, AuthStatusResponse, CreateSessionRequest,
    ElicitationDecisionRequest, FsBreadcrumb, FsBrowseEntry, FsBrowseResponse, FsMkdirRequest,
    FsPreviewDirEntry, FsPreviewKind, FsPreviewResponse, FsRootShortcut, GitCommitDetailResponse,
    GitDiffDetailResponse, GitDiffScope, GitLogResponse, GitStatusResponse,
    InternalCancelDelegateRequest, InternalDelegateRequest, InternalDelegateStreamItem,
    InternalWaitSubAgentsRequest, LoadHistoricalSessionRequest, PermissionDecisionRequest,
    ProbeAgentModesRequest, ProjectCheckResponse, SaveProjectCollaborationRequest,
    SendPromptRequest, ServerInfoResponse, SessionTurnChangesSummary, SetConfigOptionRequest,
    SetSessionModePayload, TestAgentQuotaRequest, TurnFileDiffResponse,
    UpdateSessionCollaborationRequest, WsEnvelope, WsEventType, now_millis,
};
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, Query, Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Json, Response};
use axum::routing::{delete, get, post, put};
use axum::Router;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::sync::Notify;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::{BroadcastStream, UnboundedReceiverStream};
use tokio_util::io::ReaderStream;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
pub struct ServerControl {
    pub bind_addr: String,
    pub lan_urls: Vec<String>,
    pub auth_token: Option<String>,
    pub started_at: u64,
    pub control_token: Option<String>,
    pub shutdown_notify: Arc<Notify>,
}

impl Default for ServerControl {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:0".to_string(),
            lan_urls: Vec::new(),
            auth_token: None,
            started_at: now_millis(),
            control_token: None,
            shutdown_notify: Arc::new(Notify::new()),
        }
    }
}

const AUTH_COOKIE_NAME: &str = "hmux_token";
const AUTH_COOKIE_MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;

#[derive(Clone)]
pub struct AppState {
    pub manager: Arc<SessionManager>,
    pub control: ServerControl,
}

pub fn build_router(manager: Arc<SessionManager>, web_dir: Option<PathBuf>) -> Router {
    build_router_with_control(manager, web_dir, ServerControl::default())
}

pub fn build_router_with_control(
    manager: Arc<SessionManager>,
    web_dir: Option<PathBuf>,
    control: ServerControl,
) -> Router {
    let state = AppState { manager, control };

    let protected_api = Router::new()
        .route("/api/server/info", get(get_server_info))
        .route("/api/agents", get(list_agents).post(create_agent))
        .route("/api/agents/quotas", get(list_agent_quotas))
        .route("/api/agents/quota/test", post(test_agent_quota))
        .route("/api/agents/{agent_id}", put(update_agent).delete(delete_agent))
        .route("/api/agents/{agent_id}/quota", get(get_agent_quota))
        .route("/api/agents/{agent_id}/probe-modes", post(probe_agent_modes))
        .route("/api/agents/{agent_id}/history", get(list_agent_history))
        .route(
            "/api/agents/{agent_id}/history/{session_id}",
            delete(delete_agent_history_session),
        )
        .route("/api/fs/browse", get(browse_directory))
        .route("/api/fs/mkdir", post(create_directory))
        .route("/api/fs/preview", get(preview_file))
        .route("/api/fs/raw", get(raw_file))
        .route("/api/projects/check", get(check_project))
        .route("/api/projects/collaboration", put(save_project_collab))
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route("/api/sessions/load", post(load_historical_session))
        .route("/api/sessions/{tab_id}", delete(close_session))
        .route("/api/sessions/{tab_id}/events", get(get_session_events))
        .route("/api/sessions/{tab_id}/changes", get(get_session_changes))
        .route(
            "/api/sessions/{tab_id}/changes/refresh",
            post(refresh_session_changes),
        )
        .route(
            "/api/sessions/{tab_id}/changes/diff",
            get(get_session_change_diff),
        )
        .route(
            "/api/sessions/{tab_id}/git/status",
            get(get_session_git_status),
        )
        .route(
            "/api/sessions/{tab_id}/git/diff",
            get(get_session_git_diff),
        )
        .route("/api/sessions/{tab_id}/git/log", get(get_session_git_log))
        .route(
            "/api/sessions/{tab_id}/git/commits/{oid}",
            get(get_session_git_commit_detail),
        )
        .route(
            "/api/sessions/{tab_id}/git/commits/{oid}/diff",
            get(get_session_git_commit_diff),
        )
        .route("/api/sessions/{tab_id}/prompt", post(send_prompt))
        .route("/api/sessions/{tab_id}/config", post(set_session_config))
        .route("/api/sessions/{tab_id}/mode", post(set_session_mode))
        .route("/api/sessions/{tab_id}/collaboration", put(update_session_collab))
        .route("/api/sessions/{tab_id}/cancel", post(cancel_session))
        .route("/api/approvals", get(list_pending_approvals))
        .route("/api/permissions/{request_id}", post(resolve_permission))
        .route("/api/elicitations/{request_id}", post(resolve_elicitation))
        .route("/ws", get(ws_handler))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_auth_middleware,
        ));

    let public_and_internal = Router::new()
        .route("/api/auth/status", get(get_auth_status))
        .route("/api/auth/login", post(auth_login))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/server/shutdown", post(shutdown_server))
        .route("/internal/mcp/agents", get(internal_mcp_agents))
        .route("/internal/mcp/delegate", post(internal_mcp_delegate))
        .route("/internal/mcp/cancel_request", post(internal_mcp_cancel_request))
        .route("/internal/mcp/start", post(internal_mcp_start))
        .route("/internal/mcp/wait", post(internal_mcp_wait))
        .route("/internal/mcp/sub_sessions", get(internal_mcp_list_sub_sessions))
        .route("/internal/mcp/sub_sessions/{sub_session_id}", get(internal_mcp_get_sub_agent))
        .route(
            "/internal/mcp/sub_sessions/{sub_session_id}/cancel",
            post(internal_mcp_cancel_sub_agent),
        )
        .route(
            "/internal/mcp/sub_sessions/{sub_session_id}/close",
            post(internal_mcp_close_sub_agent),
        );

    let api = Router::new()
        .merge(protected_api)
        .merge(public_and_internal)
        .layer(CorsLayer::permissive())
        .with_state(state);

    if let Some(dir) = resolve_web_dir(web_dir) {
        let index = dir.join("index.html");
        let service = ServeDir::new(dir).fallback(ServeFile::new(index));
        api.fallback_service(service)
    } else {
        api.fallback(get(missing_web_ui))
    }
}

pub fn resolve_web_dir(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(dir) = explicit
        && dir.join("index.html").exists()
    {
        return Some(dir);
    }
    if let Ok(env_dir) = std::env::var("HMUX_WEB_DIR") {
        let p = PathBuf::from(env_dir);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    let mut candidates = vec![PathBuf::from("web/dist")];
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        candidates.push(exe_dir.join("web/dist"));
        candidates.push(exe_dir.join("../web/dist"));
        candidates.push(exe_dir.join("../../web/dist"));
        candidates.push(exe_dir.join("../../../web/dist"));
    }
    let manifest_web = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
    candidates.push(manifest_web);

    candidates.into_iter().find(|p| p.join("index.html").exists())
}

async fn missing_web_ui() -> Html<&'static str> {
    Html(
        r#"<!doctype html><html><body style="font-family:sans-serif;padding:2rem;background:#0f172a;color:#e2e8f0">
        <h2>Hmux Agent Hub</h2>
        <p>Static web UI bundle (<code>web/dist</code>) was not found. Run <code>npm run build</code> in <code>web/</code> or pass <code>--web-dir</code>.</p>
        </body></html>"#,
    )
}

fn json_error(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": msg.into() })))
}

fn percent_decode_query_value(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (
                    (bytes[i + 1] as char).to_digit(16),
                    (bytes[i + 2] as char).to_digit(16),
                ) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn extract_cookie_token(headers: &HeaderMap) -> Option<String> {
    for val in headers.get_all(header::COOKIE) {
        let Ok(raw) = val.to_str() else { continue };
        for part in raw.split(';') {
            let trimmed = part.trim();
            if let Some((name, value)) = trimmed.split_once('=')
                && name.trim() == AUTH_COOKIE_NAME
            {
                let v = value.trim();
                if v.is_empty() {
                    continue;
                }
                if let Ok(decoded) = URL_SAFE_NO_PAD.decode(v)
                    && let Ok(s) = String::from_utf8(decoded)
                {
                    return Some(s);
                }
                return Some(v.to_string());
            }
        }
    }
    None
}

fn extract_query_token(uri: &Uri) -> Option<String> {
    let query = uri.query()?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == "token"
            && !v.is_empty()
        {
            return Some(percent_decode_query_value(v));
        }
    }
    None
}

fn is_request_authenticated(state: &AppState, headers: &HeaderMap, uri: &Uri) -> bool {
    let Some(expected) = state.control.auth_token.as_deref() else {
        return true;
    };

    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let trimmed = auth.trim();
        if trimmed.len() > 7 && trimmed[..7].eq_ignore_ascii_case("bearer ") {
            let candidate = trimmed[7..].trim();
            if constant_time_eq(candidate.as_bytes(), expected.as_bytes()) {
                return true;
            }
        }
    }

    if let Some(candidate) = headers.get("X-Hmux-Token").and_then(|v| v.to_str().ok())
        && constant_time_eq(candidate.trim().as_bytes(), expected.as_bytes())
    {
        return true;
    }

    if let Some(cookie_token) = extract_cookie_token(headers)
        && constant_time_eq(cookie_token.as_bytes(), expected.as_bytes())
    {
        return true;
    }

    if let Some(query_token) = extract_query_token(uri)
        && constant_time_eq(query_token.as_bytes(), expected.as_bytes())
    {
        return true;
    }

    false
}

async fn require_auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    if is_request_authenticated(&state, req.headers(), req.uri()) {
        return next.run(req).await;
    }
    json_error(
        StatusCode::UNAUTHORIZED,
        "Authentication required. Provide Authorization: Bearer <token>, X-Hmux-Token header, or sign in via /api/auth/login.",
    )
    .into_response()
}

async fn get_auth_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Json<AuthStatusResponse> {
    let auth_required = state.control.auth_token.is_some();
    let authenticated = is_request_authenticated(&state, &headers, &uri);
    Json(AuthStatusResponse {
        service: "hmux".to_string(),
        auth_required,
        authenticated,
    })
}

async fn auth_login(
    State(state): State<AppState>,
    Json(req): Json<AuthLoginRequest>,
) -> Response {
    let Some(expected) = state.control.auth_token.as_deref() else {
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "auth_required": false })),
        )
            .into_response();
    };

    if !constant_time_eq(req.token.trim().as_bytes(), expected.as_bytes()) {
        return json_error(StatusCode::UNAUTHORIZED, "Invalid access token").into_response();
    }

    let encoded = URL_SAFE_NO_PAD.encode(expected.as_bytes());
    let cookie = format!(
        "{AUTH_COOKIE_NAME}={encoded}; HttpOnly; SameSite=Lax; Path=/; Max-Age={AUTH_COOKIE_MAX_AGE_SECS}"
    );
    let mut resp = (
        StatusCode::OK,
        Json(json!({ "ok": true, "auth_required": true })),
    )
        .into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

async fn auth_logout() -> Response {
    let cookie = format!("{AUTH_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0");
    let mut resp = (StatusCode::OK, Json(json!({ "ok": true }))).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

async fn get_server_info(State(state): State<AppState>) -> Json<ServerInfoResponse> {
    let sessions = state.manager.list_sessions().await;
    let active_sessions = sessions.len();
    let root_sessions = sessions
        .iter()
        .filter(|s| s.parent_tab_id.is_none())
        .count();

    Json(ServerInfoResponse {
        service: "hmux".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        pid: std::process::id(),
        bind_addr: state.control.bind_addr.clone(),
        lan_urls: state.control.lan_urls.clone(),
        auth_required: state.control.auth_token.is_some(),
        started_at: state.control.started_at,
        active_sessions,
        root_sessions,
    })
}

async fn shutdown_server(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let Some(expected) = state.control.control_token.as_deref() else {
        return Err(json_error(
            StatusCode::FORBIDDEN,
            "Server shutdown control token is not enabled",
        ));
    };

    let provided = headers
        .get("X-Hmux-Control-Token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    if provided.is_empty() || provided != expected {
        return Err(json_error(
            StatusCode::UNAUTHORIZED,
            "Invalid or missing X-Hmux-Control-Token header",
        ));
    }

    let notify = state.control.shutdown_notify.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        notify.notify_waiters();
    });

    Ok(Json(json!({ "ok": true })))
}

fn agent_to_json(a: &AgentDefinition) -> Value {
    let resolved = resolve_executable_in_path(&a.command);
    let quota_command_installed = a
        .quota
        .as_ref()
        .is_some_and(|q| resolve_executable_in_path(&q.command).is_some());
    json!({
        "id": a.id,
        "name": a.name,
        "description": a.description,
        "command": a.command,
        "args": a.args,
        "env": a.env,
        "context_window": a.context_window,
        "allow_as_sub_agent": a.allow_as_sub_agent,
        "is_antigravity": is_antigravity_agent(&a.id, &a.command),
        "sub_agent_modes": a.sub_agent_modes,
        "sub_agent_models": a.sub_agent_models,
        "quota": a.quota,
        "quota_configured": a.quota.is_some(),
        "quota_command_installed": quota_command_installed,
        "installed": resolved.is_some(),
        "resolved_path": resolved.map(|p| p.display().to_string()),
    })
}

async fn list_agents(State(state): State<AppState>) -> Json<Value> {
    let agents: Vec<Value> = state
        .manager
        .list_agents()
        .await
        .iter()
        .map(agent_to_json)
        .collect();
    Json(Value::Array(agents))
}

async fn create_agent(
    State(state): State<AppState>,
    Json(req): Json<AgentUpsertRequest>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    let allow_as_sub_agent = req
        .allow_as_sub_agent
        .unwrap_or_else(|| !is_antigravity_agent(&req.id, &req.command));
    let sub_agent_modes = req
        .sub_agent_modes
        .unwrap_or_else(|| default_sub_agent_modes_for(&req.id, &req.command));
    let sub_agent_models = req.sub_agent_models.unwrap_or_default();
    let quota = req.quota.flatten();
    let def = AgentDefinition {
        id: req.id,
        name: req.name,
        description: req.description,
        command: req.command,
        args: req.args,
        env: req.env,
        context_window: req.context_window,
        allow_as_sub_agent,
        sub_agent_modes,
        sub_agent_models,
        quota,
    };
    match state.manager.add_agent(def).await {
        Ok(created) => Ok((StatusCode::CREATED, Json(agent_to_json(&created)))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("already exists") {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            Err(json_error(status, msg))
        }
    }
}

async fn update_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(req): Json<AgentUpsertRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let existing = state.manager.get_agent_definition(&agent_id).await;
    let allow_as_sub_agent = req
        .allow_as_sub_agent
        .or_else(|| existing.as_ref().map(|e| e.allow_as_sub_agent))
        .unwrap_or_else(|| !is_antigravity_agent(&agent_id, &req.command));
    let sub_agent_modes = req
        .sub_agent_modes
        .or_else(|| existing.as_ref().map(|e| e.sub_agent_modes.clone()))
        .unwrap_or_else(|| default_sub_agent_modes_for(&agent_id, &req.command));
    let sub_agent_models = req
        .sub_agent_models
        .or_else(|| existing.as_ref().map(|e| e.sub_agent_models.clone()))
        .unwrap_or_default();
    let quota = match req.quota {
        Some(explicit) => explicit,
        None => existing.as_ref().and_then(|e| e.quota.clone()),
    };
    let def = AgentDefinition {
        id: agent_id.clone(),
        name: req.name,
        description: req.description,
        command: req.command,
        args: req.args,
        env: req.env,
        context_window: req.context_window,
        allow_as_sub_agent,
        sub_agent_modes,
        sub_agent_models,
        quota,
    };
    match state.manager.update_agent(&agent_id, def).await {
        Ok(updated) => Ok(Json(agent_to_json(&updated))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("not found") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            Err(json_error(status, msg))
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct QuotaQueryParams {
    #[serde(default)]
    refresh: bool,
    #[serde(default = "default_true")]
    include_unconfigured: bool,
}

fn default_true() -> bool {
    true
}

async fn list_agent_quotas(
    State(state): State<AppState>,
    Query(params): Query<QuotaQueryParams>,
) -> Json<Value> {
    let resp = state
        .manager
        .query_all_agent_quotas(params.refresh, params.include_unconfigured)
        .await;
    Json(serde_json::to_value(resp).unwrap_or(Value::Null))
}

async fn get_agent_quota(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<QuotaQueryParams>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state
        .manager
        .query_agent_quota(&agent_id, params.refresh)
        .await
    {
        Ok(snap) => Ok(Json(serde_json::to_value(snap).unwrap_or(Value::Null))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("Unknown agent") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            Err(json_error(status, msg))
        }
    }
}

async fn test_agent_quota(
    State(state): State<AppState>,
    Json(req): Json<TestAgentQuotaRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state.manager.test_agent_quota_draft(req).await {
        Ok(snap) => Ok(Json(serde_json::to_value(snap).unwrap_or(Value::Null))),
        Err(err) => Err(json_error(StatusCode::BAD_REQUEST, err.to_string())),
    }
}

async fn probe_agent_modes(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    maybe_req: Option<Json<ProbeAgentModesRequest>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let cwd = maybe_req.and_then(|Json(r)| r.cwd);
    match state.manager.probe_agent_modes(&agent_id, cwd).await {
        Ok(resp) => Ok(Json(serde_json::to_value(resp).unwrap_or(Value::Null))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("Unknown agent") {
                StatusCode::NOT_FOUND
            } else if msg.contains("Working directory") || msg.contains("not found in PATH") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn delete_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state.manager.delete_agent(&agent_id).await {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("not found") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

#[derive(Deserialize)]
struct FsBrowseQuery {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    show_hidden: bool,
}

fn collect_fs_roots() -> Vec<FsRootShortcut> {
    let mut roots = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut push_root = |name: String, path: PathBuf| {
        if path.is_dir() && seen.insert(path.clone()) {
            roots.push(FsRootShortcut { name, path });
        }
    };

    if let Some(home) = dirs::home_dir() {
        push_root("主目录 (~)".to_string(), home.clone());
        for (label, sub) in [
            ("Projects", "Projects"),
            ("Developer", "Developer"),
            ("Workspace", "Workspace"),
            ("桌面 (Desktop)", "Desktop"),
            ("文稿 (Documents)", "Documents"),
        ] {
            push_root(label.to_string(), home.join(sub));
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let name = cwd
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| format!("当前工作区 ({n})"))
            .unwrap_or_else(|| "当前工作区".to_string());
        push_root(name, cwd);
    }

    #[cfg(target_os = "macos")]
    {
        let volumes = std::path::Path::new("/Volumes");
        if volumes.is_dir()
            && let Ok(read_dir) = std::fs::read_dir(volumes)
        {
            let mut vol_paths: Vec<PathBuf> = read_dir
                .filter_map(|e| e.ok().map(|entry| entry.path()))
                .filter(|p| {
                    p.is_dir()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .map(|n| !n.starts_with('.'))
                            .unwrap_or(false)
                })
                .collect();
            vol_paths.sort();
            for vp in vol_paths {
                let label = vp
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Volume")
                    .to_string();
                push_root(format!("磁盘 · {label}"), vp);
            }
        }
    }

    push_root("根目录 (/)".to_string(), PathBuf::from("/"));
    roots
}

fn build_breadcrumbs(path: &std::path::Path) -> Vec<FsBreadcrumb> {
    let mut crumbs = Vec::new();
    let mut acc = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::RootDir => {
                acc.push(std::path::MAIN_SEPARATOR_STR);
                crumbs.push(FsBreadcrumb {
                    name: "/".to_string(),
                    path: acc.clone(),
                });
            }
            std::path::Component::Prefix(prefix) => {
                acc.push(prefix.as_os_str());
                crumbs.push(FsBreadcrumb {
                    name: prefix.as_os_str().to_string_lossy().to_string(),
                    path: acc.clone(),
                });
            }
            std::path::Component::Normal(part) => {
                acc.push(part);
                crumbs.push(FsBreadcrumb {
                    name: part.to_string_lossy().to_string(),
                    path: acc.clone(),
                });
            }
            _ => {}
        }
    }
    crumbs
}

async fn browse_directory(
    Query(q): Query<FsBrowseQuery>,
) -> Result<Json<FsBrowseResponse>, (StatusCode, Json<Value>)> {
    let raw_target = match q.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => dirs::home_dir()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/")),
    };

    if !raw_target.is_absolute() {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "Directory path must be absolute",
        ));
    }

    if !raw_target.exists() || !raw_target.is_dir() {
        return Err(json_error(
            StatusCode::NOT_FOUND,
            format!("Directory '{}' does not exist", raw_target.display()),
        ));
    }

    let current_path = std::fs::canonicalize(&raw_target).unwrap_or(raw_target);
    let parent_path = current_path.parent().map(|p| p.to_path_buf());
    let breadcrumbs = build_breadcrumbs(&current_path);

    let read_dir = std::fs::read_dir(&current_path).map_err(|e| {
        json_error(
            StatusCode::FORBIDDEN,
            format!("Cannot read directory '{}': {e}", current_path.display()),
        )
    })?;

    let mut entries = Vec::new();
    for entry_res in read_dir {
        let Ok(entry) = entry_res else { continue };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !q.show_hidden && name.starts_with('.') {
            continue;
        }
        let is_git_repo = path.join(".git").exists();
        let has_hub_config = path.join(".agents").join("hub.json").is_file();
        entries.push(FsBrowseEntry {
            name,
            path,
            is_git_repo,
            has_hub_config,
        });
    }

    entries.sort_by_key(|a| a.name.to_lowercase());
    entries.truncate(500);

    let is_git_repo = current_path.join(".git").exists();
    let has_hub_config = current_path.join(".agents").join("hub.json").is_file();
    let roots = collect_fs_roots();

    Ok(Json(FsBrowseResponse {
        current_path,
        parent_path,
        breadcrumbs,
        entries,
        roots,
        is_git_repo,
        has_hub_config,
    }))
}

async fn create_directory(
    Json(req): Json<FsMkdirRequest>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    if !req.parent_path.is_absolute() || !req.parent_path.is_dir() {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "Parent path must be an existing absolute directory",
        ));
    }
    let name = req.name.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
    {
        return Err(json_error(StatusCode::BAD_REQUEST, "Invalid folder name"));
    }

    let target = req.parent_path.join(name);
    if target.exists() {
        return Err(json_error(
            StatusCode::CONFLICT,
            format!("Folder '{}' already exists", target.display()),
        ));
    }

    std::fs::create_dir(&target).map_err(|e| {
        json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to create folder '{}': {e}", target.display()),
        )
    })?;

    Ok((
        StatusCode::CREATED,
        Json(json!({ "path": target })),
    ))
}

const MAX_PREVIEW_TEXT_BYTES: u64 = 1_048_576;
const MAX_PREVIEW_DIR_ENTRIES: usize = 500;
const BINARY_SNIFF_BYTES: usize = 8 * 1024;
const RAW_CONTENT_SECURITY_POLICY: &str =
    "sandbox; default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'";

#[derive(Deserialize)]
struct FsPreviewQuery {
    #[serde(default)]
    path: String,
    #[serde(default)]
    base_dir: Option<String>,
    #[serde(default)]
    show_hidden: bool,
}

#[derive(Deserialize)]
struct FsRawQuery {
    #[serde(default)]
    path: String,
    #[serde(default)]
    base_dir: Option<String>,
    #[serde(default)]
    download: bool,
}

struct FsTarget {
    path: PathBuf,
    meta: std::fs::Metadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MediaHint {
    Text,
    Markdown,
    Svg,
    Image,
    Pdf,
    Audio,
    Video,
    Binary,
}

struct FileTypeInfo {
    mime: &'static str,
    language: Option<&'static str>,
    hint: MediaHint,
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn strip_file_uri(input: &str) -> Option<String> {
    if !input.get(..7)?.eq_ignore_ascii_case("file://") {
        return None;
    }
    let mut rest = &input[7..];
    if rest
        .get(..10)
        .is_some_and(|head| head.eq_ignore_ascii_case("localhost/"))
    {
        rest = &rest[9..];
    }
    Some(percent_decode_path(rest))
}

fn normalize_windows_drive(path: String) -> String {
    #[cfg(windows)]
    {
        let bytes = path.as_bytes();
        if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':'
        {
            return path[1..].to_string();
        }
    }
    path
}

fn expand_home(path: &str) -> PathBuf {
    if path == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(path));
    }
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

fn resolve_path_string(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned = match strip_file_uri(trimmed) {
        Some(decoded) => normalize_windows_drive(decoded),
        None => trimmed.to_string(),
    };
    Some(expand_home(&cleaned))
}

async fn resolve_fs_target(
    raw_path: &str,
    raw_base: Option<&str>,
) -> Result<FsTarget, (StatusCode, Json<Value>)> {
    let Some(mut resolved) = resolve_path_string(raw_path) else {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "A non-empty 'path' query parameter is required",
        ));
    };

    if !resolved.is_absolute() {
        let base = raw_base.and_then(resolve_path_string);
        match base.filter(|p| p.is_absolute()) {
            Some(base) => resolved = base.join(resolved),
            None => {
                return Err(json_error(
                    StatusCode::BAD_REQUEST,
                    "Relative path requires base_dir",
                ));
            }
        }
    }

    let meta = match tokio::fs::metadata(&resolved).await {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(json_error(
                StatusCode::NOT_FOUND,
                format!("Path '{}' does not exist", resolved.display()),
            ));
        }
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(json_error(
                StatusCode::FORBIDDEN,
                format!("Permission denied for '{}'", resolved.display()),
            ));
        }
        Err(err) => {
            return Err(json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to stat '{}': {err}", resolved.display()),
            ));
        }
    };

    if !meta.is_file() && !meta.is_dir() {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "Special files cannot be previewed",
        ));
    }

    let path = std::fs::canonicalize(&resolved).unwrap_or(resolved);
    Ok(FsTarget { path, meta })
}

fn modified_millis(meta: &std::fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

fn detect_file_type(path: &FsPath) -> FileTypeInfo {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let known: Option<FileTypeInfo> = match file_name.as_str() {
        "dockerfile" | "containerfile" => Some(FileTypeInfo {
            mime: "text/x-dockerfile",
            language: Some("dockerfile"),
            hint: MediaHint::Text,
        }),
        "makefile" | "gnumakefile" | "justfile" => Some(FileTypeInfo {
            mime: "text/x-makefile",
            language: Some("makefile"),
            hint: MediaHint::Text,
        }),
        "cmakelists.txt" => Some(FileTypeInfo {
            mime: "text/plain",
            language: Some("plaintext"),
            hint: MediaHint::Text,
        }),
        "cargo.toml" | "cargo.lock" => Some(FileTypeInfo {
            mime: "application/toml",
            language: Some("toml"),
            hint: MediaHint::Text,
        }),
        ".gitignore" | ".gitattributes" | ".dockerignore" | ".npmrc" | ".editorconfig" => {
            Some(FileTypeInfo {
                mime: "text/plain",
                language: Some("plaintext"),
                hint: MediaHint::Text,
            })
        }
        _ => None,
    };
    if let Some(info) = known {
        return info;
    }
    if file_name == ".env" || file_name.starts_with(".env.") {
        return FileTypeInfo {
            mime: "text/plain",
            language: Some("plaintext"),
            hint: MediaHint::Text,
        };
    }

    let info = |mime, language, hint| FileTypeInfo {
        mime,
        language,
        hint,
    };
    match ext.as_str() {
        "md" | "markdown" | "mdx" => info(
            "text/markdown",
            Some("markdown"),
            MediaHint::Markdown,
        ),
        "svg" => info("image/svg+xml", Some("xml"), MediaHint::Svg),
        "png" => info("image/png", None, MediaHint::Image),
        "jpg" | "jpeg" => info("image/jpeg", None, MediaHint::Image),
        "gif" => info("image/gif", None, MediaHint::Image),
        "webp" => info("image/webp", None, MediaHint::Image),
        "ico" => info("image/x-icon", None, MediaHint::Image),
        "bmp" => info("image/bmp", None, MediaHint::Image),
        "avif" => info("image/avif", None, MediaHint::Image),
        "pdf" => info("application/pdf", None, MediaHint::Pdf),
        "mp3" => info("audio/mpeg", None, MediaHint::Audio),
        "wav" => info("audio/wav", None, MediaHint::Audio),
        "ogg" => info("audio/ogg", None, MediaHint::Audio),
        "m4a" => info("audio/mp4", None, MediaHint::Audio),
        "flac" => info("audio/flac", None, MediaHint::Audio),
        "aac" => info("audio/aac", None, MediaHint::Audio),
        "opus" => info("audio/opus", None, MediaHint::Audio),
        "mp4" => info("video/mp4", None, MediaHint::Video),
        "webm" => info("video/webm", None, MediaHint::Video),
        "mov" => info("video/quicktime", None, MediaHint::Video),
        "m4v" => info("video/x-m4v", None, MediaHint::Video),
        "ogv" => info("video/ogg", None, MediaHint::Video),
        "zip" => info("application/zip", None, MediaHint::Binary),
        "tar" => info("application/x-tar", None, MediaHint::Binary),
        "gz" | "tgz" => info("application/gzip", None, MediaHint::Binary),
        "bz2" => info("application/x-bzip2", None, MediaHint::Binary),
        "xz" => info("application/x-xz", None, MediaHint::Binary),
        "7z" => info("application/x-7z-compressed", None, MediaHint::Binary),
        "rar" => info("application/vnd.rar", None, MediaHint::Binary),
        "wasm" => info("application/wasm", None, MediaHint::Binary),
        "exe" | "dll" => info(
            "application/vnd.microsoft.portable-executable",
            None,
            MediaHint::Binary,
        ),
        "so" | "dylib" => info("application/x-sharedlib", None, MediaHint::Binary),
        "o" => info("application/x-object", None, MediaHint::Binary),
        "a" => info("application/x-archive", None, MediaHint::Binary),
        "bin" => info("application/octet-stream", None, MediaHint::Binary),
        "dmg" => info("application/x-apple-diskimage", None, MediaHint::Binary),
        "iso" => info("application/x-iso9660-image", None, MediaHint::Binary),
        "ttf" => info("font/ttf", None, MediaHint::Binary),
        "otf" => info("font/otf", None, MediaHint::Binary),
        "woff" => info("font/woff", None, MediaHint::Binary),
        "woff2" => info("font/woff2", None, MediaHint::Binary),
        "sqlite" | "db" => info("application/vnd.sqlite3", None, MediaHint::Binary),
        "pyc" => info("application/x-python-code", None, MediaHint::Binary),
        "class" => info("application/java-vm", None, MediaHint::Binary),
        "jar" => info("application/java-archive", None, MediaHint::Binary),
        "doc" => info("application/msword", None, MediaHint::Binary),
        "docx" => info(
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            None,
            MediaHint::Binary,
        ),
        "xls" => info("application/vnd.ms-excel", None, MediaHint::Binary),
        "xlsx" => info(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            None,
            MediaHint::Binary,
        ),
        "ppt" => info("application/vnd.ms-powerpoint", None, MediaHint::Binary),
        "pptx" => info(
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            None,
            MediaHint::Binary,
        ),
        "rs" => info("text/x-rust", Some("rust"), MediaHint::Text),
        "ts" | "mts" | "cts" | "tsx" => {
            info("text/typescript", Some("typescript"), MediaHint::Text)
        }
        "js" | "mjs" | "cjs" | "jsx" => {
            info("text/javascript", Some("javascript"), MediaHint::Text)
        }
        "py" | "pyi" => info("text/x-python", Some("python"), MediaHint::Text),
        "go" => info("text/x-go", Some("go"), MediaHint::Text),
        "java" => info("text/x-java", Some("java"), MediaHint::Text),
        "kt" | "kts" => info("text/x-kotlin", Some("kotlin"), MediaHint::Text),
        "swift" => info("text/x-swift", Some("swift"), MediaHint::Text),
        "c" | "h" => info("text/x-c", Some("c"), MediaHint::Text),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => {
            info("text/x-c++", Some("cpp"), MediaHint::Text)
        }
        "cs" => info("text/x-csharp", Some("csharp"), MediaHint::Text),
        "rb" => info("text/x-ruby", Some("ruby"), MediaHint::Text),
        "php" => info("text/x-php", Some("php"), MediaHint::Text),
        "sh" | "bash" | "zsh" | "fish" | "ksh" => {
            info("text/x-shellscript", Some("bash"), MediaHint::Text)
        }
        "ps1" | "psm1" => info(
            "application/x-powershell",
            Some("powershell"),
            MediaHint::Text,
        ),
        "sql" => info("application/sql", Some("sql"), MediaHint::Text),
        "json" | "jsonc" => info("application/json", Some("json"), MediaHint::Text),
        "yaml" | "yml" => info("application/yaml", Some("yaml"), MediaHint::Text),
        "toml" => info("application/toml", Some("toml"), MediaHint::Text),
        "xml" => info("application/xml", Some("xml"), MediaHint::Text),
        "html" | "htm" => info("text/html", Some("html"), MediaHint::Text),
        "css" => info("text/css", Some("css"), MediaHint::Text),
        "scss" => info("text/x-scss", Some("scss"), MediaHint::Text),
        "less" => info("text/x-less", Some("less"), MediaHint::Text),
        "diff" | "patch" => info("text/x-diff", Some("diff"), MediaHint::Text),
        "ini" | "cfg" | "conf" => info("text/plain", Some("ini"), MediaHint::Text),
        "lua" => info("text/x-lua", Some("lua"), MediaHint::Text),
        "zig" => info("text/x-zig", Some("zig"), MediaHint::Text),
        "graphql" | "gql" => info("application/graphql", Some("graphql"), MediaHint::Text),
        _ => info("text/plain", Some("plaintext"), MediaHint::Text),
    }
}

fn looks_binary(buf: &[u8]) -> bool {
    let sniff = &buf[..buf.len().min(BINARY_SNIFF_BYTES)];
    if sniff.is_empty() {
        return false;
    }
    if sniff.contains(&0) {
        return true;
    }
    let non_printable = sniff
        .iter()
        .filter(|&&b| (b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0c | 0x1b)) || b == 0x7f)
        .count();
    (non_printable as f64) / (sniff.len() as f64) > 0.30
}

fn trim_incomplete_utf8(buf: &mut Vec<u8>) {
    let len = buf.len();
    if len == 0 {
        return;
    }
    let mut idx = len - 1;
    let mut trailing = 0;
    while idx > 0 && (buf[idx] & 0xC0) == 0x80 {
        trailing += 1;
        idx -= 1;
        if trailing > 3 {
            return;
        }
    }
    let needed = match buf[idx] {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => return,
    };
    if trailing + 1 < needed {
        buf.truncate(idx);
    }
}

async fn read_file_prefix(
    path: &FsPath,
    limit: u64,
) -> Result<Vec<u8>, (StatusCode, Json<Value>)> {
    let file = tokio::fs::File::open(path).await.map_err(|err| {
        json_error(
            StatusCode::FORBIDDEN,
            format!("Cannot open '{}': {err}", path.display()),
        )
    })?;
    let mut limited = file.take(limit);
    let mut buf = Vec::new();
    limited.read_to_end(&mut buf).await.map_err(|err| {
        json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to read '{}': {err}", path.display()),
        )
    })?;
    Ok(buf)
}

fn build_dir_entries(
    dir: &FsPath,
    show_hidden: bool,
) -> Result<(Vec<FsPreviewDirEntry>, bool), (StatusCode, Json<Value>)> {
    let read_dir = std::fs::read_dir(dir).map_err(|err| {
        json_error(
            StatusCode::FORBIDDEN,
            format!("Cannot read directory '{}': {err}", dir.display()),
        )
    })?;

    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let is_dir = meta.is_dir();
        entries.push(FsPreviewDirEntry {
            name,
            path: entry.path(),
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            modified_at: modified_millis(&meta),
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    let truncated = entries.len() > MAX_PREVIEW_DIR_ENTRIES;
    entries.truncate(MAX_PREVIEW_DIR_ENTRIES);
    Ok((entries, truncated))
}

async fn preview_file(
    Query(q): Query<FsPreviewQuery>,
) -> Result<Json<FsPreviewResponse>, (StatusCode, Json<Value>)> {
    let target = resolve_fs_target(&q.path, q.base_dir.as_deref()).await?;
    let path = target.path;
    let meta = target.meta;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let parent_path = path.parent().map(FsPath::to_path_buf);
    let modified_at = modified_millis(&meta);

    if meta.is_dir() {
        let (entries, truncated) = build_dir_entries(&path, q.show_hidden)?;
        return Ok(Json(FsPreviewResponse {
            kind: FsPreviewKind::Directory,
            path,
            name,
            parent_path,
            mime_type: "inode/directory".to_string(),
            language: None,
            size: 0,
            modified_at,
            is_binary: false,
            truncated,
            truncated_bytes: None,
            line_count: None,
            text: None,
            entries: Some(entries),
        }));
    }

    let info = detect_file_type(&path);
    let size = meta.len();
    let mut response = FsPreviewResponse {
        kind: FsPreviewKind::Text,
        path: path.clone(),
        name,
        parent_path,
        mime_type: info.mime.to_string(),
        language: info.language.map(str::to_string),
        size,
        modified_at,
        is_binary: false,
        truncated: false,
        truncated_bytes: None,
        line_count: None,
        text: None,
        entries: None,
    };

    match info.hint {
        MediaHint::Svg => {
            response.kind = FsPreviewKind::Svg;
            let buf = read_file_prefix(&path, MAX_PREVIEW_TEXT_BYTES).await?;
            let truncated = size > MAX_PREVIEW_TEXT_BYTES;
            let text = String::from_utf8_lossy(&buf).into_owned();
            response.line_count = Some(if text.is_empty() {
                0
            } else {
                text.split('\n').count()
            });
            response.truncated = truncated;
            response.truncated_bytes = if truncated { Some(buf.len() as u64) } else { None };
            response.text = Some(text);
        }
        MediaHint::Image => {
            response.kind = FsPreviewKind::Image;
            response.is_binary = true;
        }
        MediaHint::Pdf => {
            response.kind = FsPreviewKind::Pdf;
            response.is_binary = true;
        }
        MediaHint::Audio => {
            response.kind = FsPreviewKind::Audio;
            response.is_binary = true;
        }
        MediaHint::Video => {
            response.kind = FsPreviewKind::Video;
            response.is_binary = true;
        }
        MediaHint::Binary => {
            response.kind = FsPreviewKind::Binary;
            response.is_binary = true;
        }
        MediaHint::Text | MediaHint::Markdown => {
            let mut buf = read_file_prefix(&path, MAX_PREVIEW_TEXT_BYTES).await?;
            if looks_binary(&buf) {
                response.kind = FsPreviewKind::Binary;
                response.is_binary = true;
                response.language = None;
                return Ok(Json(response));
            }
            trim_incomplete_utf8(&mut buf);
            let truncated = size > MAX_PREVIEW_TEXT_BYTES;
            let text = String::from_utf8_lossy(&buf).into_owned();
            response.kind = if info.hint == MediaHint::Markdown {
                FsPreviewKind::Markdown
            } else {
                FsPreviewKind::Text
            };
            response.line_count = Some(if text.is_empty() {
                0
            } else {
                text.split('\n').count()
            });
            response.truncated = truncated;
            response.truncated_bytes = if truncated { Some(buf.len() as u64) } else { None };
            response.text = Some(text);
        }
    }

    Ok(Json(response))
}

fn is_active_content_mime(mime: &str) -> bool {
    matches!(
        mime,
        "text/html"
            | "application/xhtml+xml"
            | "image/svg+xml"
            | "text/xml"
            | "application/xml"
            | "text/javascript"
            | "application/javascript"
    )
}

fn sanitize_download_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '"' | '\\' | '/' | '\r' | '\n' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "download".to_string()
    } else {
        trimmed.to_string()
    }
}

async fn raw_file(
    Query(q): Query<FsRawQuery>,
) -> Result<Response, (StatusCode, Json<Value>)> {
    let target = resolve_fs_target(&q.path, q.base_dir.as_deref()).await?;
    if target.meta.is_dir() {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "Cannot stream a directory as a raw file",
        ));
    }

    let info = detect_file_type(&target.path);
    let file = tokio::fs::File::open(&target.path).await.map_err(|err| {
        json_error(
            StatusCode::FORBIDDEN,
            format!("Cannot open '{}': {err}", target.path.display()),
        )
    })?;

    let body = Body::from_stream(ReaderStream::new(file));
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(info.mime));
    if let Ok(len) = HeaderValue::from_str(&target.meta.len().to_string()) {
        headers.insert(header::CONTENT_LENGTH, len);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));

    if q.download {
        let filename = target
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "download".to_string());
        let sanitized = sanitize_download_name(&filename);
        if let Ok(value) =
            HeaderValue::from_str(&format!("attachment; filename=\"{sanitized}\""))
        {
            headers.insert(header::CONTENT_DISPOSITION, value);
        }
    }

    if is_active_content_mime(info.mime) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(RAW_CONTENT_SECURITY_POLICY),
        );
    }

    Ok(response)
}

#[derive(Deserialize)]
struct CheckProjectQuery {
    cwd: PathBuf,
}

async fn check_project(Query(q): Query<CheckProjectQuery>) -> Json<ProjectCheckResponse> {
    let exists = q.cwd.exists();
    let is_dir = q.cwd.is_dir();

    if !q.cwd.is_absolute() {
        return Json(ProjectCheckResponse {
            cwd: q.cwd,
            exists,
            is_dir,
            has_hub_file: false,
            collaboration_enabled: false,
            allowed_sub_agents: None,
            max_depth: 1,
            max_fan_out: 3,
            max_idle_sub_sessions: DEFAULT_MAX_IDLE_SUB_SESSIONS,
            sub_agent_mode: "read-only".to_string(),
            agent_session_modes: HashMap::new(),
            agent_models: HashMap::new(),
            error: Some("Path must be absolute".to_string()),
        });
    }

    if !exists || !is_dir {
        return Json(ProjectCheckResponse {
            cwd: q.cwd,
            exists,
            is_dir,
            has_hub_file: false,
            collaboration_enabled: false,
            allowed_sub_agents: None,
            max_depth: 1,
            max_fan_out: 3,
            max_idle_sub_sessions: DEFAULT_MAX_IDLE_SUB_SESSIONS,
            sub_agent_mode: "read-only".to_string(),
            agent_session_modes: HashMap::new(),
            agent_models: HashMap::new(),
            error: Some("Directory does not exist".to_string()),
        });
    }

    let has_hub_file = project_hub_path(&q.cwd).is_file();
    match load_project_collaboration(&q.cwd) {
        Ok(cfg) => Json(ProjectCheckResponse {
            cwd: q.cwd,
            exists,
            is_dir,
            has_hub_file,
            collaboration_enabled: cfg.enabled,
            allowed_sub_agents: cfg.allowed_sub_agents,
            max_depth: cfg.max_depth,
            max_fan_out: cfg.max_fan_out,
            max_idle_sub_sessions: cfg.max_idle_sub_sessions,
            sub_agent_mode: cfg.sub_agent_mode,
            agent_session_modes: cfg.agent_session_modes,
            agent_models: cfg.agent_models,
            error: None,
        }),
        Err(err) => Json(ProjectCheckResponse {
            cwd: q.cwd,
            exists,
            is_dir,
            has_hub_file,
            collaboration_enabled: false,
            allowed_sub_agents: None,
            max_depth: 1,
            max_fan_out: 3,
            max_idle_sub_sessions: DEFAULT_MAX_IDLE_SUB_SESSIONS,
            sub_agent_mode: "read-only".to_string(),
            agent_session_modes: HashMap::new(),
            agent_models: HashMap::new(),
            error: Some(err.to_string()),
        }),
    }
}

async fn save_project_collab(
    Json(req): Json<SaveProjectCollaborationRequest>,
) -> Result<Json<ProjectCheckResponse>, (StatusCode, Json<Value>)> {
    match save_project_collaboration(&req.cwd, req.collaboration) {
        Ok(saved) => Ok(Json(ProjectCheckResponse {
            cwd: req.cwd,
            exists: true,
            is_dir: true,
            has_hub_file: true,
            collaboration_enabled: saved.enabled,
            allowed_sub_agents: saved.allowed_sub_agents,
            max_depth: saved.max_depth,
            max_fan_out: saved.max_fan_out,
            max_idle_sub_sessions: saved.max_idle_sub_sessions,
            sub_agent_mode: saved.sub_agent_mode,
            agent_session_modes: saved.agent_session_modes,
            agent_models: saved.agent_models,
            error: None,
        })),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("must be an absolute path")
                || msg.contains("does not exist")
                || msg.contains("Invalid subAgentMode")
                || msg.contains("defaultModel")
                || msg.contains("allowedModels")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn list_sessions(State(state): State<AppState>) -> Json<Value> {
    let sessions = state.manager.list_sessions().await;
    Json(serde_json::to_value(sessions).unwrap_or_else(|_| json!([])))
}

#[derive(Deserialize)]
struct AgentHistoryQuery {
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

async fn list_agent_history(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(q): Query<AgentHistoryQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let filter_cwd = q
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    match state
        .manager
        .list_historical_sessions(&agent_id, filter_cwd, q.cursor)
        .await
    {
        Ok(resp) => Ok(Json(serde_json::to_value(resp).unwrap_or(Value::Null))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("Unknown agent") {
                StatusCode::NOT_FOUND
            } else if msg.contains("must be an absolute path") || msg.contains("not found in PATH") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn delete_agent_history_session(
    State(state): State<AppState>,
    Path((agent_id, session_id)): Path<(String, String)>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state
        .manager
        .delete_historical_session(&agent_id, &session_id)
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("Unknown agent") {
                StatusCode::NOT_FOUND
            } else if msg.contains("currently open") {
                StatusCode::CONFLICT
            } else if msg.contains("cannot be empty") || msg.contains("does not advertise") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn load_historical_session(
    State(state): State<AppState>,
    Json(req): Json<LoadHistoricalSessionRequest>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    match state.manager.load_historical_session(req).await {
        Ok(snapshot) => Ok((
            StatusCode::CREATED,
            Json(serde_json::to_value(snapshot).unwrap_or(Value::Null)),
        )),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("Unknown agent")
                || msg.contains("must be an absolute path")
                || msg.contains("does not exist")
                || msg.contains("cannot be empty")
                || msg.contains("does not advertise")
                || msg.contains("does not support ACP historical")
                || msg.contains("defaultModel")
                || msg.contains("allowedModels")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn get_session_events(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state.manager.get_session_events(&tab_id).await {
        Ok(events) => Ok(Json(serde_json::to_value(events).unwrap_or_else(|_| json!([])))),
        Err(err) => Err(json_error(StatusCode::NOT_FOUND, err.to_string())),
    }
}

async fn create_session(
    State(state): State<AppState>,
    Json(req): Json<CreateSessionRequest>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    match state
        .manager
        .create_root_session(&req.agent_id, req.cwd, req.collaboration_override)
        .await
    {
        Ok(snapshot) => Ok((
            StatusCode::CREATED,
            Json(serde_json::to_value(snapshot).unwrap_or(Value::Null)),
        )),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("Unknown agent")
                || msg.contains("must be an absolute path")
                || msg.contains("does not exist")
                || msg.contains("Invalid subAgentMode")
                || msg.contains("defaultModel")
                || msg.contains("allowedModels")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

#[derive(Debug, Deserialize)]
struct TurnChangeDiffQuery {
    turn_id: String,
    path: String,
}

#[derive(Debug, Deserialize)]
struct GitDiffQuery {
    path: String,
    #[serde(default = "default_git_diff_scope")]
    scope: GitDiffScope,
}

fn default_git_diff_scope() -> GitDiffScope {
    GitDiffScope::Unstaged
}

#[derive(Debug, Deserialize)]
struct GitLogQuery {
    #[serde(default = "default_git_log_limit")]
    limit: usize,
}

fn default_git_log_limit() -> usize {
    30
}

#[derive(Debug, Deserialize)]
struct GitCommitDiffQuery {
    path: String,
}

fn map_session_err(err: anyhow::Error) -> (StatusCode, Json<Value>) {
    let msg = err.to_string();
    let status = if msg.contains("not found") || msg.contains("No change state") {
        StatusCode::NOT_FOUND
    } else if msg.contains("Invalid")
        || msg.contains("cannot be empty")
        || msg.contains("Path traversal")
        || msg.contains("must be relative")
        || msg.contains("not a Git repository")
    {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    json_error(status, msg)
}

async fn get_session_changes(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
) -> Result<Json<SessionTurnChangesSummary>, (StatusCode, Json<Value>)> {
    state
        .manager
        .get_session_turn_changes(&tab_id)
        .await
        .map(Json)
        .map_err(map_session_err)
}

async fn refresh_session_changes(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
) -> Result<Json<SessionTurnChangesSummary>, (StatusCode, Json<Value>)> {
    state
        .manager
        .refresh_session_turn_changes(&tab_id)
        .await
        .map(Json)
        .map_err(map_session_err)
}

async fn get_session_change_diff(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
    Query(q): Query<TurnChangeDiffQuery>,
) -> Result<Json<TurnFileDiffResponse>, (StatusCode, Json<Value>)> {
    state
        .manager
        .get_session_turn_file_diff(&tab_id, &q.turn_id, &q.path)
        .await
        .map(Json)
        .map_err(map_session_err)
}

async fn get_session_git_status(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
) -> Result<Json<GitStatusResponse>, (StatusCode, Json<Value>)> {
    state
        .manager
        .get_session_git_status(&tab_id)
        .await
        .map(Json)
        .map_err(map_session_err)
}

async fn get_session_git_diff(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
    Query(q): Query<GitDiffQuery>,
) -> Result<Json<GitDiffDetailResponse>, (StatusCode, Json<Value>)> {
    state
        .manager
        .get_session_git_file_diff(&tab_id, &q.path, q.scope)
        .await
        .map(Json)
        .map_err(map_session_err)
}

async fn get_session_git_log(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
    Query(q): Query<GitLogQuery>,
) -> Result<Json<GitLogResponse>, (StatusCode, Json<Value>)> {
    state
        .manager
        .get_session_git_log(&tab_id, q.limit)
        .await
        .map(Json)
        .map_err(map_session_err)
}

async fn get_session_git_commit_detail(
    State(state): State<AppState>,
    Path((tab_id, oid)): Path<(String, String)>,
) -> Result<Json<GitCommitDetailResponse>, (StatusCode, Json<Value>)> {
    state
        .manager
        .get_session_git_commit_detail(&tab_id, &oid)
        .await
        .map(Json)
        .map_err(map_session_err)
}

async fn get_session_git_commit_diff(
    State(state): State<AppState>,
    Path((tab_id, oid)): Path<(String, String)>,
    Query(q): Query<GitCommitDiffQuery>,
) -> Result<Json<GitDiffDetailResponse>, (StatusCode, Json<Value>)> {
    state
        .manager
        .get_session_git_commit_file_diff(&tab_id, &oid, &q.path)
        .await
        .map(Json)
        .map_err(map_session_err)
}

async fn send_prompt(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
    Json(req): Json<SendPromptRequest>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    if req.text.trim().is_empty() {
        return Err(json_error(StatusCode::BAD_REQUEST, "Prompt text cannot be empty"));
    }
    match state.manager.send_prompt(&tab_id, req.text).await {
        Ok(()) => Ok((StatusCode::ACCEPTED, Json(json!({ "ok": true })))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("not found") {
                StatusCode::NOT_FOUND
            } else if msg.contains("cannot accept a prompt") {
                StatusCode::CONFLICT
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn set_session_config(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
    Json(req): Json<SetConfigOptionRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let config_id = req.config_id.trim().to_string();
    if config_id.is_empty() {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "config_id cannot be empty",
        ));
    }
    match state
        .manager
        .set_config_option(&tab_id, config_id, req.value.into())
        .await
    {
        Ok(config_options) => Ok(Json(json!({ "config_options": config_options }))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("not found") {
                StatusCode::NOT_FOUND
            } else if msg.contains("Sub-agent model rejected")
                || msg.contains("not in the allowed models whitelist")
            {
                StatusCode::FORBIDDEN
            } else if msg.contains("is not active") {
                StatusCode::CONFLICT
            } else if msg.contains("Failed to set config option") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn set_session_mode(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
    Json(req): Json<SetSessionModePayload>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let mode_id = req.mode_id.trim().to_string();
    if mode_id.is_empty() {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "mode_id cannot be empty",
        ));
    }
    match state.manager.set_session_mode(&tab_id, mode_id).await {
        Ok(snapshot) => Ok(Json(serde_json::to_value(snapshot).unwrap_or(Value::Null))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("not found") {
                StatusCode::NOT_FOUND
            } else if msg.contains("is not active") {
                StatusCode::CONFLICT
            } else if msg.contains("does not support")
                || msg.contains("cannot be empty")
                || msg.contains("Failed to set session mode")
                || msg.contains("Failed to set config option")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn update_session_collab(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
    Json(req): Json<UpdateSessionCollaborationRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state
        .manager
        .update_session_collaboration(&tab_id, req.collaboration)
        .await
    {
        Ok(snapshot) => Ok(Json(serde_json::to_value(snapshot).unwrap_or(Value::Null))),
        Err(err) => {
            let msg = err.to_string();
            let status = if msg.contains("not found") {
                StatusCode::NOT_FOUND
            } else if msg.contains("Sub-agent sessions cannot") {
                StatusCode::FORBIDDEN
            } else if msg.contains("is not active") {
                StatusCode::CONFLICT
            } else if msg.contains("Cannot enable Sub-Agent collaboration")
                || msg.contains("Invalid subAgentMode")
                || msg.contains("defaultModel")
                || msg.contains("allowedModels")
            {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err(json_error(status, msg))
        }
    }
}

async fn cancel_session(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state.manager.cancel_session(&tab_id).await {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(err) => Err(json_error(StatusCode::NOT_FOUND, err.to_string())),
    }
}

async fn close_session(
    State(state): State<AppState>,
    Path(tab_id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state.manager.close_session(&tab_id).await {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(err) => Err(json_error(StatusCode::NOT_FOUND, err.to_string())),
    }
}

async fn list_pending_approvals(State(state): State<AppState>) -> Json<Value> {
    let snap = state.manager.list_pending_approvals(None).await;
    Json(serde_json::to_value(snap).unwrap_or_else(|_| json!({ "version": 0, "permissions": {}, "elicitations": {} })))
}

async fn resolve_permission(
    State(state): State<AppState>,
    Path(request_id): Path<String>,
    Json(decision): Json<PermissionDecisionRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state.manager.resolve_permission(&request_id, decision).await {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(err) => Err(json_error(StatusCode::NOT_FOUND, err.to_string())),
    }
}

async fn resolve_elicitation(
    State(state): State<AppState>,
    Path(request_id): Path<String>,
    Json(decision): Json<ElicitationDecisionRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match state
        .manager
        .resolve_elicitation(&request_id, decision)
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(err) => Err(json_error(StatusCode::NOT_FOUND, err.to_string())),
    }
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_connection(socket, state))
}

async fn handle_ws_connection(mut socket: WebSocket, state: AppState) {
    // Subscribe before taking the initial snapshot so any approval change that happens
    // concurrently is still delivered on the stream after the snapshot (subscribe-before-snapshot).
    let mut rx = BroadcastStream::new(state.manager.subscribe());

    let initial_approvals = state.manager.list_pending_approvals(Some("connected")).await;
    if let Ok(text) = serde_json::to_string(&WsEnvelope::new(
        WsEventType::ApprovalsSynced,
        "",
        None,
        serde_json::to_value(&initial_approvals).unwrap_or_default(),
    )) && socket.send(Message::Text(text.into())).await.is_err()
    {
        return;
    }

    let mut ping_interval = tokio::time::interval(Duration::from_secs(30));
    ping_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping_interval.tick().await;

    loop {
        tokio::select! {
            item = rx.next() => {
                match item {
                    Some(Ok(envelope)) => {
                        if let Ok(text) = serde_json::to_string(&envelope)
                            && socket.send(Message::Text(text.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Some(Err(_lagged)) => {
                        // Broadcast receiver lagged and dropped events (which may include
                        // permission_resolved / elicitation_resolved). Push an authoritative
                        // approvals snapshot so clients reconcile stale items immediately.
                        let synced = state.manager.list_pending_approvals(Some("lagged")).await;
                        if let Ok(text) = serde_json::to_string(&WsEnvelope::new(
                            WsEventType::ApprovalsSynced,
                            "",
                            None,
                            serde_json::to_value(&synced).unwrap_or_default(),
                        )) && socket.send(Message::Text(text.into())).await.is_err()
                        {
                            break;
                        }
                        continue;
                    }
                    None => break,
                }
            }
            _ = ping_interval.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Ping(data))) => {
                        if socket.send(Message::Pong(data)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }
}

fn extract_hub_token(headers: &HeaderMap) -> Result<&str, (StatusCode, Json<Value>)> {
    headers
        .get("X-Hub-Token")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| json_error(StatusCode::UNAUTHORIZED, "Missing X-Hub-Token header"))
}

fn ndjson_stream_response(
    rx: tokio::sync::mpsc::UnboundedReceiver<InternalDelegateStreamItem>,
) -> Result<Response, (StatusCode, Json<Value>)> {
    let stream = UnboundedReceiverStream::new(rx).map(|item: InternalDelegateStreamItem| {
        let mut line = serde_json::to_string(&item).unwrap_or_else(|_| {
            r#"{"type":"error","message":"serialization failed"}"#.to_string()
        });
        line.push('\n');
        Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(line))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "application/x-ndjson")
        .header("Cache-Control", "no-cache")
        .body(Body::from_stream(stream))
        .map_err(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

fn map_internal_err<T>(res: Result<T, (u16, String)>) -> Result<T, (StatusCode, Json<Value>)> {
    res.map_err(|(code, msg)| {
        json_error(
            StatusCode::from_u16(code).unwrap_or(StatusCode::FORBIDDEN),
            msg,
        )
    })
}

#[derive(Debug, Deserialize, Default)]
struct InternalAgentsQuery {
    #[serde(default)]
    include_quota: bool,
    #[serde(default)]
    refresh_quota: bool,
}

async fn internal_mcp_agents(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<InternalAgentsQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    let agents = map_internal_err(
        state
            .manager
            .internal_list_agents(token, params.include_quota, params.refresh_quota)
            .await,
    )?;
    Ok(Json(serde_json::to_value(agents).unwrap_or_else(|_| json!([]))))
}

async fn internal_mcp_delegate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<InternalDelegateRequest>,
) -> Result<Response, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    let rx = map_internal_err(state.manager.internal_delegate_task(token, req).await)?;
    ndjson_stream_response(rx)
}

async fn internal_mcp_cancel_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<InternalCancelDelegateRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    map_internal_err(
        state
            .manager
            .internal_cancel_delegate_request(token, &req.client_request_id)
            .await,
    )?;
    Ok(Json(json!({ "ok": true })))
}

async fn internal_mcp_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<InternalDelegateRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    let summary = map_internal_err(state.manager.internal_start_sub_agent(token, req).await)?;
    Ok(Json(serde_json::to_value(summary).unwrap_or(Value::Null)))
}

async fn internal_mcp_wait(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<InternalWaitSubAgentsRequest>,
) -> Result<Response, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    let rx = map_internal_err(state.manager.internal_wait_sub_agents(token, req).await)?;
    ndjson_stream_response(rx)
}

async fn internal_mcp_list_sub_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    let list = map_internal_err(state.manager.internal_list_sub_sessions(token).await)?;
    Ok(Json(serde_json::to_value(list).unwrap_or_else(|_| json!([]))))
}

async fn internal_mcp_get_sub_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sub_session_id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    let summary = map_internal_err(
        state
            .manager
            .internal_get_sub_agent(token, &sub_session_id)
            .await,
    )?;
    Ok(Json(serde_json::to_value(summary).unwrap_or(Value::Null)))
}

async fn internal_mcp_cancel_sub_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sub_session_id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    let summary = map_internal_err(
        state
            .manager
            .internal_cancel_sub_agent(token, &sub_session_id)
            .await,
    )?;
    Ok(Json(serde_json::to_value(summary).unwrap_or(Value::Null)))
}

async fn internal_mcp_close_sub_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sub_session_id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let token = extract_hub_token(&headers)?;
    let summary = map_internal_err(
        state
            .manager
            .internal_close_sub_agent(token, &sub_session_id)
            .await,
    )?;
    Ok(Json(serde_json::to_value(summary).unwrap_or(Value::Null)))
}
