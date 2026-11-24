use agent_hub::{config, manager, mcp_relay, server};
use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(name = "agent-hub", version, about = "Hmux V0.1 Local ACP Multiplexer")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Start the local agent-hub HTTP/WebSocket daemon and static web UI
    Serve {
        /// Override listen address (must be loopback, e.g. 127.0.0.1:4321)
        #[arg(long)]
        bind: Option<String>,
        /// Path to global agents.json config (defaults to ~/.agent-hub/agents.json)
        #[arg(long)]
        config: Option<PathBuf>,
        /// Optional override directory for built web frontend static assets
        #[arg(long)]
        web_dir: Option<PathBuf>,
    },
    /// Internal stdio MCP relay subcommand injected into collaboration-enabled sessions
    McpRelay,
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // Strictly direct all logs to stderr so mcp-relay stdout remains pure JSON-RPC.
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
}

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();
    let cli = Cli::parse();

    match cli.command {
        Commands::Serve {
            bind,
            config,
            web_dir,
        } => {
            let config_path = match config {
                Some(p) => p,
                None => config::default_global_config_path()?,
            };
            let hub_config = config::load_or_create_global_config(&config_path)?;
            let requested_addr = hub_config.validated_bind_addr(bind.as_deref())?;

            let listener = tokio::net::TcpListener::bind(requested_addr).await?;
            let local_addr = listener.local_addr()?;
            let internal_url = format!("http://{local_addr}/internal/mcp");

            let manager = manager::SessionManager::new(hub_config, internal_url);
            manager.set_config_path(Some(config_path)).await;
            let app = server::build_router(manager.clone(), web_dir);

            tracing::info!(%local_addr, "Hmux agent-hub listening (loopback only)");

            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;

            tracing::info!("Shutting down all active ACP sessions...");
            manager.shutdown_all().await;
            tracing::info!("Shutdown complete");
            Ok(())
        }
        Commands::McpRelay => mcp_relay::run_mcp_relay().await,
    }
}

async fn shutdown_signal() {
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
    }
}
