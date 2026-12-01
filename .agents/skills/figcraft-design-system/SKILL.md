---
name: figcraft-design-system
description: 当需要用 FigCraft 创建组件库、按钮状态、颜色与字体变量、明暗主题或统一设计规范时使用。
license: Apache-2.0
---

# 组件与设计系统


先按需读取 [Craft 场景命令与参数](references/craft-methods.md)。MCP 可用时通过 `list_commands` / `run_command` 调用样式、变量与组件命令，并用 `design.audit`、`inspect_document`、`screenshot` 验收。

## 工作步骤

1. 盘点已有颜色、文本样式与重复结构，先约定命名和组件边界；保留现有实例关系。
2. 查询 style.create、variable 相关命令；创建颜色、字号与间距变量，按语义命名，建立明暗模式映射。
3. 查询 component.create、instance.place，将按钮、输入框、卡片做成组件；以实际 schema 创建状态与尺寸变体，记录返回 ID。
4. 在示例页面放置实例；修改主组件，检查实例继承和人工覆写是否符合预期。测试长文案、禁用和错误状态。
5. 检查变量绑定与样式链接，截图比较主题；保存 .figcraft，重开并验证实例与变量仍存在，交付组件表及使用说明。
