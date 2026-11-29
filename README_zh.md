# Hmux (`hmux`)

<p align="center">
  <strong>本地 ACP 多 Agent 聚合网关、终端 TUI 与单窗口 Web 工作台</strong>
</p>

<p align="center">
  <a href="./README.md">English</a> · <a href="./README_zh.md">简体中文</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-0.2.0-indigo" alt="Version 0.2.0" />
  <img src="https://img.shields.io/badge/rust-edition%202024-orange" alt="Rust Edition 2024" />
  <img src="https://img.shields.io/badge/ACP-v1%20native-emerald" alt="ACP v1 Native" />
  <img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License Apache-2.0" />
</p>

---

**Hmux**（`hmux`）是一个基于官方 Rust **Agent Client Protocol (ACP)** SDK（`agent-client-protocol`）构建的轻量级本地多 Agent 聚合网关，同时提供 **`tmux` 深度兼容的交互式终端 TUI** 与 **单窗口 Web 工作台**（Local ACP Multiplexer）。

它将本机已安装的各类支持 ACP 协议的编程 Agent（如 **Claude Code**、**Antigravity CLI (`agy`)**、**Codex CLI**、**OpenCode** 等）统一托管在后台常驻服务 `hmux-server` 中运行（TUI 与浏览器工作台实时互通；退出 TUI 不影响后台运行，通过 `hmux kill-server` 关闭服务），并通过**方案 A（项目级按需动态注入 Loopback MCP）**提供受控、防递归的子 Agent 协同能力。

> 详细架构与工程设计规格请参阅 [《Hmux V0.1 架构与工程实施设计文档》](./hmux_v0_1.md)。

---

## 核心特性 (v0.1)

- **单二进制 `tmux` 风格 Client / Server 架构（`hmux`）**
  - `hmux`（或 `hmux tui`）：直接进入全屏交互式 TUI，并按需自动在后台脱离终端会话拉起 `hmux-server`；按 `q` / `Ctrl+Q` 退出 TUI 仅断开客户端连接，后台会话持续保活运行。
  - `hmux start-server` / `hmux ls` / `hmux kill-server`：手动启动后台守护进程、查看存活会话树状态、或安全停止服务并级联清理全部 ACP 子进程组。
  - `hmux serve`：在前台启动 `hmux-server`，负责管理 ACP 子进程池、提供本地 REST/WebSocket 服务并静态托管 Web 前端。
  - `hmux mcp-relay`：内置零外部脚本依赖的轻量级 stdio JSON-RPC MCP 代理子命令，仅在开启协作的项目主会话中由网关按需动态注入。
- **`tmux` 深度适配的全功能 TUI 工作台**
  - **与 Web 端全功能对齐**：树形会话栏、左右/上下自适应分屏（窄 `tmux` 分屏自动切换上下堆叠）、流式 Markdown / GFM 表格渲染、可折叠思考卡片、工具 Unified/Split Diff、内联与全局权限审批 & Elicitation（Form 表单校验与 URL 跳转）、历史会话恢复、目录浏览器、Agents 配置管理以及底部 ACP & Stderr 诊断抽屉。
  - **零 `Ctrl+B` 冲突的 Input / Normal 双态交互**：输入态保留完整 Emacs Readline、括号粘贴与 `/` 斜杠菜单；按 `Esc` 进入导航态进行单键切换/滚动/折叠；全局 `Ctrl+P` 呼出命令面板，兼容 `Alt+<Key>`。
  - **单栏边界约束划词复制 + OSC 52 穿透**：鼠标在聊天区或日志区拖选严格限制在单栏内部（绝不串选侧栏与分屏边框），自动通过 OSC 52（支持 `tmux` DCS 穿透）与系统剪贴板复制；Normal 态按 `m` 可随时关闭鼠标捕获交给 `tmux` 原生复制模式。
