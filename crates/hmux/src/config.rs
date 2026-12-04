use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// Default recursion depth for sub-agent collaboration.
pub const DEFAULT_MAX_DEPTH: u8 = 1;
/// Hard ceiling on sub-agent recursion depth.
pub const MAX_DEPTH_CEILING: u8 = 3;
/// Default maximum concurrently active sub-agents per parent session.
pub const DEFAULT_MAX_FAN_OUT: usize = 3;
/// Default maximum retained idle sub-agent processes per parent session before LRU eviction.
pub const DEFAULT_MAX_IDLE_SUB_SESSIONS: usize = 6;
pub const DEFAULT_BIND_ADDR: &str = "127.0.0.1:4321";

/// Default timeout for an external agent quota query command (10 seconds).
pub const DEFAULT_QUOTA_TIMEOUT_MS: u64 = 10_000;
/// Minimum allowed timeout for an external agent quota query command (1 second).
pub const MIN_QUOTA_TIMEOUT_MS: u64 = 1_000;
/// Maximum allowed timeout for an external agent quota query command (60 seconds).
pub const MAX_QUOTA_TIMEOUT_MS: u64 = 60_000;
/// Default in-memory cache TTL for agent quota snapshots (60 seconds).
pub const DEFAULT_QUOTA_CACHE_TTL_SECS: u64 = 60;
/// Maximum allowed in-memory cache TTL for agent quota snapshots (1 hour).
pub const MAX_QUOTA_CACHE_TTL_SECS: u64 = 3_600;
/// Hard cap on stdout captured from an external quota query command (256 KiB).
pub const MAX_QUOTA_STDOUT_BYTES: usize = 256 * 1024;

/// Returns true if an agent definition refers to Antigravity (`agy`), which is disabled
/// as a sub-agent by default to prevent violating user agreements.
pub fn is_antigravity_agent(id: &str, command: &str) -> bool {
    let id_trimmed = id.trim();
    if id_trimmed.eq_ignore_ascii_case("agy") || id_trimmed.eq_ignore_ascii_case("antigravity") {
        return true;
    }
    let cmd_trimmed = command.trim();
    if let Some(stem) = Path::new(cmd_trimmed).file_stem().and_then(|s| s.to_str())
        && (stem.eq_ignore_ascii_case("agy")
            || stem.eq_ignore_ascii_case("antigravity")
            || stem.eq_ignore_ascii_case("antigravity-cli"))
    {
        return true;
    }
    false
}

/// Normalize logical sub-agent permission mode strings (`"read-only"` or `"read-write"`).
pub fn normalize_sub_agent_mode(raw: &str) -> Result<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "" | "read-only" | "readonly" | "read_only" => Ok("read-only".to_string()),
        "read-write" | "readwrite" | "read_write" | "general" | "auto" => {
            Ok("read-write".to_string())
        }
        _ => bail!(
            "Invalid subAgentMode '{raw}' (expected 'read-only' or 'read-write')"
        ),
    }
}

/// Check whether `requested` logical mode is allowed under `ceiling` logical mode.
pub fn is_mode_within_ceiling(requested: &str, ceiling: &str) -> bool {
    if ceiling == "read-only" {
        requested == "read-only"
    } else {
        requested == "read-only" || requested == "read-write"
    }
}

/// Per-agent mapping from logical sub-agent permission mode to native ACP Session Mode ID.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubAgentModeMapping {
    #[serde(default, alias = "read_only", skip_serializing_if = "Option::is_none")]
    pub read_only: Option<String>,
    #[serde(default, alias = "read_write", skip_serializing_if = "Option::is_none")]
    pub read_write: Option<String>,
}

impl SubAgentModeMapping {
    pub fn normalized(mut self) -> Self {
        self.read_only = self
            .read_only
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.read_write = self
            .read_write
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self
    }

    pub fn is_empty(&self) -> bool {
        self.read_only.is_none() && self.read_write.is_none()
    }

    pub fn mode_for(&self, logical_mode: &str) -> Option<&str> {
        match logical_mode {
            "read-only" => self.read_only.as_deref(),
            "read-write" => self.read_write.as_deref(),
            _ => None,
        }
    }
}

/// Per-agent sub-agent model policy: optional default model and allowed models whitelist.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubAgentModelConfig {
    #[serde(default, alias = "default_model", skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default, alias = "allowed_models", skip_serializing_if = "Option::is_none")]
    pub allowed_models: Option<Vec<String>>,
}

impl SubAgentModelConfig {
    pub fn normalized(mut self) -> Self {
        self.default_model = self
            .default_model
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        if let Some(list) = self.allowed_models.take() {
            let mut deduped: Vec<String> = Vec::with_capacity(list.len());
            for item in list {
                let trimmed = item.trim().to_string();
                if !trimmed.is_empty() && !deduped.iter().any(|x| x.eq_ignore_ascii_case(&trimmed)) {
                    deduped.push(trimmed);
                }
            }
            if !deduped.is_empty() {
                self.allowed_models = Some(deduped);
            }
        }

        if let (Some(dm), Some(wl)) = (self.default_model.as_mut(), self.allowed_models.as_ref())
            && let Some(canonical) = wl.iter().find(|m| m.eq_ignore_ascii_case(dm))
        {
            *dm = canonical.clone();
        }
        self
    }

