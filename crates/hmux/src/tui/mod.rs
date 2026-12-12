pub mod clipboard;
pub mod client;
pub mod markdown;
pub mod readline;
pub mod selection;
pub mod slash;
pub mod state;
pub mod theme;
pub mod ui;

use crate::config::AgentQuotaConfig;
use crate::protocol::{
    AgentQuotaSnapshot, AgentQuotasListResponse, AgentUpsertRequest, ConfigOptionInputValue,
    ElicitationDecisionRequest, FsBrowseResponse, GitCommitDetailResponse, GitDiffDetailResponse,
    GitDiffScope, GitLogResponse, GitStatusResponse, ListHistoricalSessionsResponse,
    LoadHistoricalSessionRequest, PermissionDecisionRequest, ProjectCheckResponse,
    ServerRuntimeInfo, SessionRestoreMode, SessionSnapshot, SessionTurnChangesSummary,
    SetConfigOptionRequest, TabStatus, TestAgentQuotaRequest, TurnFileDiffResponse, WsEnvelope,
};
use crate::tui::client::{AgentInfo, HubApiClient, WsStreamEvent};
use crate::tui::selection::{HitMap, HitTarget, PaneSelection, ScrollTarget};
use crate::tui::slash::{
    SlashActionMode, build_slash_entries, find_config_option, flatten_select_choices,
    normalize_command_name, parse_slash_query,
};
use crate::tui::state::{
    ActiveModal, ActiveUrlElicitation, AgentModalFocus, AgentsConfigModalState,
    ApprovalCenterState, CommandPaletteState, ConfigSelectModalState, DirPickerFocus,
    DirectoryPickerState, ElicitationFieldValue, FocusZone, GitPanelState, GitPanelTab,
    InteractionMode, NewModalFocus, NewModalTab, NewSessionModalState, PaneTarget,
    QuotaOverviewModalState, SessionCollabModalState, SidePanelKind, TimelineItem, TuiState,
};
use crate::turn_changes::CUMULATIVE_TURN_ID;
use crate::tui::ui::modals::filtered_command_palette_items;
use crate::tui::ui::{UiRenderOutcome, render_app};
use agent_client_protocol::v1::schema::{
    SessionConfigKind, SessionConfigOptionCategory,
};
use anyhow::{Context, Result};
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::collections::HashMap;
use std::io::stdout;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct TuiLaunchOptions {
    pub runtime: ServerRuntimeInfo,
    pub config_path: PathBuf,
    pub initial_agent: Option<String>,
    pub initial_cwd: Option<PathBuf>,
    pub initial_collaboration: Option<crate::config::CollaborationConfig>,
}

enum AsyncEvent {
    BootstrapLoaded {
        agents: Result<Vec<AgentInfo>, String>,
        sessions: Result<Vec<SessionSnapshot>, String>,
    },
    AgentsRefreshed(Result<Vec<AgentInfo>, String>),
    TabEventsHydrated {
        tab_id: String,
        events: Result<Vec<WsEnvelope>, String>,
    },
    SessionCreated {
        target_pane: PaneTarget,
        result: Result<SessionSnapshot, String>,
    },
    PromptSent {
        pane: PaneTarget,
        result: Result<(), String>,
    },
    ConfigUpdated {
        pane: PaneTarget,
        result: Result<(), String>,
    },
    ProjectChecked(Result<ProjectCheckResponse, String>),
    ProjectCollabSaved(Result<ProjectCheckResponse, String>),
    DirBrowsed(Result<FsBrowseResponse, String>),
    DirCreated(Result<String, String>),
    HistoryFetched {
        append: bool,
        result: Result<ListHistoricalSessionsResponse, String>,
    },
    HistoryDeleted {
        session_id: String,
        result: Result<(), String>,
    },
    AgentSaved {
        created: bool,
        result: Result<AgentInfo, String>,
    },
    AgentDeleted {
        agent_id: String,
        result: Result<(), String>,
    },
    QuotasLoaded(Result<AgentQuotasListResponse, String>),
    AgentQuotaLoaded {
        agent_id: String,
        result: Result<AgentQuotaSnapshot, String>,
    },
    AgentQuotaTested(Result<AgentQuotaSnapshot, String>),
    SessionCollabUpdated(Result<SessionSnapshot, String>),
    TurnChangesLoaded {
        tab_id: String,
        result: Result<SessionTurnChangesSummary, String>,
    },
    TurnFileDiffLoaded {
        tab_id: String,
        result: Result<TurnFileDiffResponse, String>,
    },
    GitStatusLoaded {
        tab_id: String,
        result: Result<GitStatusResponse, String>,
    },
    GitLogLoaded {
        tab_id: String,
        result: Result<GitLogResponse, String>,
    },
    GitCommitDetailLoaded {
        tab_id: String,
        result: Result<GitCommitDetailResponse, String>,
    },
    GitFileDiffLoaded {
        tab_id: String,
        result: Result<GitDiffDetailResponse, String>,
    },
    ActionError(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragAction {
    None,
    ResizeSidebar,
    ResizeSplit,
    ResizeDrawer,
    SelectText,
}

struct TerminalGuard {
    mouse_enabled: bool,
}

impl TerminalGuard {
    fn enter() -> Result<Self> {
        let orig_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let mut out = stdout();
            let _ = execute!(
                out,
                DisableMouseCapture,
                DisableBracketedPaste,
                LeaveAlternateScreen
            );
            let _ = disable_raw_mode();
            orig_hook(info);
        }));

        enable_raw_mode().context("Failed to enable raw terminal mode")?;
        let mut out = stdout();
        execute!(
            out,
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture
        )
        .context("Failed to initialize terminal screen")?;
        Ok(Self {
            mouse_enabled: true,
        })
    }

    fn set_mouse(&mut self, enable: bool) {
        let mut out = stdout();
        if enable && !self.mouse_enabled {
            let _ = execute!(out, EnableMouseCapture);
            self.mouse_enabled = true;
        } else if !enable && self.mouse_enabled {
            let _ = execute!(out, DisableMouseCapture);
            self.mouse_enabled = false;
        }
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut out = stdout();
        let _ = execute!(
            out,
            DisableMouseCapture,
            DisableBracketedPaste,
            LeaveAlternateScreen
        );
        let _ = disable_raw_mode();
    }
}

pub async fn run_tui(opts: TuiLaunchOptions) -> Result<()> {
    let launch_cwd = opts
        .initial_cwd
        .clone()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"));

    let api = Arc::new(HubApiClient::with_auth_token(
        &opts.runtime.http_base_url,
        &opts.runtime.ws_url,
        opts.runtime.auth_token.clone(),
    )?);

    let mut guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut state = TuiState::new(
        opts.config_path,
        launch_cwd.clone(),
        opts.runtime.pid,
        opts.runtime.http_base_url,
    );

    let (ws_tx, mut ws_rx) = mpsc::unbounded_channel::<WsStreamEvent>();
    let ws_handle = api.spawn_ws_listener(ws_tx);

    let (async_tx, mut async_rx) = mpsc::unbounded_channel::<AsyncEvent>();
    spawn_bootstrap(&api, &async_tx);

    let mut initial_agent_pending = opts.initial_agent;
    let mut initial_collab_pending = opts.initial_collaboration;
    let mut term_events = EventStream::new();
    let mut tick_interval = tokio::time::interval(Duration::from_millis(120));

    let mut hits = HitMap::default();
    let mut selection: Option<PaneSelection> = None;
    let mut drag_action = DragAction::None;
    let mut last_outcome: UiRenderOutcome;

    while !state.should_quit {
        let mut drawn_outcome = UiRenderOutcome::default();
        terminal.draw(|frame| {
            drawn_outcome = render_app(frame, &state, &mut hits, selection.as_ref());
        })?;
        last_outcome = drawn_outcome;
        state.primary_pane.viewport_height = last_outcome.primary_info.viewport_height;
        state.primary_pane.max_scroll = last_outcome.primary_info.max_scroll;
        if state.primary_pane.stick_to_bottom {
            state.primary_pane.scroll_offset = state.primary_pane.max_scroll;
        }
        state.secondary_pane.viewport_height = last_outcome.secondary_info.viewport_height;
        state.secondary_pane.max_scroll = last_outcome.secondary_info.max_scroll;
        if state.secondary_pane.stick_to_bottom {
            state.secondary_pane.scroll_offset = state.secondary_pane.max_scroll;
        }

        tokio::select! {
            maybe_ev = term_events.next() => {
                match maybe_ev {
                    Some(Ok(ev)) => {
                        handle_terminal_event(
                            ev,
                            &mut state,
                            &api,
                            &async_tx,
                            &mut guard,
                            &hits,
                            &mut selection,
                            &mut drag_action,
                            &last_outcome,
                        );
                    }
                    Some(Err(_)) | None => break,
                }
            }
            Some(ws_ev) = ws_rx.recv() => {
                match ws_ev {
                    WsStreamEvent::Connected => {
                        let first_or_reconnect = !state.ws_connected;
                        state.ws_connected = true;
                        if first_or_reconnect {
                            spawn_bootstrap(&api, &async_tx);
                        }
                    }
                    WsStreamEvent::Disconnected(_) => {
                        state.ws_connected = false;
                    }
                    WsStreamEvent::Envelope(env) => {
                        let tid = env.tab_id.clone();
                        let created = matches!(env.event_type, crate::protocol::WsEventType::SessionCreated);
                        let status_ev = matches!(env.event_type, crate::protocol::WsEventType::SessionStatus);
                        let changes_ev = matches!(env.event_type, crate::protocol::WsEventType::TurnChangesUpdated);
                        state.apply_ws_envelope(env, false);
                        if created && !state.hydrated_tabs.contains(&tid) {
                            spawn_hydrate_tab(&api, &async_tx, tid.clone());
                        }
                        if status_ev
                            && state
                                .sessions
                                .get(&tid)
                                .is_some_and(|s| s.status == TabStatus::Idle)
                        {
                            spawn_fetch_git_status(&api, &async_tx, tid.clone());
                        }
                        if changes_ev
                            && state.side_panel == SidePanelKind::TurnChanges
                            && state
                                .turn_changes_panel
                                .tab_id
                                .as_deref()
                                .or(state.active_tab_id.as_deref())
                                == Some(tid.as_str())
                        {
                            spawn_fetch_selected_turn_diff(&mut state, &api, &async_tx);
                        }
                    }
                }
            }
            Some(a_ev) = async_rx.recv() => {
                handle_async_event(
                    a_ev,
                    &mut state,
                    &api,
                    &async_tx,
                    &mut initial_agent_pending,
                    &mut initial_collab_pending,
                    &launch_cwd,
                );
            }
            _ = tick_interval.tick() => {
                state.tick = state.tick.wrapping_add(1);
            }
        }
    }

    ws_handle.abort();
    drop(terminal);
    drop(guard);
    Ok(())
}

fn spawn_bootstrap(api: &Arc<HubApiClient>, tx: &mpsc::UnboundedSender<AsyncEvent>) {
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let (agents_res, sessions_res) = tokio::join!(api_c.list_agents(), api_c.list_sessions());
        let _ = tx_c.send(AsyncEvent::BootstrapLoaded {
            agents: agents_res.map_err(|e| e.to_string()),
            sessions: sessions_res.map_err(|e| e.to_string()),
        });
    });
}

fn spawn_hydrate_tab(
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    tab_id: String,
) {
    spawn_fetch_turn_changes(api, tx, tab_id.clone(), false);
    spawn_fetch_git_status(api, tx, tab_id.clone());
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .get_session_events(&tab_id)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::TabEventsHydrated {
            tab_id,
            events: res,
        });
    });
}

fn spawn_create_session(
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    agent_id: String,
    cwd: PathBuf,
    target_pane: PaneTarget,
    collaboration_override: Option<crate::config::CollaborationConfig>,
) {
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .create_session(&agent_id, &cwd, collaboration_override)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::SessionCreated {
            target_pane,
            result: res,
        });
    });
}

fn spawn_check_project(
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    cwd: PathBuf,
) {
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c.check_project(&cwd).await.map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::ProjectChecked(res));
    });
}

fn spawn_browse_dir(
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    path: Option<String>,
    show_hidden: bool,
) {
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .browse_directory(path.as_deref(), show_hidden)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::DirBrowsed(res));
    });
}

fn spawn_fetch_history(
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    agent_id: String,
    cwd: Option<String>,
    cursor: Option<String>,
    append: bool,
) {
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .fetch_agent_history(&agent_id, cwd.as_deref(), cursor.as_deref())
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::HistoryFetched {
            append,
            result: res,
        });
    });
}