- **纯原生 ACP v1 全生命周期驱动**
  - 完整打通 `initialize`、`session/new`、`session/list`、`session/load`、`session/resume`、`session/delete`、`session/prompt`、`session/update` 与 `session/cancel`。
  - **ACP 历史会话管理与回放**：支持按 Agent 调用 `session/list` 浏览历史会话（支持游标分页与目录筛选）、通过 `session/load` 完整回放历史消息流并无缝继续多轮对话（或通过 `session/resume` 快速恢复上下文）、通过 `session/delete` 清理历史记录，并实时同步 `session_info_update` 会话标题。
  - **动态会话配置（Model & Effort）**：支持通过 `session/set_config_option` 在线切换 Agent 模型列表与推理强度（Thought Level / Reasoning Effort）。
  - **交互式权限审批与结构化信息采集（Permission & Elicitation）**：原生支持 `session/request_permission` 以及 `elicitation/create`（支持带 JSON Schema 校验的 **Form 表单模式**与带 `elicitation/complete` 追踪的 **URL 外部浏览器交互模式**），既可在单会话底部就地处理，也可在跨会话**全局审批与交互中心**一键集中批复。
  - **斜杠命令与 Token 遥测**：自动同步 ACP `available_commands` 并提供 `/` 自动补全菜单；实时展示输入/输出/思考/缓存 Token 明细、Context Window 容量进度条以及会话费用统计。
- **受控的项目级子 Agent 协作（方案 A）**
  - **默认零污染**：未配置 `<cwd>/.agents/hub.json` 或 `collaboration.enabled: false` 的普通项目不注入任何 MCP 服务，零额外上下文开销。
  - **内置 Loopback MCP 委派工具**：开启协作的主会话自动获得 `list_agents` 与 `delegate_task` 两个核心工具，支持 NDJSON 流式心跳保活（自动转为 MCP `notifications/progress`）以及通过 `sub_session_id` 进行多轮追问复用。
  - **双层防递归与安全门控**：
    - *第一层（`mcp-relay` 进程侧）*：当 `AGENT_HUB_DEPTH >= AGENT_HUB_MAX_DEPTH` 时，`tools/list` 直接返回 `{"tools": []}`，子 Agent 零上下文污染。
    - *第二层（Bridge `/internal/mcp` 服务端侧）*：不信任客户端自报深度，严格通过每会话独立高熵 `X-Hub-Token` 查表校验：强制 v0.1 深度上限 `maxDepth <= 1`、校验 `allowedSubAgents` 白名单、拦截 `call_stack` 调用环路、限制 `maxFanOut` 最大并发子会话数，并在 `read-only` 模式下自动为子 Agent 注入只读约束指令与审批警告徽标。
  - **级联取消与防孤儿清理**：停止或关闭父会话时自动递归遍历所有子会话，级联触发 `session/cancel` 或进程组清理（`SIGTERM` -> 宽限期 -> `SIGKILL`）。
- **单窗口多面板现代化 Web 工作台**
  - **树形会话栏与多态状态灯**：直观呈现主会话与嵌套子会话层级，实时同步状态灯（`Starting`、`Idle`、`Running`、`WaitingPermission`、`WaitingElicitation`、`Error`、`Closed`）与浏览器桌面通知。
  - **左右双屏并列视图（Split View）**：支持拖拽调节分屏比例，将主控 Agent 与委派子 Agent 左右同屏并排对比。
  - **富流式消息时间线**：支持流式 Markdown 渲染、可折叠思考过程（`agent_thought_chunk`）、带文件 Unified Diff 的工具调用卡片（`tool_call`）以及任务计划进度条（`plan`）。
  - **可视化目录选择器与 Agent 注册表管理器**：内置本地目录浏览器（自动识别 Git 仓库与 `.agents/hub.json` 协作标识，支持新建文件夹）以及可视化管理 `~/.hmux/agents.json` 的配置弹窗。
  - **命令面板与 Emacs Readline 编辑体验**：支持 `Cmd+K` / `Ctrl+Shift+K` 全局命令面板、`Alt` 工作台快捷键，且所有输入框原生支持完整的 Emacs Readline 快捷键。
  - **自适应明暗主题与协议调试抽屉**：支持 明亮 / 暗黑 / 跟随系统 主题一键切换；底部可折叠抽屉实时展示原始 ACP JSON 事件流与子进程 `stderr` 诊断日志。

---

## 系统架构

