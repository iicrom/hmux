use crate::protocol::{QuotaDisplayMode, QuotaStatus, SessionRestoreMode, now_millis};
use crate::tui::markdown::{sanitize_terminal_text, truncate_to_width};
use crate::tui::selection::{HitMap, HitTarget};
use crate::tui::slash::normalize_command_name;
use crate::tui::state::{
    ActiveModal, AgentModalFocus, AgentsConfigModalState, ApprovalCenterState,
    CommandPaletteState, ConfigSelectModalState, DirPickerFocus, DirectoryPickerState,
    NewModalFocus, NewModalTab, NewSessionModalState, QuotaOverviewModalState,
    SessionCollabModalState, TuiState,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub id: String,
    pub category: String,
    pub title: String,
    pub subtitle: String,
}

pub fn build_command_palette_items(state: &TuiState) -> Vec<PaletteItem> {
    let mut list = Vec::new();
    let pending = state.total_pending_count();
    if pending > 0 {
        list.push(PaletteItem {
            id: "open-approval-center".to_string(),
            category: "审批".to_string(),
            title: format!("打开跨会话全局审批与交互中心 ({pending} 项待处理)"),
            subtitle: "一键处理所有主会话与子代理权限/Elicitation请求".to_string(),
        });
    }

    for id in &state.session_order {
        if let Some(s) = state.sessions.get(id) {
            let folder = s
                .cwd
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_else(|| s.cwd.to_str().unwrap_or(""));
            let title_sfx = s
                .title
                .as_deref()
                .map(|t| format!(" · {t}"))
                .unwrap_or_default();
            list.push(PaletteItem {
                id: format!("switch:{}", s.tab_id),
                category: "切换主屏".to_string(),
                title: format!("{}: ({folder}){title_sfx}", s.agent_name),
                subtitle: s.cwd.display().to_string(),
            });
            list.push(PaletteItem {
                id: format!("split:{}", s.tab_id),
                category: "分屏对比".to_string(),
                title: format!("副屏打开 {}{title_sfx}", s.agent_name),
                subtitle: format!("同屏对比 {}", s.cwd.display()),
            });
        }
    }

    list.push(PaletteItem {
        id: "new-session".to_string(),
        category: "工作台".to_string(),
        title: "新建 ACP Agent 会话 (n / Alt+N)".to_string(),
        subtitle: "选择本地 Agent 与工作目录启动会话".to_string(),
    });
    list.push(PaletteItem {
        id: "history-sessions".to_string(),
        category: "工作台".to_string(),
        title: "打开 ACP 历史会话浏览器 (H / Alt+H)".to_string(),
        subtitle: "通过 session/list 查询并加载或恢复历史对话".to_string(),
    });
    list.push(PaletteItem {
        id: "agent-quotas".to_string(),
        category: "工作台".to_string(),
        title: "查看全局 Agent 额度总览 (Alt+Q)".to_string(),
        subtitle: "按需查询各 Agent 上游账户剩余额度、重置倒计时与强制刷新".to_string(),
    });
    list.push(PaletteItem {
        id: "manage-agents".to_string(),
        category: "工作台".to_string(),
        title: "打开 Agents 配置管理 (g / Alt+G)".to_string(),
        subtitle: "添加、编辑或删除 ~/.hmux/agents.json".to_string(),
    });
    list.push(PaletteItem {
        id: "toggle-split".to_string(),
        category: "工作台".to_string(),
        title: if state.split_mode {
            "关闭双屏并列视图 (s)".to_string()
        } else {
            "开启双屏并列视图 (s)".to_string()
        },
        subtitle: "同屏对比主会话与子代理".to_string(),
    });
    if state.split_mode && state.secondary_tab_id.is_some() {
        list.push(PaletteItem {
            id: "swap-panes".to_string(),
            category: "工作台".to_string(),
            title: "交换主屏与副屏会话 (S)".to_string(),
            subtitle: "左右互换展示两个会话".to_string(),
        });
    }
    list.push(PaletteItem {
        id: "toggle-theme".to_string(),
        category: "工作台".to_string(),
        title: format!("切换 明亮/暗黑 主题 (t · 当前: {})", state.theme.mode.label()),
        subtitle: "自适应 TrueColor / 256 色终端配色".to_string(),
    });
    list.push(PaletteItem {
        id: "toggle-drawer".to_string(),
        category: "工作台".to_string(),
        title: if state.drawer_open {
            "收起底部 ACP 调试日志抽屉 (l)".to_string()
        } else {
            "展开底部 ACP 调试日志抽屉 (l)".to_string()
        },
        subtitle: "查看实时 ACP JSON 与 Stderr".to_string(),
    });
    list.push(PaletteItem {
        id: "toggle-sidebar".to_string(),
        category: "工作台".to_string(),
        title: if state.sidebar_collapsed {
            "展开左侧会话树栏 (b)".to_string()
        } else {
            "收起左侧会话树栏 (b)".to_string()
        },
        subtitle: "释放更多空间给会话内容区".to_string(),
    });
    list.push(PaletteItem {
        id: "toggle-mouse".to_string(),
        category: "tmux".to_string(),
        title: if state.mouse_capture {
            "关闭鼠标捕获 (m · 切换为 tmux 原生复制模式)".to_string()
        } else {
            "开启鼠标捕获 (m · 启用点击/滚轮/单栏划词)".to_string()
        },
        subtitle: "在 tmux 中随时切换鼠标模式".to_string(),
    });
    list.push(PaletteItem {
        id: "detach-tui".to_string(),
        category: "tmux".to_string(),
        title: "退出 TUI（保持后台 hmux-server 运行）(q / Ctrl+Q)".to_string(),
        subtitle: "退出后可用 hmux 重连或 hmux kill-server 关闭服务".to_string(),
    });

    if let Some(tid) = state.focused_tab_id()
        && let Some(active) = state.sessions.get(tid)
    {
        for cmd in &active.available_commands {
            let clean = normalize_command_name(&cmd.name);
            if clean.is_empty() {
                continue;
            }
            list.push(PaletteItem {
                id: format!("acp:{}:{clean}", active.tab_id),
                category: format!("{} /命令", active.agent_name),
                title: format!("/{clean}"),
                subtitle: cmd.description.clone(),
            });
        }
        if active.depth == 0 {
            list.push(PaletteItem {
                id: format!("edit-session-collab:{}", active.tab_id),
                category: "会话".to_string(),
                title: format!("/collab edit · 编辑当前会话 Sub-Agent 协作配置 ({})", active.agent_name),
                subtitle: "调整允许委派的 Sub-Agent 白名单、模式、深度与并发上限".to_string(),
            });
        }
        list.push(PaletteItem {
            id: format!("clear:{}", active.tab_id),
            category: "会话".to_string(),
            title: format!("/clear · 清空本地消息视图 ({})", active.agent_name),
            subtitle: "仅清空前端展示，不关闭后台进程".to_string(),
        });
        list.push(PaletteItem {
            id: format!("stop:{}", active.tab_id),
            category: "会话".to_string(),
            title: format!("/stop · 停止运行 ({})", active.agent_name),
            subtitle: "触发 session/cancel 并级联取消子代理".to_string(),
        });
    }

    list
}

