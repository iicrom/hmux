pub mod log_drawer;
pub mod modals;
pub mod session_pane;
pub mod side_panel;
pub mod sidebar;
pub mod top_bar;

use crate::protocol::{QuotaStatus, now_millis};
use crate::tui::markdown::truncate_to_width;
use crate::tui::selection::{HitMap, HitTarget, PaneSelection, apply_selection_and_extract};
use crate::tui::state::{
    ActiveModal, FocusZone, InteractionMode, PaneTarget, SidePanelKind, TuiState,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Default)]
pub struct UiRenderOutcome {
    pub primary_info: session_pane::PaneRenderInfo,
    pub secondary_info: session_pane::PaneRenderInfo,
    pub extracted_selection: String,
    pub terminal_area: Rect,
    pub sidebar_area: Option<Rect>,
    pub stage_area: Rect,
    pub panes_area: Rect,
    pub drawer_area: Option<Rect>,
    pub split_vertical: bool,
}

pub fn render_app(
    frame: &mut Frame,
    state: &TuiState,
    hits: &mut HitMap,
    selection: Option<&PaneSelection>,
) -> UiRenderOutcome {
    hits.clear();
    let area = frame.area();
    let mut outcome = UiRenderOutcome {
        terminal_area: area,
        ..Default::default()
    };

    if area.width < 20 || area.height < 8 {
        frame.render_widget(Paragraph::new("Terminal too small for hmux TUI"), area);
        return outcome;
    }

    frame.render_widget(
        Block::default().style(Style::default().bg(state.theme.bg_app)),
        area,
    );

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // top bar
            Constraint::Min(4),    // workbench
            Constraint::Length(1), // status bar
        ])
        .split(area);

    top_bar::render_top_bar(frame, root[0], state, hits);

    // Narrow tmux split pane adaptation: if width < 76, sidebar is drawn as overlay when open
    let narrow_sidebar_overlay = area.width < 76;
    let docked_sidebar = !state.sidebar_collapsed && !narrow_sidebar_overlay;

    let stage_area = if docked_sidebar {
        let max_sw = if area.width < 100 { 26 } else { area.width.saturating_sub(36) };
        let sw = state
            .prefs
            .sidebar_width
            .min(max_sw)
            .max(20);
        let hsplit = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(sw), Constraint::Min(24)])
            .split(root[1]);
        sidebar::render_sidebar(frame, hsplit[0], state, hits);
        hits.push_hit(
            Rect::new(
                hsplit[0].right().saturating_sub(1),
                hsplit[0].y,
                1,
                hsplit[0].height,
            ),
            HitTarget::SidebarResizeHandle,
        );
        outcome.sidebar_area = Some(hsplit[0]);
        hsplit[1]
    } else {
        root[1]
    };
    outcome.stage_area = stage_area;

    // Main stage vertically split if log drawer is open. The drawer yields space so the panes keep
    // a header, chat rows and a usable composer.
    const MIN_PANE_ROWS: u16 = 10;
    let panes_area = if state.drawer_open && stage_area.height >= MIN_PANE_ROWS + 6 {
        let dh = state
            .prefs
            .drawer_height
            .min(stage_area.height.saturating_sub(MIN_PANE_ROWS))
            .max(5);
        let vsplit = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(MIN_PANE_ROWS), Constraint::Length(dh)])
            .split(stage_area);
        log_drawer::render_log_drawer(frame, vsplit[1], state, hits);
        outcome.drawer_area = Some(vsplit[1]);
        vsplit[0]
    } else {
        stage_area
    };
    outcome.panes_area = panes_area;

    // Primary / Secondary split panes (side-by-side when >= 110 cols, stacked vertically on narrow tmux panes)
    // Each pane needs a header, chat rows, inline approval boxes and a composer, so stacking two
    // usable panes needs noticeably more height than placing them side by side.
    let side_panel_open = state.side_panel != SidePanelKind::None;
    let dock_side_panel =
        side_panel_open && area.width >= 110 && panes_area.width >= 60 && panes_area.height >= 12;

    let vertical_stack = area.width < 110;
    let can_split = !dock_side_panel
        && state.split_mode
        && panes_area.width >= 44
        && panes_area.height >= if vertical_stack { 20 } else { 12 };
    if dock_side_panel {
        let ratio = state.prefs.split_ratio.clamp(0.3, 0.7);
        let w1 = ((panes_area.width as f32 * ratio) as u16)
            .clamp(24, panes_area.width.saturating_sub(32).max(24));
        let sp = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(w1), Constraint::Length(1), Constraint::Min(30)])
            .split(panes_area);
        outcome.primary_info = session_pane::render_session_pane(
            frame,
            sp[0],
            state,
            state.active_tab_id.as_deref(),
            PaneTarget::Primary,
            hits,
        );
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled("│", Style::default().fg(state.theme.divider)));
                sp[1].height as usize
            ]),
            sp[1],
        );
        hits.push_hit(sp[1], HitTarget::SplitResizeHandle);
        side_panel::render_side_panel(frame, sp[2], state, false);
    } else if can_split {
        outcome.split_vertical = vertical_stack;
        let ratio = state.prefs.split_ratio.clamp(0.25, 0.75);
        if vertical_stack {
            let h1 = ((panes_area.height as f32 * ratio) as u16)
                .clamp(5, panes_area.height.saturating_sub(6).max(5));
            let sp = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(h1), Constraint::Length(1), Constraint::Min(5)])
                .split(panes_area);
            outcome.primary_info = session_pane::render_session_pane(
                frame,
                sp[0],
                state,
                state.active_tab_id.as_deref(),
                PaneTarget::Primary,
                hits,
            );
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    "─".repeat(sp[1].width as usize),
                    Style::default().fg(state.theme.divider),
                ))),
                sp[1],
            );
            hits.push_hit(sp[1], HitTarget::SplitResizeHandle);
            outcome.secondary_info = session_pane::render_session_pane(
                frame,
                sp[2],
                state,
                state.secondary_tab_id.as_deref(),
                PaneTarget::Secondary,
                hits,
            );
        } else {
            let w1 = ((panes_area.width as f32 * ratio) as u16)
                .clamp(20, panes_area.width.saturating_sub(21).max(20));
            let sp = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Length(w1), Constraint::Length(1), Constraint::Min(20)])
                .split(panes_area);
            outcome.primary_info = session_pane::render_session_pane(
                frame,
                sp[0],
                state,
                state.active_tab_id.as_deref(),
                PaneTarget::Primary,
                hits,
            );
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from(Span::styled("│", Style::default().fg(state.theme.divider)));
                    sp[1].height as usize
                ]),
                sp[1],
            );
            hits.push_hit(sp[1], HitTarget::SplitResizeHandle);
            outcome.secondary_info = session_pane::render_session_pane(
                frame,
                sp[2],
                state,
                state.secondary_tab_id.as_deref(),
                PaneTarget::Secondary,
                hits,
            );
        }
    } else {
        outcome.primary_info = session_pane::render_session_pane(
            frame,
            panes_area,
            state,
            state.active_tab_id.as_deref(),
            PaneTarget::Primary,
            hits,
        );
    }

    // If narrow overlay mode and sidebar is open, draw sidebar floating on left
    if narrow_sidebar_overlay && !state.sidebar_collapsed {
        let ov_w = state.prefs.sidebar_width.min(area.width.saturating_sub(4)).max(24);
        let ov_r = Rect::new(root[1].x, root[1].y, ov_w, root[1].height);
        modals::clear_overlay_rect(frame, ov_r);
        sidebar::render_sidebar(frame, ov_r, state, hits);
    }

    // Apply bounded single-pane mouse text selection highlight & extract text BEFORE rendering modals
    if let Some(sel) = selection
        && matches!(state.modal, ActiveModal::None)
    {
        outcome.extracted_selection =
            apply_selection_and_extract(frame.buffer_mut(), sel, &state.theme);
    }

    // Bottom status / key-hint bar
    render_footer(frame, root[2], state);

    // Narrow-terminal modal fallback for SidePanel (Turn Changes / Git Status)
    if side_panel_open && !dock_side_panel && matches!(state.modal, ActiveModal::None) {
        let mw = ((area.width as f32 * 0.94) as u16)
            .clamp(24, area.width.saturating_sub(2).max(24));
        let mh = ((area.height as f32 * 0.88) as u16)
            .clamp(10, area.height.saturating_sub(2).max(10));
        let mx = area.x + area.width.saturating_sub(mw) / 2;
        let my = area.y + area.height.saturating_sub(mh) / 2;
        let ov_r = Rect::new(mx, my, mw, mh);
        modals::clear_overlay_rect(frame, ov_r);
        side_panel::render_side_panel(frame, ov_r, state, true);
    }

    // Modal overlays (drawn above the dimmed backdrop)
    let modal_cursor = modals::render_active_modal(frame, area, state, hits);

    // Position terminal cursor in Input mode or active modal text input
    let active_cursor = if !matches!(state.modal, ActiveModal::None) {
        modal_cursor
    } else if state.mode == InteractionMode::Input {
        match state.focus {
            FocusZone::PrimaryPane => outcome.primary_info.cursor_pos,
            FocusZone::SecondaryPane => outcome.secondary_info.cursor_pos,
            _ => None,
        }
    } else {
        None
    };

    if let Some((cx, cy)) = active_cursor
        && cx < area.right()
        && cy < area.bottom()
    {
        frame.set_cursor_position((cx, cy));
    }

    outcome
}

