---
name: figcraft-wireframe
description: 当需要用 FigCraft 将页面需求变成低保真线框、信息架构或首版产品界面时使用。
license: Apache-2.0
---

# 低保真线框


先按需读取 [Craft 场景命令与参数](references/craft-methods.md)。MCP 可用时优先用 `create_node`（支持嵌套 `children`）和 `set_properties`，并用 `design.audit`、`inspect_document`、`screenshot` 验收。

## 工作步骤

1. 从用户需求列出主任务、必要字段、导航入口与空状态；未知文案标注占位，避免虚构业务指标。
2. 创建 390×884、768×1024、1280×1024 的相应 frame；先做当前目标端，其他端按需求补齐。读取 create_node 返回的 ID，不推算后续 ID。
3. 以单色块和文字建立导航、标题、主内容、主操作；通过 set_properties 设置字体层级、留白和边界。先检查阅读顺序，再添加装饰。
4. 用 inspect_document 检查层级、父 frame、尺寸；使用 screenshot 验证溢出、遮挡、按钮可识别性。调整后重新检查受影响区域。
5. 通过 save_file 保存新的 .figcraft 路径，重开并比对 frame 与节点；导出每个页面 PNG，并交付未决业务问题清单。