pub fn filtered_command_palette_items(state: &TuiState, query: &str) -> Vec<PaletteItem> {
    let q = query.trim().to_ascii_lowercase();
    let all = build_command_palette_items(state);
    if q.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|it| {
            it.title.to_ascii_lowercase().contains(&q)
                || it.category.to_ascii_lowercase().contains(&q)
                || it.subtitle.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

fn centered_rect(area: Rect, pct_w: u16, pct_h: u16, max_w: u16, max_h: u16) -> Rect {
    let w = ((area.width as u32 * pct_w as u32) / 100)
        .max(area.width.min(40) as u32)
        .min(max_w as u32)
        .min(area.width as u32) as u16;
    let h = ((area.height as u32 * pct_h as u32) / 100)
        .max(area.height.min(14) as u32)
        .min(max_h as u32)
        .min(area.height as u32) as u16;
    let x = area.x + area.width.saturating_sub(w) / 2;
    let y = area.y + area.height.saturating_sub(h) / 2;
    Rect::new(x, y, w, h)
}

pub fn clear_overlay_rect(frame: &mut Frame, rect: Rect) {
    frame.render_widget(Clear, rect);
    let buf = frame.buffer_mut();
    let buf_area = *buf.area();
    if rect.x > buf_area.x {
        for y in rect.y..rect.bottom() {
            if let Some(left_cell) = buf.cell((rect.x - 1, y))
                && UnicodeWidthStr::width(left_cell.symbol()) > 1
                && let Some(cell_mut) = buf.cell_mut((rect.x - 1, y))
            {
                cell_mut.set_symbol(" ");
            }
        }
    }
}

fn clear_modal_rect(frame: &mut Frame, rect: Rect, hits: &mut HitMap) {
    clear_overlay_rect(frame, rect);
    hits.push_hit(rect, HitTarget::ModalCard);
}

pub fn render_active_modal(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    if !matches!(state.modal, ActiveModal::None) {
        hits.push_hit(area, HitTarget::ModalBackdrop);
    }

    match &state.modal {
        ActiveModal::None => None,
        ActiveModal::CommandPalette(cp) => render_command_palette(frame, area, state, cp, hits),
        ActiveModal::NewSession(ns) => render_new_session_modal(frame, area, state, ns, hits),
        ActiveModal::DirectoryPicker(dp) => render_directory_picker(frame, area, state, dp, hits),
        ActiveModal::ApprovalCenter(ac) => render_approval_center(frame, area, state, ac, hits),
        ActiveModal::AgentsConfig(ag) => render_agents_config(frame, area, state, ag, hits),
        ActiveModal::QuotaOverview(qm) => render_quota_overview(frame, area, state, qm, hits),
        ActiveModal::ConfigSelect(cs) => render_config_select(frame, area, state, cs, hits),
        ActiveModal::SessionCollab(sc) => render_session_collab_modal(frame, area, state, sc, hits),
    }
}

fn render_command_palette(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    cp: &CommandPaletteState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let rect = centered_rect(area, 72, 65, 84, 24);
    clear_modal_rect(frame, rect, hits);
    let block = Block::default()
        .title(Line::from(Span::styled(
            " 全局命令面板 (Ctrl+P · ↑/↓ 选择 · Enter 执行 · Esc 关闭) ",
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_focus))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 4 || inner.width < 12 {
        return None;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1), Constraint::Min(2)])
        .split(inner);

    let (vis_q, cur_col) = cp
        .query
        .single_line_view(chunks[0].width.saturating_sub(4) as usize);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("🔍 ", Style::default().fg(state.theme.accent)),
            Span::styled(
                if cp.query.is_empty() {
                    "输入命令、Agent 或目录快速跳转...".to_string()
                } else {
                    vis_q
                },
                Style::default().fg(if cp.query.is_empty() {
                    state.theme.text_muted
                } else {
                    state.theme.text_primary
                }),
            ),
        ]))
        .style(Style::default().bg(state.theme.bg_surface)),
        chunks[0],
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "─".repeat(chunks[1].width as usize),
            Style::default().fg(state.theme.border_subtle),
        ))),
        chunks[1],
    );

    let items = filtered_command_palette_items(state, cp.query.as_str());
    if items.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "  无匹配的命令或会话",
                Style::default().fg(state.theme.text_muted),
            ))),
            chunks[2],
        );
    } else {
        let vh = chunks[2].height as usize;
        let sel = cp.selected_idx.min(items.len().saturating_sub(1));
        let start = sel.saturating_sub(vh.saturating_sub(1));
        for (row_off, (idx, item)) in items.iter().enumerate().skip(start).take(vh).enumerate() {
            let active = idx == sel;
            let bg = if active {
                state.theme.bg_active
            } else {
                state.theme.bg_panel
            };
            let r = Rect::new(chunks[2].x, chunks[2].y + row_off as u16, chunks[2].width, 1);
            let cat_tag = format!(" [{}]", item.category);
            let cat_w = UnicodeWidthStr::width(cat_tag.as_str());
            let title_w = (chunks[2].width as usize).saturating_sub(cat_w + 2);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        if active { "▸ " } else { "  " },
                        Style::default().fg(state.theme.accent).bg(bg),
                    ),
                    Span::styled(
                        truncate_to_width(&item.title, title_w),
                        Style::default()
                            .fg(state.theme.text_primary)
                            .bg(bg)
                            .add_modifier(if active { Modifier::BOLD } else { Modifier::empty() }),
                    ),
                    Span::styled(cat_tag, Style::default().fg(state.theme.text_muted).bg(bg)),
                ]))
                .style(Style::default().bg(bg)),
                r,
            );
            hits.push_hit(r, HitTarget::ModalCommandPaletteRow(idx));
        }
    }

    Some((chunks[0].x + 3 + cur_col as u16, chunks[0].y))
}

