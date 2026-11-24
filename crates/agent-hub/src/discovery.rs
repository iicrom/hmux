use crate::config::AgentDefinition;
use crate::protocol::DiscoveredRunningAgent;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Resolve an executable name or path against `PATH` and common user binary directories.
pub fn resolve_executable_in_path(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    let candidate = Path::new(trimmed);
    if candidate.is_absolute() || trimmed.contains('/') {
        if candidate.is_file() {
            return Some(candidate.to_path_buf());
        }
        return None;
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(path_os) = std::env::var_os("PATH") {
        search_dirs.extend(std::env::split_paths(&path_os));
    }
    if let Some(home) = dirs::home_dir() {
        for extra in [
            home.join(".local/bin"),
            home.join(".opencode/bin"),
            home.join(".cargo/bin"),
            home.join(".bun/bin"),
        ] {
            if !search_dirs.contains(&extra) {
                search_dirs.push(extra);
            }
        }
    }
    for sys_dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let p = PathBuf::from(sys_dir);
        if !search_dirs.contains(&p) {
            search_dirs.push(p);
        }
    }

    for dir in search_dirs {
        let full = dir.join(trimmed);
        if full.is_file() {
            return Some(full);
        }
    }
    None
}

/// Enrich registered agents with auto-discovered installed ACP agents on the host
/// (such as `opencode acp`, `agy acp`, `claude-agent-acp`, `codex-acp`).
pub fn merge_discovered_installed_agents(registered: &[AgentDefinition]) -> Vec<AgentDefinition> {
    let mut out = registered.to_vec();
    let existing_ids: HashSet<String> = out.iter().map(|a| a.id.clone()).collect();

    let candidates = [
        (
            "agy",
            "Antigravity CLI",
            "擅长超大上下文代码库分析、文档阅读与方案评审",
            "agy",
            vec!["acp".to_string()],
        ),
        (
            "opencode",
            "OpenCode CLI",
            "支持原生 ACP 协议的终端多模型编程 Agent (opencode acp)",
            "opencode",
            vec!["acp".to_string()],
        ),
        (
            "claude",
            "Claude Code",
            "擅长复杂代码重构、多文件修改与架构实现",
            "claude-agent-acp",
            vec![],
        ),
        (
            "codex",
            "Codex CLI",
            "擅长精准代码补丁、单测编写与安全审查",
            "codex-acp",
            vec![],
        ),
    ];

    for (id, name, desc, cmd, args) in candidates {
        if existing_ids.contains(id) {
            continue;
        }
        if let Some(resolved) = resolve_executable_in_path(cmd) {
            out.push(AgentDefinition {
                id: id.to_string(),
                name: name.to_string(),
                description: desc.to_string(),
                command: resolved.display().to_string(),
                args,
                env: HashMap::new(),
            });
        }
    }

    out
}

