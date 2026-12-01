---
name: figcraft-editor
description: 当需要在智能体宿主内打开 FigCraft、检查当前界面是否与 MCP 同会话、或诊断 Web 文件保存能力时使用。
license: Apache-2.0
---

# FigCraft 编辑器连接与状态检查

1. 调用 `inspect_document` 检查当前已连接文档（`name`、`path`、`currentPage`、`pages`）；若需要查看窗口与面板状态，调用 `inspect_ui`。
2. 优先使用当前 MCP 会话提供的工具：`create_node`（支持嵌套 `children`）、`set_properties`、`batch`、`run_command`、`list_commands`。
3. 完成后用 `save_file` 保存为 `.figcraft` 新路径，再用 `inspect_document` 与 `screenshot` 核对结构及画面。
