use crate::protocol::{SessionSnapshot, TabStatus};
use crate::tui::markdown::{render_markdown, sanitize_terminal_text, truncate_to_width, wrap_plain_text};
use crate::tui::selection::{HitMap, HitTarget, ScrollTarget, SelectablePane};
use crate::tui::slash::{
    build_slash_entries, find_config_option, flatten_select_choices, parse_slash_query,
};
use crate::tui::state::{
    ElicitationFieldValue, FocusZone, InteractionMode, PaneTarget, TimelineItem, TuiState,
};
use crate::tui::ui::sidebar::status_symbol_and_color;
use agent_client_protocol::v1::schema::{SessionConfigKind, SessionConfigOptionCategory};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
};
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Default)]
pub struct PaneRenderInfo {
    pub viewport_height: usize,
    pub max_scroll: usize,
    pub cursor_pos: Option<(u16, u16)>,
}

fn format_k_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

fn current_select_label(session: &SessionSnapshot, target: SessionConfigOptionCategory, fallback: &str) -> Option<String> {
    let opt = find_config_option(&session.config_options, target, fallback)?;
    if let SessionConfigKind::Select(sel) = &opt.kind {
        let cur = sel.current_value.to_string();
        let choices = flatten_select_choices(opt);
        if let Some((_, name, _)) = choices.into_iter().find(|(v, _, _)| *v == cur) {
            return Some(name);
        }
        return Some(cur);
    }
    None
}

fn current_session_mode_label(session: &SessionSnapshot) -> Option<String> {
    if let Some(modes) = &session.session_modes {
        if let Some(m) = modes
            .available_modes
            .iter()
            .find(|m| m.id == modes.current_mode_id)
        {
            return Some(m.name.clone());
        }
        if !modes.current_mode_id.is_empty() {
            return Some(modes.current_mode_id.clone());
        }
    }
    if let Some(lbl) = current_select_label(session, SessionConfigOptionCategory::Mode, "mode") {
        return Some(lbl);
    }
    session.applied_session_mode.clone()
}

fn render_empty_pane(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    pane: PaneTarget,
    focused: bool,
    hits: &mut HitMap,
) {
    let border_color = if focused {
        state.theme.border_focus
    } else {
        state.theme.border_subtle
    };
    let title = if pane == PaneTarget::Secondary {
        " 副屏 (分屏对比) "
    } else {
        " Hmux 工作台 "
    };
    let block = Block::default()
        .title(Line::from(Span::styled(
            title,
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
        .style(Style::default().bg(state.theme.bg_app));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    hits.push_hit(area, HitTarget::PaneFocus(pane));

    if inner.width < 12 || inner.height < 6 {
        return;
    }

    let mut lines = vec![
        Line::default(),
        Line::from(Span::styled(
            if pane == PaneTarget::Secondary {
                "选择或新建副屏并列会话"
            } else {
                "欢迎使用 Hmux 本地多 Agent 终端工作台"
            },
            Style::default()
                .fg(state.theme.text_primary)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!("当前工作目录: {}", state.default_cwd_string()),
            Style::default().fg(state.theme.text_muted),
        )),
        Line::default(),
        Line::from(vec![
            Span::styled(
                " [n] 新建会话 ",
                Style::default()
                    .fg(state.theme.bg_app)
                    .bg(state.theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                " [H] 恢复历史会话 ",
                Style::default()
                    .fg(state.theme.text_primary)
                    .bg(state.theme.bg_surface),
            ),
            Span::raw("  "),
            Span::styled(
                " [Ctrl+P] 命令面板 ",
                Style::default()
                    .fg(state.theme.text_secondary)
                    .bg(state.theme.bg_surface),
            ),
        ]),
        Line::default(),
        Line::from(Span::styled(
            "提示: 退出 TUI (`Esc` -> `q` 或 `Ctrl+Q`) 后后台 hmux-server 持续运行",
            Style::default().fg(state.theme.text_muted),
        )),
        Line::from(Span::styled(
            "      可通过 `hmux ls` 查看会话，或 `hmux kill-server` 关闭后台服务",
            Style::default().fg(state.theme.text_muted),
        )),
    ];

    let candidates: Vec<&SessionSnapshot> = state
        .session_order
        .iter()
        .filter_map(|id| state.sessions.get(id))
        .filter(|s| pane == PaneTarget::Primary || state.active_tab_id.as_deref() != Some(s.tab_id.as_str()))
        .collect();
    if !candidates.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            "已有会话可在此屏打开:",
            Style::default()
                .fg(state.theme.text_secondary)
                .add_modifier(Modifier::BOLD),
        )));
    }

    let pad_y = inner.height.saturating_sub((lines.len() + candidates.len()).min(inner.height as usize) as u16) / 3;
    let body_area = Rect::new(
        inner.x + 2,
        inner.y + pad_y,
        inner.width.saturating_sub(4),
        inner.height.saturating_sub(pad_y),
    );
    frame.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }),
        body_area,
    );

    let list_y = body_area.y + 9;
    for (idx, s) in candidates.iter().take(6).enumerate() {
        let y = list_y + idx as u16;
        if y >= inner.bottom() {
            break;
        }
        let r = Rect::new(body_area.x, y, body_area.width.min(54), 1);
        let label = format!(
            " • {} ({}) [{}]",
            s.agent_name,
            s.cwd.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            if s.depth > 0 { "子代理" } else { "主会话" }
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&label, r.width as usize),
                Style::default()
                    .fg(state.theme.text_primary)
                    .bg(state.theme.bg_surface),
            ))),
            r,
        );
        hits.push_hit(
            r,
            if pane == PaneTarget::Secondary {
                HitTarget::PaneOpenChildSplit(s.tab_id.clone())
            } else {
                HitTarget::SidebarSelectSession(s.tab_id.clone())
            },
        );
    }
}

