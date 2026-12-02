use crate::protocol::TabStatus;
use crate::tui::selection::{HitMap, HitTarget};
use crate::tui::state::TuiState;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

pub fn render_top_bar(frame: &mut Frame, area: Rect, state: &TuiState, hits: &mut HitMap) {
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(state.theme.border_subtle))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }

    let root_count = state
        .sessions
        .values()
        .filter(|s| s.parent_tab_id.is_none())
        .count();
    let sub_count = state.sessions.len().saturating_sub(root_count);
    let running_count = state
        .sessions
        .values()
        .filter(|s| s.status == TabStatus::Running)
        .count();
    let pending_total = state.total_pending_count();

    let mut x = inner.x;
    let y = inner.y;
    let max_x = inner.right();

    let mut draw_btn = |label: String, style: Style, target: Option<HitTarget>| {
        let w = UnicodeWidthStr::width(label.as_str()) as u16;
        if x + w > max_x {
            return;
        }
        let rect = Rect::new(x, y, w, 1);
        frame.render_widget(Paragraph::new(Line::from(Span::styled(label, style))), rect);
        if let Some(t) = target {
            hits.push_hit(rect, t);
        }
        x += w + 1;
    };

    let side_lbl = if state.sidebar_collapsed { "[☰]" } else { "[◧]" };
    draw_btn(
        side_lbl.to_string(),
        Style::default()
            .fg(state.theme.text_secondary)
            .bg(state.theme.bg_surface),
        Some(HitTarget::TopToggleSidebar),
    );

    draw_btn(
        " HMUX ".to_string(),
        Style::default()
            .fg(state.theme.bg_app)
            .bg(state.theme.accent)
            .add_modifier(Modifier::BOLD),
        None,
    );

    let ws_style = if state.ws_connected {
        Style::default().fg(state.theme.status_idle)
    } else {
        Style::default().fg(state.theme.status_error)
    };
    let ws_lbl = if state.ws_connected { "●在线" } else { "◌重连" };
    draw_btn(ws_lbl.to_string(), ws_style, None);

    if !state.sessions.is_empty() && inner.width >= 100 {
        let mut stats = format!("{root_count}主");
        if sub_count > 0 {
            stats.push_str(&format!(" {sub_count}子"));
        }
        if running_count > 0 {
            stats.push_str(&format!(" {running_count}运行"));
        }
        draw_btn(stats, Style::default().fg(state.theme.text_muted), None);
    }

    // Right-aligned action chips computed backwards or placed sequentially when compact
    let mut right_buttons: Vec<(String, Style, HitTarget)> = Vec::new();
    right_buttons.push((
        " +新建 ".to_string(),
        Style::default()
            .fg(state.theme.bg_app)
            .bg(state.theme.accent)
            .add_modifier(Modifier::BOLD),
        HitTarget::TopNewSession,
    ));
    right_buttons.push((
        " 历史 ".to_string(),
        Style::default()
            .fg(state.theme.text_primary)
            .bg(state.theme.bg_surface),
        HitTarget::TopHistory,
    ));
    right_buttons.push((
        format!(" {} ", state.theme.mode.label()),
        Style::default()
            .fg(state.theme.text_secondary)
            .bg(state.theme.bg_surface),
        HitTarget::TopToggleTheme,
    ));
    right_buttons.push((
        if state.mouse_capture {
            " 🖱开 ".to_string()
        } else {
            " 🖱关 ".to_string()
        },
        Style::default()
            .fg(if state.mouse_capture {
                state.theme.accent_secondary
            } else {
                state.theme.text_muted
            })
            .bg(state.theme.bg_surface),
        HitTarget::TopToggleMouse,
    ));
    right_buttons.push((
        format!(" Agents({}) ", state.agents.len()),
        Style::default()
            .fg(state.theme.text_secondary)
            .bg(state.theme.bg_surface),
        HitTarget::TopAgentsConfig,
    ));
    let has_exhausted = state
        .quotas_by_agent
        .values()
        .any(|q| q.status == crate::protocol::QuotaStatus::Exhausted);
    let has_warn = state.quotas_by_agent.values().any(|q| {
        matches!(
            q.status,
            crate::protocol::QuotaStatus::Warning | crate::protocol::QuotaStatus::AuthRequired
        )
    });
    let (quota_lbl, quota_fg) = if has_exhausted {
        (" 额度! ".to_string(), state.theme.status_error)
    } else if has_warn {
        (" 额度· ".to_string(), state.theme.status_warn)
    } else {
        (" 额度 ".to_string(), state.theme.text_secondary)
    };
    right_buttons.push((
        quota_lbl,
        Style::default().fg(quota_fg).bg(state.theme.bg_surface),
        HitTarget::TopQuota,
    ));
    right_buttons.push((
        " 日志 ".to_string(),
        Style::default()
            .fg(if state.drawer_open {
                state.theme.accent
            } else {
                state.theme.text_secondary
            })
            .bg(state.theme.bg_surface),
        HitTarget::TopToggleLogs,
    ));
    if state.split_mode && state.secondary_tab_id.is_some() {
        right_buttons.push((
            " ⇄ ".to_string(),
            Style::default()
                .fg(state.theme.text_secondary)
                .bg(state.theme.bg_surface),
            HitTarget::TopSwapPanes,
        ));
    }
    right_buttons.push((
        if state.split_mode {
            " 双屏 ".to_string()
        } else {
            " 分屏 ".to_string()
        },
        Style::default()
            .fg(if state.split_mode {
                state.theme.bg_app
            } else {
                state.theme.text_secondary
            })
            .bg(if state.split_mode {
                state.theme.accent
            } else {
                state.theme.bg_surface
            }),
        HitTarget::TopToggleSplit,
    ));
    right_buttons.push((
        format!(" 审批:{pending_total} "),
        if pending_total > 0 {
            Style::default()
                .fg(state.theme.bg_app)
                .bg(state.theme.status_warn)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(state.theme.text_secondary)
                .bg(state.theme.bg_surface)
        },
        HitTarget::TopApprovalCenter,
    ));
    if inner.width >= 96 {
        right_buttons.push((
            " ^P命令 ".to_string(),
            Style::default()
                .fg(state.theme.text_muted)
                .bg(state.theme.bg_surface),
            HitTarget::TopCommandPalette,
        ));
    }

    let mut rx = max_x;
    for (lbl, style, target) in right_buttons {
        let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
        if rx < x + w + 1 {
            break;
        }
        rx -= w;
        let rect = Rect::new(rx, y, w, 1);
        frame.render_widget(Paragraph::new(Line::from(Span::styled(lbl, style))), rect);
        hits.push_hit(rect, target);
        rx = rx.saturating_sub(1);
    }
}
