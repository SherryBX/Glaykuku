# AGENTS.md — Glaykuku 智能体工作守则

> 本文件优先级最高。开始写代码后，请把它复制到代码仓库根目录，并保持与 `Glaykuku-Plan/AGENTS.md` 同步。

## 1. 每个会话的固定流程（必须遵守）

1. **读上下文**：`README.md` → `AGENTS.md` → `logs/PROGRESS.md` → 当前里程碑的 `todo/Mxx-*.md`。只有需要时再读设计规范/架构的对应章节，不要一次性读完全部文档。
2. **领任务**：从 `logs/PROGRESS.md` 的「下一步」或当前里程碑 TODO 中选**一个**状态为 `[ ]` 且依赖已完成的任务，把它标记为 `[~]`（进行中），写上会话日期。
3. **先计划后动手**：任务涉及 3 个以上文件或新模块时，先在会话记录里写 5–10 行实现计划。
4. **实现**：小步提交，每一步都能编译。
5. **验证**：运行该任务「验收标准」里列出的全部检查（`cargo test`、`pnpm test`、`pnpm lint`、`cargo clippy -- -D warnings`、截图对比等）。**未经验证不得标记完成。**
6. **收尾**：
   - TODO 标记 `[x]`，附上提交哈希或简述；
   - 更新 `logs/PROGRESS.md`（完成项、遇到的坑、下一步、待确认）；
   - 在 `logs/sessions/YYYY-MM-DD-<主题>.md` 写交接单（模板：`templates/handoff.md`）；
   - 产生了架构级决定 → 新增 ADR（模板：`templates/adr.md`）。

## 2. 任务状态标记

| 标记 | 含义 |
| :--- | :--- |
| `[ ]` | 未开始 |
| `[~]` | 进行中（注明会话日期） |
| `[x]` | 已完成并验证 |
| `[!]` | 受阻（必须写明原因与所需决定） |
| `[-]` | 取消/不做（写明原因） |

## 3. 不可违反的产品约束

- 空闲态是**单条栏**，任何功能都不得让空闲态默认展开列表。
- 栏圆角 **12px**；栏内控件 4px（`ControlCornerRadius`）或 6px（芯片）；弹出的二级浮层 12px。
- 右侧头像 34px 圆形，**无描边/无光环/无底色/无状态点**。
- 唤起到可输入 ≤ 50ms（P95），按键到结果 ≤ 16ms（本地 Provider，P95）。
- 失焦即隐藏；`Esc` 先清空输入，再按一次隐藏。
- 中文输入法（IME）组字期间不得触发搜索、不得因 `Enter` 误执行。
- 不收集任何遥测；所有数据本地存储；密钥存 Windows 凭据管理器。
- 不需要管理员权限即可安装与运行（per-user 安装）。

## 4. 代码规范

- **Rust**：edition 2021+，`cargo fmt`，`cargo clippy --all-targets -- -D warnings` 必须为零告警；禁止在非测试代码中 `unwrap()`/`expect()`（启动期配置除外并需注释）；错误类型用 `thiserror`，应用层用 `anyhow`；日志用 `tracing`。
- **Windows API**：统一走 `windows` crate，放在 `src-tauri/src/platform/windows/`，对外暴露平台无关 trait；每个 `unsafe` 块上方写 `// SAFETY:` 注释。
- **TypeScript**：`strict: true`，禁止 `any`（必要时 `unknown` + 类型守卫）；ESLint + Prettier；组件用函数组件 + hooks。
- **样式**：只用 `design/tokens.css` 中的 CSS 变量，禁止硬编码颜色/圆角/阴影数值。
- **IPC**：前后端契约类型定义在 `packages/ipc-types`，Rust 侧用 `specta`/`tauri-specta` 生成 TS 类型，禁止手写重复类型。
- **提交信息**：Conventional Commits（`feat(query): ...`、`fix(window): ...`），一个提交只做一件事。
- **依赖**：新增依赖前检查许可证（MIT/Apache-2.0/BSD/Zlib/MPL 可用，禁止 GPL/AGPL 进入主程序），并在 PR 描述中说明理由。

## 5. 测试要求

- 纯逻辑（排序、拼音、模糊匹配、计算器、单位换算、配置迁移）必须有单元测试，覆盖率目标 ≥ 85%。
- 每个 Provider 必须有：查询正确性测试 + 性能基准（`criterion`）+ 取消测试。
- UI 组件用 Vitest + Testing Library；关键视觉状态用 Playwright 截图对比（`e2e/visual/`）。
- 修 Bug 必须先写能复现的失败测试。

## 6. 视觉验收

- 任何 UI 改动都要对照 `docs/01-design-spec.md` 与 `assets/mockups/glaykuku_12px_reference.png`。
- 截图类 QA 批量进行时，交给子智能体执行并只返回文字结论，避免主会话加载大量图片。

## 7. 沟通与求助

- 遇到需要用户决定的问题：先按文档默认值实现（做成可配置），在 `logs/PROGRESS.md`「待确认」登记，**不要停工等待**。
- 遇到外部阻塞（证书、账号、付费 API）：标记 `[!]`，写清楚需要用户提供什么，然后转去做下一个不受阻的任务。

## 8. 禁止事项

- 禁止大范围无关重构、禁止顺手格式化无关文件。
- 禁止删除或改写他人（或之前会话）已验证的测试来让 CI 变绿。
- 禁止把密钥、Token、个人路径写进仓库。
- 禁止在未更新 `logs/PROGRESS.md` 的情况下结束会话。
