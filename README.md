# Hmux (`hmux`)

<p align="center">
  <strong>Local ACP Agent Multiplexer, Terminal TUI & Single-Window Web Workbench</strong>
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

**Hmux** (`hmux`) is a lightweight, local-first multi-agent multiplexer featuring a **`tmux`-compatible Terminal User Interface (TUI)** and a **single-window Web Console**, built on the official Rust **Agent Client Protocol (ACP)** SDK (`agent-client-protocol`).

It brings all your locally installed ACP-compatible coding agents—such as **Claude Code**, **Antigravity CLI (`agy`)**, **Codex CLI**, and **OpenCode**—into a persistent background daemon (`hmux-server`) where multiple TUI clients and browser tabs share live sessions simultaneously, with controlled **Sub-Agent Collaboration** through on-demand **Loopback MCP Injection**.

---

## Highlights (v0.1)

- **Single-Binary `tmux`-Style Client / Server Architecture (`hmux`)**
  - `hmux` (or `hmux tui`): Launches the interactive Ratatui TUI and automatically spawns a detached background `hmux-server` daemon if none is running. Exiting/detaching the TUI (`q` in Normal mode or `Ctrl+Q`) leaves the daemon and all active ACP sessions running in the background.
  - `hmux start-server` / `hmux ls` / `hmux kill-server`: Inspect server & session tree status or cleanly stop the background daemon and reap all ACP child process groups.
  - `hmux serve`: Runs `hmux-server` in the foreground, managing ACP child process pools, serving the REST/WebSocket control plane, and hosting the static Web UI.
  - `hmux mcp-relay`: Built-in zero-dependency stdio JSON-RPC MCP relay subcommand, dynamically injected into collaboration-enabled root sessions without external wrapper scripts.
- **`tmux`-Hardened Full-Parity Terminal UI**
  - **100% Web Feature Parity in Terminal**: Hierarchical session tree, split-screen comparison (auto-stacking vertically on narrow `tmux` panes), streaming Markdown & GFM tables, collapsible thinking blocks with live duration, tool cards with Unified/Split file diffs, inline Permission & Elicitation forms (Form schema validation + URL opener), Global Approval Center, Historical Session browser, Visual Directory Picker, Agent Registry manager, and ACP/Stderr Log Drawer.
  - **`tmux`-Friendly Keybindings & Dual-Mode Navigation**: Never uses `Ctrl+B` globally. Supports **Input Mode** (full Emacs Readline + Bracketed Paste + `/` slash autocomplete) and **Normal Mode** (`Esc` -> `Tab`/`h/j/k/l`/single-key workbench controls), plus `Ctrl+P` Command Palette and `Alt+<Key>` shortcuts.
  - **Bounded Single-Pane Mouse Selection & OSC 52 Clipboard**: Mouse dragging inside a chat pane or log drawer clamps strictly to that single pane's inner bounds without bleeding across borders, copying via OSC 52 (with automatic `tmux` DCS passthrough `\x1bPtmux;...`) and native clipboard; press `m` in Normal mode to toggle mouse capture for native `tmux` selection anytime.
- **Native ACP v1 Full-Lifecycle Engine**
  - Complete support for `initialize`, `session/new`, `session/list`, `session/load`, `session/resume`, `session/delete`, `session/prompt`, `session/update`, and `session/cancel`.
  - **ACP Historical Sessions**: Query historical sessions per agent via `session/list` (with cursor pagination and directory filtering), replay full conversation history into the timeline via `session/load` (or attach without replay via `session/resume`), delete stale history entries via `session/delete`, and sync live session titles via `session_info_update`.
  - **Dynamic Session Configuration**: Live switching of agent models and reasoning effort / thought levels via `session/set_config_option`.
  - **Interactive Permissions & Elicitations**: Native support for `session/request_permission` and `elicitation/create` (both structured **Form** schema validation and **URL** browser workflows with `elicitation/complete`), accessible inline per pane or via the cross-session **Global Approval & Elicitation Center**.
  - **Slash Commands & Telemetry**: Automatic discovery of ACP `available_commands` with `/` autocomplete, real-time token usage breakdown (input, output, thought, cached read/write), context window usage meters, and session cost badges.
