use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use hmux::config::{
    CollaborationConfig, default_global_config_path, load_or_create_global_config,
    server_state_path,
};
use hmux::daemon::{
    connect_remote_server, ensure_server_running_with_options, kill_running_server,
    print_agent_quotas, print_server_status_and_sessions, remove_server_runtime_info_if_matches,
    write_server_runtime_info,
};
use hmux::net::{detect_lan_urls, format_http_base_url, format_ws_url, local_connect_addr};
use hmux::protocol::{ServerRuntimeInfo, now_millis};
use hmux::server::{ServerControl, build_router_with_control};
use hmux::{manager, mcp_relay, tui};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Notify;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(name = "hmux", version, about = "Hmux Local ACP Multiplexer & TUI")]
struct Cli {
    /// Immediately start a session with this agent ID on TUI launch
    #[arg(short = 'a', long = "agent")]
    agent: Option<String>,
    /// Initial working directory for TUI or `-a` quick session (defaults to $PWD)
    #[arg(short = 'C', long = "cwd")]
    cwd: Option<PathBuf>,
    /// Enable sub-agent collaboration for the `-a` quick-launched session without modifying `.agents/hub.json`
    #[arg(long, global = true)]
    collab: bool,
    /// Override sub-agent mode (`read-only` or `read-write`) when launching with `--collab`
    #[arg(long, global = true)]
    sub_agent_mode: Option<String>,
    /// Override listen address (e.g. 127.0.0.1:4321, 0.0.0.0:4321, or 192.168.1.10:4321)
    #[arg(long, global = true)]
    bind: Option<String>,
    /// Listen on all network interfaces (0.0.0.0) for LAN access, preserving configured port
    #[arg(long, global = true)]
    lan: bool,
    /// Connect TUI / ls / quota to a remote hmux-server URL (e.g. http://192.168.1.42:4321; env: HMUX_SERVER)
    #[arg(long, global = true)]
    server: Option<String>,
    /// Optional access token for server auth or authenticating to a remote server (env: HMUX_AUTH_TOKEN)
    #[arg(long, global = true)]
    token: Option<String>,
    /// Path to global agents.json config (defaults to ~/.hmux/agents.json)
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Optional override directory for built web frontend static assets
    #[arg(long, global = true)]
    web_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Launch the interactive TUI (starts background hmux-server if needed)
    Tui {
        /// Immediately start a session with this agent ID
        #[arg(short = 'a', long = "agent")]
        agent: Option<String>,
        /// Initial working directory (defaults to $PWD)
        #[arg(short = 'C', long = "cwd")]
        cwd: Option<PathBuf>,
        /// Enable sub-agent collaboration for the `-a` quick-launched session without writing `.agents/hub.json`
        #[arg(long)]
        collab: bool,
        /// Override sub-agent mode (`read-only` or `read-write`) when launching with `--collab`
        #[arg(long)]
        sub_agent_mode: Option<String>,
    },
    /// Start the background hmux-server daemon if not already running
    StartServer,
    /// Stop the running hmux-server daemon and clean up all active ACP sessions
    KillServer,
    /// Show hmux-server status and active ACP session tree
    #[command(visible_alias = "status")]
    Ls,
    /// Query external account quota for configured agents
    Quota {
        /// Optional agent ID to query (omit to query all configured agents)
        agent_id: Option<String>,
        /// Bypass server TTL cache and force a fresh query
        #[arg(short = 'r', long)]
        refresh: bool,
        /// Output raw JSON
        #[arg(long)]
        json: bool,
    },
    /// Run hmux-server in the foreground (hosting REST, WebSocket, and static Web UI)
    Serve {
        /// Internal flag used when spawning detached background daemon
        #[arg(long, hide = true)]
        daemon: bool,
    },
    /// Internal stdio MCP relay subcommand injected into collaboration-enabled sessions
    #[command(hide = true)]
    McpRelay,
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // Direct logs to stderr so mcp-relay stdout remains pure JSON-RPC
    // and --daemon writes cleanly into hmux-server.log.
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
}