fn render_new_session_modal(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    ns: &NewSessionModalState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let rect = centered_rect(area, 82, 82, 92, 32);
    clear_modal_rect(frame, rect, hits);
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(
                " {} · Esc 关闭 ",
                if ns.tab == NewModalTab::History {
                    "ACP 历史会话浏览器"
                } else {
                    "新建 ACP 会话"
                }
            ),
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_focus))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 10 || inner.width < 30 {
        return None;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Tab switch + Close
            Constraint::Length(1), // Divider
            Constraint::Min(6),    // Body
            Constraint::Length(2), // Error + Footer buttons
        ])
        .split(inner);

    // Tab Header
    let mut tx = chunks[0].x;
    for (tab, lbl) in [(NewModalTab::New, " + 新建会话 "), (NewModalTab::History, " ⟲ 历史会话 ")] {
        let active = ns.tab == tab;
        let w = UnicodeWidthStr::width(lbl) as u16;
        let r = Rect::new(tx, chunks[0].y, w, 1);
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
        hits.push_hit(r, HitTarget::ModalNewTab(tab));
        tx += w + 1;
    }
    let close_r = Rect::new(chunks[0].right().saturating_sub(6), chunks[0].y, 6, 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " ×关闭 ",
            Style::default().fg(state.theme.text_muted).bg(state.theme.bg_surface),
        ))),
        close_r,
    );
    hits.push_hit(close_r, HitTarget::ModalClose);

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "─".repeat(chunks[1].width as usize),
            Style::default().fg(state.theme.border_subtle),
        ))),
        chunks[1],
    );

    let mut cursor: Option<(u16, u16)> = None;
    let body = chunks[2];

    if ns.tab == NewModalTab::New {
        let mut y = body.y;
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "1. 选择本地 ACP Agent (↑/↓ 选择):",
                Style::default()
                    .fg(state.theme.text_secondary)
                    .add_modifier(Modifier::BOLD),
            ))),
            Rect::new(body.x, y, body.width, 1),
        );
        y += 1;

        let agent_rows = state.agents.len().min(6);
        for (idx, a) in state.agents.iter().enumerate().take(agent_rows) {
            if y >= body.bottom().saturating_sub(4) {
                break;
            }
            let sel = idx == ns.agent_idx;
            let bg = if sel { state.theme.bg_active } else { state.theme.bg_surface };
            let inst_lbl = if a.installed { "就绪" } else { "未找到" };
            let sub_lbl = if a.allow_as_sub_agent { "" } else { " [禁子代理]" };
            let line = format!(
                " {} {} ({}) [{}{}] · {}",
                if sel { "●" } else { "○" },
                a.name,
                a.id,
                inst_lbl,
                sub_lbl,
                a.description
            );
            let r = Rect::new(body.x, y, body.width, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(&line, body.width as usize),
                    Style::default()
                        .fg(if sel {
                            state.theme.text_primary
                        } else {
                            state.theme.text_secondary
                        })
                        .bg(bg),
                )))
                .style(Style::default().bg(bg)),
                r,
            );
            hits.push_hit(r, HitTarget::ModalAgentRow(idx));
            y += 1;
        }

        y += 1;
        if y < body.bottom() {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    "2. 项目工作目录 (Tab 切换焦点 · Enter 打开目录浏览器或提交):",
                    Style::default()
                        .fg(state.theme.text_secondary)
                        .add_modifier(Modifier::BOLD),
                ))),
                Rect::new(body.x, y, body.width, 1),
            );
            y += 1;
        }
        if y < body.bottom() {
            let browse_w = 14u16;
            let cwd_w = body.width.saturating_sub(browse_w + 1);
            let cwd_r = Rect::new(body.x, y, cwd_w, 1);
            let browse_r = Rect::new(body.x + cwd_w + 1, y, browse_w, 1);
            let (vis, cur_c) = ns.cwd.single_line_view(cwd_w.saturating_sub(2) as usize);
            let cwd_bg = if ns.focus == NewModalFocus::CwdInput {
                state.theme.bg_active
            } else {
                state.theme.bg_surface
            };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    format!(" {vis}"),
                    Style::default().fg(state.theme.text_primary).bg(cwd_bg),
                )))
                .style(Style::default().bg(cwd_bg)),
                cwd_r,
            );
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    " 📁 浏览目录 ",
                    Style::default()
                        .fg(state.theme.accent)
                        .bg(state.theme.bg_surface),
                ))),
                browse_r,
            );
            hits.push_hit(browse_r, HitTarget::ModalOpenDirPicker);
            if ns.focus == NewModalFocus::CwdInput {
                cursor = Some((cwd_r.x + 1 + cur_c as u16, cwd_r.y));
            }
            y += 1;
        }

        if y < body.bottom()
            && let Some(chk) = &ns.project_check
        {
            let status_txt = if !chk.exists || !chk.is_dir {
                "⚠ 目录不存在或不可访问".to_string()
            } else if chk.collaboration_enabled {
                format!(
                    "✓ 已检测到 .agents/hub.json · 启用子代理协作 (maxDepth={}, maxFanOut={}, mode={})",
                    chk.max_depth, chk.max_fan_out, chk.sub_agent_mode
                )
            } else {
                "✓ 有效项目目录 (普通独立会话，无额外 MCP 注入)".to_string()
            };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(&status_txt, body.width as usize),
                    Style::default().fg(if !chk.exists || !chk.is_dir {
                        state.theme.status_error
                    } else if chk.collaboration_enabled {
                        state.theme.accent
                    } else {
                        state.theme.status_idle
                    }),
                ))),
                Rect::new(body.x, y, body.width, 1),
            );
            y += 1;
            if chk.exists && chk.is_dir && y < body.bottom() {
                let mut cx = body.x;
                let toggle_lbl = if ns.collab_enabled {
                    " [✓] 子代理协作:开启 "
                } else {
                    " [ ] 子代理协作:关闭 "
                };
                let mode_lbl = format!(" 模式:{} ", ns.collab_mode);
                let depth_lbl = format!(" 深度:{} ", ns.collab_max_depth);
                let fan_lbl = format!(" 并发:{} ", ns.collab_max_fan_out);
                let save_lbl = if ns.collab_saving {
                    " 保存中... "
                } else if ns.collab_dirty {
                    " 保存*.agents/hub.json "
                } else {
                    " 保存.agents/hub.json "
                };
                let chips = [
                    (
                        toggle_lbl.to_string(),
                        if ns.collab_enabled {
                            state.theme.accent
                        } else {
                            state.theme.text_secondary
                        },
                        state.theme.bg_surface,
                        HitTarget::ModalNewCollabToggle,
                    ),
                    (
                        mode_lbl,
                        state.theme.status_warn,
                        state.theme.bg_surface,
                        HitTarget::ModalNewCollabMode,
                    ),
                    (
                        depth_lbl,
                        state.theme.text_primary,
                        state.theme.bg_surface,
                        HitTarget::ModalNewCollabDepth,
                    ),
                    (
                        fan_lbl,
                        state.theme.text_primary,
                        state.theme.bg_surface,
                        HitTarget::ModalNewCollabFanOut,
                    ),
                    (
                        save_lbl.to_string(),
                        state.theme.bg_app,
                        if ns.collab_dirty {
                            state.theme.accent
                        } else {
                            state.theme.text_muted
                        },
                        HitTarget::ModalNewCollabSave,
                    ),
                ];
                for (lbl, fg, bg, target) in chips {
                    let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
                    if cx + w > body.right() {
                        break;
                    }
                    let r = Rect::new(cx, y, w, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(lbl, Style::default().fg(fg).bg(bg)))),
                        r,
                    );
                    hits.push_hit(r, target);
                    cx += w + 1;
                }
                y += 1;
                if let Some(notice) = &ns.collab_notice
                    && y < body.bottom()
                {
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            truncate_to_width(notice, body.width as usize),
                            Style::default().fg(state.theme.accent_secondary),
                        ))),
                        Rect::new(body.x, y, body.width, 1),
                    );
                }
            }
        }

        // Footer
        let footer = chunks[3];
        if let Some(err) = &ns.error {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(&format!("⚠ {err}"), footer.width as usize),
                    Style::default().fg(state.theme.status_error),
                ))),
                Rect::new(footer.x, footer.y, footer.width, 1),
            );
        }
        let submit_lbl = if ns.submitting {
            " 启动中... "
        } else {
            " ✓ 启动会话 (Enter) "
        };
        let sw = UnicodeWidthStr::width(submit_lbl) as u16;
        let sr = Rect::new(footer.right().saturating_sub(sw), footer.bottom() - 1, sw, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                submit_lbl,
                Style::default()
                    .fg(state.theme.bg_app)
                    .bg(state.theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))),
            sr,
        );
        hits.push_hit(sr, HitTarget::ModalNewSubmit);
    } else {
        // History Browser Tab
        let mut y = body.y;
        // Row 1: Agent & scope & restore mode
        let agent_name = state
            .agents
            .get(ns.agent_idx)
            .map(|a| a.name.as_str())
            .unwrap_or("Agent");
        let scope_lbl = if ns.history_scope_cwd_only {
            " 筛选:当前目录 "
        } else {
            " 筛选:全部目录 "
        };
        let mode_lbl = match ns.restore_mode {
            SessionRestoreMode::Auto => " 模式:Auto ",
            SessionRestoreMode::Load => " 模式:Load ",
            SessionRestoreMode::Resume => " 模式:Resume ",
        };
        let mut hx = body.x;
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("Agent: {agent_name}  "),
                Style::default()
                    .fg(state.theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ))),
            Rect::new(hx, y, (agent_name.len() as u16 + 10).min(body.width), 1),
        );
        hx += (UnicodeWidthStr::width(agent_name) as u16 + 9).min(body.width);
        let sw = UnicodeWidthStr::width(scope_lbl) as u16;
        if hx + sw <= body.right() {
            let sr = Rect::new(hx, y, sw, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    scope_lbl,
                    Style::default().fg(state.theme.accent).bg(state.theme.bg_surface),
                ))),
                sr,
            );
            hits.push_hit(sr, HitTarget::ModalHistoryScope);
            hx += sw + 1;
        }
        let mw = UnicodeWidthStr::width(mode_lbl) as u16;
        if hx + mw <= body.right() {
            let mr = Rect::new(hx, y, mw, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    mode_lbl,
                    Style::default().fg(state.theme.accent_secondary).bg(state.theme.bg_surface),
                ))),
                mr,
            );
            hits.push_hit(mr, HitTarget::ModalHistoryRestoreMode);
        }
        y += 1;

        // Row 2: Search + manual toggle
        if y < body.bottom() {
            let man_lbl = if ns.manual_mode { " 列表模式 " } else { " 手动ID恢复 " };
            let man_w = UnicodeWidthStr::width(man_lbl) as u16;
            let q_w = body.width.saturating_sub(man_w + 1);
            let (vis, cur_c) = ns.history_query.single_line_view(q_w.saturating_sub(4) as usize);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    if ns.history_query.is_empty() {
                        "🔍 搜索标题 / 目录 / SessionID...".to_string()
                    } else {
                        format!("🔍 {vis}")
                    },
                    Style::default()
                        .fg(if ns.history_query.is_empty() {
                            state.theme.text_muted
                        } else {
                            state.theme.text_primary
                        })
                        .bg(state.theme.bg_surface),
                )))
                .style(Style::default().bg(state.theme.bg_surface)),
                Rect::new(body.x, y, q_w, 1),
            );
            let mr = Rect::new(body.x + q_w + 1, y, man_w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    man_lbl,
                    Style::default().fg(state.theme.text_secondary).bg(state.theme.bg_surface),
                ))),
                mr,
            );
            hits.push_hit(mr, HitTarget::ModalHistoryManualToggle);
            if ns.focus == NewModalFocus::HistoryQuery {
                cursor = Some((body.x + 3 + cur_c as u16, y));
            }
            y += 1;
        }

        let list_area = Rect::new(body.x, y, body.width, body.bottom().saturating_sub(y));
        if ns.manual_mode {
            let (vis, cur_c) = ns.manual_session_id.single_line_view(list_area.width.saturating_sub(2) as usize);
            frame.render_widget(
                Paragraph::new(vec![
                    Line::default(),
                    Line::from(Span::styled(
                        "手动输入 ACP Session ID (按 Enter 恢复):",
                        Style::default().fg(state.theme.text_secondary),
                    )),
                    Line::from(Span::styled(
                        format!(" {vis}"),
                        Style::default().fg(state.theme.text_primary).bg(state.theme.bg_surface),
                    )),
                ]),
                list_area,
            );
            if list_area.height >= 3 {
                cursor = Some((list_area.x + 1 + cur_c as u16, list_area.y + 2));
            }
        } else if ns.history_loading {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    "正在通过 ACP session/list 查询历史会话...",
                    Style::default().fg(state.theme.text_muted),
                ))),
                list_area,
            );
        } else {
            let q = ns.history_query.as_str().trim().to_ascii_lowercase();
            let filtered: Vec<(usize, &_)> = ns
                .history_items
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    q.is_empty()
                        || item.title.as_deref().is_some_and(|t| t.to_ascii_lowercase().contains(&q))
                        || item.cwd.to_string_lossy().to_ascii_lowercase().contains(&q)
                        || item.session_id.to_ascii_lowercase().contains(&q)
                })
                .collect();

            if filtered.is_empty() {
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        "暂无历史会话记录",
                        Style::default().fg(state.theme.text_muted),
                    ))),
                    list_area,
                );
            } else {
                let vh = list_area.height as usize;
                let sel = ns.history_selected_idx.min(filtered.len().saturating_sub(1));
                let start = sel.saturating_sub(vh.saturating_sub(1));
                for (row_off, (orig_idx, item)) in filtered.iter().skip(start).take(vh).enumerate() {
                    let active = *orig_idx == filtered[sel].0;
                    let bg = if active {
                        state.theme.bg_active
                    } else {
                        state.theme.bg_panel
                    };
                    let title = item.title.as_deref().unwrap_or("(无标题)");
                    let r = Rect::new(list_area.x, list_area.y + row_off as u16, list_area.width, 1);
                    let del_w = if ns.confirm_delete_id.as_deref() == Some(&item.session_id) {
                        8u16
                    } else {
                        5u16
                    };
                    let info_w = r.width.saturating_sub(del_w + 1);
                    let text = format!(
                        "{} {} · {}",
                        if active { "▸" } else { " " },
                        title,
                        item.cwd.display()
                    );
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            truncate_to_width(&text, info_w as usize),
                            Style::default().fg(state.theme.text_primary).bg(bg),
                        )))
                        .style(Style::default().bg(bg)),
                        Rect::new(r.x, r.y, info_w, 1),
                    );
                    hits.push_hit(
                        Rect::new(r.x, r.y, info_w, 1),
                        HitTarget::ModalHistoryItem(*orig_idx),
                    );

                    let del_lbl = if ns.confirm_delete_id.as_deref() == Some(&item.session_id) {
                        " 确认删 "
                    } else {
                        " 删 "
                    };
                    let dr = Rect::new(r.x + info_w + 1, r.y, del_w.min(r.width.saturating_sub(info_w + 1)), 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            del_lbl,
                            Style::default()
                                .fg(state.theme.status_error)
                                .bg(state.theme.bg_surface),
                        ))),
                        dr,
                    );
                    hits.push_hit(dr, HitTarget::ModalHistoryDelete(*orig_idx));
                }
            }
        }

        let footer = chunks[3];
        if let Some(err) = ns.history_error.as_ref().or(ns.error.as_ref()) {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(&format!("⚠ {err}"), footer.width as usize),
                    Style::default().fg(state.theme.status_error),
                ))),
                Rect::new(footer.x, footer.y, footer.width, 1),
            );
        }
        if ns.history_next_cursor.is_some() {
            let lr = Rect::new(footer.right().saturating_sub(12), footer.bottom() - 1, 12, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    " 加载更多... ",
                    Style::default().fg(state.theme.accent).bg(state.theme.bg_surface),
                ))),
                lr,
            );
            hits.push_hit(lr, HitTarget::ModalHistoryLoadMore);
        }
    }

    cursor
}