pub fn render_session_pane(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    tab_id: Option<&str>,
    pane: PaneTarget,
    hits: &mut HitMap,
) -> PaneRenderInfo {
    let focused = match pane {
        PaneTarget::Primary => state.focus == FocusZone::PrimaryPane,
        PaneTarget::Secondary => state.focus == FocusZone::SecondaryPane,
    };

    let Some(tid) = tab_id else {
        render_empty_pane(frame, area, state, pane, focused, hits);
        return PaneRenderInfo::default();
    };
    let Some(session) = state.sessions.get(tid) else {
        render_empty_pane(frame, area, state, pane, focused, hits);
        return PaneRenderInfo::default();
    };

    let border_color = if focused {
        if pane == PaneTarget::Secondary {
            state.theme.accent_secondary
        } else {
            state.theme.border_focus
        }
    } else {
        state.theme.border_subtle
    };

    let pane_tag = if pane == PaneTarget::Primary { "主屏" } else { "副屏" };
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(" {pane_tag} · {} ", session.agent_name),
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
        .style(Style::default().bg(state.theme.bg_app));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    hits.push_hit(area, HitTarget::PaneFocus(pane));

    if inner.width < 12 || inner.height < 8 {
        return PaneRenderInfo::default();
    }

    let pane_state = state.pane_state(pane);
    let pending_perm = state
        .pending_permissions
        .get(tid)
        .and_then(|q| q.first());
    let perm_count = state.pending_permissions.get(tid).map(Vec::len).unwrap_or(0);
    let pending_elicit = state
        .pending_elicitations
        .get(tid)
        .and_then(|q| q.first());
    let elicit_count = state.pending_elicitations.get(tid).map(Vec::len).unwrap_or(0);
    let active_urls = state
        .active_url_elicitations
        .get(tid)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    // Estimate dynamic heights for inline permission/elicitation/composer
    let perm_h = if let Some(perm) = pending_perm {
        let mut h = 3u16;
        if pane_state.perm_show_details && perm.raw_input().is_some() {
            h += 4;
        }
        h
    } else {
        0
    };

    let elicit_h = if let Some(el) = pending_elicit {
        if el.mode == "url" {
            4u16
        } else {
            let fcount = pane_state
                .elicit_form
                .as_ref()
                .map(|f| f.fields.len())
                .unwrap_or(0);
            (4 + fcount.min(4) * 2).min(12) as u16
        }
    } else if !active_urls.is_empty() {
        2u16
    } else {
        0
    };

    let composer_inner_w = inner.width.saturating_sub(10).max(8) as usize;
    let (wrapped_composer, (cur_row, cur_col)) = pane_state.composer.visual_lines(composer_inner_w);
    let composer_lines_h = wrapped_composer.len().clamp(1, 5) as u16;
    let composer_box_h = composer_lines_h + 2; // borders + status error line handled cleanly
    let error_line_h = if pane_state.send_error.is_some() { 1 } else { 0 };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),                               // header
            Constraint::Min(3),                                  // chat stream
            Constraint::Length(perm_h),                          // permission bar
            Constraint::Length(elicit_h),                        // elicitation bar
            Constraint::Length(composer_box_h + error_line_h),   // composer
        ])
        .split(inner);

    // ---- 1. Header Bar ----
    render_pane_header(frame, chunks[0], state, session, pane, hits);

    // ---- 2. Chat Stream ----
    let chat_area = chunks[1];
    let timeline = state.timelines.get(tid).map(Vec::as_slice).unwrap_or(&[]);
    hits.push_scroll(
        chat_area,
        if pane == PaneTarget::Primary {
            ScrollTarget::PrimaryChat
        } else {
            ScrollTarget::SecondaryChat
        },
    );
    hits.push_selectable(
        Rect::new(
            chat_area.x,
            chat_area.y,
            chat_area.width.saturating_sub(1),
            chat_area.height,
        ),
        if pane == PaneTarget::Primary {
            SelectablePane::PrimaryChat
        } else {
            SelectablePane::SecondaryChat
        },
    );

    let (viewport_height, max_scroll) = render_chat_stream(
        frame,
        chat_area,
        state,
        session,
        pane,
        pane_state,
        timeline,
        focused,
        hits,
    );

    // ---- 3. Inline Permission Bar ----
    if let Some(perm) = pending_perm {
        render_inline_permission(
            frame,
            chunks[2],
            state,
            pane,
            pane_state,
            perm,
            perm_count,
            hits,
        );
    }

    // ---- 4. Inline Elicitation Bar ----
    let mut elicit_cursor: Option<(u16, u16)> = None;
    if let Some(el) = pending_elicit {
        elicit_cursor = render_inline_elicitation(
            frame,
            chunks[3],
            state,
            session.tab_id.as_str(),
            pane,
            pane_state,
            el,
            elicit_count,
            focused && matches!(state.modal, crate::tui::state::ActiveModal::None),
            hits,
        );
    } else if let Some(first_url) = active_urls.first() {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(state.theme.status_elicit))
            .style(Style::default().bg(state.theme.bg_panel));
        let u_inner = block.inner(chunks[3]);
        frame.render_widget(block, chunks[3]);
        if u_inner.height >= 1 {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    format!("等待外部链接完成回调: {}", first_url.url),
                    Style::default().fg(state.theme.status_elicit),
                ))),
                u_inner,
            );
        }
    }

    // ---- 5. Composer + Slash Popup ----
    let composer_area = chunks[4];
    let composer_rect = Rect::new(
        composer_area.x,
        composer_area.y + error_line_h,
        composer_area.width,
        composer_box_h,
    );
    if let Some(err) = &pane_state.send_error {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!("⚠ {err}"), composer_area.width as usize),
                Style::default().fg(state.theme.status_error),
            ))),
            Rect::new(composer_area.x, composer_area.y, composer_area.width, 1),
        );
    }

    let can_send = matches!(session.status, TabStatus::Idle | TabStatus::Starting);
    let comp_border_color = if focused && state.mode == InteractionMode::Input {
        state.theme.border_focus
    } else {
        state.theme.border_subtle
    };
    let comp_title = if state.mode == InteractionMode::Input && focused {
        " 输入 (Enter发送 · Shift+Enter/Ctrl+J换行 · /命令 · Esc导航) "
    } else if can_send {
        " 按 i / Enter 输入消息 "
    } else {
        " Agent 执行中 (Esc/K 停止) "
    };
    let comp_block = Block::default()
        .title(Line::from(Span::styled(
            truncate_to_width(comp_title, composer_rect.width.saturating_sub(2) as usize),
            Style::default().fg(state.theme.text_muted),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(comp_border_color))
        .style(Style::default().bg(state.theme.bg_panel));
    let comp_inner = comp_block.inner(composer_rect);
    frame.render_widget(comp_block, composer_rect);
    hits.push_hit(composer_rect, HitTarget::PaneComposer(pane));

    let mut composer_cursor: Option<(u16, u16)> = None;
    if comp_inner.width >= 6 && comp_inner.height >= 1 {
        let send_btn_w = 7u16;
        let text_w = comp_inner.width.saturating_sub(send_btn_w + 1);
        let text_rect = Rect::new(comp_inner.x, comp_inner.y, text_w, comp_inner.height);
        let send_rect = Rect::new(comp_inner.x + text_w + 1, comp_inner.y, send_btn_w, 1);

        if pane_state.composer.is_empty() {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(
                        &format!("给 {} 发送指令 (/help 查看斜杠命令)...", session.agent_name),
                        text_w as usize,
                    ),
                    Style::default().fg(state.theme.text_muted),
                ))),
                text_rect,
            );
            composer_cursor = Some((text_rect.x, text_rect.y));
        } else {
            let max_vis = comp_inner.height as usize;
            let scroll_r = cur_row.saturating_sub(max_vis.saturating_sub(1));
            let vis_lines: Vec<Line<'static>> = wrapped_composer
                .iter()
                .skip(scroll_r)
                .take(max_vis)
                .map(|l| Line::from(Span::styled(l.clone(), Style::default().fg(state.theme.text_primary))))
                .collect();
            frame.render_widget(Paragraph::new(vis_lines), text_rect);
            let cy = text_rect.y + cur_row.saturating_sub(scroll_r) as u16;
            let cx = text_rect.x + (cur_col as u16).min(text_w.saturating_sub(1));
            composer_cursor = Some((cx, cy));
        }

        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " 发送▸ ",
                if can_send && !pane_state.composer.is_empty() {
                    Style::default()
                        .fg(state.theme.bg_app)
                        .bg(state.theme.accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                        .fg(state.theme.text_muted)
                        .bg(state.theme.bg_surface)
                },
            ))),
            send_rect,
        );
        hits.push_hit(send_rect, HitTarget::PaneSend(pane));
    }

    // Floating Slash Autocomplete Popup above composer
    if focused
        && state.mode == InteractionMode::Input
        && !pane_state.slash_dismissed
        && matches!(state.modal, crate::tui::state::ActiveModal::None)
        && let Some(sq) = parse_slash_query(pane_state.composer.as_str())
    {
        let entries = build_slash_entries(session, &sq);
        if !entries.is_empty() && chat_area.height >= 4 {
            let show_n = entries.len().min(7).min(chat_area.height.saturating_sub(2) as usize);
            let pop_h = show_n as u16 + 2;
            let pop_w = chat_area.width.min(64);
            let pop_rect = Rect::new(
                composer_rect.x,
                composer_rect.y.saturating_sub(pop_h),
                pop_w,
                pop_h,
            );
            crate::tui::ui::modals::clear_overlay_rect(frame, pop_rect);
            let pop_block = Block::default()
                .title(Line::from(Span::styled(
                    " / 斜杠命令补全 (↑/↓ 选择 · Tab/Enter 确认) ",
                    Style::default().fg(state.theme.accent),
                )))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(state.theme.border_focus))
                .style(Style::default().bg(state.theme.bg_panel));
            let pop_inner = pop_block.inner(pop_rect);
            frame.render_widget(pop_block, pop_rect);

            let sel = pane_state.slash_selected_idx.min(entries.len().saturating_sub(1));
            let start = sel.saturating_sub(show_n.saturating_sub(1));
            for (row_off, (idx, entry)) in entries.iter().enumerate().skip(start).take(show_n).enumerate() {
                let row_r = Rect::new(pop_inner.x, pop_inner.y + row_off as u16, pop_inner.width, 1);
                let active = idx == sel;
                let bg = if active { state.theme.bg_active } else { state.theme.bg_panel };
                let line = Line::from(vec![
                    Span::styled(
                        format!("{:<14}", truncate_to_width(&entry.title, 14)),
                        Style::default()
                            .fg(state.theme.accent)
                            .bg(bg)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        truncate_to_width(
                            &format!(" {} [{}]", entry.subtitle, entry.category),
                            pop_inner.width.saturating_sub(14) as usize,
                        ),
                        Style::default().fg(state.theme.text_secondary).bg(bg),
                    ),
                ]);
                frame.render_widget(Paragraph::new(line).style(Style::default().bg(bg)), row_r);
                hits.push_hit(row_r, HitTarget::PaneSlashSelect { pane, idx });
            }
        }
    }

    let final_cursor = if focused
        && state.mode == InteractionMode::Input
        && matches!(state.modal, crate::tui::state::ActiveModal::None)
    {
        elicit_cursor.or(composer_cursor)
    } else {
        None
    };

    PaneRenderInfo {
        viewport_height,
        max_scroll,
        cursor_pos: final_cursor,
    }
}

