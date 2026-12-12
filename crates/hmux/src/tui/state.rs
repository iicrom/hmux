use crate::config::{
    CollaborationConfig, SubAgentModeMapping, SubAgentModelConfig, is_antigravity_agent,
    tui_state_path,
};
use crate::protocol::{
    AgentSessionCapabilities, FsBrowseResponse, GitCommitDetailResponse, GitCommitSummary,
    GitDiffDetailResponse, GitStatusFile, GitStatusResponse, HistoricalSessionItem,
    ProjectCheckResponse, SessionCost, SessionModesSnapshot, SessionOrigin, SessionRestoreMode,
    SessionSnapshot, SessionTurnChangesSummary, SubAgentSummary, TabStatus, TokenUsageBreakdown,
    TurnFileDiffResponse, WsEnvelope, WsEventType, now_millis,
};
use crate::tui::client::AgentInfo;
use crate::tui::readline::TextBuffer;
use crate::tui::theme::{ColorProfile, Theme, ThemeMode};
use agent_client_protocol::v1::schema::{
    AvailableCommand, ElicitationContentValue, SessionConfigKind, SessionConfigOption,
    SessionConfigOptionCategory,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneTarget {
    Primary,
    Secondary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionMode {
    Input,
    Normal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusZone {
    Sidebar,
    PrimaryPane,
    SecondaryPane,
    LogDrawer,
    SidePanel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidePanelKind {
    None,
    TurnChanges,
    GitStatus,
}

#[derive(Debug, Clone, Default)]
pub struct TurnChangesPanelState {
    pub tab_id: Option<String>,
    /// 0 = cumulative, 1..=turns.len() = turns in newest-first order
    pub turn_idx: usize,
    pub file_idx: usize,
    pub diff_scroll: usize,
    pub show_snapshot: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub loaded_diff: Option<TurnFileDiffResponse>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitPanelTab {
    #[default]
    WorkingTree,
    Commits,
}

#[derive(Debug, Clone, Default)]
pub struct GitPanelState {
    pub tab_id: Option<String>,
    pub view_tab: GitPanelTab,
    pub file_idx: usize,
    pub commit_idx: usize,
    pub commit_file_idx: usize,
    pub commits: Vec<GitCommitSummary>,
    pub commit_detail: Option<GitCommitDetailResponse>,
    pub diff_scroll: usize,
    pub show_full_text: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub loaded_diff: Option<GitDiffDetailResponse>,
}

impl GitPanelState {
    pub fn flattened_status_files<'a>(status: &'a GitStatusResponse) -> Vec<&'a GitStatusFile> {
        status
            .conflicted
            .iter()
            .chain(status.staged.iter())
            .chain(status.unstaged.iter())
            .chain(status.untracked.iter())
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarFilter {
    All,
    Running,
    Waiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilter {
    All,
    Acp,
    Stderr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewModalTab {
    New,
    History,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TuiPrefs {
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub recent_cwds: Vec<String>,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: u16,
    #[serde(default = "default_drawer_height")]
    pub drawer_height: u16,
    #[serde(default = "default_split_ratio")]
    pub split_ratio: f32,
}

fn default_sidebar_width() -> u16 {
    32
}

fn default_drawer_height() -> u16 {
    12
}

fn default_split_ratio() -> f32 {
    0.5
}

impl Default for TuiPrefs {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::Dark,
            recent_cwds: Vec::new(),
            sidebar_width: default_sidebar_width(),
            drawer_height: default_drawer_height(),
            split_ratio: default_split_ratio(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallLocation {
    pub path: String,
    #[serde(default)]
    pub line: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallData {
    pub tool_call_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub content: Vec<Value>,
    #[serde(default)]
    pub locations: Vec<ToolCallLocation>,
    #[serde(default)]
    pub raw_input: Option<Value>,
    #[serde(default)]
    pub raw_output: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanEntry {
    pub content: String,
    #[serde(default)]
    pub priority: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionRequestPayload {
    pub request_id: String,
    #[serde(default, alias = "tool_call", alias = "toolCall")]
    pub tool_call: Option<Value>,
    #[serde(default)]
    pub options: Vec<PermissionOption>,
    #[serde(default)]
    pub is_read_only_subagent: bool,
}

impl PermissionRequestPayload {
    pub fn title(&self) -> String {
        self.tool_call
            .as_ref()
            .and_then(|v| v.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("Agent 请求执行受控操作")
            .to_string()
    }

    pub fn kind(&self) -> Option<&str> {
        self.tool_call
            .as_ref()
            .and_then(|v| v.get("kind"))
            .and_then(|v| v.as_str())
    }

    pub fn raw_input(&self) -> Option<&Value> {
        self.tool_call.as_ref().and_then(|v| v.get("rawInput"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElicitationRequestPayload {
    pub request_id: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub requested_schema: Option<Value>,
    #[serde(default)]
    pub elicitation_id: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub is_read_only_subagent: bool,
}

#[derive(Debug, Clone)]
pub struct ActiveUrlElicitation {
    pub elicitation_id: String,
    pub url: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub enum TimelineItem {
    User {
        id: String,
        text: String,
        timestamp: u64,
        message_id: Option<String>,
        local: bool,
    },
    Assistant {
        id: String,
        text: String,
        timestamp: u64,
        message_id: Option<String>,
    },
    Thought {
        id: String,
        text: String,
        timestamp: u64,
        updated_at: Option<u64>,
        ended_at: Option<u64>,
        message_id: Option<String>,
        collapsed: bool,
    },
    Tool {
        id: String,
        tool: ToolCallData,
        timestamp: u64,
        collapsed: bool,
        diff_split: bool,
    },
    Plan {
        id: String,
        entries: Vec<PlanEntry>,
        markdown: Option<String>,
        timestamp: u64,
    },
    SubAgent {
        id: String,
        child_tab_id: String,
        agent_id: String,
        agent_name: String,
        sub_agent_mode: Option<String>,
        summary: Option<SubAgentSummary>,
        timestamp: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogCategory {
    Acp,
    Stderr,
}

#[derive(Debug, Clone)]
pub struct DebugLogEntry {
    pub id: String,
    pub category: LogCategory,
    pub timestamp: u64,
    pub summary: String,
    pub raw_pretty: String,
    pub expanded: bool,
}

#[derive(Debug, Clone)]
pub enum ElicitationFieldValue {
    Text(TextBuffer),
    Bool(bool),
    SingleSelect(String),
    MultiSelect(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct ElicitationFormField {
    pub key: String,
    pub label: String,
    pub description: Option<String>,
    pub prop_type: String,
    pub format: Option<String>,
    pub required: bool,
    pub min_len: Option<usize>,
    pub max_len: Option<usize>,
    pub pattern: Option<String>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub min_items: Option<usize>,
    pub max_items: Option<usize>,
    pub options: Vec<(String, String)>,
    pub value: ElicitationFieldValue,
    pub option_cursor: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ElicitationFormState {
    pub request_id: String,
    pub fields: Vec<ElicitationFormField>,
    pub unsupported_fields: Vec<String>,
    pub focused_field: usize,
    pub submit_error: Option<String>,
    pub submitting: bool,
}

impl ElicitationFormState {
    pub fn from_request(req: &ElicitationRequestPayload) -> Self {
        let mut fields = Vec::new();
        let mut unsupported = Vec::new();

        let schema = req.requested_schema.as_ref();
        let required: HashSet<String> = schema
            .and_then(|s| s.get("required"))
            .and_then(|r| r.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        if let Some(props) = schema
            .and_then(|s| s.get("properties"))
            .and_then(|p| p.as_object())
        {
            for (key, prop) in props {
                let ptype = prop
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                let label = prop
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(key)
                    .to_string();
                let description = prop
                    .get("description")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                let is_req = required.contains(key);

                match ptype.as_str() {
                    "boolean" => {
                        let def = prop
                            .get("default")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        fields.push(ElicitationFormField {
                            key: key.clone(),
                            label,
                            description,
                            prop_type: ptype,
                            format: None,
                            required: is_req,
                            min_len: None,
                            max_len: None,
                            pattern: None,
                            minimum: None,
                            maximum: None,
                            min_items: None,
                            max_items: None,
                            options: Vec::new(),
                            value: ElicitationFieldValue::Bool(def),
                            option_cursor: 0,
                            error: None,
                        });
                    }
                    "number" | "integer" => {
                        let def = prop
                            .get("default")
                            .and_then(|v| {
                                if let Some(i) = v.as_i64() {
                                    Some(i.to_string())
                                } else {
                                    v.as_f64().map(|f| f.to_string())
                                }
                            })
                            .unwrap_or_default();
                        fields.push(ElicitationFormField {
                            key: key.clone(),
                            label,
                            description,
                            prop_type: ptype,
                            format: None,
                            required: is_req,
                            min_len: None,
                            max_len: None,
                            pattern: None,
                            minimum: prop.get("minimum").and_then(|v| v.as_f64()),
                            maximum: prop.get("maximum").and_then(|v| v.as_f64()),
                            min_items: None,
                            max_items: None,
                            options: Vec::new(),
                            value: ElicitationFieldValue::Text(TextBuffer::with_text(def, false)),
                            option_cursor: 0,
                            error: None,
                        });
                    }
                    "array" => {
                        let mut opts = Vec::new();
                        if let Some(items) = prop.get("items") {
                            if let Some(any_of) = items.get("anyOf").and_then(|v| v.as_array()) {
                                for o in any_of {
                                    if let Some(c) = o.get("const").and_then(|v| v.as_str()) {
                                        let t = o
                                            .get("title")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or(c);
                                        opts.push((c.to_string(), t.to_string()));
                                    }
                                }
                            } else if items.get("type").and_then(|v| v.as_str()) == Some("string")
                                && let Some(en) = items.get("enum").and_then(|v| v.as_array())
                            {
                                for v in en {
                                    if let Some(s) = v.as_str() {
                                        opts.push((s.to_string(), s.to_string()));
                                    }
                                }
                            }
                        }
                        if opts.is_empty() {
                            unsupported.push(format!("{key} (array)"));
                            continue;
                        }
                        let def = prop
                            .get("default")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|x| x.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default();
                        fields.push(ElicitationFormField {
                            key: key.clone(),
                            label,
                            description,
                            prop_type: ptype,
                            format: None,
                            required: is_req,
                            min_len: None,
                            max_len: None,
                            pattern: None,
                            minimum: None,
                            maximum: None,
                            min_items: prop
                                .get("minItems")
                                .and_then(|v| v.as_u64())
                                .map(|n| n as usize),
                            max_items: prop
                                .get("maxItems")
                                .and_then(|v| v.as_u64())
                                .map(|n| n as usize),
                            options: opts,
                            value: ElicitationFieldValue::MultiSelect(def),
                            option_cursor: 0,
                            error: None,
                        });
                    }
                    "string" => {
                        let mut opts = Vec::new();
                        if let Some(one_of) = prop.get("oneOf").and_then(|v| v.as_array()) {
                            for o in one_of {
                                if let Some(c) = o.get("const").and_then(|v| v.as_str()) {
                                    let t = o
                                        .get("title")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or(c);
                                    opts.push((c.to_string(), t.to_string()));
                                }
                            }
                        } else if let Some(en) = prop.get("enum").and_then(|v| v.as_array()) {
                            for v in en {
                                if let Some(s) = v.as_str() {
                                    opts.push((s.to_string(), s.to_string()));
                                }
                            }
                        }
                        let def = prop
                            .get("default")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let value = if !opts.is_empty() {
                            ElicitationFieldValue::SingleSelect(def)
                        } else {
                            ElicitationFieldValue::Text(TextBuffer::with_text(def, false))
                        };
                        fields.push(ElicitationFormField {
                            key: key.clone(),
                            label,
                            description,
                            prop_type: ptype,
                            format: prop
                                .get("format")
                                .and_then(|v| v.as_str())
                                .map(str::to_string),
                            required: is_req,
                            min_len: prop
                                .get("minLength")
                                .and_then(|v| v.as_u64())
                                .map(|n| n as usize),
                            max_len: prop
                                .get("maxLength")
                                .and_then(|v| v.as_u64())
                                .map(|n| n as usize),
                            pattern: prop
                                .get("pattern")
                                .and_then(|v| v.as_str())
                                .map(str::to_string),
                            minimum: None,
                            maximum: None,
                            min_items: None,
                            max_items: None,
                            options: opts,
                            value,
                            option_cursor: 0,
                            error: None,
                        });
                    }
                    other => {
                        unsupported.push(format!("{key} ({other})"));
                    }
                }
            }
        }

        Self {
            request_id: req.request_id.clone(),
            fields,
            unsupported_fields: unsupported,
            focused_field: 0,
            submit_error: None,
            submitting: false,
        }
    }

    pub fn validate_and_build_content(&mut self) -> Option<BTreeMap<String, ElicitationContentValue>> {
        let mut out = BTreeMap::new();
        let mut has_err = false;

        for f in &mut self.fields {
            f.error = None;
            match &f.value {
                ElicitationFieldValue::Bool(b) => {
                    out.insert(f.key.clone(), ElicitationContentValue::Boolean(*b));
                }
                ElicitationFieldValue::MultiSelect(sel) => {
                    if let Some(min_i) = f.min_items
                        && sel.len() < min_i
                    {
                        f.error = Some(format!("至少选择 {min_i} 项"));
                        has_err = true;
                        continue;
                    }
                    if let Some(max_i) = f.max_items
                        && sel.len() > max_i
                    {
                        f.error = Some(format!("最多选择 {max_i} 项"));
                        has_err = true;
                        continue;
                    }
                    if f.required || !sel.is_empty() {
                        out.insert(
                            f.key.clone(),
                            ElicitationContentValue::StringArray(sel.clone()),
                        );
                    }
                }
                ElicitationFieldValue::SingleSelect(val) => {
                    if val.is_empty() {
                        if f.required {
                            f.error = Some("请选择一个选项".to_string());
                            has_err = true;
                        }
                    } else {
                        out.insert(f.key.clone(), ElicitationContentValue::String(val.clone()));
                    }
                }
                ElicitationFieldValue::Text(buf) => {
                    let s = buf.as_str();
                    if f.prop_type == "integer" || f.prop_type == "number" {
                        let trimmed = s.trim();
                        if trimmed.is_empty() {
                            if f.required {
                                f.error = Some("此项为必填数值".to_string());
                                has_err = true;
                            }
                            continue;
                        }
                        if f.prop_type == "integer" {
                            let Ok(n) = trimmed.parse::<i64>() else {
                                f.error = Some("请输入整数".to_string());
                                has_err = true;
                                continue;
                            };
                            if let Some(min_v) = f.minimum
                                && (n as f64) < min_v
                            {
                                f.error = Some(format!("不能小于 {min_v}"));
                                has_err = true;
                                continue;
                            }
                            if let Some(max_v) = f.maximum
                                && (n as f64) > max_v
                            {
                                f.error = Some(format!("不能大于 {max_v}"));
                                has_err = true;
                                continue;
                            }
                            out.insert(f.key.clone(), ElicitationContentValue::Integer(n));
                        } else {
                            let Ok(n) = trimmed.parse::<f64>() else {
                                f.error = Some("请输入有效数值".to_string());
                                has_err = true;
                                continue;
                            };
                            if !n.is_finite() {
                                f.error = Some("请输入有限数值".to_string());
                                has_err = true;
                                continue;
                            }
                            if let Some(min_v) = f.minimum
                                && n < min_v
                            {
                                f.error = Some(format!("不能小于 {min_v}"));
                                has_err = true;
                                continue;
                            }
                            if let Some(max_v) = f.maximum
                                && n > max_v
                            {
                                f.error = Some(format!("不能大于 {max_v}"));
                                has_err = true;
                                continue;
                            }
                            out.insert(f.key.clone(), ElicitationContentValue::Number(n));
                        }
                    } else {
                        if s.is_empty() {
                            if f.required {
                                f.error = Some("此项为必填内容".to_string());
                                has_err = true;
                            }
                            continue;
                        }
                        let char_len = s.chars().count();
                        if let Some(min_l) = f.min_len
                            && char_len < min_l
                        {
                            f.error = Some(format!("长度不少于 {min_l} 个字符"));
                            has_err = true;
                            continue;
                        }
                        if let Some(max_l) = f.max_len
                            && char_len > max_l
                        {
                            f.error = Some(format!("长度不超过 {max_l} 个字符"));
                            has_err = true;
                            continue;
                        }
                        if let Some(pat) = &f.pattern
                            && let Ok(re) = regex::Regex::new(pat)
                            && !re.is_match(s)
                        {
                            f.error = Some(format!("格式不符合要求 ({pat})"));
                            has_err = true;
                            continue;
                        }
                        let trimmed = s.trim();
                        if f.format.as_deref() == Some("email")
                            && (!trimmed.contains('@') || !trimmed.contains('.'))
                        {
                            f.error = Some("请输入有效邮箱地址".to_string());
                            has_err = true;
                            continue;
                        }
                        if f.format.as_deref() == Some("uri")
                            && !(trimmed.starts_with("http://") || trimmed.starts_with("https://"))
                        {
                            f.error = Some("请输入完整 URL (http:// 或 https://)".to_string());
                            has_err = true;
                            continue;
                        }
                        out.insert(f.key.clone(), ElicitationContentValue::String(s.to_string()));
                    }
                }
            }
        }

        if has_err { None } else { Some(out) }
    }
}

#[derive(Debug, Clone)]
pub struct PaneViewState {
    pub composer: TextBuffer,
    pub scroll_offset: usize,
    pub stick_to_bottom: bool,
    pub viewport_height: usize,
    pub max_scroll: usize,
    pub focused_item_idx: Option<usize>,
    pub slash_dismissed: bool,
    pub slash_selected_idx: usize,
    pub send_error: Option<String>,
    pub perm_selected_btn: usize,
    pub perm_show_details: bool,
    pub elicit_form: Option<ElicitationFormState>,
}

impl Default for PaneViewState {
    fn default() -> Self {
        Self {
            composer: TextBuffer::new(true),
            scroll_offset: 0,
            stick_to_bottom: true,
            viewport_height: 20,
            max_scroll: 0,
            focused_item_idx: None,
            slash_dismissed: false,
            slash_selected_idx: 0,
            send_error: None,
            perm_selected_btn: 0,
            perm_show_details: false,
            elicit_form: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CommandPaletteState {
    pub query: TextBuffer,
    pub selected_idx: usize,
}

impl Default for CommandPaletteState {
    fn default() -> Self {
        Self {
            query: TextBuffer::new(false),
            selected_idx: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewModalFocus {
    TabSwitch,
    AgentList,
    CwdInput,
    HistoryScope,
    HistoryQuery,
    HistoryList,
    RestoreMode,
    ManualSessionId,
    Submit,
}

#[derive(Debug, Clone)]
pub struct NewSessionModalState {
    pub target_pane: PaneTarget,
    pub tab: NewModalTab,
    pub agent_idx: usize,
    pub cwd: TextBuffer,
    pub project_check: Option<ProjectCheckResponse>,
    pub collab_dirty: bool,
    pub collab_enabled: bool,
    pub collab_mode: String,
    pub collab_max_depth: u8,
    pub collab_max_fan_out: usize,
    pub collab_allowed: Option<Vec<String>>,
    pub collab_saving: bool,
    pub collab_notice: Option<String>,
    pub submitting: bool,
    pub error: Option<String>,
    pub focus: NewModalFocus,
    // History tab state
    pub history_scope_cwd_only: bool,
    pub history_query: TextBuffer,
    pub history_items: Vec<HistoricalSessionItem>,
    pub history_caps: Option<AgentSessionCapabilities>,
    pub history_next_cursor: Option<String>,
    pub history_loading: bool,
    pub history_error: Option<String>,
    pub history_selected_idx: usize,
    pub restore_mode: SessionRestoreMode,
    pub confirm_delete_id: Option<String>,
    pub manual_mode: bool,
    pub manual_session_id: TextBuffer,
}

impl NewSessionModalState {
    pub fn new(
        target_pane: PaneTarget,
        tab: NewModalTab,
        initial_agent_id: Option<&str>,
        agents: &[AgentInfo],
        default_cwd: &str,
    ) -> Self {
        let agent_idx = initial_agent_id
            .and_then(|id| agents.iter().position(|a| a.id == id))
            .or_else(|| agents.iter().position(|a| a.installed))
            .unwrap_or(0);
        Self {
            target_pane,
            tab,
            agent_idx,
            cwd: TextBuffer::with_text(default_cwd, false),
            project_check: None,
            collab_dirty: false,
            collab_enabled: false,
            collab_mode: "read-only".to_string(),
            collab_max_depth: 1,
            collab_max_fan_out: 3,
            collab_allowed: None,
            collab_saving: false,
            collab_notice: None,
            submitting: false,
            error: None,
            focus: if tab == NewModalTab::History {
                NewModalFocus::HistoryList
            } else {
                NewModalFocus::AgentList
            },
            history_scope_cwd_only: false,
            history_query: TextBuffer::new(false),
            history_items: Vec::new(),
            history_caps: None,
            history_next_cursor: None,
            history_loading: false,
            history_error: None,
            history_selected_idx: 0,
            restore_mode: SessionRestoreMode::Auto,
            confirm_delete_id: None,
            manual_mode: false,
            manual_session_id: TextBuffer::new(false),
        }
    }

    pub fn sync_collab_from_project_check(&mut self, chk: &ProjectCheckResponse) {
        if self.collab_dirty {
            return;
        }
        self.collab_enabled = chk.collaboration_enabled;
        self.collab_mode = if chk.sub_agent_mode.is_empty() {
            "read-only".to_string()
        } else {
            chk.sub_agent_mode.clone()
        };
        self.collab_max_depth = chk.max_depth.clamp(1, 3);
        self.collab_max_fan_out = chk.max_fan_out.clamp(1, 16);
        self.collab_allowed = chk.allowed_sub_agents.clone();
    }

    pub fn build_collaboration_config(&self) -> CollaborationConfig {
        let mut cfg = CollaborationConfig {
            enabled: self.collab_enabled,
            allowed_sub_agents: self.collab_allowed.clone(),
            max_depth: self.collab_max_depth,
            max_fan_out: self.collab_max_fan_out,
            sub_agent_mode: self.collab_mode.clone(),
            ..Default::default()
        };
        if let Some(chk) = &self.project_check {
            if chk.max_idle_sub_sessions > 0 {
                cfg.max_idle_sub_sessions = chk.max_idle_sub_sessions;
            }
            if !chk.agent_session_modes.is_empty() {
                cfg.agent_session_modes = chk.agent_session_modes.clone();
            }
            if !chk.agent_models.is_empty() {
                cfg.agent_models = chk.agent_models.clone();
            }
        }
        cfg
    }

    pub fn collaboration_override_if_dirty(&self) -> Option<CollaborationConfig> {
        self.collab_dirty.then(|| self.build_collaboration_config())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirPickerFocus {
    Roots,
    Entries,
    Filter,
    PathJump,
    Mkdir,
}

#[derive(Debug, Clone)]
pub struct DirectoryPickerState {
    pub browse: Option<FsBrowseResponse>,
    pub loading: bool,
    pub error: Option<String>,
    pub show_hidden: bool,
    pub filter: TextBuffer,
    pub path_jump: TextBuffer,
    pub editing_path: bool,
    pub creating_folder: bool,
    pub new_folder_name: TextBuffer,
    pub entry_idx: usize,
    pub root_idx: usize,
    pub focus: DirPickerFocus,
}

impl Default for DirectoryPickerState {
    fn default() -> Self {
        Self {
            browse: None,
            loading: true,
            error: None,
            show_hidden: false,
            filter: TextBuffer::new(false),
            path_jump: TextBuffer::new(false),
            editing_path: false,
            creating_folder: false,
            new_folder_name: TextBuffer::new(false),
            entry_idx: 0,
            root_idx: 0,
            focus: DirPickerFocus::Entries,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ApprovalCenterState {
    pub selected_idx: usize,
    pub selected_option_idx: usize,
    pub elicitation_form: Option<ElicitationFormState>,
}

impl Default for ApprovalCenterState {
    fn default() -> Self {
        Self {
            selected_idx: 0,
            selected_option_idx: 0,
            elicitation_form: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentModalFocus {
    List,
    Id,
    Name,
    Description,
    Command,
    Args,
    ContextWindow,
    AllowAsSubAgent,
    ReadOnlyMode,
    ReadWriteMode,
    SubDefaultModel,
    SubAllowedModels,
    QuotaCommand,
    QuotaArgs,
    QuotaTimeout,
    QuotaCacheTtl,
    EnvText,
}

#[derive(Debug, Clone)]
pub struct AgentsConfigModalState {
    pub selected_list_idx: usize,
    pub creating: bool,
    pub editing_id: Option<String>,
    pub id: TextBuffer,
    pub name: TextBuffer,
    pub description: TextBuffer,
    pub command: TextBuffer,
    pub args: TextBuffer,
    pub context_window: TextBuffer,
    pub allow_as_sub_agent: bool,
    pub allow_sub_touched: bool,
    pub read_only_mode: TextBuffer,
    pub read_write_mode: TextBuffer,
    pub sub_default_model: TextBuffer,
    pub sub_allowed_models: TextBuffer,
    pub quota_command: TextBuffer,
    pub quota_args: TextBuffer,
    pub quota_timeout: TextBuffer,
    pub quota_cache_ttl: TextBuffer,
    pub quota_env: HashMap<String, String>,
    pub testing_quota: bool,
    pub quota_test_result: Option<crate::protocol::AgentQuotaSnapshot>,
    pub quota_test_error: Option<String>,
    pub env_lines: TextBuffer,
    pub focus: AgentModalFocus,
    pub confirm_delete: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl AgentsConfigModalState {
    pub fn from_agents(agents: &[AgentInfo], initial_id: Option<&str>) -> Self {
        let mut st = Self {
            selected_list_idx: 0,
            creating: agents.is_empty(),
            editing_id: None,
            id: TextBuffer::new(false),
            name: TextBuffer::new(false),
            description: TextBuffer::new(false),
            command: TextBuffer::new(false),
            args: TextBuffer::new(false),
            context_window: TextBuffer::with_text("200000", false),
            allow_as_sub_agent: true,
            allow_sub_touched: false,
            read_only_mode: TextBuffer::new(false),
            read_write_mode: TextBuffer::new(false),
            sub_default_model: TextBuffer::new(false),
            sub_allowed_models: TextBuffer::new(false),
            quota_command: TextBuffer::new(false),
            quota_args: TextBuffer::new(false),
            quota_timeout: TextBuffer::with_text("10000", false),
            quota_cache_ttl: TextBuffer::with_text("60", false),
            quota_env: HashMap::new(),
            testing_quota: false,
            quota_test_result: None,
            quota_test_error: None,
            env_lines: TextBuffer::new(true),
            focus: AgentModalFocus::List,
            confirm_delete: false,
            saving: false,
            error: None,
            notice: None,
        };
        if !agents.is_empty() {
            let idx = initial_id
                .and_then(|id| agents.iter().position(|a| a.id == id))
                .unwrap_or(0);
            st.load_agent(idx, &agents[idx]);
        }
        st
    }

    pub fn is_current_antigravity(&self) -> bool {
        is_antigravity_agent(self.id.as_str(), self.command.as_str())
    }

    pub fn load_agent(&mut self, idx: usize, agent: &AgentInfo) {
        self.selected_list_idx = idx;
        self.creating = false;
        self.editing_id = Some(agent.id.clone());
        self.id.set_text(&agent.id);
        self.name.set_text(&agent.name);
        self.description.set_text(&agent.description);
        self.command.set_text(&agent.command);
        let joined_args = agent
            .args
            .iter()
            .map(|a| {
                if a.chars().any(char::is_whitespace) {
                    format!("\"{a}\"")
                } else {
                    a.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        self.args.set_text(joined_args);
        self.context_window.set_text(
            agent
                .context_window
                .filter(|&w| w > 0)
                .map(|w| w.to_string())
                .unwrap_or_default(),
        );
        self.allow_as_sub_agent = agent.allow_as_sub_agent;
        self.allow_sub_touched = true;
        self.read_only_mode
            .set_text(agent.sub_agent_modes.read_only.as_deref().unwrap_or(""));
        self.read_write_mode
            .set_text(agent.sub_agent_modes.read_write.as_deref().unwrap_or(""));
        self.sub_default_model
            .set_text(agent.sub_agent_models.default_model.as_deref().unwrap_or(""));
        self.sub_allowed_models.set_text(
            agent
                .sub_agent_models
                .allowed_models
                .as_deref()
                .unwrap_or(&[])
                .join(", "),
        );
        if let Some(q) = &agent.quota {
            self.quota_command.set_text(&q.command);
            let q_args = q
                .args
                .iter()
                .map(|a| {
                    if a.chars().any(char::is_whitespace) {
                        format!("\"{a}\"")
                    } else {
                        a.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            self.quota_args.set_text(q_args);
            self.quota_timeout.set_text(
                q.timeout_ms
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "10000".to_string()),
            );
            self.quota_cache_ttl.set_text(
                q.cache_ttl_secs
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "60".to_string()),
            );
            self.quota_env = q.env.clone();
        } else {
            self.quota_command.clear();
            self.quota_args.clear();
            self.quota_timeout.set_text("10000");
            self.quota_cache_ttl.set_text("60");
            self.quota_env.clear();
        }
        self.testing_quota = false;
        self.quota_test_result = None;
        self.quota_test_error = None;
        let mut env_pairs: Vec<String> = agent
            .env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        env_pairs.sort();
        self.env_lines.set_text(env_pairs.join("\n"));
        self.confirm_delete = false;
        self.error = None;
        self.notice = None;
    }

    pub fn reset_to_new(&mut self) {
        self.creating = true;
        self.editing_id = None;
        self.id.clear();
        self.name.clear();
        self.description.clear();
        self.command.clear();
        self.args.clear();
        self.context_window.set_text("200000");
        self.allow_as_sub_agent = true;
        self.allow_sub_touched = false;
        self.read_only_mode.clear();
        self.read_write_mode.clear();
        self.sub_default_model.clear();
        self.sub_allowed_models.clear();
        self.quota_command.clear();
        self.quota_args.clear();
        self.quota_timeout.set_text("10000");
        self.quota_cache_ttl.set_text("60");
        self.quota_env.clear();
        self.testing_quota = false;
        self.quota_test_result = None;
        self.quota_test_error = None;
        self.env_lines.clear();
        self.confirm_delete = false;
        self.error = None;
        self.notice = None;
        self.focus = AgentModalFocus::Id;
    }
}

#[derive(Debug, Clone)]
pub struct ConfigSelectModalState {
    pub tab_id: String,
    pub config_id: String,
    pub title: String,
    pub current_value: String,
    pub options: Vec<(String, String, Option<String>)>,
    pub selected_idx: usize,
}

#[derive(Debug, Clone)]
pub struct SessionCollabModalState {
    pub tab_id: String,
    pub cwd: PathBuf,
    pub agent_name: String,
    pub mcp_injected: bool,
    pub is_child_session: bool,
    pub depth: u8,
    pub enabled: bool,
    pub sub_agent_mode: String,
    pub max_depth: u8,
    pub max_fan_out: usize,
    pub max_idle_sub_sessions: usize,
    pub allowed_sub_agents: Option<Vec<String>>,
    pub agent_session_modes: HashMap<String, SubAgentModeMapping>,
    pub agent_models: HashMap<String, SubAgentModelConfig>,
    pub saving: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl SessionCollabModalState {
    pub fn from_session(s: &SessionSnapshot) -> Self {
        let base = s.collaboration.clone().unwrap_or_else(|| CollaborationConfig {
            enabled: s.collaboration_enabled,
            allowed_sub_agents: None,
            max_depth: s.max_depth.clamp(1, 3),
            max_fan_out: 3,
            max_idle_sub_sessions: 6,
            sub_agent_mode: s
                .sub_agent_mode
                .clone()
                .filter(|m| m == "read-write")
                .unwrap_or_else(|| "read-only".to_string()),
            agent_session_modes: HashMap::new(),
            agent_models: HashMap::new(),
        });
        Self {
            tab_id: s.tab_id.clone(),
            cwd: s.cwd.clone(),
            agent_name: s.agent_name.clone(),
            mcp_injected: s.mcp_injected,
            is_child_session: s.depth > 0,
            depth: s.depth,
            enabled: base.enabled,
            sub_agent_mode: if base.sub_agent_mode == "read-write" {
                "read-write".to_string()
            } else {
                "read-only".to_string()
            },
            max_depth: base.max_depth.clamp(1, 3),
            max_fan_out: base.max_fan_out.clamp(1, 16),
            max_idle_sub_sessions: base.max_idle_sub_sessions.clamp(1, 32),
            allowed_sub_agents: base.allowed_sub_agents,
            agent_session_modes: base.agent_session_modes,
            agent_models: base.agent_models,
            saving: false,
            error: None,
            notice: None,
        }
    }

    pub fn build_collaboration_config(&self) -> CollaborationConfig {
        CollaborationConfig {
            enabled: self.enabled,
            allowed_sub_agents: self.allowed_sub_agents.clone(),
            max_depth: self.max_depth.clamp(1, 3),
            max_fan_out: self.max_fan_out.clamp(1, 16),
            max_idle_sub_sessions: self.max_idle_sub_sessions.clamp(1, 32),
            sub_agent_mode: if self.sub_agent_mode == "read-write" {
                "read-write".to_string()
            } else {
                "read-only".to_string()
            },
            agent_session_modes: self.agent_session_modes.clone(),
            agent_models: self.agent_models.clone(),
        }
    }

    pub fn can_apply_live(&self) -> bool {
        !self.is_child_session && (self.mcp_injected || !self.enabled)
    }

    pub fn toggle_enabled(&mut self) {
        if !self.is_child_session {
            self.enabled = !self.enabled;
            self.error = None;
        }
    }

    pub fn cycle_mode(&mut self) {
        if !self.is_child_session {
            self.sub_agent_mode = if self.sub_agent_mode == "read-write" {
                "read-only".to_string()
            } else {
                "read-write".to_string()
            };
            self.error = None;
        }
    }

    pub fn cycle_depth(&mut self) {
        if !self.is_child_session {
            self.max_depth = match self.max_depth {
                1 => 2,
                2 => 3,
                _ => 1,
            };
        }
    }

    pub fn cycle_fan_out(&mut self) {
        if !self.is_child_session {
            self.max_fan_out = if self.max_fan_out >= 8 {
                1
            } else {
                self.max_fan_out + 1
            };
        }
    }

    pub fn cycle_idle(&mut self) {
        if !self.is_child_session {
            self.max_idle_sub_sessions = match self.max_idle_sub_sessions {
                0..=2 => 4,
                3..=4 => 6,
                5..=6 => 8,
                7..=8 => 12,
                _ => 2,
            };
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct QuotaOverviewModalState {
    pub selected_idx: usize,
    pub loading: bool,
    pub refreshing_ids: HashSet<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ActiveModal {
    None,
    CommandPalette(CommandPaletteState),
    NewSession(NewSessionModalState),
    DirectoryPicker(DirectoryPickerState),
    ApprovalCenter(ApprovalCenterState),
    AgentsConfig(AgentsConfigModalState),
    QuotaOverview(QuotaOverviewModalState),
    ConfigSelect(ConfigSelectModalState),
    SessionCollab(SessionCollabModalState),
}

pub struct TuiState {
    pub config_path: PathBuf,
    pub launch_cwd: PathBuf,
    pub server_pid: u32,
    pub server_url: String,
    pub ws_connected: bool,
    pub prefs: TuiPrefs,
    pub color_profile: ColorProfile,
    pub theme: Theme,
    pub mode: InteractionMode,
    pub focus: FocusZone,
    pub mouse_capture: bool,
    pub sidebar_collapsed: bool,
    pub sidebar_query: TextBuffer,
    pub sidebar_filter: SidebarFilter,
    pub sidebar_selected_idx: usize,
    pub split_mode: bool,
    pub drawer_open: bool,
    pub log_filter: LogFilter,
    pub log_query: TextBuffer,
    pub log_auto_scroll: bool,
    pub log_scroll_offset: usize,
    pub log_selected_idx: usize,
    pub log_tab_override: Option<String>,
    pub agents: Vec<AgentInfo>,
    pub quotas_by_agent: HashMap<String, crate::protocol::AgentQuotaSnapshot>,
    pub sessions: HashMap<String, SessionSnapshot>,
    pub session_order: Vec<String>,
    pub active_tab_id: Option<String>,
    pub secondary_tab_id: Option<String>,
    pub primary_pane: PaneViewState,
    pub secondary_pane: PaneViewState,
    pub timelines: HashMap<String, Vec<TimelineItem>>,
    pub pending_permissions: HashMap<String, Vec<PermissionRequestPayload>>,
    pub pending_elicitations: HashMap<String, Vec<ElicitationRequestPayload>>,
    pub active_url_elicitations: HashMap<String, Vec<ActiveUrlElicitation>>,
    pub logs: HashMap<String, Vec<DebugLogEntry>>,
    pub turn_changes_by_tab: HashMap<String, SessionTurnChangesSummary>,
    pub git_status_by_tab: HashMap<String, GitStatusResponse>,
    pub side_panel: SidePanelKind,
    pub turn_changes_panel: TurnChangesPanelState,
    pub git_panel: GitPanelState,
    pub hydrated_tabs: HashSet<String>,
    pub modal: ActiveModal,
    pub toast: Option<(String, u64)>,
    pub tick: u64,
    seq_counter: u64,
    pub should_quit: bool,
}

impl TuiState {
    pub fn new(
        config_path: PathBuf,
        launch_cwd: PathBuf,
        server_pid: u32,
        server_url: String,
    ) -> Self {
        let prefs_path = tui_state_path(&config_path);
        let mut prefs: TuiPrefs = std::fs::read_to_string(&prefs_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        prefs.sidebar_width = prefs.sidebar_width.clamp(22, 56);
        prefs.drawer_height = prefs.drawer_height.clamp(6, 26);
        prefs.split_ratio = prefs.split_ratio.clamp(0.25, 0.75);

        let launch_str = launch_cwd.display().to_string();
        if !launch_str.is_empty() {
            prefs.recent_cwds.retain(|p| p != &launch_str);
            prefs.recent_cwds.insert(0, launch_str);
            prefs.recent_cwds.truncate(8);
        }

        let color_profile = ColorProfile::detect();
        let theme = Theme::from_mode(prefs.theme_mode, color_profile);

        Self {
            config_path,
            launch_cwd,
            server_pid,
            server_url,
            ws_connected: false,
            prefs,
            color_profile,
            theme,
            mode: InteractionMode::Input,
            focus: FocusZone::PrimaryPane,
            mouse_capture: true,
            sidebar_collapsed: false,
            sidebar_query: TextBuffer::new(false),
            sidebar_filter: SidebarFilter::All,
            sidebar_selected_idx: 0,
            split_mode: false,
            drawer_open: false,
            log_filter: LogFilter::All,
            log_query: TextBuffer::new(false),
            log_auto_scroll: true,
            log_scroll_offset: 0,
            log_selected_idx: 0,
            log_tab_override: None,
            agents: Vec::new(),
            quotas_by_agent: HashMap::new(),
            sessions: HashMap::new(),
            session_order: Vec::new(),
            active_tab_id: None,
            secondary_tab_id: None,
            primary_pane: PaneViewState::default(),
            secondary_pane: PaneViewState::default(),
            timelines: HashMap::new(),
            pending_permissions: HashMap::new(),
            pending_elicitations: HashMap::new(),
            active_url_elicitations: HashMap::new(),
            logs: HashMap::new(),
            turn_changes_by_tab: HashMap::new(),
            git_status_by_tab: HashMap::new(),
            side_panel: SidePanelKind::None,
            turn_changes_panel: TurnChangesPanelState::default(),
            git_panel: GitPanelState::default(),
            hydrated_tabs: HashSet::new(),
            modal: ActiveModal::None,
            toast: None,
            tick: 0,
            seq_counter: 0,
            should_quit: false,
        }
    }

    pub fn save_prefs(&self) {
        let path = tui_state_path(&self.config_path);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.prefs) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    pub fn add_recent_cwd(&mut self, cwd: &str) {
        let trimmed = cwd.trim();
        if trimmed.is_empty() {
            return;
        }
        self.prefs.recent_cwds.retain(|p| p != trimmed);
        self.prefs.recent_cwds.insert(0, trimmed.to_string());
        self.prefs.recent_cwds.truncate(8);
        self.save_prefs();
    }

    pub fn default_cwd_string(&self) -> String {
        self.launch_cwd.display().to_string()
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), now_millis()));
    }

    pub fn cycle_theme(&mut self) {
        self.prefs.theme_mode = self.prefs.theme_mode.toggle();
        self.theme = Theme::from_mode(self.prefs.theme_mode, self.color_profile);
        self.save_prefs();
        self.set_toast(format!("已切换主题: {}", self.prefs.theme_mode.label()));
    }

    fn next_id(&mut self, prefix: &str) -> String {
        self.seq_counter += 1;
        format!("{prefix}-{}-{}", now_millis(), self.seq_counter)
    }

    pub fn focused_tab_id(&self) -> Option<&str> {
        if matches!(self.focus, FocusZone::SecondaryPane)
            && self.split_mode
            && let Some(id) = self.secondary_tab_id.as_deref()
        {
            return Some(id);
        }
        self.active_tab_id.as_deref()
    }

    pub fn focused_pane_target(&self) -> PaneTarget {
        if matches!(self.focus, FocusZone::SecondaryPane) && self.split_mode {
            PaneTarget::Secondary
        } else {
            PaneTarget::Primary
        }
    }

    pub fn pane_state(&self, target: PaneTarget) -> &PaneViewState {
        match target {
            PaneTarget::Primary => &self.primary_pane,
            PaneTarget::Secondary => &self.secondary_pane,
        }
    }

    pub fn pane_state_mut(&mut self, target: PaneTarget) -> &mut PaneViewState {
        match target {
            PaneTarget::Primary => &mut self.primary_pane,
            PaneTarget::Secondary => &mut self.secondary_pane,
        }
    }

    pub fn select_tab(&mut self, tab_id: &str, target: PaneTarget) {
        match target {
            PaneTarget::Primary => {
                self.active_tab_id = Some(tab_id.to_string());
                self.primary_pane.stick_to_bottom = true;
                self.primary_pane.focused_item_idx = None;
                self.primary_pane.send_error = None;
                self.focus = FocusZone::PrimaryPane;
            }
            PaneTarget::Secondary => {
                self.secondary_tab_id = Some(tab_id.to_string());
                self.split_mode = true;
                self.secondary_pane.stick_to_bottom = true;
                self.secondary_pane.focused_item_idx = None;
                self.secondary_pane.send_error = None;
                self.focus = FocusZone::SecondaryPane;
            }
        }
        self.sync_pane_elicitation_forms();
    }

    pub fn open_in_split(&mut self, tab_id: &str) {
        if self.active_tab_id.is_none() {
            self.active_tab_id = Some(tab_id.to_string());
            self.split_mode = true;
            self.focus = FocusZone::PrimaryPane;
        } else if self.active_tab_id.as_deref() == Some(tab_id) {
            self.split_mode = true;
        } else {
            self.split_mode = true;
            self.secondary_tab_id = Some(tab_id.to_string());
            self.secondary_pane.stick_to_bottom = true;
            self.secondary_pane.focused_item_idx = None;
            self.focus = FocusZone::SecondaryPane;
        }
        self.sync_pane_elicitation_forms();
    }

    pub fn swap_panes(&mut self) {
        if !self.split_mode {
            return;
        }
        std::mem::swap(&mut self.active_tab_id, &mut self.secondary_tab_id);
        std::mem::swap(&mut self.primary_pane, &mut self.secondary_pane);
        self.sync_pane_elicitation_forms();
    }

    pub fn hydrate_sessions(&mut self, list: Vec<SessionSnapshot>) {
        let mut sessions = HashMap::new();
        let mut order = Vec::new();
        for snap in list {
            order.push(snap.tab_id.clone());
            sessions.insert(snap.tab_id.clone(), snap);
        }
        order.sort_by(|a, b| {
            let sa = &sessions[a];
            let sb = &sessions[b];
            (sa.depth, &sa.tab_id).cmp(&(sb.depth, &sb.tab_id))
        });

        self.sessions = sessions;
        self.session_order = order;

        if self
            .active_tab_id
            .as_ref()
            .is_none_or(|id| !self.sessions.contains_key(id))
        {
            self.active_tab_id = self
                .session_order
                .iter()
                .find(|id| self.sessions[*id].parent_tab_id.is_none())
                .or_else(|| self.session_order.first())
                .cloned();
        }
        if self
            .secondary_tab_id
            .as_ref()
            .is_some_and(|id| !self.sessions.contains_key(id))
        {
            self.secondary_tab_id = None;
        }
    }

    pub fn hydrate_tab_events(&mut self, tab_id: &str, events: Vec<WsEnvelope>) {
        self.timelines.remove(tab_id);
        self.pending_permissions.remove(tab_id);
        self.pending_elicitations.remove(tab_id);
        self.active_url_elicitations.remove(tab_id);
        self.logs.remove(tab_id);

        for env in events {
            self.apply_ws_envelope(env, true);
        }

        // Re-link subagent timeline cards for already existing children.
        let child_snaps: Vec<SessionSnapshot> = self
            .sessions
            .values()
            .filter(|s| s.parent_tab_id.as_deref() == Some(tab_id))
            .cloned()
            .collect();
        for child in child_snaps {
            self.ensure_subagent_timeline_item(tab_id, &child, now_millis());
        }
        self.hydrated_tabs.insert(tab_id.to_string());
        self.sync_pane_elicitation_forms();
    }

    pub fn append_local_user_prompt(&mut self, tab_id: &str, text: &str) {
        let id = self.next_id("user");
        let list = self.timelines.entry(tab_id.to_string()).or_default();
        Self::finalize_trailing_thought(list, now_millis());
        list.push(TimelineItem::User {
            id,
            text: text.to_string(),
            timestamp: now_millis(),
            message_id: None,
            local: true,
        });
    }

    pub fn append_local_assistant_message(&mut self, tab_id: &str, text: &str) {
        let id = self.next_id("local");
        let list = self.timelines.entry(tab_id.to_string()).or_default();
        list.push(TimelineItem::Assistant {
            id,
            text: text.to_string(),
            timestamp: now_millis(),
            message_id: None,
        });
    }

    pub fn clear_timeline(&mut self, tab_id: &str) {
        self.timelines.insert(tab_id.to_string(), Vec::new());
    }

    pub fn clear_logs(&mut self, tab_id: &str) {
        self.logs.insert(tab_id.to_string(), Vec::new());
    }

    fn append_log(&mut self, tab_id: &str, category: LogCategory, ts: u64, summary: String, raw: &Value) {
        let id = self.next_id("log");
        let raw_pretty = match raw {
            Value::String(s) => s.clone(),
            other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
        };
        let list = self.logs.entry(tab_id.to_string()).or_default();
        if list.len() >= 1000 {
            let drain = list.len() - 999;
            list.drain(..drain);
        }
        list.push(DebugLogEntry {
            id,
            category,
            timestamp: ts,
            summary,
            raw_pretty,
            expanded: false,
        });
    }

    fn finalize_trailing_thought(list: &mut [TimelineItem], ended_at: u64) {
        if let Some(TimelineItem::Thought {
            timestamp,
            updated_at,
            ended_at: end_slot,
            ..
        }) = list.last_mut()
            && end_slot.is_none()
        {
            *end_slot = Some(ended_at.max(updated_at.unwrap_or(*timestamp)));
        }
    }

    fn ensure_subagent_timeline_item(
        &mut self,
        parent_tab_id: &str,
        child: &SessionSnapshot,
        timestamp: u64,
    ) {
        let list = self
            .timelines
            .entry(parent_tab_id.to_string())
            .or_default();
        if let Some(TimelineItem::SubAgent {
            agent_name,
            sub_agent_mode,
            ..
        }) = list.iter_mut().find(|item| {
            matches!(item, TimelineItem::SubAgent { child_tab_id, .. } if child_tab_id == &child.tab_id)
        }) {
            *agent_name = child.agent_name.clone();
            *sub_agent_mode = child.sub_agent_mode.clone();
            return;
        }
        let id = format!("subagent-{}", self.next_seq());
        let list = self
            .timelines
            .entry(parent_tab_id.to_string())
            .or_default();
        list.push(TimelineItem::SubAgent {
            id,
            child_tab_id: child.tab_id.clone(),
            agent_id: child.agent_id.clone(),
            agent_name: child.agent_name.clone(),
            sub_agent_mode: child.sub_agent_mode.clone(),
            summary: None,
            timestamp,
        });
    }

    fn next_seq(&mut self) -> u64 {
        self.seq_counter += 1;
        self.seq_counter
    }

    fn upsert_subagent_summary(&mut self, summary: SubAgentSummary, timestamp: u64) {
        let parent_id = summary.parent_tab_id.clone();
        let child_id = summary.sub_session_id.clone();
        let new_id = self.next_id("subagent");
        let list = self.timelines.entry(parent_id).or_default();
        if let Some(TimelineItem::SubAgent {
            agent_id,
            agent_name,
            sub_agent_mode,
            summary: slot,
            ..
        }) = list.iter_mut().find(|item| {
            matches!(item, TimelineItem::SubAgent { child_tab_id, .. } if child_tab_id == &child_id)
        }) {
            *agent_id = summary.agent_id.clone();
            *agent_name = summary.agent_name.clone();
            *sub_agent_mode = Some(summary.sub_agent_mode.clone());
            *slot = Some(summary);
        } else {
            list.push(TimelineItem::SubAgent {
                id: new_id,
                child_tab_id: child_id,
                agent_id: summary.agent_id.clone(),
                agent_name: summary.agent_name.clone(),
                sub_agent_mode: Some(summary.sub_agent_mode.clone()),
                summary: Some(summary),
                timestamp,
            });
        }
    }

    pub fn apply_ws_envelope(&mut self, envelope: WsEnvelope, is_replay: bool) {
        let tab_id = envelope.tab_id.clone();
        let ts = envelope.timestamp;
        let payload = envelope.payload.clone();

        match envelope.event_type {
            WsEventType::SessionCreated => {
                let Ok(mut snap) = serde_json::from_value::<SessionSnapshot>(payload) else {
                    return;
                };
                if let Some(existing) = self.sessions.get(&snap.tab_id) {
                    if snap.status == TabStatus::Starting && existing.status != TabStatus::Starting {
                        snap.status = existing.status;
                    }
                    if snap.acp_session_id.is_none() {
                        snap.acp_session_id = existing.acp_session_id.clone();
                    }
                    if snap.title.is_none() {
                        snap.title = existing.title.clone();
                    }
                    if snap.updated_at.is_none() {
                        snap.updated_at = existing.updated_at.clone();
                    }
                    if snap.error_message.is_none() {
                        snap.error_message = existing.error_message.clone();
                    }
                    if snap.config_options.is_empty() {
                        snap.config_options = existing.config_options.clone();
                    }
                    if snap.applied_session_mode.is_none() {
                        snap.applied_session_mode = existing.applied_session_mode.clone();
                    }
                    if snap.applied_model.is_none() {
                        snap.applied_model = existing.applied_model.clone();
                    }
                    if snap.available_commands.is_empty() {
                        snap.available_commands = existing.available_commands.clone();
                    }
                }

                let parent_id = snap.parent_tab_id.clone();
                let child_id = snap.tab_id.clone();
                self.sessions.insert(child_id.clone(), snap.clone());

                if let Some(ref pid) = parent_id {
                    if let Some(parent) = self.sessions.get_mut(pid)
                        && !parent.child_tab_ids.contains(&child_id)
                    {
                        parent.child_tab_ids.push(child_id.clone());
                    }
                    self.ensure_subagent_timeline_item(pid, &snap, ts);
                }

                if !self.session_order.contains(&child_id) {
                    self.session_order.push(child_id.clone());
                }
                if self.active_tab_id.is_none() && parent_id.is_none() {
                    self.active_tab_id = Some(child_id.clone());
                }
                if self.split_mode
                    && self.secondary_tab_id.is_none()
                    && parent_id.as_deref() == self.active_tab_id.as_deref()
                {
                    self.secondary_tab_id = Some(child_id);
                }
            }
            WsEventType::SessionStatus => {
                if let Some(existing) = self.sessions.get_mut(&tab_id) {
                    if let Some(st_val) = payload.get("status")
                        && let Ok(status) = serde_json::from_value::<TabStatus>(st_val.clone())
                    {
                        existing.status = status;
                        if status != TabStatus::Error {
                            if let Some(err) = payload.get("error_message").and_then(|v| v.as_str()) {
                                existing.error_message = Some(err.to_string());
                            } else {
                                existing.error_message = None;
                            }
                        } else if let Some(err) = payload.get("error_message").and_then(|v| v.as_str()) {
                            existing.error_message = Some(err.to_string());
                        }
                        if !matches!(status, TabStatus::Idle | TabStatus::Running | TabStatus::Starting) {
                            // keep
                        }
                        if matches!(status, TabStatus::Idle | TabStatus::Error | TabStatus::Closed) {
                            self.active_url_elicitations.remove(&tab_id);
                        }
                        if status != TabStatus::Running
                            && let Some(list) = self.timelines.get_mut(&tab_id)
                        {
                            Self::finalize_trailing_thought(list, ts);
                        }
                    }
                    if let Some(sid) = payload.get("acp_session_id").and_then(|v| v.as_str()) {
                        existing.acp_session_id = Some(sid.to_string());
                    }
                    if let Some(title_val) = payload.get("title") {
                        existing.title = title_val.as_str().map(str::to_string);
                    }
                    if let Some(upd) = payload.get("updated_at") {
                        existing.updated_at = upd.as_str().map(str::to_string);
                    }
                    if let Some(orig) = payload.get("origin")
                        && let Ok(o) = serde_json::from_value::<SessionOrigin>(orig.clone())
                    {
                        existing.origin = o;
                    }
                    if let Some(caps) = payload.get("session_capabilities")
                        && let Ok(c) = serde_json::from_value::<AgentSessionCapabilities>(caps.clone())
                    {
                        existing.session_capabilities = c;
                    }
                    if let Some(sm) = payload.get("session_modes")
                        && let Ok(parsed) = serde_json::from_value::<SessionModesSnapshot>(sm.clone())
                    {
                        existing.session_modes = Some(parsed);
                    }
                    if let Some(am) = payload.get("applied_session_mode").and_then(|v| v.as_str()) {
                        existing.applied_session_mode = Some(am.to_string());
                    }
                    if let Some(amod) = payload.get("applied_model").and_then(|v| v.as_str()) {
                        existing.applied_model = Some(amod.to_string());
                    }
                    if let Some(ce) = payload.get("collaboration_enabled").and_then(|v| v.as_bool()) {
                        existing.collaboration_enabled = ce;
                    }
                    if let Some(mi) = payload.get("mcp_injected").and_then(|v| v.as_bool()) {
                        existing.mcp_injected = mi;
                    }
                    if let Some(md) = payload.get("max_depth").and_then(|v| v.as_u64()) {
                        existing.max_depth = md as u8;
                    }
                    if let Some(collab_val) = payload.get("collaboration")
                        && !collab_val.is_null()
                        && let Ok(parsed) = serde_json::from_value::<CollaborationConfig>(collab_val.clone())
                    {
                        existing.collaboration = Some(parsed);
                    }
                    if let Some(used) = payload.get("context_used").and_then(|v| v.as_u64()) {
                        existing.context_used = Some(used);
                    }
                    if let Some(win) = payload.get("context_window").and_then(|v| v.as_u64())
                        && win > 0
                    {
                        existing.context_window = Some(win);
                    }
                    if let Some(tu) = payload.get("token_usage")
                        && let Ok(usage) = serde_json::from_value::<TokenUsageBreakdown>(tu.clone())
                    {
                        existing.token_usage = Some(usage);
                    }
                    if let Some(opts) = payload.get("config_options")
                        && let Ok(parsed) = serde_json::from_value::<Vec<SessionConfigOption>>(opts.clone())
                    {
                        existing.config_options = parsed;
                    }
                    if let Some(cmds) = payload.get("available_commands")
                        && let Ok(parsed) = serde_json::from_value::<Vec<AvailableCommand>>(cmds.clone())
                    {
                        existing.available_commands = parsed;
                    }
                }
                let st_str = payload
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let stop_str = payload
                    .get("stop_reason")
                    .and_then(|v| v.as_str())
                    .map(|r| format!(" ({r})"))
                    .unwrap_or_default();
                let raw_env = serde_json::to_value(&payload).unwrap_or(Value::Null);
                self.append_log(
                    &tab_id,
                    LogCategory::Acp,
                    ts,
                    format!("status -> {st_str}{stop_str}"),
                    &raw_env,
                );
            }
            WsEventType::SubAgentUpdated => {
                if let Ok(summary) = serde_json::from_value::<SubAgentSummary>(payload.clone()) {
                    let parent_id = summary.parent_tab_id.clone();
                    let child_title = summary.title.clone();
                    let status_s = format!("{:?}", summary.status);
                    self.upsert_subagent_summary(summary, ts);
                    self.append_log(
                        &parent_id,
                        LogCategory::Acp,
                        ts,
                        format!("sub_agent_updated: {child_title} -> {status_s}"),
                        &payload,
                    );
                }
            }
            WsEventType::SessionUpdate => {
                if let Some(update) = payload.get("update") {
                    let kind = update
                        .get("sessionUpdate")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    match kind {
                        "current_mode_update" => {
                            if let Some(mode_id) = update.get("currentModeId").and_then(|v| v.as_str())
                                && let Some(existing) = self.sessions.get_mut(&tab_id)
                            {
                                if let Some(modes) = existing.session_modes.as_mut() {
                                    modes.current_mode_id = mode_id.to_string();
                                }
                                if existing.depth > 0 {
                                    existing.applied_session_mode = Some(mode_id.to_string());
                                }
                            }
                        }
                        "usage_update" => {
                            if let Some(existing) = self.sessions.get_mut(&tab_id) {
                                if let Some(used) = update.get("used").and_then(|v| v.as_u64()) {
                                    existing.context_used = Some(used);
                                }
                                if let Some(size) = update.get("size").and_then(|v| v.as_u64())
                                    && size > 0
                                {
                                    existing.context_window = Some(size);
                                }
                                if let Some(cost_v) = update.get("cost")
                                    && let Ok(cost) = serde_json::from_value::<SessionCost>(cost_v.clone())
                                {
                                    existing.session_cost = Some(cost);
                                }
                            }
                        }
                        "config_option_update" => {
                            if let Some(opts_v) = update.get("configOptions")
                                && let Ok(opts) = serde_json::from_value::<Vec<SessionConfigOption>>(opts_v.clone())
                                && let Some(existing) = self.sessions.get_mut(&tab_id)
                            {
                                if let Some(model_val) = opts.iter().find_map(|o| {
                                    if o.category == Some(SessionConfigOptionCategory::Model)
                                        || o.id.to_string().eq_ignore_ascii_case("model")
                                    {
                                        match &o.kind {
                                            SessionConfigKind::Select(sel) => {
                                                let s = sel.current_value.to_string();
                                                (!s.trim().is_empty()).then_some(s)
                                            }
                                            _ => None,
                                        }
                                    } else {
                                        None
                                    }
                                }) {
                                    existing.applied_model = Some(model_val);
                                }
                                existing.config_options = opts;
                            }
                        }
                        "available_commands_update" => {
                            if let Some(cmds_v) = update.get("availableCommands")
                                && let Ok(cmds) = serde_json::from_value::<Vec<AvailableCommand>>(cmds_v.clone())
                                && let Some(existing) = self.sessions.get_mut(&tab_id)
                            {
                                existing.available_commands = cmds;
                            }
                        }
                        "session_info_update" => {
                            if let Some(existing) = self.sessions.get_mut(&tab_id) {
                                if let Some(tv) = update.get("title") {
                                    existing.title = tv
                                        .as_str()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(str::to_string);
                                }
                                if let Some(uv) = update.get("updatedAt") {
                                    existing.updated_at = uv.as_str().map(str::to_string);
                                }
                            }
                        }
                        "agent_message_chunk" => {
                            let text = update
                                .get("content")
                                .and_then(|c| c.get("text"))
                                .and_then(|t| t.as_str())
                                .unwrap_or("");
                            let msg_id = update
                                .get("messageId")
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            if !text.is_empty() {
                                let new_id = self.next_id("msg");
                                let list = self.timelines.entry(tab_id.clone()).or_default();
                                Self::finalize_trailing_thought(list, ts);
                                let merged = match list.last_mut() {
                                    Some(TimelineItem::Assistant {
                                        text: prev_text,
                                        message_id: prev_mid,
                                        ..
                                    }) if prev_mid.is_none()
                                        || msg_id.is_none()
                                        || *prev_mid == msg_id =>
                                    {
                                        prev_text.push_str(text);
                                        if prev_mid.is_none() {
                                            *prev_mid = msg_id.clone();
                                        }
                                        true
                                    }
                                    _ => false,
                                };
                                if !merged {
                                    list.push(TimelineItem::Assistant {
                                        id: new_id,
                                        text: text.to_string(),
                                        timestamp: ts,
                                        message_id: msg_id,
                                    });
                                }
                            }
                        }
                        "agent_thought_chunk" => {
                            let text = update
                                .get("content")
                                .and_then(|c| c.get("text"))
                                .and_then(|t| t.as_str())
                                .unwrap_or("");
                            let msg_id = update
                                .get("messageId")
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            if !text.is_empty() {
                                let new_id = self.next_id("thought");
                                let list = self.timelines.entry(tab_id.clone()).or_default();
                                let merged = match list.last_mut() {
                                    Some(TimelineItem::Thought {
                                        text: prev_text,
                                        updated_at,
                                        message_id: prev_mid,
                                        ..
                                    }) if prev_mid.is_none()
                                        || msg_id.is_none()
                                        || *prev_mid == msg_id =>
                                    {
                                        prev_text.push_str(text);
                                        *updated_at = Some(ts);
                                        if prev_mid.is_none() {
                                            *prev_mid = msg_id.clone();
                                        }
                                        true
                                    }
                                    _ => false,
                                };
                                if !merged {
                                    list.push(TimelineItem::Thought {
                                        id: new_id,
                                        text: text.to_string(),
                                        timestamp: ts,
                                        updated_at: Some(ts),
                                        ended_at: None,
                                        message_id: msg_id,
                                        collapsed: true,
                                    });
                                }
                            }
                        }
                        "user_message_chunk" => {
                            let text = update
                                .get("content")
                                .and_then(|c| c.get("text"))
                                .and_then(|t| t.as_str())
                                .unwrap_or("");
                            let msg_id = update
                                .get("messageId")
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            let is_local = update
                                .get("_hmuxLocalPrompt")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            if !text.is_empty() {
                                let new_id = self.next_id("user");
                                let list = self.timelines.entry(tab_id.clone()).or_default();
                                Self::finalize_trailing_thought(list, ts);
                                let handled = if !is_replay {
                                    match list.last_mut() {
                                        Some(TimelineItem::User {
                                            text: prev_text,
                                            local,
                                            message_id: prev_mid,
                                            ..
                                        }) if *local && prev_text == text => {
                                            *local = false;
                                            if prev_mid.is_none() {
                                                *prev_mid = msg_id.clone();
                                            }
                                            true
                                        }
                                        _ => false,
                                    }
                                } else {
                                    false
                                };
                                if !handled {
                                    if is_local {
                                        list.push(TimelineItem::User {
                                            id: new_id,
                                            text: text.to_string(),
                                            timestamp: ts,
                                            message_id: msg_id,
                                            local: false,
                                        });
                                    } else {
                                        let merged = match list.last_mut() {
                                            Some(TimelineItem::User {
                                                text: prev_text,
                                                local: false,
                                                message_id: prev_mid,
                                                ..
                                            }) if (prev_mid.is_some() && *prev_mid == msg_id)
                                                || (prev_mid.is_none() && msg_id.is_none()) =>
                                            {
                                                prev_text.push_str(text);
                                                if prev_mid.is_none() {
                                                    *prev_mid = msg_id.clone();
                                                }
                                                true
                                            }
                                            _ => false,
                                        };
                                        if !merged {
                                            list.push(TimelineItem::User {
                                                id: new_id,
                                                text: text.to_string(),
                                                timestamp: ts,
                                                message_id: msg_id,
                                                local: false,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                        "tool_call" => {
                            if let Ok(tc) = serde_json::from_value::<ToolCallData>(update.clone()) {
                                let has_diff = tc
                                    .content
                                    .iter()
                                    .any(|c| c.get("type").and_then(|v| v.as_str()) == Some("diff"));
                                let new_id = self.next_id("tool");
                                let list = self.timelines.entry(tab_id.clone()).or_default();
                                Self::finalize_trailing_thought(list, ts);
                                if let Some(TimelineItem::Tool { tool: prev, collapsed, .. }) = list
                                    .iter_mut()
                                    .find(|i| matches!(i, TimelineItem::Tool { tool, .. } if tool.tool_call_id == tc.tool_call_id))
                                {
                                    *prev = tc;
                                    if has_diff {
                                        *collapsed = false;
                                    }
                                } else {
                                    list.push(TimelineItem::Tool {
                                        id: new_id,
                                        tool: tc,
                                        timestamp: ts,
                                        collapsed: !has_diff,
                                        diff_split: false,
                                    });
                                }
                            }
                        }
                        "tool_call_update" => {
                            if let Some(tc_id) = update.get("toolCallId").and_then(|v| v.as_str()) {
                                let new_id = self.next_id("tool");
                                let list = self.timelines.entry(tab_id.clone()).or_default();
                                Self::finalize_trailing_thought(list, ts);
                                if let Some(TimelineItem::Tool { tool: prev, collapsed, .. }) = list
                                    .iter_mut()
                                    .find(|i| matches!(i, TimelineItem::Tool { tool, .. } if tool.tool_call_id == tc_id))
                                {
                                    if let Some(t) = update.get("title").and_then(|v| v.as_str()) {
                                        prev.title = t.to_string();
                                    }
                                    if let Some(n) = update.get("name").and_then(|v| v.as_str()) {
                                        prev.name = Some(n.to_string());
                                    }
                                    if let Some(k) = update.get("kind").and_then(|v| v.as_str()) {
                                        prev.kind = Some(k.to_string());
                                    }
                                    if let Some(s) = update.get("status").and_then(|v| v.as_str()) {
                                        prev.status = Some(s.to_string());
                                    }
                                    if let Some(arr) = update.get("content").and_then(|v| v.as_array()) {
                                        prev.content = arr.clone();
                                        if arr.iter().any(|c| c.get("type").and_then(|v| v.as_str()) == Some("diff")) {
                                            *collapsed = false;
                                        }
                                    }
                                    if let Some(locs) = update.get("locations")
                                        && let Ok(parsed) = serde_json::from_value::<Vec<ToolCallLocation>>(locs.clone())
                                    {
                                        prev.locations = parsed;
                                    }
                                    if let Some(ri) = update.get("rawInput") {
                                        prev.raw_input = Some(ri.clone());
                                    }
                                    if let Some(ro) = update.get("rawOutput") {
                                        prev.raw_output = Some(ro.clone());
                                    }
                                } else {
                                    let tc = serde_json::from_value::<ToolCallData>(update.clone())
                                        .unwrap_or(ToolCallData {
                                            tool_call_id: tc_id.to_string(),
                                            title: update
                                                .get("title")
                                                .or_else(|| update.get("name"))
                                                .and_then(|v| v.as_str())
                                                .unwrap_or("Tool call")
                                                .to_string(),
                                            name: None,
                                            kind: None,
                                            status: None,
                                            content: Vec::new(),
                                            locations: Vec::new(),
                                            raw_input: None,
                                            raw_output: None,
                                        });
                                    let has_diff = tc.content.iter().any(|c| c.get("type").and_then(|v| v.as_str()) == Some("diff"));
                                    list.push(TimelineItem::Tool {
                                        id: new_id,
                                        tool: tc,
                                        timestamp: ts,
                                        collapsed: !has_diff,
                                        diff_split: false,
                                    });
                                }
                            }
                        }
                        "plan" => {
                            let entries = update
                                .get("entries")
                                .and_then(|e| serde_json::from_value::<Vec<PlanEntry>>(e.clone()).ok())
                                .unwrap_or_default();
                            let new_id = self.next_id("plan");
                            let list = self.timelines.entry(tab_id.clone()).or_default();
                            Self::finalize_trailing_thought(list, ts);
                            if let Some(TimelineItem::Plan { entries: e, markdown, timestamp, .. }) =
                                list.iter_mut().find(|i| matches!(i, TimelineItem::Plan { .. }))
                            {
                                *e = entries;
                                *markdown = None;
                                *timestamp = ts;
                            } else {
                                list.push(TimelineItem::Plan {
                                    id: new_id,
                                    entries,
                                    markdown: None,
                                    timestamp: ts,
                                });
                            }
                        }
                        "plan_update" => {
                            if let Some(plan) = update.get("plan") {
                                let entries = plan
                                    .get("entries")
                                    .and_then(|e| serde_json::from_value::<Vec<PlanEntry>>(e.clone()).ok())
                                    .unwrap_or_default();
                                let md = plan
                                    .get("content")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string);
                                let new_id = self.next_id("plan");
                                let list = self.timelines.entry(tab_id.clone()).or_default();
                                Self::finalize_trailing_thought(list, ts);
                                if let Some(TimelineItem::Plan { entries: e, markdown, timestamp, .. }) =
                                    list.iter_mut().find(|i| matches!(i, TimelineItem::Plan { .. }))
                                {
                                    *e = entries;
                                    *markdown = md;
                                    *timestamp = ts;
                                } else {
                                    list.push(TimelineItem::Plan {
                                        id: new_id,
                                        entries,
                                        markdown: md,
                                        timestamp: ts,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                    let summary = if kind.is_empty() {
                        "session/update".to_string()
                    } else {
                        format!("session/update: {kind}")
                    };
                    self.append_log(&tab_id, LogCategory::Acp, ts, summary, &payload);
                }
            }
            WsEventType::PermissionRequested => {
                if let Ok(req) = serde_json::from_value::<PermissionRequestPayload>(payload.clone()) {
                    let req_id = req.request_id.clone();
                    let list = self.pending_permissions.entry(tab_id.clone()).or_default();
                    if !list.iter().any(|p| p.request_id == req_id) {
                        list.push(req);
                        if !is_replay {
                            self.set_toast("有新的 ACP 工具权限审批请求");
                        }
                    }
                    self.append_log(
                        &tab_id,
                        LogCategory::Acp,
                        ts,
                        format!("permission_requested ({req_id})"),
                        &payload,
                    );
                }
            }
            WsEventType::PermissionResolved => {
                if let Some(req_id) = payload.get("request_id").and_then(|v| v.as_str()) {
                    if let Some(list) = self.pending_permissions.get_mut(&tab_id) {
                        list.retain(|p| p.request_id != req_id);
                    }
                    self.append_log(
                        &tab_id,
                        LogCategory::Acp,
                        ts,
                        format!("permission_resolved ({req_id})"),
                        &payload,
                    );
                }
            }
            WsEventType::ElicitationRequested => {
                if let Ok(req) = serde_json::from_value::<ElicitationRequestPayload>(payload.clone()) {
                    let req_id = req.request_id.clone();
                    let mode_s = req.mode.clone();
                    let list = self.pending_elicitations.entry(tab_id.clone()).or_default();
                    if !list.iter().any(|p| p.request_id == req_id) {
                        list.push(req);
                        if !is_replay {
                            self.set_toast("有新的 ACP Elicitation 信息采集请求");
                        }
                    }
                    self.append_log(
                        &tab_id,
                        LogCategory::Acp,
                        ts,
                        format!("elicitation_requested ({mode_s}, {req_id})"),
                        &payload,
                    );
                    self.sync_pane_elicitation_forms();
                }
            }
            WsEventType::ElicitationResolved => {
                if let Some(req_id) = payload.get("request_id").and_then(|v| v.as_str()) {
                    if let Some(list) = self.pending_elicitations.get_mut(&tab_id) {
                        list.retain(|p| p.request_id != req_id);
                    }
                    self.append_log(
                        &tab_id,
                        LogCategory::Acp,
                        ts,
                        format!("elicitation_resolved ({req_id})"),
                        &payload,
                    );
                    self.sync_pane_elicitation_forms();
                }
            }
            WsEventType::ElicitationCompleted => {
                let eid = payload
                    .get("elicitationId")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                if let Some(list) = self.active_url_elicitations.get_mut(&tab_id) {
                    if let Some(ref target) = eid {
                        list.retain(|u| u.elicitation_id != *target);
                    } else {
                        list.clear();
                    }
                }
                self.append_log(
                    &tab_id,
                    LogCategory::Acp,
                    ts,
                    format!("elicitation/complete ({})", eid.as_deref().unwrap_or("done")),
                    &payload,
                );
            }
            WsEventType::ApprovalsSynced => {
                if let Ok(snap) =
                    serde_json::from_value::<crate::protocol::PendingApprovalsSnapshot>(
                        payload.clone(),
                    )
                {
                    let mut next_perms: HashMap<String, Vec<PermissionRequestPayload>> =
                        HashMap::new();
                    for (tid, items) in snap.permissions {
                        let parsed: Vec<PermissionRequestPayload> = items
                            .into_iter()
                            .filter_map(|v| serde_json::from_value(v).ok())
                            .collect();
                        if !parsed.is_empty() {
                            next_perms.insert(tid, parsed);
                        }
                    }
                    let mut next_elicits: HashMap<String, Vec<ElicitationRequestPayload>> =
                        HashMap::new();
                    for (tid, items) in snap.elicitations {
                        let parsed: Vec<ElicitationRequestPayload> = items
                            .into_iter()
                            .filter_map(|v| serde_json::from_value(v).ok())
                            .collect();
                        if !parsed.is_empty() {
                            next_elicits.insert(tid, parsed);
                        }
                    }
                    self.pending_permissions = next_perms;
                    self.pending_elicitations = next_elicits;
                    self.sync_pane_elicitation_forms();
                }
            }
            WsEventType::AgentStderr => {
                let line = payload
                    .get("line")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                self.append_log(&tab_id, LogCategory::Stderr, ts, line.clone(), &Value::String(line));
            }
            WsEventType::SessionClosed => {
                self.sessions.remove(&tab_id);
                for s in self.sessions.values_mut() {
                    s.child_tab_ids.retain(|id| id != &tab_id);
                }
                self.session_order.retain(|id| id != &tab_id);
                if self.active_tab_id.as_deref() == Some(&tab_id) {
                    self.active_tab_id = self
                        .secondary_tab_id
                        .as_ref()
                        .filter(|id| *id != &tab_id)
                        .cloned()
                        .or_else(|| self.session_order.first().cloned());
                }
                if self.secondary_tab_id.as_deref() == Some(&tab_id)
                    || self.secondary_tab_id == self.active_tab_id
                {
                    self.secondary_tab_id = None;
                }
                self.pending_permissions.remove(&tab_id);
                self.pending_elicitations.remove(&tab_id);
                self.active_url_elicitations.remove(&tab_id);
                self.sync_pane_elicitation_forms();
            }
            WsEventType::AgentQuotaUpdated => {
                if let Ok(snap) =
                    serde_json::from_value::<crate::protocol::AgentQuotaSnapshot>(envelope.payload)
                {
                    self.quotas_by_agent.insert(snap.agent_id.clone(), snap);
                }
            }
            WsEventType::TurnChangesUpdated => {
                if let Ok(summary) =
                    serde_json::from_value::<SessionTurnChangesSummary>(envelope.payload)
                {
                    self.turn_changes_by_tab
                        .insert(summary.tab_id.clone(), summary);
                }
            }
        }
    }

    pub fn sync_pane_elicitation_forms(&mut self) {
        for target in [PaneTarget::Primary, PaneTarget::Secondary] {
            let tab_opt = match target {
                PaneTarget::Primary => self.active_tab_id.clone(),
                PaneTarget::Secondary => self.secondary_tab_id.clone(),
            };
            let next_req = tab_opt
                .as_deref()
                .and_then(|tid| self.pending_elicitations.get(tid))
                .and_then(|q| q.first())
                .cloned();
            let pane = self.pane_state_mut(target);
            match next_req {
                Some(req) if req.mode == "form" => {
                    let needs_init = pane
                        .elicit_form
                        .as_ref()
                        .is_none_or(|f| f.request_id != req.request_id);
                    if needs_init {
                        pane.elicit_form = Some(ElicitationFormState::from_request(&req));
                    }
                }
                _ => {
                    pane.elicit_form = None;
                }
            }
        }
    }

    pub fn all_pending_permissions(&self) -> Vec<(String, PermissionRequestPayload)> {
        let mut out = Vec::new();
        for tab_id in &self.session_order {
            if let Some(list) = self.pending_permissions.get(tab_id) {
                for req in list {
                    out.push((tab_id.clone(), req.clone()));
                }
            }
        }
        out
    }

    pub fn all_pending_elicitations(&self) -> Vec<(String, ElicitationRequestPayload)> {
        let mut out = Vec::new();
        for tab_id in &self.session_order {
            if let Some(list) = self.pending_elicitations.get(tab_id) {
                for req in list {
                    out.push((tab_id.clone(), req.clone()));
                }
            }
        }
        out
    }

    pub fn total_pending_count(&self) -> usize {
        let perms: usize = self.pending_permissions.values().map(Vec::len).sum();
        let elicits: usize = self.pending_elicitations.values().map(Vec::len).sum();
        perms + elicits
    }

    pub fn visible_sidebar_nodes(&self) -> Vec<(String, usize)> {
        let mut result = Vec::new();
        let q = self.sidebar_query.as_str().trim().to_ascii_lowercase();

        let has_waiting = |node: &SessionSnapshot, sessions: &HashMap<String, SessionSnapshot>| -> bool {
            let mut stack = vec![node.tab_id.clone()];
            while let Some(id) = stack.pop() {
                if let Some(s) = sessions.get(&id) {
                    let pending = !self.pending_permissions.get(&id).is_none_or(Vec::is_empty)
                        || !self.pending_elicitations.get(&id).is_none_or(Vec::is_empty);
                    if matches!(
                        s.status,
                        TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                    ) || pending
                    {
                        return true;
                    }
                    for cid in &s.child_tab_ids {
                        stack.push(cid.clone());
                    }
                }
            }
            false
        };

        let has_running = |node: &SessionSnapshot, sessions: &HashMap<String, SessionSnapshot>| -> bool {
            let mut stack = vec![node.tab_id.clone()];
            while let Some(id) = stack.pop() {
                if let Some(s) = sessions.get(&id) {
                    if s.status == TabStatus::Running {
                        return true;
                    }
                    for cid in &s.child_tab_ids {
                        stack.push(cid.clone());
                    }
                }
            }
            false
        };

        let matches_node = |node: &SessionSnapshot| -> bool {
            let text_ok = q.is_empty()
                || node.agent_name.to_ascii_lowercase().contains(&q)
                || node.agent_id.to_ascii_lowercase().contains(&q)
                || node.cwd.to_string_lossy().to_ascii_lowercase().contains(&q)
                || node.tab_id.to_ascii_lowercase().contains(&q)
                || node
                    .title
                    .as_deref()
                    .is_some_and(|t| t.to_ascii_lowercase().contains(&q));
            let status_ok = match self.sidebar_filter {
                SidebarFilter::All => true,
                SidebarFilter::Running => has_running(node, &self.sessions),
                SidebarFilter::Waiting => has_waiting(node, &self.sessions),
            };
            text_ok && status_ok
        };

        fn visit(
            state: &TuiState,
            tab_id: &str,
            depth: usize,
            matches_node: &dyn Fn(&SessionSnapshot) -> bool,
            out: &mut Vec<(String, usize)>,
        ) {
            let Some(node) = state.sessions.get(tab_id) else {
                return;
            };
            let mut child_out = Vec::new();
            for cid in &node.child_tab_ids {
                visit(state, cid, depth + 1, matches_node, &mut child_out);
            }
            if matches_node(node) || !child_out.is_empty() {
                out.push((tab_id.to_string(), depth));
                out.extend(child_out);
            }
        }

        for id in &self.session_order {
            if let Some(node) = self.sessions.get(id)
                && node.parent_tab_id.is_none()
            {
                visit(self, id, 0, &matches_node, &mut result);
            }
        }
        result
    }
}
