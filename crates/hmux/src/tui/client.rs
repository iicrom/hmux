use crate::config::{
    AgentQuotaConfig, CollaborationConfig, SubAgentModeMapping, SubAgentModelConfig,
};
use crate::protocol::{
    AgentQuotaSnapshot, AgentQuotasListResponse, AgentUpsertRequest, CreateSessionRequest,
    ElicitationDecisionRequest, FsBrowseResponse, FsMkdirRequest, GitCommitDetailResponse,
    GitDiffDetailResponse, GitDiffScope, GitLogResponse, GitStatusResponse,
    ListHistoricalSessionsResponse, LoadHistoricalSessionRequest, PermissionDecisionRequest,
    ProjectCheckResponse, SaveProjectCollaborationRequest, SendPromptRequest, SessionSnapshot,
    SessionTurnChangesSummary, SetConfigOptionRequest, SetSessionModePayload,
    TestAgentQuotaRequest, TurnFileDiffResponse, UpdateSessionCollaborationRequest, WsEnvelope,
};
use anyhow::{Context, Result, bail};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue as WsHeaderValue;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default = "default_allow_sub")]
    pub allow_as_sub_agent: bool,
    #[serde(default)]
    pub is_antigravity: bool,
    #[serde(default)]
    pub sub_agent_modes: SubAgentModeMapping,
    #[serde(default)]
    pub sub_agent_models: SubAgentModelConfig,
    #[serde(default)]
    pub quota: Option<AgentQuotaConfig>,
    #[serde(default)]
    pub quota_configured: bool,
    #[serde(default)]
    pub quota_command_installed: bool,
    #[serde(default = "default_installed")]
    pub installed: bool,
    #[serde(default)]
    pub resolved_path: Option<String>,
}

fn default_allow_sub() -> bool {
    true
}

fn default_installed() -> bool {
    true
}

#[derive(Debug, Clone)]
pub enum WsStreamEvent {
    Connected,
    Disconnected(String),
    Envelope(WsEnvelope),
}

#[derive(Clone)]
pub struct HubApiClient {
    http: reqwest::Client,
    base_url: String,
    ws_url: String,
    auth_token: Option<String>,
}

impl HubApiClient {
    pub fn new(base_url: impl Into<String>, ws_url: impl Into<String>) -> Result<Self> {
        Self::with_auth_token(base_url, ws_url, None)
    }

    pub fn with_auth_token(
        base_url: impl Into<String>,
        ws_url: impl Into<String>,
        auth_token: Option<String>,
    ) -> Result<Self> {
        let normalized_token = auth_token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(30));
        if let Some(ref token) = normalized_token {
            let mut headers = reqwest::header::HeaderMap::new();
            let val = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
                .context("Invalid auth token header characters")?;
            headers.insert(reqwest::header::AUTHORIZATION, val);
            builder = builder.default_headers(headers);
        }
        let http = builder.build().context("Failed to create HTTP client")?;
        Ok(Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            ws_url: ws_url.into(),
            auth_token: normalized_token,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn spawn_ws_listener(&self, tx: mpsc::UnboundedSender<WsStreamEvent>) -> tokio::task::JoinHandle<()> {
        let ws_url = self.ws_url.clone();
        let auth_token = self.auth_token.clone();
        tokio::spawn(async move {
            let mut backoff_ms = 250u64;
            loop {
                let req_res = ws_url.as_str().into_client_request().and_then(|mut req| {
                    if let Some(ref token) = auth_token
                        && let Ok(hv) = WsHeaderValue::from_str(&format!("Bearer {token}"))
                    {
                        req.headers_mut().insert("Authorization", hv);
                    }
                    Ok(req)
                });
                let connect_res = match req_res {
                    Ok(req) => connect_async(req).await,
                    Err(err) => Err(err),
                };
                match connect_res {
                    Ok((ws_stream, _)) => {
                        backoff_ms = 250;
                        let _ = tx.send(WsStreamEvent::Connected);
                        let (_, mut read) = ws_stream.split();
                        while let Some(msg) = read.next().await {
                            match msg {
                                Ok(Message::Text(txt)) => {
                                    if let Ok(env) = serde_json::from_str::<WsEnvelope>(&txt) {
                                        if tx.send(WsStreamEvent::Envelope(env)).is_err() {
                                            return;
                                        }
                                    }
                                }
                                Ok(Message::Close(_)) => break,
                                Ok(_) => {}
                                Err(err) => {
                                    let _ = tx.send(WsStreamEvent::Disconnected(err.to_string()));
                                    break;
                                }
                            }
                        }
                        let _ = tx.send(WsStreamEvent::Disconnected("connection closed".to_string()));
                    }
                    Err(err) => {
                        let _ = tx.send(WsStreamEvent::Disconnected(err.to_string()));
                    }
                }
                tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                backoff_ms = (backoff_ms * 2).min(4000);
            }
        })
    }

    async fn parse_json_or_error<T: for<'de> Deserialize<'de>>(resp: reqwest::Response) -> Result<T> {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            if let Ok(v) = serde_json::from_str::<Value>(&text)
                && let Some(err) = v.get("error").and_then(|e| e.as_str())
            {
                bail!("{err}");
            }
            bail!("HTTP {status}: {text}");
        }
        serde_json::from_str::<T>(&text).with_context(|| format!("Failed to parse JSON: {text}"))
    }

