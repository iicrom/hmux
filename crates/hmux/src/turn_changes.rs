use crate::git_ops::{
    ComputedFileChange, MAX_DIFF_BYTES, MAX_SNAPSHOT_BYTES, build_unified_diff_from_texts,
    capture_workspace_tree, detect_language_for_path, diff_trees, find_git_root,
    truncate_utf8_bytes,
};
use crate::protocol::{
    ChangeSource, FileChangeStatus, SessionTurnChangesSummary, TurnChangeRecord, TurnChangeStatus,
    TurnFileChangeSummary, TurnFileDiffResponse, now_millis,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::sync::RwLock;

const LIVE_REFRESH_THROTTLE_MS: u64 = 800;
const PROMPT_PREVIEW_MAX_CHARS: usize = 160;
pub const CUMULATIVE_TURN_ID: &str = "cumulative";

/// Minimal pure-Rust SHA-256 for content-addressed blob deduplication (zero extra deps).
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

fn sanitize_key_component(raw: &str) -> String {
    let mut s = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
            s.push(ch);
        } else {
            s.push('_');
        }
    }
    if s.is_empty() {
        "unknown".to_string()
    } else if s.len() > 80 {
        let hash = sha256_hex(raw.as_bytes());
        format!("{}_{}", &s[..48], &hash[..16])
    } else {
        s
    }
}

fn make_prompt_preview(text: &str) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = single_line.chars().count();
    if count <= PROMPT_PREVIEW_MAX_CHARS {
        single_line
    } else {
        let mut s: String = single_line.chars().take(PROMPT_PREVIEW_MAX_CHARS).collect();
        s.push('…');
        s
    }
}

