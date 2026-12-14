# 03 · 路线图（M0–M14）

## 1. 依赖关系

```mermaid
flowchart LR
  M0["M0 工程初始化"] --> M1["M1 窗口外壳"]
  M1 --> M2["M2 视觉与材质"]
  M1 --> M3["M3 查询引擎"]
  M2 --> M3
  M3 --> M4["M4 应用启动"]
  M3 --> M5["M5 内置小工具"]
  M3 --> M6["M6 文件搜索"]
  M3 --> M7["M7 剪贴板历史"]
  M4 --> M8["M8 设置/头像/多语言"]
  M5 --> M8
  M8 --> M9["M9 插件系统"]
  M9 --> M10["M10 效率工具集"]
  M9 --> M11["M11 AI"]
  M6 --> M12["M12 性能/无障碍/稳定"]
  M7 --> M12
  M10 --> M12
  M11 --> M12
  M12 --> M13["M13 打包/更新/CI"]
  M13 --> M14["M14 文档/社区"]
```

> M13 的 CI 部分（lint/test 流水线）应在 M0 就先搭最小版本，M13 再补齐签名、发布与更新。

## 2. 版本规划

| 版本 | 包含里程碑 | 目标 |
| :--- | :--- | :--- |
| v0.1 内部预览 | M0–M3 | 能唤起、能输入、能看到行内结果（假数据 + 计算器） |
| v0.2 | M4–M5 | 日常可用：开应用、计算、系统命令、网页搜索 |
| v0.3 | M6–M8 | 文件、剪贴板、设置窗口、头像菜单 |
| v0.5 | M9–M10 | 插件系统 + 效率工具集 |
| v0.7 | M11 | AI |
| v1.0 | M12–M14 | 打磨、签名发布、自动更新、文档 |

## 3. 里程碑摘要

| ID | 名称 | 范围要点 | 退出标准 | TODO | 提示词 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| M0 | 工程初始化 | monorepo、Tauri 2 脚手架、lint/format、最小 CI、IPC 类型生成 | `pnpm dev` 起得来；CI 绿 | `todo/M00-bootstrap.md` | `prompts/milestones/M00-bootstrap.prompts.md` |
| M1 | 窗口外壳 | 无边框透明窗、热键切换、多显示器定位、失焦隐藏、焦点恢复、托盘、单实例、开机自启 | 唤起 ≤ 50ms，各种前台窗口下都能抢到焦点 | `todo/M01-window-shell.md` | `…/M01-window-shell.prompts.md` |
| M2 | 视觉与材质 | tokens、12px 玻璃、背景提供者（快照模糊）、深浅主题、强调色、动效、降级、DPI | 与参考图截图差异 ≤ 阈值；四种降级场景正确 | `todo/M02-visual-system.md` | `…/M02-visual-system.prompts.md` |
| M3 | 查询引擎 | Provider trait、取消、合并排序、nucleo + 拼音、frecency、IME、行内芯片、动作浮层、键盘导航 | 10k 条目 P95 ≤ 16ms；IME 场景全通过 | `todo/M03-query-engine.md` | `…/M03-query-engine.prompts.md` |
| M4 | 应用启动 | 开始菜单 lnk、UWP、PATH、图标提取缓存、以管理员运行、打开所在位置、索引增量更新 | 覆盖率 ≥ 99%（对比开始菜单） | `todo/M04-app-launcher.md` | `…/M04-app-launcher.prompts.md` |
| M5 | 内置小工具 | 计算器、单位/汇率/时间戳/进制、系统命令、网页搜索、Quicklinks、URL/路径直达 | 各工具单测齐全 | `todo/M05-builtin-tools.md` | `…/M05-builtin-tools.prompts.md` |
| M6 | 文件搜索 | Everything SDK、内置索引兜底、过滤语法、预览/打开/复制路径 | 有 Everything 时 P95 ≤ 30ms | `todo/M06-file-search.md` | `…/M06-file-search.prompts.md` |
| M7 | 剪贴板历史 | 监听、文本/图片/文件、去重、FTS 搜索、置顶、敏感排除、粘贴回原窗口、独立视图 | 7 天压测无泄漏 | `todo/M07-clipboard.md` | `…/M07-clipboard.prompts.md` |
| M8 | 设置/头像/多语言 | 设置窗口（Mica）、头像菜单、头像裁剪、热键录制、主题、i18n、配置迁移 | 所有设置即时生效且持久化 | `todo/M08-settings-profile.md` | `…/M08-settings-profile.prompts.md` |
| M9 | 插件系统 | 清单、权限、沙箱运行时、SDK、热重载、示例插件、本地市场 | 5 个示例插件可用 | `todo/M09-plugin-system.md` | `…/M09-plugin-system.prompts.md` |
| M10 | 效率工具集 | 翻译、OCR、取色、JSON/编解码/哈希、窗口管理、文本片段、选中文本唤起 | 每个工具有 E2E 用例 | `todo/M10-power-tools.md` | `…/M10-power-tools.prompts.md` |
| M11 | AI | OpenAI 兼容、流式、多模型、选中文本处理、提示词模板、MCP 工具调用、成本显示 | 首 token ≤ 网络 RTT + 100ms | `todo/M11-ai.md` | `…/M11-ai.prompts.md` |
| M12 | 性能/无障碍/稳定 | 性能剖析、内存、崩溃恢复、Narrator、高对比度、隐私审计、模糊测试 | 满足 `04-quality-bar.md` 全部预算 | `todo/M12-hardening.md` | `…/M12-hardening.prompts.md` |
| M13 | 打包/更新/CI | NSIS per-user、MSIX（可选）、代码签名、updater、发布流水线、崩溃报告（本地） | 一键发布；旧版本可自动更新 | `todo/M13-release.md` | `…/M13-release.prompts.md` |
| M14 | 文档/社区 | 用户文档、插件开发文档、官网、示例、贡献指南、模板仓库 | 新人 30 分钟写出第一个插件 | `todo/M14-docs-community.md` | `…/M14-docs-community.prompts.md` |

## 4. 任务 ID 规则

`M<两位里程碑>-<两位序号>`，如 `M03-07`。跨里程碑的想法放 `todo/BACKLOG.md`，用 `BL-xxx` 编号。
