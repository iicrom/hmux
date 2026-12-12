use crate::protocol::SessionSnapshot;
use agent_client_protocol::v1::schema::{
    SessionConfigOption, SessionConfigOptionCategory, SessionConfigSelectOptions,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashQueryKind {
    Command(String),
    ModelArg(String),
    EffortArg(String),
    ModeArg(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashActionMode {
    SendPrompt,
    FillInput,
    LocalAction,
}

#[derive(Debug, Clone)]
pub struct SlashMenuEntry {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub category: String,
    pub command_text: String,
    pub mode: SlashActionMode,
}

pub fn normalize_command_name(name: &str) -> &str {
    name.trim().trim_start_matches('/')
}

pub fn parse_slash_query(input: &str) -> Option<SlashQueryKind> {
    if !input.starts_with('/') {
        return None;
    }
    let after = &input[1..];
    if after.contains('\n') {
        return None;
    }
    if let Some((cmd, rest)) = after.split_once(char::is_whitespace) {
        let lower = cmd.to_ascii_lowercase();
        if lower == "model" {
            return Some(SlashQueryKind::ModelArg(rest.trim().to_string()));
        }
        if lower == "effort" {
            return Some(SlashQueryKind::EffortArg(rest.trim().to_string()));
        }
        if lower == "mode" {
            return Some(SlashQueryKind::ModeArg(rest.trim().to_string()));
        }
        return None;
    }
    Some(SlashQueryKind::Command(after.to_ascii_lowercase()))
}

pub fn find_config_option<'a>(
    options: &'a [SessionConfigOption],
    target: SessionConfigOptionCategory,
    fallback_id: &str,
) -> Option<&'a SessionConfigOption> {
    options
        .iter()
        .find(|opt| opt.category == Some(target.clone()))
        .or_else(|| options.iter().find(|opt| opt.id.to_string() == fallback_id))
}

pub fn flatten_select_choices(opt: &SessionConfigOption) -> Vec<(String, String, Option<String>)> {
    let agent_client_protocol::v1::schema::SessionConfigKind::Select(sel) = &opt.kind else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match &sel.options {
        SessionConfigSelectOptions::Ungrouped(items) => {
            for item in items {
                out.push((
                    item.value.to_string(),
                    item.name.clone(),
                    item.description.clone(),
                ));
            }
        }
        SessionConfigSelectOptions::Grouped(groups) => {
            for g in groups {
                for item in &g.options {
                    out.push((
                        item.value.to_string(),
                        item.name.clone(),
                        item.description.clone(),
                    ));
                }
            }
        }
        _ => {}
    }
    out
}

pub fn available_mode_choices(session: &SessionSnapshot) -> Vec<(String, String, Option<String>)> {
    if let Some(modes) = &session.session_modes
        && !modes.available_modes.is_empty()
    {
        return modes
            .available_modes
            .iter()
            .map(|m| (m.id.clone(), m.name.clone(), m.description.clone()))
            .collect();
    }
    if let Some(opt) = find_config_option(
        &session.config_options,
        SessionConfigOptionCategory::Mode,
        "mode",
    ) {
        return flatten_select_choices(opt);
    }
    Vec::new()
}

pub fn build_slash_entries(
    session: &SessionSnapshot,
    query: &SlashQueryKind,
) -> Vec<SlashMenuEntry> {
    match query {
        SlashQueryKind::ModeArg(arg) => {
            let choices = available_mode_choices(session);
            let q = arg.to_ascii_lowercase();
            choices
                .into_iter()
                .filter(|(val, name, _)| {
                    q.is_empty()
                        || val.to_ascii_lowercase().contains(&q)
                        || name.to_ascii_lowercase().contains(&q)
                })
                .map(|(val, name, desc)| SlashMenuEntry {
                    id: format!("mode-{val}"),
                    title: format!("/mode {val}"),
                    subtitle: desc.unwrap_or(name),
                    category: "会话模式".to_string(),
                    command_text: format!("/mode {val}"),
                    mode: SlashActionMode::LocalAction,
                })
                .collect()
        }
        SlashQueryKind::ModelArg(arg) => {
            let Some(opt) = find_config_option(
                &session.config_options,
                SessionConfigOptionCategory::Model,
                "model",
            ) else {
                return Vec::new();
            };
            let q = arg.to_ascii_lowercase();
            flatten_select_choices(opt)
                .into_iter()
                .filter(|(val, name, _)| {
                    q.is_empty()
                        || val.to_ascii_lowercase().contains(&q)
                        || name.to_ascii_lowercase().contains(&q)
                })
                .map(|(val, name, desc)| SlashMenuEntry {
                    id: format!("model-{val}"),
                    title: format!("/model {val}"),
                    subtitle: desc.unwrap_or(name),
                    category: "切换模型".to_string(),
                    command_text: format!("/model {val}"),
                    mode: SlashActionMode::LocalAction,
                })
                .collect()
        }
        SlashQueryKind::EffortArg(arg) => {
            let Some(opt) = find_config_option(
                &session.config_options,
                SessionConfigOptionCategory::ThoughtLevel,
                "effort",
            ) else {
                return Vec::new();
            };
            let q = arg.to_ascii_lowercase();
            flatten_select_choices(opt)
                .into_iter()
                .filter(|(val, name, _)| {
                    q.is_empty()
                        || val.to_ascii_lowercase().contains(&q)
                        || name.to_ascii_lowercase().contains(&q)
                })
                .map(|(val, name, desc)| SlashMenuEntry {
                    id: format!("effort-{val}"),
                    title: format!("/effort {val}"),
                    subtitle: desc.unwrap_or(name),
                    category: "推理强度".to_string(),
                    command_text: format!("/effort {val}"),
                    mode: SlashActionMode::LocalAction,
                })
                .collect()
        }
        SlashQueryKind::Command(q) => {
            let mut entries = Vec::new();
            for cmd in &session.available_commands {
                let clean = normalize_command_name(&cmd.name);
                if clean.is_empty() {
                    continue;
                }
                if !q.is_empty()
                    && !clean.to_ascii_lowercase().contains(q)
                    && !cmd.description.to_ascii_lowercase().contains(q)
                {
                    continue;
                }
                let has_hint = cmd
                    .input
                    .as_ref()
                    .and_then(|_| Some(true))
                    .unwrap_or(false);
                entries.push(SlashMenuEntry {
                    id: format!("acp-{clean}"),
                    title: format!("/{clean}"),
                    subtitle: cmd.description.clone(),
                    category: "Agent ACP".to_string(),
                    command_text: format!("/{clean}"),
                    mode: if has_hint {
                        SlashActionMode::FillInput
                    } else {
                        SlashActionMode::SendPrompt
                    },
                });
            }

            let mut builtins: Vec<(&str, &str, SlashActionMode)> = Vec::new();
            if find_config_option(
                &session.config_options,
                SessionConfigOptionCategory::Model,
                "model",
            )
            .is_some()
            {
                builtins.push(("model", "切换当前会话模型 (/model <id>)", SlashActionMode::FillInput));
            }
            if find_config_option(
                &session.config_options,
                SessionConfigOptionCategory::ThoughtLevel,
                "effort",
            )
            .is_some()
            {
                builtins.push(("effort", "切换推理强度 (/effort <level>)", SlashActionMode::FillInput));
            }
            if !available_mode_choices(session).is_empty() {
                builtins.push(("mode", "切换 ACP 会话模式 (/mode <id>)", SlashActionMode::FillInput));
            }
            builtins.extend([
                ("collab", "查看或编辑当前会话 Sub-Agent 协作策略 (/collab edit)", SlashActionMode::LocalAction),
                ("clear", "清空当前会话本地消息时间线", SlashActionMode::LocalAction),
                ("stop", "停止当前正在执行的轮次 (session/cancel)", SlashActionMode::LocalAction),
                ("new", "打开新建 ACP 会话弹窗", SlashActionMode::LocalAction),
                ("history", "打开 ACP 历史会话浏览器", SlashActionMode::LocalAction),
                ("split", "切换左右/上下双屏并列视图", SlashActionMode::LocalAction),
                ("changes", "打开/关闭每轮文件变更面板 (Alt+D)", SlashActionMode::LocalAction),
                ("git", "打开/关闭 Git 状态与提交历史面板 (Alt+I)", SlashActionMode::LocalAction),
                ("logs", "展开/收起底部 ACP & Stderr 调试日志抽屉", SlashActionMode::LocalAction),
                ("agents", "打开全局 Agents 配置管理", SlashActionMode::LocalAction),
                ("quota", "查看全局 Agent 额度总览", SlashActionMode::LocalAction),
                ("approval", "打开跨会话全局审批与交互中心", SlashActionMode::LocalAction),
                ("close", "关闭当前会话并销毁进程树", SlashActionMode::LocalAction),
                ("detach", "退出 TUI（后台 hmux-server 持续运行）", SlashActionMode::LocalAction),
                ("quit", "退出 TUI（等同 /detach）", SlashActionMode::LocalAction),
                ("help", "显示斜杠命令与 TUI 快捷键帮助", SlashActionMode::LocalAction),
            ]);

            for (name, desc, mode) in builtins {
                if !q.is_empty() && !name.contains(q) && !desc.to_ascii_lowercase().contains(q) {
                    continue;
                }
                if entries
                    .iter()
                    .any(|e| normalize_command_name(&e.command_text).eq_ignore_ascii_case(name))
                {
                    continue;
                }
                entries.push(SlashMenuEntry {
                    id: format!("builtin-{name}"),
                    title: format!("/{name}"),
                    subtitle: desc.to_string(),
                    category: "Hmux".to_string(),
                    command_text: format!("/{name}"),
                    mode,
                });
            }

            entries
        }
    }
}

pub fn build_help_markdown(session: &SessionSnapshot) -> String {
    let mut lines = Vec::new();
    lines.push(format!("### `/` 斜杠命令帮助 ({})", session.agent_name));
    if !session.available_commands.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "**{} 原生 ACP 命令 ({}):**",
            session.agent_name,
            session.available_commands.len()
        ));
        for cmd in &session.available_commands {
            let clean = normalize_command_name(&cmd.name);
            lines.push(format!("- `/{clean}` — {}", cmd.description));
        }
    }
    lines.push(String::new());
    lines.push("**Hmux 工作台快捷命令:**".to_string());
    if let Some(m) = find_config_option(
        &session.config_options,
        SessionConfigOptionCategory::Model,
        "model",
    ) {
        let choices: Vec<String> = flatten_select_choices(m)
            .into_iter()
            .map(|(v, _, _)| format!("`{v}`"))
            .collect();
        lines.push(format!("- `/model <id>` — 切换模型 (可选: {})", choices.join(", ")));
    }
    if let Some(e) = find_config_option(
        &session.config_options,
        SessionConfigOptionCategory::ThoughtLevel,
        "effort",
    ) {
        let choices: Vec<String> = flatten_select_choices(e)
            .into_iter()
            .map(|(v, _, _)| format!("`{v}`"))
            .collect();
        lines.push(format!("- `/effort <level>` — 切换推理强度 (可选: {})", choices.join(", ")));
    }
    let mode_choices = available_mode_choices(session);
    if !mode_choices.is_empty() {
        let choices: Vec<String> = mode_choices
            .into_iter()
            .map(|(v, _, _)| format!("`{v}`"))
            .collect();
        lines.push(format!("- `/mode <id>` — 切换会话模式 (可选: {})", choices.join(", ")));
    }
    lines.push("- `/collab` · `/changes` · `/git` · `/clear` · `/stop` · `/new` · `/history` · `/split` · `/logs` · `/agents` · `/approval` · `/close` · `/detach`".to_string());
    lines.push(String::new());
    lines.push("**TUI 双态快捷键 (完全避开 tmux `Ctrl+B`):**".to_string());
    lines.push("- **全局**: `Ctrl+P` 命令面板 · `Alt+N/H/G/S/D/I/A/L/B/T` 快捷开关 · `Ctrl+Q` 退出 TUI（后台保活）".to_string());
    lines.push("- **输入态**: Emacs Readline (`Ctrl+A/E/K/U/W/Y/T`, `Alt+F/B/D`) · `Enter` 发送 · `Shift+Enter` / `Ctrl+J` 换行 · `Esc` 进入导航态".to_string());
    lines.push("- **导航态**: `Tab` 切焦点 · `j/k` 滚屏/移动 · `Space/Enter` 折叠/输入 · `y` 复制 · `m` 切换鼠标捕获 · `q` 退出 TUI".to_string());
    lines.join("\n")
}
