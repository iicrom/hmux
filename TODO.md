# HMUX TODO

记录实测与代码审计中发现的待修复问题与后续优化项。

---

## 一、MCP Sub-agent 功能问题（v0.2.2 实测发现）

以下问题在通过 `hmux` MCP 编排多路并行 `read-only` / `read-write` 子代理（CodeBuddy / Qoder CN）时复现：

- [ ] **P1 · 并行工具调用覆盖 `waiting_permission` 详情**
  - **现象**：当子代理在同一轮并行发起一个需审批的 shell 工具调用和一个只读工具（如 `Search`）时，只读工具完成后 `status` 仍保持 `waiting_permission`，但 `latest_activity` 被后续工具事件覆盖为 `tool: Search ...`，主代理调用 `get_sub_agent` / `wait_sub_agents` 时无法再得知当前卡在具体哪条待审批命令上。
  - **建议修复**：在子代理摘要结构中增加独立的 `pending_permission`（或 `pending_permissions`）字段持久化当前阻塞审批的摘要/请求 ID，避免复用易被覆盖的 `latest_activity`。

- [ ] **P1 · `cancel_sub_agent` 返回取消前快照，且未立即反映取消态**
  - **现象**：对处于 `waiting_permission` 阻塞态的子代理调用 `cancel_sub_agent` 时，返回的 JSON 仍为 `status: "waiting_permission"`、`latest_activity` 未变；直到后续调用 `close_sub_agent` 才看到 `stop_reason: "cancelled"` 与 `ended_at`。
  - **建议修复**：`cancel_sub_agent` 触发取消时应同步拒绝/清理该子会话挂起的权限请求，并在返回前更新状态快照（或明确标记 `cancelling` / `cancelled`）。

- [ ] **P2 · `list_sub_sessions` / `close_sub_agent` 全量内联 `final_response` 导致上下文膨胀**
  - **现象**：一轮协作派生 ~10 个子代理后，`list_sub_sessions` 单次输出体积超过 71 KB（被外层 MCP 客户端截断落盘），因为每条已结束的子代理记录都完整内联了数千字的 `final_response`；`close_sub_agent` 同样重复返回完整 `final_response`。
  - **建议修复**：`list_sub_sessions` 默认仅返回截断预览字段（如 `response_preview`，前 200~300 字符）与长度信息，完整 `final_response` 由 `get_sub_agent` 按需拉取；`close_sub_agent` 也精简为返回状态摘要。

- [ ] **P2 · 子代理 `token_usage` 统计恒为 0**
  - **现象**：所有已完成的 Qoder CN 子代理返回的 `token_usage` 均为 `{ total_tokens: 0, input_tokens: 0, output_tokens: 0, cached_read_tokens: 0, cached_write_tokens: 0 }`。
  - **建议修复**：检查 ACP `usage_update` / `PromptResponse` 聚合路径，将子会话实际 token 用量正确累加并透传到 MCP sub-agent 摘要中。

---

## 二、Web 端性能后续优化项（v0.2.3 之后的低优先级增强）

v0.2.3 已完成核心瓶颈改造（`useSyncExternalStore` 细粒度订阅、WS rAF 批处理、流式 Markdown 分段解析、输入区隔离、弹窗懒加载、`manualChunks` 与 `content-visibility`）。以下为后续可选进阶优化：

- [ ] **P2 · 超长会话与日志列表虚拟化**
  - 当前已通过 `content-visibility: auto` 跳过离屏布局，但若单会话时间线超过 500+ 条消息/大型 `<pre>` 工具输出，仍建议引入轻量列表虚拟化或对历史 timeline 做分段折叠，进一步限制 DOM 节点总数与内存占用。

- [ ] **P3 · `SlashCommandMenu` 条目构建缓存**
  - `web/src/components/SlashCommandMenu.tsx` 中的 `buildSlashEntries` 在 `/` 开头输入期间随每次按键重建候选列表，可将 ACP 命令与 config options 的静态条目部分拆出缓存，仅对过滤结果做轻量匹配。

- [ ] **P3 · 收敛 CSS `transition-all` 与无限动画数量**
  - 将组件中约 19 处 `transition-all` 替换为精确属性（`transition-colors` / `transition-opacity` / `transition-transform`），减少悬停时的样式重算面；评估多会话同时 running 时 `StatusBadge` 的 `animate-ping` 合成层开销。

- [ ] **P3 · 按需懒加载 Markdown 渲染引擎**
  - 目前 `markdown` chunk（167 KB / gzip 50.9 KB）已独立拆包以利缓存，但仍随首屏 `ChatStream` 静态加载；若希望进一步压低空工作台首屏 JS 体积，可将 `react-markdown` + `remark-gfm` 改为首次出现消息时动态加载。