fn handle_async_event(
    ev: AsyncEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    initial_agent_pending: &mut Option<String>,
    initial_collab_pending: &mut Option<crate::config::CollaborationConfig>,
    launch_cwd: &PathBuf,
) {
    match ev {
        AsyncEvent::BootstrapLoaded { agents, sessions } => {
            if let Ok(list) = agents {
                state.agents = list;
            }
            if let Ok(list) = sessions {
                let ids: Vec<String> = list.iter().map(|s| s.tab_id.clone()).collect();
                state.hydrate_sessions(list);
                for id in ids {
                    if !state.hydrated_tabs.contains(&id) {
                        spawn_hydrate_tab(api, tx, id);
                    }
                }
            }
            if let Some(agent_id) = initial_agent_pending.take() {
                spawn_create_session(
                    api,
                    tx,
                    agent_id,
                    launch_cwd.clone(),
                    PaneTarget::Primary,
                    initial_collab_pending.take(),
                );
            }
        }
        AsyncEvent::AgentsRefreshed(Ok(list)) => {
            state.agents = list;
        }
        AsyncEvent::AgentsRefreshed(Err(err)) | AsyncEvent::ActionError(err) => {
            state.set_toast(format!("错误: {err}"));
        }
        AsyncEvent::TabEventsHydrated { tab_id, events } => {
            if let Ok(evs) = events {
                state.hydrate_tab_events(&tab_id, evs);
            }
        }
        AsyncEvent::SessionCreated {
            target_pane,
            result,
        } => match result {
            Ok(snap) => {
                let cwd_s = snap.cwd.display().to_string();
                state.add_recent_cwd(&cwd_s);
                let env = WsEnvelope::new(
                    crate::protocol::WsEventType::SessionCreated,
                    snap.tab_id.clone(),
                    snap.parent_tab_id.clone(),
                    serde_json::to_value(&snap).unwrap_or(serde_json::Value::Null),
                );
                state.apply_ws_envelope(env, false);
                state.select_tab(&snap.tab_id, target_pane);
                state.mode = InteractionMode::Input;
                if !state.hydrated_tabs.contains(&snap.tab_id) {
                    spawn_hydrate_tab(api, tx, snap.tab_id.clone());
                }
                if matches!(state.modal, ActiveModal::NewSession(_)) {
                    state.modal = ActiveModal::None;
                }
            }
            Err(err) => {
                if let ActiveModal::NewSession(ns) = &mut state.modal {
                    ns.submitting = false;
                    ns.error = Some(err);
                } else {
                    state.set_toast(format!("启动会话失败: {err}"));
                }
            }
        },
        AsyncEvent::PromptSent { pane, result } => {
            if let Err(err) = result {
                state.pane_state_mut(pane).send_error = Some(err);
            }
        }
        AsyncEvent::ConfigUpdated { pane, result } => {
            if let Err(err) = result {
                state.pane_state_mut(pane).send_error = Some(err);
            } else {
                state.set_toast("已更新会话配置");
            }
        }
        AsyncEvent::ProjectChecked(Ok(chk)) => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.sync_collab_from_project_check(&chk);
                ns.project_check = Some(chk);
            }
        }
        AsyncEvent::ProjectChecked(Err(_)) => {}
        AsyncEvent::DirBrowsed(res) => {
            if let ActiveModal::DirectoryPicker(dp) = &mut state.modal {
                dp.loading = false;
                match res {
                    Ok(data) => {
                        dp.path_jump.set_text(data.current_path.display().to_string());
                        dp.browse = Some(data);
                        dp.entry_idx = 0;
                        dp.error = None;
                    }
                    Err(err) => {
                        dp.error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::DirCreated(res) => match res {
            Ok(created_path) => {
                let show_hidden = if let ActiveModal::DirectoryPicker(dp) = &mut state.modal {
                    dp.creating_folder = false;
                    dp.new_folder_name.clear();
                    dp.show_hidden
                } else {
                    false
                };
                let target = if created_path.is_empty() {
                    None
                } else {
                    Some(created_path)
                };
                spawn_browse_dir(api, tx, target, show_hidden);
            }
            Err(err) => {
                if let ActiveModal::DirectoryPicker(dp) = &mut state.modal {
                    dp.error = Some(err);
                }
            }
        },
        AsyncEvent::HistoryFetched { append, result } => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.history_loading = false;
                match result {
                    Ok(resp) => {
                        ns.history_caps = Some(resp.capabilities);
                        ns.history_next_cursor = resp.next_cursor;
                        if append {
                            for item in resp.sessions {
                                if !ns
                                    .history_items
                                    .iter()
                                    .any(|x| x.session_id == item.session_id)
                                {
                                    ns.history_items.push(item);
                                }
                            }
                        } else {
                            ns.history_items = resp.sessions;
                            ns.history_selected_idx = 0;
                        }
                        ns.history_error = None;
                    }
                    Err(err) => {
                        ns.history_error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::HistoryDeleted { session_id, result } => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                match result {
                    Ok(()) => {
                        ns.history_items.retain(|x| x.session_id != session_id);
                        ns.confirm_delete_id = None;
                    }
                    Err(err) => {
                        ns.history_error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::AgentSaved { created, result } => {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                let r = api_c.list_agents().await.map_err(|e| e.to_string());
                let _ = tx_c.send(AsyncEvent::AgentsRefreshed(r));
            });
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal {
                ag.saving = false;
                match result {
                    Ok(saved) => {
                        ag.creating = false;
                        ag.editing_id = Some(saved.id.clone());
                        ag.notice = Some(if created {
                            format!("已添加 Agent「{}」", saved.name)
                        } else {
                            format!("已保存「{}」配置", saved.name)
                        });
                        ag.error = None;
                    }
                    Err(err) => {
                        ag.error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::AgentDeleted { agent_id, result } => {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                let r = api_c.list_agents().await.map_err(|e| e.to_string());
                let _ = tx_c.send(AsyncEvent::AgentsRefreshed(r));
            });
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal {
                ag.saving = false;
                ag.confirm_delete = false;
                match result {
                    Ok(()) => {
                        ag.reset_to_new();
                        ag.notice = Some(format!("已删除 Agent「{agent_id}」"));
                    }
                    Err(err) => {
                        ag.error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::QuotasLoaded(res) => {
            if let Ok(list) = &res {
                for item in &list.items {
                    state
                        .quotas_by_agent
                        .insert(item.agent_id.clone(), item.clone());
                }
            }
            if let ActiveModal::QuotaOverview(qm) = &mut state.modal {
                qm.loading = false;
                qm.refreshing_ids.clear();
                if let Err(err) = res {
                    qm.error = Some(err);
                } else {
                    qm.error = None;
                }
            }
        }
        AsyncEvent::AgentQuotaLoaded { agent_id, result } => {
            match result {
                Ok(snap) => {
                    state.quotas_by_agent.insert(snap.agent_id.clone(), snap);
                    if let ActiveModal::QuotaOverview(qm) = &mut state.modal {
                        qm.refreshing_ids.remove(&agent_id);
                        qm.error = None;
                    }
                }
                Err(err) => {
                    if let ActiveModal::QuotaOverview(qm) = &mut state.modal {
                        qm.refreshing_ids.remove(&agent_id);
                        qm.error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::AgentQuotaTested(res) => {
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal {
                ag.testing_quota = false;
                match res {
                    Ok(snap) => {
                        ag.quota_test_result = Some(snap);
                        ag.quota_test_error = None;
                    }
                    Err(err) => {
                        ag.quota_test_result = None;
                        ag.quota_test_error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::ProjectCollabSaved(res) => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.collab_saving = false;
                match res {
                    Ok(chk) => {
                        ns.project_check = Some(chk.clone());
                        ns.sync_collab_from_project_check(&chk);
                        ns.collab_notice = Some("已写入 .agents/hub.json 协作配置".to_string());
                    }
                    Err(err) => {
                        ns.collab_notice = Some(format!("保存协作配置失败: {err}"));
                    }
                }
            } else if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                sc.saving = false;
                match res {
                    Ok(_) => {
                        sc.error = None;
                        sc.notice = Some("已写入项目 .agents/hub.json".to_string());
                    }
                    Err(err) => {
                        sc.notice = None;
                        sc.error = Some(err);
                    }
                }
            } else {
                match res {
                    Ok(_) => state.set_toast("已写入 .agents/hub.json 协作配置"),
                    Err(err) => state.set_toast(format!("保存协作配置失败: {err}")),
                }
            }
        }
        AsyncEvent::SessionCollabUpdated(res) => match res {
            Ok(snap) => {
                let tid = snap.tab_id.clone();
                let enabled_lbl = if snap.collaboration_enabled {
                    "已启用"
                } else {
                    "已暂停"
                };
                let mode_lbl = snap
                    .collaboration
                    .as_ref()
                    .map(|c| c.sub_agent_mode.clone())
                    .unwrap_or_else(|| "read-only".to_string());
                let max_depth = snap.max_depth;
                state.sessions.insert(tid.clone(), snap);
                if matches!(state.modal, ActiveModal::SessionCollab(_)) {
                    state.modal = ActiveModal::None;
                }
                state.append_local_assistant_message(
                    &tid,
                    &format!(
                        "已更新当前会话 Sub-Agent 协作配置：**{enabled_lbl}** · 模式 `{mode_lbl}` · maxDepth={max_depth}"
                    ),
                );
                state.set_toast("已应用当前会话 Sub-Agent 协作配置");
            }
            Err(err) => {
                if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                    sc.saving = false;
                    sc.notice = None;
                    sc.error = Some(err);
                } else {
                    state.set_toast(format!("更新协作配置失败: {err}"));
                }
            }
        },
        AsyncEvent::TurnChangesLoaded { tab_id, result } => match result {
            Ok(summary) => {
                state.turn_changes_by_tab.insert(tab_id.clone(), summary);
                if state.side_panel == SidePanelKind::TurnChanges
                    && state
                        .turn_changes_panel
                        .tab_id
                        .as_deref()
                        .or(state.active_tab_id.as_deref())
                        == Some(tab_id.as_str())
                {
                    spawn_fetch_selected_turn_diff(state, api, tx);
                }
            }
            Err(err) => {
                if state.side_panel == SidePanelKind::TurnChanges {
                    state.turn_changes_panel.loading = false;
                    state.turn_changes_panel.error = Some(err);
                }
            }
        },
        AsyncEvent::TurnFileDiffLoaded { tab_id, result } => {
            if state
                .turn_changes_panel
                .tab_id
                .as_deref()
                .or(state.active_tab_id.as_deref())
                == Some(tab_id.as_str())
            {
                state.turn_changes_panel.loading = false;
                match result {
                    Ok(diff) => {
                        state.turn_changes_panel.error = None;
                        state.turn_changes_panel.loaded_diff = Some(diff);
                    }
                    Err(err) => {
                        state.turn_changes_panel.error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::GitStatusLoaded { tab_id, result } => match result {
            Ok(status) => {
                state.git_status_by_tab.insert(tab_id.clone(), status);
                if state.side_panel == SidePanelKind::GitStatus
                    && state.git_panel.view_tab == GitPanelTab::WorkingTree
                    && state
                        .git_panel
                        .tab_id
                        .as_deref()
                        .or(state.active_tab_id.as_deref())
                        == Some(tab_id.as_str())
                {
                    spawn_fetch_selected_git_diff(state, api, tx);
                }
            }
            Err(err) => {
                if state.side_panel == SidePanelKind::GitStatus {
                    state.git_panel.loading = false;
                    state.git_panel.error = Some(err);
                }
            }
        },
        AsyncEvent::GitLogLoaded { tab_id, result } => {
            if state
                .git_panel
                .tab_id
                .as_deref()
                .or(state.active_tab_id.as_deref())
                == Some(tab_id.as_str())
            {
                match result {
                    Ok(log) => {
                        state.git_panel.commits = log.commits;
                        state.git_panel.commit_idx = state
                            .git_panel
                            .commit_idx
                            .min(state.git_panel.commits.len().saturating_sub(1));
                        if state.side_panel == SidePanelKind::GitStatus
                            && state.git_panel.view_tab == GitPanelTab::Commits
                        {
                            spawn_fetch_selected_git_commit_detail(state, api, tx);
                        }
                    }
                    Err(err) => {
                        state.git_panel.error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::GitCommitDetailLoaded { tab_id, result } => {
            if state
                .git_panel
                .tab_id
                .as_deref()
                .or(state.active_tab_id.as_deref())
                == Some(tab_id.as_str())
            {
                match result {
                    Ok(detail) => {
                        state.git_panel.commit_file_idx = state
                            .git_panel
                            .commit_file_idx
                            .min(detail.files.len().saturating_sub(1));
                        state.git_panel.commit_detail = Some(detail);
                        spawn_fetch_selected_git_diff(state, api, tx);
                    }
                    Err(err) => {
                        state.git_panel.error = Some(err);
                    }
                }
            }
        }
        AsyncEvent::GitFileDiffLoaded { tab_id, result } => {
            if state
                .git_panel
                .tab_id
                .as_deref()
                .or(state.active_tab_id.as_deref())
                == Some(tab_id.as_str())
            {
                state.git_panel.loading = false;
                match result {
                    Ok(diff) => {
                        state.git_panel.error = None;
                        state.git_panel.loaded_diff = Some(diff);
                    }
                    Err(err) => {
                        state.git_panel.error = Some(err);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_terminal_event(
    ev: Event,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    guard: &mut TerminalGuard,
    hits: &HitMap,
    selection: &mut Option<PaneSelection>,
    drag_action: &mut DragAction,
    outcome: &UiRenderOutcome,
) {
    match ev {
        Event::Key(key) => {
            if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                return;
            }
            handle_key_event(key, state, api, tx, guard, selection, outcome);
        }
        Event::Paste(raw) => {
            handle_paste_event(&raw, state);
        }
        Event::Mouse(mouse) => {
            handle_mouse_event(
                mouse,
                state,
                api,
                tx,
                guard,
                hits,
                selection,
                drag_action,
                outcome,
            );
        }
        Event::Resize(_, _) => {
            *selection = None;
        }
        _ => {}
    }
}

fn handle_paste_event(raw: &str, state: &mut TuiState) {
    match &mut state.modal {
        ActiveModal::CommandPalette(cp) => cp.query.insert_str(raw),
        ActiveModal::NewSession(ns) => match ns.focus {
            NewModalFocus::CwdInput => ns.cwd.insert_str(raw),
            NewModalFocus::HistoryQuery => ns.history_query.insert_str(raw),
            NewModalFocus::ManualSessionId => ns.manual_session_id.insert_str(raw),
            _ => {}
        },
        ActiveModal::DirectoryPicker(dp) => {
            if dp.editing_path {
                dp.path_jump.insert_str(raw);
            } else if dp.creating_folder {
                dp.new_folder_name.insert_str(raw);
            } else {
                dp.filter.insert_str(raw);
            }
        }
        ActiveModal::AgentsConfig(ag) => match ag.focus {
            AgentModalFocus::Id if ag.creating => ag.id.insert_str(raw),
            AgentModalFocus::Name => ag.name.insert_str(raw),
            AgentModalFocus::Description => ag.description.insert_str(raw),
            AgentModalFocus::Command => ag.command.insert_str(raw),
            AgentModalFocus::Args => ag.args.insert_str(raw),
            AgentModalFocus::ContextWindow => ag.context_window.insert_str(raw),
            AgentModalFocus::ReadOnlyMode => ag.read_only_mode.insert_str(raw),
            AgentModalFocus::ReadWriteMode => ag.read_write_mode.insert_str(raw),
            AgentModalFocus::SubDefaultModel => ag.sub_default_model.insert_str(raw),
            AgentModalFocus::SubAllowedModels => ag.sub_allowed_models.insert_str(raw),
            AgentModalFocus::QuotaCommand => ag.quota_command.insert_str(raw),
            AgentModalFocus::QuotaArgs => ag.quota_args.insert_str(raw),
            AgentModalFocus::QuotaTimeout => ag.quota_timeout.insert_str(raw),
            AgentModalFocus::QuotaCacheTtl => ag.quota_cache_ttl.insert_str(raw),
            AgentModalFocus::EnvText => ag.env_lines.insert_str(raw),
            _ => {}
        },
        ActiveModal::None => {
            if state.focus == FocusZone::Sidebar {
                state.sidebar_query.insert_str(raw);
            } else if state.mode == InteractionMode::Input {
                let target = state.focused_pane_target();
                let pane = state.pane_state_mut(target);
                if let Some(form) = &mut pane.elicit_form
                    && let Some(field) = form.fields.get_mut(form.focused_field)
                    && let ElicitationFieldValue::Text(buf) = &mut field.value
                {
                    buf.insert_str(raw);
                    return;
                }
                pane.composer.insert_str(raw);
                pane.slash_dismissed = false;
            }
        }
        _ => {}
    }
}

fn open_new_session_modal(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    target_pane: PaneTarget,
    tab: NewModalTab,
    initial_agent_id: Option<&str>,
) {
    let default_cwd = state.default_cwd_string();
    let ns = NewSessionModalState::new(
        target_pane,
        tab,
        initial_agent_id,
        &state.agents,
        &default_cwd,
    );
    let cwd_p = PathBuf::from(ns.cwd.as_str());
    let agent_id = state.agents.get(ns.agent_idx).map(|a| a.id.clone());
    state.modal = ActiveModal::NewSession(ns);
    if cwd_p.is_absolute() {
        spawn_check_project(api, tx, cwd_p);
    }
    if tab == NewModalTab::History
        && let Some(aid) = agent_id
    {
        if let ActiveModal::NewSession(ns) = &mut state.modal {
            ns.history_loading = true;
        }
        spawn_fetch_history(api, tx, aid, None, None, false);
    }
}

fn open_directory_picker(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    initial_path: Option<String>,
) {
    state.modal = ActiveModal::DirectoryPicker(DirectoryPickerState::default());
    spawn_browse_dir(api, tx, initial_path, false);
}

fn open_config_select_modal(
    state: &mut TuiState,
    tab_id: &str,
    target_cat: SessionConfigOptionCategory,
    fallback_id: &str,
    title: &str,
) {
    let Some(session) = state.sessions.get(tab_id) else {
        return;
    };
    if target_cat == SessionConfigOptionCategory::Mode
        && let Some(modes) = &session.session_modes
        && !modes.available_modes.is_empty()
    {
        let current = modes.current_mode_id.clone();
        let choices = modes
            .available_modes
            .iter()
            .map(|m| (m.id.clone(), m.name.clone(), m.description.clone()))
            .collect::<Vec<_>>();
        let selected_idx = choices
            .iter()
            .position(|(v, _, _)| *v == current)
            .unwrap_or(0);
        state.modal = ActiveModal::ConfigSelect(ConfigSelectModalState {
            tab_id: tab_id.to_string(),
            config_id: "__session_mode__".to_string(),
            title: title.to_string(),
            current_value: current,
            options: choices,
            selected_idx,
        });
        return;
    }
    let Some(opt) = find_config_option(&session.config_options, target_cat, fallback_id) else {
        state.set_toast(format!("当前会话不支持 {title}"));
        return;
    };
    let SessionConfigKind::Select(sel) = &opt.kind else {
        return;
    };
    let current = sel.current_value.to_string();
    let choices = flatten_select_choices(opt);
    let selected_idx = choices
        .iter()
        .position(|(v, _, _)| *v == current)
        .unwrap_or(0);
    state.modal = ActiveModal::ConfigSelect(ConfigSelectModalState {
        tab_id: tab_id.to_string(),
        config_id: opt.id.to_string(),
        title: title.to_string(),
        current_value: current,
        options: choices,
        selected_idx,
    });
}

fn handle_key_event(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    guard: &mut TerminalGuard,
    selection: &mut Option<PaneSelection>,
    _outcome: &UiRenderOutcome,
) {
    let ctrl = key.modifiers == KeyModifiers::CONTROL;
    let alt = key.modifiers == KeyModifiers::ALT || key.modifiers == (KeyModifiers::ALT | KeyModifiers::SHIFT);

    // 1. Always allow Ctrl+Q to detach TUI cleanly (server keeps running)
    if ctrl && matches!(key.code, KeyCode::Char('q') | KeyCode::Char('Q')) {
        state.should_quit = true;
        return;
    }

    // 2. Global Ctrl+P toggles Command Palette (except when navigating inside CommandPalette itself where Ctrl+P moves up)
    if ctrl && matches!(key.code, KeyCode::Char('p') | KeyCode::Char('P')) {
        if let ActiveModal::CommandPalette(cp) = &state.modal {
            let items = filtered_command_palette_items(state, cp.query.as_str());
            if !items.is_empty()
                && let ActiveModal::CommandPalette(cp_mut) = &mut state.modal
            {
                cp_mut.selected_idx = (cp_mut.selected_idx + items.len() - 1) % items.len();
            }
        } else {
            state.modal = ActiveModal::CommandPalette(CommandPaletteState::default());
        }
        return;
    }

    // 3. Global Alt+<Key> workbench shortcuts (never conflict with tmux Ctrl+B)
    if alt {
        match key.code {
            KeyCode::Char('n') | KeyCode::Char('N') => {
                open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::New, None);
                return;
            }
            KeyCode::Char('h') | KeyCode::Char('H') => {
                open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::History, None);
                return;
            }
            KeyCode::Char('g') | KeyCode::Char('G') => {
                state.modal = ActiveModal::AgentsConfig(AgentsConfigModalState::from_agents(
                    &state.agents,
                    None,
                ));
                return;
            }
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                open_quota_overview_modal(state, api, tx, false);
                return;
            }
            KeyCode::Char('s') | KeyCode::Char('S') => {
                state.split_mode = !state.split_mode;
                return;
            }
            KeyCode::Char('d') | KeyCode::Char('D') => {
                let target_tab = state.active_tab_id.clone();
                toggle_turn_changes_panel(state, api, tx, target_tab);
                return;
            }
            KeyCode::Char('i') | KeyCode::Char('I') => {
                let target_tab = state.active_tab_id.clone();
                toggle_git_status_panel(state, api, tx, target_tab);
                return;
            }
            KeyCode::Char('a') | KeyCode::Char('A') => {
                state.modal = ActiveModal::ApprovalCenter(ApprovalCenterState::default());
                return;
            }
            KeyCode::Char('l') | KeyCode::Char('L') => {
                state.drawer_open = !state.drawer_open;
                return;
            }
            KeyCode::Char('b') | KeyCode::Char('B') => {
                state.sidebar_collapsed = !state.sidebar_collapsed;
                return;
            }
            KeyCode::Char('t') | KeyCode::Char('T') => {
                state.cycle_theme();
                return;
            }
            KeyCode::Char('k') | KeyCode::Char('K') => {
                state.modal = ActiveModal::CommandPalette(CommandPaletteState::default());
                return;
            }
            _ => {}
        }
    }

    // 4. Active Modal Keyboard Handling
    if !matches!(state.modal, ActiveModal::None) {
        handle_modal_key(key, state, api, tx);
        return;
    }

    // 4.5. Focused SidePanel Keyboard Handling (Turn Changes / Git Status)
    if state.side_panel != SidePanelKind::None && state.focus == FocusZone::SidePanel {
        handle_side_panel_key(key, state, api, tx);
        return;
    }

    // 5. Normal vs Input Mode
    match state.mode {
        InteractionMode::Input => {
            if key.code == KeyCode::Esc {
                state.mode = InteractionMode::Normal;
                *selection = None;
                return;
            }
            handle_input_mode_key(key, state, api, tx);
        }
        InteractionMode::Normal => {
            handle_normal_mode_key(key, state, api, tx, guard, selection);
        }
    }
}

fn handle_input_mode_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    if state.focus == FocusZone::Sidebar {
        if key.code == KeyCode::Enter {
            let nodes = state.visible_sidebar_nodes();
            if let Some((tid, _)) = nodes.get(state.sidebar_selected_idx) {
                let tid = tid.clone();
                state.select_tab(&tid, PaneTarget::Primary);
                state.mode = InteractionMode::Input;
            }
            return;
        }
        state.sidebar_query.handle_key(key);
        return;
    }

    let pane = state.focused_pane_target();
    let Some(tab_id) = state.focused_tab_id().map(str::to_string) else {
        if key.code == KeyCode::Char('n') && key.modifiers.is_empty() {
            open_new_session_modal(state, api, tx, pane, NewModalTab::New, None);
        }
        return;
    };

    // If inline elicitation form is active on this pane, route inputs to it first
    if let Some(elicit) = state
        .pending_elicitations
        .get(&tab_id)
        .and_then(|q| q.first())
        .cloned()
        && elicit.mode == "form"
        && state.pane_state(pane).elicit_form.is_some()
    {
        if key.code == KeyCode::Tab {
            if let Some(form) = &mut state.pane_state_mut(pane).elicit_form
                && !form.fields.is_empty()
            {
                form.focused_field = (form.focused_field + 1) % form.fields.len();
            }
            return;
        }
        if key.code == KeyCode::Enter && key.modifiers == KeyModifiers::CONTROL {
            submit_pane_elicitation_form(state, api, tx, pane, &tab_id);
            return;
        }
        if let Some(form) = &mut state.pane_state_mut(pane).elicit_form
            && let Some(field) = form.fields.get_mut(form.focused_field)
        {
            match &mut field.value {
                ElicitationFieldValue::Bool(b) if key.code == KeyCode::Char(' ') => {
                    *b = !*b;
                    return;
                }
                ElicitationFieldValue::SingleSelect(cur) => {
                    if key.code == KeyCode::Right || key.code == KeyCode::Left {
                        if !field.options.is_empty() {
                            let idx = field
                                .options
                                .iter()
                                .position(|(v, _)| v == cur)
                                .unwrap_or(0);
                            let next = if key.code == KeyCode::Right {
                                (idx + 1) % field.options.len()
                            } else {
                                (idx + field.options.len() - 1) % field.options.len()
                            };
                            *cur = field.options[next].0.clone();
                        }
                        return;
                    }
                }
                ElicitationFieldValue::MultiSelect(sel) => {
                    if !field.options.is_empty() {
                        if key.code == KeyCode::Right {
                            field.option_cursor = (field.option_cursor + 1) % field.options.len();
                            return;
                        }
                        if key.code == KeyCode::Left {
                            field.option_cursor =
                                (field.option_cursor + field.options.len() - 1) % field.options.len();
                            return;
                        }
                        if key.code == KeyCode::Char(' ') {
                            let val = field.options[field.option_cursor].0.clone();
                            if sel.contains(&val) {
                                sel.retain(|x| x != &val);
                            } else {
                                sel.push(val);
                            }
                            return;
                        }
                    }
                }
                ElicitationFieldValue::Text(buf) => {
                    if key.code == KeyCode::Enter {
                        if form.focused_field + 1 < form.fields.len() {
                            form.focused_field += 1;
                        } else {
                            submit_pane_elicitation_form(state, api, tx, pane, &tab_id);
                        }
                        return;
                    }
                    if buf.handle_key(key) {
                        field.error = None;
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    // Slash Autocomplete navigation when open
    let composer_text = state.pane_state(pane).composer.as_str().to_string();
    let slash_entries = if !state.pane_state(pane).slash_dismissed
        && let Some(session) = state.sessions.get(&tab_id)
        && let Some(sq) = parse_slash_query(&composer_text)
    {
        build_slash_entries(session, &sq)
    } else {
        Vec::new()
    };

    if !slash_entries.is_empty() {
        let len = slash_entries.len();
        if key.code == KeyCode::Up || (key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('p')) {
            let p = state.pane_state_mut(pane);
            p.slash_selected_idx = (p.slash_selected_idx + len - 1) % len;
            return;
        }
        if key.code == KeyCode::Down || (key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('n')) {
            let p = state.pane_state_mut(pane);
            p.slash_selected_idx = (p.slash_selected_idx + 1) % len;
            return;
        }
        if key.code == KeyCode::Tab || (key.code == KeyCode::Enter && key.modifiers.is_empty()) {
            let idx = state.pane_state(pane).slash_selected_idx.min(len - 1);
            let entry = slash_entries[idx].clone();
            execute_slash_entry(state, api, tx, pane, &tab_id, entry);
            return;
        }
    }

    // Enter sends prompt (Shift+Enter / Ctrl+J inserts newline via TextBuffer)
    if key.code == KeyCode::Enter && key.modifiers.is_empty() {
        let text = state.pane_state(pane).composer.as_str().trim().to_string();
        if !text.is_empty() {
            submit_prompt_or_local_slash(state, api, tx, pane, &tab_id, text);
        }
        return;
    }

    let p = state.pane_state_mut(pane);
    if p.composer.handle_key(key) {
        p.slash_dismissed = false;
        p.slash_selected_idx = 0;
        p.send_error = None;
    }
}

fn handle_normal_mode_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    guard: &mut TerminalGuard,
    selection: &mut Option<PaneSelection>,
) {
    // Ctrl+C cancels active session turn cleanly
    if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('c') {
        if let Some(tid) = state.focused_tab_id().map(str::to_string) {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                if let Err(e) = api_c.cancel_session(&tid).await {
                    let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                }
            });
            state.set_toast("已发送停止信号 (session/cancel)");
        }
        return;
    }

    match key.code {
        KeyCode::Char('q') => {
            state.should_quit = true;
        }
        KeyCode::Char('i') => {
            if matches!(state.focus, FocusZone::Sidebar | FocusZone::LogDrawer) {
                state.focus = FocusZone::PrimaryPane;
            }
            state.mode = InteractionMode::Input;
        }
        KeyCode::Tab => {
            cycle_focus(state, true);
        }
        KeyCode::BackTab => {
            cycle_focus(state, false);
        }
        KeyCode::Char('n') => {
            open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::New, None);
        }
        KeyCode::Char('H') => {
            open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::History, None);
        }
        KeyCode::Char('g') => {
            state.modal = ActiveModal::AgentsConfig(AgentsConfigModalState::from_agents(
                &state.agents,
                None,
            ));
        }
        KeyCode::Char('s') => {
            state.split_mode = !state.split_mode;
            if state.split_mode && state.secondary_tab_id.is_none() {
                state.secondary_tab_id = state
                    .session_order
                    .iter()
                    .find(|id| Some(id.as_str()) != state.active_tab_id.as_deref())
                    .cloned();
            }
        }
        KeyCode::Char('S') => {
            state.swap_panes();
        }
        KeyCode::Char('a') => {
            state.modal = ActiveModal::ApprovalCenter(ApprovalCenterState::default());
        }
        KeyCode::Char('l') => {
            state.drawer_open = !state.drawer_open;
            if !state.drawer_open && state.focus == FocusZone::LogDrawer {
                state.focus = FocusZone::PrimaryPane;
            }
        }
        KeyCode::Char('b') => {
            state.sidebar_collapsed = !state.sidebar_collapsed;
            if state.sidebar_collapsed && state.focus == FocusZone::Sidebar {
                state.focus = FocusZone::PrimaryPane;
            }
        }
        KeyCode::Char('t') => {
            state.cycle_theme();
        }
        KeyCode::Char('m') => {
            state.mouse_capture = !state.mouse_capture;
            guard.set_mouse(state.mouse_capture);
            *selection = None;
            state.set_toast(if state.mouse_capture {
                "已开启鼠标模式 (点击/滚轮/单栏划词)"
            } else {
                "已关闭鼠标捕获 (已切换为 tmux 原生鼠标选择)"
            });
        }
        KeyCode::Char('y') => {
            copy_focused_content(state, selection.as_ref());
        }
        KeyCode::Char('M') => {
            if let Some(tid) = state.focused_tab_id().map(str::to_string) {
                open_config_select_modal(
                    state,
                    &tid,
                    SessionConfigOptionCategory::Model,
                    "model",
                    "切换会话模型",
                );
            }
        }
        KeyCode::Char('E') => {
            if let Some(tid) = state.focused_tab_id().map(str::to_string) {
                open_config_select_modal(
                    state,
                    &tid,
                    SessionConfigOptionCategory::ThoughtLevel,
                    "effort",
                    "切换推理强度",
                );
            }
        }
        KeyCode::Char('x') => {
            if let Some(tid) = state.focused_tab_id().map(str::to_string) {
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    if let Err(e) = api_c.close_session(&tid).await {
                        let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                    }
                });
            }
        }
        KeyCode::Char('K') => {
            if let Some(tid) = state.focused_tab_id().map(str::to_string) {
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    if let Err(e) = api_c.cancel_session(&tid).await {
                        let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                    }
                });
                state.set_toast("已发送停止信号 (session/cancel)");
            }
        }
        KeyCode::Char('o') => {
            toggle_focused_or_latest_card(state);
        }
        KeyCode::Char('j') | KeyCode::Down => {
            scroll_focused_zone(state, 1);
        }
        KeyCode::Char('k') | KeyCode::Up => {
            scroll_focused_zone(state, -1);
        }
        KeyCode::PageDown => {
            let h = state.pane_state(state.focused_pane_target()).viewport_height.max(5) as isize;
            scroll_focused_zone(state, h / 2);
        }
        KeyCode::PageUp => {
            let h = state.pane_state(state.focused_pane_target()).viewport_height.max(5) as isize;
            scroll_focused_zone(state, -(h / 2));
        }
        KeyCode::Char('d') if key.modifiers == KeyModifiers::CONTROL => {
            let h = state.pane_state(state.focused_pane_target()).viewport_height.max(6) as isize;
            scroll_focused_zone(state, h / 2);
        }
        KeyCode::Char('u') if key.modifiers == KeyModifiers::CONTROL => {
            let h = state.pane_state(state.focused_pane_target()).viewport_height.max(6) as isize;
            scroll_focused_zone(state, -(h / 2));
        }
        KeyCode::Home | KeyCode::Char('[') => {
            jump_focused_zone(state, true);
        }
        KeyCode::End | KeyCode::Char(']') => {
            jump_focused_zone(state, false);
        }
        KeyCode::Left => {
            let pane = state.focused_pane_target();
            if let Some(tid) = state.focused_tab_id().map(str::to_string)
                && let Some(perm) = state.pending_permissions.get(&tid).and_then(|q| q.first())
                && !perm.options.is_empty()
            {
                let len = perm.options.len();
                let p = state.pane_state_mut(pane);
                p.perm_selected_btn = (p.perm_selected_btn + len - 1) % len;
                return;
            }
            if state.split_mode {
                state.focus = FocusZone::PrimaryPane;
            }
        }
        KeyCode::Right => {
            let pane = state.focused_pane_target();
            if let Some(tid) = state.focused_tab_id().map(str::to_string)
                && let Some(perm) = state.pending_permissions.get(&tid).and_then(|q| q.first())
                && !perm.options.is_empty()
            {
                let len = perm.options.len();
                let p = state.pane_state_mut(pane);
                p.perm_selected_btn = (p.perm_selected_btn + 1) % len;
                return;
            }
            if state.split_mode {
                state.focus = FocusZone::SecondaryPane;
            }
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            if state.focus == FocusZone::Sidebar {
                let nodes = state.visible_sidebar_nodes();
                if let Some((tid, _)) = nodes.get(state.sidebar_selected_idx) {
                    let tid = tid.clone();
                    state.select_tab(&tid, PaneTarget::Primary);
                    if !state.hydrated_tabs.contains(&tid) {
                        spawn_hydrate_tab(api, tx, tid);
                    }
                }
            } else if state.focus == FocusZone::LogDrawer {
                let filtered = crate::tui::ui::log_drawer::filtered_logs(state);
                if let Some((orig_idx, _)) = filtered.get(state.log_selected_idx)
                    && let Some(tid) = crate::tui::ui::log_drawer::active_log_tab_id(state)
                    && let Some(list) = state.logs.get_mut(&tid)
                    && let Some(entry) = list.get_mut(*orig_idx)
                {
                    entry.expanded = !entry.expanded;
                }
            } else {
                // Check if inline permission bar is active and Enter confirms selected option
                let pane = state.focused_pane_target();
                if key.code == KeyCode::Enter
                    && let Some(tid) = state.focused_tab_id().map(str::to_string)
                    && let Some(perm) = state.pending_permissions.get(&tid).and_then(|q| q.first()).cloned()
                    && !perm.options.is_empty()
                {
                    let idx = state.pane_state(pane).perm_selected_btn.min(perm.options.len() - 1);
                    let opt_id = perm.options[idx].option_id.clone();
                    let req_id = perm.request_id.clone();
                    let api_c = Arc::clone(api);
                    let tx_c = tx.clone();
                    tokio::spawn(async move {
                        if let Err(e) = api_c
                            .resolve_permission(
                                &req_id,
                                &PermissionDecisionRequest::Selected { option_id: opt_id },
                            )
                            .await
                        {
                            let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                        }
                    });
                    return;
                }
                if key.code == KeyCode::Enter {
                    state.mode = InteractionMode::Input;
                } else {
                    toggle_focused_or_latest_card(state);
                }
            }
        }
        KeyCode::Char('/') if state.focus == FocusZone::Sidebar => {
            state.mode = InteractionMode::Input;
        }
        _ => {}
    }
}

fn cycle_focus(state: &mut TuiState, forward: bool) {
    let mut zones = Vec::new();
    if !state.sidebar_collapsed {
        zones.push(FocusZone::Sidebar);
    }
    zones.push(FocusZone::PrimaryPane);
    if state.split_mode && state.side_panel == SidePanelKind::None {
        zones.push(FocusZone::SecondaryPane);
    }
    if state.side_panel != SidePanelKind::None {
        zones.push(FocusZone::SidePanel);
    }
    if state.drawer_open {
        zones.push(FocusZone::LogDrawer);
    }
    if zones.is_empty() {
        return;
    }
    let cur = zones.iter().position(|&z| z == state.focus).unwrap_or(0);
    let next = if forward {
        (cur + 1) % zones.len()
    } else {
        (cur + zones.len() - 1) % zones.len()
    };
    state.focus = zones[next];
}

fn scroll_focused_zone(state: &mut TuiState, delta: isize) {
    match state.focus {
        FocusZone::Sidebar => {
            let len = state.visible_sidebar_nodes().len();
            if len > 0 {
                let cur = state.sidebar_selected_idx as isize + delta;
                state.sidebar_selected_idx = cur.clamp(0, (len - 1) as isize) as usize;
            }
        }
        FocusZone::LogDrawer => {
            let len = crate::tui::ui::log_drawer::filtered_logs(state).len();
            if len > 0 {
                state.log_auto_scroll = false;
                let cur = state.log_selected_idx as isize + delta;
                state.log_selected_idx = cur.clamp(0, (len - 1) as isize) as usize;
                let next_off = state.log_scroll_offset as isize + delta;
                state.log_scroll_offset = next_off.max(0) as usize;
            }
        }
        FocusZone::SidePanel => {
            if state.side_panel == SidePanelKind::TurnChanges {
                if delta < 0 {
                    state.turn_changes_panel.diff_scroll = state
                        .turn_changes_panel
                        .diff_scroll
                        .saturating_sub(delta.unsigned_abs());
                } else {
                    state.turn_changes_panel.diff_scroll = state
                        .turn_changes_panel
                        .diff_scroll
                        .saturating_add(delta as usize);
                }
            } else if state.side_panel == SidePanelKind::GitStatus {
                if delta < 0 {
                    state.git_panel.diff_scroll = state
                        .git_panel
                        .diff_scroll
                        .saturating_sub(delta.unsigned_abs());
                } else {
                    state.git_panel.diff_scroll =
                        state.git_panel.diff_scroll.saturating_add(delta as usize);
                }
            }
        }
        FocusZone::PrimaryPane | FocusZone::SecondaryPane => {
            let pane = state.focused_pane_target();
            let ps = state.pane_state_mut(pane);
            if delta < 0 {
                ps.stick_to_bottom = false;
                ps.scroll_offset = ps.scroll_offset.saturating_sub(delta.unsigned_abs());
            } else {
                let next = (ps.scroll_offset + delta as usize).min(ps.max_scroll);
                ps.scroll_offset = next;
                if next >= ps.max_scroll {
                    ps.stick_to_bottom = true;
                }
            }
        }
    }
}

fn jump_focused_zone(state: &mut TuiState, top: bool) {
    match state.focus {
        FocusZone::Sidebar => {
            let len = state.visible_sidebar_nodes().len();
            state.sidebar_selected_idx = if top || len == 0 { 0 } else { len - 1 };
        }
        FocusZone::LogDrawer => {
            if top {
                state.log_auto_scroll = false;
                state.log_scroll_offset = 0;
                state.log_selected_idx = 0;
            } else {
                state.log_auto_scroll = true;
            }
        }
        FocusZone::SidePanel => {
            if state.side_panel == SidePanelKind::TurnChanges {
                state.turn_changes_panel.diff_scroll = if top { 0 } else { usize::MAX / 2 };
            } else if state.side_panel == SidePanelKind::GitStatus {
                state.git_panel.diff_scroll = if top { 0 } else { usize::MAX / 2 };
            }
        }
        FocusZone::PrimaryPane | FocusZone::SecondaryPane => {
            let pane = state.focused_pane_target();
            let ps = state.pane_state_mut(pane);
            if top {
                ps.stick_to_bottom = false;
                ps.scroll_offset = 0;
            } else {
                ps.stick_to_bottom = true;
                ps.scroll_offset = ps.max_scroll;
            }
        }
    }
}

fn toggle_focused_or_latest_card(state: &mut TuiState) {
    let Some(tid) = state.focused_tab_id().map(str::to_string) else {
        return;
    };
    let pane = state.focused_pane_target();
    let focused_idx = state.pane_state(pane).focused_item_idx;
    if let Some(list) = state.timelines.get_mut(&tid) {
        let target_idx = focused_idx.or_else(|| {
            list.iter()
                .rposition(|it| matches!(it, TimelineItem::Thought { .. } | TimelineItem::Tool { .. }))
        });
        if let Some(idx) = target_idx
            && let Some(item) = list.get_mut(idx)
        {
            match item {
                TimelineItem::Thought { collapsed, .. }
                | TimelineItem::Tool { collapsed, .. } => {
                    *collapsed = !*collapsed;
                }
                _ => {}
            }
        }
    }
}

fn copy_focused_content(state: &mut TuiState, sel: Option<&PaneSelection>) {
    if let Some(s) = sel
        && s.moved
    {
        return;
    }
    let Some(tid) = state.focused_tab_id().map(str::to_string) else {
        return;
    };
    let text = state
        .timelines
        .get(&tid)
        .and_then(|list| {
            list.iter().rev().find_map(|item| match item {
                TimelineItem::Assistant { text, .. } => Some(text.clone()),
                TimelineItem::User { text, .. } => Some(text.clone()),
                TimelineItem::Thought { text, .. } => Some(text.clone()),
                _ => None,
            })
        })
        .or_else(|| {
            state
                .sessions
                .get(&tid)
                .map(|s| s.cwd.display().to_string())
        });
    if let Some(t) = text {
        if clipboard::copy_text(&t).is_ok() {
            state.set_toast("已复制最新消息到剪贴板 (OSC52/系统)");
        } else {
            state.set_toast("剪贴板复制失败");
        }
    }
}

fn handle_modal_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    if key.code == KeyCode::Esc {
        if matches!(state.modal, ActiveModal::DirectoryPicker(_)) {
            if let ActiveModal::DirectoryPicker(dp) = &mut state.modal
                && (dp.editing_path || dp.creating_folder)
            {
                dp.editing_path = false;
                dp.creating_folder = false;
                return;
            }
            // Return to NewSessionModal if directory picker was open
            open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::New, None);
            return;
        }
        state.modal = ActiveModal::None;
        return;
    }

    let modal_clone = state.modal.clone();
    match modal_clone {
        ActiveModal::CommandPalette(cp) => {
            let items = filtered_command_palette_items(state, cp.query.as_str());
            let len = items.len();
            if key.code == KeyCode::Down
                || (key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('n'))
            {
                if len > 0
                    && let ActiveModal::CommandPalette(cp_mut) = &mut state.modal
                {
                    cp_mut.selected_idx = (cp_mut.selected_idx + 1) % len;
                }
                return;
            }
            if key.code == KeyCode::Up
                || (key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('p'))
            {
                if len > 0
                    && let ActiveModal::CommandPalette(cp_mut) = &mut state.modal
                {
                    cp_mut.selected_idx = (cp_mut.selected_idx + len - 1) % len;
                }
                return;
            }
            if key.code == KeyCode::Enter {
                if let Some(item) = items.get(cp.selected_idx).cloned() {
                    state.modal = ActiveModal::None;
                    execute_palette_item(state, api, tx, &item.id);
                }
                return;
            }
            if let ActiveModal::CommandPalette(cp_mut) = &mut state.modal
                && cp_mut.query.handle_key(key)
            {
                cp_mut.selected_idx = 0;
            }
        }
        ActiveModal::ConfigSelect(_) => {
            if let ActiveModal::ConfigSelect(cs) = &mut state.modal {
                let len = cs.options.len();
                if len == 0 {
                    return;
                }
                if key.code == KeyCode::Down || key.code == KeyCode::Char('j') {
                    cs.selected_idx = (cs.selected_idx + 1) % len;
                } else if key.code == KeyCode::Up || key.code == KeyCode::Char('k') {
                    cs.selected_idx = (cs.selected_idx + len - 1) % len;
                } else if key.code == KeyCode::Enter {
                    let (val, _, _) = cs.options[cs.selected_idx].clone();
                    let tid = cs.tab_id.clone();
                    let cfg_id = cs.config_id.clone();
                    let pane = state.focused_pane_target();
                    state.modal = ActiveModal::None;
                    let api_c = Arc::clone(api);
                    let tx_c = tx.clone();
                    tokio::spawn(async move {
                        let res = api_c
                            .set_config_option(
                                &tid,
                                &SetConfigOptionRequest {
                                    config_id: cfg_id,
                                    value: ConfigOptionInputValue::Str(val),
                                },
                            )
                            .await
                            .map(|_| ())
                            .map_err(|e| e.to_string());
                        let _ = tx_c.send(AsyncEvent::ConfigUpdated { pane, result: res });
                    });
                }
            }
        }
        ActiveModal::NewSession(_) => {
            handle_new_session_modal_key(key, state, api, tx);
        }
        ActiveModal::DirectoryPicker(_) => {
            handle_dir_picker_key(key, state, api, tx);
        }
        ActiveModal::ApprovalCenter(_) => {
            handle_approval_center_key(key, state, api, tx);
        }
        ActiveModal::AgentsConfig(_) => {
            handle_agents_config_key(key, state, api, tx);
        }
        ActiveModal::QuotaOverview(_) => {
            handle_quota_overview_key(key, state, api, tx);
        }
        ActiveModal::SessionCollab(_) => {
            handle_session_collab_key(key, state, api, tx);
        }
        ActiveModal::None => {}
    }
}

fn open_session_collab_modal(state: &mut TuiState, tab_id: &str) {
    if let Some(s) = state.sessions.get(tab_id) {
        state.modal = ActiveModal::SessionCollab(SessionCollabModalState::from_session(s));
    }
}

fn spawn_apply_session_collab(
    sc: &mut SessionCollabModalState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    if !sc.can_apply_live() || sc.saving {
        sc.error = Some("当前会话未注入 Loopback MCP 或不支持热启用，请保存到 .agents/hub.json 后新建会话".to_string());
        return;
    }
    sc.saving = true;
    sc.error = None;
    sc.notice = None;
    let tid = sc.tab_id.clone();
    let cfg = sc.build_collaboration_config();
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .update_session_collaboration(&tid, &cfg)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::SessionCollabUpdated(res));
    });
}

fn spawn_save_session_collab_project(
    sc: &mut SessionCollabModalState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    if sc.is_child_session || sc.saving {
        return;
    }
    sc.saving = true;
    sc.error = None;
    sc.notice = None;
    let cwd = sc.cwd.clone();
    let cfg = sc.build_collaboration_config();
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .save_project_collaboration(&cwd, &cfg)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::ProjectCollabSaved(res));
    });
}

fn toggle_session_collab_agent(
    sc: &mut SessionCollabModalState,
    agents: &[AgentInfo],
    target_id: &str,
) {
    let eligible: Vec<String> = agents
        .iter()
        .filter(|a| a.allow_as_sub_agent)
        .map(|a| a.id.clone())
        .collect();
    let mut current = sc.allowed_sub_agents.clone().unwrap_or(eligible);
    if let Some(pos) = current.iter().position(|id| id == target_id) {
        current.remove(pos);
    } else {
        current.push(target_id.to_string());
    }
    sc.allowed_sub_agents = Some(current);
    sc.error = None;
}

fn handle_session_collab_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    if key.code == KeyCode::Esc {
        state.modal = ActiveModal::None;
        return;
    }
    let ActiveModal::SessionCollab(sc) = &mut state.modal else {
        return;
    };
    if sc.is_child_session {
        return;
    }
    match key.code {
        KeyCode::Char('e') | KeyCode::Char(' ') => sc.toggle_enabled(),
        KeyCode::Char('m') => sc.cycle_mode(),
        KeyCode::Char('d') => sc.cycle_depth(),
        KeyCode::Char('f') => sc.cycle_fan_out(),
        KeyCode::Char('i') => sc.cycle_idle(),
        KeyCode::Char('s') => spawn_save_session_collab_project(sc, api, tx),
        KeyCode::Enter => spawn_apply_session_collab(sc, api, tx),
        _ => {}
    }
}

fn handle_new_session_modal_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let agents_len = state.agents.len();
    let ActiveModal::NewSession(ns) = &mut state.modal else {
        return;
    };

    if key.code == KeyCode::Tab {
        if ns.tab == NewModalTab::New {
            ns.focus = match ns.focus {
                NewModalFocus::AgentList => NewModalFocus::CwdInput,
                _ => NewModalFocus::AgentList,
            };
        } else {
            ns.focus = match ns.focus {
                NewModalFocus::HistoryList => NewModalFocus::HistoryQuery,
                _ => NewModalFocus::HistoryList,
            };
        }
        return;
    }

    if key.modifiers == KeyModifiers::ALT && key.code == KeyCode::Char('1') {
        ns.tab = NewModalTab::New;
        ns.focus = NewModalFocus::AgentList;
        return;
    }
    if key.modifiers == KeyModifiers::ALT && key.code == KeyCode::Char('2') {
        ns.tab = NewModalTab::History;
        ns.focus = NewModalFocus::HistoryList;
        if let Some(a) = state.agents.get(ns.agent_idx) {
            ns.history_loading = true;
            spawn_fetch_history(api, tx, a.id.clone(), None, None, false);
        }
        return;
    }

    if ns.tab == NewModalTab::New {
        match ns.focus {
            NewModalFocus::AgentList => {
                if (key.code == KeyCode::Down || key.code == KeyCode::Char('j')) && agents_len > 0 {
                    ns.agent_idx = (ns.agent_idx + 1) % agents_len;
                } else if (key.code == KeyCode::Up || key.code == KeyCode::Char('k')) && agents_len > 0 {
                    ns.agent_idx = (ns.agent_idx + agents_len - 1) % agents_len;
                } else if key.code == KeyCode::Char('b') || key.code == KeyCode::Char('o') {
                    let cur = ns.cwd.as_str().to_string();
                    open_directory_picker(state, api, tx, Some(cur));
                } else if key.code == KeyCode::Enter {
                    submit_new_session_from_modal(state, api, tx);
                }
            }
            NewModalFocus::CwdInput => {
                if key.code == KeyCode::Enter {
                    submit_new_session_from_modal(state, api, tx);
                    return;
                }
                if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('o') {
                    let cur = ns.cwd.as_str().to_string();
                    open_directory_picker(state, api, tx, Some(cur));
                    return;
                }
                if ns.cwd.handle_key(key) {
                    let p = PathBuf::from(ns.cwd.as_str().trim());
                    if p.is_absolute() {
                        spawn_check_project(api, tx, p);
                    }
                }
            }
            _ => {}
        }
    } else if ns.manual_mode {
        if key.code == KeyCode::Enter {
            let sid = ns.manual_session_id.as_str().trim().to_string();
            let cwd_s = ns.cwd.as_str().trim().to_string();
            let target = ns.target_pane;
            let mode = ns.restore_mode;
            let collab_override = ns.collaboration_override_if_dirty();
            if let Some(a) = state.agents.get(ns.agent_idx)
                && !sid.is_empty()
                && !cwd_s.is_empty()
            {
                let req = LoadHistoricalSessionRequest {
                    agent_id: a.id.clone(),
                    session_id: sid,
                    cwd: PathBuf::from(cwd_s),
                    title: None,
                    updated_at: None,
                    mode,
                    collaboration_override: collab_override,
                };
                ns.submitting = true;
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    let res = api_c
                        .load_historical_session(&req)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx_c.send(AsyncEvent::SessionCreated {
                        target_pane: target,
                        result: res,
                    });
                });
            }
            return;
        }
        ns.manual_session_id.handle_key(key);
    } else {
        match ns.focus {
            NewModalFocus::HistoryQuery => {
                if key.code == KeyCode::Enter {
                    ns.focus = NewModalFocus::HistoryList;
                } else {
                    ns.history_query.handle_key(key);
                    ns.history_selected_idx = 0;
                }
            }
            _ => {
                let q = ns.history_query.as_str().trim().to_ascii_lowercase();
                let filtered: Vec<_> = ns
                    .history_items
                    .iter()
                    .filter(|item| {
                        q.is_empty()
                            || item.title.as_deref().is_some_and(|t| t.to_ascii_lowercase().contains(&q))
                            || item.cwd.to_string_lossy().to_ascii_lowercase().contains(&q)
                            || item.session_id.to_ascii_lowercase().contains(&q)
                    })
                    .cloned()
                    .collect();
                let len = filtered.len();
                if (key.code == KeyCode::Down || key.code == KeyCode::Char('j')) && len > 0 {
                    ns.history_selected_idx = (ns.history_selected_idx + 1) % len;
                } else if (key.code == KeyCode::Up || key.code == KeyCode::Char('k')) && len > 0 {
                    ns.history_selected_idx = (ns.history_selected_idx + len - 1) % len;
                } else if key.code == KeyCode::Char('/') {
                    ns.focus = NewModalFocus::HistoryQuery;
                } else if key.code == KeyCode::Enter && len > 0 {
                    let item = filtered[ns.history_selected_idx.min(len - 1)].clone();
                    let target = ns.target_pane;
                    let mode = ns.restore_mode;
                    let collab_override = ns.collaboration_override_if_dirty();
                    if let Some(active_tid) = item.active_tab_id
                        && state.sessions.contains_key(&active_tid)
                    {
                        state.select_tab(&active_tid, target);
                        state.modal = ActiveModal::None;
                        return;
                    }
                    let req = LoadHistoricalSessionRequest {
                        agent_id: item.agent_id,
                        session_id: item.session_id,
                        cwd: item.cwd,
                        title: item.title,
                        updated_at: item.updated_at,
                        mode,
                        collaboration_override: collab_override,
                    };
                    let api_c = Arc::clone(api);
                    let tx_c = tx.clone();
                    tokio::spawn(async move {
                        let res = api_c
                            .load_historical_session(&req)
                            .await
                            .map_err(|e| e.to_string());
                        let _ = tx_c.send(AsyncEvent::SessionCreated {
                            target_pane: target,
                            result: res,
                        });
                    });
                }
            }
        }
    }
}

fn submit_new_session_from_modal(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let agents = state.agents.clone();
    let ActiveModal::NewSession(ns) = &mut state.modal else {
        return;
    };
    let Some(agent) = agents.get(ns.agent_idx) else {
        ns.error = Some("请选择一个 ACP Agent".to_string());
        return;
    };
    let cwd_s = ns.cwd.as_str().trim().to_string();
    if cwd_s.is_empty() {
        ns.error = Some("请输入或选择工作目录".to_string());
        return;
    }
    ns.submitting = true;
    ns.error = None;
    let collab_override = ns.collaboration_override_if_dirty();
    let target_pane = ns.target_pane;
    spawn_create_session(
        api,
        tx,
        agent.id.clone(),
        PathBuf::from(cwd_s),
        target_pane,
        collab_override,
    );
}

fn handle_dir_picker_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let ActiveModal::DirectoryPicker(dp) = &mut state.modal else {
        return;
    };

    if dp.editing_path {
        if key.code == KeyCode::Enter {
            dp.editing_path = false;
            let p = dp.path_jump.as_str().trim().to_string();
            let hidden = dp.show_hidden;
            if !p.is_empty() {
                dp.loading = true;
                spawn_browse_dir(api, tx, Some(p), hidden);
            }
            return;
        }
        dp.path_jump.handle_key(key);
        return;
    }

    if dp.creating_folder {
        if key.code == KeyCode::Enter {
            let name = dp.new_folder_name.as_str().trim().to_string();
            if let Some(b) = &dp.browse
                && !name.is_empty()
            {
                let parent = b.current_path.clone();
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    let res = api_c
                        .create_directory(&parent, &name)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx_c.send(AsyncEvent::DirCreated(res));
                });
            }
            return;
        }
        dp.new_folder_name.handle_key(key);
        return;
    }

    if dp.focus == DirPickerFocus::Filter {
        if key.code == KeyCode::Enter || key.code == KeyCode::Down {
            dp.focus = DirPickerFocus::Entries;
            return;
        }
        dp.filter.handle_key(key);
        dp.entry_idx = 0;
        return;
    }

    if key.code == KeyCode::Char('/') {
        dp.focus = DirPickerFocus::Filter;
        return;
    }

    if key.code == KeyCode::Char(' ') {
        if let Some(b) = &dp.browse {
            let chosen = b.current_path.display().to_string();
            open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::New, None);
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.cwd.set_text(chosen.clone());
                spawn_check_project(api, tx, PathBuf::from(chosen));
            }
        }
        return;
    }

    if key.code == KeyCode::Backspace || key.code == KeyCode::Left {
        if let Some(b) = &dp.browse
            && let Some(parent) = &b.parent_path
        {
            let p = parent.display().to_string();
            let hidden = dp.show_hidden;
            dp.loading = true;
            spawn_browse_dir(api, tx, Some(p), hidden);
        }
        return;
    }

    let q = dp.filter.as_str().trim().to_ascii_lowercase();
    let entries: Vec<_> = dp
        .browse
        .as_ref()
        .map(|b| {
            b.entries
                .iter()
                .filter(|e| q.is_empty() || e.name.to_ascii_lowercase().contains(&q))
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    if !entries.is_empty() {
        if key.code == KeyCode::Down || key.code == KeyCode::Char('j') {
            dp.entry_idx = (dp.entry_idx + 1) % entries.len();
        } else if key.code == KeyCode::Up || key.code == KeyCode::Char('k') {
            dp.entry_idx = (dp.entry_idx + entries.len() - 1) % entries.len();
        } else if key.code == KeyCode::Enter {
            let target = entries[dp.entry_idx.min(entries.len() - 1)]
                .path
                .display()
                .to_string();
            let hidden = dp.show_hidden;
            dp.loading = true;
            spawn_browse_dir(api, tx, Some(target), hidden);
        }
    }
}

fn handle_approval_center_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let elicits = state.all_pending_elicitations();
    let perms = state.all_pending_permissions();
    let total = elicits.len() + perms.len();
    if total == 0 {
        return;
    }
    let ActiveModal::ApprovalCenter(ac) = &mut state.modal else {
        return;
    };
    if key.code == KeyCode::Down || key.code == KeyCode::Char('j') {
        ac.selected_idx = (ac.selected_idx + 1) % total;
        ac.selected_option_idx = 0;
    } else if key.code == KeyCode::Up || key.code == KeyCode::Char('k') {
        ac.selected_idx = (ac.selected_idx + total - 1) % total;
        ac.selected_option_idx = 0;
    } else if ac.selected_idx >= elicits.len() {
        let p_idx = ac.selected_idx - elicits.len();
        let (_, req) = &perms[p_idx];
        let olen = req.options.len();
        if olen > 0 {
            if key.code == KeyCode::Right || key.code == KeyCode::Char('l') {
                ac.selected_option_idx = (ac.selected_option_idx + 1) % olen;
            } else if key.code == KeyCode::Left || key.code == KeyCode::Char('h') {
                ac.selected_option_idx = (ac.selected_option_idx + olen - 1) % olen;
            } else if key.code == KeyCode::Enter {
                let req_id = req.request_id.clone();
                let opt_id = req.options[ac.selected_option_idx.min(olen - 1)]
                    .option_id
                    .clone();
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    if let Err(e) = api_c
                        .resolve_permission(
                            &req_id,
                            &PermissionDecisionRequest::Selected { option_id: opt_id },
                        )
                        .await
                    {
                        let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                    }
                });
            }
        }
    }
}

fn handle_agents_config_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let agents_copy = state.agents.clone();
    let ActiveModal::AgentsConfig(ag) = &mut state.modal else {
        return;
    };

    if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('s') {
        submit_agent_config_form(ag, api, tx);
        return;
    }
    if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('t') {
        trigger_test_agent_quota(ag, api, tx);
        return;
    }

    if key.code == KeyCode::Tab {
        ag.focus = match ag.focus {
            AgentModalFocus::List => {
                if ag.creating {
                    AgentModalFocus::Id
                } else {
                    AgentModalFocus::Name
                }
            }
            AgentModalFocus::Id => AgentModalFocus::Name,
            AgentModalFocus::Name => AgentModalFocus::Description,
            AgentModalFocus::Description => AgentModalFocus::Command,
            AgentModalFocus::Command => AgentModalFocus::Args,
            AgentModalFocus::Args => AgentModalFocus::ContextWindow,
            AgentModalFocus::ContextWindow => AgentModalFocus::ReadOnlyMode,
            AgentModalFocus::ReadOnlyMode => AgentModalFocus::ReadWriteMode,
            AgentModalFocus::ReadWriteMode => AgentModalFocus::SubDefaultModel,
            AgentModalFocus::SubDefaultModel => AgentModalFocus::SubAllowedModels,
            AgentModalFocus::SubAllowedModels => AgentModalFocus::QuotaCommand,
            AgentModalFocus::QuotaCommand => AgentModalFocus::QuotaArgs,
            AgentModalFocus::QuotaArgs => AgentModalFocus::QuotaTimeout,
            AgentModalFocus::QuotaTimeout => AgentModalFocus::QuotaCacheTtl,
            AgentModalFocus::QuotaCacheTtl => AgentModalFocus::AllowAsSubAgent,
            AgentModalFocus::AllowAsSubAgent => AgentModalFocus::EnvText,
            AgentModalFocus::EnvText => AgentModalFocus::List,
        };
        return;
    }

    match ag.focus {
        AgentModalFocus::List => {
            if key.code == KeyCode::Char('n') {
                ag.reset_to_new();
            } else if !agents_copy.is_empty() {
                if key.code == KeyCode::Down || key.code == KeyCode::Char('j') {
                    let next = (ag.selected_list_idx + 1) % agents_copy.len();
                    ag.load_agent(next, &agents_copy[next]);
                } else if key.code == KeyCode::Up || key.code == KeyCode::Char('k') {
                    let next = (ag.selected_list_idx + agents_copy.len() - 1) % agents_copy.len();
                    ag.load_agent(next, &agents_copy[next]);
                } else if key.code == KeyCode::Enter {
                    ag.focus = AgentModalFocus::Name;
                }
            }
        }
        AgentModalFocus::Id if ag.creating => {
            ag.id.handle_key(key);
        }
        AgentModalFocus::Name => {
            ag.name.handle_key(key);
        }
        AgentModalFocus::Description => {
            ag.description.handle_key(key);
        }
        AgentModalFocus::Command => {
            ag.command.handle_key(key);
        }
        AgentModalFocus::Args => {
            ag.args.handle_key(key);
        }
        AgentModalFocus::ContextWindow => {
            ag.context_window.handle_key(key);
        }
        AgentModalFocus::ReadOnlyMode => {
            ag.read_only_mode.handle_key(key);
        }
        AgentModalFocus::ReadWriteMode => {
            ag.read_write_mode.handle_key(key);
        }
        AgentModalFocus::SubDefaultModel => {
            ag.sub_default_model.handle_key(key);
        }
        AgentModalFocus::SubAllowedModels => {
            ag.sub_allowed_models.handle_key(key);
        }
        AgentModalFocus::QuotaCommand => {
            ag.quota_command.handle_key(key);
        }
        AgentModalFocus::QuotaArgs => {
            ag.quota_args.handle_key(key);
        }
        AgentModalFocus::QuotaTimeout => {
            ag.quota_timeout.handle_key(key);
        }
        AgentModalFocus::QuotaCacheTtl => {
            ag.quota_cache_ttl.handle_key(key);
        }
        AgentModalFocus::AllowAsSubAgent => {
            if key.code == KeyCode::Char(' ') || key.code == KeyCode::Enter {
                ag.allow_as_sub_agent = !ag.allow_as_sub_agent;
            }
        }
        AgentModalFocus::EnvText => {
            if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                ag.env_lines.insert_char('\n');
            } else {
                ag.env_lines.handle_key(key);
            }
        }
        _ => {}
    }
}

