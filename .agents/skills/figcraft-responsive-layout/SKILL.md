---
name: figcraft-responsive-layout
description: 当需要用 FigCraft 做移动端、平板、桌面适配，处理自动布局、换行或内容溢出时使用。
license: Apache-2.0
---

# 响应式布局


先按需读取 [Craft 场景命令与参数](references/craft-methods.md)。MCP 可用时优先在 `create_node` / `set_properties` 中设置 `layout`、`gap`、`padding`、`sizingH`/`sizingV`，并用 `design.audit`、`inspect_document`、`screenshot` 验收。

## 工作步骤

1. 检查现有 frame、容器层级及主要内容宽度，确认哪些模块应换行、折叠或隐藏。
2. 通过 list_commands 查询 layout.add 等实际命令，将相关容器转为横向、纵向或 grid；用 gap、padding、sizingH、sizingV 表达布局意图，避免同时用绝对 x/y 固定流内子项。
3. 建立 390×884、768×1024、1280×1024 三种 frame；重要组件保留同一套内容与语义顺序。
4. 检查 Hug 与 Fill 的父子约束、长标题、空内容、较多列表项；对每种尺寸分别截图和读取 absoluteBounds，识别出界节点。
5. 保存可编辑工程并重开；导出三种尺寸图，说明断点行为及仍需真实前端验证的交互。