- **Controlled Project-Level Sub-Agent Collaboration (Scheme A)**
  - **Zero Pollution by Default**: Projects without `.agents/hub.json` (or with `collaboration.enabled: false`) receive no MCP injection—agents run with zero extra tool overhead.
  - **Loopback MCP Delegation**: Root sessions in collaboration-enabled projects receive two built-in MCP tools (`list_agents` and `delegate_task`) with NDJSON streaming heartbeats (`notifications/progress`) and multi-turn follow-up support via `sub_session_id`.
  - **Dual-Layer Anti-Recursion & Guardrails**:
    - *Layer 1 (`mcp-relay`)*: When `AGENT_HUB_DEPTH >= AGENT_HUB_MAX_DEPTH`, `tools/list` returns `{"tools": []}` so sub-agents experience zero context pollution.
    - *Layer 2 (Bridge `/internal/mcp`)*: Authenticates every request via a per-session high-entropy `X-Hub-Token`, enforcing a hard v0.1 depth ceiling (`maxDepth <= 1`), `allowedSubAgents` whitelists, call-stack cycle prevention, `maxFanOut` concurrency limits, and `read-only` sub-agent constraints.
  - **Cascade Cancel & Process-Tree Reaping**: Cancelling or closing a parent session automatically cascades `session/cancel` or process-group termination (`SIGTERM` -> grace period -> `SIGKILL`) to all child sessions.
- **Single-Window Multi-Pane Web Workbench**
  - **Hierarchical Session Tree**: Displays parent and nested sub-agent sessions with live status lamps (`Starting`, `Idle`, `Running`, `WaitingPermission`, `WaitingElicitation`, `Error`, `Closed`) and browser notifications.
  - **Drag-Resizable Split View**: Compare or interact with two sessions (e.g., main architect agent on the left, delegated sub-agent on the right) side by side.
  - **Rich Streaming Timeline**: Renders streaming Markdown, collapsible thinking blocks (`agent_thought_chunk`), tool call cards with unified file diffs, and execution plans.
  - **Visual Directory Picker & Agent Registry Manager**: Browse local directories (with Git and `.agents/hub.json` indicators), create folders, and add/edit registered agents directly from the UI.
  - **Command Palette & Emacs Readline Editing**: Fast keyboard-driven workflow via `Cmd+K` / `Ctrl+Shift+K`, global `Alt` shortcuts, and full Emacs Readline keybindings in all text inputs.
  - **Adaptive Theme & Protocol Inspector**: Seamless Light / Dark / System theme switching and a collapsible bottom drawer streaming raw ACP JSON events and `stderr` diagnostics.

---

## System Architecture

```text
+-----------------------------------------------------------------------------------+
|                        Single-Window Web Console (React + TS)                     |
|  [Sidebar Session Tree] | [Primary & Split Session Panes] | [Global Approval Hub] |
|                         | [ACP Raw JSON & Stderr Drawer]  | [Command Palette]     |
+-----------------------------------------+-----------------------------------------+
                                          |
                     REST API (/api/*) & WebSocket (/ws)
                          (Strict Loopback 127.0.0.1)
                                          |
+-----------------------------------------v-----------------------------------------+
|                       Hmux Daemon (`hmux serve`)                                |
|                                                                                   |
|  +-----------------------------------------------------------------------------+  |
|  | SessionManager: Session Tree, Token Auth, Pending Approvals & Elicitations  |  |
|  +--------------+-----------------------------------------------+--------------+  |
|                 |                                               |                 |
|      ACP stdio (stdin/stdout)                        ACP stdio (stdin/stdout)     |
|        + stderr line stream                            + stderr line stream       |
+-----------------|-----------------------------------------------|-----------------+
                  |                                               |
                  v                                               v
+-----------------------------------+           +-----------------------------------+
|   Root ACP Agent Process (D0)     |           |    Sub-Agent ACP Process (D1)     |
|   (e.g. Claude Code / Codex)      |           |    (e.g. Antigravity CLI `agy`)   |
|                 |                 |           |                                   |
|     spawns via `session/new`      |           |  `mcp_servers: []` (Zero MCP,     |
|                 v                 |           |   depth-gated & read-only prompt) |
|  +-----------------------------+  |           +-----------------------------------+
|  | `hmux mcp-relay`            |  |                             ^
|  | (stdio MCP Server)          |  |                             |
|  +--------------+--------------+  |                             |
+-----------------|-----------------+                             |
                  |                                               |
                  +---- HTTP NDJSON Stream (/internal/mcp/*) -----+
                        Header: X-Hub-Token (Depth & Fan-out Gate)
```