fn split_shell_args(raw: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                result.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        result.push(cur);
    }
    result
}

fn submit_agent_config_form(
    ag: &mut AgentsConfigModalState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let id = ag.id.as_str().trim().to_string();
    let name = ag.name.as_str().trim().to_string();
    let command = ag.command.as_str().trim().to_string();
    if id.is_empty() || name.is_empty() || command.is_empty() {
        ag.error = Some("ID、显示名称与 Command 均为必填项".to_string());
        return;
    }
    let cw_raw = ag.context_window.as_str().trim();
    let context_window = if cw_raw.is_empty() {
        None
    } else {
        match cw_raw.parse::<u64>() {
            Ok(v) if v > 0 => Some(v),
            _ => {
                ag.error = Some("Context Window 必须为正整数".to_string());
                return;
            }
        }
    };
    let mut env = HashMap::new();
    for line in ag.env_lines.as_str().lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let kt = k.trim();
            if !kt.is_empty() {
                env.insert(kt.to_string(), v.to_string());
            }
        }
    }

    let ro_mode = ag.read_only_mode.as_str().trim().to_string();
    let rw_mode = ag.read_write_mode.as_str().trim().to_string();
    let sub_agent_modes = Some(crate::config::SubAgentModeMapping {
        read_only: (!ro_mode.is_empty()).then_some(ro_mode),
        read_write: (!rw_mode.is_empty()).then_some(rw_mode),
    });

    let def_model = ag.sub_default_model.as_str().trim().to_string();
    let mut allowed_models: Vec<String> = Vec::new();
    for part in ag.sub_allowed_models.as_str().split([',', ';', '\n']) {
        let trimmed = part.trim();
        if !trimmed.is_empty()
            && !allowed_models
                .iter()
                .any(|x| x.eq_ignore_ascii_case(trimmed))
        {
            allowed_models.push(trimmed.to_string());
        }
    }
    let sub_agent_models = crate::config::SubAgentModelConfig {
        default_model: (!def_model.is_empty()).then_some(def_model),
        allowed_models: (!allowed_models.is_empty()).then_some(allowed_models),
    }
    .normalized();
    if let Err(err) = sub_agent_models.validate(&format!("Agent '{id}'")) {
        ag.error = Some(err.to_string());
        return;
    }

    let quota = match parse_draft_quota_from_form(ag) {
        Ok(q) => q,
        Err(msg) => {
            ag.error = Some(msg);
            return;
        }
    };

    let req = AgentUpsertRequest {
        id: id.clone(),
        name,
        description: ag.description.as_str().trim().to_string(),
        command,
        args: split_shell_args(ag.args.as_str()),
        env,
        context_window,
        allow_as_sub_agent: Some(ag.allow_as_sub_agent),
        sub_agent_modes,
        sub_agent_models: Some(sub_agent_models),
        quota: Some(quota),
    };

    let created = ag.creating;
    let edit_id = ag.editing_id.clone().unwrap_or(id);
    ag.saving = true;
    ag.error = None;
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = if created {
            api_c.create_agent(&req).await
        } else {
            api_c.update_agent(&edit_id, &req).await
        }
        .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::AgentSaved {
            created,
            result: res,
        });
    });
}

