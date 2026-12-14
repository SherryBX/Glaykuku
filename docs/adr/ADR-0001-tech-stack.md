# ADR-0001 · 技术栈：Tauri 2 + Rust + React/TypeScript

- 状态：**已接受（推荐）**，用户可推翻
- 日期：2026-12-09

## 背景

需要 Windows 原生质感、极低唤起延迟、低内存、可插件扩展的单条启动栏。

## 备选方案

| 方案 | 优点 | 缺点 |
| :--- | :--- | :--- |
| **Tauri 2 + React** | 安装包小（~5–10MB）、内存低于 Electron、Rust 直通 Win32/Composition、Web 技术写插件生态友好、官方插件齐（热键/单实例/自启/更新） | WebView2 透明区域点击、真模糊需自研背景层 |
| Electron | 生态最大、uTools/Rubick 同路线 | 内存 150MB+、包体 80MB+，与「轻」相悖 |
| WinUI 3（C#/C++） | 最原生，Mica/Acrylic/Composition 一等公民 | 插件生态需自建运行时、打包与启动速度一般、团队/智能体对 Web 更熟 |
| 纯 Win32 + Direct2D（Rust） | 极致性能 | UI 开发成本极高，插件 UI 无解 |

## 决定

采用 Tauri 2。性能敏感与系统集成全部放 Rust；UI 用 React；插件 UI 复用 Web 技术。

## 后果

- 必须解决 12px 真模糊（ADR-0002）与透明边距点击（架构 §4.4）。
- WebView2 预热：启动时创建隐藏窗口，避免首次唤起白屏/卡顿。
- 若 M2 背景方案验证失败，可将「背景宿主窗口」用纯 Rust Composition 实现，WebView 只负责内容层（不推翻本 ADR）。