/// Discover active HTTP/HTTPS/ALL proxy environment variables from the current environment,
/// running agent processes (`agy`, `claude`, `opencode`, `codex`), or macOS `scutil --proxy`.
pub fn discover_system_proxy_env() -> HashMap<String, String> {
    let mut proxy_env = HashMap::new();
    let proxy_keys = [
        "https_proxy",
        "HTTPS_PROXY",
        "http_proxy",
        "HTTP_PROXY",
        "all_proxy",
        "ALL_PROXY",
        "no_proxy",
        "NO_PROXY",
    ];

    for key in proxy_keys {
        if let Ok(val) = std::env::var(key)
            && !val.trim().is_empty()
        {
            proxy_env.insert(key.to_string(), val);
        }
    }

    if !proxy_env.is_empty() {
        return proxy_env;
    }

    // Check running agent processes via `ps eww` for proxy variables in their environment
    if let Ok(output) = Command::new("ps")
        .args(["-axo", "pid=,command="])
        .output()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        let mut candidate_pids = Vec::new();
        for line in text.lines() {
            let trimmed = line.trim();
            let mut parts = trimmed.splitn(2, char::is_whitespace);
            let Some(pid_str) = parts.next() else {
                continue;
            };
            let Some(cmd_str) = parts.next() else {
                continue;
            };
            let Ok(pid) = pid_str.trim().parse::<u32>() else {
                continue;
            };
            if is_known_agent_command(cmd_str) {
                candidate_pids.push(pid);
            }
        }

        for pid in candidate_pids {
            if let Ok(env_out) = Command::new("ps")
                .args(["eww", "-p", &pid.to_string()])
                .output()
            {
                let env_text = String::from_utf8_lossy(&env_out.stdout);
                for token in env_text.split_whitespace() {
                    for key in proxy_keys {
                        if let Some(rest) = token.strip_prefix(&format!("{key}="))
                            && !rest.is_empty()
                            && (rest.starts_with("http://")
                                || rest.starts_with("https://")
                                || rest.starts_with("socks")
                                || key.eq_ignore_ascii_case("no_proxy"))
                        {
                            proxy_env.insert(key.to_string(), rest.to_string());
                        }
                    }
                }
                if !proxy_env.is_empty() {
                    // Mirror lowercase/uppercase variants for compatibility
                    if let Some(v) = proxy_env.get("https_proxy").cloned() {
                        proxy_env.entry("HTTPS_PROXY".to_string()).or_insert(v);
                    }
                    if let Some(v) = proxy_env.get("HTTPS_PROXY").cloned() {
                        proxy_env.entry("https_proxy".to_string()).or_insert(v);
                    }
                    if let Some(v) = proxy_env.get("http_proxy").cloned() {
                        proxy_env.entry("HTTP_PROXY".to_string()).or_insert(v);
                    }
                    if let Some(v) = proxy_env.get("HTTP_PROXY").cloned() {
                        proxy_env.entry("http_proxy".to_string()).or_insert(v);
                    }
                    return proxy_env;
                }
            }
        }
    }

    // Fallback: inspect macOS system proxy via `scutil --proxy`
    #[cfg(target_os = "macos")]
    if let Ok(output) = Command::new("scutil").arg("--proxy").output() {
        let text = String::from_utf8_lossy(&output.stdout);
        let mut http_enable = false;
        let mut http_host = None;
        let mut http_port = None;
        let mut https_enable = false;
        let mut https_host = None;
        let mut https_port = None;

        for line in text.lines() {
            let trimmed = line.trim();
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "HTTPEnable" => http_enable = val == "1",
                    "HTTPProxy" => http_host = Some(val.to_string()),
                    "HTTPPort" => http_port = Some(val.to_string()),
                    "HTTPSEnable" => https_enable = val == "1",
                    "HTTPSProxy" => https_host = Some(val.to_string()),
                    "HTTPSPort" => https_port = Some(val.to_string()),
                    _ => {}
                }
            }
        }

        if https_enable
            && let (Some(h), Some(p)) = (https_host, https_port)
        {
            let url = format!("http://{h}:{p}");
            proxy_env.insert("https_proxy".to_string(), url.clone());
            proxy_env.insert("HTTPS_PROXY".to_string(), url);
        }
        if http_enable
            && let (Some(h), Some(p)) = (http_host, http_port)
        {
            let url = format!("http://{h}:{p}");
            proxy_env.insert("http_proxy".to_string(), url.clone());
            proxy_env.insert("HTTP_PROXY".to_string(), url);
        }
    }

    proxy_env
}

fn is_known_agent_command(cmd_line: &str) -> bool {
    let first_token = cmd_line.split_whitespace().next().unwrap_or("");
    let exe_name = Path::new(first_token)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(first_token);

    matches!(
        exe_name,
        "agy"
            | "claude"
            | "claude-agent-acp"
            | "codex"
            | "codex-acp"
            | "opencode"
            | "gemini"
    )
}

/// Match a process command line against registered agents or well-known ACP agents.
fn match_agent_from_command(
    cmd_line: &str,
    registered: &[AgentDefinition],
) -> Option<(String, String)> {
    let tokens: Vec<&str> = cmd_line.split_whitespace().collect();
    let first = *tokens.first()?;

    // Ignore shell / grep / cargo / agent-hub / node sub-fish wrappers
    let exe_name = Path::new(first)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(first);

    if matches!(
        exe_name,
        "agent-hub" | "grep" | "rg" | "ps" | "lsof" | "sh" | "zsh" | "bash" | "cargo" | "rustc"
    ) {
        return None;
    }

    // Check against registered agents first
    for agent in registered {
        let reg_exe = Path::new(&agent.command)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&agent.command);
        if exe_name == reg_exe || first == agent.command {
            return Some((agent.id.clone(), agent.name.clone()));
        }
    }

    // Match well-known ACP / coding agent executables
    match exe_name {
        "agy" => Some(("agy".to_string(), "Antigravity CLI".to_string())),
        "claude" | "claude-agent-acp" => Some(("claude".to_string(), "Claude Code".to_string())),
        "codex" | "codex-acp" => Some(("codex".to_string(), "Codex CLI".to_string())),
        "opencode" => Some(("opencode".to_string(), "OpenCode CLI".to_string())),
        "gemini" => Some(("gemini".to_string(), "Gemini CLI".to_string())),
        _ => None,
    }
}

