use crate::tui::markdown::{sanitize_terminal_text, truncate_to_width, wrap_plain_text};
use crate::tui::selection::{HitMap, HitTarget, ScrollTarget, SelectablePane};
use crate::tui::state::{DebugLogEntry, FocusZone, LogCategory, LogFilter, TuiState};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};
use unicode_width::UnicodeWidthStr;

pub fn active_log_tab_id(state: &TuiState) -> Option<String> {
    if let Some(ref ov) = state.log_tab_override
        && state.sessions.contains_key(ov)
    {
        return Some(ov.clone());
    }
    if state.focus == FocusZone::SecondaryPane
        && state.split_mode
        && state.secondary_tab_id.is_some()
    {
        return state.secondary_tab_id.clone();
    }
    state.active_tab_id.clone()
}

pub fn filtered_logs(state: &TuiState) -> Vec<(usize, DebugLogEntry)> {
    let Some(tab_id) = active_log_tab_id(state) else {
        return Vec::new();
    };
    let Some(list) = state.logs.get(&tab_id) else {
        return Vec::new();
    };
    let q = state.log_query.as_str().trim().to_ascii_lowercase();
    list.iter()
        .enumerate()
        .filter(|(_, e)| match state.log_filter {
            LogFilter::All => true,
            LogFilter::Acp => e.category == LogCategory::Acp,
            LogFilter::Stderr => e.category == LogCategory::Stderr,
        })
        .filter(|(_, e)| {
            q.is_empty()
                || e.summary.to_ascii_lowercase().contains(&q)
                || e.raw_pretty.to_ascii_lowercase().contains(&q)
        })
        .map(|(i, e)| (i, e.clone()))
        .collect()
}

