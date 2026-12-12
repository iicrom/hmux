use crate::protocol::{
    ChangeSource, FileChangeStatus, GitDiffScope, TurnChangeStatus, TurnFileChangeSummary,
};
use crate::tui::markdown::{sanitize_terminal_text, truncate_to_width};
use crate::tui::state::{FocusZone, GitPanelState, GitPanelTab, SidePanelKind, TuiState};
use crate::tui::theme::Theme;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Wrap};

fn status_badge(status: FileChangeStatus, th: &Theme) -> (&'static str, Color) {
    match status {
        FileChangeStatus::Added | FileChangeStatus::Untracked => ("A", th.status_idle),
        FileChangeStatus::Deleted => ("D", th.status_error),
        FileChangeStatus::Renamed => ("R", th.accent_secondary),
        FileChangeStatus::Conflicted => ("!", th.status_warn),
        FileChangeStatus::Modified => ("M", th.status_warn),
    }
}

fn scope_tag(scope: GitDiffScope) -> &'static str {
    match scope {
        GitDiffScope::Conflicted => "冲突",
        GitDiffScope::Staged => "暂存",
        GitDiffScope::Unstaged => "工作",
        GitDiffScope::Untracked => "新增",
    }
}

fn render_diff_or_snapshot_lines(
    unified_diff: &str,
    snapshot_text: Option<&str>,
    show_snapshot: bool,
    is_binary: bool,
    th: &Theme,
    width: usize,
) -> Vec<Line<'static>> {
    if is_binary {
        return vec![Line::from(Span::styled(
            "  [二进制文件，暂不支持文本 Diff 展示]",
            Style::default().fg(th.status_warn),
        ))];
    }

    if show_snapshot {
        if let Some(snap) = snapshot_text {
            let mut out = Vec::new();
            for (idx, raw) in snap.lines().enumerate() {
                let clean = sanitize_terminal_text(raw);
                let num = format!("{:>4} ", idx + 1);
                let body = truncate_to_width(&clean, width.saturating_sub(6));
                out.push(Line::from(vec![
                    Span::styled(num, Style::default().fg(th.text_muted)),
                    Span::styled(body, Style::default().fg(th.text_primary)),
                ]));
            }
            if out.is_empty() {
                out.push(Line::from(Span::styled(
                    "  (空文件)",
                    Style::default().fg(th.text_muted),
                )));
            }
            return out;
        }
        return vec![Line::from(Span::styled(
            "  (无完整文件快照)",
            Style::default().fg(th.text_muted),
        ))];
    }

    if unified_diff.trim().is_empty() {
        return vec![Line::from(Span::styled(
            "  (无文本 Diff 内容)",
            Style::default().fg(th.text_muted),
        ))];
    }

    let mut out = Vec::new();
    for raw in unified_diff.lines() {
        let clean = sanitize_terminal_text(raw);
        let clipped = truncate_to_width(&clean, width.saturating_sub(1));
        if clean.starts_with("diff --git ")
            || clean.starts_with("index ")
            || clean.starts_with("--- ")
            || clean.starts_with("+++ ")
        {
            out.push(Line::from(Span::styled(
                clipped,
                Style::default().fg(th.text_muted),
            )));
        } else if clean.starts_with("@@") {
            out.push(Line::from(Span::styled(
                clipped,
                Style::default()
                    .fg(th.accent_secondary)
                    .add_modifier(Modifier::BOLD),
            )));
        } else if clean.starts_with('+') {
            out.push(Line::from(Span::styled(
                clipped,
                Style::default().fg(th.diff_add_fg).bg(th.diff_add_bg),
            )));
        } else if clean.starts_with('-') {
            out.push(Line::from(Span::styled(
                clipped,
                Style::default().fg(th.diff_del_fg).bg(th.diff_del_bg),
            )));
        } else {
            out.push(Line::from(Span::styled(
                clipped,
                Style::default().fg(th.text_secondary),
            )));
        }
    }
    out
}

pub fn render_side_panel(frame: &mut Frame, area: Rect, state: &TuiState, is_modal: bool) {
    if area.width < 20 || area.height < 8 {
        return;
    }
    match state.side_panel {
        SidePanelKind::None => {}
        SidePanelKind::TurnChanges => render_turn_changes_panel(frame, area, state, is_modal),
        SidePanelKind::GitStatus => render_git_status_panel(frame, area, state, is_modal),
    }
}