fn parse_draft_quota_from_form(
    ag: &AgentsConfigModalState,
) -> std::result::Result<Option<AgentQuotaConfig>, String> {
    let cmd = ag.quota_command.as_str().trim().to_string();
    let args = split_shell_args(ag.quota_args.as_str());
    if cmd.is_empty() {
        if !args.is_empty() {
            return Err("已填写额度命令参数，请同时填写额度查询命令".to_string());
        }
        return Ok(None);
    }
    let timeout_raw = ag.quota_timeout.as_str().trim();
    let timeout_ms = if timeout_raw.is_empty() {
        None
    } else {
        match timeout_raw.parse::<u64>() {
            Ok(v) if (1_000..=60_000).contains(&v) => Some(v),
            _ => return Err("额度超时须为 1000 ~ 60000 之间的整数（毫秒）".to_string()),
        }
    };
    let ttl_raw = ag.quota_cache_ttl.as_str().trim();
    let cache_ttl_secs = if ttl_raw.is_empty() {
        None
    } else {
        match ttl_raw.parse::<u64>() {
            Ok(v) if v <= 3_600 => Some(v),
            _ => return Err("缓存 TTL 须为 0 ~ 3600 之间的整数（秒）".to_string()),
        }
    };
    Ok(Some(AgentQuotaConfig {
        command: cmd,
        args,
        env: ag.quota_env.clone(),
        timeout_ms,
        cache_ttl_secs,
    }))
}

