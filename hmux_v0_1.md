# Hmux V0.1 架构与工程实施设计文档

> **文档定位**：本规格书用于直接指导本地 Coding Agent 完成 V0.1 MVP 开发。请严格遵守本文档的边界约束，优先保证核心链路可运行、可测试，严禁过度设计。

---

## 1. 项目定位与 V0.1 严格边界

### 1.1 核心目标
构建一个基于 **Rust ACP SDK** 的本地多 Agent 聚合网关与单窗口控制台（Local ACP Multiplexer），将用户本机已安装的各类 ACP 编程 Agent（Claude Code、Antigravity CLI、Codex CLI、OpenCode 等）统一收纳至同一前端界面中并行运行，并通过**方案 A（项目级按需动态注入 Loopback MCP）**支持受控的子 Agent 协作。

### 1.2 V0.1 核心范围（In-Scope）
* **单二进制双模式 Rust 服务（`agent-hub`）**：
  * `agent-hub serve`：常驻本地守护进程，管理 ACP 子进程池、提供本地 HTTP/WebSocket 服务并托管静态 Web 前端。
  * `agent-hub mcp-relay`：轻量级 stdio MCP 代理子命令，仅在开启协作的项目中由 Bridge 动态注入。
* **纯原生 ACP 驱动**：完整打通 `initialize`、`session/new`、`session/prompt`、`session/update`、`session/request_permission`、`session/cancel`。
* **项目级协作（方案 A）**：读取项目目录下的 `.agents/hub.json`，仅当明确开启且深度未触顶时，向主会话动态注入内置 Loopback MCP；同时从第一天写入进程级环境变量，彻底杜绝子 Agent 递归。
* **单窗口多标签 Web 前端**：支持多会话并列/树形展示、状态灯与审批强提醒、流式 Markdown、工具卡片、Diff 展示以及原始 ACP/stderr 调试日志抽屉。

### 1.3 严格非目标（Non-Goals —— 禁止在 V0.1 实现）
* **禁止**接入数据库（SQLite/PG）或实现跨重启的持久化历史回放（全部状态仅存内存）。
* **禁止**在 `initialize` 阶段声明客户端 `fs` 或 `terminal` 能力（让各个 Agent 直接使用内置文件与终端工具）。
* **禁止**实现跨 Agent 共享上下文或上下文迁移（Handoff）。
* **禁止**实现内置 OpenAI-Compatible 运行时或接入非 ACP 协议（如 AG-UI、LangGraph）。
* **禁止**监听公网地址、实现远程登录鉴权或容器沙箱（严格绑定 `127.0.0.1`）。
* **禁止**在项目目录中自动写入或扫描 `.agents/mcp_config.json`（保留为 V0.2 方案 B）。
* **禁止**通过扫描磁盘二进制目录或系统进程表（`ps` / `lsof`）发现本机 Agent；Agent 来源仅限 `~/.agent-hub/agents.json` 注册表（ACP SDK 与官方 Registry 均未提供本机发现接口）。

---

## 2. 技术栈与项目目录结构

### 2.1 技术选型
* **后端核心**：Rust（Edition 2021/2024）、`tokio`（异步运行时）、`axum`（HTTP + WebSocket 服务）、官方 Rust ACP SDK（`agent-client-protocol` crate）、`serde` / `serde_json`、`clap`、`uuid`、`tracing`、`reqwest`（仅用于 `mcp-relay` 调用本机 Bridge 内部 HTTP 接口）。
* **前端 UI**：Vite + React + TypeScript + Tailwind CSS（编译产物由 `axum` 静态托管，后期可无缝嵌入 Tauri）。

### 2.2 推荐目录结构

```text
agent-hub/
├── Cargo.toml                  # Workspace 根目录
├── crates/
│   └── agent-hub/
│       ├── Cargo.toml
│       └── src/
│           ├── main.rs         # clap 入口: `serve` | `mcp-relay`
│           ├── config.rs       # 加载 ~/.agent-hub/agents.json 与 <cwd>/.agents/hub.json
│           ├── protocol.rs     # 前后端 WS 消息信封、SessionState、内部 IPC 结构
│           ├── acp/
│           │   ├── mod.rs
│           │   ├── client.rs   # 实现 Rust ACP SDK Client trait (update / permission 回调)
│           │   └── process.rs  # 子进程 spawn、PATH/环境变量组装、stderr 采集、进程树清理
│           ├── manager.rs      # SessionManager：维护会话树、父子关系、审批挂起与级联取消
│           ├── server.rs       # Axum 路由：WebSocket(/ws)、REST API、内部 MCP Bridge API
│           └── mcp_relay.rs    # `agent-hub mcp-relay` stdio JSON-RPC MCP 服务实现
└── web/                        # React + TypeScript 单窗口前端
    ├── package.json
    └── src/
        ├── types/              # 与后端 protocol.rs 对齐的 TS 类型
        ├── store/              # 多 Tab 会话树、审批队列、状态灯管理
        └── components/         # SidebarTree / ChatStream / ToolCard / PermissionBar / LogDrawer
```

