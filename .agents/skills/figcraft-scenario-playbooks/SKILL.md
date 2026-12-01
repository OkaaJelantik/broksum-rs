---
name: figcraft-scenario-playbooks
description: 使用 FigCraft 制作登录页、套餐卡、指标组件、导航、自适应容器、确认弹窗、空状态和字段错误状态时使用；提供真实 CLI/MCP 参数、返回 ID 绑定与结构检查。
license: Apache-2.0
---

# FigCraft 界面场景

从[8条流程](references/workflows.md)选当前任务，[recipes.json](references/recipes.json)含具体方法和参数，[命令证据](references/command-evidence.json)记录实际目录，[来源](references/sources.json)固定Figma示例提交。图稿不代表后端业务、点击或可访问性语义已经实现。

## 返回ID与同会话MCP

先读取当前宿主工具schema。内嵌编辑器就绪后，通过同一MCP服务的create_node、set_properties或run_command调用实际方法；参数封装以tools/list为准，不猜测。父frame先创建，保存实际返回id，再交给子node.create.parent。props中的x/y相对父frame；不能把画布坐标直接当子坐标。

手册的`capture:root`表示记住该步返回对象，`{"$ref":"root.id"}`是手册绑定标记，必须替换成真实值；这不是FigCraft原生变量语法。node.set使用`{"id":实际ID,"props":{"width":640}}`明确对象。不要对未知当前选区执行宽泛修改。已有文件跳过newDocumentOnly，保留既有对象与当前画板，给本次根frame安排空白位置。

## 检查与交付

1. 用 `design.audit` / `design.fix` 检查网格、圆角与对比度。
2. 用 `inspect_document` 检查节点树、父子关系、自动布局间距与尺寸。
3. 用 `screenshot` 或 `export` 导出目标 frame 并实际查看成图，确认无溢出与文案截断。
4. 如需保存工程，调用 `save_file` 写入新的 `.figcraft` 路径。

## 更具体的设计工作流

主题与语义令牌交付使用 **figcraft-light-dark-token-card**，图标可换可隐藏的复用按钮使用 **figcraft-swappable-icon-button**，正负零值柱图使用 **figcraft-signed-bar-chart**。