    pub fn validate(&self, context_label: &str) -> Result<()> {
        if let (Some(dm), Some(wl)) = (self.default_model.as_deref(), self.allowed_models.as_deref())
            && !wl.iter().any(|m| m.eq_ignore_ascii_case(dm))
        {
            bail!(
                "{context_label}: defaultModel '{dm}' must be included in allowedModels whitelist ({})",
                wl.join(", ")
            );
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.default_model.is_none() && self.allowed_models.is_none()
    }

    pub fn resolve_allowed_entry(&self, candidate: &str) -> std::result::Result<String, String> {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return Err("Model cannot be empty".to_string());
        }
        match self.allowed_models.as_deref() {
            None => Ok(trimmed.to_string()),
            Some(wl) => {
                if wl.is_empty() {
                    return Err(
                        "no allowed models remain after applying sub-agent model whitelist"
                            .to_string(),
                    );
                }
                if let Some(exact) = wl.iter().find(|m| m.as_str() == trimmed) {
                    return Ok(exact.clone());
                }
                if let Some(ci) = wl.iter().find(|m| m.eq_ignore_ascii_case(trimmed)) {
                    return Ok(ci.clone());
                }
                Err(format!(
                    "Model '{trimmed}' is not in the allowed models whitelist (allowed: {})",
                    wl.join(", ")
                ))
            }
        }
    }
}

/// Built-in preset ACP Session Mode mappings for common agents.
pub fn default_sub_agent_modes_for(id: &str, command: &str) -> SubAgentModeMapping {
    if is_antigravity_agent(id, command) {
        return SubAgentModeMapping::default();
    }
    let id_lower = id.trim().to_ascii_lowercase();
    let stem_lower = Path::new(command.trim())
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if id_lower.contains("claude") || stem_lower.contains("claude") {
        SubAgentModeMapping {
            read_only: Some("plan".to_string()),
            read_write: Some("acceptEdits".to_string()),
        }
    } else if id_lower.contains("codex") || stem_lower.contains("codex") {
        SubAgentModeMapping {
            read_only: Some("read-only".to_string()),
            read_write: Some("auto".to_string()),
        }
    } else if id_lower.contains("opencode") || stem_lower.contains("opencode") {
        SubAgentModeMapping {
            read_only: Some("plan".to_string()),
            read_write: Some("build".to_string()),
        }
    } else {
        SubAgentModeMapping::default()
    }
}

/// External command configuration for querying an agent's upstream account quota.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentQuotaConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(
        default,
        alias = "timeoutMs",
        skip_serializing_if = "Option::is_none"
    )]
    pub timeout_ms: Option<u64>,
    #[serde(
        default,
        alias = "cacheTtlSecs",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache_ttl_secs: Option<u64>,
}

impl AgentQuotaConfig {
    pub fn normalized_and_validated(mut self) -> Result<Option<Self>> {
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

        if self.command.is_empty() {
            if self.args.is_empty() && self.env.is_empty() {
                return Ok(None);
            }
            bail!("Quota command cannot be empty when quota args or env are specified");
        }

        if let Some(ms) = self.timeout_ms {
            self.timeout_ms = Some(ms.clamp(MIN_QUOTA_TIMEOUT_MS, MAX_QUOTA_TIMEOUT_MS));
        }
        if let Some(ttl) = self.cache_ttl_secs {
            self.cache_ttl_secs = Some(ttl.min(MAX_QUOTA_CACHE_TTL_SECS));
        }

        Ok(Some(self))
    }

    pub fn effective_timeout_ms(&self) -> u64 {
        self.timeout_ms
            .unwrap_or(DEFAULT_QUOTA_TIMEOUT_MS)
            .clamp(MIN_QUOTA_TIMEOUT_MS, MAX_QUOTA_TIMEOUT_MS)
    }

    pub fn effective_cache_ttl_secs(&self) -> u64 {
        self.cache_ttl_secs
            .unwrap_or(DEFAULT_QUOTA_CACHE_TTL_SECS)
            .min(MAX_QUOTA_CACHE_TTL_SECS)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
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
    pub allow_as_sub_agent: bool,
    #[serde(default, skip_serializing_if = "SubAgentModeMapping::is_empty")]
    pub sub_agent_modes: SubAgentModeMapping,
    #[serde(default, skip_serializing_if = "SubAgentModelConfig::is_empty")]
    pub sub_agent_models: SubAgentModelConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota: Option<AgentQuotaConfig>,
}

impl Default for AgentDefinition {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            command: String::new(),
            args: Vec::new(),
            env: HashMap::new(),
            context_window: None,
            allow_as_sub_agent: true,
            sub_agent_modes: SubAgentModeMapping::default(),
            sub_agent_models: SubAgentModelConfig::default(),
            quota: None,
        }
    }
}