---

## 3. 配置文件规范

### 3.1 全局 Agent 注册表：`~/.agent-hub/agents.json`
服务启动时加载；若不存在，自动生成带示例的配置文件。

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
      "env": {}
    },
    {
      "id": "agy",
      "name": "Antigravity CLI",
      "description": "擅长超大上下文代码库分析、文档阅读与方案评审",
      "command": "agy",
      "args": ["acp"],
      "env": {}
    },
    {
      "id": "codex",
      "name": "Codex CLI",
      "description": "擅长精准代码补丁、单测编写与安全审查",
      "command": "/usr/local/bin/codex-acp",
      "args": [],
      "env": {}
    }
  ]
}
```

### 3.2 项目级协作开关（方案 A）：`{cwd}/.agents/hub.json`
仅在用户于前端新建主会话并指定工作目录 `cwd` 时按需读取。**文件不存在或 `enabled` 为 `false` 时，不注入任何 MCP，普通项目零感知。**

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

字段约束：
* `allowedSubAgents`：白名单，为空数组时不允许委派；未配置该字段时默认允许除自身外的全部已注册 Agent。
* `maxDepth`：V0.1 强制上限为 $1$（即使配置文件写更大值，服务端也按 $\min(\text{val}, 1)$ 钳制）。
* `maxFanOut`：同一根会话下同时运行的最大活跃子 Agent 数，默认 $3$。
* `subAgentMode`：V0.1 默认 `"read-only"`，委派时会在子 Agent 首轮 Prompt 前自动附加只读约束指令，并在审批侧标明该会话为只读子代理。

---

## 4. 核心服务端详细设计

### 4.1 Rust ACP SDK 集成规范（`src/acp/`）

1. **能力协商（精简核心）**：
   调用 `initialize` 时，`client_capabilities` 中显式关闭或留空 `fs` 和 `terminal` 字段，确保所有 ACP Agent 使用自身原生工具集。
2. **异步运行时适配**：
   `agent-client-protocol` crate 的连接往往基于 `!Send` Future。推荐采用**每会话独立专用线程 + `tokio::runtime::Builder::new_current_thread()` + `tokio::task::LocalSet`** 的架构，通过 `tokio::sync::mpsc` 通道与主 `axum` 多线程运行时通信。
3. **ACP `Client` Trait 实现**：
   * `session_notification`（接收 `session/update`）：直接将原始事件封装后经 `broadcast` 通道推送到 WebSocket，同时更新内存中该会话的状态灯。
   * `request_permission`（接收 `session/request_permission`）：
     1. 生成唯一 `request_id`（UUID）。
     2. 创建 `tokio::sync::oneshot::channel()` 存入 `SessionManager.pending_permissions`。
     3. 将当前会话状态切换为 `WaitingPermission` 并广播 `permission_requested` 事件。
     4. `await` 等待前端通过 REST/WS 回传用户决策后，向 ACP Agent 返回标准的 `RequestPermissionResponse`。
4. **进程生命周期与防孤儿清理**：
   * `stdout` 严格交由 ACP SDK 读取；`stderr` 单独接管按行读取并作为 `agent_stderr` 事件推给前端日志抽屉。
   * Unix 平台使用 `CommandExt::process_group(0)`；服务端捕获 `Ctrl+C` / `SIGTERM` 时，必须遍历 `SessionManager` 终止全部存活子进程组。

### 4.2 会话树与状态管理（`src/manager.rs`）

每个运行中的 Agent 实例对应一个 `SessionNode`：

```rust
pub enum TabStatus {
    Starting,
    Idle,
    Running,
    WaitingPermission,
    Error,
    Closed,
}