fn trigger_test_agent_quota(
    ag: &mut AgentsConfigModalState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    ag.quota_test_error = None;
    ag.quota_test_result = None;
    let quota = match parse_draft_quota_from_form(ag) {
        Ok(Some(q)) => q,
        Ok(None) => {
            ag.quota_test_error = Some("请先填写额度查询命令后再测试".to_string());
            return;
        }
        Err(msg) => {
            ag.quota_test_error = Some(msg);
            return;
        }
    };
    let mut env = HashMap::new();
    for line in ag.env_lines.as_str().lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let kt = k.trim();
            if !kt.is_empty() {
                env.insert(kt.to_string(), v.to_string());
            }
        }
    }
    let req = TestAgentQuotaRequest {
        agent_id: (!ag.id.as_str().trim().is_empty()).then(|| ag.id.as_str().trim().to_string()),
        agent_name: (!ag.name.as_str().trim().is_empty())
            .then(|| ag.name.as_str().trim().to_string()),
        agent_command: (!ag.command.as_str().trim().is_empty())
            .then(|| ag.command.as_str().trim().to_string()),
        agent_env: Some(env),
        quota,
    };
    ag.testing_quota = true;
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c.test_agent_quota(&req).await.map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::AgentQuotaTested(res));
    });
}

fn open_quota_overview_modal(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    refresh: bool,
) {
    state.modal = ActiveModal::QuotaOverview(QuotaOverviewModalState {
        selected_idx: 0,
        loading: true,
        refreshing_ids: std::collections::HashSet::new(),
        error: None,
    });
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .fetch_all_agent_quotas(refresh)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::QuotasLoaded(res));
    });
}

fn spawn_refresh_single_quota(
    state: &mut TuiState,
    agent_id: String,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    if let ActiveModal::QuotaOverview(qm) = &mut state.modal {
        qm.refreshing_ids.insert(agent_id.clone());
        qm.error = None;
    }
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .fetch_agent_quota(&agent_id, true)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::AgentQuotaLoaded {
            agent_id,
            result: res,
        });
    });
}