#[derive(Deserialize)]
struct RawAgentDefinition {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: HashMap<String, String>,
    #[serde(default)]
    context_window: Option<u64>,
    #[serde(default, alias = "allowAsSubAgent")]
    allow_as_sub_agent: Option<bool>,
    #[serde(default, alias = "subAgentModes")]
    sub_agent_modes: Option<SubAgentModeMapping>,
    #[serde(default, alias = "subAgentModels")]
    sub_agent_models: Option<SubAgentModelConfig>,
    #[serde(default, alias = "subAgentDefaultModel")]
    sub_agent_default_model: Option<String>,
    #[serde(default, alias = "subAgentAllowedModels")]
    sub_agent_allowed_models: Option<Vec<String>>,
    #[serde(default)]
    quota: Option<AgentQuotaConfig>,
}

impl<'de> Deserialize<'de> for AgentDefinition {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawAgentDefinition::deserialize(deserializer)?;
        let allow_as_sub_agent = raw
            .allow_as_sub_agent
            .unwrap_or_else(|| !is_antigravity_agent(&raw.id, &raw.command));
        let sub_agent_modes = raw
            .sub_agent_modes
            .map(SubAgentModeMapping::normalized)
            .unwrap_or_else(|| default_sub_agent_modes_for(&raw.id, &raw.command));
        let mut sub_agent_models = raw.sub_agent_models.unwrap_or_default();
        if sub_agent_models.default_model.is_none() && raw.sub_agent_default_model.is_some() {
            sub_agent_models.default_model = raw.sub_agent_default_model;
        }
        if sub_agent_models.allowed_models.is_none() && raw.sub_agent_allowed_models.is_some() {
            sub_agent_models.allowed_models = raw.sub_agent_allowed_models;
        }
        let sub_agent_models = sub_agent_models.normalized();
        let quota = raw.quota.and_then(|q| {
            let trimmed = q.command.trim().to_string();
            if trimmed.is_empty() && q.args.is_empty() && q.env.is_empty() {
                None
            } else {
                Some(AgentQuotaConfig {
                    command: trimmed,
                    args: q
                        .args
                        .into_iter()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                    env: q
                        .env
                        .into_iter()
                        .filter_map(|(k, v)| {
                            let key = k.trim().to_string();
                            (!key.is_empty()).then_some((key, v))
                        })
                        .collect(),
                    timeout_ms: q
                        .timeout_ms
                        .map(|ms| ms.clamp(MIN_QUOTA_TIMEOUT_MS, MAX_QUOTA_TIMEOUT_MS)),
                    cache_ttl_secs: q.cache_ttl_secs.map(|s| s.min(MAX_QUOTA_CACHE_TTL_SECS)),
                })
            }
        });
        Ok(Self {
            id: raw.id,
            name: raw.name,
            description: raw.description,
            command: raw.command,
            args: raw.args,
            env: raw.env,
            context_window: raw.context_window,
            allow_as_sub_agent,
            sub_agent_modes,
            sub_agent_models,
            quota,
        })
    }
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
        self.sub_agent_modes = self.sub_agent_modes.normalized();
        self.sub_agent_models = self.sub_agent_models.normalized();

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
        self.sub_agent_models
            .validate(&format!("Agent '{}'", self.id))?;
        self.quota = match self.quota.take() {
            Some(q) => q.normalized_and_validated()?,
            None => None,
        };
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
    #[serde(default, alias = "authToken", skip_serializing_if = "Option::is_none")]
    pub auth_token: Option<String>,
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
            auth_token: None,
            agents: vec![
                AgentDefinition {
                    id: "claude".to_string(),
                    name: "Claude Code".to_string(),
                    description: "擅长复杂代码重构、多文件修改与架构实现".to_string(),
                    command: "/usr/local/bin/claude-agent-acp".to_string(),
                    args: vec![],
                    env: HashMap::new(),
                    context_window: Some(200_000),
                    allow_as_sub_agent: true,
                    sub_agent_modes: default_sub_agent_modes_for(
                        "claude",
                        "/usr/local/bin/claude-agent-acp",
                    ),
                    sub_agent_models: SubAgentModelConfig::default(),
                    quota: None,
                },
                AgentDefinition {
                    id: "agy".to_string(),
                    name: "Antigravity CLI".to_string(),
                    description: "擅长超大上下文代码库分析、文档阅读与方案评审（默认禁止作为 Sub-Agent 调用）".to_string(),
                    command: "agy".to_string(),
                    args: vec!["acp".to_string()],
                    env: HashMap::new(),
                    context_window: Some(1_000_000),
                    allow_as_sub_agent: false,
                    sub_agent_modes: SubAgentModeMapping::default(),
                    sub_agent_models: SubAgentModelConfig::default(),
                    quota: None,
                },
                AgentDefinition {
                    id: "codex".to_string(),
                    name: "Codex CLI".to_string(),
                    description: "擅长精准代码补丁、单测编写与安全审查".to_string(),
                    command: "/usr/local/bin/codex-acp".to_string(),
                    args: vec![],
                    env: HashMap::new(),
                    context_window: Some(200_000),
                    allow_as_sub_agent: true,
                    sub_agent_modes: default_sub_agent_modes_for(
                        "codex",
                        "/usr/local/bin/codex-acp",
                    ),
                    sub_agent_models: SubAgentModelConfig::default(),
                    quota: None,
                },
            ],
        }
    }
}