fn normalize_tool_file_path(raw: &str, cwd: &Path, repo_root: Option<&Path>) -> String {
    let trimmed = raw.trim();
    let p = Path::new(trimmed);
    if p.is_absolute() {
        if let Some(root) = repo_root
            && let Ok(rel) = p.strip_prefix(root)
        {
            return rel.to_string_lossy().replace('\\', "/");
        }
        if let Ok(rel) = p.strip_prefix(cwd) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    trimmed.replace('\\', "/").trim_start_matches("./").to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredFileChange {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub additions: usize,
    pub deletions: usize,
    #[serde(default)]
    pub is_binary: bool,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub snapshot_truncated: bool,
    pub source: ChangeSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_blob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_blob: Option<String>,
}

impl StoredFileChange {
    fn to_summary(&self) -> TurnFileChangeSummary {
        TurnFileChangeSummary {
            path: self.path.clone(),
            old_path: self.old_path.clone(),
            status: self.status,
            additions: self.additions,
            deletions: self.deletions,
            is_binary: self.is_binary,
            truncated: self.truncated,
            has_snapshot: self.snapshot_blob.is_some(),
            source: self.source,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct AcpAccumulatedFile {
    path: String,
    first_old_text: Option<String>,
    has_first_old: bool,
    latest_new_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredTurn {
    pub turn_id: String,
    pub turn_index: u32,
    pub prompt_preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_id: Option<String>,
    pub status: TurnChangeStatus,
    pub source: ChangeSource,
    pub started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_tree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_tree: Option<String>,
    #[serde(default)]
    pub files: Vec<StoredFileChange>,
    pub total_additions: usize,
    pub total_deletions: usize,
    #[serde(skip)]
    pub acp_files: HashMap<String, AcpAccumulatedFile>,
}

impl StoredTurn {
    fn to_record(&self) -> TurnChangeRecord {
        TurnChangeRecord {
            turn_id: self.turn_id.clone(),
            turn_index: self.turn_index,
            prompt_preview: self.prompt_preview.clone(),
            user_message_id: self.user_message_id.clone(),
            status: self.status,
            source: self.source,
            started_at: self.started_at,
            ended_at: self.ended_at,
            files: self.files.iter().map(StoredFileChange::to_summary).collect(),
            total_additions: self.total_additions,
            total_deletions: self.total_deletions,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedSessionChanges {
    pub version: u32,
    pub agent_id: String,
    pub acp_session_id: String,
    pub cwd: PathBuf,
    pub is_git_repo: bool,
    pub tracking_mode: ChangeSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_before_tree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_after_tree: Option<String>,
    #[serde(default)]
    pub turns: Vec<StoredTurn>,
    #[serde(default)]
    pub cumulative_files: Vec<StoredFileChange>,
    pub cumulative_additions: usize,
    pub cumulative_deletions: usize,
    pub updated_at: u64,
}

#[derive(Debug, Clone)]
struct TabChangesState {
    tab_id: String,
    agent_id: String,
    acp_session_id: Option<String>,
    cwd: PathBuf,
    repo_root: Option<PathBuf>,
    depth: u8,
    tracking_mode: ChangeSource,
    loaded_from_disk: bool,
    first_before_tree: Option<String>,
    latest_after_tree: Option<String>,
    turns: Vec<StoredTurn>,
    cumulative_files: Vec<StoredFileChange>,
    cumulative_additions: usize,
    cumulative_deletions: usize,
    updated_at: u64,
    last_live_refresh_ms: u64,
    acp_cumulative: HashMap<String, AcpAccumulatedFile>,
    seen_tool_diff_fingerprints: HashMap<String, String>,
}

impl TabChangesState {
    fn to_summary(&self) -> SessionTurnChangesSummary {
        SessionTurnChangesSummary {
            tab_id: self.tab_id.clone(),
            is_git_repo: self.repo_root.is_some(),
            tracking_mode: self.tracking_mode,
            turns: self.turns.iter().map(StoredTurn::to_record).collect(),
            cumulative_files: self
                .cumulative_files
                .iter()
                .map(StoredFileChange::to_summary)
                .collect(),
            cumulative_additions: self.cumulative_additions,
            cumulative_deletions: self.cumulative_deletions,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AcpUpdateOutcome {
    pub updated_summary: Option<SessionTurnChangesSummary>,
    pub should_live_refresh: bool,
}

pub struct TurnChangesManager {
    storage_root: RwLock<PathBuf>,
    tabs: RwLock<HashMap<String, TabChangesState>>,
    blob_cache: RwLock<HashMap<String, String>>,
}

impl TurnChangesManager {
    pub fn new(runtime_dir: PathBuf) -> Self {
        Self {
            storage_root: RwLock::new(runtime_dir.join("turn-changes")),
            tabs: RwLock::new(HashMap::new()),
            blob_cache: RwLock::new(HashMap::new()),
        }
    }

    pub async fn set_runtime_dir(&self, runtime_dir: PathBuf) {
        let mut root = self.storage_root.write().await;
        *root = runtime_dir.join("turn-changes");
    }

    async fn session_meta_path(&self, agent_id: &str, acp_session_id: &str) -> PathBuf {
        let root = self.storage_root.read().await.clone();
        let key = format!(
            "{}__{}.json",
            sanitize_key_component(agent_id),
            sanitize_key_component(acp_session_id)
        );
        root.join("sessions").join(key)
    }

    async fn store_blob(&self, text: &str) -> Result<String> {
        let hash = sha256_hex(text.as_bytes());
        {
            let mut cache = self.blob_cache.write().await;
            if cache.len() > 256 {
                cache.clear();
            }
            cache.insert(hash.clone(), text.to_string());
        }
        let root = self.storage_root.read().await.clone();
        let dir = root.join("blobs").join(&hash[..2]);
        let path = dir.join(&hash);
        if !path.exists() {
            tokio::fs::create_dir_all(&dir).await?;
            let tmp = dir.join(format!("{hash}.{}.tmp", uuid::Uuid::new_v4()));
            tokio::fs::write(&tmp, text.as_bytes()).await?;
            let _ = tokio::fs::rename(&tmp, &path).await;
        }
        Ok(hash)
    }

    async fn read_blob(&self, hash: &str) -> Option<String> {
        if let Some(cached) = self.blob_cache.read().await.get(hash).cloned() {
            return Some(cached);
        }
        if hash.len() < 4 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let root = self.storage_root.read().await.clone();
        let path = root.join("blobs").join(&hash[..2]).join(hash);
        let text = tokio::fs::read_to_string(&path).await.ok()?;
        let mut cache = self.blob_cache.write().await;
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(hash.to_string(), text.clone());
        Some(text)
    }

    async fn persist_state(&self, state: &TabChangesState) {
        let Some(acp_session_id) = state.acp_session_id.as_deref() else {
            return;
        };
        if state.depth > 0 {
            // Sub-agents are ephemeral; root sessions carry the persisted workspace history.
            return;
        }
        let path = self.session_meta_path(&state.agent_id, acp_session_id).await;
        if let Some(parent) = path.parent()
            && let Err(err) = tokio::fs::create_dir_all(parent).await
        {
            tracing::warn!("Failed to create turn-changes dir: {err}");
            return;
        }
        let persisted = PersistedSessionChanges {
            version: 1,
            agent_id: state.agent_id.clone(),
            acp_session_id: acp_session_id.to_string(),
            cwd: state.cwd.clone(),
            is_git_repo: state.repo_root.is_some(),
            tracking_mode: state.tracking_mode,
            first_before_tree: state.first_before_tree.clone(),
            latest_after_tree: state.latest_after_tree.clone(),
            turns: state.turns.clone(),
            cumulative_files: state.cumulative_files.clone(),
            cumulative_additions: state.cumulative_additions,
            cumulative_deletions: state.cumulative_deletions,
            updated_at: state.updated_at,
        };
        let Ok(bytes) = serde_json::to_vec_pretty(&persisted) else {
            return;
        };
        let tmp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
        if tokio::fs::write(&tmp, &bytes).await.is_ok() {
            let _ = tokio::fs::rename(&tmp, &path).await;
        }
    }

    async fn load_persisted(
        &self,
        agent_id: &str,
        acp_session_id: &str,
    ) -> Option<PersistedSessionChanges> {
        let path = self.session_meta_path(agent_id, acp_session_id).await;
        let bytes = tokio::fs::read(&path).await.ok()?;
        serde_json::from_slice::<PersistedSessionChanges>(&bytes).ok()
    }

    pub async fn delete_persisted_session(&self, agent_id: &str, acp_session_id: &str) {
        let path = self.session_meta_path(agent_id, acp_session_id).await;
        let _ = tokio::fs::remove_file(&path).await;
    }

    async fn materialize_computed_files(
        &self,
        computed: Vec<ComputedFileChange>,
        source: ChangeSource,
    ) -> (Vec<StoredFileChange>, usize, usize) {
        let mut stored = Vec::with_capacity(computed.len());
        let mut total_add = 0usize;
        let mut total_del = 0usize;
        for c in computed {
            total_add += c.additions;
            total_del += c.deletions;
            let diff_blob = if !c.unified_diff.is_empty() {
                self.store_blob(&c.unified_diff).await.ok()
            } else {
                None
            };
            let snapshot_blob = if let Some(ref snap) = c.snapshot_text {
                self.store_blob(snap).await.ok()
            } else {
                None
            };
            stored.push(StoredFileChange {
                path: c.path,
                old_path: c.old_path,
                status: c.status,
                additions: c.additions,
                deletions: c.deletions,
                is_binary: c.is_binary,
                truncated: c.truncated,
                snapshot_truncated: c.snapshot_truncated,
                source,
                diff_blob,
                snapshot_blob,
            });
        }
        (stored, total_add, total_del)
    }

    async fn materialize_acp_files(
        &self,
        map: &HashMap<String, AcpAccumulatedFile>,
    ) -> (Vec<StoredFileChange>, usize, usize) {
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort();
        let mut stored = Vec::with_capacity(keys.len());
        let mut total_add = 0usize;
        let mut total_del = 0usize;
        for k in keys {
            let acc = &map[k];
            let old_opt = if acc.has_first_old {
                acc.first_old_text.as_deref()
            } else {
                None
            };
            let (raw_diff, adds, dels) =
                build_unified_diff_from_texts(&acc.path, old_opt, &acc.latest_new_text);
            let (capped_diff, diff_trunc) = truncate_utf8_bytes(&raw_diff, MAX_DIFF_BYTES);
            let (capped_snap, snap_trunc) =
                truncate_utf8_bytes(&acc.latest_new_text, MAX_SNAPSHOT_BYTES);
            let status = if old_opt.is_none() {
                FileChangeStatus::Added
            } else {
                FileChangeStatus::Modified
            };
            let diff_blob = if !capped_diff.is_empty() {
                self.store_blob(&capped_diff).await.ok()
            } else {
                None
            };
            let snapshot_blob = self.store_blob(&capped_snap).await.ok();
            total_add += adds;
            total_del += dels;
            stored.push(StoredFileChange {
                path: acc.path.clone(),
                old_path: None,
                status,
                additions: adds,
                deletions: dels,
                is_binary: false,
                truncated: diff_trunc,
                snapshot_truncated: snap_trunc,
                source: ChangeSource::AcpToolCall,
                diff_blob,
                snapshot_blob,
            });
        }
        (stored, total_add, total_del)
    }

    pub async fn register_session(
        &self,
        tab_id: &str,
        agent_id: &str,
        cwd: PathBuf,
        depth: u8,
        acp_session_id: Option<String>,
    ) -> SessionTurnChangesSummary {
        let repo_root = find_git_root(&cwd).await;
        let tracking_mode = if depth == 0 && repo_root.is_some() {
            ChangeSource::GitSnapshot
        } else {
            ChangeSource::AcpToolCall
        };

        let mut state = TabChangesState {
            tab_id: tab_id.to_string(),
            agent_id: agent_id.to_string(),
            acp_session_id: acp_session_id.clone(),
            cwd,
            repo_root,
            depth,
            tracking_mode,
            loaded_from_disk: false,
            first_before_tree: None,
            latest_after_tree: None,
            turns: Vec::new(),
            cumulative_files: Vec::new(),
            cumulative_additions: 0,
            cumulative_deletions: 0,
            updated_at: now_millis(),
            last_live_refresh_ms: 0,
            acp_cumulative: HashMap::new(),
            seen_tool_diff_fingerprints: HashMap::new(),
        };

        if depth == 0
            && let Some(sid) = acp_session_id.as_deref()
            && let Some(persisted) = self.load_persisted(agent_id, sid).await
        {
            apply_persisted(&mut state, persisted);
        }

        let summary = state.to_summary();
        self.tabs.write().await.insert(tab_id.to_string(), state);
        summary
    }

    pub async fn on_session_initialized(
        &self,
        tab_id: &str,
        agent_id: &str,
        acp_session_id: &str,
    ) -> Option<SessionTurnChangesSummary> {
        let persisted = self.load_persisted(agent_id, acp_session_id).await;
        let mut tabs = self.tabs.write().await;
        let state = tabs.get_mut(tab_id)?;
        state.acp_session_id = Some(acp_session_id.to_string());
        if state.depth == 0
            && !state.loaded_from_disk
            && let Some(p) = persisted
        {
            apply_persisted(state, p);
            return Some(state.to_summary());
        }
        // If turns already occurred before initialization completed, persist now.
        if !state.turns.is_empty() {
            let snapshot = state.clone();
            drop(tabs);
            self.persist_state(&snapshot).await;
            return Some(snapshot.to_summary());
        }
        None
    }

    pub async fn begin_turn(
        &self,
        tab_id: &str,
        prompt_text: &str,
        user_message_id: Option<String>,
    ) -> Option<SessionTurnChangesSummary> {
        let (repo_root, tracking_mode) = {
            let tabs = self.tabs.read().await;
            let st = tabs.get(tab_id)?;
            (st.repo_root.clone(), st.tracking_mode)
        };

        let before_tree = if tracking_mode == ChangeSource::GitSnapshot {
            if let Some(root) = repo_root.as_deref() {
                capture_workspace_tree(root).await.ok()
            } else {
                None
            }
        } else {
            None
        };

        let (summary, snapshot_to_persist) = {
            let mut tabs = self.tabs.write().await;
            let state = tabs.get_mut(tab_id)?;
            // Mark any previous lingering running turn as completed cleanly.
            if let Some(prev) = state.turns.last_mut()
                && prev.status == TurnChangeStatus::Running
            {
                prev.status = TurnChangeStatus::Completed;
                prev.ended_at = Some(now_millis());
            }

            if state.first_before_tree.is_none() && before_tree.is_some() {
                state.first_before_tree = before_tree.clone();
            }

            let effective_source = if before_tree.is_some() {
                ChangeSource::GitSnapshot
            } else {
                ChangeSource::AcpToolCall
            };
            let now = now_millis();
            let turn_index = (state.turns.len() as u32) + 1;
            let turn_id = format!("turn-{turn_index}-{}", uuid::Uuid::new_v4());
            state.turns.push(StoredTurn {
                turn_id,
                turn_index,
                prompt_preview: make_prompt_preview(prompt_text),
                user_message_id,
                status: TurnChangeStatus::Running,
                source: effective_source,
                started_at: now,
                ended_at: None,
                before_tree,
                after_tree: None,
                files: Vec::new(),
                total_additions: 0,
                total_deletions: 0,
                acp_files: HashMap::new(),
            });
            state.updated_at = now;
            (state.to_summary(), state.clone())
        };

        self.persist_state(&snapshot_to_persist).await;
        Some(summary)
    }

    pub async fn on_acp_session_update(
        &self,
        tab_id: &str,
        raw_json: &Value,
    ) -> AcpUpdateOutcome {
        let Some(update) = raw_json.get("update") else {
            return AcpUpdateOutcome {
                updated_summary: None,
                should_live_refresh: false,
            };
        };
        let Some(kind) = update.get("sessionUpdate").and_then(Value::as_str) else {
            return AcpUpdateOutcome {
                updated_summary: None,
                should_live_refresh: false,
            };
        };

        // Handle historical `user_message_chunk` replay when no persisted disk record was loaded.
        if kind == "user_message_chunk" {
            let is_local_prompt = update
                .get("_hmuxLocalPrompt")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if is_local_prompt {
                return AcpUpdateOutcome {
                    updated_summary: None,
                    should_live_refresh: false,
                };
            }
            let text = update
                .get("content")
                .and_then(|c| c.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if text.is_empty() {
                return AcpUpdateOutcome {
                    updated_summary: None,
                    should_live_refresh: false,
                };
            }
            let msg_id = update
                .get("messageId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let mut tabs = self.tabs.write().await;
            let Some(state) = tabs.get_mut(tab_id) else {
                return AcpUpdateOutcome {
                    updated_summary: None,
                    should_live_refresh: false,
                };
            };
            // Do not duplicate turns if we already loaded persisted Git turns from disk or have a running turn.
            if state.loaded_from_disk {
                return AcpUpdateOutcome {
                    updated_summary: None,
                    should_live_refresh: false,
                };
            }
            let has_running = state
                .turns
                .last()
                .is_some_and(|t| t.status == TurnChangeStatus::Running);
            if has_running {
                return AcpUpdateOutcome {
                    updated_summary: None,
                    should_live_refresh: false,
                };
            }
            // Merge consecutive chunks with same messageId or open a new historical replay turn.
            if let Some(last) = state.turns.last_mut()
                && last.source == ChangeSource::AcpToolCall
                && last.files.is_empty()
                && ((last.user_message_id.is_some() && last.user_message_id == msg_id)
                    || (last.user_message_id.is_none() && msg_id.is_none()))
            {
                let combined = format!("{}{}", last.prompt_preview, text);
                last.prompt_preview = make_prompt_preview(&combined);
                return AcpUpdateOutcome {
                    updated_summary: None,
                    should_live_refresh: false,
                };
            }
            let now = now_millis();
            let turn_index = (state.turns.len() as u32) + 1;
            state.turns.push(StoredTurn {
                turn_id: format!("replay-turn-{turn_index}"),
                turn_index,
                prompt_preview: make_prompt_preview(text),
                user_message_id: msg_id,
                status: TurnChangeStatus::Completed,
                source: ChangeSource::AcpToolCall,
                started_at: now,
                ended_at: Some(now),
                before_tree: None,
                after_tree: None,
                files: Vec::new(),
                total_additions: 0,
                total_deletions: 0,
                acp_files: HashMap::new(),
            });
            return AcpUpdateOutcome {
                updated_summary: None,
                should_live_refresh: false,
            };
        }

        if kind != "tool_call" && kind != "tool_call_update" {
            return AcpUpdateOutcome {
                updated_summary: None,
                should_live_refresh: false,
            };
        }

        // Check if this tool event indicates a file-modifying tool completed (live refresh hint for Git mode).
        let tool_status = update.get("status").and_then(Value::as_str).unwrap_or("");
        let tool_kind = update
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let tool_title = update
            .get("title")
            .and_then(Value::as_str)
            .or_else(|| update.get("name").and_then(Value::as_str))
            .unwrap_or("")
            .to_ascii_lowercase();
        let tool_call_id = update
            .get("toolCallId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let diff_items = extract_acp_diff_items(update);
        let looks_like_mutating_tool = !diff_items.is_empty()
            || matches!(
                tool_kind.as_str(),
                "edit" | "write" | "delete" | "execute" | "shell" | "terminal"
            )
            || tool_title.contains("edit")
            || tool_title.contains("write")
            || tool_title.contains("patch")
            || tool_title.contains("bash")
            || tool_title.contains("shell")
            || tool_title.contains("command")
            || tool_title.contains("create")
            || tool_title.contains("delete")
            || tool_title.contains("delegate_task");

        let mut should_live_refresh = false;
        let mut acp_turn_to_materialize: Option<(
            usize,
            HashMap<String, AcpAccumulatedFile>,
            HashMap<String, AcpAccumulatedFile>,
        )> = None;

        {
            let mut tabs = self.tabs.write().await;
            let Some(state) = tabs.get_mut(tab_id) else {
                return AcpUpdateOutcome {
                    updated_summary: None,
                    should_live_refresh: false,
                };
            };

            let active_is_git = state.turns.last().is_some_and(|t| {
                t.status == TurnChangeStatus::Running && t.source == ChangeSource::GitSnapshot
            });

            if active_is_git {
                if (tool_status == "completed" || !diff_items.is_empty())
                    && looks_like_mutating_tool
                {
                    let now = now_millis();
                    if now.saturating_sub(state.last_live_refresh_ms) >= LIVE_REFRESH_THROTTLE_MS {
                        state.last_live_refresh_ms = now;
                        should_live_refresh = true;
                    }
                }
            } else if !diff_items.is_empty() && !state.loaded_from_disk {
                // ACP fallback / sub-agent mode: merge diff items into the latest turn (or create turn 1).
                let cwd = state.cwd.clone();
                let repo_root = state.repo_root.clone();
                if state.turns.is_empty() {
                    let now = now_millis();
                    state.turns.push(StoredTurn {
                        turn_id: format!("turn-1-{}", uuid::Uuid::new_v4()),
                        turn_index: 1,
                        prompt_preview: "会话轮次 #1".to_string(),
                        user_message_id: None,
                        status: TurnChangeStatus::Running,
                        source: ChangeSource::AcpToolCall,
                        started_at: now,
                        ended_at: None,
                        before_tree: None,
                        after_tree: None,
                        files: Vec::new(),
                        total_additions: 0,
                        total_deletions: 0,
                        acp_files: HashMap::new(),
                    });
                }

                let mut any_new = false;
                let last_idx = state.turns.len() - 1;
                for (item_idx, (raw_path, old_text, new_text)) in diff_items.into_iter().enumerate()
                {
                    let norm_path =
                        normalize_tool_file_path(&raw_path, &cwd, repo_root.as_deref());
                    let fp_key = format!("{tool_call_id}:{item_idx}:{norm_path}");
                    let fp_val = sha256_hex(
                        format!("{}\0{}", old_text.as_deref().unwrap_or(""), new_text).as_bytes(),
                    );
                    if state.seen_tool_diff_fingerprints.get(&fp_key) == Some(&fp_val) {
                        continue;
                    }
                    state.seen_tool_diff_fingerprints.insert(fp_key, fp_val);
                    any_new = true;

                    let turn_entry = state.turns[last_idx]
                        .acp_files
                        .entry(norm_path.clone())
                        .or_insert_with(|| AcpAccumulatedFile {
                            path: norm_path.clone(),
                            first_old_text: old_text.clone(),
                            has_first_old: old_text.is_some(),
                            latest_new_text: new_text.clone(),
                        });
                    turn_entry.latest_new_text = new_text.clone();

                    let cum_entry = state
                        .acp_cumulative
                        .entry(norm_path.clone())
                        .or_insert_with(|| AcpAccumulatedFile {
                            path: norm_path,
                            first_old_text: old_text.clone(),
                            has_first_old: old_text.is_some(),
                            latest_new_text: new_text.clone(),
                        });
                    cum_entry.latest_new_text = new_text;
                }

                if any_new {
                    acp_turn_to_materialize = Some((
                        last_idx,
                        state.turns[last_idx].acp_files.clone(),
                        state.acp_cumulative.clone(),
                    ));
                }
            }
        }

        if let Some((turn_idx, turn_map, cum_map)) = acp_turn_to_materialize {
            let (turn_files, turn_add, turn_del) = self.materialize_acp_files(&turn_map).await;
            let (cum_files, cum_add, cum_del) = self.materialize_acp_files(&cum_map).await;

            let (summary, snap_to_persist) = {
                let mut tabs = self.tabs.write().await;
                let Some(state) = tabs.get_mut(tab_id) else {
                    return AcpUpdateOutcome {
                        updated_summary: None,
                        should_live_refresh,
                    };
                };
                if let Some(turn) = state.turns.get_mut(turn_idx) {
                    turn.files = turn_files;
                    turn.total_additions = turn_add;
                    turn.total_deletions = turn_del;
                }
                state.cumulative_files = cum_files;
                state.cumulative_additions = cum_add;
                state.cumulative_deletions = cum_del;
                state.updated_at = now_millis();
                (state.to_summary(), state.clone())
            };
            self.persist_state(&snap_to_persist).await;
            return AcpUpdateOutcome {
                updated_summary: Some(summary),
                should_live_refresh,
            };
        }

        AcpUpdateOutcome {
            updated_summary: None,
            should_live_refresh,
        }
    }

    pub async fn refresh_running_turn(&self, tab_id: &str) -> Option<SessionTurnChangesSummary> {
        let (repo_root, before_tree, first_before_tree, turn_id) = {
            let tabs = self.tabs.read().await;
            let state = tabs.get(tab_id)?;
            let root = state.repo_root.clone()?;
            let turn = state.turns.last()?;
            if turn.source != ChangeSource::GitSnapshot {
                return Some(state.to_summary());
            }
            let b_tree = turn.before_tree.clone()?;
            let fb_tree = state
                .first_before_tree
                .clone()
                .unwrap_or_else(|| b_tree.clone());
            (root, b_tree, fb_tree, turn.turn_id.clone())
        };

        let current_tree = capture_workspace_tree(&repo_root).await.ok()?;
        let turn_computed = diff_trees(&repo_root, &before_tree, &current_tree)
            .await
            .ok()?;
        let cum_computed = if first_before_tree == before_tree {
            turn_computed.clone()
        } else {
            diff_trees(&repo_root, &first_before_tree, &current_tree)
                .await
                .unwrap_or_else(|_| turn_computed.clone())
        };

        let (turn_files, turn_add, turn_del) = self
            .materialize_computed_files(turn_computed, ChangeSource::GitSnapshot)
            .await;
        let (cum_files, cum_add, cum_del) = self
            .materialize_computed_files(cum_computed, ChangeSource::GitSnapshot)
            .await;

        let mut tabs = self.tabs.write().await;
        let state = tabs.get_mut(tab_id)?;
        if let Some(turn) = state.turns.iter_mut().rev().find(|t| t.turn_id == turn_id) {
            turn.after_tree = Some(current_tree.clone());
            turn.files = turn_files;
            turn.total_additions = turn_add;
            turn.total_deletions = turn_del;
        }
        state.latest_after_tree = Some(current_tree);
        state.cumulative_files = cum_files;
        state.cumulative_additions = cum_add;
        state.cumulative_deletions = cum_del;
        state.updated_at = now_millis();
        Some(state.to_summary())
    }

    pub async fn finish_turn(
        &self,
        tab_id: &str,
        final_status: TurnChangeStatus,
    ) -> Option<SessionTurnChangesSummary> {
        let git_ctx = {
            let tabs = self.tabs.read().await;
            let state = tabs.get(tab_id)?;
            let turn = state.turns.last()?;
            if turn.status != TurnChangeStatus::Running {
                return None;
            }
            if turn.source == ChangeSource::GitSnapshot {
                let root = state.repo_root.clone();
                let b_tree = turn.before_tree.clone();
                let fb_tree = state.first_before_tree.clone().or_else(|| b_tree.clone());
                Some((root, b_tree, fb_tree, turn.turn_id.clone()))
            } else {
                Some((None, None, None, turn.turn_id.clone()))
            }
        }?;

        let (repo_root, before_tree, first_before_tree, turn_id) = git_ctx;

        if let (Some(root), Some(b_tree)) = (repo_root, before_tree)
            && let Ok(after_tree) = capture_workspace_tree(&root).await
            && let Ok(turn_computed) = diff_trees(&root, &b_tree, &after_tree).await
        {
            let fb_tree = first_before_tree.unwrap_or_else(|| b_tree.clone());
            let cum_computed = if fb_tree == b_tree {
                turn_computed.clone()
            } else {
                diff_trees(&root, &fb_tree, &after_tree)
                    .await
                    .unwrap_or_else(|_| turn_computed.clone())
            };
            let (turn_files, turn_add, turn_del) = self
                .materialize_computed_files(turn_computed, ChangeSource::GitSnapshot)
                .await;
            let (cum_files, cum_add, cum_del) = self
                .materialize_computed_files(cum_computed, ChangeSource::GitSnapshot)
                .await;

            let (summary, snap_to_persist) = {
                let mut tabs = self.tabs.write().await;
                let state = tabs.get_mut(tab_id)?;
                let now = now_millis();
                if let Some(turn) = state.turns.iter_mut().rev().find(|t| t.turn_id == turn_id) {
                    turn.status = final_status;
                    turn.ended_at = Some(now);
                    turn.after_tree = Some(after_tree.clone());
                    turn.files = turn_files;
                    turn.total_additions = turn_add;
                    turn.total_deletions = turn_del;
                }
                state.latest_after_tree = Some(after_tree);
                state.cumulative_files = cum_files;
                state.cumulative_additions = cum_add;
                state.cumulative_deletions = cum_del;
                state.updated_at = now;
                (state.to_summary(), state.clone())
            };
            self.persist_state(&snap_to_persist).await;
            return Some(summary);
        }

        // ACP-only mode or git snapshot unavailable: just finalize status & persist.
        let (summary, snap_to_persist) = {
            let mut tabs = self.tabs.write().await;
            let state = tabs.get_mut(tab_id)?;
            let now = now_millis();
            if let Some(turn) = state.turns.iter_mut().rev().find(|t| t.turn_id == turn_id) {
                turn.status = final_status;
                turn.ended_at = Some(now);
            }
            state.updated_at = now;
            (state.to_summary(), state.clone())
        };
        self.persist_state(&snap_to_persist).await;
        Some(summary)
    }

    pub async fn get_summary(&self, tab_id: &str) -> Option<SessionTurnChangesSummary> {
        self.tabs
            .read()
            .await
            .get(tab_id)
            .map(TabChangesState::to_summary)
    }

    pub async fn get_file_diff(
        &self,
        tab_id: &str,
        turn_id: &str,
        path: &str,
    ) -> Result<TurnFileDiffResponse> {
        let stored_file = {
            let tabs = self.tabs.read().await;
            let state = tabs
                .get(tab_id)
                .with_context(|| format!("No change state tracked for session '{tab_id}'"))?;
            let list: &[StoredFileChange] = if turn_id == CUMULATIVE_TURN_ID {
                &state.cumulative_files
            } else {
                let turn = state
                    .turns
                    .iter()
                    .find(|t| t.turn_id == turn_id)
                    .with_context(|| format!("Turn '{turn_id}' not found"))?;
                &turn.files
            };
            list.iter()
                .find(|f| f.path == path)
                .cloned()
                .with_context(|| format!("File '{path}' not found in turn '{turn_id}'"))?
        };

        let unified_diff = match stored_file.diff_blob.as_deref() {
            Some(hash) => self.read_blob(hash).await.unwrap_or_default(),
            None => String::new(),
        };
        let snapshot_text = match stored_file.snapshot_blob.as_deref() {
            Some(hash) => self.read_blob(hash).await,
            None => None,
        };

        Ok(TurnFileDiffResponse {
            turn_id: turn_id.to_string(),
            path: stored_file.path.clone(),
            old_path: stored_file.old_path,
            status: stored_file.status,
            additions: stored_file.additions,
            deletions: stored_file.deletions,
            is_binary: stored_file.is_binary,
            truncated: stored_file.truncated,
            language: detect_language_for_path(&stored_file.path),
            unified_diff,
            snapshot_text,
            snapshot_truncated: stored_file.snapshot_truncated,
            source: stored_file.source,
        })
    }

    pub async fn remove_tab(&self, tab_id: &str) {
        self.tabs.write().await.remove(tab_id);
    }

    pub async fn cleanup_if_empty_or_stale(&self, _tab_id: &str) -> Result<()> {
        // Reserved hook for future retention policies; persistence stays intact on disk.
        Ok(())
    }
}

fn apply_persisted(state: &mut TabChangesState, p: PersistedSessionChanges) {
    state.loaded_from_disk = true;
    state.first_before_tree = p.first_before_tree;
    state.latest_after_tree = p.latest_after_tree;
    state.turns = p.turns;
    // Any turn left "running" before an unexpected daemon restart becomes completed.
    for t in &mut state.turns {
        if t.status == TurnChangeStatus::Running {
            t.status = TurnChangeStatus::Completed;
            if t.ended_at.is_none() {
                t.ended_at = Some(p.updated_at);
            }
        }
    }
    state.cumulative_files = p.cumulative_files;
    state.cumulative_additions = p.cumulative_additions;
    state.cumulative_deletions = p.cumulative_deletions;
    state.updated_at = p.updated_at;
}

fn extract_acp_diff_items(update: &Value) -> Vec<(String, Option<String>, String)> {
    let mut out = Vec::new();
    let Some(items) = update.get("content").and_then(Value::as_array) else {
        return out;
    };
    for item in items {
        if item.get("type").and_then(Value::as_str) != Some("diff") {
            continue;
        }
        let Some(path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(new_text) = item.get("newText").and_then(Value::as_str) else {
            continue;
        };
        let old_text = item
            .get("oldText")
            .and_then(Value::as_str)
            .map(str::to_string);
        out.push((path.to_string(), old_text, new_text.to_string()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::process::Command as StdCommand;

    fn git_sync(dir: &Path, args: &[&str]) {
        let st = StdCommand::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "Hmux Test")
            .env("GIT_AUTHOR_EMAIL", "test@hmux.local")
            .env("GIT_COMMITTER_NAME", "Hmux Test")
            .env("GIT_COMMITTER_EMAIL", "test@hmux.local")
            .status()
            .expect("spawn git");
        assert!(st.success(), "git {:?} failed", args);
    }

    #[tokio::test]
    async fn git_turn_tracking_and_disk_persistence_roundtrip() {
        let repo_tmp = tempfile::tempdir().unwrap();
        let store_tmp = tempfile::tempdir().unwrap();
        let dir = repo_tmp.path();

        git_sync(dir, &["init", "-b", "main"]);
        std::fs::write(dir.join("app.txt"), "v1\n").unwrap();
        git_sync(dir, &["add", "app.txt"]);
        git_sync(dir, &["commit", "-m", "init"]);

        let mgr = TurnChangesManager::new(store_tmp.path().to_path_buf());
        mgr.register_session("tab-1", "claude", dir.to_path_buf(), 0, Some("sid-1".into()))
            .await;

        // Turn 1: modify app.txt
        mgr.begin_turn("tab-1", "Update app to v2", Some("msg-1".into()))
            .await;
        std::fs::write(dir.join("app.txt"), "v1\nv2\n").unwrap();
        let s1 = mgr
            .finish_turn("tab-1", TurnChangeStatus::Completed)
            .await
            .unwrap();
        assert_eq!(s1.turns.len(), 1);
        assert_eq!(s1.turns[0].files.len(), 1);
        assert_eq!(s1.turns[0].files[0].path, "app.txt");
        assert_eq!(s1.turns[0].total_additions, 1);

        // Turn 2: add another file & modify app.txt again
        mgr.begin_turn("tab-1", "Add helper.rs", Some("msg-2".into()))
            .await;
        std::fs::write(dir.join("app.txt"), "v1\nv2\nv3\n").unwrap();
        std::fs::write(dir.join("helper.rs"), "pub fn ok() -> bool { true }\n").unwrap();
        let s2 = mgr
            .finish_turn("tab-1", TurnChangeStatus::Completed)
            .await
            .unwrap();
        assert_eq!(s2.turns.len(), 2);
        assert_eq!(s2.cumulative_files.len(), 2);
        assert_eq!(s2.cumulative_additions, 3);

        // Simulate daemon restart: new TurnChangesManager reading from same disk dir
        let mgr2 = TurnChangesManager::new(store_tmp.path().to_path_buf());
        let restored = mgr2
            .register_session("tab-reloaded", "claude", dir.to_path_buf(), 0, Some("sid-1".into()))
            .await;
        assert_eq!(restored.turns.len(), 2);
        assert_eq!(restored.cumulative_files.len(), 2);

        let t1_diff = mgr2
            .get_file_diff("tab-reloaded", &restored.turns[0].turn_id, "app.txt")
            .await
            .unwrap();
        assert!(t1_diff.unified_diff.contains("+v2"));
        assert_eq!(t1_diff.snapshot_text.as_deref(), Some("v1\nv2\n"));

        let cum_diff = mgr2
            .get_file_diff("tab-reloaded", CUMULATIVE_TURN_ID, "app.txt")
            .await
            .unwrap();
        assert!(cum_diff.unified_diff.contains("+v2"));
        assert!(cum_diff.unified_diff.contains("+v3"));
        assert_eq!(cum_diff.snapshot_text.as_deref(), Some("v1\nv2\nv3\n"));
    }

    #[tokio::test]
    async fn subagent_uses_acp_tool_call_diff_fallback() {
        let dir_tmp = tempfile::tempdir().unwrap();
        let store_tmp = tempfile::tempdir().unwrap();
        let mgr = TurnChangesManager::new(store_tmp.path().to_path_buf());
        mgr.register_session("sub-1", "codex", dir_tmp.path().to_path_buf(), 1, None)
            .await;
        mgr.begin_turn("sub-1", "Fix typo", None).await;

        let out = mgr
            .on_acp_session_update(
                "sub-1",
                &json!({
                    "update": {
                        "sessionUpdate": "tool_call_update",
                        "toolCallId": "tc-1",
                        "status": "completed",
                        "content": [{
                            "type": "diff",
                            "path": "src/main.rs",
                            "oldText": "let x = 1;\n",
                            "newText": "let x = 2;\n"
                        }]
                    }
                }),
            )
            .await;
        let summary = out.updated_summary.expect("expected summary update");
        assert_eq!(summary.tracking_mode, ChangeSource::AcpToolCall);
        assert_eq!(summary.turns[0].files.len(), 1);
        assert_eq!(summary.turns[0].files[0].path, "src/main.rs");

        let diff = mgr
            .get_file_diff("sub-1", &summary.turns[0].turn_id, "src/main.rs")
            .await
            .unwrap();
        assert!(diff.unified_diff.contains("-let x = 1;"));
        assert!(diff.unified_diff.contains("+let x = 2;"));
        assert_eq!(diff.snapshot_text.as_deref(), Some("let x = 2;\n"));
    }
}