fn render_pane_header(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    session: &SessionSnapshot,
    pane: PaneTarget,
    hits: &mut HitMap,
) {
    if area.height < 2 || area.width < 10 {
        return;
    }
    let row1 = Rect::new(area.x, area.y, area.width, 1);
    let row2 = Rect::new(area.x, area.y + 1, area.width, 1);

    let (dot, dot_color) = status_symbol_and_color(session.status, state.tick, state);
    let mut left_spans = vec![
        Span::styled(format!("{dot} "), Style::default().fg(dot_color)),
        Span::styled(
            session.agent_name.clone(),
            Style::default()
                .fg(state.theme.text_primary)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(title) = session.title.as_deref() {
        left_spans.push(Span::styled(
            format!(" · {}", truncate_to_width(title, area.width.saturating_sub(32) as usize)),
            Style::default().fg(state.theme.text_secondary),
        ));
    }
    if session.depth > 0 {
        left_spans.push(Span::styled(
            if session.sub_agent_mode.as_deref() == Some("read-only") {
                " [只读子代理]"
            } else {
                " [子代理]"
            },
            Style::default().fg(state.theme.status_warn),
        ));
        if let Some(m) = &session.applied_session_mode {
            left_spans.push(Span::styled(
                format!(" [ACP:{m}]"),
                Style::default().fg(state.theme.accent_secondary),
            ));
        }
        if let Some(m) = &session.applied_model {
            left_spans.push(Span::styled(
                format!(" [模型:{m}]"),
                Style::default().fg(state.theme.accent),
            ));
        }
    } else if session.collaboration_enabled {
        left_spans.push(Span::styled(
            format!(" [协作MCP D0..{}]", session.max_depth),
            Style::default().fg(state.theme.accent),
        ));
    } else if session.mcp_injected {
        left_spans.push(Span::styled(
            " [协作MCP:暂停]",
            Style::default().fg(state.theme.status_warn),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(left_spans)), row1);

    // Right actions on row 1
    let mut rx = row1.right();
    let can_stop = matches!(
        session.status,
        TabStatus::Running | TabStatus::WaitingPermission | TabStatus::WaitingElicitation
    );
    let mut btns: Vec<(&str, Style, HitTarget)> = vec![(
        " ×关闭 ",
        Style::default()
            .fg(state.theme.status_error)
            .bg(state.theme.bg_surface),
        HitTarget::PaneClose(pane),
    )];
    if can_stop {
        btns.push((
            " ■停止 ",
            Style::default()
                .fg(state.theme.status_warn)
                .bg(state.theme.bg_surface),
            HitTarget::PaneStop(pane),
        ));
    }
    if state.split_mode && state.secondary_tab_id.is_some() {
        btns.push((
            " ⇄ ",
            Style::default()
                .fg(state.theme.text_secondary)
                .bg(state.theme.bg_surface),
            HitTarget::PaneSwap(pane),
        ));
    }
    btns.push((
        if state.split_mode { " 单屏 " } else { " 分屏 " },
        Style::default()
            .fg(state.theme.accent_secondary)
            .bg(state.theme.bg_surface),
        HitTarget::PaneToggleSplit(pane),
    ));

    for (lbl, st, target) in btns {
        let w = UnicodeWidthStr::width(lbl) as u16;
        if rx < row1.x + w + 12 {
            break;
        }
        rx -= w;
        let r = Rect::new(rx, row1.y, w, 1);
        frame.render_widget(Paragraph::new(Line::from(Span::styled(lbl, st))), r);
        hits.push_hit(r, target);
        rx = rx.saturating_sub(1);
    }

    // Row 2: CWD, parent jump, model/effort pills, context usage
    let mut x = row2.x;
    let max_x = row2.right();
    let mut push_chip = |lbl: String, style: Style, target: Option<HitTarget>| {
        let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
        if x + w > max_x {
            return;
        }
        let r = Rect::new(x, row2.y, w, 1);
        frame.render_widget(Paragraph::new(Line::from(Span::styled(lbl, style))), r);
        if let Some(t) = target {
            hits.push_hit(r, t);
        }
        x += w + 1;
    };

    if let Some(pid) = &session.parent_tab_id {
        push_chip(
            " ↑父会话 ".to_string(),
            Style::default()
                .fg(state.theme.accent)
                .bg(state.theme.bg_surface),
            Some(HitTarget::PaneJumpParent(pid.clone())),
        );
    }

    if session.depth == 0 {
        let (lbl, fg) = if session.collaboration_enabled {
            (
                format!(" ⚙协作:D0..{} ", session.max_depth),
                state.theme.accent,
            )
        } else if session.mcp_injected {
            (" ⚙协作:暂停 ".to_string(), state.theme.status_warn)
        } else {
            (" ⚙独立/协作 ".to_string(), state.theme.text_secondary)
        };
        push_chip(
            lbl,
            Style::default().fg(fg).bg(state.theme.bg_surface),
            Some(HitTarget::PaneEditCollab(pane)),
        );
    }

    let cwd_str = session.cwd.display().to_string();
    let cwd_short = truncate_to_width(&cwd_str, (area.width / 3).max(12) as usize);
    push_chip(
        format!("📁 {cwd_short}"),
        Style::default().fg(state.theme.text_muted),
        Some(HitTarget::PaneCopyCwd(pane)),
    );

    if let Some(model) = current_select_label(session, SessionConfigOptionCategory::Model, "model") {
        push_chip(
            format!(" 模型:{} ", truncate_to_width(&model, 18)),
            Style::default()
                .fg(state.theme.text_primary)
                .bg(state.theme.bg_surface),
            Some(HitTarget::PaneSelectModel(pane)),
        );
    }
    if let Some(mode_lbl) = current_session_mode_label(session) {
        let clickable = session.session_modes.is_some()
            || find_config_option(&session.config_options, SessionConfigOptionCategory::Mode, "mode")
                .is_some();
        push_chip(
            format!(" 模式:{} ", truncate_to_width(&mode_lbl, 12)),
            Style::default()
                .fg(state.theme.status_warn)
                .bg(state.theme.bg_surface),
            clickable.then_some(HitTarget::PaneSelectMode(pane)),
        );
    }
    if let Some(effort) = current_select_label(session, SessionConfigOptionCategory::ThoughtLevel, "effort") {
        push_chip(
            format!(" 推理:{} ", truncate_to_width(&effort, 10)),
            Style::default()
                .fg(state.theme.accent_secondary)
                .bg(state.theme.bg_surface),
            Some(HitTarget::PaneSelectEffort(pane)),
        );
    }

    // Context window & cost on right side of row 2
    if let (Some(used), Some(win)) = (session.context_used, session.context_window)
        && win > 0
    {
        let pct = ((used as f64 / win as f64) * 100.0).round() as u64;
        let cost_str = session
            .session_cost
            .as_ref()
            .map(|c| format!(" · {:.3}{}", c.amount, c.currency))
            .unwrap_or_default();
        let ctx_lbl = format!("{}% ({}/{}){}", pct, format_k_tokens(used), format_k_tokens(win), cost_str);
        let cw = UnicodeWidthStr::width(ctx_lbl.as_str()) as u16;
        if max_x >= x + cw + 1 {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    ctx_lbl,
                    Style::default().fg(if pct >= 85 {
                        state.theme.status_warn
                    } else {
                        state.theme.text_muted
                    }),
                ))),
                Rect::new(max_x - cw, row2.y, cw, 1),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_chat_stream(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    session: &SessionSnapshot,
    pane: PaneTarget,
    pane_state: &crate::tui::state::PaneViewState,
    timeline: &[TimelineItem],
    focused: bool,
    hits: &mut HitMap,
) -> (usize, usize) {
    let inner_w = area.width.saturating_sub(2).max(12) as usize;
    let vh = area.height as usize;

    if timeline.is_empty() {
        let mut lines = vec![
            Line::default(),
            Line::from(Span::styled(
                format!("与 {} 开始对话", session.agent_name),
                Style::default()
                    .fg(state.theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                format!(
                    "目录: {}{}",
                    session.cwd.display(),
                    if session.collaboration_enabled {
                        " · 已启用 Loopback MCP 协作"
                    } else {
                        ""
                    }
                ),
                Style::default().fg(state.theme.text_muted),
            )),
        ];
        if let Some(err) = &session.error_message {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                format!("错误: {err}"),
                Style::default().fg(state.theme.status_error),
            )));
        }
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            "推荐快捷提问 (点击即可发送):",
            Style::default().fg(state.theme.text_secondary),
        )));

        let body_r = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), area.height);
        frame.render_widget(Paragraph::new(lines), body_r);

        let suggestions = if session.collaboration_enabled {
            [
                "调用 list_agents 查看当前项目可用的协作子 Agent 列表",
                "分析当前代码库的核心架构，并委派子代理并行审查潜在问题",
                "帮我梳理当前项目的模块职责与主要数据流",
            ]
        } else {
            [
                "帮我梳理当前项目的目录结构与核心模块设计",
                "检查当前工作区最近的代码改动并分析潜在边界问题",
                "运行项目测试套件并汇总测试覆盖情况",
            ]
        };

        for (i, prompt) in suggestions.iter().enumerate() {
            let py = body_r.y + 6 + i as u16;
            if py >= area.bottom() {
                break;
            }
            let pr = Rect::new(body_r.x, py, body_r.width, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(&format!("▸ “{prompt}”"), pr.width as usize),
                    Style::default()
                        .fg(state.theme.accent)
                        .bg(state.theme.bg_surface),
                ))),
                pr,
            );
            hits.push_hit(
                pr,
                HitTarget::PaneQuickPrompt {
                    pane,
                    text: (*prompt).to_string(),
                },
            );
        }

        return (vh, 0);
    }

    let mut all_lines: Vec<Line<'static>> = Vec::new();
    let mut line_hits: Vec<Option<HitTarget>> = Vec::new();

    for (idx, item) in timeline.iter().enumerate() {
        let is_focused_item = focused && pane_state.focused_item_idx == Some(idx);
        let focus_marker = if is_focused_item { "▌" } else { "" };

        match item {
            TimelineItem::User { text, .. } => {
                let ustyle = Style::default()
                    .fg(state.theme.accent)
                    .add_modifier(Modifier::BOLD);
                let body_style = Style::default()
                    .fg(state.theme.text_primary)
                    .bg(state.theme.bg_user_bubble);
                all_lines.push(Line::from(Span::styled(
                    format!("{focus_marker}你 ›"),
                    ustyle,
                )));
                line_hits.push(None);
                for wrapped in wrap_plain_text(text, inner_w.saturating_sub(2)) {
                    all_lines.push(Line::from(Span::styled(format!("  {wrapped}"), body_style)));
                    line_hits.push(None);
                }
                all_lines.push(Line::default());
                line_hits.push(None);
            }
            TimelineItem::Assistant { text, .. } => {
                all_lines.push(Line::from(Span::styled(
                    format!("{focus_marker}{} ›", session.agent_name),
                    Style::default()
                        .fg(state.theme.accent_secondary)
                        .add_modifier(Modifier::BOLD),
                )));
                line_hits.push(None);
                let rendered = render_markdown(text, inner_w, &state.theme);
                let count = rendered.len();
                all_lines.extend(rendered);
                line_hits.extend(std::iter::repeat_n(None, count));
                all_lines.push(Line::default());
                line_hits.push(None);
            }
            TimelineItem::Thought {
                text,
                timestamp,
                updated_at,
                ended_at,
                collapsed,
                ..
            } => {
                let is_streaming = ended_at.is_none();
                let dur_ms = if is_streaming {
                    crate::protocol::now_millis().saturating_sub(*timestamp)
                } else {
                    ended_at
                        .or(*updated_at)
                        .unwrap_or(*timestamp)
                        .saturating_sub(*timestamp)
                };
                let dur_lbl = if dur_ms >= 300 {
                    format!(" · {:.1}s", dur_ms as f64 / 1000.0)
                } else {
                    String::new()
                };
                let arrow = if *collapsed { "▶" } else { "▼" };
                let label = if is_streaming { "思考中…" } else { "思考过程" };
                let preview = if *collapsed {
                    let first = text
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .unwrap_or("");
                    format!(" · {}", truncate_to_width(first, inner_w.saturating_sub(28)))
                } else {
                    String::new()
                };
                all_lines.push(Line::from(vec![
                    Span::styled(
                        format!("{focus_marker}{arrow} 🧠 {label}{dur_lbl}"),
                        Style::default()
                            .fg(state.theme.status_elicit)
                            .bg(state.theme.bg_thought)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        preview,
                        Style::default()
                            .fg(state.theme.text_muted)
                            .bg(state.theme.bg_thought),
                    ),
                ]));
                line_hits.push(Some(HitTarget::PaneToggleCard { pane, item_idx: idx }));

                if !*collapsed {
                    let md_lines = render_markdown(text, inner_w.saturating_sub(3), &state.theme);
                    for l in md_lines {
                        let mut spans = vec![Span::styled(
                            "  │ ",
                            Style::default().fg(state.theme.status_elicit),
                        )];
                        spans.extend(l.spans);
                        all_lines.push(Line::from(spans));
                        line_hits.push(None);
                    }
                }
                all_lines.push(Line::default());
                line_hits.push(None);
            }
            TimelineItem::Tool {
                tool,
                collapsed,
                diff_split,
                ..
            } => {
                let arrow = if *collapsed { "▶" } else { "▼" };
                let status_str = tool.status.as_deref().unwrap_or("pending");
                let st_color = match status_str {
                    "completed" => state.theme.status_idle,
                    "failed" => state.theme.status_error,
                    "in_progress" => state.theme.status_running,
                    _ => state.theme.text_muted,
                };
                let kind_str = tool.kind.as_deref().unwrap_or("tool");
                let has_diff = tool
                    .content
                    .iter()
                    .any(|c| c.get("type").and_then(|v| v.as_str()) == Some("diff"));

                let title_w = inner_w.saturating_sub(28);
                all_lines.push(Line::from(vec![
                    Span::styled(
                        format!("{focus_marker}{arrow} [{kind_str}] "),
                        Style::default()
                            .fg(state.theme.accent)
                            .bg(state.theme.bg_surface),
                    ),
                    Span::styled(
                        truncate_to_width(&tool.title, title_w),
                        Style::default()
                            .fg(state.theme.text_primary)
                            .bg(state.theme.bg_surface)
                            .add_modifier(Modifier::BOLD),
                    ),
                    if has_diff {
                        Span::styled(
                            " [DIFF]",
                            Style::default()
                                .fg(state.theme.status_warn)
                                .bg(state.theme.bg_surface),
                        )
                    } else {
                        Span::raw("")
                    },
                    Span::styled(
                        format!(" ({status_str})"),
                        Style::default().fg(st_color).bg(state.theme.bg_surface),
                    ),
                ]));
                line_hits.push(Some(HitTarget::PaneToggleCard { pane, item_idx: idx }));

                if !*collapsed || has_diff {
                    for loc in &tool.locations {
                        let line_sfx = loc.line.map(|n| format!(":{n}")).unwrap_or_default();
                        all_lines.push(Line::from(Span::styled(
                            format!("  📍 {}{}", loc.path, line_sfx),
                            Style::default().fg(state.theme.text_muted),
                        )));
                        line_hits.push(None);
                    }

                    for c in &tool.content {
                        let ctype = c.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if ctype == "diff" {
                            let dpath = c.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            let old_txt = c.get("oldText").and_then(|v| v.as_str()).unwrap_or("");
                            let new_txt = c.get("newText").and_then(|v| v.as_str()).unwrap_or("");
                            let mode_lbl = if *diff_split {
                                "[切换合并]"
                            } else {
                                "[切换对比]"
                            };
                            all_lines.push(Line::from(vec![
                                Span::styled(
                                    format!("  Diff: {dpath} "),
                                    Style::default()
                                        .fg(state.theme.text_primary)
                                        .add_modifier(Modifier::BOLD),
                                ),
                                Span::styled(
                                    mode_lbl,
                                    Style::default()
                                        .fg(state.theme.accent)
                                        .bg(state.theme.bg_surface),
                                ),
                            ]));
                            line_hits.push(Some(HitTarget::PaneToggleDiffMode { pane, item_idx: idx }));

                            let old_lines: Vec<&str> =
                                if old_txt.is_empty() { vec![] } else { old_txt.lines().collect() };
                            let new_lines: Vec<&str> = new_txt.lines().collect();

                            if *diff_split && inner_w >= 40 {
                                let col_w = (inner_w.saturating_sub(6)) / 2;
                                let max_l = old_lines.len().max(new_lines.len()).min(40);
                                for i in 0..max_l {
                                    let l_txt = old_lines.get(i).copied().unwrap_or("");
                                    let r_txt = new_lines.get(i).copied().unwrap_or("");
                                    let l_clip = truncate_to_width(l_txt, col_w);
                                    let r_clip = truncate_to_width(r_txt, col_w);
                                    let l_pad = " ".repeat(col_w.saturating_sub(UnicodeWidthStr::width(l_clip.as_str())));
                                    all_lines.push(Line::from(vec![
                                        Span::styled("  ", Style::default()),
                                        Span::styled(
                                            format!("-{l_clip}{l_pad}"),
                                            if i < old_lines.len() {
                                                Style::default().fg(state.theme.diff_del_fg).bg(state.theme.diff_del_bg)
                                            } else {
                                                Style::default().fg(state.theme.text_muted)
                                            },
                                        ),
                                        Span::styled(" │ ", Style::default().fg(state.theme.border_subtle)),
                                        Span::styled(
                                            format!("+{r_clip}"),
                                            if i < new_lines.len() {
                                                Style::default().fg(state.theme.diff_add_fg).bg(state.theme.diff_add_bg)
                                            } else {
                                                Style::default().fg(state.theme.text_muted)
                                            },
                                        ),
                                    ]));
                                    line_hits.push(None);
                                }
                            } else {
                                for (i, line) in old_lines.iter().take(25).enumerate() {
                                    for wl in wrap_plain_text(line, inner_w.saturating_sub(9)) {
                                        all_lines.push(Line::from(Span::styled(
                                            format!("  {:>3} - {wl}", i + 1),
                                            Style::default()
                                                .fg(state.theme.diff_del_fg)
                                                .bg(state.theme.diff_del_bg),
                                        )));
                                        line_hits.push(None);
                                    }
                                }
                                for (i, line) in new_lines.iter().take(25).enumerate() {
                                    for wl in wrap_plain_text(line, inner_w.saturating_sub(9)) {
                                        all_lines.push(Line::from(Span::styled(
                                            format!("  {:>3} + {wl}", i + 1),
                                            Style::default()
                                                .fg(state.theme.diff_add_fg)
                                                .bg(state.theme.diff_add_bg),
                                        )));
                                        line_hits.push(None);
                                    }
                                }
                            }
                        } else if !*collapsed
                            && ctype == "content"
                            && let Some(txt) = c.get("content").and_then(|b| b.get("text")).and_then(|v| v.as_str())
                        {
                            for wl in wrap_plain_text(txt, inner_w.saturating_sub(4)).into_iter().take(30) {
                                all_lines.push(Line::from(Span::styled(
                                    format!("    {wl}"),
                                    Style::default().fg(state.theme.text_secondary),
                                )));
                                line_hits.push(None);
                            }
                        }
                    }

                    if !*collapsed {
                        if let Some(ri) = &tool.raw_input
                            && !ri.is_null()
                        {
                            let pretty = serde_json::to_string_pretty(ri).unwrap_or_default();
                            all_lines.push(Line::from(Span::styled(
                                "  Input:",
                                Style::default().fg(state.theme.text_muted),
                            )));
                            line_hits.push(None);
                            for wl in wrap_plain_text(&pretty, inner_w.saturating_sub(4)).into_iter().take(20) {
                                all_lines.push(Line::from(Span::styled(
                                    format!("    {wl}"),
                                    Style::default().fg(state.theme.text_muted),
                                )));
                                line_hits.push(None);
                            }
                        }
                        if let Some(ro) = &tool.raw_output
                            && !ro.is_null()
                        {
                            let pretty = serde_json::to_string_pretty(ro).unwrap_or_default();
                            all_lines.push(Line::from(Span::styled(
                                "  Output:",
                                Style::default().fg(state.theme.text_muted),
                            )));
                            line_hits.push(None);
                            for wl in wrap_plain_text(&pretty, inner_w.saturating_sub(4)).into_iter().take(20) {
                                all_lines.push(Line::from(Span::styled(
                                    format!("    {wl}"),
                                    Style::default().fg(state.theme.text_secondary),
                                )));
                                line_hits.push(None);
                            }
                        }
                    }
                }
                all_lines.push(Line::default());
                line_hits.push(None);
            }
            TimelineItem::Plan { entries, markdown, .. } => {
                let done = entries.iter().filter(|e| e.status == "completed").count();
                let pct = if entries.is_empty() {
                    0
                } else {
                    (done * 100) / entries.len()
                };
                all_lines.push(Line::from(Span::styled(
                    format!("{focus_marker}✦ Agent 执行计划 ({done}/{} · {pct}%)", entries.len()),
                    Style::default()
                        .fg(state.theme.accent)
                        .add_modifier(Modifier::BOLD),
                )));
                line_hits.push(None);
                for entry in entries {
                    let (icon, col) = match entry.status.as_str() {
                        "completed" => ("✓", state.theme.status_idle),
                        "in_progress" => ("◐", state.theme.status_running),
                        _ => ("○", state.theme.text_muted),
                    };
                    for (li, wl) in wrap_plain_text(&entry.content, inner_w.saturating_sub(6))
                        .into_iter()
                        .enumerate()
                    {
                        all_lines.push(Line::from(vec![
                            Span::styled(
                                if li == 0 { format!("  {icon} ") } else { "    ".to_string() },
                                Style::default().fg(col),
                            ),
                            Span::styled(wl, Style::default().fg(state.theme.text_primary)),
                        ]));
                        line_hits.push(None);
                    }
                }
                if let Some(md) = markdown {
                    let rendered = render_markdown(md, inner_w.saturating_sub(2), &state.theme);
                    let cnt = rendered.len();
                    all_lines.extend(rendered);
                    line_hits.extend(std::iter::repeat_n(None, cnt));
                }
                all_lines.push(Line::default());
                line_hits.push(None);
            }
            TimelineItem::SubAgent {
                child_tab_id,
                agent_name,
                sub_agent_mode,
                summary,
                ..
            } => {
                let child = state.sessions.get(child_tab_id);
                let cname = summary
                    .as_ref()
                    .map(|s| s.agent_name.as_str())
                    .or_else(|| child.map(|c| c.agent_name.as_str()))
                    .unwrap_or(agent_name);
                let mode_tag = summary
                    .as_ref()
                    .map(|s| s.sub_agent_mode.as_str())
                    .filter(|m| !m.is_empty())
                    .or(sub_agent_mode.as_deref())
                    .map(|m| format!(" [{m}]"))
                    .unwrap_or_default();
                let acp_mode_tag = summary
                    .as_ref()
                    .and_then(|s| s.applied_session_mode.as_deref())
                    .or_else(|| child.and_then(|c| c.applied_session_mode.as_deref()))
                    .map(|m| format!(" [ACP:{m}]"))
                    .unwrap_or_default();
                let acp_model_tag = summary
                    .as_ref()
                    .and_then(|s| s.applied_model.as_deref())
                    .or_else(|| child.and_then(|c| c.applied_model.as_deref()))
                    .map(|m| format!(" [模型:{m}]"))
                    .unwrap_or_default();
                let process_alive = summary
                    .as_ref()
                    .map(|s| s.process_alive)
                    .unwrap_or(child.is_some());
                let title_suffix = summary
                    .as_ref()
                    .map(|s| s.title.as_str())
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| format!(" · {}", truncate_to_width(t, 36)))
                    .unwrap_or_default();
                let mut hdr_spans = vec![
                    Span::styled(
                        format!("{focus_marker}↳ 协作子代理 · {cname}{mode_tag}{acp_mode_tag}{acp_model_tag}{title_suffix} "),
                        Style::default()
                            .fg(state.theme.accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        "[分屏查看]",
                        Style::default()
                            .fg(state.theme.bg_app)
                            .bg(state.theme.accent),
                    ),
                ];
                if !process_alive {
                    hdr_spans.push(Span::styled(
                        " (进程已释放·保留摘要)",
                        Style::default().fg(state.theme.text_muted),
                    ));
                }
                all_lines.push(Line::from(hdr_spans));
                line_hits.push(Some(HitTarget::PaneOpenChildSplit(child_tab_id.clone())));
                if let Some(sum) = summary {
                    let act = sum
                        .latest_activity
                        .as_deref()
                        .filter(|s| !s.trim().is_empty());
                    if let Some(act) = act {
                        all_lines.push(Line::from(Span::styled(
                            format!("    活动: {}", truncate_to_width(&sanitize_terminal_text(act), inner_w.saturating_sub(12))),
                            Style::default().fg(state.theme.text_secondary),
                        )));
                        line_hits.push(Some(HitTarget::PaneJumpChild(child_tab_id.clone())));
                    }
                    let resp = sum.final_response.trim();
                    if !resp.is_empty() {
                        let first = resp.lines().next().unwrap_or(resp);
                        all_lines.push(Line::from(Span::styled(
                            format!("    摘要: {}", truncate_to_width(&sanitize_terminal_text(first), inner_w.saturating_sub(12))),
                            Style::default().fg(state.theme.text_primary),
                        )));
                        line_hits.push(Some(HitTarget::PaneJumpChild(child_tab_id.clone())));
                    }
                    if process_alive {
                        let is_busy = matches!(
                            sum.status,
                            TabStatus::Running | TabStatus::Starting | TabStatus::WaitingPermission | TabStatus::WaitingElicitation
                        );
                        let mut act_spans = vec![Span::raw("    ")];
                        if is_busy {
                            act_spans.push(Span::styled(
                                "[■ 停止]",
                                Style::default().fg(state.theme.status_warn).bg(state.theme.bg_surface),
                            ));
                            act_spans.push(Span::raw(" "));
                        }
                        act_spans.push(Span::styled(
                            "[× 关闭]",
                            Style::default().fg(state.theme.status_error).bg(state.theme.bg_surface),
                        ));
                        all_lines.push(Line::from(act_spans));
                        line_hits.push(Some(if is_busy {
                            HitTarget::PaneStopChild(child_tab_id.clone())
                        } else {
                            HitTarget::PaneCloseChild(child_tab_id.clone())
                        }));
                    }
                }

                if let Some(child_tl) = state.timelines.get(child_tab_id)
                    && let Some(TimelineItem::Assistant { text, .. }) = child_tl
                        .iter()
                        .rev()
                        .find(|it| matches!(it, TimelineItem::Assistant { .. }))
                {
                    let summary = truncate_to_width(text, inner_w.saturating_sub(6));
                    all_lines.push(Line::from(Span::styled(
                        format!("  └ 最新预览: {summary}"),
                        Style::default().fg(state.theme.text_secondary),
                    )));
                    line_hits.push(Some(HitTarget::PaneJumpChild(child_tab_id.clone())));
                }
                all_lines.push(Line::default());
                line_hits.push(None);
            }
        }
    }

    let max_scroll = all_lines.len().saturating_sub(vh);
    let scroll = if pane_state.stick_to_bottom {
        max_scroll
    } else {
        pane_state.scroll_offset.min(max_scroll)
    };

    for (row_off, maybe_target) in line_hits.iter().skip(scroll).take(vh).enumerate() {
        if let Some(t) = maybe_target {
            hits.push_hit(
                Rect::new(
                    area.x + 1,
                    area.y + row_off as u16,
                    area.width.saturating_sub(2),
                    1,
                ),
                t.clone(),
            );
        }
    }

    let visible: Vec<Line<'static>> = all_lines.into_iter().skip(scroll).take(vh).collect();
    frame.render_widget(
        Paragraph::new(visible),
        Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), area.height),
    );

    if max_scroll > 0 {
        let mut sb_state = ScrollbarState::new(max_scroll + 1).position(scroll);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight),
            area,
            &mut sb_state,
        );
    }

    if !pane_state.stick_to_bottom && scroll < max_scroll && area.width >= 16 {
        let btn = Rect::new(
            area.right().saturating_sub(14),
            area.bottom().saturating_sub(1),
            12,
            1,
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " ↓ 回到底部 ",
                Style::default()
                    .fg(state.theme.bg_app)
                    .bg(state.theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))),
            btn,
        );
        hits.push_hit(btn, HitTarget::PaneScrollBottom(pane));
    }

    (vh, max_scroll)
}