fn render_directory_picker(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    dp: &DirectoryPickerState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let rect = centered_rect(area, 86, 84, 98, 34);
    clear_modal_rect(frame, rect, hits);
    let block = Block::default()
        .title(Line::from(Span::styled(
            " 选择项目工作目录 (↑/↓ 选择 · Enter 进入 · Space/Ctrl+Enter 确认此目录 · Esc 返回) ",
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_focus))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 8 || inner.width < 28 {
        return None;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // path toolbar
            Constraint::Length(1), // filter / mkdir bar
            Constraint::Min(4),    // roots + entries
            Constraint::Length(1), // footer confirm
        ])
        .split(inner);

    let mut cursor: Option<(u16, u16)> = None;

    // Toolbar
    let up_r = Rect::new(chunks[0].x, chunks[0].y, 8, 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " ↑ 上级 ",
            Style::default().fg(state.theme.text_primary).bg(state.theme.bg_surface),
        ))),
        up_r,
    );
    hits.push_hit(up_r, HitTarget::ModalDirParent);

    let path_jump_lbl = " 跳转 ";
    let pjw = UnicodeWidthStr::width(path_jump_lbl) as u16;
    let pjr = Rect::new(chunks[0].right().saturating_sub(pjw), chunks[0].y, pjw, 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            path_jump_lbl,
            Style::default().fg(state.theme.accent).bg(state.theme.bg_surface),
        ))),
        pjr,
    );
    hits.push_hit(pjr, HitTarget::ModalDirPathEditToggle);

    let path_area = Rect::new(
        chunks[0].x + 9,
        chunks[0].y,
        chunks[0].width.saturating_sub(10 + pjw),
        1,
    );
    if dp.editing_path {
        let (vis, cur_c) = dp.path_jump.single_line_view(path_area.width as usize);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                vis,
                Style::default().fg(state.theme.text_primary).bg(state.theme.bg_active),
            )))
            .style(Style::default().bg(state.theme.bg_active)),
            path_area,
        );
        cursor = Some((path_area.x + cur_c as u16, path_area.y));
    } else {
        let cur_p = dp
            .browse
            .as_ref()
            .map(|b| b.current_path.display().to_string())
            .unwrap_or_else(|| "...".to_string());
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&cur_p, path_area.width as usize),
                Style::default().fg(state.theme.text_primary).bg(state.theme.bg_surface),
            )))
            .style(Style::default().bg(state.theme.bg_surface)),
            path_area,
        );
    }

    // Filter + toggles
    let mut rx = chunks[1].right();
    for (lbl, target) in [
        (" +新建文件夹 ", HitTarget::ModalDirMkdirToggle),
        (
            if dp.show_hidden { " 隐藏目录:开 " } else { " 隐藏目录:关 " },
            HitTarget::ModalDirShowHidden,
        ),
    ] {
        let w = UnicodeWidthStr::width(lbl) as u16;
        if rx > chunks[1].x + w + 10 {
            rx -= w;
            let r = Rect::new(rx, chunks[1].y, w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    lbl,
                    Style::default().fg(state.theme.text_secondary).bg(state.theme.bg_surface),
                ))),
                r,
            );
            hits.push_hit(r, target);
            rx = rx.saturating_sub(1);
        }
    }
    let filter_r = Rect::new(chunks[1].x, chunks[1].y, rx.saturating_sub(chunks[1].x), 1);
    if dp.creating_folder {
        let (vis, cur_c) = dp
            .new_folder_name
            .single_line_view(filter_r.width.saturating_sub(10) as usize);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("新建文件夹: ", Style::default().fg(state.theme.accent)),
                Span::styled(vis, Style::default().fg(state.theme.text_primary)),
            ]))
            .style(Style::default().bg(state.theme.bg_active)),
            filter_r,
        );
        cursor = Some((filter_r.x + 10 + cur_c as u16, filter_r.y));
    } else {
        let (vis, cur_c) = dp.filter.single_line_view(filter_r.width.saturating_sub(4) as usize);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                if dp.filter.is_empty() {
                    "🔍 筛选子目录...".to_string()
                } else {
                    format!("🔍 {vis}")
                },
                Style::default()
                    .fg(if dp.filter.is_empty() {
                        state.theme.text_muted
                    } else {
                        state.theme.text_primary
                    })
                    .bg(state.theme.bg_surface),
            )))
            .style(Style::default().bg(state.theme.bg_surface)),
            filter_r,
        );
        if dp.focus == DirPickerFocus::Filter {
            cursor = Some((filter_r.x + 3 + cur_c as u16, filter_r.y));
        }
    }

    // Body: Left roots + Right entries
    let body_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(22), Constraint::Min(16)])
        .split(chunks[2]);

    if let Some(browse) = &dp.browse {
        for (i, root) in browse.roots.iter().take(body_cols[0].height as usize).enumerate() {
            let r = Rect::new(body_cols[0].x, body_cols[0].y + i as u16, body_cols[0].width, 1);
            let active = dp.focus == DirPickerFocus::Roots && dp.root_idx == i;
            let bg = if active { state.theme.bg_active } else { state.theme.bg_panel };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(&format!(" 📁 {}", root.name), r.width as usize),
                    Style::default().fg(state.theme.text_secondary).bg(bg),
                )))
                .style(Style::default().bg(bg)),
                r,
            );
            hits.push_hit(r, HitTarget::ModalDirRoot(i));
        }

        let q = dp.filter.as_str().trim().to_ascii_lowercase();
        let filtered: Vec<(usize, &_)> = browse
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| q.is_empty() || e.name.to_ascii_lowercase().contains(&q))
            .collect();

        if filtered.is_empty() {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    " (无匹配子文件夹，可点击右下角「选择此目录」)",
                    Style::default().fg(state.theme.text_muted),
                ))),
                body_cols[1],
            );
        } else {
            let vh = body_cols[1].height as usize;
            let sel = dp.entry_idx.min(filtered.len().saturating_sub(1));
            let start = sel.saturating_sub(vh.saturating_sub(1));
            for (row_off, (orig_idx, entry)) in filtered.iter().skip(start).take(vh).enumerate() {
                let active = dp.focus == DirPickerFocus::Entries && *orig_idx == filtered[sel].0;
                let bg = if active { state.theme.bg_active } else { state.theme.bg_panel };
                let r = Rect::new(body_cols[1].x, body_cols[1].y + row_off as u16, body_cols[1].width, 1);
                let mut tags = String::new();
                if entry.has_hub_config {
                    tags.push_str(" [协作]");
                }
                if entry.is_git_repo {
                    tags.push_str(" [git]");
                }
                frame.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(
                            if active { " ▸ 📁 " } else { "   📁 " },
                            Style::default().fg(state.theme.accent).bg(bg),
                        ),
                        Span::styled(
                            truncate_to_width(
                                &format!("{}{}", entry.name, tags),
                                r.width.saturating_sub(7) as usize,
                            ),
                            Style::default().fg(state.theme.text_primary).bg(bg),
                        ),
                    ]))
                    .style(Style::default().bg(bg)),
                    r,
                );
                hits.push_hit(r, HitTarget::ModalDirEntry(*orig_idx));
            }
        }
    } else if let Some(err) = &dp.error {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                err.clone(),
                Style::default().fg(state.theme.status_error),
            ))),
            body_cols[1],
        );
    } else {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "正在读取目录...",
                Style::default().fg(state.theme.text_muted),
            ))),
            body_cols[1],
        );
    }

    // Footer
    let confirm_lbl = " ✓ 选择此目录 ";
    let cw = UnicodeWidthStr::width(confirm_lbl) as u16;
    let cr = Rect::new(chunks[3].right().saturating_sub(cw), chunks[3].y, cw, 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            confirm_lbl,
            Style::default()
                .fg(state.theme.bg_app)
                .bg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        ))),
        cr,
    );
    hits.push_hit(cr, HitTarget::ModalDirConfirm);

    cursor
}