pub struct SessionNode {
    pub tab_id: String,
    pub parent_tab_id: Option<String>,
    pub child_tab_ids: Vec<String>,
    pub agent_id: String,
    pub cwd: PathBuf,
    pub acp_session_id: Option<String>,
    pub depth: u8,
    pub call_stack: Vec<String>,
    pub session_token: String,        // 用于内部 MCP IPC 鉴权与防伪造深度校验
    pub collaboration_enabled: bool,
    pub status: TabStatus,
    pub cmd_tx: mpsc::Sender<AgentCommand>,
}
```

关键联动规则：
* **级联取消（Cascade Cancel）**：当用户取消或关闭父会话（`tab_id`）时，`SessionManager` 必须递归遍历 `child_tab_ids`，依次向所有活跃子会话发送 `session/cancel`（关闭标签时直接销毁子进程并释放挂起的 `oneshot` 审批通道）。
* **审批幂等与清理**：审批响应被消费后立即从 `pending_permissions` 移除；若会话提前关闭，挂起的审批自动以 `Cancelled` 返回。

### 4.3 项目级 Loopback MCP 与防递归门控（`src/mcp_relay.rs`）

采用**单二进制双模式 + 内部 HTTP 回环 IPC**架构，无需打包额外脚本文件：

1. **动态注入判定（方案 A 核心逻辑）**：
   在 `SessionManager::create_session` 准备调用 ACP `session/new` 时：
   * 仅当 **`depth == 0`** 且 **`{cwd}/.agents/hub.json` 存在且 `collaboration.enabled == true`** 时，向 `session/new` 的 `mcp_servers` 参数注入一条 stdio 配置：
     * `name`: `"agent-hub"`
     * `command`: `std::env::current_exe()`（当前 `agent-hub` 二进制绝对路径）
     * `args`: `["mcp-relay"]`
     * `env`: 传入内部 Bridge 地址与会话上下文。
   * 当 **`depth` 大于 0**（子 Agent）或普通项目时，`mcp_servers` **传空列表**，子 Agent 零感知。

2. **统一进程环境变量规范**：
   拉起任何 ACP 子进程时，Bridge 统一注入以下环境变量：
   * `AGENT_HUB_INTERNAL_URL`：如 `http://127.0.0.1:4321/internal/mcp`
   * `AGENT_HUB_SESSION_TOKEN`：该会话专属的随机高熵 Token（由 Bridge 内存校验归属）
   * `AGENT_HUB_DEPTH`：当前深度字符串（`"0"` / `"1"`）
   * `AGENT_HUB_MAX_DEPTH`：允许最大深度（`"1"`）
   * `AGENT_HUB_CALL_STACK`：逗号分隔的已调用 `agent_id` 链路（如 `"claude"`）

3. **双层防递归与限流门控**：
   * **第一层（`mcp-relay` 进程侧）**：响应 `tools/list` 时检查 `AGENT_HUB_DEPTH` 是否达到或超过 `AGENT_HUB_MAX_DEPTH`。若达到上限，直接返回 `{"tools": []}`，零上下文污染。
   * **第二层（Bridge `/internal/mcp` 服务端侧）**：完全不信任客户端声称的深度，仅根据 HTTP Header 中的 `X-Hub-Token` 在内存中查出权威 `SessionNode`：
     * 校验 `node.depth` 必须小于 `max_depth`；
     * 校验目标 `agent_id` 在 `allowedSubAgents` 白名单内且不在 `node.call_stack` 中（防环路）；
     * 校验活跃子会话数未超过 `maxFanOut`。

4. **内置 MCP 暴露的 2 个极简核心工具**：

| 工具名 | 输入参数（JSON Schema） | 执行逻辑与返回格式 |
|---|---|---|
| `list_agents` | `{}` | 查询 Bridge 返回当前项目白名单内可用的子 Agent 列表 |
| `delegate_task` | `agent_id: string`（必填）<br>`prompt: string`（必填）<br>`sub_session_id?: string`（可选，用于追问） | 同步调用 Bridge 内部接口拉起（或复用）子 Agent 并等待本轮 `session/prompt` 结束。期间每收到子 Agent 的 `session/update`，Bridge 向 `mcp-relay` 发送心跳包转为 MCP `notifications/progress` 刷新防超时计时器。结束后仅返回 `{ "sub_session_id": "...", "final_response": "...", "status": "completed" }` |

### 4.4 前后端通信协议（`src/server.rs` & `src/protocol.rs`）

服务严格监听 `127.0.0.1:<port>`。

#### REST 控制面端点
* `GET /api/agents`：返回 `agents.json` 注册列表。
* `GET /api/sessions`：返回当前所有存活的 `SessionNode` 快照。
* `POST /api/sessions`：创建主会话，Body `{ "agent_id": "claude", "cwd": "/abs/path" }`。
* `POST /api/sessions/:tab_id/prompt`：发送提示词，Body `{ "text": "..." }`。
* `POST /api/sessions/:tab_id/cancel`：触发 `session/cancel`（自动级联取消子会话）。
* `DELETE /api/sessions/:tab_id`：关闭会话并杀死对应进程树。
* `POST /api/permissions/:request_id`：提交人工审批决定。

