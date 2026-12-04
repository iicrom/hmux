use crate::config::{
    HubConfig, load_or_create_global_config, runtime_dir_for_config, server_log_path,
    server_state_path,
};
use crate::net::{
    format_http_base_url, format_ws_url, local_connect_addr, normalize_server_urls,
};
use crate::protocol::{
    AgentQuotaSnapshot, AgentQuotasListResponse, QuotaBucket, QuotaDisplayMode, QuotaStatus,
    ServerInfoResponse, ServerRuntimeInfo, SessionSnapshot, TabStatus, now_millis,
};
use crate::quota::QuotaManager;
use anyhow::{Context, Result, bail};
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

pub fn build_http_client(timeout: Duration, auth_token: Option<&str>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder().no_proxy().timeout(timeout);
    if let Some(token) = auth_token.map(str::trim).filter(|t| !t.is_empty()) {
        let mut headers = reqwest::header::HeaderMap::new();
        let val = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
            .context("Invalid auth token header characters")?;
        headers.insert(reqwest::header::AUTHORIZATION, val);
        builder = builder.default_headers(headers);
    }
    builder.build().context("Failed to build HTTP client")
}

pub fn build_loopback_http_client(timeout: Duration) -> Result<reqwest::Client> {
    build_http_client(timeout, None)
}

pub fn is_pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        if let Some(p) = rustix::process::Pid::from_raw(pid.cast_signed()) {
            return rustix::process::test_kill_process(p).is_ok();
        }
        false
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

pub fn write_server_runtime_info(path: &Path, info: &ServerRuntimeInfo) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("Failed to create runtime directory {}", parent.display())
        })?;
    }
    let json = serde_json::to_string_pretty(info)?;
    let tmp_path = path.with_extension("json.tmp");
    std::fs::write(&tmp_path, json.as_bytes())
        .with_context(|| format!("Failed to write temp server state {}", tmp_path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp_path, path)
        .with_context(|| format!("Failed to persist server state {}", path.display()))?;
    Ok(())
}

pub fn read_server_runtime_info(path: &Path) -> Option<ServerRuntimeInfo> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<ServerRuntimeInfo>(&raw).ok()
}

pub fn remove_server_runtime_info_if_matches(path: &Path, pid: u32) {
    if let Some(existing) = read_server_runtime_info(path)
        && existing.pid != pid
    {
        return;
    }
    let _ = std::fs::remove_file(path);
}

pub enum ProbeOutcome {
    Ok(ServerInfoResponse),
    Unauthorized,
    Unreachable,
}

pub async fn probe_server_with_auth(
    client: &reqwest::Client,
    http_base_url: &str,
    auth_token: Option<&str>,
) -> ProbeOutcome {
    let url = format!("{}/api/server/info", http_base_url.trim_end_matches('/'));
    let mut req = client.get(url);
    if let Some(token) = auth_token.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let Ok(resp) = req.send().await else {
        return ProbeOutcome::Unreachable;
    };
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return ProbeOutcome::Unauthorized;
    }
    if !resp.status().is_success() {
        return ProbeOutcome::Unreachable;
    }
    let Ok(info) = resp.json::<ServerInfoResponse>().await else {
        return ProbeOutcome::Unreachable;
    };
    if info.service != "hmux" {
        return ProbeOutcome::Unreachable;
    }
    ProbeOutcome::Ok(info)
}

pub async fn probe_server(
    client: &reqwest::Client,
    http_base_url: &str,
) -> Option<ServerInfoResponse> {
    match probe_server_with_auth(client, http_base_url, None).await {
        ProbeOutcome::Ok(info) => Some(info),
        _ => None,
    }
}

