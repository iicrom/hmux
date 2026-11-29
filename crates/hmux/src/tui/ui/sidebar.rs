use crate::protocol::TabStatus;
use crate::tui::markdown::truncate_to_width;
use crate::tui::selection::{HitMap, HitTarget, ScrollTarget};
use crate::tui::state::{FocusZone, InteractionMode, SidebarFilter, TuiState};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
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
    let focused = state.focus == FocusZone::Sidebar;
    let border_color = if focused {
        state.theme.border_focus
    } else {
        state.theme.border_subtle
    };

    let block = Block::default()
        .title(Line::from(Span::styled(
            " 会话树 ",
            Style::default()
                .fg(if focused {
                    state.theme.accent
                } else {
                    state.theme.text_secondary
                })
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(state.theme.bg_panel));

    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 8 || inner.height < 6 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // search box
            Constraint::Length(1), // filter tabs
            Constraint::Min(3),    // session tree
            Constraint::Length(3), // quick agents bar
        ])
        .split(inner);

    // 1. Search bar
    let (search_vis, _) = state.sidebar_query.single_line_view(chunks[0].width.saturating_sub(3) as usize);
    let search_line = if state.sidebar_query.is_empty() {
        Line::from(vec![
            Span::styled("🔍 ", Style::default().fg(state.theme.text_muted)),
            Span::styled(
                if focused && state.mode == InteractionMode::Input {
                    "输入过滤关键字..."
                } else {
                    "过滤会话/目录 (/)"
                },
                Style::default().fg(state.theme.text_muted),
            ),
        ])
    } else {
        Line::from(vec![
            Span::styled("🔍 ", Style::default().fg(state.theme.accent)),
            Span::styled(search_vis, Style::default().fg(state.theme.text_primary)),
        ])
    };
    frame.render_widget(
        Paragraph::new(search_line).style(Style::default().bg(state.theme.bg_surface)),
        chunks[0],
    );
    hits.push_hit(chunks[0], HitTarget::SidebarSearch);

    // 2. Filter tabs
    let mut fx = chunks[1].x;
    let fy = chunks[1].y;
    for (filter, label) in [
        (SidebarFilter::All, "全部"),
        (SidebarFilter::Running, "运行"),
        (SidebarFilter::Waiting, "待审"),
    ] {
        let active = state.sidebar_filter == filter;
        let text = format!(" {label} ");
        let w = UnicodeWidthStr::width(text.as_str()) as u16;
        if fx + w <= chunks[1].right() {
            let r = Rect::new(fx, fy, w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    text,
                    if active {
                        Style::default()
                            .fg(state.theme.bg_app)
                            .bg(state.theme.accent)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(state.theme.text_muted)
                    },
                ))),
                r,
            );
            hits.push_hit(r, HitTarget::SidebarFilter(filter));
            fx += w + 1;
        }
    }
    let count_str = format!("{}项", state.sessions.len());
    let cw = UnicodeWidthStr::width(count_str.as_str()) as u16;
    if chunks[1].right() > fx + cw {
        let cr = Rect::new(chunks[1].right() - cw, fy, cw, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                count_str,
                Style::default().fg(state.theme.text_muted),
            ))),
            cr,
        );
    }

    // 3. Session Tree
    let nodes = state.visible_sidebar_nodes();
    hits.push_scroll(chunks[2], ScrollTarget::Sidebar);

    if nodes.is_empty() {
        let empty_msg = if state.sessions.is_empty() {
            vec![
                Line::default(),
                Line::from(Span::styled(
                    "暂无活动 ACP 会话",
                    Style::default()
                        .fg(state.theme.text_secondary)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    "按 n 新建 或 H 恢复历史",
                    Style::default().fg(state.theme.text_muted),
                )),
            ]
        } else {
            vec![
                Line::default(),
                Line::from(Span::styled(
                    "无匹配的会话",
                    Style::default().fg(state.theme.text_muted),
                )),
            ]
        };
        frame.render_widget(Paragraph::new(empty_msg), chunks[2]);
    } else {
        let max_rows = (chunks[2].height / 2).max(1) as usize;
        let selected = state.sidebar_selected_idx.min(nodes.len().saturating_sub(1));
        let start = selected.saturating_sub(max_rows.saturating_sub(1));

        let mut cur_y = chunks[2].y;
        for (idx, (tab_id, depth)) in nodes.iter().enumerate().skip(start) {
            if cur_y >= chunks[2].bottom() {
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
                state.theme.bg_active
            } else if is_cursor {
                state.theme.bg_surface
            } else {
                state.theme.bg_panel
            };

            let (dot, dot_color) = status_symbol_and_color(node.status, state.tick, state);
            let indent = "  ".repeat(*depth);
            let branch = if *depth > 0 { "└ " } else { "" };

            let perm_cnt = state.pending_permissions.get(tab_id).map(Vec::len).unwrap_or(0);
            let elicit_cnt = state.pending_elicitations.get(tab_id).map(Vec::len).unwrap_or(0);
            let pending_cnt = perm_cnt + elicit_cnt;

            let mut spans = vec![
                Span::styled(indent.clone(), Style::default().bg(row_bg)),
                Span::styled(branch, Style::default().fg(state.theme.text_muted).bg(row_bg)),
                Span::styled(format!("{dot} "), Style::default().fg(dot_color).bg(row_bg)),
                Span::styled(
                    truncate_to_width(&node.agent_name, chunks[2].width.saturating_sub(10) as usize),
                    Style::default()
                        .fg(state.theme.text_primary)
                        .bg(row_bg)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            if is_primary {
                spans.push(Span::styled(
                    " 主",
                    Style::default().fg(state.theme.accent).bg(row_bg),
                ));
            } else if is_secondary {
                spans.push(Span::styled(
                    " 副",
                    Style::default().fg(state.theme.accent_secondary).bg(row_bg),
                ));
            }
            if node.depth > 0 {
                spans.push(Span::styled(
                    if node.sub_agent_mode.as_deref() == Some("read-only") {
                        " 只读"
                    } else {
                        " 子"
                    },
                    Style::default().fg(state.theme.status_warn).bg(row_bg),
                ));
            } else if node.collaboration_enabled {
                spans.push(Span::styled(
                    " 协作",
                    Style::default().fg(state.theme.accent).bg(row_bg),
                ));
            }
            if pending_cnt > 0 {
                spans.push(Span::styled(
                    format!(" [{pending_cnt}待]"),
                    Style::default()
                        .fg(state.theme.status_warn)
                        .bg(row_bg)
                        .add_modifier(Modifier::BOLD),
                ));
            }

            let row1 = Rect::new(chunks[2].x, cur_y, chunks[2].width, 1);
            frame.render_widget(
                Paragraph::new(Line::from(spans)).style(Style::default().bg(row_bg)),
                row1,
            );

            // Quick right-side action buttons on primary or cursor row
            if is_primary || is_cursor {
                let can_stop = matches!(
                    node.status,
                    TabStatus::Running | TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                );
                let mut rx = row1.right();
                let close_r = Rect::new(rx.saturating_sub(3), cur_y, 3.min(row1.width), 1);
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        "[×]",
                        Style::default().fg(state.theme.status_error).bg(row_bg),
                    ))),
                    close_r,
                );
                hits.push_hit(close_r, HitTarget::SidebarCloseSession(tab_id.clone()));
                rx = close_r.x;

                if can_stop && rx >= row1.x + 6 {
                    let stop_r = Rect::new(rx - 3, cur_y, 3, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            "[■]",
                            Style::default().fg(state.theme.status_warn).bg(row_bg),
                        ))),
                        stop_r,
                    );
                    hits.push_hit(stop_r, HitTarget::SidebarStopSession(tab_id.clone()));
                    rx = stop_r.x;
                }
                if rx >= row1.x + 6 {
                    let split_r = Rect::new(rx - 3, cur_y, 3, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            "[分]",
                            Style::default().fg(state.theme.accent_secondary).bg(row_bg),
                        ))),
                        split_r,
                    );
                    hits.push_hit(split_r, HitTarget::SidebarSplitSession(tab_id.clone()));
                }
            }

            let folder = node
                .cwd
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_else(|| node.cwd.to_str().unwrap_or(""));
            let sub_text = if let Some(title) = node.title.as_deref() {
                format!("{indent}  {title} · {folder}")
            } else {
                format!("{indent}  📁 {folder}")
            };

            let row_height = if cur_y + 1 < chunks[2].bottom() {
                let row2 = Rect::new(chunks[2].x, cur_y + 1, chunks[2].width, 1);
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        truncate_to_width(&sub_text, chunks[2].width as usize),
                        Style::default().fg(state.theme.text_muted).bg(row_bg),
                    )))
                    .style(Style::default().bg(row_bg)),
                    row2,
                );
                2
            } else {
                1
            };

            let full_row = Rect::new(chunks[2].x, cur_y, chunks[2].width, row_height);
            // Push base row hit BEFORE action buttons? Wait: we already pushed action buttons, so
            // push full_row only if we register row first! Let's fix order: check hits reverse order!
            // Actually hits are tested in reverse order, so anything pushed AFTER full_row wins.
            // Let's push row selection hit on non-button area or push buttons after row.
            // Wait: we already pushed buttons above, so let's push row hit ONLY on line 2 + left portion of line 1!
            let left_w = chunks[2].width.saturating_sub(if is_primary || is_cursor { 9 } else { 0 });
            if left_w > 0 {
                hits.push_hit(
                    Rect::new(chunks[2].x, cur_y, left_w, 1),
                    HitTarget::SidebarSelectSession(tab_id.clone()),
                );
            }
            if row_height == 2 {
                hits.push_hit(
                    Rect::new(chunks[2].x, cur_y + 1, chunks[2].width, 1),
                    HitTarget::SidebarSelectSession(tab_id.clone()),
                );
            }
            let _ = full_row;
            cur_y += row_height;
        }
    }

    // 4. Bottom Quick Agents Bar
    let qblock = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(state.theme.border_subtle))
        .style(Style::default().bg(state.theme.bg_panel));
    let qinner = qblock.inner(chunks[3]);
    frame.render_widget(qblock, chunks[3]);
    if qinner.height >= 2 {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("已注册 Agent ({})", state.agents.len()),
                Style::default().fg(state.theme.text_muted),
            ))),
            Rect::new(qinner.x, qinner.y, qinner.width, 1),
        );
        let mut ax = qinner.x;
        let ay = qinner.y + 1;
        for agent in &state.agents {
            let chip = format!(" {} ", agent.name);
            let w = UnicodeWidthStr::width(chip.as_str()) as u16;
            if ax + w > qinner.right() {
                break;
            }
            let r = Rect::new(ax, ay, w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    chip,
                    Style::default()
                        .fg(if agent.installed {
                            state.theme.text_primary
                        } else {
                            state.theme.text_muted
                        })
                        .bg(state.theme.bg_surface),
                ))),
                r,
            );
            hits.push_hit(r, HitTarget::SidebarQuickAgent(agent.id.clone()));
            ax += w + 1;
        }
    }
}