### Repository Layout

```text
hmux/
├── Cargo.toml                      # Rust workspace manifest (Edition 2024, Apache-2.0)
├── crates/
│   └── hmux/
│       ├── Cargo.toml
│       ├── src/
│       │   ├── main.rs             # CLI (`tui` | `start-server` | `kill-server` | `ls` | `serve` | `mcp-relay`)
│       │   ├── lib.rs              # Library exports
│       │   ├── config.rs           # `~/.hmux/agents.json`, runtime paths & `.agents/hub.json` loader
│       │   ├── daemon.rs           # Detached `hmux-server` lifecycle (`ensure`, `kill-server`, `ls`)
│       │   ├── discovery.rs        # PATH executable resolution & system proxy inheritance
│       │   ├── protocol.rs         # REST/WS payloads, SessionSnapshot & IPC types
│       │   ├── acp/
│       │   │   ├── mod.rs
│       │   │   ├── client.rs       # Native `agent-client-protocol` v1 client loop
│       │   │   └── process.rs      # Subprocess spawn, process-group isolation & cleanup
│       │   ├── manager.rs          # SessionManager, cascade cancel, delegation & history
│       │   ├── server.rs           # Axum REST, WebSocket & internal MCP bridge routes
│       │   ├── mcp_relay.rs        # Stdio JSON-RPC MCP server for sub-agent delegation
│       │   └── tui/                # Ratatui TUI (`tmux`-safe rendering, OSC 52, Emacs Readline, modals)
│       └── tests/
│           └── integration_e2e.rs  # End-to-end ACP, permission, MCP delegation & daemon tests
└── web/                            # React 19 + TypeScript + Tailwind CSS v4 frontend
    ├── package.json
    └── src/
        ├── App.tsx                 # Main workbench layout, split resize & keybindings
        ├── store/hubStore.tsx      # Session tree state, WebSocket sync & approval queues
        ├── types/protocol.ts       # TypeScript definitions aligned with Rust protocol.rs
        ├── utils/emacsReadline.ts  # Emacs Readline keybindings for inputs & textareas
        └── components/             # SidebarTree, SessionPane, ChatStream, ToolCard,
                                    # PermissionBar, ElicitationBar, SessionConfigBar,
                                    # GlobalApprovalCenter, CommandPalette, LogDrawer, etc.
```

---

## Quick Start

### Prerequisites

1. **Rust Toolchain**: Rust `1.85+` (supporting Edition 2024) and `cargo`.
2. **Node.js**: Node.js `20+` and `npm` (for building the Web UI).
3. **ACP Agents**: At least one ACP-compatible agent CLI installed on your machine (for example, `claude-agent-acp`, `agy`, `codex-acp`, etc.).

### 1. Build the Web Console

```bash
cd web
npm install
npm run build
cd ..
```

This outputs the production frontend bundle to `web/dist`, which `hmux serve` automatically detects and serves.

### 2. Launch the TUI (or Start/Stop Background Daemon)

```bash
# Launch interactive TUI (automatically starts background hmux-server if needed)
cargo run --release -p hmux

# Or install/run the `hmux` binary directly:
hmux                     # Open TUI workbench (default cwd = $PWD)
hmux -a claude           # Launch TUI and immediately start a `claude` session in $PWD
hmux ls                  # Show running hmux-server status and active session tree
hmux kill-server         # Stop background hmux-server and clean up all ACP sessions
hmux serve               # Run hmux-server in foreground on http://127.0.0.1:4321
```

