# 02 · 架构

## 1. 总体

```mermaid
flowchart LR
  subgraph OS["Windows"]
    HK["全局热键"]
    DWM["DWM / Composition"]
    Shell["Shell / 开始菜单 / UWP"]
    Clip["剪贴板监听"]
    Ev["Everything IPC"]
  end
  subgraph Core["Rust 后端 (src-tauri)"]
    WM["window: 定位/显示/隐藏/背景"]
    QE["query engine: 分发/取消/合并/排序"]
    P["providers: apps/files/calc/clipboard/system/web/plugins/ai"]
    ST["storage: config.json + SQLite"]
    PH["plugin host"]
  end
  subgraph UI["WebView2 前端 (React)"]
    Bar["Bar 窗口"]
    Set["Settings 窗口"]
    PV["插件视图"]
  end
  HK --> WM
  WM <--> DWM
  Bar -- "invoke/query" --> QE
  QE --> P
  P --> Shell & Clip & Ev
  P --> ST
  PH --> PV
  QE -- "event: query:results" --> Bar
```

## 2. 技术选型（详见 ADR-0001）

| 层 | 选型 |
| :--- | :--- |
| 外壳 | Tauri 2（WebView2） |
| 后端 | Rust stable，`tokio`，`windows` crate，`tracing` |
| 前端 | React 19 + TypeScript 5 + Vite，状态 `zustand`，无 UI 库（手写组件 + tokens） |
| IPC 类型 | `tauri-specta` 生成 TS 绑定 → `packages/ipc-types` |
| 模糊匹配 | `nucleo-matcher` |
| 拼音 | `pinyin` crate（全拼 + 首字母 + 多音字候选） |
| 存储 | 配置 `serde_json`（带版本迁移）；数据 `rusqlite` + FTS5（bundled） |
| 密钥 | `keyring`（Windows 凭据管理器） |
| 插件 | Tauri 插件：global-shortcut、single-instance、autostart、updater、log、clipboard-manager（或自研监听） |
| 测试 | `cargo test` + `criterion`；Vitest + Testing Library；Playwright（视觉回归）；`tauri-driver`（E2E） |

## 3. 仓库结构

```
glaykuku/
├── AGENTS.md
├── package.json / pnpm-workspace.yaml / rust-toolchain.toml / Cargo.toml (workspace)
├── apps/desktop/
│   ├── index.html, settings.html
│   ├── src/
│   │   ├── bar/            Bar 窗口：BarShell, SearchInput, InlineChip, ActionFlyout, Avatar
│   │   ├── settings/       设置窗口页面
│   │   ├── design/         tokens.css, material.css, motion.ts
│   │   ├── ipc/            对生成绑定的薄封装（query、execute、settings）
│   │   ├── state/          zustand stores
│   │   ├── i18n/           zh-CN.json, en.json
│   │   └── test/
│   └── src-tauri/
│       ├── tauri.conf.json, capabilities/*.json
│       └── src/
│           ├── main.rs, lib.rs, app_state.rs, commands.rs
│           ├── window/      bar.rs, positioning.rs, backdrop/{mod,dwm,snapshot,composition}.rs
│           ├── hotkey.rs, tray.rs, autostart.rs
│           ├── platform/windows/ icons.rs, shell.rs, uwp.rs, focus.rs, dwm.rs, ocr.rs, capture.rs, clipboard.rs
│           └── telemetry_none.rs  (占位：明确不做遥测)
├── crates/
│   ├── gk-core/        ResultItem、Query、排序、frecency、拼音、匹配（平台无关，重测试）
│   ├── gk-providers/   各 Provider 实现（Windows 相关通过 trait 注入）
│   ├── gk-storage/     配置 + SQLite + 迁移
│   └── gk-plugin-host/ 插件清单解析、权限、生命周期
├── packages/
│   ├── ipc-types/      生成的 TS 类型
│   └── plugin-sdk/     @glaykuku/plugin-sdk（类型 + 运行时桥）
├── plugins/examples/   hello-world、uuid、color-convert、github-search、todo-lite
├── e2e/                playwright（visual/）、tauri-driver（flows/）
└── docs/               从 Glaykuku-Plan 同步
```

## 4. 窗口与背景

### 4.1 Bar 窗口属性

`decorations: false`，`transparent: true`，`alwaysOnTop: true`，`skipTaskbar: true`，`resizable: false`，`shadow: false`（阴影自绘），`focus: true`，`visible: false`（启动隐藏，预热 WebView）。

### 4.2 显示流程（目标 ≤ 50ms）

1. 热键回调 → 记录当前前台窗口 HWND（用于执行后恢复焦点）。
2. 计算鼠标所在显示器工作区 → 设置窗口位置（物理像素，考虑 DPI）。
3. 背景提供者准备背景（快照模式需在显示前截图）。
4. `show()` + `set_focus()`；前端收到 `bar:shown` 事件 → 聚焦输入框、播放唤起动画。
5. 若 `SetForegroundWindow` 失败（前台锁），使用 `AllowSetForegroundWindow` / `AttachThreadInput` 方案（见 `platform/windows/focus.rs`）。

### 4.3 12px 背景策略（ADR-0002）

`trait BackdropProvider { fn prepare(&self, rect) ; fn apply(&self, window); fn supports_live() -> bool }`