pub async fn connect_remote_server(
    raw_server_url: &str,
    auth_token: Option<&str>,
) -> Result<(ServerRuntimeInfo, ServerInfoResponse)> {
    let (http_base_url, ws_url) = normalize_server_urls(raw_server_url)?;
    let normalized_token = auth_token
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    let client = build_http_client(Duration::from_secs(5), normalized_token.as_deref())?;

    match probe_server_with_auth(&client, &http_base_url, None).await {
        ProbeOutcome::Ok(info) => {
            let runtime = ServerRuntimeInfo {
                pid: info.pid,
                bind_addr: info.bind_addr.clone(),
                http_base_url,
                ws_url,
                lan_urls: info.lan_urls.clone(),
                auth_required: info.auth_required,
                auth_token: normalized_token,
                control_token: String::new(),
                config_path: PathBuf::new(),
                started_at: info.started_at,
                version: info.version.clone(),
            };
            Ok((runtime, info))
        }
        ProbeOutcome::Unauthorized => {
            if normalized_token.is_some() {
                bail!(
                    "Authentication rejected by hmux-server at {http_base_url}. Check --token / HMUX_AUTH_TOKEN."
                );
            }
            bail!(
                "Remote hmux-server at {http_base_url} requires authentication. Pass --token <TOKEN> or set HMUX_AUTH_TOKEN."
            );
        }
        ProbeOutcome::Unreachable => {
            bail!(
                "Could not connect to hmux-server at {http_base_url}. Verify the server is running and reachable on the network."
            );
        }
    }
}

pub async fn discover_running_server(
    config_path: &Path,
    bind_override: Option<&str>,
) -> Result<Option<(ServerRuntimeInfo, ServerInfoResponse)>> {
    discover_running_server_with_options(config_path, bind_override, false, None).await
}

pub async fn discover_running_server_with_options(
    config_path: &Path,
    bind_override: Option<&str>,
    lan: bool,
    token_override: Option<&str>,
) -> Result<Option<(ServerRuntimeInfo, ServerInfoResponse)>> {
    let client = build_http_client(Duration::from_millis(500), None)?;
    let state_path = server_state_path(config_path);

    let cfg = if config_path.exists() {
        load_or_create_global_config(config_path)?
    } else {
        HubConfig::default()
    };
    let configured_token = cfg.resolve_auth_token(token_override);

    if let Some(mut runtime) = read_server_runtime_info(&state_path) {
        let probe_token = runtime
            .auth_token
            .as_deref()
            .or(configured_token.as_deref());
        if let ProbeOutcome::Ok(info) =
            probe_server_with_auth(&client, &runtime.http_base_url, probe_token).await
            && (info.pid == runtime.pid || is_pid_alive(info.pid))
        {
            if runtime.auth_token.is_none() {
                runtime.auth_token = probe_token.map(str::to_string);
            }
            runtime.lan_urls = info.lan_urls.clone();
            runtime.auth_required = info.auth_required;
            return Ok(Some((runtime, info)));
        }
        if !is_pid_alive(runtime.pid) {
            remove_server_runtime_info_if_matches(&state_path, runtime.pid);
        }
    }

    let requested_addr = cfg.resolve_bind_addr(bind_override, lan)?;
    let connect_addr = local_connect_addr(requested_addr);
    let http_base_url = format_http_base_url(connect_addr);
    if let ProbeOutcome::Ok(info) =
        probe_server_with_auth(&client, &http_base_url, configured_token.as_deref()).await
    {
        let runtime = ServerRuntimeInfo {
            pid: info.pid,
            bind_addr: info.bind_addr.clone(),
            http_base_url: http_base_url.clone(),
            ws_url: format_ws_url(connect_addr),
            lan_urls: info.lan_urls.clone(),
            auth_required: info.auth_required,
            auth_token: configured_token,
            control_token: String::new(),
            config_path: config_path.to_path_buf(),
            started_at: info.started_at,
            version: info.version.clone(),
        };
        return Ok(Some((runtime, info)));
    }

    Ok(None)
}

