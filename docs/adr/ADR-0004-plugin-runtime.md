# ADR-0004 · 插件运行时：独立 WebView 沙箱 + 声明式权限

- 状态：**已接受**
- 日期：2026-12-09

## 背景

需要社区可扩展，且插件不能拖慢主栏或越权访问系统。

## 备选

| 方案 | 评价 |
| :--- | :--- |
| 插件 JS 直接跑在主 WebView | 最简单，但一个插件卡死=整个栏卡死，无隔离 ✗ |
| **每插件独立隐藏 WebView / sandbox iframe + postMessage 桥** | 隔离好、Web 技术、可做 UI ✓ |
| QuickJS/Deno 内嵌（无 UI 插件） | 适合纯逻辑插件，作为 v2 补充 |
| 原生 DLL 插件 | 不安全、ABI 难维护 ✗ |

## 决定

- 插件清单 `plugin.json`（见架构 §8），`features[].cmds` 支持 keyword / regex / files / img / text 匹配（兼容 uTools 思路，便于迁移）。
- 纯「行内结果」插件：在共享的插件宿主 WebView 中以 Worker 运行（省内存），超时 50ms 丢弃结果。
- 「独立视图」插件：按需创建独立 WebView，退出后 30s 回收。
- 权限：`clipboard.read`、`clipboard.write`、`network:<host>`、`fs.read:<scope>`、`shell.open`、`shell.exec`、`notifications`、`ai`。安装时一次性展示，运行时越权调用直接拒绝并记日志。
- SDK：`@glaykuku/plugin-sdk` 提供类型与 `defineFeature()` 辅助函数；脚手架 `pnpm create glaykuku-plugin`。

## 后果

- 需要实现插件宿主生命周期管理与资源上限（内存、CPU 时间）。
- 需要一份 uTools API → Glaykuku API 的映射表（M9 产出）。