| 实现 | 圆角 | 实时模糊 | 说明 |
| :--- | :--- | :--- | :--- |
| `SnapshotBlur`（**v1 默认**） | 12px 抗锯齿 | 否（唤起瞬间快照） | 显示前截取栏后方区域 → GPU/CPU 高斯模糊 → 作为 CSS 背景图；本窗口设 `WDA_EXCLUDEFROMCAPTURE`。即用即走场景下几乎看不出差异 |
| `CompositionHostBackdrop`（v2 目标） | 12px 抗锯齿 | 是 | Win32 Composition：`CreateHostBackdropBrush` + `CompositionRoundedRectangleGeometry` 裁剪，放在 WebView 下层的宿主窗口 |
| `DwmAcrylic`（兜底） | 8px（系统 `DWMWCP_ROUND`） | 是 | `DWMWA_SYSTEMBACKDROP_TYPE`/`window-vibrancy`，系统只支持 8px/4px 圆角，因此仅作兜底 |
| `Solid`（降级） | 12px | — | 透明效果关闭/远程桌面/高对比度 |

### 4.4 透明边距点击

WebView2 的透明区域仍会接收鼠标。v1：前端检测点击落在栏外 → 隐藏（符合「点外面就收起」的预期，但该次点击不会传到底下的窗口）。v2：将投影交给背景宿主窗口绘制，WebView 窗口尺寸缩到与栏完全一致，彻底解决。

## 5. 查询引擎

```mermaid
sequenceDiagram
  participant UI as Bar UI
  participant QE as QueryEngine
  participant P as Providers
  UI->>QE: query(text, seq)
  QE->>QE: 取消 seq-1 的所有任务
  par 并行
    QE->>P: apps.search(q, budget=8ms)
    QE->>P: calc.search(q)
    QE->>P: files.search(q, budget=30ms)
  end
  P-->>QE: 分批结果
  QE->>QE: 合并 + 排序 + 去重
  QE-->>UI: event query:results {seq, items, done}
  UI->>UI: 丢弃 seq 过期的结果
```

- **Provider trait**：`id()`、`triggers()`（前缀关键字，如 `=` 计算、`>` 命令、`f ` 文件、`cb ` 剪贴板、`? ` AI、`t ` 翻译）、`search(query, ctx, cancel) -> Stream<ResultItem>`、`execute(item, action)`。
- **排序分数**：`score = 0.55·匹配分 + 0.30·frecency + 0.10·Provider 优先级 + 0.05·上下文加成`（权重可配置，单测锁定行为）。
- **frecency**：按「查询前缀 → 选择项」记录次数与最近时间，指数衰减（半衰期 14 天），存 SQLite。
- **拼音**：索引时为中文标题预计算 全拼 / 首字母 / 混合 三种键；多音字生成多个候选键。
- **首帧策略**：本地 Provider 结果 ≤ 16ms 先推送；慢 Provider 结果到达后增量合并，**不打乱用户已选中的候选**。

## 6. IPC 契约（核心）

```ts
// packages/ipc-types（由 tauri-specta 生成，示意）
type IconRef = { kind: "file"; path: string } | { kind: "builtin"; name: string } | { kind: "url"; url: string };
interface ResultItem {
  id: string;            // providerId:stableKey
  providerId: string;
  title: string;
  subtitle?: string;
  icon?: IconRef;
  score: number;
  completion?: string;   // 幽灵补全文本
  actions: Action[];     // actions[0] 为主动作
  view?: "inline" | "detached"; // detached：剪贴板/AI/插件等需要大视图
}
interface Action { id: string; title: string; shortcut?: string; dangerous?: boolean }

commands:
  query(text: string, seq: number): void            // 结果通过事件返回
  execute(itemId: string, actionId: string): ExecuteOutcome  // { hide: boolean; restoreFocus: boolean }
  hide_bar(reason: "esc" | "blur" | "executed"): void
  get_settings(): Settings;  set_settings(patch): Settings
  get_profile(): Profile;    set_avatar(path): Profile
events:
  query:results { seq, items: ResultItem[], done: boolean }
  bar:shown { monitorScale, theme }
  bar:hidden
  settings:changed { patch }
```

## 7. 数据与存储

- 位置：`%APPDATA%\Glaykuku\`（配置）、`%LOCALAPPDATA%\Glaykuku\`（缓存/索引/日志）。
- `config.json`：`{ "version": N, ... }`，启动时按版本号逐级迁移，迁移函数必须有单测。
- `data.db`（SQLite, WAL）：表 `frecency`、`clipboard`（+FTS5）、`quicklinks`、`snippets`、`plugin_kv`、`app_index`。
- 剪贴板图片存 `%LOCALAPPDATA%\Glaykuku\clips\`，按哈希去重。
- 日志：`tracing` 滚动文件，保留 7 天，默认 `info`，不得记录剪贴板内容与查询原文（隐私）。

## 8. 插件系统（ADR-0004）

- 插件 = 文件夹：`plugin.json`（id、name、version、features[{code, cmds[keyword|regex|files|img], mode: "inline"|"detached"}], permissions[]）+ 前端资源。
- 运行时：每个插件在独立的隐藏 WebView（或 iframe sandbox）中运行，通过 `window.glaykuku` 桥调用受限 API（`setResults`、`copyText`、`openUrl`、`notify`、`storage.get/set`、`readClipboard`（需权限）……），API 形态参考 uTools 以便迁移。
- 权限在安装时展示并确认；网络、剪贴板、文件系统、Shell 执行均为显式权限。
- 本地插件目录：`%APPDATA%\Glaykuku\plugins\`；开发模式支持热重载。

## 9. 安全

- Tauri capabilities 最小化：Bar 窗口只开放 query/execute/settings 相关命令。
- CSP 严格，禁止远程脚本；插件资源只能来自自身目录。
- Shell 执行类动作（运行命令、删除文件）一律二次确认或需显式开启。