```text
+-----------------------------------------------------------------------------------+
|                        单窗口 Web 控制台 (React + TypeScript)                     |
|  [左侧会话树栏] | [主屏 & 右侧副屏并列交互区]      | [跨会话全局审批与交互中心]   |
|                 | [底部原始 ACP JSON & Stderr 抽屉] | [Cmd+K 全局命令面板]        |
+-----------------------------------------+-----------------------------------------+
                                          |
                     REST API (/api/*) & WebSocket (/ws)
                          (严格绑定本地回环 127.0.0.1)
                                          |
+-----------------------------------------v-----------------------------------------+
|                       Hmux 守护进程 (`hmux serve`)                                  |
|                                                                                   |
|  +-----------------------------------------------------------------------------+  |
|  | SessionManager: 会话树维护、Token 鉴权、审批与 Elicitation 挂起队列、级联取消 |  |
|  +--------------+-----------------------------------------------+--------------+  |
|                 |                                               |                 |
|      ACP stdio (stdin/stdout)                        ACP stdio (stdin/stdout)     |
|        + stderr 按行实时采集                           + stderr 按行实时采集      |
+-----------------|-----------------------------------------------|-----------------+
                  |                                               |
                  v                                               v
+-----------------------------------+           +-----------------------------------+
|   主会话 ACP Agent 进程 (Depth 0) |           |   子代理 ACP Agent 进程 (Depth 1) |
|   (如 Claude Code / Codex CLI)    |           |   (如 Antigravity CLI `agy`)      |
|                 |                 |           |                                   |
|   由 `session/new` 动态按需拉起   |           |  `mcp_servers: []` (零 MCP 注入,  |
|                 v                 |           |   深度触顶截断 & 只读约束提示词)  |
|  +-----------------------------+  |           +-----------------------------------+
|  | `hmux mcp-relay`            |  |                             ^
|  | (stdio JSON-RPC MCP 服务)   |  |                             |
|  +--------------+--------------+  |                             |
+-----------------|-----------------+                             |
                  |                                               |
                  +---- 内部 HTTP NDJSON 流 (/internal/mcp/*) ----+
                        Header: X-Hub-Token (双层防递归与并发门控)
```

### 目录结构

```text
hmux/
├── Cargo.toml                      # Rust Workspace 根配置 (Edition 2024, Apache-2.0)
├── hmux_v0_1.md                    # V0.1 架构与工程实施设计规格书
├── crates/
│   └── hmux/
│       ├── Cargo.toml
│       ├── src/
│       │   ├── main.rs             # CLI 入口 (`tui` | `start-server` | `kill-server` | `ls` | `serve` | `mcp-relay`)
│       │   ├── lib.rs              # 库模块导出
│       │   ├── config.rs           # `~/.hmux/agents.json`、运行时路径与 `.agents/hub.json` 解析校验
│       │   ├── daemon.rs           # `tmux` 风格后台 `hmux-server` 守护进程管理 (`ensure`, `kill-server`, `ls`)
│       │   ├── discovery.rs        # PATH 可执行文件解析与系统代理环境变量继承
│       │   ├── protocol.rs         # 前后端 REST/WS 消息结构、SessionSnapshot 与内部 IPC 类型
│       │   ├── acp/
│       │   │   ├── mod.rs
│       │   │   ├── client.rs       # 原生 `agent-client-protocol` v1 客户端异步事件循环
│       │   │   └── process.rs      # 子进程拉起、Unix 进程组隔离、stderr 采集与进程树清理
│       │   ├── manager.rs          # SessionManager 会话树、审批/Elicitation 队列、级联取消与委派
│       │   ├── server.rs           # Axum REST 控制面、WebSocket(`/ws`) 与内部 MCP Bridge 路由
│       │   ├── mcp_relay.rs        # `hmux mcp-relay` stdio JSON-RPC MCP 服务实现
│       │   └── tui/                # Ratatui 终端工作台 (`tmux` 渲染兼容、OSC 52、Emacs Readline、弹窗)
│       └── tests/
│           └── integration_e2e.rs  # 端到端 ACP 闭环、审批、子 Agent 委派与守护进程集成测试
└── web/                            # React 19 + TypeScript + Tailwind CSS v4 单窗口前端
    ├── package.json
    └── src/
        ├── App.tsx                 # 工作台三区布局、左右分屏拖拽与全局键盘快捷键
        ├── store/hubStore.tsx      # 会话树状态机、WebSocket 实时同步与审批队列管理
        ├── types/protocol.ts       # 与后端 protocol.rs 严格对齐的 TypeScript 类型
        ├── utils/emacsReadline.ts  # 输入框与文本框的 Emacs Readline 快捷键引擎
        └── components/             # SidebarTree, SessionPane, ChatStream, ToolCard,
                                    # PermissionBar, ElicitationBar, SessionConfigBar,
                                    # GlobalApprovalCenter, CommandPalette, LogDrawer 等组件
```