fn build_cli_collaboration(
    collab: bool,
    mode: Option<String>,
) -> Result<Option<CollaborationConfig>> {
    if !collab && mode.is_none() {
        return Ok(None);
    }
    let mut cfg = CollaborationConfig {
        enabled: true,
        ..Default::default()
    };
    if let Some(m) = mode {
        cfg.sub_agent_mode = m;
    }
    cfg.sanitize_and_clamp()?;
    Ok(Some(cfg))
}

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config_path = match cli.config.clone() {
        Some(p) => p,
        None => default_global_config_path()?,
    };
    let server_url = cli.server.clone().or_else(|| env_non_empty("HMUX_SERVER"));
    let auth_token = cli
        .token
        .clone()
        .or_else(|| env_non_empty("HMUX_AUTH_TOKEN"));

    match cli.command {
        None => {
            let initial_collaboration =
                build_cli_collaboration(cli.collab, cli.sub_agent_mode)?;
            let runtime = if let Some(remote_url) = server_url.as_deref() {
                connect_remote_server(remote_url, auth_token.as_deref())
                    .await?
                    .0
            } else {
                ensure_server_running_with_options(
                    &config_path,
                    cli.bind.as_deref(),
                    cli.lan,
                    auth_token.as_deref(),
                    cli.web_dir.as_deref(),
                )
                .await?
            };
            tui::run_tui(tui::TuiLaunchOptions {
                runtime,
                config_path,
                initial_agent: cli.agent,
                initial_cwd: cli.cwd,
                initial_collaboration,
            })
            .await
        }
        Some(Commands::Tui {
            agent,
            cwd,
            collab,
            sub_agent_mode,
        }) => {
            let initial_collaboration = build_cli_collaboration(
                collab || cli.collab,
                sub_agent_mode.or(cli.sub_agent_mode),
            )?;
            let runtime = if let Some(remote_url) = server_url.as_deref() {
                connect_remote_server(remote_url, auth_token.as_deref())
                    .await?
                    .0
            } else {
                ensure_server_running_with_options(
                    &config_path,
                    cli.bind.as_deref(),
                    cli.lan,
                    auth_token.as_deref(),
                    cli.web_dir.as_deref(),
                )
                .await?
            };
            tui::run_tui(tui::TuiLaunchOptions {
                runtime,
                config_path,
                initial_agent: agent.or(cli.agent),
                initial_cwd: cwd.or(cli.cwd),
                initial_collaboration,
            })
            .await
        }
        Some(Commands::StartServer) => {
            if server_url.is_some() {
                bail!("`--server` cannot be used with `start-server` (only local daemons can be started)");
            }
            let runtime = ensure_server_running_with_options(
                &config_path,
                cli.bind.as_deref(),
                cli.lan,
                auth_token.as_deref(),
                cli.web_dir.as_deref(),
            )
            .await?;
            let auth_tag = if runtime.auth_required {
                " · auth=token"
            } else {
                ""
            };
            println!(
                "hmux-server running · pid={} · bind={} · url={}{}",
                runtime.pid, runtime.bind_addr, runtime.http_base_url, auth_tag
            );
            if !runtime.lan_urls.is_empty() {
                println!("  LAN URLs: {}", runtime.lan_urls.join(" , "));
            }
            Ok(())
        }
        Some(Commands::KillServer) => {
            if server_url.is_some() {
                bail!("`--server` cannot be used with `kill-server` (only local daemons can be stopped)");
            }
            let stopped = kill_running_server(&config_path, cli.bind.as_deref()).await?;
            if stopped {
                println!("hmux-server stopped");
            } else {
                println!("hmux-server is not running");
            }
            Ok(())
        }
        Some(Commands::Ls) => {
            print_server_status_and_sessions(
                &config_path,
                cli.bind.as_deref(),
                server_url.as_deref(),
                auth_token.as_deref(),
            )
            .await
        }
        Some(Commands::Quota {
            agent_id,
            refresh,
            json,
        }) => {
            print_agent_quotas(
                &config_path,
                cli.bind.as_deref(),
                server_url.as_deref(),
                auth_token.as_deref(),
                agent_id.as_deref(),
                refresh,
                json,
            )
            .await
        }
        Some(Commands::Serve { daemon: _ }) => {
            if server_url.is_some() {
                bail!("`--server` cannot be used with `serve`");
            }
            init_tracing();
            run_server(config_path, cli.bind, cli.lan, auth_token, cli.web_dir).await
        }
        Some(Commands::McpRelay) => {
            init_tracing();
            mcp_relay::run_mcp_relay().await
        }
    }
}