#[derive(Default)]
struct ProcessLsofDetails {
    cwd: Option<PathBuf>,
    listening_ports: Vec<u16>,
    acp_session_id: Option<String>,
}

fn inspect_process_via_lsof(pid: u32) -> ProcessLsofDetails {
    let mut details = ProcessLsofDetails::default();

    let Ok(output) = Command::new("lsof")
        .args(["-n", "-P", "-p", &pid.to_string()])
        .output()
    else {
        return details;
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let mut ports_set = HashSet::new();

    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let fd = cols[3];
        let name_rest = cols[8..].join(" ");

        if fd == "cwd" {
            let p = PathBuf::from(cols[8..].join(" "));
            if p.is_absolute() {
                details.cwd = Some(p);
            }
            continue;
        }

        // Detect listening TCP ports: e.g. `TCP 127.0.0.1:52367 (LISTEN)` or `TCP localhost:52367 (LISTEN)`
        if name_rest.contains("(LISTEN)") {
            for part in cols.iter().rev() {
                if let Some((_, port_str)) = part.rsplit_once(':')
                    && let Ok(port) = port_str.parse::<u16>()
                {
                    ports_set.insert(port);
                    break;
                }
            }
        }

        // Detect active Antigravity conversation lock or db file:
        // e.g. `/Users/.../.gemini/antigravity-cli/presence/<uuid>.lock`
        // or `/Users/.../.gemini/antigravity-cli/conversations/<uuid>.db`
        if details.acp_session_id.is_none()
            && let Some(idx) = name_rest.find("/presence/")
        {
            let tail = &name_rest[idx + "/presence/".len()..];
            if let Some(uuid_str) = tail.strip_suffix(".lock")
                && uuid_str.len() >= 32
            {
                details.acp_session_id = Some(uuid_str.to_string());
            }
        }
    }

    // Fallback: look for `.db` in `/conversations/` if `/presence/` wasn't matched
    if details.acp_session_id.is_none() {
        for line in text.lines().skip(1) {
            if let Some(idx) = line.find("/conversations/") {
                let tail = &line[idx + "/conversations/".len()..];
                let candidate = tail
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_end_matches("-wal")
                    .trim_end_matches("-shm");
                if let Some(uuid_str) = candidate.strip_suffix(".db")
                    && uuid_str.len() >= 32
                {
                    details.acp_session_id = Some(uuid_str.to_string());
                    break;
                }
            }
        }
    }

    let mut ports: Vec<u16> = ports_set.into_iter().collect();
    ports.sort_unstable();
    details.listening_ports = ports;
    details
}

/// Resolve conversation title and whether a live transcript exists for an Antigravity session ID.
pub fn resolve_agy_session_metadata(
    session_id: &str,
    cwd: Option<&Path>,
) -> (Option<String>, Option<PathBuf>) {
    let Some(home) = dirs::home_dir() else {
        return (None, None);
    };
    let agy_dir = home.join(".gemini").join("antigravity-cli");

    let transcript_path = agy_dir
        .join("brain")
        .join(session_id)
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    let has_transcript = transcript_path.is_file().then_some(transcript_path);

    // 1. Check annotations/<session_id>.pbtxt for `title:"..."`
    let annotation_path = agy_dir
        .join("annotations")
        .join(format!("{session_id}.pbtxt"));
    if let Ok(raw) = std::fs::read_to_string(&annotation_path) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("title:") {
                let unquoted = rest.trim().trim_matches('"');
                if !unquoted.is_empty() {
                    return (Some(unquoted.to_string()), has_transcript);
                }
            }
        }
    }

    // 2. Fallback: extract first user prompt from transcript.jsonl
    if let Some(ref tp) = has_transcript
        && let Ok(raw) = std::fs::read_to_string(tp)
    {
        for line in raw.lines().take(10) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(line)
                && val.get("type").and_then(|v| v.as_str()) == Some("USER_INPUT")
                && let Some(content) = val.get("content").and_then(|v| v.as_str())
            {
                let extracted = extract_user_request_text(content);
                let first_line = extracted.lines().next().unwrap_or("").trim();
                if !first_line.is_empty() {
                    let title: String = first_line.chars().take(48).collect();
                    return (Some(title), has_transcript);
                }
            }
        }
    }

    let _ = cwd;
    (None, has_transcript)
}

/// Strip `<USER_REQUEST>...</USER_REQUEST>` wrapper tags from Antigravity transcript user input.
pub fn extract_user_request_text(raw: &str) -> String {
    if let Some(start) = raw.find("<USER_REQUEST>")
        && let Some(end) = raw.find("</USER_REQUEST>")
        && end > start + "<USER_REQUEST>".len()
    {
        return raw[start + "<USER_REQUEST>".len()..end].trim().to_string();
    }
    raw.trim().to_string()
}