#[allow(clippy::too_many_arguments)]
fn render_inline_permission(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    pane: PaneTarget,
    pane_state: &crate::tui::state::PaneViewState,
    perm: &crate::tui::state::PermissionRequestPayload,
    queue_total: usize,
    hits: &mut HitMap,
) {
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(
                " ⚠ 需要人工审批{} ",
                if queue_total > 1 {
                    format!(" (1/{queue_total})")
                } else {
                    String::new()
                }
            ),
            Style::default()
                .fg(state.theme.status_warn)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_warn))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 10 {
        return;
    }

    let mut line1_spans = vec![Span::styled(
        truncate_to_width(&perm.title(), inner.width.saturating_sub(24) as usize),
        Style::default()
            .fg(state.theme.text_primary)
            .add_modifier(Modifier::BOLD),
    )];
    if perm.is_read_only_subagent {
        line1_spans.push(Span::styled(
            " [只读子代理!]",
            Style::default()
                .fg(state.theme.status_error)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if let Some(kind) = perm.kind() {
        line1_spans.push(Span::styled(
            format!(" [{kind}]"),
            Style::default().fg(state.theme.text_muted),
        ));
    }
    frame.render_widget(
        Paragraph::new(Line::from(line1_spans)),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );

    // Optional details block
    let mut btn_y = inner.y + 1;
    if pane_state.perm_show_details
        && let Some(ri) = perm.raw_input()
        && inner.height >= 4
    {
        let raw_s = serde_json::to_string_pretty(ri).unwrap_or_default();
        let detail_lines: Vec<Line<'static>> = wrap_plain_text(&raw_s, inner.width as usize)
            .into_iter()
            .take((inner.height - 2) as usize)
            .map(|l| Line::from(Span::styled(l, Style::default().fg(state.theme.text_muted))))
            .collect();
        let dh = detail_lines.len() as u16;
        frame.render_widget(
            Paragraph::new(detail_lines),
            Rect::new(inner.x, btn_y, inner.width, dh),
        );
        btn_y += dh;
    }

    if btn_y >= inner.bottom() {
        return;
    }

    // Buttons row
    let mut bx = inner.x;
    for (idx, opt) in perm.options.iter().enumerate() {
        let lbl = format!(" {} ", opt.name);
        let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
        if bx + w > inner.right() {
            break;
        }
        let selected = pane_state.perm_selected_btn == idx;
        let bg = if opt.kind.starts_with("allow") {
            state.theme.status_idle
        } else if opt.kind.starts_with("reject") {
            state.theme.status_error
        } else {
            state.theme.bg_surface
        };
        let style = if selected {
            Style::default()
                .fg(state.theme.bg_app)
                .bg(state.theme.accent)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default()
                .fg(if opt.kind.starts_with("allow") || opt.kind.starts_with("reject") {
                    state.theme.bg_app
                } else {
                    state.theme.text_primary
                })
                .bg(bg)
        };
        let r = Rect::new(bx, btn_y, w, 1);
        frame.render_widget(Paragraph::new(Line::from(Span::styled(lbl, style))), r);
        hits.push_hit(
            r,
            HitTarget::PanePermSelect {
                request_id: perm.request_id.clone(),
                option_id: opt.option_id.clone(),
            },
        );
        bx += w + 1;
    }

    let cancel_lbl = " 取消 ";
    let cw = UnicodeWidthStr::width(cancel_lbl) as u16;
    if bx + cw <= inner.right() {
        let r = Rect::new(bx, btn_y, cw, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                cancel_lbl,
                Style::default()
                    .fg(state.theme.text_secondary)
                    .bg(state.theme.bg_surface),
            ))),
            r,
        );
        hits.push_hit(
            r,
            HitTarget::PanePermCancel {
                request_id: perm.request_id.clone(),
            },
        );
        bx += cw + 1;
    }

    if perm.raw_input().is_some() {
        let det_lbl = if pane_state.perm_show_details {
            " 收起详情 "
        } else {
            " 参数详情 "
        };
        let dw = UnicodeWidthStr::width(det_lbl) as u16;
        if bx + dw <= inner.right() {
            let r = Rect::new(bx, btn_y, dw, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    det_lbl,
                    Style::default().fg(state.theme.text_muted),
                ))),
                r,
            );
            hits.push_hit(r, HitTarget::PanePermToggleDetails(pane));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_inline_elicitation(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    tab_id: &str,
    pane: PaneTarget,
    pane_state: &crate::tui::state::PaneViewState,
    elicit: &crate::tui::state::ElicitationRequestPayload,
    queue_total: usize,
    active_input: bool,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(
                " ◆ ACP 交互请求 ({}){} ",
                elicit.mode,
                if queue_total > 1 {
                    format!(" 1/{queue_total}")
                } else {
                    String::new()
                }
            ),
            Style::default()
                .fg(state.theme.status_elicit)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.status_elicit))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 12 {
        return None;
    }

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_to_width(&sanitize_terminal_text(&elicit.message), inner.width as usize),
            Style::default().fg(state.theme.text_primary),
        ))),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );

    if elicit.mode == "url" {
        if let Some(url) = &elicit.url
            && inner.height >= 2
        {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(url, inner.width as usize),
                    Style::default().fg(state.theme.accent_secondary),
                ))),
                Rect::new(inner.x, inner.y + 1, inner.width, 1),
            );
            let btn_y = inner.y + 2.min(inner.height - 1);
            let mut bx = inner.x;
            for (lbl, target) in [
                (" 🌐 打开链接并确认 ", HitTarget::PaneElicitOpenUrl { url: url.clone() }),
                (" 复制链接 ", HitTarget::PaneElicitCopyUrl { url: url.clone() }),
                (" 拒绝 ", HitTarget::PaneElicitDecline { request_id: elicit.request_id.clone() }),
                (" 取消 ", HitTarget::PaneElicitCancel { request_id: elicit.request_id.clone() }),
            ] {
                let w = UnicodeWidthStr::width(lbl) as u16;
                if bx + w > inner.right() {
                    break;
                }
                let r = Rect::new(bx, btn_y, w, 1);
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        lbl,
                        Style::default()
                            .fg(state.theme.text_primary)
                            .bg(state.theme.bg_surface),
                    ))),
                    r,
                );
                hits.push_hit(r, target);
                bx += w + 1;
            }
        }
        return None;
    }

    let Some(form) = &pane_state.elicit_form else {
        return None;
    };

    let mut cursor: Option<(u16, u16)> = None;
    let mut y = inner.y + 1;
    let footer_y = inner.bottom().saturating_sub(1);

    for (idx, field) in form.fields.iter().enumerate() {
        if y >= footer_y {
            break;
        }
        let is_f = idx == form.focused_field;
        let bg = if is_f {
            state.theme.bg_surface
        } else {
            state.theme.bg_panel
        };
        let req_star = if field.required { "*" } else { "" };
        let prefix = format!("{}{}: ", field.label, req_star);
        let pw = UnicodeWidthStr::width(prefix.as_str()) as u16;

        match &field.value {
            ElicitationFieldValue::Bool(b) => {
                let r = Rect::new(inner.x, y, inner.width, 1);
                let mark = if *b { "[✓]" } else { "[ ]" };
                frame.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(prefix, Style::default().fg(state.theme.text_secondary).bg(bg)),
                        Span::styled(
                            mark,
                            Style::default()
                                .fg(state.theme.accent)
                                .bg(bg)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ])),
                    r,
                );
                hits.push_hit(r, HitTarget::PaneElicitField { pane, field_idx: idx });
                y += 1;
            }
            ElicitationFieldValue::Text(buf) => {
                let val_w = inner.width.saturating_sub(pw + 1).max(6) as usize;
                let (vis, cur_c) = buf.single_line_view(val_w);
                let r = Rect::new(inner.x, y, inner.width, 1);
                frame.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(prefix, Style::default().fg(state.theme.text_secondary).bg(bg)),
                        Span::styled(vis, Style::default().fg(state.theme.text_primary).bg(bg)),
                    ]))
                    .style(Style::default().bg(bg)),
                    r,
                );
                hits.push_hit(r, HitTarget::PaneElicitField { pane, field_idx: idx });
                if active_input && is_f {
                    cursor = Some((inner.x + pw + cur_c as u16, y));
                }
                y += 1;
            }
            ElicitationFieldValue::SingleSelect(cur) => {
                let mut bx = inner.x;
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        prefix.clone(),
                        Style::default().fg(state.theme.text_secondary),
                    ))),
                    Rect::new(bx, y, pw.min(inner.width), 1),
                );
                bx += pw;
                for (opt_val, opt_title) in &field.options {
                    let active = cur == opt_val;
                    let lbl = format!(" {opt_title} ");
                    let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
                    if bx + w > inner.right() {
                        break;
                    }
                    let r = Rect::new(bx, y, w, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            lbl,
                            if active {
                                Style::default().fg(state.theme.bg_app).bg(state.theme.accent)
                            } else {
                                Style::default().fg(state.theme.text_secondary).bg(state.theme.bg_surface)
                            },
                        ))),
                        r,
                    );
                    hits.push_hit(
                        r,
                        HitTarget::PaneElicitOption {
                            pane,
                            field_idx: idx,
                            opt_val: opt_val.clone(),
                        },
                    );
                    bx += w + 1;
                }
                y += 1;
            }
            ElicitationFieldValue::MultiSelect(sel) => {
                let mut bx = inner.x;
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        prefix.clone(),
                        Style::default().fg(state.theme.text_secondary),
                    ))),
                    Rect::new(bx, y, pw.min(inner.width), 1),
                );
                bx += pw;
                for (opt_val, opt_title) in &field.options {
                    let active = sel.contains(opt_val);
                    let lbl = format!(" {} {opt_title} ", if active { "☑" } else { "☐" });
                    let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
                    if bx + w > inner.right() {
                        break;
                    }
                    let r = Rect::new(bx, y, w, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            lbl,
                            if active {
                                Style::default().fg(state.theme.accent).bg(state.theme.bg_active)
                            } else {
                                Style::default().fg(state.theme.text_secondary).bg(state.theme.bg_surface)
                            },
                        ))),
                        r,
                    );
                    hits.push_hit(
                        r,
                        HitTarget::PaneElicitOption {
                            pane,
                            field_idx: idx,
                            opt_val: opt_val.clone(),
                        },
                    );
                    bx += w + 1;
                }
                y += 1;
            }
        }

        if let Some(err) = &field.error
            && y < footer_y
        {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    format!("  ⚠ {err}"),
                    Style::default().fg(state.theme.status_error),
                ))),
                Rect::new(inner.x, y, inner.width, 1),
            );
            y += 1;
        }
    }

    // Action footer row
    let mut bx = inner.x;
    for (lbl, bg, target) in [
        (
            " ✓ 确认提交 ",
            state.theme.accent,
            HitTarget::PaneElicitAccept {
                pane,
                tab_id: tab_id.to_string(),
            },
        ),
        (
            " 拒绝 ",
            state.theme.status_error,
            HitTarget::PaneElicitDecline {
                request_id: elicit.request_id.clone(),
            },
        ),
        (
            " 取消 ",
            state.theme.bg_surface,
            HitTarget::PaneElicitCancel {
                request_id: elicit.request_id.clone(),
            },
        ),
    ] {
        let w = UnicodeWidthStr::width(lbl) as u16;
        if bx + w > inner.right() {
            break;
        }
        let r = Rect::new(bx, footer_y, w, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                lbl,
                Style::default()
                    .fg(if bg == state.theme.bg_surface {
                        state.theme.text_secondary
                    } else {
                        state.theme.bg_app
                    })
                    .bg(bg),
            ))),
            r,
        );
        hits.push_hit(r, target);
        bx += w + 1;
    }

    cursor
}