fn handle_quota_overview_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let agent_ids: Vec<String> = state.agents.iter().map(|a| a.id.clone()).collect();
    let count = agent_ids.len();
    match key.code {
        KeyCode::Down | KeyCode::Char('j') if count > 0 => {
            if let ActiveModal::QuotaOverview(qm) = &mut state.modal {
                qm.selected_idx = (qm.selected_idx + 1) % count;
            }
        }
        KeyCode::Up | KeyCode::Char('k') if count > 0 => {
            if let ActiveModal::QuotaOverview(qm) = &mut state.modal {
                qm.selected_idx = (qm.selected_idx + count - 1) % count;
            }
        }
        KeyCode::Char('R') => {
            open_quota_overview_modal(state, api, tx, true);
        }
        KeyCode::Char('r') if count > 0 => {
            let idx = if let ActiveModal::QuotaOverview(qm) = &state.modal {
                qm.selected_idx.min(count - 1)
            } else {
                0
            };
            spawn_refresh_single_quota(state, agent_ids[idx].clone(), api, tx);
        }
        KeyCode::Char('e') | KeyCode::Enter if count > 0 => {
            let idx = if let ActiveModal::QuotaOverview(qm) = &state.modal {
                qm.selected_idx.min(count - 1)
            } else {
                0
            };
            let target = agent_ids[idx].clone();
            state.modal = ActiveModal::AgentsConfig(AgentsConfigModalState::from_agents(
                &state.agents,
                Some(&target),
            ));
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_mouse_event(
    mouse: MouseEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    guard: &mut TerminalGuard,
    hits: &HitMap,
    selection: &mut Option<PaneSelection>,
    drag_action: &mut DragAction,
    outcome: &UiRenderOutcome,
) {
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            if let Some(target) = hits.scroll_at(mouse.column, mouse.row) {
                apply_scroll_wheel(state, target, -3);
            }
        }
        MouseEventKind::ScrollDown => {
            if let Some(target) = hits.scroll_at(mouse.column, mouse.row) {
                apply_scroll_wheel(state, target, 3);
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if matches!(state.modal, ActiveModal::None) {
                if let Some(hit) = hits.hit_test(mouse.column, mouse.row) {
                    match hit {
                        HitTarget::SidebarResizeHandle => {
                            *drag_action = DragAction::ResizeSidebar;
                            return;
                        }
                        HitTarget::SplitResizeHandle => {
                            *drag_action = DragAction::ResizeSplit;
                            return;
                        }
                        HitTarget::DrawerResizeHandle => {
                            *drag_action = DragAction::ResizeDrawer;
                            return;
                        }
                        _ => {}
                    }
                }
                if let Some(sel_reg) = hits.selectable_at(mouse.column, mouse.row) {
                    *selection = Some(PaneSelection::new(
                        sel_reg.pane,
                        sel_reg.rect,
                        mouse.column,
                        mouse.row,
                    ));
                    *drag_action = DragAction::SelectText;
                    return;
                }
            }
            *selection = None;
            *drag_action = DragAction::None;
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            let area = outcome.terminal_area;
            match *drag_action {
                DragAction::ResizeSidebar => {
                    let max_w = if area.width < 100 {
                        26
                    } else {
                        area.width.saturating_sub(36)
                    }
                    .max(20);
                    let base_x = outcome.sidebar_area.map(|r| r.x).unwrap_or(0);
                    let w = mouse.column.saturating_sub(base_x).saturating_add(1);
                    state.prefs.sidebar_width = w.clamp(20, max_w);
                    return;
                }
                DragAction::ResizeSplit => {
                    let panes = outcome.panes_area;
                    if outcome.split_vertical {
                        let total_h = panes.height.max(1);
                        let rel = mouse.row.saturating_sub(panes.y) as f32 / total_h as f32;
                        state.prefs.split_ratio = rel.clamp(0.25, 0.75);
                    } else {
                        let stage_w = panes.width.max(1);
                        let rel = mouse.column.saturating_sub(panes.x) as f32 / stage_w as f32;
                        state.prefs.split_ratio = rel.clamp(0.25, 0.75);
                    }
                    return;
                }
                DragAction::ResizeDrawer => {
                    let Some(drawer) = outcome.drawer_area else {
                        return;
                    };
                    let h = drawer.bottom().saturating_sub(mouse.row);
                    state.prefs.drawer_height = h.clamp(5, 28);
                    return;
                }
                DragAction::SelectText => {
                    if let Some(sel) = selection.as_mut() {
                        sel.update_focus(mouse.column, mouse.row);
                    }
                    return;
                }
                DragAction::None => {}
            }
        }
        MouseEventKind::Up(MouseButton::Left) => {
            if matches!(
                *drag_action,
                DragAction::ResizeSidebar | DragAction::ResizeSplit | DragAction::ResizeDrawer
            ) {
                state.save_prefs();
                *drag_action = DragAction::None;
                return;
            }
            if *drag_action == DragAction::SelectText {
                *drag_action = DragAction::None;
                if let Some(sel) = selection.as_mut() {
                    sel.dragging = false;
                    if sel.moved {
                        if !outcome.extracted_selection.is_empty() {
                            if clipboard::copy_text(&outcome.extracted_selection).is_ok() {
                                state.set_toast("已复制选中文本到剪贴板 (OSC52/系统)");
                            }
                        }
                        return;
                    }
                }
                *selection = None;
            }

            if let Some(target) = hits.hit_test(mouse.column, mouse.row).cloned() {
                dispatch_hit_target(target, state, api, tx, guard);
            }
        }
        _ => {}
    }
}

fn apply_scroll_wheel(state: &mut TuiState, target: ScrollTarget, delta: isize) {
    match target {
        ScrollTarget::PrimaryChat => {
            let ps = &mut state.primary_pane;
            if delta < 0 {
                ps.stick_to_bottom = false;
                ps.scroll_offset = ps.scroll_offset.saturating_sub(delta.unsigned_abs());
            } else {
                ps.scroll_offset = (ps.scroll_offset + delta as usize).min(ps.max_scroll);
                if ps.scroll_offset >= ps.max_scroll {
                    ps.stick_to_bottom = true;
                }
            }
        }
        ScrollTarget::SecondaryChat => {
            let ps = &mut state.secondary_pane;
            if delta < 0 {
                ps.stick_to_bottom = false;
                ps.scroll_offset = ps.scroll_offset.saturating_sub(delta.unsigned_abs());
            } else {
                ps.scroll_offset = (ps.scroll_offset + delta as usize).min(ps.max_scroll);
                if ps.scroll_offset >= ps.max_scroll {
                    ps.stick_to_bottom = true;
                }
            }
        }
        ScrollTarget::Sidebar => {
            let len = state.visible_sidebar_nodes().len();
            if len > 0 {
                let next = state.sidebar_selected_idx as isize + if delta > 0 { 1 } else { -1 };
                state.sidebar_selected_idx = next.clamp(0, (len - 1) as isize) as usize;
            }
        }
        ScrollTarget::LogDrawer => {
            state.log_auto_scroll = false;
            if delta < 0 {
                state.log_scroll_offset = state.log_scroll_offset.saturating_sub(delta.unsigned_abs());
            } else {
                state.log_scroll_offset += delta as usize;
            }
        }
    }
}

fn dispatch_hit_target(
    target: HitTarget,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    guard: &mut TerminalGuard,
) {
    match target {
        HitTarget::TopToggleSidebar => state.sidebar_collapsed = !state.sidebar_collapsed,
        HitTarget::TopCommandPalette => {
            state.modal = ActiveModal::CommandPalette(CommandPaletteState::default());
        }
        HitTarget::TopApprovalCenter => {
            state.modal = ActiveModal::ApprovalCenter(ApprovalCenterState::default());
        }
        HitTarget::TopToggleSplit => state.split_mode = !state.split_mode,
        HitTarget::TopSwapPanes => state.swap_panes(),
        HitTarget::TopToggleLogs => state.drawer_open = !state.drawer_open,
        HitTarget::TopQuota => {
            open_quota_overview_modal(state, api, tx, false);
        }
        HitTarget::TopAgentsConfig => {
            state.modal = ActiveModal::AgentsConfig(AgentsConfigModalState::from_agents(
                &state.agents,
                None,
            ));
        }
        HitTarget::TopToggleMouse => {
            state.mouse_capture = !state.mouse_capture;
            guard.set_mouse(state.mouse_capture);
        }
        HitTarget::TopToggleTheme => state.cycle_theme(),
        HitTarget::TopHistory => {
            open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::History, None);
        }
        HitTarget::TopNewSession => {
            open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::New, None);
        }
        HitTarget::SidebarSearch => {
            state.focus = FocusZone::Sidebar;
            state.mode = InteractionMode::Input;
        }
        HitTarget::SidebarFilter(f) => {
            state.sidebar_filter = f;
            state.sidebar_selected_idx = 0;
        }
        HitTarget::SidebarSelectSession(tid) => {
            state.select_tab(&tid, PaneTarget::Primary);
            if !state.hydrated_tabs.contains(&tid) {
                spawn_hydrate_tab(api, tx, tid);
            }
        }
        HitTarget::SidebarSplitSession(tid) | HitTarget::PaneOpenChildSplit(tid) => {
            state.open_in_split(&tid);
            if !state.hydrated_tabs.contains(&tid) {
                spawn_hydrate_tab(api, tx, tid);
            }
        }
        HitTarget::SidebarStopSession(tid) | HitTarget::PaneStopChild(tid) => {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                if let Err(e) = api_c.cancel_session(&tid).await {
                    let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                }
            });
        }
        HitTarget::SidebarCloseSession(tid) | HitTarget::PaneCloseChild(tid) => {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                if let Err(e) = api_c.close_session(&tid).await {
                    let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                }
            });
        }
        HitTarget::SidebarQuickAgent(aid) => {
            open_new_session_modal(state, api, tx, PaneTarget::Primary, NewModalTab::New, Some(&aid));
        }
        HitTarget::PaneFocus(p) => {
            state.focus = match p {
                PaneTarget::Primary => FocusZone::PrimaryPane,
                PaneTarget::Secondary => FocusZone::SecondaryPane,
            };
        }
        HitTarget::PaneComposer(p) => {
            state.focus = match p {
                PaneTarget::Primary => FocusZone::PrimaryPane,
                PaneTarget::Secondary => FocusZone::SecondaryPane,
            };
            state.mode = InteractionMode::Input;
        }
        HitTarget::PaneSend(p) => {
            let tid = match p {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                let text = state.pane_state(p).composer.as_str().trim().to_string();
                if !text.is_empty() {
                    submit_prompt_or_local_slash(state, api, tx, p, &tid, text);
                }
            }
        }
        HitTarget::PaneCopyCwd(p) => {
            let tid = match p {
                PaneTarget::Primary => state.active_tab_id.as_deref(),
                PaneTarget::Secondary => state.secondary_tab_id.as_deref(),
            };
            if let Some(tid) = tid
                && let Some(s) = state.sessions.get(tid)
                && crate::tui::clipboard::copy_text(&s.cwd.display().to_string()).is_ok()
            {
                state.set_toast("已复制工作目录路径");
            }
        }
        HitTarget::PaneSelectModel(p) => {
            let tid = match p {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                open_config_select_modal(
                    state,
                    &tid,
                    SessionConfigOptionCategory::Model,
                    "model",
                    "切换会话模型",
                );
            }
        }
        HitTarget::PaneSelectEffort(p) => {
            let tid = match p {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                open_config_select_modal(
                    state,
                    &tid,
                    SessionConfigOptionCategory::ThoughtLevel,
                    "effort",
                    "切换推理强度",
                );
            }
        }
        HitTarget::PaneSelectMode(p) => {
            let tid = match p {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                open_config_select_modal(
                    state,
                    &tid,
                    SessionConfigOptionCategory::Mode,
                    "mode",
                    "切换会话模式",
                );
            }
        }
        HitTarget::PaneEditCollab(p) => {
            let tid = match p {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                open_session_collab_modal(state, &tid);
            }
        }
        HitTarget::PaneToggleSplit(_) => state.split_mode = !state.split_mode,
        HitTarget::PaneSwap(_) => state.swap_panes(),
        HitTarget::PaneStop(p) => {
            let tid = match p {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    if let Err(e) = api_c.cancel_session(&tid).await {
                        let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                    }
                });
            }
        }
        HitTarget::PaneClose(p) => {
            let tid = match p {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    if let Err(e) = api_c.close_session(&tid).await {
                        let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                    }
                });
            }
        }
        HitTarget::PaneJumpParent(tid) | HitTarget::PaneJumpChild(tid) => {
            state.select_tab(&tid, PaneTarget::Primary);
            if !state.hydrated_tabs.contains(&tid) {
                spawn_hydrate_tab(api, tx, tid);
            }
        }
        HitTarget::PaneToggleCard { pane, item_idx } => {
            let tid = match pane {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid
                && let Some(list) = state.timelines.get_mut(&tid)
                && let Some(item) = list.get_mut(item_idx)
            {
                match item {
                    TimelineItem::Thought { collapsed, .. }
                    | TimelineItem::Tool { collapsed, .. } => *collapsed = !*collapsed,
                    _ => {}
                }
            }
        }
        HitTarget::PaneToggleDiffMode { pane, item_idx } => {
            let tid = match pane {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid
                && let Some(list) = state.timelines.get_mut(&tid)
                && let Some(TimelineItem::Tool { diff_split, .. }) = list.get_mut(item_idx)
            {
                *diff_split = !*diff_split;
            }
        }
        HitTarget::PaneScrollBottom(p) => {
            let ps = state.pane_state_mut(p);
            ps.stick_to_bottom = true;
            ps.scroll_offset = ps.max_scroll;
        }
        HitTarget::PaneQuickPrompt { pane, text } => {
            let tid = match pane {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                submit_prompt_or_local_slash(state, api, tx, pane, &tid, text);
            }
        }
        HitTarget::PaneSlashSelect { pane, idx } => {
            let tid = match pane {
                PaneTarget::Primary => state.active_tab_id.clone(),
                PaneTarget::Secondary => state.secondary_tab_id.clone(),
            };
            if let Some(tid) = tid {
                let text = state.pane_state(pane).composer.as_str().to_string();
                if let Some(session) = state.sessions.get(&tid)
                    && let Some(sq) = parse_slash_query(&text)
                {
                    let entries = build_slash_entries(session, &sq);
                    if let Some(entry) = entries.get(idx).cloned() {
                        execute_slash_entry(state, api, tx, pane, &tid, entry);
                    }
                }
            }
        }
        HitTarget::PanePermSelect {
            request_id,
            option_id,
        }
        | HitTarget::ModalApprovalOption {
            request_id,
            option_id,
        } => {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                if let Err(e) = api_c
                    .resolve_permission(
                        &request_id,
                        &PermissionDecisionRequest::Selected { option_id },
                    )
                    .await
                {
                    let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                }
            });
        }
        HitTarget::PanePermCancel { request_id }
        | HitTarget::ModalApprovalPermCancel { request_id } => {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                if let Err(e) = api_c
                    .resolve_permission(&request_id, &PermissionDecisionRequest::Cancelled)
                    .await
                {
                    let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                }
            });
        }
        HitTarget::PanePermToggleDetails(p) => {
            let ps = state.pane_state_mut(p);
            ps.perm_show_details = !ps.perm_show_details;
        }
        HitTarget::PaneElicitField { pane, field_idx } => {
            state.mode = InteractionMode::Input;
            if let Some(form) = &mut state.pane_state_mut(pane).elicit_form
                && let Some(field) = form.fields.get_mut(field_idx)
            {
                form.focused_field = field_idx;
                if let ElicitationFieldValue::Bool(b) = &mut field.value {
                    *b = !*b;
                }
            }
        }
        HitTarget::PaneElicitOption {
            pane,
            field_idx,
            opt_val,
        } => {
            if let Some(form) = &mut state.pane_state_mut(pane).elicit_form
                && let Some(field) = form.fields.get_mut(field_idx)
            {
                form.focused_field = field_idx;
                match &mut field.value {
                    ElicitationFieldValue::SingleSelect(cur) => {
                        if *cur == opt_val && !field.required {
                            cur.clear();
                        } else {
                            *cur = opt_val;
                        }
                        field.error = None;
                    }
                    ElicitationFieldValue::MultiSelect(sel) => {
                        if sel.contains(&opt_val) {
                            sel.retain(|x| x != &opt_val);
                        } else {
                            sel.push(opt_val);
                        }
                        field.error = None;
                    }
                    _ => {}
                }
            }
        }
        HitTarget::PaneElicitAccept { pane, tab_id } => {
            submit_pane_elicitation_form(state, api, tx, pane, &tab_id);
        }
        HitTarget::PaneElicitDecline { request_id }
        | HitTarget::ModalApprovalElicitDecline(request_id) => {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                if let Err(e) = api_c
                    .resolve_elicitation(&request_id, &ElicitationDecisionRequest::Decline)
                    .await
                {
                    let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                }
            });
        }
        HitTarget::PaneElicitCancel { request_id }
        | HitTarget::ModalApprovalElicitCancel(request_id) => {
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                if let Err(e) = api_c
                    .resolve_elicitation(&request_id, &ElicitationDecisionRequest::Cancel)
                    .await
                {
                    let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                }
            });
        }
        HitTarget::PaneElicitOpenUrl { url } | HitTarget::ModalApprovalElicitOpenUrl(url) => {
            if let Err(e) = clipboard::open_external_url(&url) {
                state.set_toast(format!("打开浏览器失败: {e}"));
            } else {
                state.set_toast("已在外部浏览器打开链接");
            }
            // Find matching URL elicitation and accept it
            let found = state
                .all_pending_elicitations()
                .into_iter()
                .find(|(_, r)| r.url.as_deref() == Some(url.as_str()));
            if let Some((tab_id, req)) = found {
                if let Some(eid) = req.elicitation_id.clone() {
                    state
                        .active_url_elicitations
                        .entry(tab_id)
                        .or_default()
                        .push(ActiveUrlElicitation {
                            elicitation_id: eid,
                            url,
                            message: req.message,
                        });
                }
                let req_id = req.request_id;
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    if let Err(e) = api_c
                        .resolve_elicitation(
                            &req_id,
                            &ElicitationDecisionRequest::Accept { content: None },
                        )
                        .await
                    {
                        let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                    }
                });
            }
        }
        HitTarget::PaneElicitCopyUrl { url } => {
            if clipboard::copy_text(&url).is_ok() {
                state.set_toast("已复制链接到剪贴板");
            }
        }
        HitTarget::DrawerToggle => state.drawer_open = !state.drawer_open,
        HitTarget::DrawerFilter(f) => state.log_filter = f,
        HitTarget::DrawerAutoScroll => state.log_auto_scroll = !state.log_auto_scroll,
        HitTarget::DrawerClear => {
            if let Some(tid) = crate::tui::ui::log_drawer::active_log_tab_id(state) {
                state.clear_logs(&tid);
            }
        }
        HitTarget::DrawerToggleEntry(orig_idx) => {
            if let Some(tid) = crate::tui::ui::log_drawer::active_log_tab_id(state)
                && let Some(list) = state.logs.get_mut(&tid)
                && let Some(e) = list.get_mut(orig_idx)
            {
                e.expanded = !e.expanded;
            }
        }
        HitTarget::ModalClose | HitTarget::ModalBackdrop => {
            state.modal = ActiveModal::None;
        }
        HitTarget::ModalCommandPaletteRow(idx) => {
            let q = if let ActiveModal::CommandPalette(cp) = &state.modal {
                cp.query.as_str().to_string()
            } else {
                String::new()
            };
            let items = filtered_command_palette_items(state, &q);
            if let Some(item) = items.get(idx).cloned() {
                state.modal = ActiveModal::None;
                execute_palette_item(state, api, tx, &item.id);
            }
        }
        HitTarget::ModalNewTab(tab) => {
            let agent_id = if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.tab = tab;
                ns.focus = if tab == NewModalTab::History {
                    NewModalFocus::HistoryList
                } else {
                    NewModalFocus::AgentList
                };
                state.agents.get(ns.agent_idx).map(|a| a.id.clone())
            } else {
                None
            };
            if tab == NewModalTab::History
                && let Some(aid) = agent_id
            {
                if let ActiveModal::NewSession(ns) = &mut state.modal {
                    ns.history_loading = true;
                }
                spawn_fetch_history(api, tx, aid, None, None, false);
            }
        }
        HitTarget::ModalAgentRow(idx) => {
            if let ActiveModal::NewSession(ns) = &mut state.modal
                && idx < state.agents.len()
            {
                ns.agent_idx = idx;
            }
        }
        HitTarget::ModalOpenDirPicker => {
            let cur = if let ActiveModal::NewSession(ns) = &state.modal {
                Some(ns.cwd.as_str().to_string())
            } else {
                None
            };
            open_directory_picker(state, api, tx, cur);
        }
        HitTarget::ModalNewSubmit => submit_new_session_from_modal(state, api, tx),
        HitTarget::ModalNewCollabToggle => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.collab_enabled = !ns.collab_enabled;
                ns.collab_dirty = true;
                ns.collab_notice = Some("已修改协作参数（仅本次有效，或点击保存写入项目）".to_string());
            }
        }
        HitTarget::ModalNewCollabMode => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.collab_mode = if ns.collab_mode == "read-write" {
                    "read-only".to_string()
                } else {
                    "read-write".to_string()
                };
                ns.collab_dirty = true;
            }
        }
        HitTarget::ModalNewCollabDepth => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.collab_max_depth = match ns.collab_max_depth {
                    0 | 1 => 2,
                    2 => 3,
                    _ => 1,
                };
                ns.collab_dirty = true;
            }
        }
        HitTarget::ModalNewCollabFanOut => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.collab_max_fan_out = if ns.collab_max_fan_out >= 6 {
                    1
                } else {
                    ns.collab_max_fan_out + 1
                };
                ns.collab_dirty = true;
            }
        }
        HitTarget::ModalNewCollabSave => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                let cwd_s = ns.cwd.as_str().trim().to_string();
                if cwd_s.is_empty() {
                    ns.collab_notice = Some("请先指定项目工作目录".to_string());
                } else {
                    let cfg = ns.build_collaboration_config();
                    ns.collab_saving = true;
                    ns.collab_notice = None;
                    let api_c = Arc::clone(api);
                    let tx_c = tx.clone();
                    tokio::spawn(async move {
                        let res = api_c
                            .save_project_collaboration(&PathBuf::from(cwd_s), &cfg)
                            .await
                            .map_err(|e| e.to_string());
                        let _ = tx_c.send(AsyncEvent::ProjectCollabSaved(res));
                    });
                }
            }
        }
        HitTarget::ModalHistoryScope => {
            let params = if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.history_scope_cwd_only = !ns.history_scope_cwd_only;
                ns.history_loading = true;
                let aid = state.agents.get(ns.agent_idx).map(|a| a.id.clone());
                let cwd = if ns.history_scope_cwd_only {
                    Some(ns.cwd.as_str().trim().to_string())
                } else {
                    None
                };
                aid.map(|a| (a, cwd))
            } else {
                None
            };
            if let Some((aid, cwd)) = params {
                spawn_fetch_history(api, tx, aid, cwd, None, false);
            }
        }
        HitTarget::ModalHistoryRestoreMode => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.restore_mode = match ns.restore_mode {
                    SessionRestoreMode::Auto => SessionRestoreMode::Load,
                    SessionRestoreMode::Load => SessionRestoreMode::Resume,
                    SessionRestoreMode::Resume => SessionRestoreMode::Auto,
                };
            }
        }
        HitTarget::ModalHistoryManualToggle => {
            if let ActiveModal::NewSession(ns) = &mut state.modal {
                ns.manual_mode = !ns.manual_mode;
            }
        }
        HitTarget::ModalHistoryItem(orig_idx) => {
            if let ActiveModal::NewSession(ns) = &mut state.modal
                && let Some(item) = ns.history_items.get(orig_idx).cloned()
            {
                let target = ns.target_pane;
                let mode = ns.restore_mode;
                let collab_override = ns.collaboration_override_if_dirty();
                if let Some(active_tid) = item.active_tab_id
                    && state.sessions.contains_key(&active_tid)
                {
                    state.select_tab(&active_tid, target);
                    state.modal = ActiveModal::None;
                    return;
                }
                let req = LoadHistoricalSessionRequest {
                    agent_id: item.agent_id,
                    session_id: item.session_id,
                    cwd: item.cwd,
                    title: item.title,
                    updated_at: item.updated_at,
                    mode,
                    collaboration_override: collab_override,
                };
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    let res = api_c
                        .load_historical_session(&req)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx_c.send(AsyncEvent::SessionCreated {
                        target_pane: target,
                        result: res,
                    });
                });
            }
        }
        HitTarget::ModalHistoryDelete(orig_idx) => {
            if let ActiveModal::NewSession(ns) = &mut state.modal
                && let Some(item) = ns.history_items.get(orig_idx).cloned()
            {
                if ns.confirm_delete_id.as_deref() != Some(&item.session_id) {
                    ns.confirm_delete_id = Some(item.session_id);
                } else {
                    let api_c = Arc::clone(api);
                    let tx_c = tx.clone();
                    tokio::spawn(async move {
                        let res = api_c
                            .delete_historical_session(&item.agent_id, &item.session_id)
                            .await
                            .map_err(|e| e.to_string());
                        let _ = tx_c.send(AsyncEvent::HistoryDeleted {
                            session_id: item.session_id,
                            result: res,
                        });
                    });
                }
            }
        }
        HitTarget::ModalHistoryLoadMore => {
            let params = if let ActiveModal::NewSession(ns) = &mut state.modal {
                let aid = state.agents.get(ns.agent_idx).map(|a| a.id.clone());
                let cur = ns.history_next_cursor.clone();
                let cwd = if ns.history_scope_cwd_only {
                    Some(ns.cwd.as_str().trim().to_string())
                } else {
                    None
                };
                aid.zip(cur).map(|(a, c)| (a, cwd, c))
            } else {
                None
            };
            if let Some((aid, cwd, cur)) = params {
                spawn_fetch_history(api, tx, aid, cwd, Some(cur), true);
            }
        }
        HitTarget::ModalDirParent => {
            if let ActiveModal::DirectoryPicker(dp) = &mut state.modal
                && let Some(b) = &dp.browse
                && let Some(p) = &b.parent_path
            {
                let path = p.display().to_string();
                let hidden = dp.show_hidden;
                dp.loading = true;
                spawn_browse_dir(api, tx, Some(path), hidden);
            }
        }
        HitTarget::ModalDirShowHidden => {
            if let ActiveModal::DirectoryPicker(dp) = &mut state.modal {
                dp.show_hidden = !dp.show_hidden;
                let path = dp
                    .browse
                    .as_ref()
                    .map(|b| b.current_path.display().to_string());
                let hidden = dp.show_hidden;
                dp.loading = true;
                spawn_browse_dir(api, tx, path, hidden);
            }
        }
        HitTarget::ModalDirMkdirToggle => {
            if let ActiveModal::DirectoryPicker(dp) = &mut state.modal {
                dp.creating_folder = !dp.creating_folder;
                dp.editing_path = false;
                dp.new_folder_name.clear();
            }
        }
        HitTarget::ModalDirPathEditToggle => {
            if let ActiveModal::DirectoryPicker(dp) = &mut state.modal {
                dp.editing_path = !dp.editing_path;
                dp.creating_folder = false;
            }
        }
        HitTarget::ModalDirRoot(idx) => {
            if let ActiveModal::DirectoryPicker(dp) = &mut state.modal
                && let Some(b) = &dp.browse
                && let Some(root) = b.roots.get(idx)
            {
                let p = root.path.display().to_string();
                let hidden = dp.show_hidden;
                dp.root_idx = idx;
                dp.loading = true;
                spawn_browse_dir(api, tx, Some(p), hidden);
            }
        }
        HitTarget::ModalDirEntry(idx) => {
            if let ActiveModal::DirectoryPicker(dp) = &mut state.modal
                && let Some(b) = &dp.browse
                && let Some(entry) = b.entries.get(idx)
            {
                let p = entry.path.display().to_string();
                let hidden = dp.show_hidden;
                dp.loading = true;
                spawn_browse_dir(api, tx, Some(p), hidden);
            }
        }
        HitTarget::ModalDirConfirm => {
            if let ActiveModal::DirectoryPicker(dp) = &state.modal
                && let Some(b) = &dp.browse
            {
                let chosen = b.current_path.display().to_string();
                open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::New, None);
                if let ActiveModal::NewSession(ns) = &mut state.modal {
                    ns.cwd.set_text(chosen.clone());
                    spawn_check_project(api, tx, PathBuf::from(chosen));
                }
            }
        }
        HitTarget::ModalApprovalItem(idx) => {
            if let ActiveModal::ApprovalCenter(ac) = &mut state.modal {
                ac.selected_idx = idx;
                ac.selected_option_idx = 0;
            }
        }
        HitTarget::ModalApprovalOpenSplit(tid) => {
            state.open_in_split(&tid);
            state.modal = ActiveModal::None;
        }
        HitTarget::ModalApprovalJumpPrimary(tid) => {
            state.select_tab(&tid, PaneTarget::Primary);
            state.modal = ActiveModal::None;
        }
        HitTarget::ModalAgentConfigRow(idx) => {
            let agents_copy = state.agents.clone();
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal
                && let Some(a) = agents_copy.get(idx)
            {
                ag.load_agent(idx, a);
            }
        }
        HitTarget::ModalAgentConfigNew => {
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal {
                ag.reset_to_new();
            }
        }
        HitTarget::ModalAgentConfigAllowSubToggle => {
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal {
                ag.allow_as_sub_agent = !ag.allow_as_sub_agent;
                ag.focus = AgentModalFocus::AllowAsSubAgent;
            }
        }
        HitTarget::ModalAgentConfigSave => {
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal {
                submit_agent_config_form(ag, api, tx);
            }
        }
        HitTarget::ModalAgentConfigTestQuota => {
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal {
                trigger_test_agent_quota(ag, api, tx);
            }
        }
        HitTarget::ModalQuotaRefreshAll => {
            open_quota_overview_modal(state, api, tx, true);
        }
        HitTarget::ModalQuotaRefreshAgent(agent_id) => {
            spawn_refresh_single_quota(state, agent_id, api, tx);
        }
        HitTarget::ModalQuotaEditAgent(agent_id) => {
            state.modal = ActiveModal::AgentsConfig(AgentsConfigModalState::from_agents(
                &state.agents,
                Some(&agent_id),
            ));
        }
        HitTarget::ModalQuotaRow(idx) => {
            if let ActiveModal::QuotaOverview(qm) = &mut state.modal {
                qm.selected_idx = idx;
            }
        }
        HitTarget::ModalAgentConfigDelete => {
            if let ActiveModal::AgentsConfig(ag) = &mut state.modal
                && !ag.creating
                && let Some(id) = ag.editing_id.clone()
            {
                if !ag.confirm_delete {
                    ag.confirm_delete = true;
                } else {
                    ag.saving = true;
                    let api_c = Arc::clone(api);
                    let tx_c = tx.clone();
                    tokio::spawn(async move {
                        let res = api_c.delete_agent(&id).await.map_err(|e| e.to_string());
                        let _ = tx_c.send(AsyncEvent::AgentDeleted {
                            agent_id: id,
                            result: res,
                        });
                    });
                }
            }
        }
        HitTarget::ModalConfigOptionRow(idx) => {
            if let ActiveModal::ConfigSelect(cs) = &state.modal
                && let Some((val, _, _)) = cs.options.get(idx).cloned()
            {
                let tid = cs.tab_id.clone();
                let cfg_id = cs.config_id.clone();
                let pane = state.focused_pane_target();
                state.modal = ActiveModal::None;
                let api_c = Arc::clone(api);
                let tx_c = tx.clone();
                tokio::spawn(async move {
                    let res = if cfg_id == "__session_mode__" {
                        api_c
                            .set_session_mode(&tid, &val)
                            .await
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                    } else {
                        api_c
                            .set_config_option(
                                &tid,
                                &SetConfigOptionRequest {
                                    config_id: cfg_id,
                                    value: ConfigOptionInputValue::Str(val),
                                },
                            )
                            .await
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                    };
                    let _ = tx_c.send(AsyncEvent::ConfigUpdated { pane, result: res });
                });
            }
        }
        HitTarget::ModalSessionCollabToggle => {
            if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                sc.toggle_enabled();
            }
        }
        HitTarget::ModalSessionCollabMode => {
            if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                sc.cycle_mode();
            }
        }
        HitTarget::ModalSessionCollabDepth => {
            if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                sc.cycle_depth();
            }
        }
        HitTarget::ModalSessionCollabFanOut => {
            if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                sc.cycle_fan_out();
            }
        }
        HitTarget::ModalSessionCollabIdle => {
            if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                sc.cycle_idle();
            }
        }
        HitTarget::ModalSessionCollabAgentToggle(agent_id) => {
            let agents = state.agents.clone();
            if let ActiveModal::SessionCollab(sc) = &mut state.modal
                && !sc.is_child_session
            {
                toggle_session_collab_agent(sc, &agents, &agent_id);
            }
        }
        HitTarget::ModalSessionCollabAgentReset => {
            if let ActiveModal::SessionCollab(sc) = &mut state.modal
                && !sc.is_child_session
            {
                sc.allowed_sub_agents = None;
                sc.error = None;
            }
        }
        HitTarget::ModalSessionCollabSaveProject => {
            if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                spawn_save_session_collab_project(sc, api, tx);
            }
        }
        HitTarget::ModalSessionCollabApply => {
            if let ActiveModal::SessionCollab(sc) = &mut state.modal {
                spawn_apply_session_collab(sc, api, tx);
            }
        }
        HitTarget::ModalCard
        | HitTarget::SidebarResizeHandle
        | HitTarget::SplitResizeHandle
        | HitTarget::DrawerResizeHandle => {}
    }
}

fn submit_pane_elicitation_form(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    pane: PaneTarget,
    tab_id: &str,
) {
    let _ = tab_id;
    let payload = {
        let Some(form) = &mut state.pane_state_mut(pane).elicit_form else {
            return;
        };
        if !form.unsupported_fields.is_empty() {
            form.submit_error = Some("包含未知字段类型，请选择拒绝或取消".to_string());
            return;
        }
        let Some(content) = form.validate_and_build_content() else {
            return;
        };
        form.submitting = true;
        (form.request_id.clone(), content)
    };
    let (req_id, content) = payload;
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        if let Err(e) = api_c
            .resolve_elicitation(
                &req_id,
                &ElicitationDecisionRequest::Accept {
                    content: Some(content),
                },
            )
            .await
        {
            let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
        }
    });
}