By default, Hmux:
- Creates `~/.hmux/agents.json` with sample agent definitions if it does not exist yet (and stores daemon runtime metadata in `~/.hmux/server.json` & logs in `~/.hmux/hmux-server.log`).
- Binds strictly to `http://127.0.0.1:4321`.
- Serves the web console at **[http://127.0.0.1:4321](http://127.0.0.1:4321)** in sync with all attached TUI clients.

### CLI Options

```text
Usage: hmux [OPTIONS] [COMMAND]

Commands:
  tui           Launch the interactive TUI (starts background hmux-server if needed)
  start-server  Start the background hmux-server daemon if not already running
  kill-server   Stop the running hmux-server daemon and clean up all active ACP sessions
  ls            Show hmux-server status and active ACP session tree [aliases: status]
  serve         Run hmux-server in the foreground (hosting REST, WebSocket, and static Web UI)
```

Global options (`hmux`, `hmux tui`, `hmux serve`, `hmux ls`, `hmux kill-server`):

| Option | Description | Default |
| --- | --- | --- |
| `-a, --agent <ID>` | Immediately create a root session for `<ID>` on TUI launch | None |
| `-C, --cwd <DIR>` | Initial working directory for TUI / `-a` quick launch | `$PWD` |
| `--bind <ADDR>` | Override listen address (must be a loopback IP such as `127.0.0.1:4321` or `[::1]:4321`) | Value in `agents.json` (`127.0.0.1:4321`) |
| `--config <PATH>` | Path to global agent registry JSON file | `~/.hmux/agents.json` |
| `--web-dir <DIR>` | Directory containing built frontend assets (`index.html`) | Auto-detected (`$HMUX_WEB_DIR` or `./web/dist`) |

### Frontend Development Mode (Hot Reload)

If you are iterating on the React UI in `web/`:

```bash
# Terminal 1: Start the Rust backend on 127.0.0.1:4321
cargo run -p hmux -- serve

# Terminal 2: Start the Vite dev server with hot module replacement
cd web
npm run dev
```

---

## Configuration

### 1. Global Agent Registry (`~/.hmux/agents.json`)

Loaded on startup (and editable live from the Web Console via the **Agents** configuration modal or `Alt+G`).

```json
{
  "bind": "127.0.0.1:4321",
  "agents": [
    {
      "id": "claude",
      "name": "Claude Code",
      "description": "Complex code refactoring, multi-file edits, and architecture implementation",
      "command": "/usr/local/bin/claude-agent-acp",
      "args": [],
      "env": {},
      "context_window": 200000
    },
    {
      "id": "agy",
      "name": "Antigravity CLI",
      "description": "Large-context codebase analysis, documentation review, and design critique",
      "command": "agy",
      "args": ["acp"],
      "env": {},
      "context_window": 1000000
    },
    {
      "id": "codex",
      "name": "Codex CLI",
      "description": "Targeted code patches, unit test generation, and security review",
      "command": "/usr/local/bin/codex-acp",
      "args": [],
      "env": {},
      "context_window": 200000
    }
  ]
}
```

- **`id`**: Unique alphanumeric identifier (`a-z`, `A-Z`, `0-9`, `-`, `_`).
- **`command`**: Executable path or binary name resolved against `PATH`. Hmux automatically checks whether each binary is installed and reports its resolved path in the UI.
- **`args` / `env`**: Command-line arguments and extra environment variables passed to the ACP subprocess. System proxy settings (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, or macOS `scutil --proxy`) are inherited automatically.
- **`context_window`** *(optional)*: Fallback context window size (in tokens) used to render the context utilization gauge before the agent reports its own limit.

### 2. Project-Level Collaboration Config (`<project_cwd>/.agents/hub.json`)

Read on demand when creating a root session in `<project_cwd>`. **If this file is absent or `collaboration.enabled` is `false`, Hmux does not inject any MCP server into the session.**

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

| Field | Type | Default | Description |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `false` | Enables dynamic Loopback MCP injection (`hmux mcp-relay`) for root sessions (`depth == 0`) in this project. |
| `allowedSubAgents` | `string[] \| null` | `null` (all except self) | Whitelist of agent IDs that can be delegated to. An empty array `[]` blocks all delegation. Omitting the field allows any registered agent not currently in the call stack. |
| `maxDepth` | `u8` | `1` | Maximum delegation depth. Clamped to `min(val, 1)` in v0.1 so sub-agents can never spawn further sub-agents. |
| `maxFanOut` | `usize` | `3` | Maximum number of concurrent active child sessions under a single root session. |
| `subAgentMode` | `string` | `"read-only"` | When set to `"read-only"`, Hmux prepends strict read-only guardrails to the sub-agent's initial prompt and marks any permission/elicitation requests from that sub-agent with a read-only warning badge. |

---

## Built-in Loopback MCP Tools

When collaboration is enabled for a root session, Hmux injects the `hmux` stdio MCP server exposing two tools to the primary agent:

1. **`list_agents`**
   - **Arguments**: `{}`
   - **Returns**: JSON array of `{ id, name, description }` for all sub-agents permitted by `.agents/hub.json` (excluding the calling agent itself and any agent already in the call stack).
2. **`delegate_task`**
   - **Arguments**:
     - `agent_id` *(string, required)*: Target sub-agent ID.
     - `prompt` *(string, required)*: Task instructions for the sub-agent.
     - `sub_session_id` *(string, optional)*: Existing child session ID (`tab_id`) from a prior delegation to send a multi-turn follow-up prompt.
   - **Behavior**: Spawns (or reuses) the sub-agent tab in the Web Console, streams real-time ACP updates to the UI while forwarding heartbeats back to the parent via MCP `notifications/progress`, and returns `{ "sub_session_id": "...", "final_response": "...", "status": "completed" }` once the sub-agent completes its turn.

---

## Keyboard Shortcuts

### TUI Workbench Shortcuts (`tmux`-Safe, Zero `Ctrl+B` Conflict)

- **Global**: `Ctrl+P` Command Palette · `Ctrl+Q` Detach TUI (keeps `hmux-server` alive) · `Alt+N/H/G/S/A/L/B/T` Quick toggles
- **Input Mode**: Full Emacs Readline + Bracketed Paste · `Enter` Send · `Shift+Enter` / `Ctrl+J` Newline · `Esc` Enter Normal Mode
- **Normal Mode**: `i` / `Enter` Focus Input · `Tab` / `Shift+Tab` Cycle Focus · `j`/`k` Scroll/Select · `o` Collapse/Expand Card · `n` New Session · `H` History · `s` Split · `S` Swap Panes · `a` Approval Center · `g` Agents Config · `l` Log Drawer · `b` Sidebar · `t` Theme · `m` Toggle Mouse Capture · `y` Copy · `K` / `Ctrl+C` Cancel Turn · `x` Close Session · `q` Detach TUI

### Web Global Workbench Shortcuts

> Outside text inputs, use `Alt+<Key>` (or `Alt+Shift+<Key>` anywhere, including while focused inside an input).

| Shortcut | Action |
| --- | --- |
| `Cmd+K` / `Ctrl+Shift+K` (or `Ctrl+K` outside inputs) | Open / close the **Command Palette** |
| `Alt+N` (or `Alt+Shift+N`) | Open **New ACP Session** modal |
| `Alt+H` (or `Alt+Shift+H`) | Open **ACP Historical Sessions** browser |
| `Alt+G` (or `Alt+Shift+G`) | Open **Agents Registry Configuration** modal |
| `Alt+S` (or `Alt+Shift+S`) | Toggle **Side-by-Side Split View** |
| `Alt+A` (or `Alt+Shift+A`) | Open **Global Approval & Elicitation Center** |
| `Alt+L` (or `Alt+Shift+L`) | Toggle bottom **ACP & Stderr Log Drawer** |
| `Alt+B` (or `Alt+Shift+B`) | Collapse / expand left **Session Tree Sidebar** |
| `Alt+T` (or `Alt+Shift+T`) | Cycle **Light / Dark / System Theme** |

### Composer & Input Shortcuts (Emacs Readline)

All `<input>` and `<textarea>` elements in Hmux natively support Emacs Readline bindings:

| Shortcut | Action |
| --- | --- |
| `Ctrl+A` / `Ctrl+E` | Move cursor to beginning / end of line |
| `Ctrl+F` / `Ctrl+B` | Move cursor forward / backward one character |
| `Alt+F` / `Alt+B` | Move cursor forward / backward one word |
| `Ctrl+P` / `Ctrl+N` | Move cursor up / down one line (or navigate menus) |
| `Ctrl+D` / `Ctrl+H` | Delete character forward / backward |
| `Alt+D` / `Alt+Backspace` (`Ctrl+W`) | Kill word forward / backward (saved to kill ring) |
| `Ctrl+K` / `Ctrl+U` | Kill to end / beginning of line (saved to kill ring) |
| `Ctrl+Y` | Yank (paste) last killed text from kill ring |
| `Ctrl+T` | Transpose characters |

---

## REST & WebSocket API Reference

### REST Endpoints

| Method & Path | Description |
| --- | --- |
| `GET /api/agents` | List all registered agents in `agents.json` with `installed` status and `resolved_path`. |
| `POST /api/agents` | Register a new agent definition and persist to `agents.json`. |
| `PUT /api/agents/{agent_id}` | Update an existing agent definition in `agents.json`. |
| `DELETE /api/agents/{agent_id}` | Remove an agent definition from `agents.json`. |
| `GET /api/agents/{agent_id}/history?cwd=...&cursor=...` | List historical ACP sessions (`session/list`) and session capabilities for an agent. |
| `DELETE /api/agents/{agent_id}/history/{session_id}` | Delete a historical session via ACP `session/delete`. |
| `GET /api/fs/browse?path=...&show_hidden=false` | Browse local directories with breadcrumbs, root shortcuts, Git repo detection, and `.agents/hub.json` detection. |
| `POST /api/fs/mkdir` | Create a new directory (`{ "parent_path": "/abs/path", "name": "folder" }`). |
| `GET /api/projects/check?cwd=/abs/path` | Validate a project directory and inspect its parsed `.agents/hub.json` collaboration settings. |
| `GET /api/sessions` | Return snapshots (`SessionSnapshot`) of all active sessions. |
| `POST /api/sessions` | Spawn a new root ACP session (`{ "agent_id": "claude", "cwd": "/abs/path" }`). |
| `POST /api/sessions/load` | Restore a historical ACP session via `session/load` or `session/resume` (`{ "agent_id", "session_id", "cwd", "mode" }`). |
| `GET /api/sessions/{tab_id}/events` | Fetch buffered historical WebSocket events (up to 2,000 events) for a session tab. |
| `POST /api/sessions/{tab_id}/prompt` | Send a user prompt (`{ "text": "..." }`) to an idle session. |
| `POST /api/sessions/{tab_id}/config` | Update an ACP session configuration option (`{ "config_id": "model", "value": "..." }`). |
| `POST /api/sessions/{tab_id}/cancel` | Send `session/cancel` to a session and cascade cancellation to all active child sessions. |
| `DELETE /api/sessions/{tab_id}` | Close a session and terminate its entire process tree (cascading to children). |
| `POST /api/permissions/{request_id}` | Resolve a pending ACP tool permission request (`{ "outcome": "selected", "option_id": "..." }` or `{ "outcome": "cancelled" }`). |
| `POST /api/elicitations/{request_id}` | Resolve a pending ACP elicitation request (`{ "action": "accept", "content": { ... } }`, `{ "action": "decline" }`, or `{ "action": "cancel" }`). |

### WebSocket Data Plane (`GET /ws`)

Broadcasts real-time JSON envelopes to all connected browser clients:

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

## Security & V0.1 Design Boundaries

- **Strict Loopback Binding**: `hmux serve` refuses to start if `--bind` or `agents.json` specifies a non-loopback IP address (such as `0.0.0.0`).
- **Native Agent Tooling Isolation**: During ACP `initialize`, Hmux intentionally omits client `fs` and `terminal` capabilities (declaring only `elicitation` form & URL capabilities) so each agent uses its own native file and terminal tools.
- **In-Memory Session State**: All session trees and event buffers (up to 10,000 events per tab) live purely in memory for fast, zero-database operation.
- **No Unsolicited Host Scanning**: Hmux never scans arbitrary disk directories or process tables (`ps` / `lsof`) to discover agents. Only agents explicitly listed in `~/.hmux/agents.json` are resolved against `PATH`.
- **Pure JSON-RPC Stdout in `mcp-relay`**: All `tracing` logs are strictly directed to `stderr`, guaranteeing zero `stdout` corruption when `hmux mcp-relay` communicates over stdio.

---

## Testing & Verification

Run the full Rust unit and end-to-end integration test suite:

```bash
cargo test --workspace
```

Run frontend TypeScript type-checking and production bundle verification:

```bash
cd web
npm run typecheck
npm run build
```

---

## License

Licensed under the [Apache License, Version 2.0](./LICENSE).