async fn run_server(
    config_path: PathBuf,
    bind: Option<String>,
    lan: bool,
    token_override: Option<String>,
    web_dir: Option<PathBuf>,
) -> Result<()> {
    let hub_config = load_or_create_global_config(&config_path)?;
    let requested_addr = hub_config.resolve_bind_addr(bind.as_deref(), lan)?;
    let auth_token = hub_config.resolve_auth_token(token_override.as_deref());
    let auth_required = auth_token.is_some();

    let listener = tokio::net::TcpListener::bind(requested_addr).await?;
    let local_addr = listener.local_addr()?;
    let connect_addr = local_connect_addr(local_addr);
    let http_base_url = format_http_base_url(connect_addr);
    let internal_url = format!("{http_base_url}/internal/mcp");
    let ws_url = format_ws_url(connect_addr);
    let lan_urls = detect_lan_urls(local_addr);

    let control_token = uuid::Uuid::new_v4().to_string();
    let shutdown_notify = Arc::new(Notify::new());
    let started_at = now_millis();
    let pid = std::process::id();

    let manager = manager::SessionManager::new(hub_config, internal_url);
    manager.set_config_path(Some(config_path.clone())).await;

    let control = ServerControl {
        bind_addr: local_addr.to_string(),
        lan_urls: lan_urls.clone(),
        auth_token: auth_token.clone(),
        started_at,
        control_token: Some(control_token.clone()),
        shutdown_notify: shutdown_notify.clone(),
    };
    let app = build_router_with_control(manager.clone(), web_dir, control);

    let state_path = server_state_path(&config_path);
    let runtime_info = ServerRuntimeInfo {
        pid,
        bind_addr: local_addr.to_string(),
        http_base_url: http_base_url.clone(),
        ws_url,
        lan_urls: lan_urls.clone(),
        auth_required,
        auth_token,
        control_token,
        config_path: config_path.clone(),
        started_at,
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    write_server_runtime_info(&state_path, &runtime_info)?;

    if local_addr.ip().is_loopback() {
        tracing::info!(
            %local_addr,
            %http_base_url,
            pid,
            auth_required,
            "hmux-server listening (loopback only)"
        );
    } else {
        tracing::info!(
            %local_addr,
            %http_base_url,
            lan_urls = %lan_urls.join(", "),
            pid,
            auth_required,
            "hmux-server listening (LAN access enabled)"
        );
        if !auth_required {
            tracing::warn!(
                "LAN access is enabled without authentication token; set `--token`, `HMUX_AUTH_TOKEN`, or `auth_token` in agents.json to restrict access"
            );
        }
    }

    let serve_result = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(shutdown_notify))
        .await;

    tracing::info!("Shutting down all active ACP sessions...");
    manager.shutdown_all().await;
    remove_server_runtime_info_if_matches(&state_path, pid);
    tracing::info!("Shutdown complete");
    serve_result?;
    Ok(())
}

async fn shutdown_signal(notify: Arc<Notify>) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
        _ = notify.notified() => {}
    }
}