---

## 快速开始

### 环境要求

1. **Rust 工具链**：Rust `1.85+`（支持 Edition 2024）与 `cargo`。
2. **Node.js**：Node.js `20+` 与 `npm`（用于构建 Web 前端静态产物）。
3. **本地 ACP Agent**：本机已安装至少一个支持 ACP 协议的 Agent CLI（例如 `claude-agent-acp`、`agy`、`codex-acp` 等）。

### 1. 构建 Web 前端

```bash
cd web
npm install
npm run build
cd ..
```

构建完成后，前端静态产物将输出至 `web/dist`，`hmux serve` 启动时会自动定位并托管该目录。

### 2. 启动 TUI 与后台守护进程

```bash
# 直接进入交互式 TUI（若后台暂无 hmux-server 将自动拉起）
cargo run --release -p hmux

# 或直接运行构建后的 hmux 二进制：
hmux                     # 进入 TUI 工作台（默认工作目录为 $PWD）
hmux -a claude           # 进入 TUI 并立即在当前目录启动 claude 会话
hmux ls                  # 查看后台 hmux-server 状态与活跃 ACP 会话树
hmux kill-server         # 关闭后台 hmux-server 并级联清理全部 ACP 会话
hmux serve               # 前台运行 hmux-server (http://127.0.0.1:4321)
```

