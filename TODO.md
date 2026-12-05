# HMUX TODO

记录实测与代码审计中发现的待修复问题与后续优化项。

---

## 一、MCP Sub-agent 功能问题（v0.2.2 实测发现）

以下问题在通过 `hmux` MCP 编排多路并行 `read-only` / `read-write` 子代理（CodeBuddy / Qoder CN）时复现：

- [x] **P1 · 并行工具调用覆盖 `waiting_permission` 详情**
  - **现象**：当子代理在同一轮并行发起一个需审批的 shell 工具调用和一个只读工具（如 `Search`）时，只读工具完成后 `status` 仍保持 `waiting_permission`，但 `latest_activity` 被后续工具事件覆盖为 `tool: Search ...`，主代理调用 `get_sub_agent` / `wait_sub_agents` 时无法再得知当前卡在具体哪条待审批命令上。
  - **已修复**：在 `SubAgentSummary` / `SubAgentCompactSummary` 中新增独立的 `pending_permissions: Vec<SubAgentPendingPermission>`（含 `request_id`、`title`、`tool_call_id`、`kind`、`command_preview`、`requested_at`），在权限请求/审批/取消生命周期中独立维护，不再受并行工具事件覆盖 `latest_activity` 影响。

- [x] **P1 · `cancel_sub_agent` 返回取消前快照，且未立即反映取消态**
  - **现象**：对处于 `waiting_permission` 阻塞态的子代理调用 `cancel_sub_agent` 时，返回的 JSON 仍为 `status: "waiting_permission"`、`latest_activity` 未变；直到后续调用 `close_sub_agent` 才看到 `stop_reason: "cancelled"` 与 `ended_at`。
  - **已修复**：`cancel_session` 同步拒绝/清理子树内挂起的权限与 elicitation 请求、立即将等待态会话及子代理记录切换出 `waiting_permission`（清理 `pending_permissions`、标记 `cancel_requested` 与 `latest_activity: "cancelling"`）并广播状态更新；`internal_cancel_sub_agent` 在触发取消后短暂等待（≤500ms）轮次收敛并返回最新取消态快照。

- [x] **P2 · `list_sub_sessions` / `close_sub_agent` 全量内联 `final_response` 导致上下文膨胀**
  - **现象**：一轮协作派生 ~10 个子代理后，`list_sub_sessions` 单次输出体积超过 71 KB（被外层 MCP 客户端截断落盘），因为每条已结束的子代理记录都完整内联了数千字的 `final_response`；`close_sub_agent` 同样重复返回完整 `final_response`。
  - **已修复**：新增精简结构 `SubAgentCompactSummary`，`list_sub_sessions` 与 `close_sub_agent` 不再内联 `final_response`，改为返回 `response_preview`（前 260 字符截断预览）、`response_length` 与 `response_truncated`；完整 `final_response` 由 `get_sub_agent` 按需拉取。

- [x] **P2 · 子代理 `token_usage` 统计恒为 0**
  - **现象**：所有已完成的 Qoder CN 子代理返回的 `token_usage` 均为 `{ total_tokens: 0, input_tokens: 0, output_tokens: 0, cached_read_tokens: 0, cached_write_tokens: 0 }`。
  - **已修复**：在 ACP `PromptResponse` 中直接通过 `reply` 通道回传非空 `TokenUsageBreakdown`（消除与 `callback_tx` 的竞态）并过滤全 0 占位用量；通过 `TurnEvent::UsageUpdate` 顺序捕获 `usage_update` 及其 `_meta` 中的 token 明细与 `used`/`size`/`cost`，多轮会话正确累加并回退透传到子代理摘要（含 `context_used`、`context_window`、`session_cost`）。

---

## 二、Web 端性能后续优化项（v0.2.3 之后的低优先级增强）

v0.2.3 已完成核心瓶颈改造（`useSyncExternalStore` 细粒度订阅、WS rAF 批处理、流式 Markdown 分段解析、输入区隔离、弹窗懒加载、`manualChunks` 与 `content-visibility`）。以下为后续可选进阶优化：

- [x] **P2 · 超长会话与日志列表虚拟化**
  - `ChatStream` 引入历史消息分段折叠窗口（默认渲染最近 120 条，支持增量加载更早消息/展开全部/一键收起并保持滚动锚点稳定）；`ToolCard` 对超长 `<pre>` 输出（>16 KB）默认折叠预览并支持按需展开；`LogDrawer` 实现按行偏移二分查找的轻量滚动虚拟化与按需 JSON 格式化展开。

- [x] **P3 · `SlashCommandMenu` 条目构建缓存**
  - 将 `web/src/components/SlashCommandMenu.tsx` 拆分为 `buildSlashCatalog`（按 `agent_name`/`available_commands`/`config_options`/`session_modes` 缓存静态与配置子条目及小写索引）和 `filterSlashCatalog`（按键仅做轻量过滤），避免 `/` 输入期间重复构建候选列表。

- [x] **P3 · 收敛 CSS `transition-all` 与无限动画数量**
  - 将 `web/src/components/` 中全部 19 处 `transition-all` 替换为精确属性过渡（`transition-colors`、`transition-[width]`、`transition-[border-color,box-shadow]` 等）；将 `StatusBadge` 中 `running` 状态双层 `animate-ping` 收敛为单节点 `ring + animate-pulse`，降低多会话并行运行时的合成层开销。

- [x] **P3 · 按需懒加载 Markdown 渲染引擎**
  - 抽出 `web/src/components/MarkdownRenderer.tsx`，在 `ChatStream` 中通过 `React.lazy` + `Suspense` 动态加载 `react-markdown` 与 `remark-gfm`（167 KB / gzip 50.9 KB 的 `markdown` chunk 不再随空工作台首屏 `index.html` 静态加载）。