fn render_approval_center(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    ac: &ApprovalCenterState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let rect = centered_rect(area, 82, 80, 96, 32);
    clear_modal_rect(frame, rect, hits);
    let total = state.total_pending_count();
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(" 跨会话全局审批与交互中心 ({total} 项) · Esc 关闭 "),
            Style::default()
                .fg(state.theme.status_warn)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_warn))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 4 || inner.width < 20 {
        return None;
    }

    let elicits = state.all_pending_elicitations();
    let perms = state.all_pending_permissions();

    if total == 0 {
        frame.render_widget(
            Paragraph::new(vec![
                Line::default(),
                Line::from(Span::styled(
                    "  ✓ 当前没有任何挂起的审批或信息采集请求",
                    Style::default()
                        .fg(state.theme.status_idle)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    "  当任何 Agent 或子代理发起权限请求或 Elicitation 时将集中显示在此处。",
                    Style::default().fg(state.theme.text_muted),
                )),
            ]),
            inner,
        );
        return None;
    }

    let mut y = inner.y;
    let total_items = elicits.len() + perms.len();
    let sel = ac.selected_idx.min(total_items.saturating_sub(1));

    for (idx, (tab_id, req)) in elicits.iter().enumerate() {
        if y + 3 > inner.bottom() {
            break;
        }
        let active = idx == sel;
        let bg = if active { state.theme.bg_active } else { state.theme.bg_surface };
        let sess_name = state
            .sessions
            .get(tab_id)
            .map(|s| s.agent_name.as_str())
            .unwrap_or(tab_id);
        let r1 = Rect::new(inner.x, y, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    format!(" ◆ [{sess_name}] Elicitation ({}) ", req.mode),
                    Style::default()
                        .fg(state.theme.status_elicit)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    truncate_to_width(&sanitize_terminal_text(&req.message), inner.width.saturating_sub(32) as usize),
                    Style::default().fg(state.theme.text_primary).bg(bg),
                ),
            ]))
            .style(Style::default().bg(bg)),
            r1,
        );
        hits.push_hit(r1, HitTarget::ModalApprovalItem(idx));
        y += 1;

        let r2 = Rect::new(inner.x, y, inner.width, 1);
        let mut bx = r2.x + 2;
        for (lbl, target) in [
            (" 跳转主屏 ", HitTarget::ModalApprovalJumpPrimary(tab_id.clone())),
            (" 分屏查看 ", HitTarget::ModalApprovalOpenSplit(tab_id.clone())),
            (" 拒绝 ", HitTarget::ModalApprovalElicitDecline(req.request_id.clone())),
            (" 取消 ", HitTarget::ModalApprovalElicitCancel(req.request_id.clone())),
        ] {
            let w = UnicodeWidthStr::width(lbl) as u16;
            if bx + w > r2.right() {
                break;
            }
            let br = Rect::new(bx, r2.y, w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    lbl,
                    Style::default().fg(state.theme.text_primary).bg(state.theme.bg_panel),
                ))),
                br,
            );
            hits.push_hit(br, target);
            bx += w + 1;
        }
        if req.mode == "url"
            && let Some(url) = &req.url
        {
            let lbl = " 🌐打开URL ";
            let w = UnicodeWidthStr::width(lbl) as u16;
            if bx + w <= r2.right() {
                let br = Rect::new(bx, r2.y, w, 1);
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        lbl,
                        Style::default().fg(state.theme.bg_app).bg(state.theme.accent),
                    ))),
                    br,
                );
                hits.push_hit(br, HitTarget::ModalApprovalElicitOpenUrl(url.clone()));
            }
        }
        y += 2;
    }

    for (p_idx, (tab_id, req)) in perms.iter().enumerate() {
        let idx = elicits.len() + p_idx;
        if y + 3 > inner.bottom() {
            break;
        }
        let active = idx == sel;
        let bg = if active { state.theme.bg_active } else { state.theme.bg_surface };
        let sess_name = state
            .sessions
            .get(tab_id)
            .map(|s| s.agent_name.as_str())
            .unwrap_or(tab_id);
        let r1 = Rect::new(inner.x, y, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    format!(" ⚠ [{sess_name}] "),
                    Style::default()
                        .fg(state.theme.status_warn)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    truncate_to_width(&req.title(), inner.width.saturating_sub(24) as usize),
                    Style::default().fg(state.theme.text_primary).bg(bg),
                ),
                if req.is_read_only_subagent {
                    Span::styled(" [只读子代理]", Style::default().fg(state.theme.status_error).bg(bg))
                } else {
                    Span::raw("")
                },
            ]))
            .style(Style::default().bg(bg)),
            r1,
        );
        hits.push_hit(r1, HitTarget::ModalApprovalItem(idx));
        y += 1;

        let r2 = Rect::new(inner.x, y, inner.width, 1);
        let mut bx = r2.x + 2;
        for (oidx, opt) in req.options.iter().enumerate() {
            let lbl = format!(" {} ", opt.name);
            let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
            if bx + w > r2.right() {
                break;
            }
            let obg = if active && ac.selected_option_idx == oidx {
                state.theme.accent
            } else if opt.kind.starts_with("allow") {
                state.theme.status_idle
            } else if opt.kind.starts_with("reject") {
                state.theme.status_error
            } else {
                state.theme.bg_panel
            };
            let br = Rect::new(bx, r2.y, w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    lbl,
                    Style::default().fg(state.theme.bg_app).bg(obg),
                ))),
                br,
            );
            hits.push_hit(
                br,
                HitTarget::ModalApprovalOption {
                    request_id: req.request_id.clone(),
                    option_id: opt.option_id.clone(),
                },
            );
            bx += w + 1;
        }
        for (lbl, target) in [
            (" 取消 ", HitTarget::ModalApprovalPermCancel { request_id: req.request_id.clone() }),
            (" 跳转 ", HitTarget::ModalApprovalJumpPrimary(tab_id.clone())),
            (" 分屏 ", HitTarget::ModalApprovalOpenSplit(tab_id.clone())),
        ] {
            let w = UnicodeWidthStr::width(lbl) as u16;
            if bx + w > r2.right() {
                break;
            }
            let br = Rect::new(bx, r2.y, w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    lbl,
                    Style::default().fg(state.theme.text_secondary).bg(state.theme.bg_panel),
                ))),
                br,
            );
            hits.push_hit(br, target);
            bx += w + 1;
        }
        y += 2;
    }

    None
}

