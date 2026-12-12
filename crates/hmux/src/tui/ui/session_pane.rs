use crate::git_ops::{TextDiffLineKind, compute_text_diff};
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
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Padding, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
};
use unicode_width::UnicodeWidthStr;

const GUTTER: u16 = 1;
const COMPOSER_PROMPT_W: u16 = 2;
const COMPOSER_SEND_W: u16 = 6;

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

fn spans_width(spans: &[Span<'static>]) -> u16 {
    spans
        .iter()
        .map(|s| UnicodeWidthStr::width(s.content.as_ref()) as u16)
        .sum()
}

fn diff_line_stats(old: Option<&str>, new: &str) -> (usize, usize) {
    let diff = compute_text_diff(old, new, 3);
    (diff.additions, diff.deletions)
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
    let th = &state.theme;
    frame.render_widget(Block::default().style(Style::default().bg(th.bg_app)), area);
    hits.push_hit(area, HitTarget::PaneFocus(pane));

    let body = Rect::new(
        area.x + GUTTER,
        area.y,
        area.width.saturating_sub(GUTTER * 2),
        area.height,
    );
    if body.width < 12 || body.height < 6 {
        return;
    }
    let bw = body.width as usize;

    let key = Style::default().fg(th.accent).add_modifier(Modifier::BOLD);
    let mut lines: Vec<Line<'static>> = vec![
        Line::default(),
        Line::from(Span::styled(
            if pane == PaneTarget::Secondary {
                "选择或新建副屏会话"
            } else {
                "Hmux 本地多 Agent 终端工作台"
            },
            Style::default()
                .fg(if focused { th.accent } else { th.text_primary })
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            truncate_to_width(
                &format!("当前工作目录  {}", state.default_cwd_string()),
                bw,
            ),
            Style::default().fg(th.text_muted),
        )),
        Line::default(),
        Line::from(vec![
            Span::styled("n", key),
            Span::styled(" 新建会话    ", Style::default().fg(th.text_secondary)),
            Span::styled("H", key),
            Span::styled(" 恢复历史    ", Style::default().fg(th.text_secondary)),
            Span::styled("^P", key),
            Span::styled(" 命令面板", Style::default().fg(th.text_secondary)),
        ]),
        Line::default(),
        Line::from(Span::styled(
            truncate_to_width(
                "退出 TUI 后 hmux-server 仍在后台运行 · hmux ls 查看会话 · hmux kill-server 关闭服务",
                bw,
            ),
            Style::default().fg(th.text_muted),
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
            "已有会话",
            Style::default()
                .fg(th.text_secondary)
                .add_modifier(Modifier::BOLD),
        )));
    }

    let list_y = body.y + lines.len() as u16;
    frame.render_widget(Paragraph::new(lines), body);

    for (idx, s) in candidates.iter().take(6).enumerate() {
        let y = list_y + idx as u16;
        if y >= body.bottom() {
            break;
        }
        let r = Rect::new(body.x, y, body.width.min(54), 1);
        let label = format!(
            "▸ {}  {}  {}",
            s.agent_name,
            s.cwd.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            if s.depth > 0 { "子代理" } else { "主会话" }
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&label, r.width as usize),
                Style::default().fg(th.text_primary),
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
    let th = &state.theme;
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

    frame.render_widget(Block::default().style(Style::default().bg(th.bg_app)), area);
    hits.push_hit(area, HitTarget::PaneFocus(pane));

    if area.width < 12 || area.height < 8 {
        return PaneRenderInfo::default();
    }

    let content = Rect::new(
        area.x + GUTTER,
        area.y,
        area.width.saturating_sub(GUTTER * 2),
        area.height,
    );

    let pane_state = state.pane_state(pane);
    let pending_perm = state.pending_permissions.get(tid).and_then(|q| q.first());
    let perm_count = state.pending_permissions.get(tid).map(Vec::len).unwrap_or(0);
    let pending_elicit = state.pending_elicitations.get(tid).and_then(|q| q.first());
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

    let composer_inner_w = content
        .width
        .saturating_sub(2 + COMPOSER_PROMPT_W + COMPOSER_SEND_W + 1)
        .max(4) as usize;
    let (wrapped_composer, (cur_row, cur_col)) = pane_state.composer.visual_lines(composer_inner_w);
    let composer_lines_h = wrapped_composer.len().clamp(1, 6) as u16;
    let composer_box_h = composer_lines_h + 2;
    let error_line_h = if pane_state.send_error.is_some() { 1 } else { 0 };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),                              // header + hairline
            Constraint::Min(3),                                 // chat stream
            Constraint::Length(perm_h),                         // permission bar
            Constraint::Length(elicit_h),                       // elicitation bar
            Constraint::Length(composer_box_h + error_line_h),  // composer
        ])
        .split(area);

    // ---- 1. Header ----
    render_pane_header(
        frame,
        Rect::new(content.x, chunks[0].y, content.width, chunks[0].height),
        state,
        session,
        pane,
        focused,
        hits,
    );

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
            Rect::new(content.x, chunks[2].y, content.width, chunks[2].height),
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
            Rect::new(content.x, chunks[3].y, content.width, chunks[3].height),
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
            .border_style(Style::default().fg(th.status_elicit))
            .style(Style::default().bg(th.bg_panel));
        let u_inner = block.inner(chunks[3]);
        frame.render_widget(block, chunks[3]);
        if u_inner.height >= 1 {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(
                        &format!("◆ 等待外部链接回调  {}", first_url.url),
                        u_inner.width as usize,
                    ),
                    Style::default().fg(th.status_elicit),
                ))),
                u_inner,
            );
        }
    }

    // ---- 5. Composer + Slash Popup ----
    let composer_slot = chunks[4];
    let composer_rect = Rect::new(
        content.x,
        composer_slot.y + error_line_h,
        content.width,
        composer_box_h,
    );
    if let Some(err) = &pane_state.send_error {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!("✕ {err}"), content.width as usize),
                Style::default().fg(th.status_error),
            ))),
            Rect::new(content.x, composer_slot.y, content.width, 1),
        );
    }

    let can_send = matches!(session.status, TabStatus::Idle | TabStatus::Starting);
    let input_active = focused
        && state.mode == InteractionMode::Input
        && matches!(state.modal, crate::tui::state::ActiveModal::None);
    let comp_border_color = if input_active {
        th.border_focus
    } else {
        th.border_subtle
    };
    let comp_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(comp_border_color))
        .style(Style::default().bg(th.bg_panel));
    let comp_inner = comp_block.inner(composer_rect);
    frame.render_widget(comp_block, composer_rect);
    hits.push_hit(composer_rect, HitTarget::PaneComposer(pane));

    let mut composer_cursor: Option<(u16, u16)> = None;
    if comp_inner.width >= 6 && comp_inner.height >= 1 {
        let text_w = comp_inner
            .width
            .saturating_sub(COMPOSER_PROMPT_W + COMPOSER_SEND_W + 1);
        let text_rect = Rect::new(
            comp_inner.x + COMPOSER_PROMPT_W,
            comp_inner.y,
            text_w,
            comp_inner.height,
        );
        let send_rect = Rect::new(
            comp_inner.right().saturating_sub(COMPOSER_SEND_W),
            comp_inner.y,
            COMPOSER_SEND_W,
            1,
        );

        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "› ",
                Style::default().fg(if input_active { th.accent } else { th.text_muted }),
            ))),
            Rect::new(comp_inner.x, comp_inner.y, COMPOSER_PROMPT_W, 1),
        );

        if pane_state.composer.is_empty() {
            let hint = if can_send {
                format!("给 {} 发送指令，/ 查看命令", session.agent_name)
            } else {
                "Agent 执行中 · Esc 或 K 停止".to_string()
            };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(&hint, text_w as usize),
                    Style::default().fg(th.text_muted),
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
                .map(|l| Line::from(Span::styled(l.clone(), Style::default().fg(th.text_primary))))
                .collect();
            frame.render_widget(Paragraph::new(vis_lines), text_rect);
            let cy = text_rect.y + cur_row.saturating_sub(scroll_r) as u16;
            let cx = text_rect.x + (cur_col as u16).min(text_w.saturating_sub(1));
            composer_cursor = Some((cx, cy));
        }

        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " 发送 ",
                if can_send && !pane_state.composer.is_empty() {
                    Style::default()
                        .fg(th.bg_app)
                        .bg(th.accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(th.text_muted).bg(th.bg_surface)
                },
            ))),
            send_rect,
        );
        hits.push_hit(send_rect, HitTarget::PaneSend(pane));
    }

    // Floating slash autocomplete popup above composer
    if input_active
        && !pane_state.slash_dismissed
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
                    " / 命令补全 ",
                    Style::default().fg(th.text_muted),
                )))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(th.border_focus))
                .style(Style::default().bg(th.bg_panel));
            let pop_inner = pop_block.inner(pop_rect);
            frame.render_widget(pop_block, pop_rect);

            let sel = pane_state.slash_selected_idx.min(entries.len().saturating_sub(1));
            let start = sel.saturating_sub(show_n.saturating_sub(1));
            for (row_off, (idx, entry)) in entries.iter().enumerate().skip(start).take(show_n).enumerate() {
                let row_r = Rect::new(pop_inner.x, pop_inner.y + row_off as u16, pop_inner.width, 1);
                let active = idx == sel;
                let bg = if active { th.bg_active } else { th.bg_panel };
                let line = Line::from(vec![
                    Span::styled(
                        format!("{:<14}", truncate_to_width(&entry.title, 14)),
                        Style::default()
                            .fg(th.accent)
                            .bg(bg)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        truncate_to_width(
                            &format!(" {} [{}]", entry.subtitle, entry.category),
                            pop_inner.width.saturating_sub(14) as usize,
                        ),
                        Style::default().fg(th.text_secondary).bg(bg),
                    ),
                ]);
                frame.render_widget(Paragraph::new(line).style(Style::default().bg(bg)), row_r);
                hits.push_hit(row_r, HitTarget::PaneSlashSelect { pane, idx });
            }
        }
    }

    let final_cursor = if input_active {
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
    focused: bool,
    hits: &mut HitMap,
) {
    if area.height < 1 || area.width < 10 {
        return;
    }
    let th = &state.theme;
    let row1 = Rect::new(area.x, area.y, area.width, 1);
    let row2 = Rect::new(area.x, area.y + 1, area.width, 1);

    // ---- Row 1: status · agent · title · badges ----
    let (dot, dot_color) = status_symbol_and_color(session.status, state.tick, state);
    let name_color = if focused { th.accent } else { th.text_primary };

    // Right actions are measured first so the left cluster can be budgeted against them.
    let can_stop = matches!(
        session.status,
        TabStatus::Running | TabStatus::WaitingPermission | TabStatus::WaitingElicitation
    );
    let mut btns: Vec<(&str, Color, HitTarget)> = vec![(
        "× 关闭",
        th.status_error,
        HitTarget::PaneClose(pane),
    )];
    if can_stop {
        btns.push(("■ 停止", th.status_warn, HitTarget::PaneStop(pane)));
    }
    if state.split_mode && state.secondary_tab_id.is_some() {
        btns.push(("⇄", th.text_secondary, HitTarget::PaneSwap(pane)));
    }
    btns.push((
        if state.split_mode { "单屏" } else { "分屏" },
        th.accent_secondary,
        HitTarget::PaneToggleSplit(pane),
    ));
    let right_w = btns
        .iter()
        .map(|(lbl, _, _)| UnicodeWidthStr::width(*lbl) as u16 + 2)
        .sum::<u16>()
        .saturating_sub(2)
        .min(row1.width / 2);
    let left_budget = row1.width.saturating_sub(right_w + 1);

    let mut left_spans = vec![
        Span::styled(format!("{dot} "), Style::default().fg(dot_color)),
        Span::styled(
            session.agent_name.clone(),
            Style::default().fg(name_color).add_modifier(Modifier::BOLD),
        ),
    ];
    let mut used = spans_width(&left_spans);

    if let Some(title) = session.title.as_deref() {
        let budget = (left_budget.saturating_sub(used + 2) as usize)
            .min((area.width / 3).max(10) as usize);
        if budget >= 4 {
            let text = format!("  {}", truncate_to_width(title, budget.saturating_sub(2)));
            used += UnicodeWidthStr::width(text.as_str()) as u16;
            left_spans.push(Span::styled(text, Style::default().fg(th.text_muted)));
        }
    }

    let mut badges: Vec<(String, Color)> = Vec::new();
    if let Some(tc) = state.turn_changes_by_tab.get(&session.tab_id)
        && !tc.cumulative_files.is_empty()
    {
        badges.push((format!("变更({})", tc.cumulative_files.len()), th.accent));
    }
    if let Some(gs) = state.git_status_by_tab.get(&session.tab_id)
        && gs.is_git_repo
    {
        let br = gs.branch.as_deref().unwrap_or("HEAD");
        let lbl = if gs.total_dirty > 0 {
            format!("⎇ {br}·{}", gs.total_dirty)
        } else {
            format!("⎇ {br}")
        };
        let col = if gs.total_dirty > 0 {
            th.status_warn
        } else {
            th.status_idle
        };
        badges.push((lbl, col));
    }
    if session.depth > 0 {
        badges.push((
            if session.sub_agent_mode.as_deref() == Some("read-only") {
                "  只读子代理".to_string()
            } else {
                "  子代理".to_string()
            },
            th.status_warn,
        ));
        if let Some(m) = &session.applied_session_mode {
            badges.push((format!("  ACP {m}"), th.accent_secondary));
        }
        if let Some(m) = &session.applied_model {
            badges.push((format!("  模型 {m}"), th.accent));
        }
    } else if session.collaboration_enabled {
        badges.push((format!("  协作 D0..{}", session.max_depth), th.accent));
    } else if session.mcp_injected {
        badges.push(("  协作已暂停".to_string(), th.status_warn));
    }
    for (text, color) in badges {
        let w = UnicodeWidthStr::width(text.as_str()) as u16;
        if used + w > left_budget {
            break;
        }
        used += w;
        left_spans.push(Span::styled(text, Style::default().fg(color)));
    }
    frame.render_widget(
        Paragraph::new(Line::from(left_spans)),
        Rect::new(row1.x, row1.y, left_budget, 1),
    );

    // Right actions on row 1 — quiet text, no filled blocks
    let mut rx = row1.right();
    for (lbl, color, target) in btns {
        let w = UnicodeWidthStr::width(lbl) as u16;
        if rx < row1.x + left_budget + w + 1 {
            break;
        }
        rx -= w;
        let r = Rect::new(rx, row1.y, w, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(lbl, Style::default().fg(color)))),
            r,
        );
        hits.push_hit(r, target);
        rx = rx.saturating_sub(2);
    }

    if area.height < 2 {
        return;
    }

    // ---- Row 2: cwd · collaboration · model · mode · effort ----
    let mut x = row2.x;
    let max_x = row2.right();
    let sep_style = Style::default().fg(th.text_muted);
    let mut first = true;
    let mut push_chip = |frame: &mut Frame,
                         hits: &mut HitMap,
                         lbl: &str,
                         color: Color,
                         target: Option<HitTarget>| {
        let lead = if first { "" } else { "  ·  " };
        first = false;
        let lw = UnicodeWidthStr::width(lead) as u16;
        let w = UnicodeWidthStr::width(lbl) as u16;
        if x + lw + w > max_x {
            return;
        }
        let mut spans = Vec::new();
        if lw > 0 {
            spans.push(Span::styled(lead, sep_style));
        }
        spans.push(Span::styled(lbl.to_string(), Style::default().fg(color)));
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(x, row2.y, lw + w, 1),
        );
        if let Some(t) = target {
            hits.push_hit(Rect::new(x + lw, row2.y, w, 1), t);
        }
        x += lw + w;
    };

    if let Some(pid) = &session.parent_tab_id {
        push_chip(frame, hits, "父会话", th.accent, Some(HitTarget::PaneJumpParent(pid.clone())));
    }

    if session.depth == 0 {
        let (lbl, fg) = if session.collaboration_enabled {
            (format!("协作 D0..{}", session.max_depth), th.accent)
        } else if session.mcp_injected {
            ("协作 已暂停".to_string(), th.status_warn)
        } else {
            ("独立 / 协作".to_string(), th.text_secondary)
        };
        push_chip(frame, hits, &lbl, fg, Some(HitTarget::PaneEditCollab(pane)));
    }

    let cwd_str = session.cwd.display().to_string();
    let cwd_short = truncate_to_width(&cwd_str, (area.width / 3).max(12) as usize);
    push_chip(frame, hits, &cwd_short, th.text_muted, Some(HitTarget::PaneCopyCwd(pane)));

    if let Some(model) = current_select_label(session, SessionConfigOptionCategory::Model, "model") {
        let lbl = format!("模型 {}", truncate_to_width(&model, 18));
        push_chip(frame, hits, &lbl, th.text_primary, Some(HitTarget::PaneSelectModel(pane)));
    }
    if let Some(mode_lbl) = current_session_mode_label(session) {
        let clickable = session.session_modes.is_some()
            || find_config_option(&session.config_options, SessionConfigOptionCategory::Mode, "mode")
                .is_some();
        let lbl = format!("模式 {}", truncate_to_width(&mode_lbl, 12));
        push_chip(
            frame,
            hits,
            &lbl,
            th.status_warn,
            clickable.then_some(HitTarget::PaneSelectMode(pane)),
        );
    }
    if let Some(effort) = current_select_label(session, SessionConfigOptionCategory::ThoughtLevel, "effort") {
        let lbl = format!("推理 {}", truncate_to_width(&effort, 10));
        push_chip(
            frame,
            hits,
            &lbl,
            th.accent_secondary,
            Some(HitTarget::PaneSelectEffort(pane)),
        );
    }

    // Context window & cost, right-aligned on row 2
    if let (Some(used), Some(win)) = (session.context_used, session.context_window)
        && win > 0
    {
        let pct = ((used as f64 / win as f64) * 100.0).round() as u64;
        let cost_str = session
            .session_cost
            .as_ref()
            .map(|c| format!(" · {:.3}{}", c.amount, c.currency))
            .unwrap_or_default();
        let ctx_lbl = format!(
            "{}% · {}/{}{}",
            pct,
            format_k_tokens(used),
            format_k_tokens(win),
            cost_str
        );
        let cw = UnicodeWidthStr::width(ctx_lbl.as_str()) as u16;
        if max_x >= x + cw + 2 {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    ctx_lbl,
                    Style::default().fg(if pct >= 85 { th.status_warn } else { th.text_muted }),
                ))),
                Rect::new(max_x - cw, row2.y, cw, 1),
            );
        }
    }

    // ---- Row 3: hairline ----
    if area.height >= 3 {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "─".repeat(area.width as usize),
                Style::default().fg(th.divider),
            ))),
            Rect::new(area.x, area.y + 2, area.width, 1),
        );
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
    let th = &state.theme;
    let text_rect = Rect::new(
        area.x + GUTTER,
        area.y,
        area.width.saturating_sub(GUTTER * 2),
        area.height,
    );
    let inner_w = text_rect.width.max(12) as usize;
    let vh = area.height as usize;

    if timeline.is_empty() {
        let mut lines = vec![
            Line::default(),
            Line::from(Span::styled(
                format!("与 {} 开始对话", session.agent_name),
                Style::default()
                    .fg(th.text_primary)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                truncate_to_width(
                    &format!(
                        "{}{}",
                        session.cwd.display(),
                        if session.collaboration_enabled {
                            " · 已启用协作"
                        } else {
                            ""
                        }
                    ),
                    inner_w,
                ),
                Style::default().fg(th.text_muted),
            )),
        ];
        if let Some(err) = &session.error_message {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                truncate_to_width(&format!("✕ {err}"), inner_w),
                Style::default().fg(th.status_error),
            )));
        }
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            "推荐提问（点击发送）",
            Style::default().fg(th.text_muted),
        )));
        let suggest_y = text_rect.y + lines.len() as u16;
        frame.render_widget(Paragraph::new(lines), text_rect);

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
            let py = suggest_y + i as u16;
            if py >= area.bottom() {
                break;
            }
            let pr = Rect::new(text_rect.x, py, text_rect.width, 1);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("▸ ", Style::default().fg(th.accent)),
                    Span::styled(
                        truncate_to_width(prompt, pr.width.saturating_sub(2) as usize),
                        Style::default().fg(th.text_secondary),
                    ),
                ])),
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
                let label_style = Style::default()
                    .fg(th.accent)
                    .add_modifier(Modifier::BOLD);
                let body_style = Style::default()
                    .fg(th.text_primary)
                    .bg(th.bg_user_bubble);
                all_lines.push(Line::from(Span::styled(
                    format!("{focus_marker}你"),
                    label_style,
                )));
                line_hits.push(None);
                for wrapped in wrap_plain_text(text, inner_w.saturating_sub(2)) {
                    all_lines.push(
                        Line::from(Span::styled(format!("  {wrapped}"), body_style))
                            .style(body_style),
                    );
                    line_hits.push(None);
                }
                all_lines.push(Line::default());
                line_hits.push(None);
            }
            TimelineItem::Assistant { text, .. } => {
                all_lines.push(Line::from(Span::styled(
                    format!("{focus_marker}{}", session.agent_name),
                    Style::default()
                        .fg(th.accent_secondary)
                        .add_modifier(Modifier::BOLD),
                )));
                line_hits.push(None);
                let rendered = render_markdown(text, inner_w, th);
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
                let arrow = if *collapsed { "▸" } else { "▾" };
                let label = if is_streaming { "思考中" } else { "思考" };
                let preview = if *collapsed {
                    let first = text
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .unwrap_or("");
                    format!("  {}", truncate_to_width(first, inner_w.saturating_sub(28)))
                } else {
                    String::new()
                };
                all_lines.push(Line::from(vec![
                    Span::styled(
                        format!("{focus_marker}{arrow} {label}{dur_lbl}"),
                        Style::default()
                            .fg(th.status_elicit)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(preview, Style::default().fg(th.text_muted)),
                ]));
                line_hits.push(Some(HitTarget::PaneToggleCard { pane, item_idx: idx }));

                if !*collapsed {
                    let md_lines = render_markdown(text, inner_w.saturating_sub(3), th);
                    for l in md_lines {
                        let mut spans = vec![Span::styled(
                            "  │ ",
                            Style::default().fg(th.status_elicit),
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
                let arrow = if *collapsed { "▸" } else { "▾" };
                let status_str = tool.status.as_deref().unwrap_or("pending");
                let (st_sym, st_color) = match status_str {
                    "completed" => ("●", th.status_idle),
                    "failed" => ("✕", th.status_error),
                    "in_progress" => ("◐", th.status_running),
                    _ => ("○", th.text_muted),
                };
                let kind_str = tool.kind.as_deref().unwrap_or("tool");

                let mut diff_stats: Option<(usize, usize)> = None;
                for c in &tool.content {
                    if c.get("type").and_then(|v| v.as_str()) == Some("diff") {
                        let old_txt = c.get("oldText").and_then(|v| v.as_str());
                        let new_txt = c.get("newText").and_then(|v| v.as_str()).unwrap_or("");
                        diff_stats = Some(diff_line_stats(old_txt, new_txt));
                        break;
                    }
                }

                let title_w = inner_w.saturating_sub(28);
                let mut hdr: Vec<Span<'static>> = vec![
                    Span::styled(
                        format!("{focus_marker}{arrow} "),
                        Style::default().fg(th.text_muted),
                    ),
                    Span::styled(kind_str.to_string(), Style::default().fg(th.accent)),
                    Span::raw("  "),
                    Span::styled(
                        truncate_to_width(&tool.title, title_w),
                        Style::default()
                            .fg(th.text_primary)
                            .add_modifier(Modifier::BOLD),
                    ),
                ];
                if let Some((added, removed)) = diff_stats {
                    hdr.push(Span::styled(
                        format!("  +{added}"),
                        Style::default().fg(th.diff_add_fg),
                    ));
                    hdr.push(Span::styled(
                        format!(" -{removed}"),
                        Style::default().fg(th.diff_del_fg),
                    ));
                }
                let left_w = spans_width(&hdr) as usize;
                let pad = inner_w.saturating_sub(left_w + 2);
                hdr.push(Span::raw(" ".repeat(pad)));
                hdr.push(Span::styled(st_sym.to_string(), Style::default().fg(st_color)));
                all_lines.push(Line::from(hdr));
                line_hits.push(Some(HitTarget::PaneToggleCard { pane, item_idx: idx }));

                if !*collapsed || diff_stats.is_some() {
                    for loc in &tool.locations {
                        let line_sfx = loc.line.map(|n| format!(":{n}")).unwrap_or_default();
                        all_lines.push(Line::from(Span::styled(
                            truncate_to_width(
                                &format!("  › {}{}", loc.path, line_sfx),
                                inner_w,
                            ),
                            Style::default().fg(th.text_muted),
                        )));
                        line_hits.push(None);
                    }

                    for c in &tool.content {
                        let ctype = c.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if ctype == "diff" {
                            let dpath = c.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            let old_txt = c.get("oldText").and_then(|v| v.as_str());
                            let new_txt = c.get("newText").and_then(|v| v.as_str()).unwrap_or("");
                            let mode_lbl = if *diff_split {
                                "切换合并"
                            } else {
                                "切换对比"
                            };
                            all_lines.push(Line::from(vec![
                                Span::styled(
                                    format!("  {dpath}  "),
                                    Style::default()
                                        .fg(th.text_primary)
                                        .add_modifier(Modifier::BOLD),
                                ),
                                Span::styled(mode_lbl, Style::default().fg(th.accent)),
                            ]));
                            line_hits.push(Some(HitTarget::PaneToggleDiffMode { pane, item_idx: idx }));

                            let diff = compute_text_diff(old_txt, new_txt, 3);

                            if *diff_split && inner_w >= 40 {
                                let col_w = (inner_w.saturating_sub(6)) / 2;
                                let mut emitted = 0usize;
                                let mut i = 0usize;
                                while i < diff.lines.len() && emitted < 40 {
                                    let cur = &diff.lines[i];
                                    match cur.kind {
                                        TextDiffLineKind::Hunk => {
                                            all_lines.push(Line::from(Span::styled(
                                                truncate_to_width(&format!("  {}", cur.text), inner_w),
                                                Style::default().fg(th.accent),
                                            )));
                                            line_hits.push(None);
                                            emitted += 1;
                                            i += 1;
                                        }
                                        TextDiffLineKind::Context => {
                                            let l_clip = truncate_to_width(&cur.text, col_w);
                                            let r_clip = truncate_to_width(&cur.text, col_w);
                                            let l_pad = " ".repeat(col_w.saturating_sub(UnicodeWidthStr::width(l_clip.as_str())));
                                            all_lines.push(Line::from(vec![
                                                Span::styled("  ", Style::default()),
                                                Span::styled(
                                                    format!(" {l_clip}{l_pad}"),
                                                    Style::default().fg(th.text_muted),
                                                ),
                                                Span::styled(" │ ", Style::default().fg(th.divider)),
                                                Span::styled(
                                                    format!(" {r_clip}"),
                                                    Style::default().fg(th.text_muted),
                                                ),
                                            ]));
                                            line_hits.push(None);
                                            emitted += 1;
                                            i += 1;
                                        }
                                        TextDiffLineKind::Del | TextDiffLineKind::Add => {
                                            let mut dels = Vec::new();
                                            let mut adds = Vec::new();
                                            while i < diff.lines.len() && diff.lines[i].kind == TextDiffLineKind::Del {
                                                dels.push(diff.lines[i].text.as_str());
                                                i += 1;
                                            }
                                            while i < diff.lines.len() && diff.lines[i].kind == TextDiffLineKind::Add {
                                                adds.push(diff.lines[i].text.as_str());
                                                i += 1;
                                            }
                                            let pair_len = dels.len().max(adds.len());
                                            for k in 0..pair_len {
                                                if emitted >= 40 {
                                                    break;
                                                }
                                                let l_opt = dels.get(k).copied();
                                                let r_opt = adds.get(k).copied();
                                                let l_clip = truncate_to_width(l_opt.unwrap_or(""), col_w);
                                                let r_clip = truncate_to_width(r_opt.unwrap_or(""), col_w);
                                                let l_pad = " ".repeat(col_w.saturating_sub(UnicodeWidthStr::width(l_clip.as_str())));
                                                all_lines.push(Line::from(vec![
                                                    Span::styled("  ", Style::default()),
                                                    Span::styled(
                                                        format!(
                                                            "{}{l_clip}{l_pad}",
                                                            if l_opt.is_some() { "-" } else { " " }
                                                        ),
                                                        if l_opt.is_some() {
                                                            Style::default().fg(th.diff_del_fg).bg(th.diff_del_bg)
                                                        } else {
                                                            Style::default().fg(th.text_muted)
                                                        },
                                                    ),
                                                    Span::styled(" │ ", Style::default().fg(th.divider)),
                                                    Span::styled(
                                                        format!(
                                                            "{}{r_clip}",
                                                            if r_opt.is_some() { "+" } else { " " }
                                                        ),
                                                        if r_opt.is_some() {
                                                            Style::default().fg(th.diff_add_fg).bg(th.diff_add_bg)
                                                        } else {
                                                            Style::default().fg(th.text_muted)
                                                        },
                                                    ),
                                                ]));
                                                line_hits.push(None);
                                                emitted += 1;
                                            }
                                        }
                                    }
                                }
                            } else {
                                for dl in diff.lines.iter().take(50) {
                                    match dl.kind {
                                        TextDiffLineKind::Hunk => {
                                            all_lines.push(Line::from(Span::styled(
                                                truncate_to_width(&format!("  {}", dl.text), inner_w),
                                                Style::default().fg(th.accent),
                                            )));
                                            line_hits.push(None);
                                        }
                                        TextDiffLineKind::Context => {
                                            let ln = dl.new_line.or(dl.old_line).unwrap_or(0);
                                            for wl in wrap_plain_text(&dl.text, inner_w.saturating_sub(9)) {
                                                all_lines.push(Line::from(Span::styled(
                                                    format!("  {ln:>3}   {wl}"),
                                                    Style::default().fg(th.text_muted),
                                                )));
                                                line_hits.push(None);
                                            }
                                        }
                                        TextDiffLineKind::Del => {
                                            let ln = dl.old_line.unwrap_or(0);
                                            for wl in wrap_plain_text(&dl.text, inner_w.saturating_sub(9)) {
                                                all_lines.push(Line::from(Span::styled(
                                                    format!("  {ln:>3} - {wl}"),
                                                    Style::default()
                                                        .fg(th.diff_del_fg)
                                                        .bg(th.diff_del_bg),
                                                )));
                                                line_hits.push(None);
                                            }
                                        }
                                        TextDiffLineKind::Add => {
                                            let ln = dl.new_line.unwrap_or(0);
                                            for wl in wrap_plain_text(&dl.text, inner_w.saturating_sub(9)) {
                                                all_lines.push(Line::from(Span::styled(
                                                    format!("  {ln:>3} + {wl}"),
                                                    Style::default()
                                                        .fg(th.diff_add_fg)
                                                        .bg(th.diff_add_bg),
                                                )));
                                                line_hits.push(None);
                                            }
                                        }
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
                                    Style::default().fg(th.text_secondary),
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
                                "  输入",
                                Style::default().fg(th.text_muted),
                            )));
                            line_hits.push(None);
                            for wl in wrap_plain_text(&pretty, inner_w.saturating_sub(4)).into_iter().take(20) {
                                all_lines.push(Line::from(Span::styled(
                                    format!("    {wl}"),
                                    Style::default().fg(th.text_muted),
                                )));
                                line_hits.push(None);
                            }
                        }
                        if let Some(ro) = &tool.raw_output
                            && !ro.is_null()
                        {
                            let pretty = serde_json::to_string_pretty(ro).unwrap_or_default();
                            all_lines.push(Line::from(Span::styled(
                                "  输出",
                                Style::default().fg(th.text_muted),
                            )));
                            line_hits.push(None);
                            for wl in wrap_plain_text(&pretty, inner_w.saturating_sub(4)).into_iter().take(20) {
                                all_lines.push(Line::from(Span::styled(
                                    format!("    {wl}"),
                                    Style::default().fg(th.text_secondary),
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
                let total = entries.len();
                let pct = if total == 0 { 0 } else { (done * 100) / total };
                let bar_cells = 12usize;
                let filled = if total == 0 { 0 } else { (done * bar_cells) / total };
                let bar = format!(
                    "{}{}",
                    "█".repeat(filled),
                    "░".repeat(bar_cells.saturating_sub(filled))
                );
                all_lines.push(Line::from(vec![
                    Span::styled(
                        format!("{focus_marker}▸ 计划 {done}/{total}  "),
                        Style::default()
                            .fg(th.accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(bar, Style::default().fg(th.accent_secondary)),
                    Span::styled(
                        format!("  {pct}%"),
                        Style::default().fg(th.text_muted),
                    ),
                ]));
                line_hits.push(None);
                for entry in entries {
                    let (icon, col) = match entry.status.as_str() {
                        "completed" => ("●", th.status_idle),
                        "in_progress" => ("◐", th.status_running),
                        _ => ("○", th.text_muted),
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
                            Span::styled(wl, Style::default().fg(th.text_primary)),
                        ]));
                        line_hits.push(None);
                    }
                }
                if let Some(md) = markdown {
                    let rendered = render_markdown(md, inner_w.saturating_sub(2), th);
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
                    .map(|m| format!("  ACP {m}"))
                    .unwrap_or_default();
                let acp_model_tag = summary
                    .as_ref()
                    .and_then(|s| s.applied_model.as_deref())
                    .or_else(|| child.and_then(|c| c.applied_model.as_deref()))
                    .map(|m| format!("  模型 {m}"))
                    .unwrap_or_default();
                let process_alive = summary
                    .as_ref()
                    .map(|s| s.process_alive)
                    .unwrap_or(child.is_some());
                let title_suffix = summary
                    .as_ref()
                    .map(|s| s.title.as_str())
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| format!("  {}", truncate_to_width(t, 36)))
                    .unwrap_or_default();
                let mut hdr_spans = vec![
                    Span::styled(
                        format!("{focus_marker}└ 子代理 {cname}{mode_tag}"),
                        Style::default()
                            .fg(th.accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{acp_mode_tag}{acp_model_tag}{title_suffix}  "),
                        Style::default().fg(th.text_muted),
                    ),
                    Span::styled("分屏查看", Style::default().fg(th.accent_secondary)),
                ];
                if !process_alive {
                    hdr_spans.push(Span::styled(
                        "  进程已释放，保留摘要",
                        Style::default().fg(th.text_muted),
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
                            truncate_to_width(
                                &format!("    活动  {}", sanitize_terminal_text(act)),
                                inner_w,
                            ),
                            Style::default().fg(th.text_secondary),
                        )));
                        line_hits.push(Some(HitTarget::PaneJumpChild(child_tab_id.clone())));
                    }
                    let resp = sum.final_response.trim();
                    if !resp.is_empty() {
                        let first = resp.lines().next().unwrap_or(resp);
                        all_lines.push(Line::from(Span::styled(
                            truncate_to_width(
                                &format!("    摘要  {}", sanitize_terminal_text(first)),
                                inner_w,
                            ),
                            Style::default().fg(th.text_primary),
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
                                "■ 停止",
                                Style::default().fg(th.status_warn),
                            ));
                            act_spans.push(Span::raw("   "));
                        }
                        act_spans.push(Span::styled(
                            "× 关闭",
                            Style::default().fg(th.status_error),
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
                    let preview = truncate_to_width(text, inner_w.saturating_sub(12));
                    all_lines.push(Line::from(Span::styled(
                        format!("    最新  {preview}"),
                        Style::default().fg(th.text_secondary),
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
                    text_rect.x,
                    area.y + row_off as u16,
                    text_rect.width,
                    1,
                ),
                t.clone(),
            );
        }
    }

    let visible: Vec<Line<'static>> = all_lines.into_iter().skip(scroll).take(vh).collect();
    frame.render_widget(Paragraph::new(visible), text_rect);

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
                " 回到底部 ",
                Style::default()
                    .fg(th.bg_app)
                    .bg(th.accent)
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
    let th = &state.theme;
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(
                " ▲ 需要审批{} ",
                if queue_total > 1 {
                    format!(" ({queue_total} 项待处理)")
                } else {
                    String::new()
                }
            ),
            Style::default()
                .fg(th.status_warn)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(th.border_warn))
        .padding(Padding::horizontal(1))
        .style(Style::default().bg(th.bg_panel));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 10 {
        return;
    }

    let mut line1_spans = vec![Span::styled(
        truncate_to_width(&perm.title(), inner.width.saturating_sub(24) as usize),
        Style::default()
            .fg(th.text_primary)
            .add_modifier(Modifier::BOLD),
    )];
    if perm.is_read_only_subagent {
        line1_spans.push(Span::styled(
            "  只读子代理",
            Style::default()
                .fg(th.status_error)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if let Some(kind) = perm.kind() {
        line1_spans.push(Span::styled(
            format!("  {kind}"),
            Style::default().fg(th.text_muted),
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
            .map(|l| Line::from(Span::styled(l, Style::default().fg(th.text_muted))))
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
        let is_allow = opt.kind.starts_with("allow");
        let is_reject = opt.kind.starts_with("reject");
        let style = if selected {
            Style::default()
                .fg(th.bg_app)
                .bg(th.accent)
                .add_modifier(Modifier::BOLD)
        } else if is_allow {
            Style::default().fg(th.status_idle).bg(th.bg_surface)
        } else if is_reject {
            Style::default().fg(th.status_error).bg(th.bg_surface)
        } else {
            Style::default().fg(th.text_primary).bg(th.bg_surface)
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
                Style::default().fg(th.text_secondary),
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
                    Style::default().fg(th.text_muted),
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
    let th = &state.theme;
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(
                " ◆ 交互请求 {}{} ",
                elicit.mode,
                if queue_total > 1 {
                    format!(" ({queue_total} 项待处理)")
                } else {
                    String::new()
                }
            ),
            Style::default()
                .fg(th.status_elicit)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(th.status_elicit))
        .padding(Padding::horizontal(1))
        .style(Style::default().bg(th.bg_panel));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 12 {
        return None;
    }

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_to_width(&sanitize_terminal_text(&elicit.message), inner.width as usize),
            Style::default().fg(th.text_primary),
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
                    Style::default().fg(th.accent_secondary),
                ))),
                Rect::new(inner.x, inner.y + 1, inner.width, 1),
            );
            let btn_y = inner.y + 2.min(inner.height - 1);
            let mut bx = inner.x;
            for (lbl, target) in [
                (" 打开链接并确认 ", HitTarget::PaneElicitOpenUrl { url: url.clone() }),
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
                        Style::default().fg(th.text_primary).bg(th.bg_surface),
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
        let bg = if is_f { th.bg_surface } else { th.bg_panel };
        let req_star = if field.required { "*" } else { "" };
        let prefix = format!("{}{}: ", field.label, req_star);
        let pw = UnicodeWidthStr::width(prefix.as_str()) as u16;

        match &field.value {
            ElicitationFieldValue::Bool(b) => {
                let r = Rect::new(inner.x, y, inner.width, 1);
                let mark = if *b { "[✓]" } else { "[ ]" };
                frame.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(prefix, Style::default().fg(th.text_secondary).bg(bg)),
                        Span::styled(
                            mark,
                            Style::default()
                                .fg(th.accent)
                                .bg(bg)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]))
                    .style(Style::default().bg(bg)),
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
                        Span::styled(prefix, Style::default().fg(th.text_secondary).bg(bg)),
                        Span::styled(vis, Style::default().fg(th.text_primary).bg(bg)),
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
                        Style::default().fg(th.text_secondary),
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
                                Style::default().fg(th.bg_app).bg(th.accent)
                            } else {
                                Style::default().fg(th.text_secondary).bg(th.bg_surface)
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
                        Style::default().fg(th.text_secondary),
                    ))),
                    Rect::new(bx, y, pw.min(inner.width), 1),
                );
                bx += pw;
                for (opt_val, opt_title) in &field.options {
                    let active = sel.contains(opt_val);
                    let lbl = format!(" {} {opt_title} ", if active { "●" } else { "○" });
                    let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
                    if bx + w > inner.right() {
                        break;
                    }
                    let r = Rect::new(bx, y, w, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            lbl,
                            if active {
                                Style::default().fg(th.accent).bg(th.bg_active)
                            } else {
                                Style::default().fg(th.text_secondary).bg(th.bg_surface)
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
                    truncate_to_width(&format!("  ✕ {err}"), inner.width as usize),
                    Style::default().fg(th.status_error),
                ))),
                Rect::new(inner.x, y, inner.width, 1),
            );
            y += 1;
        }
    }

    // Action footer row
    let mut bx = inner.x;
    for (lbl, kind, target) in [
        (
            " 确认提交 ",
            0,
            HitTarget::PaneElicitAccept {
                pane,
                tab_id: tab_id.to_string(),
            },
        ),
        (
            " 拒绝 ",
            1,
            HitTarget::PaneElicitDecline {
                request_id: elicit.request_id.clone(),
            },
        ),
        (
            " 取消 ",
            2,
            HitTarget::PaneElicitCancel {
                request_id: elicit.request_id.clone(),
            },
        ),
    ] {
        let w = UnicodeWidthStr::width(lbl) as u16;
        if bx + w > inner.right() {
            break;
        }
        let style = match kind {
            0 => Style::default()
                .fg(th.bg_app)
                .bg(th.accent)
                .add_modifier(Modifier::BOLD),
            1 => Style::default().fg(th.status_error).bg(th.bg_surface),
            _ => Style::default().fg(th.text_secondary),
        };
        let r = Rect::new(bx, footer_y, w, 1);
        frame.render_widget(Paragraph::new(Line::from(Span::styled(lbl, style))), r);
        hits.push_hit(r, target);
        bx += w + 1;
    }

    cursor
}