fn execute_palette_item(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    id: &str,
) {
    if id == "open-approval-center" {
        state.modal = ActiveModal::ApprovalCenter(ApprovalCenterState::default());
    } else if let Some(tid) = id.strip_prefix("switch:") {
        state.select_tab(tid, PaneTarget::Primary);
        if !state.hydrated_tabs.contains(tid) {
            spawn_hydrate_tab(api, tx, tid.to_string());
        }
    } else if let Some(tid) = id.strip_prefix("split:") {
        state.open_in_split(tid);
        if !state.hydrated_tabs.contains(tid) {
            spawn_hydrate_tab(api, tx, tid.to_string());
        }
    } else if id == "new-session" {
        open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::New, None);
    } else if id == "history-sessions" {
        open_new_session_modal(state, api, tx, state.focused_pane_target(), NewModalTab::History, None);
    } else if id == "agent-quotas" {
        open_quota_overview_modal(state, api, tx, false);
    } else if id == "manage-agents" {
        state.modal = ActiveModal::AgentsConfig(AgentsConfigModalState::from_agents(
            &state.agents,
            None,
        ));
    } else if id == "toggle-turn-changes" {
        let target_tab = state.active_tab_id.clone();
        toggle_turn_changes_panel(state, api, tx, target_tab);
    } else if id == "toggle-git-status" {
        let target_tab = state.active_tab_id.clone();
        toggle_git_status_panel(state, api, tx, target_tab);
    } else if id == "toggle-split" {
        state.split_mode = !state.split_mode;
    } else if id == "swap-panes" {
        state.swap_panes();
    } else if id == "toggle-theme" {
        state.cycle_theme();
    } else if id == "toggle-drawer" {
        state.drawer_open = !state.drawer_open;
    } else if id == "toggle-sidebar" {
        state.sidebar_collapsed = !state.sidebar_collapsed;
    } else if id == "toggle-mouse" {
        state.mouse_capture = !state.mouse_capture;
    } else if id == "detach-tui" {
        state.should_quit = true;
    } else if let Some(tid) = id.strip_prefix("edit-session-collab:") {
        open_session_collab_modal(state, tid);
    } else if let Some(tid) = id.strip_prefix("clear:") {
        state.clear_timeline(tid);
    } else if let Some(tid) = id.strip_prefix("stop:") {
        let tid_s = tid.to_string();
        let api_c = Arc::clone(api);
        let tx_c = tx.clone();
        tokio::spawn(async move {
            if let Err(e) = api_c.cancel_session(&tid_s).await {
                let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
            }
        });
    } else if let Some(rest) = id.strip_prefix("acp:")
        && let Some((tid, cmd)) = rest.split_once(':')
    {
        let pane = state.focused_pane_target();
        submit_prompt_or_local_slash(state, api, tx, pane, tid, format!("/{cmd}"));
    }
}

fn execute_slash_entry(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    pane: PaneTarget,
    tab_id: &str,
    entry: crate::tui::slash::SlashMenuEntry,
) {
    match entry.mode {
        SlashActionMode::FillInput => {
            let p = state.pane_state_mut(pane);
            p.composer.set_text(format!("{} ", entry.command_text));
            p.slash_dismissed = false;
            p.slash_selected_idx = 0;
        }
        SlashActionMode::LocalAction => {
            submit_prompt_or_local_slash(state, api, tx, pane, tab_id, entry.command_text);
        }
        SlashActionMode::SendPrompt => {
            state.pane_state_mut(pane).composer.clear();
            state.pane_state_mut(pane).slash_dismissed = true;
            submit_prompt_or_local_slash(state, api, tx, pane, tab_id, entry.command_text);
        }
    }
}

fn submit_prompt_or_local_slash(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    pane: PaneTarget,
    tab_id: &str,
    raw_text: String,
) {
    let trimmed = raw_text.trim().to_string();
    if trimmed.is_empty() {
        return;
    }

    if let Some(after_slash) = trimmed.strip_prefix('/') {
        let mut parts = after_slash.splitn(2, char::is_whitespace);
        let cmd_name = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg_text = parts.next().unwrap_or("").trim().to_string();

        let is_acp_registered = state
            .sessions
            .get(tab_id)
            .is_some_and(|s| {
                s.available_commands
                    .iter()
                    .any(|c| normalize_command_name(&c.name).eq_ignore_ascii_case(&cmd_name))
            });

        if !is_acp_registered {
            match cmd_name.as_str() {
                "help" => {
                    if let Some(s) = state.sessions.get(tab_id).cloned() {
                        let md = crate::tui::slash::build_help_markdown(&s);
                        state.pane_state_mut(pane).composer.clear();
                        state.append_local_assistant_message(tab_id, &md);
                    }
                    return;
                }
                "clear" => {
                    state.pane_state_mut(pane).composer.clear();
                    state.clear_timeline(tab_id);
                    return;
                }
                "stop" | "cancel" => {
                    state.pane_state_mut(pane).composer.clear();
                    let tid = tab_id.to_string();
                    let api_c = Arc::clone(api);
                    let tx_c = tx.clone();
                    tokio::spawn(async move {
                        if let Err(e) = api_c.cancel_session(&tid).await {
                            let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                        }
                    });
                    return;
                }
                "new" => {
                    state.pane_state_mut(pane).composer.clear();
                    let aid = state.sessions.get(tab_id).map(|s| s.agent_id.clone());
                    open_new_session_modal(state, api, tx, pane, NewModalTab::New, aid.as_deref());
                    return;
                }
                "history" => {
                    state.pane_state_mut(pane).composer.clear();
                    let aid = state.sessions.get(tab_id).map(|s| s.agent_id.clone());
                    open_new_session_modal(state, api, tx, pane, NewModalTab::History, aid.as_deref());
                    return;
                }
                "split" => {
                    state.pane_state_mut(pane).composer.clear();
                    state.split_mode = !state.split_mode;
                    return;
                }
                "changes" => {
                    state.pane_state_mut(pane).composer.clear();
                    let tid = Some(tab_id.to_string());
                    toggle_turn_changes_panel(state, api, tx, tid);
                    return;
                }
                "git" => {
                    state.pane_state_mut(pane).composer.clear();
                    let tid = Some(tab_id.to_string());
                    toggle_git_status_panel(state, api, tx, tid);
                    return;
                }
                "logs" => {
                    state.pane_state_mut(pane).composer.clear();
                    state.drawer_open = !state.drawer_open;
                    return;
                }
                "agents" => {
                    state.pane_state_mut(pane).composer.clear();
                    state.modal = ActiveModal::AgentsConfig(AgentsConfigModalState::from_agents(
                        &state.agents,
                        None,
                    ));
                    return;
                }
                "quota" => {
                    state.pane_state_mut(pane).composer.clear();
                    open_quota_overview_modal(state, api, tx, false);
                    return;
                }
                "approval" => {
                    state.pane_state_mut(pane).composer.clear();
                    state.modal = ActiveModal::ApprovalCenter(ApprovalCenterState::default());
                    return;
                }
                "close" => {
                    state.pane_state_mut(pane).composer.clear();
                    let tid = tab_id.to_string();
                    let api_c = Arc::clone(api);
                    let tx_c = tx.clone();
                    tokio::spawn(async move {
                        if let Err(e) = api_c.close_session(&tid).await {
                            let _ = tx_c.send(AsyncEvent::ActionError(e.to_string()));
                        }
                    });
                    return;
                }
                "detach" | "quit" => {
                    state.should_quit = true;
                    return;
                }
                "model" => {
                    if let Some(s) = state.sessions.get(tab_id)
                        && let Some(opt) = find_config_option(
                            &s.config_options,
                            SessionConfigOptionCategory::Model,
                            "model",
                        )
                    {
                        if arg_text.is_empty() {
                            state.pane_state_mut(pane).composer.set_text("/model ");
                            state.pane_state_mut(pane).slash_dismissed = false;
                            return;
                        }
                        let choices = flatten_select_choices(opt);
                        if let Some((val, _, _)) = choices.into_iter().find(|(v, n, _)| {
                            v.eq_ignore_ascii_case(&arg_text) || n.eq_ignore_ascii_case(&arg_text)
                        }) {
                            let cfg_id = opt.id.to_string();
                            state.pane_state_mut(pane).composer.clear();
                            let tid = tab_id.to_string();
                            let api_c = Arc::clone(api);
                            let tx_c = tx.clone();
                            tokio::spawn(async move {
                                let res = api_c
                                    .set_config_option(
                                        &tid,
                                        &SetConfigOptionRequest {
                                            config_id: cfg_id,
                                            value: ConfigOptionInputValue::Str(val),
                                        },
                                    )
                                    .await
                                    .map(|_| ())
                                    .map_err(|e| e.to_string());
                                let _ = tx_c.send(AsyncEvent::ConfigUpdated { pane, result: res });
                            });
                        } else {
                            state.pane_state_mut(pane).send_error =
                                Some(format!("未找到模型 \"{arg_text}\""));
                        }
                        return;
                    }
                }
                "effort" => {
                    if let Some(s) = state.sessions.get(tab_id)
                        && let Some(opt) = find_config_option(
                            &s.config_options,
                            SessionConfigOptionCategory::ThoughtLevel,
                            "effort",
                        )
                    {
                        if arg_text.is_empty() {
                            state.pane_state_mut(pane).composer.set_text("/effort ");
                            state.pane_state_mut(pane).slash_dismissed = false;
                            return;
                        }
                        let choices = flatten_select_choices(opt);
                        if let Some((val, _, _)) = choices.into_iter().find(|(v, n, _)| {
                            v.eq_ignore_ascii_case(&arg_text) || n.eq_ignore_ascii_case(&arg_text)
                        }) {
                            let cfg_id = opt.id.to_string();
                            state.pane_state_mut(pane).composer.clear();
                            let tid = tab_id.to_string();
                            let api_c = Arc::clone(api);
                            let tx_c = tx.clone();
                            tokio::spawn(async move {
                                let res = api_c
                                    .set_config_option(
                                        &tid,
                                        &SetConfigOptionRequest {
                                            config_id: cfg_id,
                                            value: ConfigOptionInputValue::Str(val),
                                        },
                                    )
                                    .await
                                    .map(|_| ())
                                    .map_err(|e| e.to_string());
                                let _ = tx_c.send(AsyncEvent::ConfigUpdated { pane, result: res });
                            });
                        } else {
                            state.pane_state_mut(pane).send_error =
                                Some(format!("未找到 Effort 档位 \"{arg_text}\""));
                        }
                        return;
                    }
                }
                "mode" => {
                    if let Some(s) = state.sessions.get(tab_id).cloned() {
                        if let Some(modes) = &s.session_modes
                            && !modes.available_modes.is_empty()
                        {
                            if arg_text.is_empty() {
                                state.pane_state_mut(pane).composer.set_text("/mode ");
                                state.pane_state_mut(pane).slash_dismissed = false;
                                return;
                            }
                            if let Some(m) = modes.available_modes.iter().find(|m| {
                                m.id.eq_ignore_ascii_case(&arg_text)
                                    || m.name.eq_ignore_ascii_case(&arg_text)
                            }) {
                                let mid = m.id.clone();
                                state.pane_state_mut(pane).composer.clear();
                                let tid = tab_id.to_string();
                                let api_c = Arc::clone(api);
                                let tx_c = tx.clone();
                                tokio::spawn(async move {
                                    let res = api_c
                                        .set_session_mode(&tid, &mid)
                                        .await
                                        .map(|_| ())
                                        .map_err(|e| e.to_string());
                                    let _ = tx_c.send(AsyncEvent::ConfigUpdated { pane, result: res });
                                });
                            } else {
                                state.pane_state_mut(pane).send_error =
                                    Some(format!("未找到会话 Mode \"{arg_text}\""));
                            }
                            return;
                        }
                        if let Some(opt) = find_config_option(
                            &s.config_options,
                            SessionConfigOptionCategory::Mode,
                            "mode",
                        ) {
                            if arg_text.is_empty() {
                                state.pane_state_mut(pane).composer.set_text("/mode ");
                                state.pane_state_mut(pane).slash_dismissed = false;
                                return;
                            }
                            let choices = flatten_select_choices(opt);
                            if let Some((val, _, _)) = choices.into_iter().find(|(v, n, _)| {
                                v.eq_ignore_ascii_case(&arg_text)
                                    || n.eq_ignore_ascii_case(&arg_text)
                            }) {
                                let cfg_id = opt.id.to_string();
                                state.pane_state_mut(pane).composer.clear();
                                let tid = tab_id.to_string();
                                let api_c = Arc::clone(api);
                                let tx_c = tx.clone();
                                tokio::spawn(async move {
                                    let res = api_c
                                        .set_config_option(
                                            &tid,
                                            &SetConfigOptionRequest {
                                                config_id: cfg_id,
                                                value: ConfigOptionInputValue::Str(val),
                                            },
                                        )
                                        .await
                                        .map(|_| ())
                                        .map_err(|e| e.to_string());
                                    let _ =
                                        tx_c.send(AsyncEvent::ConfigUpdated { pane, result: res });
                                });
                            } else {
                                state.pane_state_mut(pane).send_error =
                                    Some(format!("未找到会话 Mode \"{arg_text}\""));
                            }
                            return;
                        }
                        state.pane_state_mut(pane).send_error =
                            Some("当前 Agent 会话未声明可用的 Mode 列表".to_string());
                        return;
                    }
                }
                "collab" => {
                    let arg_lower = arg_text.to_ascii_lowercase();
                    if matches!(arg_lower.as_str(), "edit" | "config" | "settings") {
                        state.pane_state_mut(pane).composer.clear();
                        open_session_collab_modal(state, tab_id);
                        return;
                    }
                    if !arg_text.is_empty() {
                        // Fall through and send to agent if unexpected args
                    } else if let Some(s) = state.sessions.get(tab_id).cloned() {
                        let stack = if s.call_stack.is_empty() {
                            "-".to_string()
                        } else {
                            s.call_stack.join(" -> ")
                        };
                        let allowed_desc = s
                            .collaboration
                            .as_ref()
                            .and_then(|c| c.allowed_sub_agents.as_ref())
                            .map(|list| {
                                if list.is_empty() {
                                    "*(空名单 — 禁止全部)*".to_string()
                                } else {
                                    list.iter()
                                        .map(|id| format!("`{id}`"))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                }
                            })
                            .unwrap_or_else(|| "全部合规 Agent".to_string());
                        let mode_ceiling = s
                            .collaboration
                            .as_ref()
                            .map(|c| c.sub_agent_mode.as_str())
                            .or(s.sub_agent_mode.as_deref())
                            .unwrap_or("默认");
                        let fan_out = s
                            .collaboration
                            .as_ref()
                            .map(|c| c.max_fan_out)
                            .unwrap_or(3);
                        let max_idle = s
                            .collaboration
                            .as_ref()
                            .map(|c| c.max_idle_sub_sessions)
                            .unwrap_or(6);
                        let md = format!(
                            "### 当前会话协作状态\n- **Loopback MCP 进程注入**: {}\n- **Sub-Agent 委派状态**: {}\n- **层级 Depth**: `{}` (上限 `{}`)\n- **调用链 Call Stack**: `{}`\n- **逻辑 Sub-Agent 模式上限**: `{}`\n- **并发 / 空闲上限**: `maxFanOut={fan_out}` · `maxIdle={max_idle}`\n- **允许白名单**: {}\n- **已应用 ACP Mode**: `{}`\n- **已应用模型**: `{}`{}",
                            if s.mcp_injected || s.collaboration_enabled {
                                "已注入"
                            } else {
                                "未注入（独立会话）"
                            },
                            if s.collaboration_enabled {
                                "已启用"
                            } else {
                                "未启用/已暂停"
                            },
                            s.depth,
                            s.max_depth,
                            stack,
                            mode_ceiling,
                            allowed_desc,
                            s.applied_session_mode.as_deref().unwrap_or("默认/未设置"),
                            s.applied_model.as_deref().unwrap_or("默认/未指定"),
                            if s.depth == 0 {
                                "\n\n*提示：点击标题栏「⚙协作」或输入 `/collab edit` 可直接编辑当前会话的协作配置。*"
                            } else {
                                ""
                            }
                        );
                        state.pane_state_mut(pane).composer.clear();
                        state.append_local_assistant_message(tab_id, &md);
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    let can_send = state
        .sessions
        .get(tab_id)
        .is_some_and(|s| matches!(s.status, TabStatus::Idle | TabStatus::Starting));
    if !can_send {
        state.pane_state_mut(pane).send_error = Some("当前会话正忙，请等待完成或按 K 停止".to_string());
        return;
    }

    let ps = state.pane_state_mut(pane);
    ps.composer.clear();
    ps.send_error = None;
    ps.stick_to_bottom = true;
    state.append_local_user_prompt(tab_id, &trimmed);

    let tid = tab_id.to_string();
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .send_prompt(&tid, &trimmed)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::PromptSent { pane, result: res });
    });
}

fn spawn_fetch_turn_changes(
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    tab_id: String,
    refresh: bool,
) {
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = if refresh {
            api_c.refresh_turn_changes(&tab_id).await
        } else {
            api_c.fetch_turn_changes(&tab_id).await
        }
        .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::TurnChangesLoaded {
            tab_id,
            result: res,
        });
    });
}

fn spawn_fetch_git_status(
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    tab_id: String,
) {
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c.fetch_git_status(&tab_id).await.map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::GitStatusLoaded {
            tab_id,
            result: res,
        });
    });
}

fn spawn_fetch_git_log(
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    tab_id: String,
) {
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c.fetch_git_log(&tab_id, 40).await.map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::GitLogLoaded {
            tab_id,
            result: res,
        });
    });
}

fn spawn_fetch_selected_turn_diff(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let Some(tab_id) = state
        .turn_changes_panel
        .tab_id
        .clone()
        .or_else(|| state.active_tab_id.clone())
    else {
        return;
    };
    let Some(summary) = state.turn_changes_by_tab.get(&tab_id) else {
        return;
    };
    let total_choices = summary.turns.len() + 1;
    let clamped_turn_idx = state
        .turn_changes_panel
        .turn_idx
        .min(total_choices.saturating_sub(1));
    state.turn_changes_panel.turn_idx = clamped_turn_idx;

    let (turn_id, files) = if clamped_turn_idx == 0 {
        (CUMULATIVE_TURN_ID.to_string(), &summary.cumulative_files)
    } else {
        let rev_pos = summary.turns.len().saturating_sub(clamped_turn_idx);
        let t = &summary.turns[rev_pos];
        (t.turn_id.clone(), &t.files)
    };
    if files.is_empty() {
        state.turn_changes_panel.loading = false;
        state.turn_changes_panel.error = None;
        state.turn_changes_panel.loaded_diff = None;
        return;
    }
    let fidx = state
        .turn_changes_panel
        .file_idx
        .min(files.len().saturating_sub(1));
    state.turn_changes_panel.file_idx = fidx;
    let path = files[fidx].path.clone();

    state.turn_changes_panel.loading = true;
    state.turn_changes_panel.error = None;
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .fetch_turn_file_diff(&tab_id, &turn_id, &path)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::TurnFileDiffLoaded {
            tab_id,
            result: res,
        });
    });
}