fn render_agents_config(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    ag: &AgentsConfigModalState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let rect = centered_rect(area, 86, 86, 98, 35);
    clear_modal_rect(frame, rect, hits);
    let block = Block::default()
        .title(Line::from(Span::styled(
            " Agents 配置管理 (~/.hmux/agents.json) · Tab 切换 · Ctrl+T 测试额度 · Ctrl+S 保存 · Esc 关闭 ",
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_focus))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 10 || inner.width < 36 {
        return None;
    }

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(24), Constraint::Min(20)])
        .split(inner);

    // Left list
    let new_r = Rect::new(cols[0].x, cols[0].y, cols[0].width.saturating_sub(1), 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " + 添加新 Agent ",
            Style::default()
                .fg(state.theme.bg_app)
                .bg(if ag.creating {
                    state.theme.accent
                } else {
                    state.theme.accent_secondary
                }),
        ))),
        new_r,
    );
    hits.push_hit(new_r, HitTarget::ModalAgentConfigNew);

    for (idx, a) in state.agents.iter().enumerate() {
        let y = cols[0].y + 2 + idx as u16;
        if y >= cols[0].bottom() {
            break;
        }
        let active = !ag.creating && ag.selected_list_idx == idx;
        let bg = if active { state.theme.bg_active } else { state.theme.bg_panel };
        let r = Rect::new(cols[0].x, y, cols[0].width.saturating_sub(1), 1);
        let mark = if a.installed { "●" } else { "○" };
        let sub_tag = if a.allow_as_sub_agent { "" } else { " [禁子代理]" };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!(" {mark} {}{sub_tag}", a.name), r.width as usize),
                Style::default().fg(state.theme.text_primary).bg(bg),
            )))
            .style(Style::default().bg(bg)),
            r,
        );
        hits.push_hit(r, HitTarget::ModalAgentConfigRow(idx));
    }

    // Right Form
    let form_r = cols[1];
    let mut cursor: Option<(u16, u16)> = None;
    let fields: [(&str, AgentModalFocus, &crate::tui::readline::TextBuffer); 14] = [
        ("Agent ID", AgentModalFocus::Id, &ag.id),
        ("显示名称", AgentModalFocus::Name, &ag.name),
        ("描述", AgentModalFocus::Description, &ag.description),
        ("Command", AgentModalFocus::Command, &ag.command),
        ("Args", AgentModalFocus::Args, &ag.args),
        ("Context", AgentModalFocus::ContextWindow, &ag.context_window),
        ("只读Mode", AgentModalFocus::ReadOnlyMode, &ag.read_only_mode),
        ("读写Mode", AgentModalFocus::ReadWriteMode, &ag.read_write_mode),
        ("子默认模型", AgentModalFocus::SubDefaultModel, &ag.sub_default_model),
        ("子模型白名单", AgentModalFocus::SubAllowedModels, &ag.sub_allowed_models),
        ("额度命令", AgentModalFocus::QuotaCommand, &ag.quota_command),
        ("额度Args", AgentModalFocus::QuotaArgs, &ag.quota_args),
        ("额度超时ms", AgentModalFocus::QuotaTimeout, &ag.quota_timeout),
        ("缓存TTL秒", AgentModalFocus::QuotaCacheTtl, &ag.quota_cache_ttl),
    ];

    let mut cur_y = form_r.y;
    for (label, fkind, buf) in fields.iter() {
        if cur_y >= form_r.bottom().saturating_sub(4) {
            break;
        }
        let active = ag.focus == *fkind;
        let bg = if active { state.theme.bg_active } else { state.theme.bg_surface };
        let lw = 13u16;
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("{label}:"),
                Style::default().fg(state.theme.text_secondary),
            ))),
            Rect::new(form_r.x, cur_y, lw, 1),
        );
        let vw = form_r.width.saturating_sub(lw + 1);
        let (vis, cur_c) = buf.single_line_view(vw.saturating_sub(2) as usize);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!(" {vis}"),
                Style::default().fg(state.theme.text_primary).bg(bg),
            )))
            .style(Style::default().bg(bg)),
            Rect::new(form_r.x + lw, cur_y, vw, 1),
        );
        if active {
            cursor = Some((form_r.x + lw + 1 + cur_c as u16, cur_y));
        }
        cur_y += 1;
    }

    if cur_y < form_r.bottom().saturating_sub(3) {
        let active = ag.focus == AgentModalFocus::AllowAsSubAgent;
        let bg = if active { state.theme.bg_active } else { state.theme.bg_surface };
        let mark = if ag.allow_as_sub_agent { "✓" } else { " " };
        let sub_r = Rect::new(form_r.x, cur_y, form_r.width, 1);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("子代理权限: ", Style::default().fg(state.theme.text_secondary)),
                Span::styled(
                    format!(" [{mark}] 允许被其他 Agent 作为 Sub-Agent 调用 "),
                    Style::default()
                        .fg(if ag.allow_as_sub_agent {
                            state.theme.accent
                        } else {
                            state.theme.status_warn
                        })
                        .bg(bg),
                ),
            ])),
            sub_r,
        );
        hits.push_hit(sub_r, HitTarget::ModalAgentConfigAllowSubToggle);
        cur_y += 1;
    }

    if ag.is_current_antigravity() && cur_y < form_r.bottom().saturating_sub(2) {
        let warn = if ag.allow_as_sub_agent {
            "⚠ 注意: 您已手动启用 Antigravity 作为子代理，请确认符合相关平台用户协议。"
        } else {
            "⚠ 合规提示: Antigravity (agy) 默认禁止作为 Sub-Agent，仅推荐作为主会话使用。"
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(warn, form_r.width as usize),
                Style::default().fg(state.theme.status_warn),
            ))),
            Rect::new(form_r.x, cur_y, form_r.width, 1),
        );
        cur_y += 1;
    }

    // Env field
    let env_y = cur_y + 1;
    if env_y + 2 < form_r.bottom() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "环境变量 Env (每行 KEY=VALUE):",
                Style::default().fg(state.theme.text_secondary),
            ))),
            Rect::new(form_r.x, env_y, form_r.width, 1),
        );
        let active = ag.focus == AgentModalFocus::EnvText;
        let bg = if active { state.theme.bg_active } else { state.theme.bg_surface };
        let (vlines, (er, ec)) = ag.env_lines.visual_lines(form_r.width.saturating_sub(2) as usize);
        let eh = (form_r.bottom().saturating_sub(env_y + 3)).clamp(2, 4);
        let er_rect = Rect::new(form_r.x, env_y + 1, form_r.width, eh);
        let shown: Vec<Line<'static>> = vlines
            .iter()
            .take(eh as usize)
            .map(|l| Line::from(Span::styled(format!(" {l}"), Style::default().fg(state.theme.text_primary).bg(bg))))
            .collect();
        frame.render_widget(Paragraph::new(shown).style(Style::default().bg(bg)), er_rect);
        if active && er < eh as usize {
            cursor = Some((er_rect.x + 1 + ec as u16, er_rect.y + er as u16));
        }
    }

    // Notice/error + Quota test preview + Save/Test/Delete buttons
    let footer_y = form_r.bottom().saturating_sub(1);
    if let Some(err) = &ag.error {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!("⚠ {err}"), form_r.width as usize),
                Style::default().fg(state.theme.status_error),
            ))),
            Rect::new(form_r.x, footer_y.saturating_sub(1), form_r.width, 1),
        );
    } else if let Some(qerr) = &ag.quota_test_error {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!("⚠ 额度测试失败: {qerr}"), form_r.width as usize),
                Style::default().fg(state.theme.status_error),
            ))),
            Rect::new(form_r.x, footer_y.saturating_sub(1), form_r.width, 1),
        );
    } else if let Some(qres) = &ag.quota_test_result {
        let detail = qres
            .error
            .as_deref()
            .or(qres.summary.as_deref())
            .or(qres.message.as_deref())
            .unwrap_or("ok");
        let ms = qres
            .duration_ms
            .map(|d| format!(" ({d}ms)"))
            .unwrap_or_default();
        let color = match qres.status {
            QuotaStatus::Ok => state.theme.status_idle,
            QuotaStatus::Warning | QuotaStatus::AuthRequired => state.theme.status_warn,
            QuotaStatus::Exhausted | QuotaStatus::Error => state.theme.status_error,
            QuotaStatus::Unconfigured => state.theme.text_muted,
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(
                    &format!("额度测试 [{:?}]{ms}: {detail}", qres.status),
                    form_r.width as usize,
                ),
                Style::default().fg(color),
            ))),
            Rect::new(form_r.x, footer_y.saturating_sub(1), form_r.width, 1),
        );
    } else if let Some(notice) = &ag.notice {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!("✓ {notice}"), form_r.width as usize),
                Style::default().fg(state.theme.status_idle),
            ))),
            Rect::new(form_r.x, footer_y.saturating_sub(1), form_r.width, 1),
        );
    }

    let save_lbl = " ✓ 保存配置 ";
    let sw = UnicodeWidthStr::width(save_lbl) as u16;
    let save_r = Rect::new(form_r.right().saturating_sub(sw), footer_y, sw, 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            save_lbl,
            Style::default()
                .fg(state.theme.bg_app)
                .bg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        ))),
        save_r,
    );
    hits.push_hit(save_r, HitTarget::ModalAgentConfigSave);

    let test_lbl = if ag.testing_quota {
        " 测试额度中... "
    } else {
        " 测试额度(^T) "
    };
    let tw = UnicodeWidthStr::width(test_lbl) as u16;
    let mut left_anchor = save_r.x;
    if left_anchor > form_r.x + tw + 1 {
        left_anchor -= tw + 1;
        let test_r = Rect::new(left_anchor, footer_y, tw, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                test_lbl,
                Style::default()
                    .fg(state.theme.accent)
                    .bg(state.theme.bg_surface),
            ))),
            test_r,
        );
        hits.push_hit(test_r, HitTarget::ModalAgentConfigTestQuota);
    }

    if !ag.creating {
        let del_lbl = if ag.confirm_delete { " 确认删除 " } else { " 删除 " };
        let dw = UnicodeWidthStr::width(del_lbl) as u16;
        if left_anchor > form_r.x + dw + 1 {
            let del_r = Rect::new(left_anchor - dw - 1, footer_y, dw, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    del_lbl,
                    Style::default()
                        .fg(state.theme.bg_app)
                        .bg(state.theme.status_error),
                ))),
                del_r,
            );
            hits.push_hit(del_r, HitTarget::ModalAgentConfigDelete);
        }
    }

    cursor
}

fn format_tui_reset_countdown(resets_at_ms: Option<u64>, resets_at: Option<&str>) -> Option<String> {
    if let Some(target) = resets_at_ms {
        let now = now_millis();
        if target <= now {
            return Some("即将重置".to_string());
        }
        let secs = (target - now) / 1000;
        let days = secs / 86_400;
        let hours = (secs % 86_400) / 3600;
        let mins = (secs % 3600) / 60;
        return Some(if days > 0 {
            format!("{days}d{hours}h后重置")
        } else if hours > 0 {
            format!("{hours}h{mins}m后重置")
        } else if mins > 0 {
            format!("{mins}m后重置")
        } else {
            format!("{secs}s后重置")
        });
    }
    resets_at.map(|s| format!("重置:{s}"))
}