    pub async fn list_agents(&self) -> Result<Vec<AgentInfo>> {
        let resp = self
            .http
            .get(format!("{}/api/agents", self.base_url))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn fetch_all_agent_quotas(&self, refresh: bool) -> Result<AgentQuotasListResponse> {
        let url = format!(
            "{}/api/agents/quotas?refresh={}&include_unconfigured=true",
            self.base_url,
            if refresh { "true" } else { "false" }
        );
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(70))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn fetch_agent_quota(
        &self,
        agent_id: &str,
        refresh: bool,
    ) -> Result<AgentQuotaSnapshot> {
        let url = format!(
            "{}/api/agents/{}/quota?refresh={}",
            self.base_url,
            agent_id,
            if refresh { "true" } else { "false" }
        );
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(70))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn test_agent_quota(
        &self,
        req: &TestAgentQuotaRequest,
    ) -> Result<AgentQuotaSnapshot> {
        let resp = self
            .http
            .post(format!("{}/api/agents/quota/test", self.base_url))
            .timeout(Duration::from_secs(70))
            .json(req)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn create_agent(&self, req: &AgentUpsertRequest) -> Result<AgentInfo> {
        let resp = self
            .http
            .post(format!("{}/api/agents", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn update_agent(&self, agent_id: &str, req: &AgentUpsertRequest) -> Result<AgentInfo> {
        let resp = self
            .http
            .put(format!("{}/api/agents/{agent_id}", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn delete_agent(&self, agent_id: &str) -> Result<()> {
        let resp = self
            .http
            .delete(format!("{}/api/agents/{agent_id}", self.base_url))
            .send()
            .await?;
        let _: Value = Self::parse_json_or_error(resp).await?;
        Ok(())
    }

    pub async fn list_sessions(&self) -> Result<Vec<SessionSnapshot>> {
        let resp = self
            .http
            .get(format!("{}/api/sessions", self.base_url))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn get_session_events(&self, tab_id: &str) -> Result<Vec<WsEnvelope>> {
        let resp = self
            .http
            .get(format!("{}/api/sessions/{tab_id}/events", self.base_url))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn create_session(
        &self,
        agent_id: &str,
        cwd: &Path,
        collaboration_override: Option<CollaborationConfig>,
    ) -> Result<SessionSnapshot> {
        let body = CreateSessionRequest {
            agent_id: agent_id.to_string(),
            cwd: cwd.to_path_buf(),
            collaboration_override,
        };
        let resp = self
            .http
            .post(format!("{}/api/sessions", self.base_url))
            .json(&body)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn save_project_collaboration(
        &self,
        cwd: &Path,
        collaboration: &CollaborationConfig,
    ) -> Result<ProjectCheckResponse> {
        let body = SaveProjectCollaborationRequest {
            cwd: cwd.to_path_buf(),
            collaboration: collaboration.clone(),
        };
        let resp = self
            .http
            .put(format!("{}/api/projects/collaboration", self.base_url))
            .json(&body)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn set_session_mode(&self, tab_id: &str, mode_id: &str) -> Result<SessionSnapshot> {
        let body = SetSessionModePayload {
            mode_id: mode_id.to_string(),
        };
        let resp = self
            .http
            .post(format!("{}/api/sessions/{tab_id}/mode", self.base_url))
            .json(&body)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn update_session_collaboration(
        &self,
        tab_id: &str,
        collaboration: &CollaborationConfig,
    ) -> Result<SessionSnapshot> {
        let body = UpdateSessionCollaborationRequest {
            collaboration: collaboration.clone(),
        };
        let resp = self
            .http
            .put(format!(
                "{}/api/sessions/{tab_id}/collaboration",
                self.base_url
            ))
            .json(&body)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn send_prompt(&self, tab_id: &str, text: &str) -> Result<()> {
        let body = SendPromptRequest {
            text: text.to_string(),
        };
        let resp = self
            .http
            .post(format!("{}/api/sessions/{tab_id}/prompt", self.base_url))
            .json(&body)
            .send()
            .await?;
        let _: Value = Self::parse_json_or_error(resp).await?;
        Ok(())
    }

    pub async fn set_config_option(
        &self,
        tab_id: &str,
        req: &SetConfigOptionRequest,
    ) -> Result<Value> {
        let resp = self
            .http
            .post(format!("{}/api/sessions/{tab_id}/config", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn cancel_session(&self, tab_id: &str) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/sessions/{tab_id}/cancel", self.base_url))
            .send()
            .await?;
        let _: Value = Self::parse_json_or_error(resp).await?;
        Ok(())
    }

    pub async fn close_session(&self, tab_id: &str) -> Result<()> {
        let resp = self
            .http
            .delete(format!("{}/api/sessions/{tab_id}", self.base_url))
            .send()
            .await?;
        let _: Value = Self::parse_json_or_error(resp).await?;
        Ok(())
    }

    pub async fn resolve_permission(
        &self,
        request_id: &str,
        decision: &PermissionDecisionRequest,
    ) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/permissions/{request_id}", self.base_url))
            .json(decision)
            .send()
            .await?;
        let _: Value = Self::parse_json_or_error(resp).await?;
        Ok(())
    }

    pub async fn resolve_elicitation(
        &self,
        request_id: &str,
        decision: &ElicitationDecisionRequest,
    ) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/elicitations/{request_id}", self.base_url))
            .json(decision)
            .send()
            .await?;
        let _: Value = Self::parse_json_or_error(resp).await?;
        Ok(())
    }

    pub async fn check_project(&self, cwd: &Path) -> Result<ProjectCheckResponse> {
        let resp = self
            .http
            .get(format!("{}/api/projects/check", self.base_url))
            .query(&[("cwd", cwd.to_string_lossy().as_ref())])
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn browse_directory(
        &self,
        path: Option<&str>,
        show_hidden: bool,
    ) -> Result<FsBrowseResponse> {
        let mut req = self.http.get(format!("{}/api/fs/browse", self.base_url));
        let mut params = Vec::new();
        if let Some(p) = path
            && !p.trim().is_empty()
        {
            params.push(("path", p.trim().to_string()));
        }
        if show_hidden {
            params.push(("show_hidden", "true".to_string()));
        }
        if !params.is_empty() {
            req = req.query(&params);
        }
        let resp = req.send().await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn create_directory(&self, parent_path: &Path, name: &str) -> Result<String> {
        let body = FsMkdirRequest {
            parent_path: parent_path.to_path_buf(),
            name: name.to_string(),
        };
        let resp = self
            .http
            .post(format!("{}/api/fs/mkdir", self.base_url))
            .json(&body)
            .send()
            .await?;
        let v: Value = Self::parse_json_or_error(resp).await?;
        Ok(v.get("path")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_string())
    }

    pub async fn fetch_agent_history(
        &self,
        agent_id: &str,
        cwd: Option<&str>,
        cursor: Option<&str>,
    ) -> Result<ListHistoricalSessionsResponse> {
        let mut params = Vec::new();
        if let Some(c) = cwd
            && !c.trim().is_empty()
        {
            params.push(("cwd", c.trim().to_string()));
        }
        if let Some(cur) = cursor
            && !cur.trim().is_empty()
        {
            params.push(("cursor", cur.trim().to_string()));
        }
        let mut req = self
            .http
            .get(format!("{}/api/agents/{agent_id}/history", self.base_url));
        if !params.is_empty() {
            req = req.query(&params);
        }
        let resp = req.send().await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn load_historical_session(
        &self,
        req: &LoadHistoricalSessionRequest,
    ) -> Result<SessionSnapshot> {
        let resp = self
            .http
            .post(format!("{}/api/sessions/load", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn delete_historical_session(&self, agent_id: &str, session_id: &str) -> Result<()> {
        let resp = self
            .http
            .delete(format!(
                "{}/api/agents/{agent_id}/history/{session_id}",
                self.base_url
            ))
            .send()
            .await?;
        let _: Value = Self::parse_json_or_error(resp).await?;
        Ok(())
    }

    pub async fn fetch_turn_changes(&self, tab_id: &str) -> Result<SessionTurnChangesSummary> {
        let resp = self
            .http
            .get(format!("{}/api/sessions/{tab_id}/changes", self.base_url))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn refresh_turn_changes(&self, tab_id: &str) -> Result<SessionTurnChangesSummary> {
        let resp = self
            .http
            .post(format!(
                "{}/api/sessions/{tab_id}/changes/refresh",
                self.base_url
            ))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn fetch_turn_file_diff(
        &self,
        tab_id: &str,
        turn_id: &str,
        path: &str,
    ) -> Result<TurnFileDiffResponse> {
        let resp = self
            .http
            .get(format!(
                "{}/api/sessions/{tab_id}/changes/diff",
                self.base_url
            ))
            .query(&[("turn_id", turn_id), ("path", path)])
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn fetch_git_status(&self, tab_id: &str) -> Result<GitStatusResponse> {
        let resp = self
            .http
            .get(format!("{}/api/sessions/{tab_id}/git/status", self.base_url))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn fetch_git_file_diff(
        &self,
        tab_id: &str,
        path: &str,
        scope: GitDiffScope,
    ) -> Result<GitDiffDetailResponse> {
        let scope_str = match scope {
            GitDiffScope::Staged => "staged",
            GitDiffScope::Unstaged => "unstaged",
            GitDiffScope::Untracked => "untracked",
            GitDiffScope::Conflicted => "conflicted",
        };
        let resp = self
            .http
            .get(format!("{}/api/sessions/{tab_id}/git/diff", self.base_url))
            .query(&[("path", path), ("scope", scope_str)])
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn fetch_git_log(&self, tab_id: &str, limit: usize) -> Result<GitLogResponse> {
        let limit_s = limit.to_string();
        let resp = self
            .http
            .get(format!("{}/api/sessions/{tab_id}/git/log", self.base_url))
            .query(&[("limit", limit_s.as_str())])
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn fetch_git_commit_detail(
        &self,
        tab_id: &str,
        oid: &str,
    ) -> Result<GitCommitDetailResponse> {
        let resp = self
            .http
            .get(format!(
                "{}/api/sessions/{tab_id}/git/commits/{oid}",
                self.base_url
            ))
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }

    pub async fn fetch_git_commit_file_diff(
        &self,
        tab_id: &str,
        oid: &str,
        path: &str,
    ) -> Result<GitDiffDetailResponse> {
        let resp = self
            .http
            .get(format!(
                "{}/api/sessions/{tab_id}/git/commits/{oid}/diff",
                self.base_url
            ))
            .query(&[("path", path)])
            .send()
            .await?;
        Self::parse_json_or_error(resp).await
    }
}