fn tail_file(path: &Path, max_lines: usize) -> String {
    let Ok(content) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

pub async fn ensure_server_running(
    config_path: &Path,
    bind_override: Option<&str>,
    web_dir: Option<&Path>,
) -> Result<ServerRuntimeInfo> {
    ensure_server_running_with_options(config_path, bind_override, false, None, web_dir).await
}

pub async fn ensure_server_running_with_options(
    config_path: &Path,
    bind_override: Option<&str>,
    lan: bool,
    token_override: Option<&str>,
    web_dir: Option<&Path>,
) -> Result<ServerRuntimeInfo> {
    let cfg = load_or_create_global_config(config_path)?;
    let requested_addr = cfg.resolve_bind_addr(bind_override, lan)?;
    let explicit_network_request = lan || bind_override.is_some();

    if let Some((runtime, info)) =
        discover_running_server_with_options(config_path, bind_override, lan, token_override)
            .await?
    {
        if explicit_network_request
            && requested_addr.port() != 0
            && info.bind_addr != requested_addr.to_string()
        {
            bail!(
                "hmux-server is already running on {} (pid={}), which does not match requested listen address {}. Run `hmux kill-server` first and restart.",
                info.bind_addr,
                info.pid,
                requested_addr
            );
        }
        return Ok(runtime);
    }

    let runtime_dir = runtime_dir_for_config(config_path);
    std::fs::create_dir_all(&runtime_dir)
        .with_context(|| format!("Failed to create {}", runtime_dir.display()))?;

    let log_path = server_log_path(config_path);
    let log_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("Failed to open server log {}", log_path.display()))?;
    let log_err = log_file
        .try_clone()
        .context("Failed to clone server log handle")?;

    let exe = std::env::current_exe().context("Failed to locate current hmux executable")?;
    let mut cmd = Command::new(exe);
    cmd.arg("serve")
        .arg("--daemon")
        .arg("--config")
        .arg(config_path);
    if let Some(bind) = bind_override {
        cmd.arg("--bind").arg(bind);
    }
    if lan {
        cmd.arg("--lan");
    }
    if let Some(dir) = web_dir {
        cmd.arg("--web-dir").arg(dir);
    }
    // Pass token override via environment variable rather than CLI args so it is not exposed in `ps`.
    if let Some(token) = token_override {
        cmd.env("HMUX_AUTH_TOKEN", token);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err));

    #[cfg(unix)]
    unsafe {
        cmd.pre_exec(|| {
            rustix::process::setsid().map_err(std::io::Error::from)?;
            Ok(())
        });
    }

    let mut child = cmd
        .spawn()
        .context("Failed to launch background hmux-server daemon")?;

    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            let tail = tail_file(&log_path, 20);
            if tail.is_empty() {
                bail!("hmux-server exited prematurely with status {status}");
            }
            bail!("hmux-server exited prematurely with status {status}:\n{tail}");
        }

        if let Some((runtime, _)) =
            discover_running_server_with_options(config_path, bind_override, lan, token_override)
                .await?
        {
            return Ok(runtime);
        }

        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let tail = tail_file(&log_path, 20);
    if tail.is_empty() {
        bail!("Timed out waiting for background hmux-server to become ready");
    }
    bail!("Timed out waiting for background hmux-server to become ready:\n{tail}")
}