fn spawn_fetch_selected_git_commit_detail(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let Some(tab_id) = state
        .git_panel
        .tab_id
        .clone()
        .or_else(|| state.active_tab_id.clone())
    else {
        return;
    };
    if state.git_panel.commits.is_empty() {
        state.git_panel.commit_detail = None;
        state.git_panel.loaded_diff = None;
        return;
    }
    let cidx = state
        .git_panel
        .commit_idx
        .min(state.git_panel.commits.len().saturating_sub(1));
    state.git_panel.commit_idx = cidx;
    let oid = state.git_panel.commits[cidx].oid.clone();
    state.git_panel.loading = true;
    let api_c = Arc::clone(api);
    let tx_c = tx.clone();
    tokio::spawn(async move {
        let res = api_c
            .fetch_git_commit_detail(&tab_id, &oid)
            .await
            .map_err(|e| e.to_string());
        let _ = tx_c.send(AsyncEvent::GitCommitDetailLoaded {
            tab_id,
            result: res,
        });
    });
}

fn spawn_fetch_selected_git_diff(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    let Some(tab_id) = state
        .git_panel
        .tab_id
        .clone()
        .or_else(|| state.active_tab_id.clone())
    else {
        return;
    };

    match state.git_panel.view_tab {
        GitPanelTab::WorkingTree => {
            let Some(status) = state.git_status_by_tab.get(&tab_id) else {
                return;
            };
            let files = GitPanelState::flattened_status_files(status);
            if files.is_empty() {
                state.git_panel.loading = false;
                state.git_panel.error = None;
                state.git_panel.loaded_diff = None;
                return;
            }
            let fidx = state.git_panel.file_idx.min(files.len().saturating_sub(1));
            state.git_panel.file_idx = fidx;
            let path = files[fidx].path.clone();
            let scope: GitDiffScope = files[fidx].scope;
            state.git_panel.loading = true;
            state.git_panel.error = None;
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                let res = api_c
                    .fetch_git_file_diff(&tab_id, &path, scope)
                    .await
                    .map_err(|e| e.to_string());
                let _ = tx_c.send(AsyncEvent::GitFileDiffLoaded {
                    tab_id,
                    result: res,
                });
            });
        }
        GitPanelTab::Commits => {
            let Some(detail) = state.git_panel.commit_detail.as_ref() else {
                return;
            };
            if detail.files.is_empty() {
                state.git_panel.loading = false;
                state.git_panel.error = None;
                state.git_panel.loaded_diff = None;
                return;
            }
            let fidx = state
                .git_panel
                .commit_file_idx
                .min(detail.files.len().saturating_sub(1));
            state.git_panel.commit_file_idx = fidx;
            let oid = detail.commit.oid.clone();
            let path = detail.files[fidx].path.clone();
            state.git_panel.loading = true;
            state.git_panel.error = None;
            let api_c = Arc::clone(api);
            let tx_c = tx.clone();
            tokio::spawn(async move {
                let res = api_c
                    .fetch_git_commit_file_diff(&tab_id, &oid, &path)
                    .await
                    .map_err(|e| e.to_string());
                let _ = tx_c.send(AsyncEvent::GitFileDiffLoaded {
                    tab_id,
                    result: res,
                });
            });
        }
    }
}

fn toggle_turn_changes_panel(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    target_tab: Option<String>,
) {
    if state.side_panel == SidePanelKind::TurnChanges {
        state.side_panel = SidePanelKind::None;
        if state.focus == FocusZone::SidePanel {
            state.focus = FocusZone::PrimaryPane;
        }
        return;
    }
    let Some(tid) = target_tab.or_else(|| state.active_tab_id.clone()) else {
        state.set_toast("请先打开或选择一个会话");
        return;
    };
    state.side_panel = SidePanelKind::TurnChanges;
    state.focus = FocusZone::SidePanel;
    state.mode = InteractionMode::Normal;
    if state.turn_changes_panel.tab_id.as_deref() != Some(tid.as_str()) {
        state.turn_changes_panel.tab_id = Some(tid.clone());
        state.turn_changes_panel.turn_idx = 1; // prefer newest turn when available
        state.turn_changes_panel.file_idx = 0;
        state.turn_changes_panel.diff_scroll = 0;
        state.turn_changes_panel.loaded_diff = None;
    }
    spawn_fetch_turn_changes(api, tx, tid, false);
    spawn_fetch_selected_turn_diff(state, api, tx);
}

fn toggle_git_status_panel(
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    target_tab: Option<String>,
) {
    if state.side_panel == SidePanelKind::GitStatus {
        state.side_panel = SidePanelKind::None;
        if state.focus == FocusZone::SidePanel {
            state.focus = FocusZone::PrimaryPane;
        }
        return;
    }
    let Some(tid) = target_tab.or_else(|| state.active_tab_id.clone()) else {
        state.set_toast("请先打开或选择一个会话");
        return;
    };
    state.side_panel = SidePanelKind::GitStatus;
    state.focus = FocusZone::SidePanel;
    state.mode = InteractionMode::Normal;
    if state.git_panel.tab_id.as_deref() != Some(tid.as_str()) {
        state.git_panel.tab_id = Some(tid.clone());
        state.git_panel.file_idx = 0;
        state.git_panel.commit_idx = 0;
        state.git_panel.commit_file_idx = 0;
        state.git_panel.diff_scroll = 0;
        state.git_panel.loaded_diff = None;
    }
    spawn_fetch_git_status(api, tx, tid.clone());
    spawn_fetch_git_log(api, tx, tid);
}

fn handle_side_panel_key(
    key: KeyEvent,
    state: &mut TuiState,
    api: &Arc<HubApiClient>,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.side_panel = SidePanelKind::None;
            state.focus = FocusZone::PrimaryPane;
        }
        KeyCode::Char('i') => {
            // Return to composer input while keeping side panel docked on wide screens
            state.focus = FocusZone::PrimaryPane;
            state.mode = InteractionMode::Input;
        }
        KeyCode::BackTab => {
            cycle_focus(state, false);
        }
        KeyCode::Char('v') | KeyCode::Char('V') => match state.side_panel {
            SidePanelKind::TurnChanges => {
                state.turn_changes_panel.show_snapshot = !state.turn_changes_panel.show_snapshot;
                state.turn_changes_panel.diff_scroll = 0;
            }
            SidePanelKind::GitStatus => {
                state.git_panel.show_full_text = !state.git_panel.show_full_text;
                state.git_panel.diff_scroll = 0;
            }
            SidePanelKind::None => {}
        },
        KeyCode::Char('r') | KeyCode::Char('R') => match state.side_panel {
            SidePanelKind::TurnChanges => {
                if let Some(tid) = state
                    .turn_changes_panel
                    .tab_id
                    .clone()
                    .or_else(|| state.active_tab_id.clone())
                {
                    spawn_fetch_turn_changes(api, tx, tid, true);
                    state.set_toast("正在刷新本轮文件变更…");
                }
            }
            SidePanelKind::GitStatus => {
                if let Some(tid) = state
                    .git_panel
                    .tab_id
                    .clone()
                    .or_else(|| state.active_tab_id.clone())
                {
                    spawn_fetch_git_status(api, tx, tid.clone());
                    spawn_fetch_git_log(api, tx, tid);
                    state.set_toast("正在刷新 Git 状态…");
                }
            }
            SidePanelKind::None => {}
        },
        KeyCode::Char('j') => scroll_focused_zone(state, 3),
        KeyCode::Char('k') => scroll_focused_zone(state, -3),
        KeyCode::PageDown => scroll_focused_zone(state, 15),
        KeyCode::PageUp => scroll_focused_zone(state, -15),
        KeyCode::Char('g') => jump_focused_zone(state, true),
        KeyCode::Char('G') => jump_focused_zone(state, false),
        KeyCode::Tab => match state.side_panel {
            SidePanelKind::GitStatus => {
                state.git_panel.view_tab = match state.git_panel.view_tab {
                    GitPanelTab::WorkingTree => GitPanelTab::Commits,
                    GitPanelTab::Commits => GitPanelTab::WorkingTree,
                };
                state.git_panel.diff_scroll = 0;
                state.git_panel.loaded_diff = None;
                if state.git_panel.view_tab == GitPanelTab::Commits {
                    if state.git_panel.commits.is_empty() {
                        if let Some(tid) = state
                            .git_panel
                            .tab_id
                            .clone()
                            .or_else(|| state.active_tab_id.clone())
                        {
                            spawn_fetch_git_log(api, tx, tid);
                        }
                    } else {
                        spawn_fetch_selected_git_commit_detail(state, api, tx);
                    }
                } else {
                    spawn_fetch_selected_git_diff(state, api, tx);
                }
            }
            SidePanelKind::TurnChanges => {
                cycle_focus(state, true);
            }
            SidePanelKind::None => {}
        },
        KeyCode::Char('[') | KeyCode::Left => match state.side_panel {
            SidePanelKind::TurnChanges => {
                let max_idx = state
                    .turn_changes_panel
                    .tab_id
                    .as_deref()
                    .or(state.active_tab_id.as_deref())
                    .and_then(|id| state.turn_changes_by_tab.get(id))
                    .map(|s| s.turns.len())
                    .unwrap_or(0);
                if max_idx > 0 {
                    state.turn_changes_panel.turn_idx = if state.turn_changes_panel.turn_idx == 0 {
                        max_idx
                    } else {
                        state.turn_changes_panel.turn_idx - 1
                    };
                    state.turn_changes_panel.file_idx = 0;
                    state.turn_changes_panel.diff_scroll = 0;
                    spawn_fetch_selected_turn_diff(state, api, tx);
                }
            }
            SidePanelKind::GitStatus => {
                if state.git_panel.view_tab == GitPanelTab::Commits
                    && !state.git_panel.commits.is_empty()
                {
                    let len = state.git_panel.commits.len();
                    state.git_panel.commit_idx = (state.git_panel.commit_idx + len - 1) % len;
                    state.git_panel.commit_file_idx = 0;
                    state.git_panel.diff_scroll = 0;
                    spawn_fetch_selected_git_commit_detail(state, api, tx);
                }
            }
            SidePanelKind::None => {}
        },
        KeyCode::Char(']') | KeyCode::Right => match state.side_panel {
            SidePanelKind::TurnChanges => {
                let max_idx = state
                    .turn_changes_panel
                    .tab_id
                    .as_deref()
                    .or(state.active_tab_id.as_deref())
                    .and_then(|id| state.turn_changes_by_tab.get(id))
                    .map(|s| s.turns.len())
                    .unwrap_or(0);
                if max_idx > 0 {
                    state.turn_changes_panel.turn_idx =
                        (state.turn_changes_panel.turn_idx + 1) % (max_idx + 1);
                    state.turn_changes_panel.file_idx = 0;
                    state.turn_changes_panel.diff_scroll = 0;
                    spawn_fetch_selected_turn_diff(state, api, tx);
                }
            }
            SidePanelKind::GitStatus => {
                if state.git_panel.view_tab == GitPanelTab::Commits
                    && !state.git_panel.commits.is_empty()
                {
                    let len = state.git_panel.commits.len();
                    state.git_panel.commit_idx = (state.git_panel.commit_idx + 1) % len;
                    state.git_panel.commit_file_idx = 0;
                    state.git_panel.diff_scroll = 0;
                    spawn_fetch_selected_git_commit_detail(state, api, tx);
                }
            }
            SidePanelKind::None => {}
        },
        KeyCode::Up => match state.side_panel {
            SidePanelKind::TurnChanges => {
                state.turn_changes_panel.file_idx =
                    state.turn_changes_panel.file_idx.saturating_sub(1);
                state.turn_changes_panel.diff_scroll = 0;
                spawn_fetch_selected_turn_diff(state, api, tx);
            }
            SidePanelKind::GitStatus => {
                match state.git_panel.view_tab {
                    GitPanelTab::WorkingTree => {
                        state.git_panel.file_idx = state.git_panel.file_idx.saturating_sub(1);
                    }
                    GitPanelTab::Commits => {
                        state.git_panel.commit_file_idx =
                            state.git_panel.commit_file_idx.saturating_sub(1);
                    }
                }
                state.git_panel.diff_scroll = 0;
                spawn_fetch_selected_git_diff(state, api, tx);
            }
            SidePanelKind::None => {}
        },
        KeyCode::Down => match state.side_panel {
            SidePanelKind::TurnChanges => {
                state.turn_changes_panel.file_idx =
                    state.turn_changes_panel.file_idx.saturating_add(1);
                state.turn_changes_panel.diff_scroll = 0;
                spawn_fetch_selected_turn_diff(state, api, tx);
            }
            SidePanelKind::GitStatus => {
                match state.git_panel.view_tab {
                    GitPanelTab::WorkingTree => {
                        state.git_panel.file_idx = state.git_panel.file_idx.saturating_add(1);
                    }
                    GitPanelTab::Commits => {
                        state.git_panel.commit_file_idx =
                            state.git_panel.commit_file_idx.saturating_add(1);
                    }
                }
                state.git_panel.diff_scroll = 0;
                spawn_fetch_selected_git_diff(state, api, tx);
            }
            SidePanelKind::None => {}
        },
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        AgentSessionCapabilities, SessionOrigin, SessionSnapshot, WsEventType, now_millis,
    };
    use ratatui::backend::TestBackend;
    use serde_json::json;

    fn make_sample_state() -> TuiState {
        let mut state = TuiState::new(
            PathBuf::from("/tmp/hmux-test/agents.json"),
            PathBuf::from("/tmp/project"),
            12345,
            "http://127.0.0.1:4321".to_string(),
        );
        state.ws_connected = true;
        state.agents = vec![AgentInfo {
            id: "claude".to_string(),
            name: "Claude Code".to_string(),
            description: "Coding agent".to_string(),
            command: "claude".to_string(),
            args: vec![],
            env: HashMap::new(),
            context_window: Some(200_000),
            allow_as_sub_agent: true,
            is_antigravity: false,
            sub_agent_modes: crate::config::SubAgentModeMapping::default(),
            sub_agent_models: crate::config::SubAgentModelConfig::default(),
            quota: None,
            quota_configured: false,
            quota_command_installed: false,
            installed: true,
            resolved_path: Some("/usr/local/bin/claude".to_string()),
        }];

        let root_snap = SessionSnapshot {
            tab_id: "tab-root-1".to_string(),
            parent_tab_id: None,
            child_tab_ids: vec!["tab-sub-1".to_string()],
            agent_id: "claude".to_string(),
            agent_name: "Claude Code".to_string(),
            cwd: PathBuf::from("/tmp/project"),
            acp_session_id: Some("acp-1".to_string()),
            title: Some("TUI 架构设计".to_string()),
            updated_at: None,
            origin: SessionOrigin::New,
            session_capabilities: AgentSessionCapabilities::default(),
            depth: 0,
            max_depth: 1,
            call_stack: vec!["claude".to_string()],
            collaboration_enabled: true,
            mcp_injected: true,
            collaboration: Some(crate::config::CollaborationConfig::default()),
            sub_agent_mode: None,
            applied_session_mode: None,
            applied_model: None,
            session_modes: None,
            status: TabStatus::Running,
            error_message: None,
            pid: Some(1111),
            context_used: Some(24_000),
            context_window: Some(200_000),
            session_cost: None,
            token_usage: None,
            config_options: vec![],
            available_commands: vec![],
        };
        let sub_snap = SessionSnapshot {
            tab_id: "tab-sub-1".to_string(),
            parent_tab_id: Some("tab-root-1".to_string()),
            child_tab_ids: vec![],
            agent_id: "codex".to_string(),
            agent_name: "Codex CLI".to_string(),
            cwd: PathBuf::from("/tmp/project"),
            acp_session_id: Some("acp-2".to_string()),
            title: None,
            updated_at: None,
            origin: SessionOrigin::New,
            session_capabilities: AgentSessionCapabilities::default(),
            depth: 1,
            max_depth: 1,
            call_stack: vec!["claude".to_string(), "codex".to_string()],
            collaboration_enabled: false,
            mcp_injected: false,
            collaboration: None,
            sub_agent_mode: Some("read-only".to_string()),
            applied_session_mode: Some("read-only".to_string()),
            applied_model: Some("gpt-5-codex".to_string()),
            session_modes: None,
            status: TabStatus::WaitingPermission,
            error_message: None,
            pid: Some(2222),
            context_used: None,
            context_window: None,
            session_cost: None,
            token_usage: None,
            config_options: vec![],
            available_commands: vec![],
        };
        state.hydrate_sessions(vec![root_snap, sub_snap]);
        state.open_in_split("tab-sub-1");
        state.apply_ws_envelope(
            WsEnvelope::new(
                WsEventType::SessionUpdate,
                "tab-root-1",
                None,
                json!({
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": { "type": "text", "text": "## 完成\n\n- 支持 `tmux` 渲染\n- 严格隔离单栏复制" }
                    }
                }),
            ),
            false,
        );
        state.apply_ws_envelope(
            WsEnvelope::new(
                WsEventType::PermissionRequested,
                "tab-sub-1",
                Some("tab-root-1".to_string()),
                json!({
                    "request_id": "perm-1",
                    "toolCall": { "toolCallId": "tc1", "title": "Read file Cargo.toml", "kind": "read" },
                    "options": [{ "optionId": "allow", "name": "允许一次", "kind": "allow_once" }],
                    "is_read_only_subagent": true
                }),
            ),
            false,
        );
        let _ = now_millis();
        state
    }

    fn buffer_to_text(buf: &ratatui::buffer::Buffer) -> String {
        let area = *buf.area();
        let mut lines = Vec::new();
        for y in area.y..area.bottom() {
            let mut row = String::new();
            let mut x = area.x;
            while x < area.right() {
                if let Some(cell) = buf.cell((x, y)) {
                    let sym = cell.symbol();
                    let w = unicode_width::UnicodeWidthStr::width(sym);
                    row.push_str(sym);
                    x += w.max(1) as u16;
                } else {
                    x += 1;
                }
            }
            lines.push(row);
        }
        lines.join("\n")
    }

    #[test]
    fn renders_wide_and_narrow_tmux_viewports_without_panic() {
        let mut state = make_sample_state();
        let mut hits = HitMap::default();

        // Wide split view (160x45)
        let backend_wide = TestBackend::new(160, 45);
        let mut term_wide = Terminal::new(backend_wide).unwrap();
        term_wide
            .draw(|f| {
                render_app(f, &state, &mut hits, None);
            })
            .unwrap();
        let buf_str = buffer_to_text(term_wide.backend().buffer());
        assert!(buf_str.contains("hmux"));
        assert!(buf_str.contains("Claude Code"));
        assert!(buf_str.contains("Codex CLI"));
        assert!(buf_str.contains("需要审批"));

        // Narrow tmux split pane (80x24) with drawer and modal
        state.drawer_open = true;
        state.modal = ActiveModal::CommandPalette(CommandPaletteState::default());
        let backend_narrow = TestBackend::new(80, 24);
        let mut term_narrow = Terminal::new(backend_narrow).unwrap();
        term_narrow
            .draw(|f| {
                render_app(f, &state, &mut hits, None);
            })
            .unwrap();
        let narrow_str = buffer_to_text(term_narrow.backend().buffer());
        assert!(narrow_str.contains("全局命令面板"));

        // Render TurnChanges & GitStatus side panels at both wide (docked) and narrow (modal) sizes
        state.modal = ActiveModal::None;
        state.drawer_open = false;
        state.side_panel = SidePanelKind::TurnChanges;
        state.focus = FocusZone::SidePanel;
        let mut term_tc_wide = Terminal::new(TestBackend::new(150, 40)).unwrap();
        term_tc_wide
            .draw(|f| {
                render_app(f, &state, &mut hits, None);
            })
            .unwrap();
        assert!(buffer_to_text(term_tc_wide.backend().buffer()).contains("每轮文件变更"));

        state.side_panel = SidePanelKind::GitStatus;
        let mut term_git_narrow = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term_git_narrow
            .draw(|f| {
                render_app(f, &state, &mut hits, None);
            })
            .unwrap();
        assert!(buffer_to_text(term_git_narrow.backend().buffer()).contains("Git 状态"));
    }
}