fn footer_right(state: &TuiState) -> Option<(String, Color)> {
    let th = &state.theme;
    let now = now_millis();
    if let Some((msg, ts)) = state.toast.as_ref()
        && now.saturating_sub(*ts) < 4000
    {
        return Some((msg.clone(), th.accent_secondary));
    }

    let mut parts: Vec<String> = Vec::new();
    if let Some(tid) = state.focused_tab_id()
        && let Some(session) = state.sessions.get(tid)
    {
        if let (Some(used), Some(win)) = (session.context_used, session.context_window)
            && win > 0
        {
            let pct = ((used as f64 / win as f64) * 100.0).round();
            parts.push(format!("上下文 {pct}%"));
        }
        if let Some(quota) = state.quotas_by_agent.get(&session.agent_id) {
            if let Some(summary) = quota
                .summary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                parts.push(format!("额度 {}", truncate_to_width(summary, 22)));
            } else if quota.status == QuotaStatus::Exhausted {
                parts.push("额度 已用尽".to_string());
            }
        }
    }

    if parts.is_empty() {
        None
    } else {
        Some((parts.join(" · "), th.text_muted))
    }
}

fn render_footer(frame: &mut Frame, area: Rect, state: &TuiState) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let th = &state.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(th.bg_panel)),
        area,
    );

    let (mode_lbl, mode_bg, mode_fg) = match state.mode {
        InteractionMode::Input => (" 输入 ", th.accent, th.bg_app),
        InteractionMode::Normal => (" 导航 ", th.bg_surface, th.text_primary),
    };
    let pill_w = (UnicodeWidthStr::width(mode_lbl) as u16).min(area.width);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            mode_lbl,
            Style::default()
                .fg(mode_fg)
                .bg(mode_bg)
                .add_modifier(Modifier::BOLD),
        ))),
        Rect::new(area.x, area.y, pill_w, 1),
    );

    let right = footer_right(state);
    let right_w = right
        .as_ref()
        .map(|(text, _)| UnicodeWidthStr::width(text.as_str()) as u16 + 1)
        .unwrap_or(0)
        .min(area.width.saturating_sub(pill_w));
    if let Some((text, color)) = &right
        && right_w > 1
    {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(text, right_w.saturating_sub(1) as usize),
                Style::default().fg(*color),
            ))),
            Rect::new(area.right().saturating_sub(right_w), area.y, right_w, 1),
        );
    }

    let hints: &[(&str, &str)] = if state.side_panel != SidePanelKind::None
        && state.focus == FocusZone::SidePanel
    {
        &[
            ("[/]", "切轮次/提交"),
            ("↑↓", "选文件"),
            ("j/k", "滚Diff"),
            ("v", "Diff/快照"),
            ("r", "刷新"),
            ("Esc", "关闭"),
        ]
    } else {
        match state.mode {
            InteractionMode::Input => &[
                ("Enter", "发送"),
                ("Shift+Enter", "换行"),
                ("/", "命令"),
                ("⌥D", "变更"),
                ("⌥I", "Git"),
                ("Esc", "导航"),
            ],
            InteractionMode::Normal => &[
                ("i", "输入"),
                ("j/k", "滚动"),
                ("Tab", "焦点"),
                ("⌥D", "变更"),
                ("⌥I", "Git"),
                ("^P", "命令"),
            ],
        }
    };

    let hints_x = area.x + pill_w + 1;
    let avail = area
        .right()
        .saturating_sub(right_w + 2)
        .saturating_sub(hints_x) as usize;
    if avail == 0 {
        return;
    }

    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;
    for (idx, (key, label)) in hints.iter().enumerate() {
        let sep = if idx == 0 { "" } else { "  ·  " };
        let w = UnicodeWidthStr::width(sep)
            + UnicodeWidthStr::width(*key)
            + 1
            + UnicodeWidthStr::width(*label);
        if used + w > avail {
            break;
        }
        if !sep.is_empty() {
            spans.push(Span::styled(sep, Style::default().fg(th.text_muted)));
        }
        spans.push(Span::styled(
            *key,
            Style::default().fg(th.accent).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            format!(" {label}"),
            Style::default().fg(th.text_muted),
        ));
        used += w;
    }

    if !spans.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(hints_x, area.y, avail as u16, 1),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        AgentQuotaSnapshot, AgentSessionCapabilities, QuotaStatus, SessionOrigin, SessionSnapshot,
        SubAgentSummary, TabStatus,
    };
    use crate::tui::client::AgentInfo;
    use crate::tui::selection::{PaneSelection, ScrollTarget, SelectablePane};
    use crate::tui::state::{
        ActiveModal, AgentsConfigModalState, ApprovalCenterState, CommandPaletteState,
        ConfigSelectModalState, DebugLogEntry, DirectoryPickerState, ElicitationRequestPayload,
        LogCategory, NewModalTab, NewSessionModalState, PermissionOption,
        PermissionRequestPayload, PlanEntry, QuotaOverviewModalState, SessionCollabModalState,
        SidebarFilter, TimelineItem, ToolCallData, ToolCallLocation,
    };
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;

    const SIZES: [(u16, u16); 3] = [(60, 20), (100, 30), (160, 45)];

    fn agent(id: &str, name: &str, installed: bool) -> AgentInfo {
        AgentInfo {
            id: id.to_string(),
            name: name.to_string(),
            description: format!("{name} adapter"),
            command: id.to_string(),
            args: vec![],
            env: HashMap::new(),
            context_window: Some(200_000),
            allow_as_sub_agent: true,
            is_antigravity: false,
            sub_agent_modes: crate::config::SubAgentModeMapping::default(),
            sub_agent_models: crate::config::SubAgentModelConfig::default(),
            quota: None,
            quota_configured: false,
            quota_command_installed: false,
            installed,
            resolved_path: Some(format!("/usr/local/bin/{id}")),
        }
    }

    fn session(tab_id: &str, parent: Option<&str>, agent_id: &str, agent_name: &str) -> SessionSnapshot {
        SessionSnapshot {
            tab_id: tab_id.to_string(),
            parent_tab_id: parent.map(str::to_string),
            child_tab_ids: vec![],
            agent_id: agent_id.to_string(),
            agent_name: agent_name.to_string(),
            cwd: PathBuf::from("/Volumes/Untitled/Projects/hmux"),
            acp_session_id: Some(format!("acp-{tab_id}")),
            title: Some("梳理 hmux TUI 架构".to_string()),
            updated_at: None,
            origin: SessionOrigin::New,
            session_capabilities: AgentSessionCapabilities::default(),
            depth: if parent.is_some() { 1 } else { 0 },
            max_depth: 2,
            call_stack: vec![agent_id.to_string()],
            collaboration_enabled: parent.is_none(),
            mcp_injected: true,
            collaboration: None,
            sub_agent_mode: parent.map(|_| "read-only".to_string()),
            applied_session_mode: Some("default".to_string()),
            applied_model: Some("sonnet-4.5".to_string()),
            session_modes: None,
            status: TabStatus::Running,
            error_message: None,
            pid: Some(4242),
            context_used: Some(24_000),
            context_window: Some(200_000),
            session_cost: None,
            token_usage: None,
            config_options: vec![],
            available_commands: vec![],
        }
    }

    fn rich_timeline() -> Vec<TimelineItem> {
        vec![
            TimelineItem::User {
                id: "u1".into(),
                text: "帮我梳理目录结构".into(),
                timestamp: 1,
                message_id: None,
                local: false,
            },
            TimelineItem::Assistant {
                id: "a1".into(),
                text: "## 完成\n\n- 支持 `tmux` 渲染\n- 严格隔离单栏复制\n\n```rust\nfn main() {}\n```".into(),
                timestamp: 2,
                message_id: None,
            },
            TimelineItem::Thought {
                id: "t1".into(),
                text: "先看 Cargo.toml，再读 src/main.rs".into(),
                timestamp: 3,
                updated_at: Some(3),
                ended_at: Some(5_400),
                message_id: None,
                collapsed: false,
            },
            TimelineItem::Tool {
                id: "tc1".into(),
                tool: ToolCallData {
                    tool_call_id: "tc1".into(),
                    title: "src/tui/mod.rs".into(),
                    name: Some("Edit".into()),
                    kind: Some("edit".into()),
                    status: Some("completed".into()),
                    content: vec![json!({
                        "type": "diff",
                        "path": "src/tui/mod.rs",
                        "oldText": "let a = 1;\nlet b = 2;\n",
                        "newText": "let a = 1;\nlet b = 3;\nlet c = 4;\n"
                    })],
                    locations: vec![ToolCallLocation {
                        path: "src/tui/mod.rs".into(),
                        line: Some(2737),
                    }],
                    raw_input: Some(json!({ "path": "src/tui/mod.rs" })),
                    raw_output: Some(json!({ "ok": true })),
                },
                timestamp: 4,
                collapsed: false,
                diff_split: true,
            },
            TimelineItem::Plan {
                id: "p1".into(),
                entries: vec![
                    PlanEntry {
                        content: "重做主题".into(),
                        priority: "high".into(),
                        status: "completed".into(),
                    },
                    PlanEntry {
                        content: "重写侧栏".into(),
                        priority: "medium".into(),
                        status: "in_progress".into(),
                    },
                    PlanEntry {
                        content: "验证渲染".into(),
                        priority: "low".into(),
                        status: "pending".into(),
                    },
                ],
                markdown: None,
                timestamp: 5,
            },
            TimelineItem::SubAgent {
                id: "sa1".into(),
                child_tab_id: "tab-sub".into(),
                agent_id: "codex".into(),
                agent_name: "Codex CLI".into(),
                sub_agent_mode: Some("read-only".into()),
                summary: None::<SubAgentSummary>,
                timestamp: 6,
            },
        ]
    }

    fn mock_state() -> TuiState {
        let mut state = TuiState::new(
            PathBuf::from("/tmp/hmux-ui-test/does-not-exist/agents.json"),
            PathBuf::from("/Volumes/Untitled/Projects/hmux"),
            12345,
            "http://127.0.0.1:4321".to_string(),
        );
        state.ws_connected = true;
        state.tick = 3;
        state.agents = vec![
            agent("claude", "Claude Code", true),
            agent("codex", "Codex CLI", true),
            agent("gemini", "Gemini CLI", false),
        ];

        let mut root = session("tab-root", None, "claude", "Claude Code");
        root.child_tab_ids = vec!["tab-sub".to_string()];
        let mut sub = session("tab-sub", Some("tab-root"), "codex", "Codex CLI");
        sub.status = TabStatus::WaitingPermission;
        sub.context_used = None;
        sub.context_window = None;
        let mut third = session("tab-three", None, "gemini", "Gemini CLI");
        third.status = TabStatus::Idle;
        state.hydrate_sessions(vec![root, sub, third]);
        state.active_tab_id = Some("tab-root".to_string());
        state.secondary_tab_id = Some("tab-sub".to_string());
        state.split_mode = true;
        state.drawer_open = true;

        state.timelines.insert("tab-root".to_string(), rich_timeline());
        state.timelines.insert("tab-sub".to_string(), rich_timeline());

        state.pending_permissions.insert(
            "tab-sub".to_string(),
            vec![PermissionRequestPayload {
                request_id: "perm-1".to_string(),
                tool_call: Some(json!({
                    "toolCallId": "tc-perm",
                    "title": "Read file Cargo.toml",
                    "kind": "read"
                })),
                options: vec![
                    PermissionOption {
                        option_id: "allow".to_string(),
                        name: "允许一次".to_string(),
                        kind: "allow_once".to_string(),
                    },
                    PermissionOption {
                        option_id: "reject".to_string(),
                        name: "拒绝".to_string(),
                        kind: "reject_once".to_string(),
                    },
                ],
                is_read_only_subagent: true,
            }],
        );
        state.pending_elicitations.insert(
            "tab-root".to_string(),
            vec![ElicitationRequestPayload {
                request_id: "elicit-1".to_string(),
                mode: "form".to_string(),
                message: "请补充部署环境".to_string(),
                tool_call_id: None,
                requested_schema: None,
                elicitation_id: None,
                url: None,
                is_read_only_subagent: false,
            }],
        );

        state.logs.insert(
            "tab-root".to_string(),
            vec![
                DebugLogEntry {
                    id: "log-1".to_string(),
                    category: LogCategory::Acp,
                    timestamp: 10,
                    summary: "session/update agent_message_chunk".to_string(),
                    raw_pretty: "{\n  \"sessionUpdate\": \"agent_message_chunk\"\n}".to_string(),
                    expanded: false,
                },
                DebugLogEntry {
                    id: "log-2".to_string(),
                    category: LogCategory::Stderr,
                    timestamp: 11,
                    summary: "warning: unused import".to_string(),
                    raw_pretty: "warning: unused import `foo`".to_string(),
                    expanded: true,
                },
            ],
        );

        state.quotas_by_agent.insert(
            "claude".to_string(),
            AgentQuotaSnapshot {
                agent_id: "claude".to_string(),
                agent_name: "Claude Code".to_string(),
                configured: true,
                status: QuotaStatus::Ok,
                plan: Some("Max".to_string()),
                account: Some("fufu@example.com".to_string()),
                summary: Some("82% 剩余".to_string()),
                message: None,
                buckets: vec![],
                extra: None,
                fetched_at: None,
                cached: false,
                stale: false,
                duration_ms: None,
                error: None,
                error_kind: None,
            },
        );

        state
    }

    fn buffer_text(buf: &ratatui::buffer::Buffer) -> String {
        let area = *buf.area();
        let mut out = String::new();
        for y in area.y..area.bottom() {
            let mut x = area.x;
            while x < area.right() {
                match buf.cell((x, y)) {
                    Some(cell) => {
                        let sym = cell.symbol();
                        out.push_str(sym);
                        x += (UnicodeWidthStr::width(sym) as u16).max(1);
                    }
                    None => x += 1,
                }
            }
            out.push('\n');
        }
        out
    }

    fn render(state: &TuiState, w: u16, h: u16) -> (String, HitMap) {
        let mut hits = HitMap::default();
        let mut term = Terminal::new(TestBackend::new(w, h)).expect("terminal");
        term.draw(|f| {
            render_app(f, state, &mut hits, None);
        })
        .expect("draw");
        let text = buffer_text(term.backend().buffer());
        if std::env::var("HMUX_DUMP_UI").is_ok() {
            eprintln!("----- {w}x{h} -----\n{text}");
        }
        (text, hits)
    }

    fn all_modals(state: &TuiState) -> Vec<(&'static str, ActiveModal)> {
        let agents = state.agents.clone();
        let root = state.sessions.get("tab-root").expect("root session");
        vec![
            (
                "command-palette",
                ActiveModal::CommandPalette(CommandPaletteState::default()),
            ),
            (
                "new-session",
                ActiveModal::NewSession(NewSessionModalState::new(
                    PaneTarget::Primary,
                    NewModalTab::New,
                    None,
                    &agents,
                    "/Volumes/Untitled/Projects/hmux",
                )),
            ),
            (
                "history",
                ActiveModal::NewSession(NewSessionModalState::new(
                    PaneTarget::Primary,
                    NewModalTab::History,
                    None,
                    &agents,
                    "/Volumes/Untitled/Projects/hmux",
                )),
            ),
            (
                "directory-picker",
                ActiveModal::DirectoryPicker(DirectoryPickerState::default()),
            ),
            (
                "approval-center",
                ActiveModal::ApprovalCenter(ApprovalCenterState::default()),
            ),
            (
                "agents-config",
                ActiveModal::AgentsConfig(AgentsConfigModalState::from_agents(&agents, None)),
            ),
            (
                "quota-overview",
                ActiveModal::QuotaOverview(QuotaOverviewModalState {
                    selected_idx: 0,
                    loading: false,
                    refreshing_ids: HashSet::new(),
                    error: None,
                }),
            ),
            (
                "config-select",
                ActiveModal::ConfigSelect(ConfigSelectModalState {
                    tab_id: "tab-root".to_string(),
                    config_id: "model".to_string(),
                    title: "选择模型".to_string(),
                    current_value: "sonnet-4.5".to_string(),
                    options: vec![
                        ("sonnet-4.5".into(), "Sonnet 4.5".into(), None),
                        ("opus-4.5".into(), "Opus 4.5".into(), None),
                    ],
                    selected_idx: 0,
                }),
            ),
            (
                "session-collab",
                ActiveModal::SessionCollab(SessionCollabModalState::from_session(root)),
            ),
        ]
    }

    #[test]
    fn renders_workbench_at_all_viewports_without_panic() {
        let state = mock_state();
        for (w, h) in SIZES {
            let (text, _) = render(&state, w, h);
            assert!(!text.trim().is_empty(), "{w}x{h} rendered nothing");
        }
    }

    #[test]
    fn top_bar_and_footer_stay_populated() {
        let state = mock_state();
        for (w, h) in SIZES {
            let (text, _) = render(&state, w, h);
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines.len(), h as usize, "{w}x{h} line count");
            assert!(lines[0].contains("hmux"), "{w}x{h} top bar: {:?}", lines[0]);
            let footer = lines[h as usize - 1];
            assert!(
                footer.contains("输入") || footer.contains("导航"),
                "{w}x{h} footer: {footer:?}"
            );
        }
    }

    #[test]
    fn renders_every_modal_at_all_viewports_without_panic() {
        let state = mock_state();
        for (name, modal) in all_modals(&state) {
            let mut st = mock_state();
            st.modal = modal;
            for (w, h) in SIZES {
                let (text, _) = render(&st, w, h);
                assert!(!text.trim().is_empty(), "{name} {w}x{h} rendered nothing");
            }
        }
    }

    #[test]
    fn every_modal_draws_a_card() {
        let state = mock_state();
        for (name, modal) in all_modals(&state) {
            let mut st = mock_state();
            st.modal = modal;
            let (_, hits) = render(&st, 160, 45);
            assert!(
                hits.hits
                    .iter()
                    .any(|r| matches!(r.target, HitTarget::ModalCard)),
                "{name} did not push ModalCard"
            );
            assert!(
                hits.hits
                    .iter()
                    .any(|r| matches!(r.target, HitTarget::ModalBackdrop)),
                "{name} did not push ModalBackdrop"
            );
        }
    }

    #[test]
    fn core_hit_targets_survive_the_redesign() {
        let state = mock_state();
        let (_, hits) = render(&state, 160, 45);
        let want: &[HitTarget] = &[
            HitTarget::TopToggleSidebar,
            HitTarget::TopNewSession,
            HitTarget::TopHistory,
            HitTarget::TopCommandPalette,
            HitTarget::TopToggleTheme,
            HitTarget::TopToggleMouse,
            HitTarget::TopAgentsConfig,
            HitTarget::TopQuota,
            HitTarget::TopToggleLogs,
            HitTarget::TopToggleSplit,
            HitTarget::TopApprovalCenter,
            HitTarget::SidebarResizeHandle,
            HitTarget::SidebarSearch,
            HitTarget::SidebarFilter(SidebarFilter::All),
            HitTarget::SidebarSelectSession("tab-root".to_string()),
            HitTarget::SidebarQuickAgent("claude".to_string()),
            HitTarget::SplitResizeHandle,
            HitTarget::DrawerResizeHandle,
            HitTarget::DrawerToggle,
            HitTarget::PaneFocus(PaneTarget::Primary),
            HitTarget::PaneFocus(PaneTarget::Secondary),
        ];
        for target in want {
            assert!(
                hits.hits.iter().any(|r| &r.target == target),
                "missing hit target {target:?}"
            );
        }
    }

    #[test]
    fn chat_and_drawer_stay_selectable_and_scrollable() {
        let state = mock_state();
        let (_, hits) = render(&state, 160, 45);
        for pane in [
            SelectablePane::PrimaryChat,
            SelectablePane::SecondaryChat,
            SelectablePane::LogDrawer,
        ] {
            assert!(
                hits.selectables.iter().any(|r| r.pane == pane),
                "missing selectable {pane:?}"
            );
        }
        for target in [
            ScrollTarget::PrimaryChat,
            ScrollTarget::SecondaryChat,
            ScrollTarget::Sidebar,
            ScrollTarget::LogDrawer,
        ] {
            assert!(
                hits.scrolls.iter().any(|r| r.target == target),
                "missing scroll target {target:?}"
            );
        }
    }

    #[test]
    fn narrow_viewport_falls_back_to_single_pane_and_overlay_sidebar() {
        let mut state = mock_state();
        state.split_mode = false;
        state.drawer_open = false;
        let mut hits = HitMap::default();
        let mut term = Terminal::new(TestBackend::new(60, 20)).expect("terminal");
        let mut outcome = UiRenderOutcome::default();
        term.draw(|f| {
            outcome = render_app(f, &state, &mut hits, None);
        })
        .expect("draw");

        assert!(
            outcome.sidebar_area.is_none(),
            "sidebar should be an overlay below 76 columns"
        );
        assert!(
            !hits
                .hits
                .iter()
                .any(|r| matches!(r.target, HitTarget::SidebarResizeHandle)),
            "overlay sidebar must not expose a resize handle"
        );
        for tab in ["tab-root", "tab-sub", "tab-three"] {
            assert!(
                hits.hits
                    .iter()
                    .any(|r| matches!(&r.target, HitTarget::SidebarSelectSession(id) if id == tab)),
                "overlay sidebar row for {tab} is not clickable"
            );
        }
    }

    #[test]
    fn tiny_viewport_degrades_without_panic() {
        let state = mock_state();
        for (w, h) in [(20u16, 8u16), (30, 10), (45, 12), (76, 14)] {
            let (text, _) = render(&state, w, h);
            assert!(!text.is_empty(), "{w}x{h}");
        }
    }

    #[test]
    fn selection_highlight_extracts_chat_text() {
        let state = mock_state();
        let mut hits = HitMap::default();
        let mut term = Terminal::new(TestBackend::new(160, 45)).expect("terminal");
        term.draw(|f| {
            render_app(f, &state, &mut hits, None);
        })
        .expect("draw");

        let Some(region) = hits
            .selectables
            .iter()
            .find(|r| r.pane == SelectablePane::PrimaryChat)
        else {
            panic!("primary chat not selectable");
        };
        let mut sel = PaneSelection::new(
            SelectablePane::PrimaryChat,
            region.rect,
            region.rect.x + 2,
            region.rect.y + 2,
        );
        sel.update_focus(
            region.rect.right().saturating_sub(2),
            region.rect.bottom().saturating_sub(2),
        );

        let mut term2 = Terminal::new(TestBackend::new(160, 45)).expect("terminal");
        let mut extracted = String::new();
        term2
            .draw(|f| {
                extracted = render_app(f, &state, &mut hits, Some(&sel)).extracted_selection;
            })
            .expect("draw");
        assert!(
            !extracted.trim().is_empty(),
            "selection over the chat area extracted nothing"
        );
    }
}