pub async fn kill_running_server(
    config_path: &Path,
    bind_override: Option<&str>,
) -> Result<bool> {
    let state_path = server_state_path(config_path);
    let client = build_loopback_http_client(Duration::from_secs(2))?;

    let discovered = discover_running_server(config_path, bind_override).await?;
    let file_runtime = read_server_runtime_info(&state_path);

    let (runtime_opt, info_opt) = match discovered {
        Some((rt, info)) => (Some(rt), Some(info)),
        None => (file_runtime, None),
    };

    let Some(runtime) = runtime_opt else {
        return Ok(false);
    };

    let target_pid = info_opt.as_ref().map(|i| i.pid).unwrap_or(runtime.pid);
    if info_opt.is_none() && !is_pid_alive(target_pid) {
        remove_server_runtime_info_if_matches(&state_path, target_pid);
        return Ok(false);
    }

    let mut shutdown_requested = false;
    if !runtime.control_token.is_empty() {
        let url = format!(
            "{}/api/server/shutdown",
            runtime.http_base_url.trim_end_matches('/')
        );
        if let Ok(resp) = client
            .post(url)
            .header("X-Hmux-Control-Token", &runtime.control_token)
            .send()
            .await
            && resp.status().is_success()
        {
            shutdown_requested = true;
        }
    }

    if shutdown_requested {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if !is_pid_alive(target_pid)
                && matches!(
                    probe_server_with_auth(
                        &client,
                        &runtime.http_base_url,
                        runtime.auth_token.as_deref()
                    )
                    .await,
                    ProbeOutcome::Unreachable
                )
            {
                remove_server_runtime_info_if_matches(&state_path, target_pid);
                return Ok(true);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    #[cfg(unix)]
    if is_pid_alive(target_pid)
        && let Some(pid) = rustix::process::Pid::from_raw(target_pid.cast_signed())
    {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        let term_deadline = Instant::now() + Duration::from_millis(1000);
        while Instant::now() < term_deadline {
            if !is_pid_alive(target_pid) {
                remove_server_runtime_info_if_matches(&state_path, target_pid);
                return Ok(true);
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        if is_pid_alive(target_pid) {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }

    remove_server_runtime_info_if_matches(&state_path, target_pid);
    Ok(true)
}

pub async fn fetch_server_sessions(
    http_base_url: &str,
    auth_token: Option<&str>,
) -> Result<Vec<SessionSnapshot>> {
    let client = build_http_client(Duration::from_secs(3), auth_token)?;
    let url = format!("{}/api/sessions", http_base_url.trim_end_matches('/'));
    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        bail!("GET /api/sessions failed with status {}", resp.status());
    }
    let sessions = resp.json::<Vec<SessionSnapshot>>().await?;
    Ok(sessions)
}

fn format_status(status: TabStatus) -> &'static str {
    match status {
        TabStatus::Starting => "starting",
        TabStatus::Idle => "idle",
        TabStatus::Running => "running",
        TabStatus::WaitingPermission => "waiting_permission",
        TabStatus::WaitingElicitation => "waiting_elicitation",
        TabStatus::Error => "error",
        TabStatus::Closed => "closed",
    }
}

pub async fn print_server_status_and_sessions(
    config_path: &Path,
    bind_override: Option<&str>,
    server_url: Option<&str>,
    token_override: Option<&str>,
) -> Result<()> {
    let (runtime, info) = if let Some(remote_url) = server_url {
        connect_remote_server(remote_url, token_override).await?
    } else {
        let Some(found) =
            discover_running_server_with_options(config_path, bind_override, false, token_override)
                .await?
        else {
            println!("hmux-server: not running (config: {})", config_path.display());
            return Ok(());
        };
        found
    };

    let sessions =
        fetch_server_sessions(&runtime.http_base_url, runtime.auth_token.as_deref()).await?;
    let auth_tag = if info.auth_required {
        " · auth=token"
    } else {
        ""
    };
    println!(
        "hmux-server running · pid={} · bind={} · url={}{} · sessions={} ({} root)",
        info.pid,
        info.bind_addr,
        runtime.http_base_url,
        auth_tag,
        info.active_sessions,
        info.root_sessions
    );
    if !info.lan_urls.is_empty() {
        println!("  LAN URLs: {}", info.lan_urls.join(" , "));
    }

    if sessions.is_empty() {
        println!("  (no active ACP sessions)");
        return Ok(());
    }

    let mut roots: Vec<&SessionSnapshot> = sessions
        .iter()
        .filter(|s| s.parent_tab_id.is_none())
        .collect();
    roots.sort_by(|a, b| a.tab_id.cmp(&b.tab_id));

    for root in roots {
        let short_id = &root.tab_id[..root.tab_id.len().min(8)];
        let title_part = root
            .title
            .as_deref()
            .map(|t| format!(" · \"{t}\""))
            .unwrap_or_default();
        println!(
            "  • [{}] {} ({}) [{}]{}  {}",
            short_id,
            root.agent_name,
            root.agent_id,
            format_status(root.status),
            title_part,
            root.cwd.display()
        );
        let children: Vec<&SessionSnapshot> = sessions
            .iter()
            .filter(|s| s.parent_tab_id.as_deref() == Some(root.tab_id.as_str()))
            .collect();
        for (idx, child) in children.iter().enumerate() {
            let connector = if idx + 1 == children.len() {
                "└─"
            } else {
                "├─"
            };
            let cshort = &child.tab_id[..child.tab_id.len().min(8)];
            let mode = match (
                child.sub_agent_mode.as_deref(),
                child.applied_session_mode.as_deref(),
            ) {
                (Some(logical), Some(acp_m)) => format!(" ({logical} · acp:{acp_m})"),
                (Some(logical), None) => format!(" ({logical})"),
                (None, Some(acp_m)) => format!(" (acp:{acp_m})"),
                (None, None) => String::new(),
            };
            println!(
                "      {} [{}] {} [{}]{}",
                connector,
                cshort,
                child.agent_name,
                format_status(child.status),
                mode
            );
        }
    }

    Ok(())
}

fn format_quota_status_badge(status: QuotaStatus) -> &'static str {
    match status {
        QuotaStatus::Ok => "● ok",
        QuotaStatus::Warning => "▲ warning",
        QuotaStatus::Exhausted => "✕ exhausted",
        QuotaStatus::Unconfigured => "○ unconfigured",
        QuotaStatus::AuthRequired => "🔑 auth_required",
        QuotaStatus::Error => "! error",
    }
}

fn format_reset_countdown(resets_at_ms: Option<u64>, resets_at: Option<&str>) -> Option<String> {
    if let Some(target) = resets_at_ms {
        let now = now_millis();
        if target <= now {
            return Some("resets soon".to_string());
        }
        let secs = (target - now) / 1000;
        let days = secs / 86_400;
        let hours = (secs % 86_400) / 3600;
        let mins = (secs % 3600) / 60;
        return Some(if days > 0 {
            format!("resets in {days}d {hours}h")
        } else if hours > 0 {
            format!("resets in {hours}h {mins}m")
        } else if mins > 0 {
            format!("resets in {mins}m")
        } else {
            format!("resets in {secs}s")
        });
    }
    resets_at.map(|s| format!("resets {s}"))
}

fn render_ascii_bar(percent: f64, width: usize) -> String {
    let clamped = percent.clamp(0.0, 100.0);
    let filled = ((clamped / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    format!(
        "[{}{}]",
        "█".repeat(filled),
        "░".repeat(width.saturating_sub(filled))
    )
}

fn format_bucket_line(b: &QuotaBucket) -> String {
    let mut parts = Vec::new();
    let is_used = b.display_mode == QuotaDisplayMode::Used;
    let bar_part = if is_used {
        b.used_percent
            .map(|up| format!("{} {:>5.1}% used", render_ascii_bar(up, 12), up))
    } else {
        b.remaining_percent
            .map(|rp| format!("{} {:>5.1}% left", render_ascii_bar(rp, 12), rp))
    };
    if let Some(bp) = bar_part {
        parts.push(bp);
    }
    let unit_lower = b.unit.to_ascii_lowercase();
    if unit_lower != "percent" {
        let amount = if is_used { b.used } else { b.remaining };
        match (amount, b.limit) {
            (Some(val), Some(lim)) if unit_lower == "usd" || unit_lower == "$" => {
                parts.push(format!("(${val:.2} / ${lim:.2})"));
            }
            (Some(val), Some(lim)) => {
                parts.push(format!("({val:.0} / {lim:.0} {})", b.unit));
            }
            (Some(val), None) if unit_lower == "usd" || unit_lower == "$" => {
                parts.push(format!("(${val:.2})"));
            }
            (Some(val), None) => {
                parts.push(format!("({val:.0} {})", b.unit));
            }
            _ => {}
        }
    }
    if !b.models.is_empty() {
        parts.push(format!("[{}]", b.models.join(", ")));
    }
    if let Some(cd) = format_reset_countdown(b.resets_at_ms, b.resets_at.as_deref()) {
        parts.push(cd);
    }
    let label = if let Some(ref w) = b.window {
        if b.label.contains(w) {
            b.label.clone()
        } else {
            format!("{} ({w})", b.label)
        }
    } else {
        b.label.clone()
    };
    format!("    - {:<18} {}", label, parts.join(" · "))
}

fn print_quota_snapshot_pretty(s: &AgentQuotaSnapshot) {
    let mut header_tags = Vec::new();
    if let Some(ref plan) = s.plan {
        header_tags.push(plan.clone());
    }
    if let Some(ref acc) = s.account {
        header_tags.push(acc.clone());
    }
    if s.stale {
        header_tags.push("stale".to_string());
    } else if s.cached {
        header_tags.push("cached".to_string());
    }
    let meta = if header_tags.is_empty() {
        String::new()
    } else {
        format!(" · {}", header_tags.join(" · "))
    };
    println!(
        "  • {} ({}) [{}]{}",
        s.agent_name,
        s.agent_id,
        format_quota_status_badge(s.status),
        meta
    );
    if s.buckets.is_empty() {
        if let Some(ref summary) = s.summary {
            println!("    {summary}");
        }
    } else {
        for b in &s.buckets {
            println!("{}", format_bucket_line(b));
        }
    }
    if let Some(ref err) = s.error {
        println!("    ⚠ {err}");
    } else if let Some(ref msg) = s.message
        && s.buckets.is_empty()
    {
        println!("    {msg}");
    }
}

pub async fn print_agent_quotas(
    config_path: &Path,
    bind_override: Option<&str>,
    server_url: Option<&str>,
    token_override: Option<&str>,
    agent_id: Option<&str>,
    refresh: bool,
    json_output: bool,
) -> Result<()> {
    let server_opt = if let Some(remote_url) = server_url {
        Some(connect_remote_server(remote_url, token_override).await?)
    } else {
        discover_running_server_with_options(config_path, bind_override, false, token_override)
            .await?
    };

    if let Some(target_id) = agent_id {
        let snapshot: AgentQuotaSnapshot = if let Some((runtime, _info)) = server_opt {
            let client =
                build_http_client(Duration::from_secs(70), runtime.auth_token.as_deref())?;
            let url = format!(
                "{}/api/agents/{}/quota?refresh={}",
                runtime.http_base_url,
                target_id,
                if refresh { "true" } else { "false" }
            );
            let resp = client
                .get(&url)
                .send()
                .await
                .with_context(|| format!("Failed to query quota from {url}"))?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                bail!("Server returned {status}: {body}");
            }
            resp.json().await.context("Failed to decode quota JSON")?
        } else {
            let cfg = load_or_create_global_config(config_path)?;
            let agent = cfg
                .find_agent(target_id)
                .cloned()
                .with_context(|| format!("Unknown agent '{target_id}'"))?;
            let qm = QuotaManager::new();
            qm.query_agent(&agent, true).await.0
        };

        if json_output {
            println!("{}", serde_json::to_string_pretty(&snapshot)?);
        } else {
            print_quota_snapshot_pretty(&snapshot);
        }
        return Ok(());
    }

    let (resp, via_server): (AgentQuotasListResponse, bool) = if let Some((runtime, _info)) = server_opt {
        let client = build_http_client(Duration::from_secs(70), runtime.auth_token.as_deref())?;
        let url = format!(
            "{}/api/agents/quotas?refresh={}",
            runtime.http_base_url,
            if refresh { "true" } else { "false" }
        );
        let http_resp = client
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed to query quotas from {url}"))?;
        if !http_resp.status().is_success() {
            let status = http_resp.status();
            let body = http_resp.text().await.unwrap_or_default();
            bail!("Server returned {status}: {body}");
        }
        (
            http_resp.json().await.context("Failed to decode quotas JSON")?,
            true,
        )
    } else {
        let cfg = load_or_create_global_config(config_path)?;
        let qm = QuotaManager::new();
        let items = qm
            .query_agents(&cfg.agents, true)
            .await
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        (
            AgentQuotasListResponse {
                items,
                checked_at: now_millis(),
            },
            false,
        )
    };

    if json_output {
        println!("{}", serde_json::to_string_pretty(&resp)?);
        return Ok(());
    }

    let mode_note = if via_server {
        "via hmux-server"
    } else {
        "local standalone (hmux-server not running)"
    };
    println!("Agent Quotas ({mode_note}) · {} agents", resp.items.len());
    if resp.items.is_empty() {
        println!("  (no agents configured in {})", config_path.display());
        return Ok(());
    }
    for item in &resp.items {
        print_quota_snapshot_pretty(item);
    }
    Ok(())
}