fn render_turn_changes_panel(frame: &mut Frame, area: Rect, state: &TuiState, is_modal: bool) {
    let th = &state.theme;
    let focused = state.focus == FocusZone::SidePanel || is_modal;
    let tab_id = state
        .turn_changes_panel
        .tab_id
        .as_deref()
        .or(state.active_tab_id.as_deref());
    let summary = tab_id.and_then(|id| state.turn_changes_by_tab.get(id));

    let mode_tag = summary
        .map(|s| match s.tracking_mode {
            ChangeSource::GitSnapshot => "Git快照",
            ChangeSource::AcpToolCall => "ACP Diff",
        })
        .unwrap_or("…");

    let title = format!(" 每轮文件变更 [{mode_tag}] ");
    let block = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(if focused { th.accent } else { th.text_primary })
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused {
            th.border_focus
        } else {
            th.border_subtle
        }))
        .style(Style::default().bg(th.bg_panel));

    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 12 || inner.height < 5 {
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // turn selector + prompt preview
            Constraint::Min(4),    // files + diff
            Constraint::Length(1), // key hint bar
        ])
        .split(inner);

    let Some(summary) = summary else {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " 正在加载会话文件变更… (r 刷新)",
                Style::default().fg(th.text_muted),
            ))),
            rows[1],
        );
        render_hint_bar(
            frame,
            rows[2],
            " [/] 切轮次 · ↑↓ 选文件 · j/k 滚Diff · v Diff/快照 · r 刷新 · Esc 关闭",
            th,
        );
        return;
    };

    let p = &state.turn_changes_panel;
    let total_choices = summary.turns.len() + 1; // 0 = cumulative, 1..=len = newest-first turns
    let clamped_turn_idx = p.turn_idx.min(total_choices.saturating_sub(1));

    let (turn_header, files, total_add, total_del): (
        String,
        &[TurnFileChangeSummary],
        usize,
        usize,
    ) = if clamped_turn_idx == 0 {
        (
            format!(
                "▸ 会话累计 ({} 个文件 · 共 {} 轮)  +{} -{}",
                summary.cumulative_files.len(),
                summary.turns.len(),
                summary.cumulative_additions,
                summary.cumulative_deletions
            ),
            &summary.cumulative_files,
            summary.cumulative_additions,
            summary.cumulative_deletions,
        )
    } else {
        let rev_pos = summary.turns.len().saturating_sub(clamped_turn_idx);
        let turn = &summary.turns[rev_pos];
        let run_tag = if turn.status == TurnChangeStatus::Running {
            " [执行中]"
        } else {
            ""
        };
        (
            format!(
                "▸ 轮次 #{}{} ({}/{})  {}  +{} -{}",
                turn.turn_index,
                run_tag,
                clamped_turn_idx,
                summary.turns.len(),
                sanitize_terminal_text(&turn.prompt_preview),
                turn.total_additions,
                turn.total_deletions
            ),
            &turn.files,
            turn.total_additions,
            turn.total_deletions,
        )
    };

    let header_lines = vec![
        Line::from(Span::styled(
            truncate_to_width(&turn_header, rows[0].width as usize),
            Style::default()
                .fg(th.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            Span::styled(
                format!(" 修改文件: {} ", files.len()),
                Style::default().fg(th.text_secondary),
            ),
            Span::styled(format!("+{total_add} "), Style::default().fg(th.status_idle)),
            Span::styled(format!("-{total_del}  "), Style::default().fg(th.status_error)),
            Span::styled(
                if p.show_snapshot {
                    "[视图: 完整快照]"
                } else {
                    "[视图: Unified Diff]"
                },
                Style::default().fg(th.accent_secondary),
            ),
        ]),
    ];
    frame.render_widget(Paragraph::new(header_lines), rows[0]);

    if files.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " 当前选择暂无文件变更（按 [ / ] 切换其他轮次或会话累计，r 刷新）",
                Style::default().fg(th.text_muted),
            ))),
            rows[1],
        );
    } else {
        let file_idx = p.file_idx.min(files.len().saturating_sub(1));
        let list_h = (files.len().min(6) as u16).max(2);
        let body_split = if rows[1].width >= 76 {
            Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Length(28), Constraint::Min(30)])
                .split(rows[1])
        } else {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(list_h + 1), Constraint::Min(4)])
                .split(rows[1])
        };

        // Render file list
        let list_w = body_split[0].width as usize;
        let max_vis = body_split[0].height as usize;
        let list_start = file_idx.saturating_sub(max_vis.saturating_sub(1));
        let file_lines: Vec<Line<'static>> = files
            .iter()
            .enumerate()
            .skip(list_start)
            .take(max_vis)
            .map(|(idx, f)| {
                let (tag, col) = status_badge(f.status, th);
                let sel = idx == file_idx;
                let bg = if sel { th.bg_active } else { th.bg_panel };
                let stat = if f.is_binary {
                    " BIN".to_string()
                } else {
                    format!(" +{}/-{}", f.additions, f.deletions)
                };
                let path_budget = list_w.saturating_sub(stat.len() + 4);
                let label = truncate_to_width(&f.path, path_budget);
                Line::from(vec![
                    Span::styled(
                        if sel { "▸" } else { " " },
                        Style::default().fg(th.accent).bg(bg),
                    ),
                    Span::styled(
                        format!("{tag} "),
                        Style::default()
                            .fg(col)
                            .bg(bg)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(label, Style::default().fg(th.text_primary).bg(bg)),
                    Span::styled(stat, Style::default().fg(th.text_muted).bg(bg)),
                ])
            })
            .collect();
        frame.render_widget(Paragraph::new(file_lines), body_split[0]);

        // Render diff / snapshot viewer
        let diff_area = body_split[1];
        let diff_block = Block::default()
            .borders(if rows[1].width >= 76 {
                Borders::LEFT
            } else {
                Borders::TOP
            })
            .border_style(Style::default().fg(th.border_subtle))
            .style(Style::default().bg(th.bg_code));
        let diff_inner = diff_block.inner(diff_area);
        frame.render_widget(diff_block, diff_area);

        if p.loading && p.loaded_diff.is_none() {
            frame.render_widget(
                Paragraph::new(Span::styled(
                    " 正在加载 Diff…",
                    Style::default().fg(th.text_muted),
                )),
                diff_inner,
            );
        } else if let Some(err) = p.error.as_deref() {
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!(" 加载失败: {err}"),
                    Style::default().fg(th.status_error),
                ))
                .wrap(Wrap { trim: false }),
                diff_inner,
            );
        } else if let Some(diff) = p.loaded_diff.as_ref() {
            let lines = render_diff_or_snapshot_lines(
                &diff.unified_diff,
                diff.snapshot_text.as_deref(),
                p.show_snapshot,
                diff.is_binary,
                th,
                diff_inner.width as usize,
            );
            let scroll = p
                .diff_scroll
                .min(lines.len().saturating_sub(diff_inner.height as usize));
            frame.render_widget(
                Paragraph::new(lines).scroll((scroll as u16, 0)),
                diff_inner,
            );
        }
    }

    render_hint_bar(
        frame,
        rows[2],
        " [/] 切轮次 · ↑↓ 选文件 · j/k 滚Diff · v Diff/快照 · r 刷新 · Esc 关闭",
        th,
    );
}

