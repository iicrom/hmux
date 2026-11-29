use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// V0.1 hard ceiling on sub-agent recursion depth.
pub const V0_1_MAX_DEPTH_CEILING: u8 = 1;
pub const DEFAULT_BIND_ADDR: &str = "127.0.0.1:4321";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentDefinition {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

impl AgentDefinition {
    pub fn normalized_and_validated(mut self) -> Result<Self> {
        self.id = self.id.trim().to_string();
        self.name = self.name.trim().to_string();
        self.description = self.description.trim().to_string();
        self.command = self.command.trim().to_string();
        self.args = self
            .args
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        self.env = self
            .env
            .into_iter()
            .filter_map(|(k, v)| {
                let key = k.trim().to_string();
                if key.is_empty() {
                    None
                } else {
                    Some((key, v))
                }
            })
            .collect();

        if self.id.is_empty() {
            bail!("Agent id cannot be empty");
        }
        if !self
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            bail!(
                "Agent id '{}' may only contain ASCII letters, digits, '-' and '_'",
                self.id
            );
        }
        if self.name.is_empty() {
            bail!("Agent name cannot be empty");
        }
        if self.command.is_empty() {
            bail!("Agent command cannot be empty");
        }
        if matches!(self.context_window, Some(0)) {
            self.context_window = None;
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HubConfig {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default)]
    pub agents: Vec<AgentDefinition>,
}

fn default_bind() -> String {
    DEFAULT_BIND_ADDR.to_string()
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            bind: default_bind(),
            agents: vec![
                AgentDefinition {
                    id: "claude".to_string(),
                    name: "Claude Code".to_string(),
                    description: "擅长复杂代码重构、多文件修改与架构实现".to_string(),
                    command: "/usr/local/bin/claude-agent-acp".to_string(),
                    args: vec![],
                    env: HashMap::new(),
                    context_window: Some(200_000),
                },
                AgentDefinition {
                    id: "agy".to_string(),
                    name: "Antigravity CLI".to_string(),
                    description: "擅长超大上下文代码库分析、文档阅读与方案评审".to_string(),
                    command: "agy".to_string(),
                    args: vec!["acp".to_string()],
                    env: HashMap::new(),
                    context_window: Some(1_000_000),
                },
                AgentDefinition {
                    id: "codex".to_string(),
                    name: "Codex CLI".to_string(),
                    description: "擅长精准代码补丁、单测编写与安全审查".to_string(),
                    command: "/usr/local/bin/codex-acp".to_string(),
                    args: vec![],
                    env: HashMap::new(),
                    context_window: Some(200_000),
                },
            ],
        }
    }
}

impl HubConfig {
    /// Validate and parse the bind address, enforcing loopback-only binding (`127.0.0.1` / `::1`).
    pub fn validated_bind_addr(&self, override_bind: Option<&str>) -> Result<SocketAddr> {
        let raw = override_bind.unwrap_or(&self.bind);
        let addr: SocketAddr = raw
            .parse()
            .with_context(|| format!("Invalid bind address '{raw}' (expected host:port, e.g. 127.0.0.1:4321)"))?;
        if !addr.ip().is_loopback() {
            bail!(
                "Refusing to bind non-loopback address '{addr}'. V0.1 strictly requires loopback binding (e.g. 127.0.0.1:4321)."
            );
        }
        Ok(addr)
    }

    pub fn find_agent(&self, agent_id: &str) -> Option<&AgentDefinition> {
        self.agents.iter().find(|a| a.id == agent_id)
    }
}

pub fn default_hmux_dir() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Could not determine home directory")?;
    Ok(home.join(".hmux"))
}

pub fn default_global_config_path() -> Result<PathBuf> {
    Ok(default_hmux_dir()?.join("agents.json"))
}

pub fn runtime_dir_for_config(config_path: &Path) -> PathBuf {
    match config_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => default_hmux_dir().unwrap_or_else(|_| PathBuf::from(".")),
    }
}

pub fn server_state_path(config_path: &Path) -> PathBuf {
    runtime_dir_for_config(config_path).join("server.json")
}

pub fn server_log_path(config_path: &Path) -> PathBuf {
    runtime_dir_for_config(config_path).join("hmux-server.log")
}

pub fn tui_state_path(config_path: &Path) -> PathBuf {
    runtime_dir_for_config(config_path).join("tui.json")
}