impl HubConfig {
    /// Parse and resolve the bind address (`127.0.0.1:4321`, `0.0.0.0:4321`,
    /// `192.168.x.x:4321`, `[::]:4321`, etc.).
    ///
    /// When `lan` is `true` and the resolved address is loopback (`127.0.0.1` / `::1`),
    /// upgrades the host to the unspecified address (`0.0.0.0` / `::`) while preserving the port.
    pub fn resolve_bind_addr(&self, override_bind: Option<&str>, lan: bool) -> Result<SocketAddr> {
        let raw = override_bind.unwrap_or(&self.bind).trim();
        let addr: SocketAddr = raw.parse().with_context(|| {
            format!(
                "Invalid bind address '{raw}' (expected host:port, e.g. 127.0.0.1:4321 or 0.0.0.0:4321)"
            )
        })?;
        if lan && addr.ip().is_loopback() {
            let upgraded = match addr {
                SocketAddr::V4(v4) => SocketAddr::new(
                    std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED),
                    v4.port(),
                ),
                SocketAddr::V6(v6) => SocketAddr::new(
                    std::net::IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED),
                    v6.port(),
                ),
            };
            return Ok(upgraded);
        }
        Ok(addr)
    }

    /// Parse and validate the bind address without forcing LAN mode.
    pub fn validated_bind_addr(&self, override_bind: Option<&str>) -> Result<SocketAddr> {
        self.resolve_bind_addr(override_bind, false)
    }

    /// Resolve optional access token with precedence: explicit CLI/env override > config `auth_token`.
    pub fn resolve_auth_token(&self, override_token: Option<&str>) -> Option<String> {
        let raw = override_token.or(self.auth_token.as_deref())?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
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
    #[cfg(unix)]
    if cfg.auth_token.as_deref().is_some_and(|t| !t.trim().is_empty()) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
    }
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
    #[serde(default = "default_max_idle_sub_sessions")]
    pub max_idle_sub_sessions: usize,
    #[serde(default = "default_sub_agent_mode")]
    pub sub_agent_mode: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub agent_session_modes: HashMap<String, SubAgentModeMapping>,
    #[serde(
        default,
        alias = "agent_models",
        alias = "subAgentModels",
        alias = "sub_agent_models",
        skip_serializing_if = "HashMap::is_empty"
    )]
    pub agent_models: HashMap<String, SubAgentModelConfig>,
}

fn default_max_depth() -> u8 {
    DEFAULT_MAX_DEPTH
}

fn default_max_fan_out() -> usize {
    DEFAULT_MAX_FAN_OUT
}

fn default_max_idle_sub_sessions() -> usize {
    DEFAULT_MAX_IDLE_SUB_SESSIONS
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
            max_idle_sub_sessions: default_max_idle_sub_sessions(),
            sub_agent_mode: default_sub_agent_mode(),
            agent_session_modes: HashMap::new(),
            agent_models: HashMap::new(),
        }
    }
}

impl CollaborationConfig {
    pub fn disabled() -> Self {
        Self::default()
    }

    /// Normalize & clamp fields (depth <= MAX_DEPTH_CEILING=3, valid bounds & mode).
    pub fn sanitize_and_clamp(&mut self) -> Result<()> {
        self.max_depth = self.max_depth.min(MAX_DEPTH_CEILING);
        if self.max_fan_out == 0 {
            self.max_fan_out = 1;
        } else {
            self.max_fan_out = self.max_fan_out.min(16);
        }
        if self.max_idle_sub_sessions == 0 {
            self.max_idle_sub_sessions = 1;
        } else {
            self.max_idle_sub_sessions = self.max_idle_sub_sessions.min(32);
        }
        self.sub_agent_mode = normalize_sub_agent_mode(&self.sub_agent_mode)?;

        if let Some(list) = self.allowed_sub_agents.take() {
            let mut deduped = Vec::with_capacity(list.len());
            for item in list {
                let trimmed = item.trim().to_string();
                if !trimmed.is_empty() && !deduped.iter().any(|x| x == &trimmed) {
                    deduped.push(trimmed);
                }
            }
            self.allowed_sub_agents = Some(deduped);
        }

        let mut clean_modes = HashMap::new();
        for (agent_id, mapping) in std::mem::take(&mut self.agent_session_modes) {
            let key = agent_id.trim().to_string();
            if key.is_empty() {
                continue;
            }
            let norm = mapping.normalized();
            if !norm.is_empty() {
                clean_modes.insert(key, norm);
            }
        }
        self.agent_session_modes = clean_modes;

        let mut clean_models = HashMap::new();
        for (agent_id, policy) in std::mem::take(&mut self.agent_models) {
            let key = agent_id.trim().to_string();
            if key.is_empty() {
                continue;
            }
            let norm = policy.normalized();
            norm.validate(&format!("collaboration.agentModels.{key}"))?;
            if !norm.is_empty() {
                clean_models.insert(key, norm);
            }
        }
        self.agent_models = clean_models;
        Ok(())
    }