服务启动后默认行为：
- 若 `~/.hmux/agents.json` 不存在，自动生成包含示例 Agent 的全局配置文件（后台服务运行状态与日志写入 `~/.hmux/server.json` 与 `~/.hmux/hmux-server.log`）。
- 严格监听本地回环地址 `http://127.0.0.1:4321`。
- 使用浏览器访问 **[http://127.0.0.1:4321](http://127.0.0.1:4321)** 即可与所有 TUI 客户端实时共享同一份会话工作台。

### CLI 命令行参数

```text
Usage: hmux [OPTIONS] [COMMAND]

Commands:
  tui           启动交互式 TUI（按需自动拉起后台 hmux-server）
  start-server  启动后台 hmux-server 守护进程
  kill-server   关闭后台 hmux-server 并清理全部活跃 ACP 会话
  ls            查看 hmux-server 状态与活跃 ACP 会话树 [aliases: status]
  serve         在前台运行 hmux-server（托管 REST/WebSocket 与 Web 前端）
```

常用参数说明：

| 参数 | 说明 | 默认值 |
| --- | --- | --- |
| `-a, --agent <ID>` | 启动 TUI 时立即在当前目录拉起指定 Agent 会话 | 无 |
| `-C, --cwd <DIR>` | 指定 TUI 或 `-a` 快捷启动的默认工作目录 | `$PWD` |
| `--bind <ADDR>` | 覆盖监听地址（必须为本地回环 IP，如 `127.0.0.1:4321` 或 `[::1]:4321`） | `agents.json` 中的 `bind`（`127.0.0.1:4321`） |
| `--config <PATH>` | 指定全局 Agent 注册表 JSON 文件路径 | `~/.hmux/agents.json` |
| `--web-dir <DIR>` | 指定前端静态构建产物目录（需包含 `index.html`） | 自动探测（`$HMUX_WEB_DIR` 或 `./web/dist`） |

### 前端开发调试模式（HMR 热更新）

如果你需要修改或调试 `web/` 目录下的前端界面：

```bash
# 终端 1：启动 Rust 后端服务 (127.0.0.1:4321)
cargo run -p hmux -- serve

# 终端 2：启动 Vite 前端开发服务器
cd web
npm run dev
```

---

## 配置文件规范

### 1. 全局 Agent 注册表（`~/.hmux/agents.json`）

服务启动时自动加载；也可直接在 Web 控制台顶部点击 **Agents 配置菜单**（或按 `Alt+G`）可视化添加、编辑和删除。

```json
{
  "bind": "127.0.0.1:4321",
  "agents": [
    {
      "id": "claude",
      "name": "Claude Code",
      "description": "擅长复杂代码重构、多文件修改与架构实现",
      "command": "/usr/local/bin/claude-agent-acp",
      "args": [],
      "env": {},
      "context_window": 200000
    },
    {
      "id": "agy",
      "name": "Antigravity CLI",
      "description": "擅长超大上下文代码库分析、文档阅读与方案评审",
      "command": "agy",
      "args": ["acp"],
      "env": {},
      "context_window": 1000000
    },
    {
      "id": "codex",
      "name": "Codex CLI",
      "description": "擅长精准代码补丁、单测编写与安全审查",
      "command": "/usr/local/bin/codex-acp",
      "args": [],
      "env": {},
      "context_window": 200000
    }
  ]
}
```

- **`id`**：Agent 唯一标识（仅允许 ASCII 字母、数字、`-` 与 `_`）。
- **`command`**：可执行文件绝对路径或 `PATH` 中的命令名。Hmux 会自动通过 `PATH` 检测二进制是否已安装，并在前端展示解析后的实际路径。
- **`args` / `env`**：启动子进程时的命令行参数与附加环境变量。Hmux 会自动继承当前终端或 macOS 系统代理设置（`HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY` 或 `scutil --proxy`）。
- **`context_window`** *(可选)*：预设的上下文窗口大小（Token 数），用于展示会话上下文容量百分比进度条。

### 2. 项目级协作配置（`<project_cwd>/.agents/hub.json`）

仅在新建主会话并指定工作目录 `cwd` 时按需读取。**若该文件不存在或 `collaboration.enabled` 为 `false`，Hmux 不会向会话注入任何 MCP 服务，普通项目零感知。**

```json
{
  "collaboration": {
    "enabled": true,
    "allowedSubAgents": ["agy", "codex"],
    "maxDepth": 1,
    "maxFanOut": 3,
    "subAgentMode": "read-only"
  }
}
```

| 字段 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `false` | 是否为该项目的主会话（`depth == 0`）动态注入内置 `hmux mcp-relay` 服务。 |
| `allowedSubAgents` | `string[] \| null` | `null`（允许除自身外全部） | 允许委派的子 Agent ID 白名单。设为空数组 `[]` 时禁止任何委派；省略该字段时默认允许除自身及当前调用栈外的所有已注册 Agent。 |
| `maxDepth` | `u8` | `1` | 最大委派深度。v0.1 服务端强制按 `min(val, 1)` 钳制上限为 `1`，彻底杜绝子 Agent 再次套娃委派。 |
| `maxFanOut` | `usize` | `3` | 同一根会话下允许同时运行的最大活跃子 Agent 数量。 |
| `subAgentMode` | `string` | `"read-only"` | 设为 `"read-only"` 时，Hmux 会在委派子 Agent 的首轮 Prompt 前自动附加严格的只读边界指令，并在该子 Agent 发起权限审批或 Elicitation 时高亮提示「只读子代理」。 |

---

## 内置 Loopback MCP 协作工具

当项目开启协作时，主会话（`depth == 0`）会通过 `session/new` 自动挂载名为 `hmux` 的 stdio MCP 服务，暴露以下 2 个极简工具：

1. **`list_agents`**
   - **输入参数**：`{}`
   - **返回结果**：当前项目白名单允许委派的子 Agent 列表（`[{ "id", "name", "description" }]`，已自动过滤主 Agent 自身及调用栈中的 Agent）。
2. **`delegate_task`**
   - **输入参数**：
     - `agent_id` *(string, 必填)*：目标子 Agent 的 ID。
     - `prompt` *(string, 必填)*：委派给子 Agent 的具体任务指令。
     - `sub_session_id` *(string, 可选)*：前一次委派返回的 `sub_session_id`（即子会话 `tab_id`），传入后可在同一子会话中多轮追问。
   - **执行机制**：在 Web 控制台中实时创建（或复用）嵌套子会话标签页，子 Agent 执行期间的每次 `session/update` 既实时推送到前端界面，又通过 NDJSON 心跳流转发为 MCP `notifications/progress` 刷新父 Agent 防超时计时器；本轮结束后返回 `{ "sub_session_id": "...", "final_response": "...", "status": "completed" }`。

---

## 键盘快捷键

### TUI 工作台快捷键（`tmux` 兼容，零 `Ctrl+B` 冲突）

- **全局操作**：`Ctrl+P` 全局命令面板 · `Ctrl+Q` 退出 TUI（后台 `hmux-server` 持续保活）· `Alt+N/H/G/S/A/L/B/T` 快捷开关
- **输入态 (`INPUT`)**：完整 Emacs Readline 与括号粘贴 · `Enter` 发送 · `Shift+Enter` / `Ctrl+J` 换行 · `Esc` 进入导航态
- **导航态 (`NORMAL`)**：`i` / `Enter` 进入输入 · `Tab` / `Shift+Tab` 切换焦点 · `j`/`k` 滚动/移动 · `o` 折叠/展开卡片 · `n` 新建会话 · `H` 历史会话 · `s` 分屏 · `S` 交换分屏 · `a` 审批中心 · `g` Agents 配置 · `l` 日志抽屉 · `b` 侧边栏 · `t` 切换主题 · `m` 切换鼠标捕获 · `y` 复制 · `K` / `Ctrl+C` 停止运行 · `x` 关闭会话 · `q` 退出 TUI

### Web 全局工作台快捷键

> 焦点在输入框外部时可直接使用 `Alt+<Key>`；当焦点位于输入框/文本框内部时，可使用 `Alt+Shift+<Key>` 触发全局操作（以便将纯 `Alt+<Key>` 完整保留给 Emacs Readline 编辑命令）。

| 快捷键 | 功能说明 |
| --- | --- |
| `Cmd+K` / `Ctrl+Shift+K`（或输入框外 `Ctrl+K`） | 打开 / 关闭 **全局命令面板（Command Palette）** |
| `Alt+N`（或 `Alt+Shift+N`） | 打开 **新建 ACP 会话** 弹窗 |
| `Alt+H`（或 `Alt+Shift+H`） | 打开 **ACP 历史会话浏览器** |
| `Alt+G`（或 `Alt+Shift+G`） | 打开 **Agents 注册表配置菜单** |
| `Alt+S`（或 `Alt+Shift+S`） | 开启 / 关闭 **左右双屏并列视图** |
| `Alt+A`（或 `Alt+Shift+A`） | 打开 **跨会话全局审批与交互中心** |
| `Alt+L`（或 `Alt+Shift+L`） | 展开 / 收起底部 **ACP 调试日志抽屉** |
| `Alt+B`（或 `Alt+Shift+B`） | 收起 / 展开左侧 **会话树侧边栏** |
| `Alt+T`（或 `Alt+Shift+T`） | 循环切换 **明亮 / 暗黑 / 跟随系统 主题** |

### 输入框 Emacs Readline 快捷键

工作台内所有 `<input>` 与 `<textarea>` 均原生支持完整的 Emacs Readline 键位：

| 快捷键 | 功能说明 |
| --- | --- |
| `Ctrl+A` / `Ctrl+E` | 光标跳至行首 / 行尾 |
| `Ctrl+F` / `Ctrl+B` | 光标向前 / 向后移动一个字符 |
| `Alt+F` / `Alt+B` | 光标向前 / 向后移动一个单词 |
| `Ctrl+P` / `Ctrl+N` | 光标向上 / 向下移动一行（或在补全菜单中上下选择） |
| `Ctrl+D` / `Ctrl+H` | 向后 / 向前删除单个字符 |
| `Alt+D` / `Alt+Backspace` (`Ctrl+W`) | 向后 / 向前剪切单词（存入 Kill Ring） |
| `Ctrl+K` / `Ctrl+U` | 剪切至行尾 / 行首（存入 Kill Ring） |
| `Ctrl+Y` | 粘贴（Yank）最近一次剪切的文本 |
| `Ctrl+T` | 交换光标前后字符位置（Transpose） |

---

## REST 与 WebSocket 接口说明

### REST 控制面端点

| 方法与路径 | 说明 |
| --- | --- |
| `GET /api/agents` | 获取 `agents.json` 中已注册的 Agent 列表（含 `installed` 状态与 `resolved_path`）。 |
| `POST /api/agents` | 新增 Agent 配置并持久化至 `agents.json`。 |
| `PUT /api/agents/{agent_id}` | 更新指定 Agent 配置并保存至 `agents.json`。 |
| `DELETE /api/agents/{agent_id}` | 从 `agents.json` 删除指定 Agent。 |
| `GET /api/agents/{agent_id}/history?cwd=...&cursor=...` | 通过 ACP `session/list` 查询指定 Agent 的历史会话列表与会话能力。 |
| `DELETE /api/agents/{agent_id}/history/{session_id}` | 通过 ACP `session/delete` 删除指定的历史会话记录。 |
| `GET /api/fs/browse?path=...&show_hidden=false` | 浏览本机目录，返回面包屑、快捷根目录、Git 仓库标识与 `.agents/hub.json` 标识。 |
| `POST /api/fs/mkdir` | 在指定绝对路径下新建文件夹（`{ "parent_path": "/abs/path", "name": "folder" }`）。 |
| `GET /api/projects/check?cwd=/abs/path` | 校验工作目录是否存在并解析其 `.agents/hub.json` 协作配置。 |
| `GET /api/sessions` | 获取当前所有存活会话的快照列表（`SessionSnapshot[]`）。 |
| `POST /api/sessions` | 创建主会话（Body：`{ "agent_id": "claude", "cwd": "/abs/path" }`）。 |
| `POST /api/sessions/load` | 加载或恢复 ACP 历史会话（Body：`{ "agent_id", "session_id", "cwd", "mode": "auto \| load \| resume" }`）。 |
| `GET /api/sessions/{tab_id}/events` | 获取指定会话内存缓冲的历史事件流（最多保留最近 2,000 条）。 |
| `POST /api/sessions/{tab_id}/prompt` | 向空闲会话发送提示词（Body：`{ "text": "..." }`）。 |
| `POST /api/sessions/{tab_id}/config` | 动态修改会话的 ACP 配置项（Body：`{ "config_id": "model", "value": "..." }`）。 |
| `POST /api/sessions/{tab_id}/cancel` | 触发 `session/cancel` 并自动递归级联取消所有活跃子会话。 |
| `DELETE /api/sessions/{tab_id}` | 关闭会话并终止对应进程组（自动级联清理子会话进程树）。 |
| `POST /api/permissions/{request_id}` | 提交工具权限人工审批结果（`{ "outcome": "selected", "option_id": "..." }` 或 `{ "outcome": "cancelled" }`）。 |
| `POST /api/elicitations/{request_id}` | 提交 ACP Elicitation 交互结果（`{ "action": "accept", "content": { ... } }`、`{ "action": "decline" }` 或 `{ "action": "cancel" }`）。 |

### WebSocket 数据面端点（`GET /ws`）

服务端向所有在线浏览器广播统一格式的 JSON 事件信封：

```json
{
  "type": "session_update | session_created | session_status | permission_requested | permission_resolved | elicitation_requested | elicitation_resolved | elicitation_completed | agent_stderr | session_closed",
  "tab_id": "uuid",
  "parent_tab_id": "uuid | null",
  "timestamp": 1763890000000,
  "payload": {}
}
```

---

## 安全机制与 V0.1 边界说明

- **严格绑定本地回环地址**：`hmux serve` 强制校验监听地址必须为 Loopback IP（`127.0.0.1` 或 `::1`），拒绝绑定 `0.0.0.0` 等公网/局域网地址。
- **原生工具集隔离**：在 ACP `initialize` 阶段显式留空客户端 `fs` 与 `terminal` 能力（仅声明 `elicitation` 的 `form` 与 `url` 能力），确保各 ACP Agent 直接使用其自身原生的文件与终端工具。
- **纯内存态高性能运行**：V0.1 不引入外部数据库，所有会话树与事件流快照（单会话最多 10,000 条）均保存在内存中，轻量无残留。
- **零侵入式 Agent 解析**：禁止全盘扫描二进制目录或扫描系统进程表（`ps` / `lsof`）；仅根据 `~/.hmux/agents.json` 注册表并在 `PATH` 中解析可执行文件。
- **`mcp-relay` 纯净输出保障**：所有 `tracing` 日志严格定向至 `stderr`，确保 `hmux mcp-relay` 的 `stdout` 仅输出纯净的 MCP JSON-RPC 帧。

---

## 测试与验证

运行完整的 Rust 单元测试与端到端（E2E）集成测试套件：

```bash
cargo test --workspace
```

运行前端 TypeScript 类型检查与生产构建校验：

```bash
cd web
npm run typecheck
npm run build
```

---

## 开源许可 (License)

本项目基于 [Apache License, Version 2.0](./LICENSE) 许可开源。