fn render_quota_bar(percent: f64, width: usize) -> String {
    let clamped = percent.clamp(0.0, 100.0);
    let filled = ((clamped / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    format!(
        "[{}{}]",
        "█".repeat(filled),
        "░".repeat(width.saturating_sub(filled))
    )
}

fn render_quota_overview(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    qm: &QuotaOverviewModalState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let rect = centered_rect(area, 82, 80, 96, 28);
    clear_modal_rect(frame, rect, hits);
    let title = if qm.loading {
        " Agent 额度总览 (刷新中...) · j/k 选择 · r 刷新当前 · R 全部刷新 · e 编辑 · Esc 关闭 "
    } else {
        " Agent 额度总览 · j/k 选择 · r 刷新当前 · R 全部刷新 · e 编辑 · Esc 关闭 "
    };
    let block = Block::default()
        .title(Line::from(Span::styled(
            title,
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_focus))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 6 || inner.width < 32 {
        return None;
    }

    // Top action bar
    let refresh_all_lbl = if qm.loading { " ↻ 刷新中... " } else { " ↻ 全部刷新(R) " };
    let rw = UnicodeWidthStr::width(refresh_all_lbl) as u16;
    let refresh_r = Rect::new(inner.right().saturating_sub(rw), inner.y, rw, 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            refresh_all_lbl,
            Style::default()
                .fg(state.theme.bg_app)
                .bg(state.theme.accent),
        ))),
        refresh_r,
    );
    hits.push_hit(refresh_r, HitTarget::ModalQuotaRefreshAll);

    let configured_count = state.agents.iter().filter(|a| a.quota.is_some() || a.quota_configured).count();
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_to_width(
                &format!(
                    "已配置额度命令: {configured_count}/{} Agents（按需查询 + TTL 缓存）",
                    state.agents.len()
                ),
                inner.width.saturating_sub(rw + 2) as usize,
            ),
            Style::default().fg(state.theme.text_muted),
        ))),
        Rect::new(inner.x, inner.y, inner.width.saturating_sub(rw + 1), 1),
    );

    let mut cur_y = inner.y + 2;
    let max_y = inner.bottom().saturating_sub(1);

    if let Some(err) = &qm.error {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!("⚠ {err}"), inner.width as usize),
                Style::default().fg(state.theme.status_error),
            ))),
            Rect::new(inner.x, cur_y, inner.width, 1),
        );
        cur_y += 1;
    }

    if state.agents.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "尚未在 ~/.hmux/agents.json 中配置任何 Agent。",
                Style::default().fg(state.theme.text_muted),
            ))),
            Rect::new(inner.x, cur_y, inner.width, 1),
        );
        return None;
    }

    for (idx, agent) in state.agents.iter().enumerate() {
        if cur_y >= max_y {
            break;
        }
        let selected = qm.selected_idx == idx;
        let bg = if selected {
            state.theme.bg_active
        } else {
            state.theme.bg_surface
        };
        let snap = state.quotas_by_agent.get(&agent.id);
        let status = snap
            .map(|s| s.status)
            .unwrap_or_else(|| {
                if agent.quota.is_some() || agent.quota_configured {
                    QuotaStatus::Ok
                } else {
                    QuotaStatus::Unconfigured
                }
            });
        let (badge, badge_color) = match status {
            QuotaStatus::Ok => ("●正常", state.theme.status_idle),
            QuotaStatus::Warning => ("▲偏低", state.theme.status_warn),
            QuotaStatus::Exhausted => ("✕耗尽", state.theme.status_error),
            QuotaStatus::AuthRequired => ("🔑需登录", state.theme.status_warn),
            QuotaStatus::Error => ("!失败", state.theme.status_error),
            QuotaStatus::Unconfigured => ("○未配置", state.theme.text_muted),
        };
        let is_refreshing = qm.refreshing_ids.contains(&agent.id);
        let mut meta = String::new();
        if let Some(s) = snap {
            if let Some(plan) = &s.plan {
                meta.push_str(&format!(" · {plan}"));
            }
            if s.stale {
                meta.push_str(" · [Stale]");
            } else if s.cached {
                meta.push_str(" · [缓存]");
            }
        }
        if is_refreshing {
            meta.push_str(" · 刷新中...");
        }

        let row_r = Rect::new(inner.x, cur_y, inner.width, 1);
        let edit_lbl = " [配置] ";
        let ref_lbl = " [刷新] ";
        let ew = UnicodeWidthStr::width(edit_lbl) as u16;
        let rfw = UnicodeWidthStr::width(ref_lbl) as u16;
        let title_w = inner.width.saturating_sub(ew + rfw + 2);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    if selected { "▸ " } else { "  " },
                    Style::default().fg(state.theme.accent).bg(bg),
                ),
                Span::styled(
                    truncate_to_width(
                        &format!("{} ({}) ", agent.name, agent.id),
                        title_w.saturating_sub(14) as usize,
                    ),
                    Style::default()
                        .fg(state.theme.text_primary)
                        .bg(bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(badge, Style::default().fg(badge_color).bg(bg)),
                Span::styled(
                    truncate_to_width(&meta, title_w as usize),
                    Style::default().fg(state.theme.text_muted).bg(bg),
                ),
            ]))
            .style(Style::default().bg(bg)),
            row_r,
        );
        hits.push_hit(
            Rect::new(inner.x, cur_y, title_w, 1),
            HitTarget::ModalQuotaRow(idx),
        );
        if inner.width > ew + rfw + 2 {
            let ref_r = Rect::new(inner.right() - ew - rfw - 1, cur_y, rfw, 1);
            let edit_r = Rect::new(inner.right() - ew, cur_y, ew, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    ref_lbl,
                    Style::default().fg(state.theme.accent).bg(bg),
                ))),
                ref_r,
            );
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    edit_lbl,
                    Style::default().fg(state.theme.text_secondary).bg(bg),
                ))),
                edit_r,
            );
            hits.push_hit(ref_r, HitTarget::ModalQuotaRefreshAgent(agent.id.clone()));
            hits.push_hit(edit_r, HitTarget::ModalQuotaEditAgent(agent.id.clone()));
        }
        cur_y += 1;

        if let Some(s) = snap {
            for b in s.buckets.iter().take(3) {
                if cur_y >= max_y {
                    break;
                }
                let is_used = b.display_mode == QuotaDisplayMode::Used;
                let bar = if is_used {
                    b.used_percent
                        .map(|p| format!("{} {:>5.1}% 已用", render_quota_bar(p, 10), p))
                        .unwrap_or_default()
                } else {
                    b.remaining_percent
                        .map(|p| format!("{} {:>5.1}%", render_quota_bar(p, 10), p))
                        .unwrap_or_default()
                };
                let mut extra_txt = String::new();
                if b.unit.to_ascii_lowercase() != "percent" {
                    let amount = if is_used { b.used } else { b.remaining };
                    if let (Some(val), Some(lim)) = (amount, b.limit) {
                        extra_txt.push_str(&format!(" ({val:.0}/{lim:.0} {})", b.unit));
                    }
                }
                if !b.models.is_empty() {
                    extra_txt.push_str(&format!(" [{}]", b.models.join(",")));
                }
                if let Some(cd) = format_tui_reset_countdown(b.resets_at_ms, b.resets_at.as_deref()) {
                    extra_txt.push_str(&format!(" · {cd}"));
                }
                let rem_pct = b
                    .remaining_percent
                    .or_else(|| b.used_percent.map(|u| (100.0 - u).clamp(0.0, 100.0)));
                let bar_color = match rem_pct {
                    Some(p) if p <= 0.0 => state.theme.status_error,
                    Some(p) if p <= 20.0 => state.theme.status_warn,
                    _ => state.theme.status_idle,
                };
                frame.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(
                            format!("    {:<14} ", truncate_to_width(&b.label, 14)),
                            Style::default().fg(state.theme.text_secondary),
                        ),
                        Span::styled(bar, Style::default().fg(bar_color)),
                        Span::styled(
                            truncate_to_width(&extra_txt, inner.width.saturating_sub(36) as usize),
                            Style::default().fg(state.theme.text_muted),
                        ),
                    ])),
                    Rect::new(inner.x, cur_y, inner.width, 1),
                );
                cur_y += 1;
            }
            if let Some(err) = &s.error
                && cur_y < max_y
            {
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        truncate_to_width(&format!("    ⚠ {err}"), inner.width as usize),
                        Style::default().fg(state.theme.status_error),
                    ))),
                    Rect::new(inner.x, cur_y, inner.width, 1),
                );
                cur_y += 1;
            } else if s.buckets.is_empty()
                && let Some(sum) = s.summary.as_deref().or(s.message.as_deref())
                && cur_y < max_y
            {
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        truncate_to_width(&format!("    {sum}"), inner.width as usize),
                        Style::default().fg(state.theme.text_muted),
                    ))),
                    Rect::new(inner.x, cur_y, inner.width, 1),
                );
                cur_y += 1;
            }
        }
    }

    None
}

fn render_config_select(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    cs: &ConfigSelectModalState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let rect = centered_rect(area, 64, 55, 72, 20);
    clear_modal_rect(frame, rect, hits);
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(" {} (↑/↓ 选择 · Enter 确认 · Esc 关闭) ", cs.title),
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_focus))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height == 0 || inner.width < 12 {
        return None;
    }

    let vh = inner.height as usize;
    let sel = cs.selected_idx.min(cs.options.len().saturating_sub(1));
    let start = sel.saturating_sub(vh.saturating_sub(1));
    for (row_off, (idx, (val, name, desc))) in cs.options.iter().enumerate().skip(start).take(vh).enumerate() {
        let active = idx == sel;
        let is_cur = *val == cs.current_value;
        let bg = if active { state.theme.bg_active } else { state.theme.bg_panel };
        let r = Rect::new(inner.x, inner.y + row_off as u16, inner.width, 1);
        let d_txt = desc.as_deref().map(|d| format!(" · {d}")).unwrap_or_default();
        let line = format!(
            " {} {} ({}){}",
            if is_cur { "✓" } else { " " },
            name,
            val,
            d_txt
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&line, inner.width as usize),
                Style::default()
                    .fg(if is_cur {
                        state.theme.accent
                    } else {
                        state.theme.text_primary
                    })
                    .bg(bg),
            )))
            .style(Style::default().bg(bg)),
            r,
        );
        hits.push_hit(r, HitTarget::ModalConfigOptionRow(idx));
    }

    None
}