/// Scan the host process table for currently running ACP / Coding Agent instances.
pub fn discover_running_agents(
    registered_agents: &[AgentDefinition],
    managed_pids: &HashSet<u32>,
    attached_sessions: &[(String, Option<u32>, Option<String>)],
) -> Vec<DiscoveredRunningAgent> {
    let self_pid = std::process::id();
    let Ok(output) = Command::new("ps")
        .args(["-axo", "pid=,ppid=,etime=,command="])
        .output()
    else {
        return Vec::new();
    };

    let text = String::from_utf8_lossy(&output.stdout);
    let mut raw_matches: Vec<(u32, u32, String, String, String, String)> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(pid_s) = parts.next() else { continue };
        let Some(ppid_s) = parts.next() else { continue };
        let Some(etime_s) = parts.next() else { continue };
        let cmd_line: String = parts.collect::<Vec<&str>>().join(" ");
        if cmd_line.is_empty() {
            continue;
        }

        let Ok(pid) = pid_s.parse::<u32>() else {
            continue;
        };
        let ppid = ppid_s.parse::<u32>().unwrap_or(0);

        if pid == self_pid || ppid == self_pid || managed_pids.contains(&pid) || managed_pids.contains(&ppid) {
            continue;
        }

        if let Some((agent_id, agent_name)) = match_agent_from_command(&cmd_line, registered_agents)
        {
            raw_matches.push((
                pid,
                ppid,
                etime_s.to_string(),
                cmd_line,
                agent_id,
                agent_name,
            ));
        }
    }

    let matched_pids: HashSet<u32> = raw_matches.iter().map(|m| m.0).collect();
    let mut results = Vec::new();

    for (pid, ppid, elapsed, command, agent_id, agent_name) in raw_matches {
        // Skip child worker processes if their parent is also a matched agent process
        if matched_pids.contains(&ppid) {
            continue;
        }

        let lsof_info = inspect_process_via_lsof(pid);
        let cwd = lsof_info
            .cwd
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));

        let mut acp_session_id = lsof_info.acp_session_id;
        if acp_session_id.is_none() && agent_id == "agy" {
            // Check ~/.gemini/antigravity-cli/cache/last_conversations.json for `cwd`
            if let Some(home) = dirs::home_dir() {
                let last_conv_path = home
                    .join(".gemini")
                    .join("antigravity-cli")
                    .join("cache")
                    .join("last_conversations.json");
                if let Ok(raw) = std::fs::read_to_string(last_conv_path)
                    && let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&raw)
                    && let Some(conv_id) = map.get(&cwd.display().to_string())
                {
                    acp_session_id = Some(conv_id.clone());
                }
            }
        }

        let (title, transcript_path) = match acp_session_id.as_deref() {
            Some(sid) if agent_id == "agy" => resolve_agy_session_metadata(sid, Some(&cwd)),
            _ => (None, None),
        };

        let attached_tab_id = attached_sessions.iter().find_map(|(tab_id, ext_pid, ext_sid)| {
            if *ext_pid == Some(pid) {
                return Some(tab_id.clone());
            }
            if acp_session_id.is_some() && *ext_sid == acp_session_id {
                return Some(tab_id.clone());
            }
            None
        });

        results.push(DiscoveredRunningAgent {
            pid,
            agent_id,
            agent_name,
            command,
            cwd,
            elapsed,
            acp_session_id,
            title,
            listening_ports: lsof_info.listening_ports,
            has_live_transcript: transcript_path.is_some(),
            attached_tab_id,
        });
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_user_request_strips_tags() {
        let raw = "<USER_REQUEST>\n修复新建会话卡住，添加发现系统中已经在运行的ACP Agent\n</USER_REQUEST>\n<ADDITIONAL_METADATA>...</ADDITIONAL_METADATA>";
        assert_eq!(
            extract_user_request_text(raw),
            "修复新建会话卡住，添加发现系统中已经在运行的ACP Agent"
        );
    }

    #[test]
    fn match_agent_recognizes_known_binaries() {
        let reg = vec![];
        assert_eq!(
            match_agent_from_command("agy", &reg),
            Some(("agy".to_string(), "Antigravity CLI".to_string()))
        );
        assert_eq!(
            match_agent_from_command("/Users/test/.opencode/bin/opencode acp", &reg),
            Some(("opencode".to_string(), "OpenCode CLI".to_string()))
        );
        assert_eq!(match_agent_from_command("agent-hub serve", &reg), None);
    }
}
