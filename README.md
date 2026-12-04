# Hmux (`hmux`)

<p align="center">
  <strong>Local ACP Agent Multiplexer, Terminal TUI & Single-Window Web Workbench</strong>
</p>

<p align="center">
  <a href="./README.md">English</a> · <a href="./README_zh.md">简体中文</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-0.2.2-indigo" alt="Version 0.2.2" />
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
  - **Zero Pollution by Default**: Projects without `.agents/hub.json` (or with `collaboration.enabled: false`) receive no MCP injection—agents run with zero extra tool overhead. Users can also enable temporary per-session collaboration (`collaboration_override` in UI/API or `--collab` in CLI) without creating or dirtying `.agents/hub.json` in Git, or explicitly persist settings via `PUT /api/projects/collaboration`.
  - **Compliance Guard for Antigravity (`agy`)**: `agy` / Antigravity is configured with `allow_as_sub_agent: false` by default (preventing violation of user agreements). It can still be launched directly as a human root session (`depth == 0`), while `list_agents` and delegation at `depth > 0` block it unless explicitly enabled in `agents.json` or the Agents Config Modal.
  - **Sync & Async Loopback MCP Delegation**: Collaboration-enabled sessions receive 8 MCP tools (`list_agents`, `delegate_task` with cancellation propagation, plus async/management primitives `start_sub_agent`, `wait_sub_agents`, `get_sub_agent`, `list_sub_sessions`, `cancel_sub_agent`, and `close_sub_agent`) with NDJSON progress heartbeats and multi-turn reuse via `sub_session_id`.
  - **Native ACP Session Mode Priority + Permission Fallback**: Sub-agent launches can map logical modes (`read-only` / `read-write`) to native ACP `session/set_mode` presets (`sub_agent_modes` in `agents.json` or `agentSessionModes` in `.agents/hub.json`), falling back gracefully to standard ACP permission approval when unsupported. Users can also inspect/switch ACP modes live via `/mode` or UI controls.
  - **Anti-Recursion, Call-Stack Guardrails & Idle Pool Reaping**:
    - *Layer 1 (`mcp-relay`)*: When `AGENT_HUB_DEPTH >= AGENT_HUB_MAX_DEPTH`, `tools/list` returns `{"tools": []}` so leaf sub-agents experience zero tool overhead.
    - *Layer 2 (Bridge `/internal/mcp`)*: Authenticates every request via a per-session high-entropy `X-Hub-Token`, enforcing configurable `maxDepth` (`1` default, ceiling `3`), `allowedSubAgents` whitelists, `call_stack` cycle prevention, `read-only` mode ceiling inheritance across hops, active-only `maxFanOut` concurrency limits, and `maxIdleSubSessions` LRU process eviction (retaining `SubAgentSummary` cards).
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
                          (Loopback by default · Optional LAN)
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
|   Root ACP Agent Process (D0)     |           |    Sub-Agent ACP Process (D1..D3) |
|   (e.g. Claude Code / `agy`)      |           |    (e.g. Codex CLI / Claude Code) |
|                 |                 |           |    (`agy` blocked at depth > 0)   |
|     spawns via `session/new`      |           |  Native `session/set_mode` or     |
|                 v                 |           |  approval fallback; zero MCP if   |
|  +-----------------------------+  |           |  `depth >= maxDepth`              |
|  | `hmux mcp-relay`            |  |           +-----------------------------------+
|  | (stdio MCP Server)          |  |                             ^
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
hmux serve --lan         # Listen on 0.0.0.0:4321 for LAN access (prints LAN URLs)
hmux start-server --lan --token my-secret  # LAN background daemon with optional token auth
hmux --server http://192.168.1.42:4321 --token my-secret  # Connect TUI to a LAN hmux-server
```

By default, Hmux:
- Creates `~/.hmux/agents.json` with sample agent definitions if it does not exist yet (and stores daemon runtime metadata in `~/.hmux/server.json` & logs in `~/.hmux/hmux-server.log`).
- Binds to `http://127.0.0.1:4321` by default (loopback-only). Pass `--lan` or `--bind 0.0.0.0:4321` (or set `"bind": "0.0.0.0:4321"` in `agents.json`) to enable LAN access.
- Serves the web console at **[http://127.0.0.1:4321](http://127.0.0.1:4321)** (and detected LAN URLs when `--lan` / non-loopback bind is enabled) in sync with all attached TUI clients.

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
| `--collab` | Enable Sub-Agent Loopback MCP collaboration temporarily for this TUI launch without writing `.agents/hub.json` | Disabled |
| `--sub-agent-mode <MODE>` | Logical Sub-Agent mode ceiling (`read-only` \| `read-write`) when using `--collab` | `read-only` |
| `--bind <ADDR>` | Override listen address (e.g. `127.0.0.1:4321`, `0.0.0.0:4321`, `192.168.1.10:4321`, or `[::]:4321`) | Value in `agents.json` (`127.0.0.1:4321`) |
| `--lan` | Shortcut to listen on all interfaces (`0.0.0.0`, preserving configured port) for LAN access | Disabled |
| `--server <URL>` | Connect TUI / `ls` / `quota` to a remote `hmux-server` (e.g. `http://192.168.1.42:4321`; env: `HMUX_SERVER`) | Local daemon |
| `--token <TOKEN>` | Optional access token: protects REST/WS on server, or authenticates remote CLI/TUI (env: `HMUX_AUTH_TOKEN`) | Value in `agents.json` (`auth_token`, disabled by default) |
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
  "auth_token": null,
  "agents": [
    {
      "id": "claude",
      "name": "Claude Code",
      "description": "Complex code refactoring, multi-file edits, and architecture implementation",
      "command": "/usr/local/bin/claude-agent-acp",
      "args": [],
      "env": {},
      "context_window": 200000,
      "allow_as_sub_agent": true,
      "sub_agent_modes": {
        "readOnly": "plan",
        "readWrite": "acceptEdits"
      },
      "sub_agent_models": {
        "defaultModel": "claude-sonnet-4",
        "allowedModels": ["claude-sonnet-4", "claude-haiku-4"]
      }
    },
    {
      "id": "agy",
      "name": "Antigravity CLI",
      "description": "Large-context codebase analysis, documentation review, and design critique",
      "command": "agy",
      "args": ["acp"],
      "env": {},
      "context_window": 1000000,
      "allow_as_sub_agent": false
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
- **`allow_as_sub_agent`** *(boolean)*: Whether this agent can appear in `list_agents` and accept `delegate_task` / `start_sub_agent` calls (`depth > 0`). Defaults to **`false` for Antigravity (`agy`)** to avoid violating user agreements, and **`true` for all other agents**. Root sessions (`depth == 0`) initiated directly by a user are always allowed regardless of this setting.
- **`sub_agent_modes`** *(optional)*: Maps logical Sub-Agent modes (`readOnly`, `readWrite`) to native ACP Session Mode IDs (for example `claude`: `plan`/`acceptEdits`, `codex`: `read-only`/`auto`, `opencode`: `plan`/`build`).
- **`sub_agent_models`** *(optional)*: Configures the Sub-Agent model policy (`defaultModel` and `allowedModels` whitelist). When set, Sub-Agents (`depth > 0`) default to `defaultModel`, reject models outside `allowedModels` (both in MCP delegation and REST config updates), and hide non-whitelisted model options; root sessions (`depth == 0`) remain unrestricted.

### 2. Project-Level Collaboration Config (`<project_cwd>/.agents/hub.json`)

Read on demand when creating a root session in `<project_cwd>` (or persisted from Web/TUI via `PUT /api/projects/collaboration`). **If this file is absent (or `collaboration.enabled` is `false`) and no per-session `collaboration_override` / `--collab` is passed, Hmux injects zero MCP servers.**

```json
{
  "collaboration": {
    "enabled": true,
    "allowedSubAgents": ["claude", "codex"],
    "maxDepth": 1,
    "maxFanOut": 3,
    "maxIdleSubSessions": 6,
    "subAgentMode": "read-only",
    "agentSessionModes": {
      "codex": { "readOnly": "read-only", "readWrite": "auto" }
    },
    "agentModels": {
      "codex": { "defaultModel": "gpt-5-codex", "allowedModels": ["gpt-5-codex"] }
    }
  }
}
```

| Field | Type | Default | Description |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `false` | Enables dynamic Loopback MCP injection (`hmux mcp-relay`) for collaboration-enabled sessions in this project. |
| `allowedSubAgents` | `string[] \| null` | `null` (all eligible except stack) | Whitelist of agent IDs that can be delegated to. Empty array `[]` blocks all delegation. Agents with `allow_as_sub_agent: false` (such as `agy` by default) are always excluded regardless of whitelist. |
| `maxDepth` | `u8` | `1` | Maximum delegation depth (`1` default, configurable up to `MAX_DEPTH_CEILING = 3`). Sub-agents spawned at `depth == maxDepth` run with zero MCP tools; intermediate hops inherit `read-only` ceiling and call-stack cycle checks. |
| `maxFanOut` | `usize` | `3` | Maximum number of **concurrently active** (`Starting`/`Running`/waiting approval) child sessions per parent session. Idle reusable child sessions do not count against active fan-out. |
| `maxIdleSubSessions` | `usize` | `6` | Maximum number of idle child sub-agent processes kept warm per parent for follow-ups. Oldest idle child processes beyond this cap are evicted via LRU while preserving parent `SubAgentSummary` cards. |
| `subAgentMode` | `string` | `"read-only"` | Default logical Sub-Agent permission mode ceiling (`"read-only"` \| `"read-write"`). Tries native ACP `session/set_mode` first (when configured) and falls back to strict `read-only` prompt instructions + human permission approval badges. |
| `agentSessionModes` | `object` | `{}` | Optional project-level overrides mapping `<agent_id>` -> `{ readOnly, readWrite }` ACP Session Mode IDs (takes precedence over `agents.json` `sub_agent_modes`). |
| `agentModels` | `object` | `{}` | Optional project-level Sub-Agent model policy (`<agent_id>` -> `{ defaultModel, allowedModels }`). Whitelists are intersected with global `sub_agent_models.allowedModels` (never relaxing global restrictions). |

---

## Built-in Loopback MCP Tools

When collaboration is enabled for a session (`depth < maxDepth`), Hmux injects the `hmux` stdio MCP server exposing 8 tools:

1. **`list_agents`** — Returns `{ id, name, description, max_mode, configured_session_modes, default_model, allowed_models }` for all eligible sub-agents permitted by config, call stack, model whitelist, and `allow_as_sub_agent`.
2. **`delegate_task`** — Synchronous blocking delegation (`agent_id`, `prompt`, optional `title`, `mode`, `model`, `sub_session_id`, `auto_close`). Validates `model` against `allowed_models` (or applies `default_model`), streams ACP progress via MCP `notifications/progress`, returns `applied_model`, supports follow-ups via `sub_session_id`, and propagates MCP `notifications/cancelled` / stdin EOF directly to child `session/cancel`.
3. **`start_sub_agent`** — Starts (or reuses via `sub_session_id`) a child sub-agent asynchronously with optional `model` selection and immediately returns `{ sub_session_id, status, applied_model, ... }` for parallel fan-out workflows.
4. **`wait_sub_agents`** — Waits (`sub_session_ids`, `timeout_ms`) for any/all tracked sub-agents to settle or require approval, grouping results into `settled`, `waiting_approval`, and `running`.
5. **`get_sub_agent`** — Inspects a single sub-agent's live or preserved `SubAgentSummary` (status, `process_alive`, `applied_session_mode`, `latest_activity`, `final_response`, tokens, timestamps).
6. **`list_sub_sessions`** — Lists all `SubAgentSummary` records (active, idle reusable, and released/closed summaries) scoped to the calling parent session.
7. **`cancel_sub_agent`** — Interrupts an active sub-agent turn cleanly via ACP `session/cancel`.
8. **`close_sub_agent`** — Terminates an unneeded child process group while preserving its `SubAgentSummary` card in the UI.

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
| `PUT /api/agents/{agent_id}` | Update an existing agent definition in `agents.json` (including `allow_as_sub_agent` and `sub_agent_modes`). |
| `POST /api/agents/{agent_id}/probe-modes` | Briefly start a temporary ACP handshake to discover supported `session_modes` / `config_options` for an agent. |
| `DELETE /api/agents/{agent_id}` | Remove an agent definition from `agents.json`. |
| `GET /api/agents/{agent_id}/history?cwd=...&cursor=...` | List historical ACP sessions (`session/list`) and session capabilities for an agent. |
| `DELETE /api/agents/{agent_id}/history/{session_id}` | Delete a historical session via ACP `session/delete`. |
| `GET /api/fs/browse?path=...&show_hidden=false` | Browse local directories with breadcrumbs, root shortcuts, Git repo detection, and `.agents/hub.json` detection. |
| `POST /api/fs/mkdir` | Create a new directory (`{ "parent_path": "/abs/path", "name": "folder" }`). |
| `GET /api/projects/check?cwd=/abs/path` | Validate a project directory and inspect its parsed `.agents/hub.json` collaboration settings. |
| `PUT /api/projects/collaboration` | Persist project collaboration settings (`{ "cwd": "/abs/path", "collaboration": { ... } }`) to `.agents/hub.json`. |
| `GET /api/sessions` | Return snapshots (`SessionSnapshot`) of all active sessions. |
| `POST /api/sessions` | Spawn a new root ACP session (`{ "agent_id": "claude", "cwd": "/abs/path", "collaboration_override"?: { ... } }`). |
| `POST /api/sessions/load` | Restore a historical ACP session via `session/load` or `session/resume` (`{ "agent_id", "session_id", "cwd", "mode", "collaboration_override"?: { ... } }`). |
| `GET /api/sessions/{tab_id}/events` | Fetch buffered historical WebSocket events (up to 2,000 events) for a session tab. |
| `POST /api/sessions/{tab_id}/prompt` | Send a user prompt (`{ "text": "..." }`) to an idle session. |
| `POST /api/sessions/{tab_id}/config` | Update an ACP session configuration option (`{ "config_id": "model", "value": "..." }`). |
| `POST /api/sessions/{tab_id}/mode` | Switch an active session's native ACP Session Mode (`{ "mode_id": "..." }`) via `session/set_mode` (or `mode` config option fallback). |
| `PUT /api/sessions/{tab_id}/collaboration` | Update Sub-Agent collaboration policy (`{ "collaboration": { ... } }`) on an already-created root (`depth == 0`) session. |
| `POST /api/sessions/{tab_id}/cancel` | Send `session/cancel` to a session and cascade cancellation to all active child sessions. |
| `DELETE /api/sessions/{tab_id}` | Close a session and terminate its entire process tree (cascading to children). |
| `POST /api/permissions/{request_id}` | Resolve a pending ACP tool permission request (`{ "outcome": "selected", "option_id": "..." }` or `{ "outcome": "cancelled" }`). |
| `POST /api/elicitations/{request_id}` | Resolve a pending ACP elicitation request (`{ "action": "accept", "content": { ... } }`, `{ "action": "decline" }`, or `{ "action": "cancel" }`). |

### WebSocket Data Plane (`GET /ws`)

Broadcasts real-time JSON envelopes to all connected browser clients:

```json
{
  "type": "session_update | session_created | session_status | sub_agent_updated | permission_requested | permission_resolved | elicitation_requested | elicitation_resolved | elicitation_completed | agent_stderr | session_closed",
  "tab_id": "uuid",
  "parent_tab_id": "uuid | null",
  "timestamp": 1763890000000,
  "payload": {}
}
```

---

## Security & V0.1 Design Boundaries

- **Loopback by Default + Optional LAN & Token Auth**: Hmux binds to `127.0.0.1:4321` by default. Enabling LAN access via `--lan`, `--bind 0.0.0.0:4321`, or `agents.json` exposes the Web UI and API on your local network; configure an optional access token via `--token`, `HMUX_AUTH_TOKEN`, or `auth_token` in `agents.json` to protect all REST and WebSocket endpoints (Web Console prompts for token unlock via HttpOnly cookie; CLI/TUI authenticate via `Authorization: Bearer <token>`). Internal MCP callbacks continue to use per-session `X-Hub-Token` over the local loopback address.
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