#### WebSocket 数据面端点（`GET /ws`）
服务端向所有在线前端广播统一 JSON 事件信封：

```json
{
  "type": "session_update | session_created | session_status | permission_requested | permission_resolved | agent_stderr | session_closed",
  "tab_id": "uuid",
  "parent_tab_id": "uuid | null",
  "timestamp": 1763890000000,
  "payload": {}
}
```

---

## 5. 前端 V0.1 极简 UI 规格（`web/`）

1. **左侧会话树栏（Sidebar）**：
   * 提供「+ 新建会话」弹窗（下拉选 Agent + 输入本机绝对路径 `cwd`，自动检测 `.agents/hub.json`）。
   * 树状呈现主会话与嵌套子会话。
   * **状态灯规则**：🟢 `Idle` / 🔵 `Running`（脉冲动效） / 🟠 `WaitingPermission`（亮起橙色徽标 + 桌面通知，父节点显示角标） / 🔴 `Error`。
2. **中央主交互区（Main Stage）**：
   * 顶部状态条：显示 Agent 名称、`cwd`、协作状态、停止与关闭按钮。
   * 消息流渲染器：渲染 `agent_message_chunk`（Markdown）、`agent_thought_chunk`（思考块）、`tool_call`（含文件 Diff 的折叠卡片）、`plan`（进度条）。
   * 底部悬浮审批条：动态渲染 ACP 返回的 `options` 选项按钮。
   * 底部输入框：发送提示词。
3. **底部可折叠调试抽屉（ACP Logs Drawer）**：
   * 实时展示选中 Tab 的原始 ACP JSON 事件流与 `stderr` 诊断日志。

---

## 6. 给执行 Agent 的分阶段实施计划与验收标准

### Phase 1：Workspace 骨架与配置加载
* **任务**：初始化 Cargo workspace、`clap` 双子命令（`serve` / `mcp-relay`）、`config.rs` 及单元测试。
* **验收**：`cargo test` 通过；缺失 `.agents/hub.json` 时返回默认禁用状态；`maxDepth` 大于 1 时正确钳制为 1。

### Phase 2：Rust ACP Client 封装与单进程闭环
* **任务**：实现 `src/acp/process.rs` 与 `src/acp/client.rs`，验证单 Agent 的 `initialize` 到 `permission` 和 `cancel` 完整闭环。
* **验收**：集成测试成功完成含权限确认的模拟对话，测试结束无残留子进程。

### Phase 3：SessionManager 与 Axum HTTP/WS 网关
* **任务**：完成 `manager.rs` 与 `server.rs`，暴露 REST 与 `/ws` 端点，实现多 Tab 托管、状态灯与进程组清理。
* **验收**：并发拉起多个会话，验证事件隔离推送，按 `Ctrl+C` 退出后无孤儿进程。

### Phase 4：方案 A 项目级 Loopback MCP 与防递归门控
* **任务**：实现 `src/mcp_relay.rs` 及 Bridge 内部 `/internal/mcp/*` 接口，接入动态注入与双层防递归校验。
* **验收**：普通项目不注入 MCP；协作项目能委派子 Agent 并生成嵌套标签；直接带子会话 Token 请求委派触发防递归拒绝。

### Phase 5：单窗口多标签 Web 前端与端到端联调
* **任务**：在 `web/` 实现三区界面，接入 REST + `/ws` 与桌面通知，配置 `axum` 静态托管。
* **验收**：浏览器打开控制台，可在同一窗口并行运行多个 Agent，正常看到流式输出、审批提醒与嵌套子 Agent 协作。

---

## 7. 给执行 Agent 的工程红线与避坑提示

1. **严禁手猜 ACP Crate API**：必须参考官方 `agent-client-protocol` crate 的实际签名与导出的异步 trait。
2. **严守 `mcp-relay` 的 stdout 纯净性**：所有 `tracing` 日志必须严格定向到 `stderr`，禁止任何 `println!` 污染 `stdout`。
3. **环境变量 `PATH` 继承**：`spawn` 报错 `NotFound` 时必须向前端返回明确可读提示。
4. **超时控制**：`mcp-relay` 调用 Bridge 内部 `delegate_task` 时不设短超时，依靠心跳保活与父级 `session/cancel` 联动。