fn render_git_status_panel(frame: &mut Frame, area: Rect, state: &TuiState, is_modal: bool) {
    let th = &state.theme;
    let focused = state.focus == FocusZone::SidePanel || is_modal;
    let gp = &state.git_panel;
    let tab_id = gp.tab_id.as_deref().or(state.active_tab_id.as_deref());
    let status = tab_id.and_then(|id| state.git_status_by_tab.get(id));

    let branch_label = status
        .and_then(|s| s.branch.as_deref())
        .unwrap_or("Git");
    let title = format!(" Git 状态 · {branch_label} ");
    let block = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(if focused { th.status_idle } else { th.text_primary })
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused {
            th.border_focus
        } else {
            th.border_subtle
        }))
        .style(Style::default().bg(th.bg_panel));

    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 12 || inner.height < 5 {
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // tabs + HEAD summary
            Constraint::Min(4),    // list + diff
            Constraint::Length(1), // key hint bar
        ])
        .split(inner);

    let Some(status) = status else {
        frame.render_widget(
            Paragraph::new(Span::styled(
                " 正在读取 Git 状态…",
                Style::default().fg(th.text_muted),
            )),
            rows[1],
        );
        render_hint_bar(
            frame,
            rows[2],
            " Tab 切工作区/提交 · ↑↓ 选文件 · [/] 切提交 · j/k 滚Diff · v 全文 · r 刷新 · Esc 关闭",
            th,
        );
        return;
    };

    if !status.is_git_repo {
        frame.render_widget(
            Paragraph::new(Span::styled(
                " 当前会话工作目录不是 Git 仓库",
                Style::default().fg(th.text_muted),
            )),
            rows[1],
        );
        render_hint_bar(frame, rows[2], " r 刷新 · Esc 关闭", th);
        return;
    }

    let ab = if status.ahead > 0 || status.behind > 0 {
        format!(" ↑{} ↓{}", status.ahead, status.behind)
    } else {
        String::new()
    };
    let head_line = format!(
        " {} {}{}",
        status.head_short_oid.as_deref().unwrap_or("HEAD"),
        status.head_subject.as_deref().unwrap_or(""),
        ab
    );
    let wt_style = if gp.view_tab == GitPanelTab::WorkingTree {
        Style::default()
            .fg(th.accent)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::default().fg(th.text_muted)
    };
    let cm_style = if gp.view_tab == GitPanelTab::Commits {
        Style::default()
            .fg(th.accent)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::default().fg(th.text_muted)
    };
    let top_lines = vec![
        Line::from(vec![
            Span::raw(" "),
            Span::styled(format!("工作区变更({})", status.total_dirty), wt_style),
            Span::styled("  │  ", Style::default().fg(th.border_subtle)),
            Span::styled(format!("近期提交({})", gp.commits.len()), cm_style),
            Span::styled(
                if gp.show_full_text {
                    "  [全文]"
                } else {
                    "  [Diff]"
                },
                Style::default().fg(th.accent_secondary),
            ),
        ]),
        Line::from(Span::styled(
            truncate_to_width(&head_line, rows[0].width as usize),
            Style::default().fg(th.text_muted),
        )),
    ];
    frame.render_widget(Paragraph::new(top_lines), rows[0]);

    let body_split = if rows[1].width >= 76 {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(30), Constraint::Min(30)])
            .split(rows[1])
    } else {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(7), Constraint::Min(4)])
            .split(rows[1])
    };

    let list_w = body_split[0].width as usize;
    let max_vis = body_split[0].height as usize;

    match gp.view_tab {
        GitPanelTab::WorkingTree => {
            let files = GitPanelState::flattened_status_files(status);
            if files.is_empty() {
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        " 工作区干净（按 Tab 查看近期提交）",
                        Style::default().fg(th.status_idle),
                    )),
                    rows[1],
                );
            } else {
                let fidx = gp.file_idx.min(files.len().saturating_sub(1));
                let start = fidx.saturating_sub(max_vis.saturating_sub(1));
                let list_lines: Vec<Line<'static>> = files
                    .iter()
                    .enumerate()
                    .skip(start)
                    .take(max_vis)
                    .map(|(i, f)| {
                        let (badge, col) = status_badge(f.status, th);
                        let sel = i == fidx;
                        let bg = if sel { th.bg_active } else { th.bg_panel };
                        let sc = format!("[{}] ", scope_tag(f.scope));
                        let p = truncate_to_width(&f.path, list_w.saturating_sub(sc.len() + 4));
                        Line::from(vec![
                            Span::styled(
                                if sel { "▸" } else { " " },
                                Style::default().fg(th.accent).bg(bg),
                            ),
                            Span::styled(
                                format!("{badge} "),
                                Style::default()
                                    .fg(col)
                                    .bg(bg)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(sc, Style::default().fg(th.text_muted).bg(bg)),
                            Span::styled(p, Style::default().fg(th.text_primary).bg(bg)),
                        ])
                    })
                    .collect();
                frame.render_widget(Paragraph::new(list_lines), body_split[0]);
                render_git_diff_pane(frame, body_split[1], gp, rows[1].width >= 76, th);
            }
        }
        GitPanelTab::Commits => {
            if gp.commits.is_empty() {
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        " 暂无 Git 提交记录",
                        Style::default().fg(th.text_muted),
                    )),
                    rows[1],
                );
            } else {
                let cidx = gp.commit_idx.min(gp.commits.len().saturating_sub(1));
                let cur_commit = &gp.commits[cidx];
                let mut left_lines: Vec<Line<'static>> = vec![
                    Line::from(Span::styled(
                        truncate_to_width(
                            &format!(
                                " [{}/{}] {} {}",
                                cidx + 1,
                                gp.commits.len(),
                                cur_commit.short_oid,
                                cur_commit.subject
                            ),
                            list_w,
                        ),
                        Style::default()
                            .fg(th.accent)
                            .add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        truncate_to_width(
                            &format!(" {} · {}", cur_commit.author_name, cur_commit.relative_time),
                            list_w,
                        ),
                        Style::default().fg(th.text_muted),
                    )),
                ];
                if let Some(detail) = gp.commit_detail.as_ref() {
                    let fidx = gp
                        .commit_file_idx
                        .min(detail.files.len().saturating_sub(1));
                    let avail = max_vis.saturating_sub(2);
                    let start = fidx.saturating_sub(avail.saturating_sub(1));
                    for (i, f) in detail.files.iter().enumerate().skip(start).take(avail) {
                        let (badge, col) = status_badge(f.status, th);
                        let sel = i == fidx;
                        let bg = if sel { th.bg_active } else { th.bg_panel };
                        let stat = format!(" +{}/-{}", f.additions, f.deletions);
                        let p = truncate_to_width(&f.path, list_w.saturating_sub(stat.len() + 4));
                        left_lines.push(Line::from(vec![
                            Span::styled(
                                if sel { "▸" } else { " " },
                                Style::default().fg(th.accent).bg(bg),
                            ),
                            Span::styled(
                                format!("{badge} "),
                                Style::default()
                                    .fg(col)
                                    .bg(bg)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(p, Style::default().fg(th.text_primary).bg(bg)),
                            Span::styled(stat, Style::default().fg(th.text_muted).bg(bg)),
                        ]));
                    }
                }
                frame.render_widget(Paragraph::new(left_lines), body_split[0]);
                render_git_diff_pane(frame, body_split[1], gp, rows[1].width >= 76, th);
            }
        }
    }

    render_hint_bar(
        frame,
        rows[2],
        " Tab 切工作区/提交 · ↑↓ 选文件 · [/] 切提交 · j/k 滚Diff · v 全文 · r 刷新 · Esc 关闭",
        th,
    );
}