fn render_session_collab_modal(
    frame: &mut Frame,
    area: Rect,
    state: &TuiState,
    sc: &SessionCollabModalState,
    hits: &mut HitMap,
) -> Option<(u16, u16)> {
    let rect = centered_rect(area, 76, 68, 86, 22);
    clear_modal_rect(frame, rect, hits);
    let block = Block::default()
        .title(Line::from(Span::styled(
            format!(" 编辑会话 Sub-Agent 协作配置 · {} (Esc 关闭) ", sc.agent_name),
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state.theme.border_focus))
        .style(Style::default().bg(state.theme.bg_panel));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 8 || inner.width < 24 {
        return None;
    }

    let mut y = inner.y;
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_to_width(&format!("工作区: {}", sc.cwd.display()), inner.width as usize),
            Style::default().fg(state.theme.text_muted),
        ))),
        Rect::new(inner.x, y, inner.width, 1),
    );
    y += 1;

    let (mcp_msg, mcp_fg) = if sc.is_child_session {
        (
            format!("⚠ 当前为 Sub-Agent 子会话 (D{})，受安全策略保护只读，禁止修改。", sc.depth),
            state.theme.status_error,
        )
    } else if sc.mcp_injected {
        (
            "✓ Loopback MCP 已挂载 · 修改授权/模式/并发/模型策略可即时热生效".to_string(),
            state.theme.accent,
        )
    } else {
        (
            "⚠ 当前为独立会话 (启动时未注入 MCP)，仅可写入 .agents/hub.json 供新建会话生效".to_string(),
            state.theme.status_warn,
        )
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_to_width(&mcp_msg, inner.width as usize),
            Style::default().fg(mcp_fg),
        ))),
        Rect::new(inner.x, y, inner.width, 1),
    );
    y += 2;

    if !sc.is_child_session && y < inner.bottom().saturating_sub(2) {
        let mut cx = inner.x;
        let chips = [
            (
                if sc.enabled {
                    " [✓] e·委派:开启 ".to_string()
                } else {
                    " [ ] e·委派:关闭 ".to_string()
                },
                if sc.enabled {
                    state.theme.accent
                } else {
                    state.theme.text_secondary
                },
                HitTarget::ModalSessionCollabToggle,
            ),
            (
                format!(" m·模式:{} ", sc.sub_agent_mode),
                state.theme.status_warn,
                HitTarget::ModalSessionCollabMode,
            ),
            (
                format!(" d·深度:{} ", sc.max_depth),
                state.theme.text_primary,
                HitTarget::ModalSessionCollabDepth,
            ),
            (
                format!(" f·并发:{} ", sc.max_fan_out),
                state.theme.text_primary,
                HitTarget::ModalSessionCollabFanOut,
            ),
            (
                format!(" i·驻留:{} ", sc.max_idle_sub_sessions),
                state.theme.text_primary,
                HitTarget::ModalSessionCollabIdle,
            ),
        ];
        for (lbl, fg, target) in chips {
            let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
            if cx + w > inner.right() {
                break;
            }
            let r = Rect::new(cx, y, w, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    lbl,
                    Style::default().fg(fg).bg(state.theme.bg_surface),
                ))),
                r,
            );
            hits.push_hit(r, target);
            cx += w + 1;
        }
        y += 2;

        if y < inner.bottom().saturating_sub(2) {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    "允许的 Sub-Agent 白名单 (点击 Agent 切换允许/禁用):",
                    Style::default().fg(state.theme.text_secondary),
                ))),
                Rect::new(inner.x, y, inner.width, 1),
            );
            y += 1;
        }

        if y < inner.bottom().saturating_sub(2) {
            let mut ax = inner.x;
            for a in state.agents.iter().filter(|a| a.allow_as_sub_agent) {
                let selected = sc
                    .allowed_sub_agents
                    .as_ref()
                    .is_none_or(|list| list.iter().any(|id| id == &a.id));
                let lbl = format!(" [{}] {} ", if selected { "✓" } else { " " }, a.id);
                let w = UnicodeWidthStr::width(lbl.as_str()) as u16;
                if ax + w > inner.right() {
                    y += 1;
                    ax = inner.x;
                    if y >= inner.bottom().saturating_sub(2) {
                        break;
                    }
                }
                let r = Rect::new(ax, y, w, 1);
                frame.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        lbl,
                        Style::default()
                            .fg(if selected {
                                state.theme.accent
                            } else {
                                state.theme.text_muted
                            })
                            .bg(state.theme.bg_surface),
                    ))),
                    r,
                );
                hits.push_hit(r, HitTarget::ModalSessionCollabAgentToggle(a.id.clone()));
                ax += w + 1;
            }
            if sc.allowed_sub_agents.is_some() {
                let reset_lbl = " [重置全部] ";
                let rw = UnicodeWidthStr::width(reset_lbl) as u16;
                if ax + rw <= inner.right() {
                    let r = Rect::new(ax, y, rw, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            reset_lbl,
                            Style::default()
                                .fg(state.theme.accent_secondary)
                                .bg(state.theme.bg_surface),
                        ))),
                        r,
                    );
                    hits.push_hit(r, HitTarget::ModalSessionCollabAgentReset);
                }
            }
            y += 2;
        }

        if !sc.agent_models.is_empty() && y < inner.bottom().saturating_sub(2) {
            let mut parts: Vec<String> = sc
                .agent_models
                .iter()
                .map(|(id, m)| {
                    let def = m.default_model.as_deref().unwrap_or("-");
                    let wl = m
                        .allowed_models
                        .as_ref()
                        .map(|v| v.join(","))
                        .unwrap_or_else(|| "*".to_string());
                    format!("{id}(def={def}, allow={wl})")
                })
                .collect();
            parts.sort();
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    truncate_to_width(&format!("模型覆盖: {}", parts.join("; ")), inner.width as usize),
                    Style::default().fg(state.theme.text_muted),
                ))),
                Rect::new(inner.x, y, inner.width, 1),
            );
            y += 1;
        }
    }

    if let Some(err) = &sc.error
        && y < inner.bottom().saturating_sub(2)
    {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!("⚠ {err}"), inner.width as usize),
                Style::default().fg(state.theme.status_error),
            ))),
            Rect::new(inner.x, y, inner.width, 1),
        );
    } else if let Some(notice) = &sc.notice
        && y < inner.bottom().saturating_sub(2)
    {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                truncate_to_width(&format!("✓ {notice}"), inner.width as usize),
                Style::default().fg(state.theme.status_idle),
            ))),
            Rect::new(inner.x, y, inner.width, 1),
        );
    }

    // Bottom action bar
    let fy = inner.bottom().saturating_sub(1);
    let mut bx = inner.x;
    if !sc.is_child_session {
        let save_lbl = if sc.saving {
            " 处理中... "
        } else {
            " s·写入.agents/hub.json "
        };
        let sw = UnicodeWidthStr::width(save_lbl) as u16;
        if bx + sw <= inner.right() {
            let r = Rect::new(bx, fy, sw, 1);
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    save_lbl,
                    Style::default()
                        .fg(state.theme.accent_secondary)
                        .bg(state.theme.bg_surface),
                ))),
                r,
            );
            hits.push_hit(r, HitTarget::ModalSessionCollabSaveProject);
            bx += sw + 2;
        }

        let apply_lbl = if sc.saving {
            " 应用中... "
        } else {
            " Enter·应用到当前会话 "
        };
        let aw = UnicodeWidthStr::width(apply_lbl) as u16;
        if bx + aw <= inner.right() {
            let r = Rect::new(bx, fy, aw, 1);
            let can = sc.can_apply_live() && !sc.saving;
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    apply_lbl,
                    Style::default()
                        .fg(if can {
                            state.theme.bg_app
                        } else {
                            state.theme.text_muted
                        })
                        .bg(if can {
                            state.theme.accent
                        } else {
                            state.theme.bg_surface
                        }),
                ))),
                r,
            );
            if can {
                hits.push_hit(r, HitTarget::ModalSessionCollabApply);
            }
            bx += aw + 2;
        }
    }
    let close_lbl = " Esc·关闭 ";
    let cw = UnicodeWidthStr::width(close_lbl) as u16;
    if bx + cw <= inner.right() {
        let r = Rect::new(bx, fy, cw, 1);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                close_lbl,
                Style::default()
                    .fg(state.theme.text_secondary)
                    .bg(state.theme.bg_surface),
            ))),
            r,
        );
        hits.push_hit(r, HitTarget::ModalClose);
    }

    None
}
