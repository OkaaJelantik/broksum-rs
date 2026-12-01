---
name: figcraft-import-fig
description: 当需要把 Figma .fig、REST 文件 JSON 或 SVG 导入 FigCraft，并检查字体、图片、组件与布局损失时使用。
license: Apache-2.0
---

# 设计稿迁移


先按需读取 [Craft 场景命令与参数](references/craft-methods.md)。MCP 可用时用 `open_file` 打开导入文件，并用 `inspect_document` 与 `screenshot` 核对导入损失。

## 工作步骤

1. 保留输入原件。列出文件格式、关联图片与字体，确认目标工程的新路径；REST JSON 的图片放在其相邻 images 目录。
2. 使用 open_file 或已存在的 figcraft-cli convert 导入；.fig 是尽力兼容，读取实际返回警告，不宣称像素完全一致。
3. 通过 inspect_document 核对页面数、顶层 frame、组件实例、变量及原型；缺失图片、字体替代和不支持效果逐项记录。
4. 对关键页面截图与原稿对照，优先修复布局、文案和主视觉；可编辑结构优先，必要栅格化必须明确告知。
5. 保存新 .figcraft 文件，重开和导出 PNG；交付迁移工程、预览和损失清单，避免覆盖输入 .fig。