fn render_git_diff_pane(
    frame: &mut Frame,
    area: Rect,
    gp: &GitPanelState,
    horizontal: bool,
    th: &Theme,
) {
    let diff_block = Block::default()
        .borders(if horizontal {
            Borders::LEFT
        } else {
            Borders::TOP
        })
        .border_style(Style::default().fg(th.border_subtle))
        .style(Style::default().bg(th.bg_code));
    let diff_inner = diff_block.inner(area);
    frame.render_widget(diff_block, area);

    if gp.loading && gp.loaded_diff.is_none() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                " 正在加载 Git Diff…",
                Style::default().fg(th.text_muted),
            )),
            diff_inner,
        );
    } else if let Some(err) = gp.error.as_deref() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!(" 加载失败: {err}"),
                Style::default().fg(th.status_error),
            ))
            .wrap(Wrap { trim: false }),
            diff_inner,
        );
    } else if let Some(diff) = gp.loaded_diff.as_ref() {
        let lines = render_diff_or_snapshot_lines(
            &diff.unified_diff,
            diff.full_text.as_deref(),
            gp.show_full_text,
            diff.is_binary,
            th,
            diff_inner.width as usize,
        );
        let scroll = gp
            .diff_scroll
            .min(lines.len().saturating_sub(diff_inner.height as usize));
        frame.render_widget(
            Paragraph::new(lines).scroll((scroll as u16, 0)),
            diff_inner,
        );
    }
}

fn render_hint_bar(frame: &mut Frame, area: Rect, text: &str, th: &Theme) {
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_to_width(text, area.width as usize),
            Style::default().fg(th.text_muted),
        )))
        .style(Style::default().bg(th.bg_surface)),
        area,
    );
}