pub fn load_or_create_global_config(path: &Path) -> Result<HubConfig> {
    if !path.exists() {
        let default_cfg = HubConfig::default();
        save_global_config(path, &default_cfg)?;
        return Ok(default_cfg);
    }

    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read config {}", path.display()))?;
    let cfg: HubConfig = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse config {}", path.display()))?;
    Ok(cfg)
}

pub fn save_global_config(path: &Path, cfg: &HubConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("Failed to create config directory {}", parent.display())
        })?;
    }
    let json = serde_json::to_string_pretty(cfg)?;
    let tmp_path = path.with_extension("json.tmp");
    std::fs::write(&tmp_path, &json)
        .with_context(|| format!("Failed to write temp config {}", tmp_path.display()))?;
    std::fs::rename(&tmp_path, path)
        .with_context(|| format!("Failed to persist config {}", path.display()))?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CollaborationConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub allowed_sub_agents: Option<Vec<String>>,
    #[serde(default = "default_max_depth")]
    pub max_depth: u8,
    #[serde(default = "default_max_fan_out")]
    pub max_fan_out: usize,
    #[serde(default = "default_sub_agent_mode")]
    pub sub_agent_mode: String,
}

fn default_max_depth() -> u8 {
    V0_1_MAX_DEPTH_CEILING
}

fn default_max_fan_out() -> usize {
    3
}

fn default_sub_agent_mode() -> String {
    "read-only".to_string()
}

impl Default for CollaborationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            allowed_sub_agents: None,
            max_depth: default_max_depth(),
            max_fan_out: default_max_fan_out(),
            sub_agent_mode: default_sub_agent_mode(),
        }
    }
}

impl CollaborationConfig {
    pub fn disabled() -> Self {
        Self::default()
    }

    /// Enforce V0.1 depth ceiling: `min(val, 1)`.
    pub fn clamp_v0_1(&mut self) {
        self.max_depth = self.max_depth.min(V0_1_MAX_DEPTH_CEILING);
    }

