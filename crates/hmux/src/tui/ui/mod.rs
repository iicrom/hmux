pub mod log_drawer;
pub mod modals;
pub mod session_pane;
pub mod sidebar;
pub mod top_bar;

use crate::tui::markdown::truncate_to_width;
use crate::tui::selection::{HitMap, HitTarget, PaneSelection, apply_selection_and_extract};
use crate::tui::state::{ActiveModal, InteractionMode, PaneTarget, TuiState};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

#[derive(Debug, Clone, Default)]
pub struct UiRenderOutcome {
    pub primary_info: session_pane::PaneRenderInfo,
    pub secondary_info: session_pane::PaneRenderInfo,
    pub extracted_selection: String,
    pub terminal_area: Rect,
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
        frame.render_widget(
            Paragraph::new("Terminal too small for hmux TUI"),
            area,
        );
        return outcome;
    }

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // Top bar + bottom border
            Constraint::Min(4),    // Middle workbench
            Constraint::Length(1), // Bottom key hint & status bar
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
            .constraints([
                Constraint::Length(sw),
                Constraint::Min(24),
            ])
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
        hsplit[1]
    } else {
        root[1]
    };

    // Main stage vertically split if log drawer is open
    let panes_area = if state.drawer_open && stage_area.height >= 12 {
        let dh = state
            .prefs
            .drawer_height
            .min(stage_area.height.saturating_sub(6))
            .max(5);
        let vsplit = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(5), Constraint::Length(dh)])
            .split(stage_area);
        log_drawer::render_log_drawer(frame, vsplit[1], state, hits);
        vsplit[0]
    } else {
        stage_area
    };

    // Primary / Secondary split panes (side-by-side when >= 110 cols, stacked vertically on narrow tmux panes)
    if state.split_mode && panes_area.width >= 40 && panes_area.height >= 10 {
        let vertical_stack = area.width < 110;
        let ratio = state.prefs.split_ratio.clamp(0.25, 0.75);
        if vertical_stack {
            let h1 = ((panes_area.height as f32 * ratio) as u16)
                .clamp(5, panes_area.height.saturating_sub(6));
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
                    Style::default().fg(state.theme.border_subtle),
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
                .clamp(20, panes_area.width.saturating_sub(21));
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
                    Line::from(Span::styled("│", Style::default().fg(state.theme.border_subtle)));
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

    // Modal overlays
    let modal_cursor = modals::render_active_modal(frame, area, state, hits);

    // Bottom status / key-hint bar
    render_footer(frame, root[2], state);

    // Position terminal cursor in Input mode or active modal text input
    let active_cursor = if !matches!(state.modal, ActiveModal::None) {
        modal_cursor
    } else if state.mode == InteractionMode::Input {
        match state.focus {
            crate::tui::state::FocusZone::PrimaryPane => outcome.primary_info.cursor_pos,
            crate::tui::state::FocusZone::SecondaryPane => outcome.secondary_info.cursor_pos,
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

fn render_footer(frame: &mut Frame, area: Rect, state: &TuiState) {
    let mode_lbl = match state.mode {
        InteractionMode::Input => " INPUT ",
        InteractionMode::Normal => " NORMAL ",
    };
    let mode_bg = match state.mode {
        InteractionMode::Input => state.theme.accent,
        InteractionMode::Normal => state.theme.status_idle,
    };

    let now = crate::protocol::now_millis();
    let toast_msg = state
        .toast
        .as_ref()
        .filter(|(_, ts)| now.saturating_sub(*ts) < 4000)
        .map(|(m, _)| m.as_str());

    let hints = if let Some(msg) = toast_msg {
        format!(" {msg}")
    } else if state.mode == InteractionMode::Input {
        " Esc:导航 · Enter:发送 · Shift+Enter/Ctrl+J:换行 · Ctrl+P:命令面板 · Ctrl+Q:后台分离".to_string()
    } else {
        " i:输入 · Tab:切焦点 · j/k:滚动 · n:新建 · H:历史 · s:分屏 · a:审批 · g:Agents · l:日志 · y:复制 · m:鼠标 · q:退出(保活后台)".to_string()
    };

    let line = Line::from(vec![
        Span::styled(
            mode_lbl,
            Style::default()
                .fg(state.theme.bg_app)
                .bg(mode_bg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            truncate_to_width(&hints, area.width.saturating_sub(10) as usize),
            Style::default().fg(if toast_msg.is_some() {
                state.theme.accent_secondary
            } else {
                state.theme.text_muted
            }),
        ),
    ]);
    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(state.theme.bg_panel)),
        area,
    );
}