pub fn render_log_drawer(frame: &mut Frame, area: Rect, state: &TuiState, hits: &mut HitMap) {
    let focused = state.focus == FocusZone::LogDrawer;
    let border_color = if focused {
        state.theme.border_focus
    } else {
        state.theme.border_subtle
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(state.theme.bg_panel));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Top border acts as resize drag handle
    hits.push_hit(
        Rect::new(area.x, area.y, area.width, 1),
        HitTarget::DrawerResizeHandle,
    );

    if inner.height == 0 || inner.width < 10 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);

    // Header row
    let tab_id_opt = active_log_tab_id(state);
    let total_count = tab_id_opt
        .as_deref()
        .and_then(|id| state.logs.get(id))
        .map(Vec::len)
        .unwrap_or(0);
    let stderr_count = tab_id_opt
        .as_deref()
        .and_then(|id| state.logs.get(id))
        .map(|v| v.iter().filter(|e| e.category == LogCategory::Stderr).count())
        .unwrap_or(0);

    let mut x = chunks[0].x;
    let y = chunks[0].y;
    let max_x = chunks[0].right();

    let title_lbl = format!(" ▼ ACP & Stderr 诊断 ({total_count}) ");
    let tw = UnicodeWidthStr::width(title_lbl.as_str()) as u16;
    if x + tw <= max_x {
        let r = Rect::new(x, y, tw, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                title_lbl,
                Style::default()
                    .fg(state.theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ))),
            r,
        );
        hits.push_hit(r, HitTarget::DrawerToggle);
        x += tw + 1;
    }

    if stderr_count > 0 {
        let slbl = format!(" {stderr_count} stderr ");
        let sw = UnicodeWidthStr::width(slbl.as_str()) as u16;
        if x + sw <= max_x {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    slbl,
                    Style::default()
                        .fg(state.theme.status_error)
                        .bg(state.theme.bg_surface),
                ))),
                Rect::new(x, y, sw, 1),
            );
            x += sw + 1;
        }
    }

    let mut rx = max_x;
    let right_controls: [(&str, bool, HitTarget); 5] = [
        (" 清空 ", false, HitTarget::DrawerClear),
        (" 自动滚动 ", state.log_auto_scroll, HitTarget::DrawerAutoScroll),
        (
            " Stderr ",
            state.log_filter == LogFilter::Stderr,
            HitTarget::DrawerFilter(LogFilter::Stderr),
        ),
        (
            " ACP ",
            state.log_filter == LogFilter::Acp,
            HitTarget::DrawerFilter(LogFilter::Acp),
        ),
        (
            " 全部 ",
            state.log_filter == LogFilter::All,
            HitTarget::DrawerFilter(LogFilter::All),
        ),
    ];

    for (lbl, active, target) in right_controls {
        let w = UnicodeWidthStr::width(lbl) as u16;
        if rx < x + w + 1 {
            break;
        }
        rx -= w;
        let r = Rect::new(rx, y, w, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                lbl,
                if active {
                    Style::default()
                        .fg(state.theme.bg_app)
                        .bg(state.theme.accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                        .fg(state.theme.text_secondary)
                        .bg(state.theme.bg_surface)
                },
            ))),
            r,
        );
        hits.push_hit(r, target);
        rx = rx.saturating_sub(1);
    }

    // Log list body
    let body_area = chunks[1];
    hits.push_scroll(body_area, ScrollTarget::LogDrawer);
    hits.push_selectable(
        Rect::new(
            body_area.x,
            body_area.y,
            body_area.width.saturating_sub(1),
            body_area.height,
        ),
        SelectablePane::LogDrawer,
    );

    let entries = filtered_logs(state);
    if entries.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "  暂无匹配的 ACP / Stderr 日志",
                Style::default().fg(state.theme.text_muted),
            )))
            .style(Style::default().bg(state.theme.bg_code)),
            body_area,
        );
        return;
    }

    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut line_to_orig_idx: Vec<usize> = Vec::new();
    let text_w = body_area.width.saturating_sub(2).max(12) as usize;

    for (pos, (orig_idx, entry)) in entries.iter().enumerate() {
        let is_sel = focused && pos == state.log_selected_idx.min(entries.len().saturating_sub(1));
        let row_bg = if is_sel {
            state.theme.bg_active
        } else {
            state.theme.bg_code
        };
        let cat_style = match entry.category {
            LogCategory::Stderr => Style::default()
                .fg(state.theme.status_error)
                .bg(row_bg)
                .add_modifier(Modifier::BOLD),
            LogCategory::Acp => Style::default()
                .fg(state.theme.accent_secondary)
                .bg(row_bg)
                .add_modifier(Modifier::BOLD),
        };
        let cat_lbl = match entry.category {
            LogCategory::Stderr => "STDERR",
            LogCategory::Acp => "ACP   ",
        };
        let sec = (entry.timestamp / 1000) % 86_400;
        let hh = sec / 3600;
        let mm = (sec % 3600) / 60;
        let ss = sec % 60;
        let time_str = format!("{hh:02}:{mm:02}:{ss:02}");
        let arrow = if entry.expanded { "▼" } else { "▶" };
        let summary_clean = truncate_to_width(
            &sanitize_terminal_text(&entry.summary),
            text_w.saturating_sub(20),
        );

        lines.push(Line::from(vec![
            Span::styled(format!("{arrow} {time_str} "), Style::default().fg(state.theme.text_muted).bg(row_bg)),
            Span::styled(cat_lbl, cat_style),
            Span::styled(format!(" {summary_clean}"), Style::default().fg(state.theme.text_primary).bg(row_bg)),
        ]));
        line_to_orig_idx.push(*orig_idx);

        if entry.expanded && entry.category == LogCategory::Acp {
            for wrapped in wrap_plain_text(&entry.raw_pretty, text_w.saturating_sub(4)) {
                lines.push(Line::from(Span::styled(
                    format!("    {wrapped}"),
                    Style::default().fg(state.theme.text_secondary).bg(state.theme.bg_code),
                )));
                line_to_orig_idx.push(*orig_idx);
            }
        }
    }

    let vh = body_area.height as usize;
    let max_scroll = lines.len().saturating_sub(vh);
    let scroll = if state.log_auto_scroll {
        max_scroll
    } else {
        state.log_scroll_offset.min(max_scroll)
    };

    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(vh).collect();
    for (row_off, orig_idx) in line_to_orig_idx.iter().skip(scroll).take(vh).enumerate() {
        hits.push_hit(
            Rect::new(
                body_area.x,
                body_area.y + row_off as u16,
                body_area.width.saturating_sub(1),
                1,
            ),
            HitTarget::DrawerToggleEntry(*orig_idx),
        );
    }

    frame.render_widget(
        Paragraph::new(visible).style(Style::default().bg(state.theme.bg_code)),
        Rect::new(
            body_area.x,
            body_area.y,
            body_area.width.saturating_sub(1),
            body_area.height,
        ),
    );

    if max_scroll > 0 {
        let mut sb_state = ScrollbarState::new(max_scroll + 1).position(scroll);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight),
            body_area,
            &mut sb_state,
        );
    }
}
