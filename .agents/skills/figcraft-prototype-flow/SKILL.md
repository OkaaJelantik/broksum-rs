---
name: figcraft-prototype-flow
description: 当需要用 FigCraft 将多个页面连成可点击原型，设置入口、返回、弹层或交互状态时使用。
license: Apache-2.0
---

# 交互原型


先按需读取 [Craft 场景命令与参数](references/craft-methods.md)。MCP 可用时用 `list_commands` 查询交互/原型命令，并用 `inspect_document` 与 `screenshot` 核对连线与状态。

## 工作步骤

1. 先写出用户任务、入口、成功路径、取消和错误返回路径；确认当前页面是否覆盖这些状态。
2. 为页面与关键按钮命名，通过 inspect_document 获取节点 ID；使用 list_commands 查询 proto.interaction.add 和当前版本的 flow、transition 参数。
3. 逐个连接主要动作，明确目标 frame、触发方式、过渡与返回行为；不虚构尚未提供的后端响应。
4. 在内嵌页面实际运行原型，从入口逐步点击到成功及取消状态，检查返回栈和是否存在死路；静态连线存在不能代替点击验收。
5. 保存并重开验证连线；导出页面概览和交互说明，标注真实可点击路径与只作说明的状态。