    /// Resolve the list of sub-agents allowed to be delegated from `self_agent_id`,
    /// excluding any agent already present in `call_stack` (preventing cycles and self-calls).
    pub fn allowed_agents_for<'a>(
        &self,
        self_agent_id: &str,
        registered: &'a [AgentDefinition],
        call_stack: &[String],
    ) -> Vec<&'a AgentDefinition> {
        if !self.enabled {
            return Vec::new();
        }
        registered
            .iter()
            .filter(|agent| {
                if agent.id == self_agent_id || call_stack.iter().any(|c| c == &agent.id) {
                    return false;
                }
                match &self.allowed_sub_agents {
                    Some(whitelist) => whitelist.iter().any(|id| id == &agent.id),
                    None => true,
                }
            })
            .collect()
    }

    pub fn is_sub_agent_allowed(
        &self,
        self_agent_id: &str,
        target_agent_id: &str,
        registered: &[AgentDefinition],
        call_stack: &[String],
    ) -> bool {
        self.allowed_agents_for(self_agent_id, registered, call_stack)
            .into_iter()
            .any(|a| a.id == target_agent_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ProjectHubFile {
    #[serde(default)]
    pub collaboration: CollaborationConfig,
}

/// Load `{cwd}/.agents/hub.json` if present. Missing file returns disabled collaboration.
pub fn load_project_collaboration(cwd: &Path) -> Result<CollaborationConfig> {
    let hub_path = cwd.join(".agents").join("hub.json");
    if !hub_path.exists() {
        return Ok(CollaborationConfig::disabled());
    }
    let raw = std::fs::read_to_string(&hub_path)
        .with_context(|| format!("Failed to read {}", hub_path.display()))?;
    let mut parsed: ProjectHubFile = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse {}", hub_path.display()))?;
    parsed.collaboration.clamp_v0_1();
    Ok(parsed.collaboration)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn missing_project_hub_json_returns_disabled() {
        let dir = TempDir::new().unwrap();
        let cfg = load_project_collaboration(dir.path()).unwrap();
        assert!(!cfg.enabled);
        assert_eq!(cfg.max_depth, 1);
        assert_eq!(cfg.max_fan_out, 3);
        assert_eq!(cfg.sub_agent_mode, "read-only");
    }

    #[test]
    fn max_depth_above_one_is_clamped_to_one() {
        let dir = TempDir::new().unwrap();
        let agents_dir = dir.path().join(".agents");
        std::fs::create_dir_all(&agents_dir).unwrap();
        std::fs::write(
            agents_dir.join("hub.json"),
            r#"{
                "collaboration": {
                    "enabled": true,
                    "allowedSubAgents": ["agy", "codex"],
                    "maxDepth": 5,
                    "maxFanOut": 4,
                    "subAgentMode": "read-only"
                }
            }"#,
        )
        .unwrap();

        let cfg = load_project_collaboration(dir.path()).unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.max_depth, 1);
        assert_eq!(cfg.max_fan_out, 4);
        assert_eq!(
            cfg.allowed_sub_agents,
            Some(vec!["agy".to_string(), "codex".to_string()])
        );
    }

    #[test]
    fn max_depth_zero_stays_zero() {
        let dir = TempDir::new().unwrap();
        let agents_dir = dir.path().join(".agents");
        std::fs::create_dir_all(&agents_dir).unwrap();
        std::fs::write(
            agents_dir.join("hub.json"),
            r#"{"collaboration": {"enabled": true, "maxDepth": 0}}"#,
        )
        .unwrap();

        let cfg = load_project_collaboration(dir.path()).unwrap();
        assert_eq!(cfg.max_depth, 0);
    }

    #[test]
    fn allowed_sub_agents_whitelist_empty_and_omitted_rules() {
        let registered = HubConfig::default().agents;

        // Empty array => allows nobody
        let empty_cfg = CollaborationConfig {
            enabled: true,
            allowed_sub_agents: Some(vec![]),
            ..Default::default()
        };
        assert!(
            empty_cfg
                .allowed_agents_for("claude", &registered, &["claude".to_string()])
                .is_empty()
        );

        // Omitted => allows all except self & call_stack
        let omitted_cfg = CollaborationConfig {
            enabled: true,
            allowed_sub_agents: None,
            ..Default::default()
        };
        let allowed_ids: Vec<&str> = omitted_cfg
            .allowed_agents_for("claude", &registered, &["claude".to_string()])
            .into_iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(allowed_ids, vec!["agy", "codex"]);

        // Explicit list => filters and still prevents cycles
        let explicit_cfg = CollaborationConfig {
            enabled: true,
            allowed_sub_agents: Some(vec!["claude".to_string(), "agy".to_string()]),
            ..Default::default()
        };
        let allowed_ids: Vec<&str> = explicit_cfg
            .allowed_agents_for("claude", &registered, &["claude".to_string()])
            .into_iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(allowed_ids, vec!["agy"]);
    }

    #[test]
    fn global_config_is_created_when_missing_and_reloaded() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("nested").join("agents.json");
        let created = load_or_create_global_config(&path).unwrap();
        assert!(path.exists());
        assert_eq!(created.bind, "127.0.0.1:4321");
        assert_eq!(created.agents.len(), 3);

        let reloaded = load_or_create_global_config(&path).unwrap();
        assert_eq!(created, reloaded);
    }

    #[test]
    fn bind_address_rejects_non_loopback() {
        let mut cfg = HubConfig::default();
        assert!(cfg.validated_bind_addr(None).is_ok());
        cfg.bind = "0.0.0.0:4321".to_string();
        assert!(cfg.validated_bind_addr(None).is_err());
    }

    #[test]
    fn agent_validation_and_save_global_config() {
        let valid = AgentDefinition {
            id: "  my_agent-1 ".to_string(),
            name: " My Agent ".to_string(),
            description: " desc ".to_string(),
            command: " /bin/echo ".to_string(),
            args: vec!["  acp ".to_string(), "   ".to_string()],
            env: HashMap::from([("KEY".to_string(), "VAL".to_string()), ("".to_string(), "X".to_string())]),
            context_window: Some(128_000),
        }
        .normalized_and_validated()
        .unwrap();
        assert_eq!(valid.id, "my_agent-1");
        assert_eq!(valid.args, vec!["acp"]);
        assert_eq!(valid.env.len(), 1);
        assert_eq!(valid.context_window, Some(128_000));

        let invalid = AgentDefinition {
            id: "bad id!".to_string(),
            name: "Bad".to_string(),
            description: String::new(),
            command: "echo".to_string(),
            args: vec![],
            env: HashMap::new(),
            context_window: None,
        };
        assert!(invalid.normalized_and_validated().is_err());

        let dir = TempDir::new().unwrap();
        let path = dir.path().join("agents.json");
        let cfg = HubConfig {
            bind: DEFAULT_BIND_ADDR.to_string(),
            agents: vec![valid],
        };
        save_global_config(&path, &cfg).unwrap();
        let reloaded = load_or_create_global_config(&path).unwrap();
        assert_eq!(cfg, reloaded);
    }
}
