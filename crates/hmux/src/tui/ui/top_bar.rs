use crate::protocol::{QuotaStatus, TabStatus};
use crate::tui::selection::{HitMap, HitTarget};
use crate::tui::state::TuiState;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

struct TopItem {
    key: &'static str,
    label: String,
    target: HitTarget,
    key_color: Color,
    label_color: Color,
    bold: bool,
}

impl TopItem {
    fn width(&self) -> u16 {
        let key_w = UnicodeWidthStr::width(self.key) as u16;
        let label_w = UnicodeWidthStr::width(self.label.as_str()) as u16;
        key_w + if key_w > 0 { 1 } else { 0 } + label_w
    }
}

pub fn render_top_bar(frame: &mut Frame, area: Rect, state: &TuiState, hits: &mut HitMap) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let th = &state.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(th.bg_panel)),
        area,
    );

    let y = area.y;
    let max_x = area.right();
    let mut x = area.x + 1;

    // ---- Left cluster: sidebar toggle · wordmark · connection · counts ----
    let side_glyph = "≡";
    let side_w = UnicodeWidthStr::width(side_glyph) as u16;
    if x + side_w <= max_x {
        let r = Rect::new(x, y, side_w, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                side_glyph,
                Style::default().fg(th.text_secondary),
            ))),
            r,
        );
        hits.push_hit(r, HitTarget::TopToggleSidebar);
        x += side_w + 1;
    }

    x = draw_left(frame, x, y, max_x, "hmux", Style::default().fg(th.accent).add_modifier(Modifier::BOLD));

    let (conn_lbl, conn_color) = if state.ws_connected {
        ("● 在线", th.status_idle)
    } else {
        ("◌ 重连", th.status_error)
    };
    x = draw_left(frame, x + 2, y, max_x, conn_lbl, Style::default().fg(conn_color));

    let root_count = state
        .sessions
        .values()
        .filter(|s| s.parent_tab_id.is_none())
        .count();
    let running_count = state
        .sessions
        .values()
        .filter(|s| s.status == TabStatus::Running)
        .count();
    let pending_total = state.total_pending_count();

    let mut stats = format!("{root_count} 会话");
    if running_count > 0 {
        stats.push_str(&format!(" · {running_count} 运行"));
    }
    let mut left_end = draw_left(
        frame,
        x + 2,
        y,
        max_x,
        &stats,
        Style::default().fg(th.text_muted),
    );
    if pending_total > 0 {
        left_end = draw_left(
            frame,
            left_end + 2,
            y,
            max_x,
            &format!("· {pending_total} 待审"),
            Style::default()
                .fg(th.status_warn)
                .add_modifier(Modifier::BOLD),
        );
    }

    // ---- Right cluster: quiet clickable items, dropped from the left when narrow ----
    let items = build_right_items(state);
    let mut rx = max_x.saturating_sub(1);
    for item in items.into_iter().rev() {
        let w = item.width();
        if w == 0 || rx < left_end + w + 2 {
            continue;
        }
        rx -= w;
        let r = Rect::new(rx, y, w, 1);
        let mut spans: Vec<Span<'static>> = Vec::new();
        if !item.key.is_empty() {
            spans.push(Span::styled(
                item.key,
                Style::default()
                    .fg(item.key_color)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::raw(" "));
        }
        let mut label_style = Style::default().fg(item.label_color);
        if item.bold {
            label_style = label_style.add_modifier(Modifier::BOLD);
        }
        spans.push(Span::styled(item.label, label_style));
        frame.render_widget(Paragraph::new(Line::from(spans)), r);
        hits.push_hit(r, item.target);
        rx = rx.saturating_sub(2);
    }
}

fn draw_left(
    frame: &mut Frame,
    x: u16,
    y: u16,
    max_x: u16,
    text: &str,
    style: Style,
) -> u16 {
    let w = UnicodeWidthStr::width(text) as u16;
    if x + w > max_x {
        return x;
    }
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(text.to_string(), style))),
        Rect::new(x, y, w, 1),
    );
    x + w
}

fn build_right_items(state: &TuiState) -> Vec<TopItem> {
    let th = &state.theme;
    let accent = th.accent;
    let quiet = th.text_secondary;
    let pending_total = state.total_pending_count();

    let mut items: Vec<TopItem> = Vec::new();

    items.push(TopItem {
        key: "m",
        label: if state.mouse_capture {
            "鼠标 开".to_string()
        } else {
            "鼠标 关".to_string()
        },
        target: HitTarget::TopToggleMouse,
        key_color: accent,
        label_color: if state.mouse_capture {
            accent
        } else {
            th.text_muted
        },
        bold: false,
    });

    items.push(TopItem {
        key: "t",
        label: state.theme.mode.label().to_string(),
        target: HitTarget::TopToggleTheme,
        key_color: accent,
        label_color: quiet,
        bold: false,
    });

    if state.split_mode && state.secondary_tab_id.is_some() {
        items.push(TopItem {
            key: "S",
            label: "交换".to_string(),
            target: HitTarget::TopSwapPanes,
            key_color: accent,
            label_color: quiet,
            bold: false,
        });
    }

    items.push(TopItem {
        key: "s",
        label: if state.split_mode {
            "双屏".to_string()
        } else {
            "分屏".to_string()
        },
        target: HitTarget::TopToggleSplit,
        key_color: accent,
        label_color: if state.split_mode { accent } else { quiet },
        bold: state.split_mode,
    });

    items.push(TopItem {
        key: "l",
        label: "日志".to_string(),
        target: HitTarget::TopToggleLogs,
        key_color: accent,
        label_color: if state.drawer_open { accent } else { quiet },
        bold: state.drawer_open,
    });

    let has_exhausted = state
        .quotas_by_agent
        .values()
        .any(|q| q.status == QuotaStatus::Exhausted);
    let has_warn = state.quotas_by_agent.values().any(|q| {
        matches!(
            q.status,
            QuotaStatus::Warning | QuotaStatus::AuthRequired | QuotaStatus::Error
        )
    });
    items.push(TopItem {
        key: "",
        label: if has_exhausted {
            "额度 !".to_string()
        } else {
            "额度".to_string()
        },
        target: HitTarget::TopQuota,
        key_color: accent,
        label_color: if has_exhausted {
            th.status_error
        } else if has_warn {
            th.status_warn
        } else {
            quiet
        },
        bold: has_exhausted || has_warn,
    });

    items.push(TopItem {
        key: "a",
        label: if pending_total > 0 {
            format!("审批 {pending_total}")
        } else {
            "审批".to_string()
        },
        target: HitTarget::TopApprovalCenter,
        key_color: accent,
        label_color: if pending_total > 0 {
            th.status_warn
        } else {
            quiet
        },
        bold: pending_total > 0,
    });

    items.push(TopItem {
        key: "g",
        label: "Agents".to_string(),
        target: HitTarget::TopAgentsConfig,
        key_color: accent,
        label_color: quiet,
        bold: false,
    });

    items.push(TopItem {
        key: "H",
        label: "历史".to_string(),
        target: HitTarget::TopHistory,
        key_color: accent,
        label_color: quiet,
        bold: false,
    });

    items.push(TopItem {
        key: "n",
        label: "新建".to_string(),
        target: HitTarget::TopNewSession,
        key_color: accent,
        label_color: quiet,
        bold: false,
    });

    items.push(TopItem {
        key: "^P",
        label: "命令".to_string(),
        target: HitTarget::TopCommandPalette,
        key_color: accent,
        label_color: th.text_primary,
        bold: false,
    });

    items
}
