use anyhow::Result;
use clap::{Parser, Subcommand};
use hmux::config::{
    CollaborationConfig, default_global_config_path, load_or_create_global_config,
    server_state_path,
};
use hmux::daemon::{
    ensure_server_running, kill_running_server, print_agent_quotas,
    print_server_status_and_sessions, remove_server_runtime_info_if_matches,
    write_server_runtime_info,
};
use hmux::protocol::{now_millis, ServerRuntimeInfo};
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
    /// Override listen address (must be loopback, e.g. 127.0.0.1:4321)
    #[arg(long, global = true)]
    bind: Option<String>,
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

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config_path = match cli.config.clone() {
        Some(p) => p,
        None => default_global_config_path()?,
    };

    match cli.command {
        None => {
            let initial_collaboration =
                build_cli_collaboration(cli.collab, cli.sub_agent_mode)?;
            let runtime = ensure_server_running(
                &config_path,
                cli.bind.as_deref(),
                cli.web_dir.as_deref(),
            )
            .await?;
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
            let runtime = ensure_server_running(
                &config_path,
                cli.bind.as_deref(),
                cli.web_dir.as_deref(),
            )
            .await?;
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
            let runtime = ensure_server_running(
                &config_path,
                cli.bind.as_deref(),
                cli.web_dir.as_deref(),
            )
            .await?;
            println!(
                "hmux-server running · pid={} · url={}",
                runtime.pid, runtime.http_base_url
            );
            Ok(())
        }
        Some(Commands::KillServer) => {
            let stopped = kill_running_server(&config_path, cli.bind.as_deref()).await?;
            if stopped {
                println!("hmux-server stopped");
            } else {
                println!("hmux-server is not running");
            }
            Ok(())
        }
        Some(Commands::Ls) => {
            print_server_status_and_sessions(&config_path, cli.bind.as_deref()).await
        }
        Some(Commands::Quota {
            agent_id,
            refresh,
            json,
        }) => {
            print_agent_quotas(
                &config_path,
                cli.bind.as_deref(),
                agent_id.as_deref(),
                refresh,
                json,
            )
            .await
        }
        Some(Commands::Serve { daemon: _ }) => {
            init_tracing();
            run_server(config_path, cli.bind, cli.web_dir).await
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
    web_dir: Option<PathBuf>,
) -> Result<()> {
    let hub_config = load_or_create_global_config(&config_path)?;
    let requested_addr = hub_config.validated_bind_addr(bind.as_deref())?;

    let listener = tokio::net::TcpListener::bind(requested_addr).await?;
    let local_addr = listener.local_addr()?;
    let internal_url = format!("http://{local_addr}/internal/mcp");
    let http_base_url = format!("http://{local_addr}");
    let ws_url = format!("ws://{local_addr}/ws");

    let control_token = uuid::Uuid::new_v4().to_string();
    let shutdown_notify = Arc::new(Notify::new());
    let started_at = now_millis();
    let pid = std::process::id();

    let manager = manager::SessionManager::new(hub_config, internal_url);
    manager.set_config_path(Some(config_path.clone())).await;

    let control = ServerControl {
        bind_addr: local_addr.to_string(),
        started_at,
        control_token: Some(control_token.clone()),
        shutdown_notify: shutdown_notify.clone(),
    };
    let app = build_router_with_control(manager.clone(), web_dir, control);

    let state_path = server_state_path(&config_path);
    let runtime_info = ServerRuntimeInfo {
        pid,
        bind_addr: local_addr.to_string(),
        http_base_url,
        ws_url,
        control_token,
        config_path: config_path.clone(),
        started_at,
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    write_server_runtime_info(&state_path, &runtime_info)?;

    tracing::info!(%local_addr, pid, "hmux-server listening (loopback only)");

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