    /// Resolve the list of sub-agents allowed to be delegated from `self_agent_id`,
    /// enforcing `allow_as_sub_agent`, preventing cycles/self-calls via `call_stack`,
    /// and applying any explicit project whitelist.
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
                if !agent.allow_as_sub_agent {
                    return false;
                }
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

    /// Resolve the target native ACP Session Mode ID for `agent` under `logical_mode`,
    /// checking project-level `agent_session_modes` overrides first, then `agent.sub_agent_modes`.
    pub fn resolve_target_session_mode(
        &self,
        agent: &AgentDefinition,
        logical_mode: &str,
    ) -> Option<String> {
        self.agent_session_modes
            .get(&agent.id)
            .and_then(|m| m.mode_for(logical_mode))
            .or_else(|| agent.sub_agent_modes.mode_for(logical_mode))
            .map(|s| s.to_string())
    }

    /// Resolve effective sub-agent model policy (`default_model` and `allowed_models`) by
    /// intersecting global and project-level whitelists (never relaxing global restrictions).
    pub fn resolve_sub_agent_model_policy(&self, agent: &AgentDefinition) -> SubAgentModelConfig {
        let global = agent.sub_agent_models.clone().normalized();
        let project = self
            .agent_models
            .get(&agent.id)
            .cloned()
            .map(SubAgentModelConfig::normalized);

        let effective_allowed: Option<Vec<String>> = match (
            global.allowed_models.as_ref(),
            project.as_ref().and_then(|p| p.allowed_models.as_ref()),
        ) {
            (None, None) => None,
            (Some(g), None) => Some(g.clone()),
            (None, Some(p)) => Some(p.clone()),
            (Some(g), Some(p)) => Some(
                p.iter()
                    .filter_map(|pm| g.iter().find(|gm| gm.eq_ignore_ascii_case(pm)).cloned())
                    .collect(),
            ),
        };

        let mut policy = SubAgentModelConfig {
            default_model: None,
            allowed_models: effective_allowed,
        };

        for candidate in [
            project.as_ref().and_then(|p| p.default_model.as_deref()),
            global.default_model.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(canonical) = policy.resolve_allowed_entry(candidate) {
                policy.default_model = Some(canonical);
                break;
            }
        }

        policy
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ProjectHubFile {
    #[serde(default)]
    pub collaboration: CollaborationConfig,
}

pub fn project_hub_path(cwd: &Path) -> PathBuf {
    cwd.join(".agents").join("hub.json")
}

/// Load `{cwd}/.agents/hub.json` if present. Missing file returns disabled collaboration.
pub fn load_project_collaboration(cwd: &Path) -> Result<CollaborationConfig> {
    let hub_path = project_hub_path(cwd);
    if !hub_path.exists() {
        return Ok(CollaborationConfig::disabled());
    }
    let raw = std::fs::read_to_string(&hub_path)
        .with_context(|| format!("Failed to read {}", hub_path.display()))?;
    let mut parsed: ProjectHubFile = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse {}", hub_path.display()))?;
    parsed.collaboration.sanitize_and_clamp()?;
    Ok(parsed.collaboration)
}

/// Persist collaboration settings to `{cwd}/.agents/hub.json`, preserving unknown top-level keys.
pub fn save_project_collaboration(
    cwd: &Path,
    mut collaboration: CollaborationConfig,
) -> Result<CollaborationConfig> {
    if !cwd.is_absolute() {
        bail!("Working directory '{}' must be an absolute path", cwd.display());
    }
    if !cwd.exists() || !cwd.is_dir() {
        bail!(
            "Working directory '{}' does not exist or is not a directory",
            cwd.display()
        );
    }
    collaboration.sanitize_and_clamp()?;

    let agents_dir = cwd.join(".agents");
    std::fs::create_dir_all(&agents_dir)
        .with_context(|| format!("Failed to create {}", agents_dir.display()))?;
    let hub_path = project_hub_path(cwd);

    let root_value = if hub_path.exists() {
        let existing_raw = std::fs::read_to_string(&hub_path)
            .with_context(|| format!("Failed to read {}", hub_path.display()))?;
        let mut parsed_val: serde_json::Value = serde_json::from_str(&existing_raw)
            .with_context(|| format!("Failed to parse {}", hub_path.display()))?;
        if let Some(obj) = parsed_val.as_object_mut() {
            obj.insert(
                "collaboration".to_string(),
                serde_json::to_value(&collaboration)?,
            );
            parsed_val
        } else {
            serde_json::to_value(ProjectHubFile {
                collaboration: collaboration.clone(),
            })?
        }
    } else {
        serde_json::to_value(ProjectHubFile {
            collaboration: collaboration.clone(),
        })?
    };

    let json = serde_json::to_string_pretty(&root_value)?;
    let tmp_path = hub_path.with_extension("json.tmp");
    std::fs::write(&tmp_path, &json)
        .with_context(|| format!("Failed to write temp hub config {}", tmp_path.display()))?;
    std::fs::rename(&tmp_path, &hub_path)
        .with_context(|| format!("Failed to persist hub config {}", hub_path.display()))?;
    Ok(collaboration)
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
        assert_eq!(cfg.max_idle_sub_sessions, 6);
        assert_eq!(cfg.sub_agent_mode, "read-only");
    }

    #[test]
    fn max_depth_above_ceiling_is_clamped_to_three() {
        let dir = TempDir::new().unwrap();
        let agents_dir = dir.path().join(".agents");
        std::fs::create_dir_all(&agents_dir).unwrap();
        std::fs::write(
            agents_dir.join("hub.json"),
            r#"{
                "collaboration": {
                    "enabled": true,
                    "allowedSubAgents": ["claude", "codex"],
                    "maxDepth": 5,
                    "maxFanOut": 4,
                    "subAgentMode": "read-only"
                }
            }"#,
        )
        .unwrap();

        let cfg = load_project_collaboration(dir.path()).unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.max_depth, 3);
        assert_eq!(cfg.max_fan_out, 4);
        assert_eq!(
            cfg.allowed_sub_agents,
            Some(vec!["claude".to_string(), "codex".to_string()])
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
    fn agy_is_disabled_as_sub_agent_by_default_including_legacy_json() {
        let default_cfg = HubConfig::default();
        let agy_def = default_cfg.find_agent("agy").unwrap();
        assert!(!agy_def.allow_as_sub_agent);
        assert!(default_cfg.find_agent("claude").unwrap().allow_as_sub_agent);
        assert!(default_cfg.find_agent("codex").unwrap().allow_as_sub_agent);

        let legacy_json = r#"{
            "bind": "127.0.0.1:4321",
            "agents": [
                {
                    "id": "claude",
                    "name": "Claude Code",
                    "command": "/usr/local/bin/claude-agent-acp"
                },
                {
                    "id": "agy",
                    "name": "Antigravity CLI",
                    "command": "agy",
                    "args": ["acp"]
                },
                {
                    "id": "custom-ag",
                    "name": "Custom AG",
                    "command": "/opt/bin/antigravity"
                },
                {
                    "id": "codex",
                    "name": "Codex CLI",
                    "command": "codex-acp"
                }
            ]
        }"#;
        let parsed: HubConfig = serde_json::from_str(legacy_json).unwrap();
        assert!(parsed.find_agent("claude").unwrap().allow_as_sub_agent);
        assert!(!parsed.find_agent("agy").unwrap().allow_as_sub_agent);
        assert!(!parsed.find_agent("custom-ag").unwrap().allow_as_sub_agent);
        assert!(parsed.find_agent("codex").unwrap().allow_as_sub_agent);

        // Even if hub.json explicitly lists "agy", allowed_agents_for filters it out unless opt-in.
        let collab = CollaborationConfig {
            enabled: true,
            allowed_sub_agents: Some(vec!["agy".to_string(), "codex".to_string()]),
            ..Default::default()
        };
        let allowed_ids: Vec<&str> = collab
            .allowed_agents_for("claude", &parsed.agents, &["claude".to_string()])
            .into_iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(allowed_ids, vec!["codex"]);

        // Explicit opt-in in agents.json allows agy if desired.
        let opt_in_json = r#"{
            "id": "agy",
            "name": "Antigravity CLI",
            "command": "agy",
            "allow_as_sub_agent": true
        }"#;
        let opt_in: AgentDefinition = serde_json::from_str(opt_in_json).unwrap();
        assert!(opt_in.allow_as_sub_agent);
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

