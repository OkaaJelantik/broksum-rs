---
name: figcraft-dev-handoff
description: 当需要用 FigCraft 交付可编辑 UI 设计、标注、切图、CSS 或 React 等开发参考代码时使用。
license: Apache-2.0
---

# 开发交付


先按需读取 [Craft 场景命令与参数](references/craft-methods.md)。MCP 可用时结合 `design_context`、`export_assets`、`export` 与 `inspect_document` 完成标注与交付。

## 工作步骤

1. 检查页面尺寸、组件状态、命名与图片版权来源，确认开发端所需格式和倍率。
2. 用 list_commands 查询 inspect.properties、inspect.assets、inspect.code；按当前 schema 获取实际布局、文字、颜色和组件属性。
3. 选取需要开发的 frame 和组件，分别生成目标平台代码参考；注明这是设计导出的参考代码，尚未在应用项目中编译运行。
4. 导出图标 SVG、栅格图 PNG/WebP 和页面预览；读取实际文件，检查透明背景、尺寸、倍率与命名，避免将截图作为可编辑源文件。
5. 保存并重开 .figcraft；交付工程、资源列表、组件状态说明和代码参考。只报告实际生成的产物，未执行前端集成需明确。
