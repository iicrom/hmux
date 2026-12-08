use crate::protocol::TabStatus;
use crate::tui::markdown::truncate_to_width;
use crate::tui::selection::{HitMap, HitTarget, ScrollTarget};
use crate::tui::state::{FocusZone, InteractionMode, SidebarFilter, TuiState};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

pub fn status_symbol_and_color(status: TabStatus, tick: u64, state: &TuiState) -> (&'static str, Color) {
    match status {
        TabStatus::Starting => ("◐", state.theme.accent),
        TabStatus::Idle => ("●", state.theme.status_idle),
        TabStatus::Running => {
            const SPINNER: [&str; 4] = ["◐", "◓", "◑", "◒"];
            (SPINNER[(tick as usize) % SPINNER.len()], state.theme.status_running)
        }
        TabStatus::WaitingPermission => ("▲", state.theme.status_warn),
        TabStatus::WaitingElicitation => ("◆", state.theme.status_elicit),
        TabStatus::Error => ("✕", state.theme.status_error),
        TabStatus::Closed => ("○", state.theme.text_muted),
    }
}

pub fn render_sidebar(frame: &mut Frame, area: Rect, state: &TuiState, hits: &mut HitMap) {
    let th = &state.theme;
    let focused = state.focus == FocusZone::Sidebar;

    frame.render_widget(
        Block::default().style(Style::default().bg(th.bg_panel)),
        area,
    );

    // Last column is the divider (also the drag handle pushed by the caller)
    let divider_x = area.right().saturating_sub(1);
    if area.width > 0 {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled("│", Style::default().fg(th.divider)));
                area.height as usize
            ]),
            Rect::new(divider_x, area.y, 1, area.height),
        );
    }

    let content = Rect::new(
        area.x,
        area.y,
        area.width.saturating_sub(1),
        area.height,
    );
    if content.width < 8 || content.height < 4 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // title + count
            Constraint::Length(1), // filter tabs
            Constraint::Length(1), // search box
            Constraint::Min(1),    // session list
            Constraint::Length(2), // divider + quick agents
        ])
        .split(content);

    // ---- 1. Title row ----
    let title_style = Style::default()
        .fg(if focused { th.accent } else { th.text_primary })
        .add_modifier(Modifier::BOLD);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" 会话", title_style),
        ])),
        chunks[0],
    );
    let count_str = state.sessions.len().to_string();
    let count_w = UnicodeWidthStr::width(count_str.as_str()) as u16;
    if chunks[0].width > count_w + 1 {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                count_str,
                Style::default().fg(th.text_muted),
            ))),
            Rect::new(
                chunks[0].right().saturating_sub(count_w + 1),
                chunks[0].y,
                count_w,
                1,
            ),
        );
    }

    // ---- 2. Filter tabs ----
    let mut fx = chunks[1].x + 1;
    for (filter, label) in [
        (SidebarFilter::All, "全部"),
        (SidebarFilter::Running, "运行"),
        (SidebarFilter::Waiting, "待审"),
    ] {
        let active = state.sidebar_filter == filter;
        let w = UnicodeWidthStr::width(label) as u16;
        if fx + w > chunks[1].right() {
            break;
        }
        let r = Rect::new(fx, chunks[1].y, w, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                label,
                if active {
                    Style::default()
                        .fg(th.text_primary)
                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                } else {
                    Style::default().fg(th.text_muted)
                },
            ))),
            r,
        );
        hits.push_hit(r, HitTarget::SidebarFilter(filter));
        fx += w + 2;
    }

    // ---- 3. Search box ----
    let (search_vis, _) = state
        .sidebar_query
        .single_line_view(chunks[2].width.saturating_sub(4) as usize);
    let search_line = if state.sidebar_query.is_empty() {
        Line::from(vec![
            Span::styled(" ⌕ ", Style::default().fg(th.text_muted)),
            Span::styled(
                if focused && state.mode == InteractionMode::Input {
                    "输入关键字…"
                } else {
                    "过滤  /"
                },
                Style::default().fg(th.text_muted),
            ),
        ])
    } else {
        Line::from(vec![
            Span::styled(" ⌕ ", Style::default().fg(th.accent)),
            Span::styled(search_vis, Style::default().fg(th.text_primary)),
        ])
    };
    frame.render_widget(Paragraph::new(search_line), chunks[2]);
    hits.push_hit(chunks[2], HitTarget::SidebarSearch);

    // ---- 4. Session list ----
    let list_area = chunks[3];
    hits.push_scroll(list_area, ScrollTarget::Sidebar);

    let nodes = state.visible_sidebar_nodes();
    if nodes.is_empty() {
        let empty_lines = if state.sessions.is_empty() {
            vec![
                Line::from(Span::styled(
                    "  暂无会话",
                    Style::default().fg(th.text_secondary),
                )),
                Line::from(Span::styled(
                    "  n 新建 · H 历史",
                    Style::default().fg(th.text_muted),
                )),
            ]
        } else {
            vec![Line::from(Span::styled(
                "  无匹配会话",
                Style::default().fg(th.text_muted),
            ))]
        };
        frame.render_widget(Paragraph::new(empty_lines), list_area);
    } else {
        let selected = state.sidebar_selected_idx.min(nodes.len().saturating_sub(1));
        let visible_rows = list_area.height as usize;
        let start = selected.saturating_sub(visible_rows.saturating_sub(1));

        let mut cur_y = list_area.y;
        for (idx, (tab_id, depth)) in nodes.iter().enumerate().skip(start) {
            if cur_y >= list_area.bottom() {
                break;
            }
            let Some(node) = state.sessions.get(tab_id) else {
                continue;
            };
            let is_primary = state.active_tab_id.as_deref() == Some(tab_id.as_str());
            let is_secondary = state.split_mode
                && state.secondary_tab_id.as_deref() == Some(tab_id.as_str());
            let is_cursor = focused && idx == selected;

            let row_bg = if is_primary {
                th.bg_active
            } else if is_cursor {
                th.bg_surface
            } else {
                th.bg_panel
            };
            let row_r = Rect::new(list_area.x, cur_y, list_area.width, 1);
            frame.render_widget(
                Block::default().style(Style::default().bg(row_bg)),
                row_r,
            );
            hits.push_hit(row_r, HitTarget::SidebarSelectSession(tab_id.clone()));

            // Right side: action buttons on the primary/cursor row, folder name otherwise
            let show_buttons = is_primary || is_cursor;
            let can_stop = matches!(
                node.status,
                TabStatus::Running | TabStatus::WaitingPermission | TabStatus::WaitingElicitation
            );
            let mut buttons: Vec<(&str, Color, HitTarget)> = Vec::new();
            if show_buttons {
                buttons.push(("×", th.status_error, HitTarget::SidebarCloseSession(tab_id.clone())));
                if can_stop {
                    buttons.push(("■", th.status_warn, HitTarget::SidebarStopSession(tab_id.clone())));
                }
                buttons.push(("⇄", th.accent_secondary, HitTarget::SidebarSplitSession(tab_id.clone())));
            }
            let right_w;
            if show_buttons {
                right_w = buttons
                    .iter()
                    .map(|(lbl, _, _)| UnicodeWidthStr::width(*lbl) as u16)
                    .sum::<u16>()
                    + buttons.len() as u16; // gaps
            } else {
                let folder = node
                    .cwd
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_else(|| node.cwd.to_str().unwrap_or(""));
                let max_folder = (list_area.width / 3).max(6) as usize;
                let folder_vis = truncate_to_width(folder, max_folder);
                right_w = UnicodeWidthStr::width(folder_vis.as_str()) as u16 + 1;
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        folder_vis,
                        Style::default().fg(th.text_muted).bg(row_bg),
                    ))),
                    Rect::new(row_r.right().saturating_sub(right_w), cur_y, right_w, 1),
                );
            }

            // Left side: bar · indent · status · name · badges
            let (dot, dot_color) = status_symbol_and_color(node.status, state.tick, state);
            let indent = "  ".repeat(*depth);
            let branch = if *depth > 0 { "└ " } else { "" };
            let bar = if is_cursor { "▌" } else { " " };

            let perm_cnt = state.pending_permissions.get(tab_id).map(Vec::len).unwrap_or(0);
            let elicit_cnt = state.pending_elicitations.get(tab_id).map(Vec::len).unwrap_or(0);
            let pending_cnt = perm_cnt + elicit_cnt;

            let mut badge_spans: Vec<Span<'static>> = Vec::new();
            if is_primary {
                badge_spans.push(Span::styled(
                    " 主",
                    Style::default().fg(th.accent).bg(row_bg),
                ));
            } else if is_secondary {
                badge_spans.push(Span::styled(
                    " 副",
                    Style::default().fg(th.accent_secondary).bg(row_bg),
                ));
            }
            if node.depth > 0 {
                badge_spans.push(Span::styled(
                    if node.sub_agent_mode.as_deref() == Some("read-only") {
                        " 只读"
                    } else {
                        " 子"
                    },
                    Style::default().fg(th.status_warn).bg(row_bg),
                ));
            } else if node.collaboration_enabled {
                badge_spans.push(Span::styled(
                    " 协作",
                    Style::default().fg(th.accent).bg(row_bg),
                ));
            }
            if pending_cnt > 0 {
                badge_spans.push(Span::styled(
                    format!(" ▲{pending_cnt}"),
                    Style::default()
                        .fg(th.status_warn)
                        .bg(row_bg)
                        .add_modifier(Modifier::BOLD),
                ));
            }

            let prefix_w = 1
                + UnicodeWidthStr::width(indent.as_str()) as u16
                + UnicodeWidthStr::width(branch) as u16
                + 2; // status glyph + space
            let badge_w: u16 = badge_spans
                .iter()
                .map(|s| UnicodeWidthStr::width(s.content.as_ref()) as u16)
                .sum();
            let name_budget = row_r
                .width
                .saturating_sub(prefix_w + badge_w + right_w + 1)
                .max(4) as usize;

            let mut left_spans: Vec<Span<'static>> = vec![
                Span::styled(bar, Style::default().fg(th.accent).bg(row_bg)),
                Span::styled(indent, Style::default().bg(row_bg)),
                Span::styled(branch, Style::default().fg(th.text_muted).bg(row_bg)),
                Span::styled(format!("{dot} "), Style::default().fg(dot_color).bg(row_bg)),
                Span::styled(
                    truncate_to_width(&node.agent_name, name_budget),
                    Style::default()
                        .fg(th.text_primary)
                        .bg(row_bg)
                        .add_modifier(if is_primary || is_cursor {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ),
            ];
            left_spans.extend(badge_spans);

            let left_w = row_r.width.saturating_sub(right_w);
            frame.render_widget(
                Paragraph::new(Line::from(left_spans)),
                Rect::new(row_r.x, cur_y, left_w, 1),
            );

            // Buttons are pushed after the row hit so they win the reverse-order hit test
            if show_buttons {
                let mut bx = row_r.right();
                for (lbl, color, target) in buttons {
                    let w = UnicodeWidthStr::width(lbl) as u16;
                    bx = bx.saturating_sub(w);
                    let r = Rect::new(bx, cur_y, w, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            lbl,
                            Style::default().fg(color).bg(row_bg),
                        ))),
                        r,
                    );
                    hits.push_hit(r, target);
                    bx = bx.saturating_sub(1);
                }
            }

            cur_y += 1;
        }
    }

    // ---- 5. Quick agents ----
    let bottom = chunks[4];
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "─".repeat(bottom.width as usize),
            Style::default().fg(th.divider),
        ))),
        Rect::new(bottom.x, bottom.y, bottom.width, 1),
    );
    let chips_y = bottom.y + 1;
    if chips_y < bottom.bottom() {
        let mut ax = bottom.x + 1;
        for agent in &state.agents {
            let chip = format!("+{}", agent.id);
            let w = UnicodeWidthStr::width(chip.as_str()) as u16;
            if ax + w > bottom.right() {
                break;
            }
            let r = Rect::new(ax, chips_y, w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    chip,
                    Style::default().fg(if agent.installed {
                        th.text_secondary
                    } else {
                        th.text_muted
                    }),
                ))),
                r,
            );
            hits.push_hit(r, HitTarget::SidebarQuickAgent(agent.id.clone()));
            ax += w + 2;
        }
    }
}