        // Omitted => allows all except self, call_stack, and allow_as_sub_agent=false (agy)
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
        assert_eq!(allowed_ids, vec!["codex"]);

        // Explicit list => filters and still prevents cycles & blocked agents
        let explicit_cfg = CollaborationConfig {
            enabled: true,
            allowed_sub_agents: Some(vec![
                "claude".to_string(),
                "agy".to_string(),
                "codex".to_string(),
            ]),
            ..Default::default()
        };
        let allowed_ids: Vec<&str> = explicit_cfg
            .allowed_agents_for("claude", &registered, &["claude".to_string()])
            .into_iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(allowed_ids, vec!["codex"]);
    }

    #[test]
    fn save_project_collaboration_round_trips_and_preserves_extra_keys() {
        let dir = TempDir::new().unwrap();
        let agents_dir = dir.path().join(".agents");
        std::fs::create_dir_all(&agents_dir).unwrap();
        std::fs::write(
            agents_dir.join("hub.json"),
            r#"{"customKey": 42, "collaboration": {"enabled": false}}"#,
        )
        .unwrap();

        let saved = save_project_collaboration(
            dir.path(),
            CollaborationConfig {
                enabled: true,
                allowed_sub_agents: Some(vec!["codex".to_string(), "codex".to_string()]),
                max_depth: 2,
                max_fan_out: 4,
                max_idle_sub_sessions: 8,
                sub_agent_mode: "general".to_string(),
                agent_session_modes: HashMap::from([(
                    "codex".to_string(),
                    SubAgentModeMapping {
                        read_only: Some("read-only".to_string()),
                        read_write: Some("auto".to_string()),
                    },
                )]),
                agent_models: HashMap::from([(
                    "codex".to_string(),
                    SubAgentModelConfig {
                        default_model: Some("model-beta".to_string()),
                        allowed_models: Some(vec![
                            "model-beta".to_string(),
                            "model-gamma".to_string(),
                        ]),
                    },
                )]),
            },
        )
        .unwrap();
        assert_eq!(saved.sub_agent_mode, "read-write");
        assert_eq!(saved.allowed_sub_agents, Some(vec!["codex".to_string()]));
        assert_eq!(
            saved.agent_models.get("codex").and_then(|m| m.default_model.as_deref()),
            Some("model-beta")
        );

        let raw = std::fs::read_to_string(agents_dir.join("hub.json")).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(val["customKey"], 42);
        let reloaded = load_project_collaboration(dir.path()).unwrap();
        assert_eq!(reloaded, saved);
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
    fn bind_address_supports_loopback_lan_and_override() {
        let mut cfg = HubConfig::default();
        assert_eq!(
            cfg.validated_bind_addr(None).unwrap(),
            "127.0.0.1:4321".parse::<SocketAddr>().unwrap()
        );
        // --lan upgrades loopback host while preserving port
        assert_eq!(
            cfg.resolve_bind_addr(None, true).unwrap(),
            "0.0.0.0:4321".parse::<SocketAddr>().unwrap()
        );
        assert_eq!(
            cfg.resolve_bind_addr(Some("127.0.0.1:5050"), true).unwrap(),
            "0.0.0.0:5050".parse::<SocketAddr>().unwrap()
        );
        assert_eq!(
            cfg.resolve_bind_addr(Some("[::1]:5050"), true).unwrap(),
            "[::]:5050".parse::<SocketAddr>().unwrap()
        );
        // Explicit LAN IP or 0.0.0.0 is accepted directly
        cfg.bind = "0.0.0.0:4321".to_string();
        assert_eq!(
            cfg.validated_bind_addr(None).unwrap(),
            "0.0.0.0:4321".parse::<SocketAddr>().unwrap()
        );
        assert_eq!(
            cfg.resolve_bind_addr(Some("192.168.1.42:4321"), true)
                .unwrap(),
            "192.168.1.42:4321".parse::<SocketAddr>().unwrap()
        );
        // Invalid syntax still errors
        assert!(cfg.validated_bind_addr(Some("not-an-addr")).is_err());

        // Optional auth_token resolution
        assert_eq!(cfg.resolve_auth_token(None), None);
        cfg.auth_token = Some("  cfg-secret  ".to_string());
        assert_eq!(cfg.resolve_auth_token(None).as_deref(), Some("cfg-secret"));
        assert_eq!(
            cfg.resolve_auth_token(Some("cli-secret")).as_deref(),
            Some("cli-secret")
        );
        assert_eq!(cfg.resolve_auth_token(Some("   ")), None);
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
            allow_as_sub_agent: true,
            sub_agent_modes: SubAgentModeMapping {
                read_only: Some(" plan ".to_string()),
                read_write: Some("   ".to_string()),
            },
            sub_agent_models: SubAgentModelConfig {
                default_model: Some(" model-beta ".to_string()),
                allowed_models: Some(vec![
                    " model-alpha ".to_string(),
                    "model-beta".to_string(),
                    "MODEL-BETA".to_string(),
                    " ".to_string(),
                ]),
            },
            quota: Some(AgentQuotaConfig {
                command: " /usr/local/bin/my-quota ".to_string(),
                args: vec![" --json ".to_string(), " ".to_string()],
                env: HashMap::from([("TOKEN".to_string(), "1".to_string()), ("".to_string(), "x".to_string())]),
                timeout_ms: Some(120_000),
                cache_ttl_secs: Some(9_999),
            }),
        }
        .normalized_and_validated()
        .unwrap();
        assert_eq!(valid.id, "my_agent-1");
        assert_eq!(valid.args, vec!["acp"]);
        assert_eq!(valid.env.len(), 1);
        assert_eq!(valid.context_window, Some(128_000));
        assert_eq!(valid.sub_agent_modes.read_only.as_deref(), Some("plan"));
        assert_eq!(valid.sub_agent_modes.read_write, None);
        assert_eq!(valid.sub_agent_models.default_model.as_deref(), Some("model-beta"));
        assert_eq!(
            valid.sub_agent_models.allowed_models.as_deref(),
            Some(&["model-alpha".to_string(), "model-beta".to_string()][..])
        );
        let q = valid.quota.as_ref().unwrap();
        assert_eq!(q.command, "/usr/local/bin/my-quota");
        assert_eq!(q.args, vec!["--json"]);
        assert_eq!(q.env.len(), 1);
        assert_eq!(q.timeout_ms, Some(MAX_QUOTA_TIMEOUT_MS));
        assert_eq!(q.cache_ttl_secs, Some(MAX_QUOTA_CACHE_TTL_SECS));

        let invalid = AgentDefinition {
            id: "bad id!".to_string(),
            name: "Bad".to_string(),
            description: String::new(),
            command: "echo".to_string(),
            args: vec![],
            env: HashMap::new(),
            context_window: None,
            allow_as_sub_agent: true,
            sub_agent_modes: SubAgentModeMapping::default(),
            sub_agent_models: SubAgentModelConfig::default(),
            quota: None,
        };
        assert!(invalid.normalized_and_validated().is_err());

        let dir = TempDir::new().unwrap();
        let path = dir.path().join("agents.json");
        let cfg = HubConfig {
            bind: DEFAULT_BIND_ADDR.to_string(),
            auth_token: None,
            agents: vec![valid],
        };
        save_global_config(&path, &cfg).unwrap();
        let reloaded = load_or_create_global_config(&path).unwrap();
        assert_eq!(cfg, reloaded);
    }

    #[test]
    fn sub_agent_model_config_normalization_validation_and_policy_intersection() {
        // Empty whitelist normalizes to None (unrestricted).
        let empty_wl = SubAgentModelConfig {
            default_model: Some("  ".to_string()),
            allowed_models: Some(vec!["  ".to_string(), "".to_string()]),
        }
        .normalized();
        assert!(empty_wl.is_empty());
        assert_eq!(empty_wl.allowed_models, None);
        assert_eq!(empty_wl.default_model, None);

        // Case-insensitive canonicalization of defaultModel to whitelist entry.
        let canon = SubAgentModelConfig {
            default_model: Some("Model-Beta".to_string()),
            allowed_models: Some(vec!["model-alpha".to_string(), "model-beta".to_string()]),
        }
        .normalized();
        assert_eq!(canon.default_model.as_deref(), Some("model-beta"));
        assert!(canon.validate("Agent 'x'").is_ok());

        // defaultModel outside allowedModels fails validation.
        let bad_default = SubAgentModelConfig {
            default_model: Some("model-gamma".to_string()),
            allowed_models: Some(vec!["model-alpha".to_string(), "model-beta".to_string()]),
        }
        .normalized();
        assert!(bad_default.validate("Agent 'x'").is_err());

        // Flat aliases & camelCase deserialization on AgentDefinition.
        let parsed: AgentDefinition = serde_json::from_str(
            r#"{
                "id": "codex",
                "name": "Codex",
                "command": "codex-acp",
                "subAgentDefaultModel": "model-b",
                "subAgentAllowedModels": ["model-a", "model-b", "MODEL-A"]
            }"#,
        )
        .unwrap();
        assert_eq!(parsed.sub_agent_models.default_model.as_deref(), Some("model-b"));
        assert_eq!(
            parsed.sub_agent_models.allowed_models.as_deref(),
            Some(&["model-a".to_string(), "model-b".to_string()][..])
        );

        // Project policy intersects with global whitelist and cannot widen it.
        let agent = AgentDefinition {
            id: "codex".to_string(),
            name: "Codex".to_string(),
            command: "codex-acp".to_string(),
            sub_agent_models: SubAgentModelConfig {
                default_model: Some("model-a".to_string()),
                allowed_models: Some(vec!["model-a".to_string(), "model-b".to_string()]),
            },
            ..Default::default()
        };

        // Project requests [model-b, model-c] and default model-c -> intersection=[model-b],
        // project default model-c rejected so falls back to global default? No, global default
        // model-a is outside intersection [model-b], so default_model becomes None.
        let collab_narrow = CollaborationConfig {
            enabled: true,
            agent_models: HashMap::from([(
                "codex".to_string(),
                SubAgentModelConfig {
                    default_model: Some("model-c".to_string()),
                    allowed_models: Some(vec!["model-b".to_string(), "model-c".to_string()]),
                },
            )]),
            ..Default::default()
        };
        let resolved = collab_narrow.resolve_sub_agent_model_policy(&agent);
        assert_eq!(resolved.allowed_models, Some(vec!["model-b".to_string()]));
        assert_eq!(resolved.default_model, None);

        // Empty intersection keeps Some(vec![]) so delegation is blocked rather than unrestricted!
        let collab_disjoint = CollaborationConfig {
            enabled: true,
            agent_models: HashMap::from([(
                "codex".to_string(),
                SubAgentModelConfig {
                    default_model: None,
                    allowed_models: Some(vec!["model-c".to_string()]),
                },
            )]),
            ..Default::default()
        };
        let disjoint = collab_disjoint.resolve_sub_agent_model_policy(&agent);
        assert_eq!(disjoint.allowed_models, Some(vec![]));
        assert_eq!(disjoint.default_model, None);
        assert!(disjoint.resolve_allowed_entry("model-a").is_err());

        // Project overrides defaultModel within global whitelist without re-specifying allowedModels.
        let collab_override_default = CollaborationConfig {
            enabled: true,
            agent_models: HashMap::from([(
                "codex".to_string(),
                SubAgentModelConfig {
                    default_model: Some("model-b".to_string()),
                    allowed_models: None,
                },
            )]),
            ..Default::default()
        };
        let resolved2 = collab_override_default.resolve_sub_agent_model_policy(&agent);
        assert_eq!(resolved2.default_model.as_deref(), Some("model-b"));
        assert_eq!(
            resolved2.allowed_models,
            Some(vec!["model-a".to_string(), "model-b".to_string()])
        );
    }
}
