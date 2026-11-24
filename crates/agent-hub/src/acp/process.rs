use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
pub struct AgentProcessSpec {
    pub agent_id: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub cwd: PathBuf,
}

pub struct SpawnedAgentProcess {
    pub stdin: ChildStdin,
    pub stdout: ChildStdout,
    pub pid: Option<u32>,
    pub child: Arc<Mutex<Child>>,
}

/// Spawn an ACP agent subprocess with inherited `PATH`, working directory `cwd`,
/// process-group isolation on Unix, and line-buffered `stderr` streaming.
pub fn spawn_agent_process<F>(spec: &AgentProcessSpec, on_stderr_line: F) -> Result<SpawnedAgentProcess>
where
    F: Fn(String) + Send + Sync + 'static,
{
    let resolved_cmd = crate::discovery::resolve_executable_in_path(&spec.command)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| spec.command.clone());

    let mut cmd = Command::new(&resolved_cmd);
    cmd.args(&spec.args)
        .envs(&spec.env)
        .current_dir(&spec.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(unix)]
    {
        cmd.process_group(0);
    }

    let mut child = cmd.spawn().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            anyhow::anyhow!(
                "Executable '{}' not found in PATH for agent '{}'. Please check ~/.agent-hub/agents.json and your PATH.",
                spec.command,
                spec.agent_id
            )
        } else {
            anyhow::anyhow!(
                "Failed to spawn agent '{}' (command: '{}'): {err}",
                spec.agent_id,
                spec.command
            )
        }
    })?;

    let pid = child.id();
    let stdin = child
        .stdin
        .take()
        .context("Failed to capture child stdin pipe")?;
    let stdout = child
        .stdout
        .take()
        .context("Failed to capture child stdout pipe")?;
    let stderr = child
        .stderr
        .take()
        .context("Failed to capture child stderr pipe")?;

    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            on_stderr_line(line);
        }
    });

    Ok(SpawnedAgentProcess {
        stdin,
        stdout,
        pid,
        child: Arc::new(Mutex::new(child)),
    })
}

/// Terminate an agent process group cleanly (`SIGTERM`, brief grace, then `SIGKILL`)
/// and reap the child process so no orphan or zombie remains.
pub async fn terminate_process_tree(pid: Option<u32>, child: Option<Arc<Mutex<Child>>>) {
    #[cfg(unix)]
    if let Some(pid) = pid
        && let Some(pgid) = rustix::process::Pid::from_raw(pid.cast_signed())
    {
        let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::TERM);
    }

    if let Some(child_arc) = child {
        let exited = tokio::time::timeout(Duration::from_millis(200), async {
            let mut guard = child_arc.lock().await;
            guard.wait().await
        })
        .await;

        if exited.is_ok() {
            return;
        }

        #[cfg(unix)]
        if let Some(pid) = pid
            && let Some(pgid) = rustix::process::Pid::from_raw(pid.cast_signed())
        {
            let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL);
        }

        let mut guard = child_arc.lock().await;
        let _ = guard.kill().await;
        let _ = guard.wait().await;
    } else {
        #[cfg(unix)]
        if let Some(pid) = pid
            && let Some(pgid) = rustix::process::Pid::from_raw(pid.cast_signed())
        {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL);
        }
    }
}
