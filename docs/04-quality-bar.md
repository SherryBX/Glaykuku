# 04 · 质量标准（性能预算 · 测试 · 完成定义）

## 1. 性能预算（Windows 11，i5-1240P / 16GB / 150% 缩放为基准机）

| 指标 | 预算（P95） | 测量方式 |
| :--- | :--- | :--- |
| 热键 → 栏可见 | ≤ 50ms | ETW / `tracing` span `bar.show` |
| 热键 → 可输入（焦点就绪） | ≤ 60ms | 前端 `performance.now()` 回报 |
| 按键 → 本地结果渲染 | ≤ 16ms | span `query.local` + 前端 rAF |
| 按键 → 文件结果（Everything） | ≤ 30ms | span `query.files` |
| 冷启动 → 托盘就绪 | ≤ 400ms | 进程启动时间戳 |
| 空闲常驻内存（含 WebView2） | ≤ 80MB | 任务管理器「专用工作集」 |
| 空闲 CPU | 0%（无轮询） | Process Explorer 10 分钟 |
| 应用索引全量构建 | ≤ 1.5s / 2k 项 | criterion |
| 剪贴板写入 → 可搜索 | ≤ 100ms | 集成测试 |

超出预算 = Bug（标签 `perf`），阻塞版本发布。

## 2. 测试金字塔

| 层 | 工具 | 范围 | 门槛 |
| :--- | :--- | :--- | :--- |
| 单元 | `cargo test`、Vitest | gk-core、各 Provider 纯逻辑、前端 hooks/组件 | 覆盖率 ≥ 85%（gk-core ≥ 90%） |
| 基准 | `criterion` | 匹配、排序、拼音、索引 | 回归 > 10% 失败 |
| 集成 | `cargo test --features integration` | SQLite、配置迁移、Windows API（在 CI windows-latest 运行） | 全绿 |
| 视觉回归 | Playwright + 模拟 IPC | 空闲/输入/芯片/浮层/浅色/降级/高对比度 | 像素差 ≤ 0.5% |
| E2E | `tauri-driver` + WebdriverIO | 唤起→输入→执行→隐藏→焦点恢复 | 关键流程全绿 |
| 手工 | `templates/manual-test-checklist.md` | IME、多显示器、混合 DPI、远程桌面、全屏游戏 | 发布前全部勾选 |

## 3. 必测场景清单（IME 与焦点是重灾区）

- 微软拼音 / 搜狗 / 微信输入法：组字中按 `Enter` 只上屏不执行；组字中按 `Esc` 只取消组字。
- 前台是：资源管理器、全屏视频、UAC 提升的管理员窗口、游戏（独占全屏）、远程桌面窗口、另一个置顶窗口。
- 双显示器 100% + 175% 混合缩放，栏出现在鼠标所在屏，尺寸与模糊正确。
- 系统深浅色切换、强调色切换、透明效果开关、高对比度开关——均实时生效。
- 睡眠唤醒、锁屏解锁、切换用户后热键依然有效。
- 资源管理器崩溃重启后托盘图标恢复（`TaskbarCreated` 消息）。

## 4. 完成定义（DoD）——每个任务

- [ ] 实现满足 TODO 中的「验收标准」
- [ ] 新增/修改的逻辑有测试，且本地全部通过
- [ ] `cargo fmt --check`、`cargo clippy -- -D warnings`、`pnpm lint`、`pnpm typecheck` 全绿
- [ ] 涉及 UI：对照设计规范截图自查，必要时更新视觉基线（需说明原因）
- [ ] 涉及性能路径：跑基准并在交接单记录数据
- [ ] 文档/ADR/TODO/PROGRESS 已更新
- [ ] 无新增编译告警、无 `TODO` 注释遗留（如需，转成 BACKLOG 条目）

## 5. 完成定义——每个里程碑

- [ ] TODO 全部 `[x]` 或有理由的 `[-]`
- [ ] 退出标准逐条验证并记录在 `logs/PROGRESS.md`
- [ ] 打 tag（`m03-done` 等）并写里程碑总结（`logs/sessions/`）
- [ ] 回顾：本里程碑踩坑写入 `docs/lessons-learned.md`
