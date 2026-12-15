# Glaykuku — Frontier System & Product Architecture Plan (v0.2 → v1.0)

> Strategic engineering blueprint evolving Glaykuku from its verified v0.1 prototype (M00–M03 + real Windows app/settings/file/calc/web providers + native Settings window) into a category-defining Windows command OS.

---

## 1. Current Baseline Assessment (What Is Already Built & Proven)

As of **v0.1 (`4df1cf0`)**, Glaykuku has already surpassed the original M00–M03 prototype scope:

| Layer | Shipped & Verified Today | Key Measured Metrics |
| :--- | :--- | :--- |
| **Window Shell (`src-tauri/src/window`)** | Frameless transparent WebView2 bar, global `Alt+Space` / `Alt+Q`, multi-monitor DPI positioning, dragged position persistence, blur/Esc hide & foreground HWND focus restore, per-user autostart, tray icon with `TaskbarCreated` recovery, non-blocking async native Settings window | Show `~18–39 ms`; Settings open `~220 ms`, `Responding=True` |
| **Material & UI (`apps/desktop/src`)** | Token-governed smoked obsidian & warm porcelain glass, continuous bar+panel `SnapshotBlur` (`2-pass` fast box blur), zero-stutter fixed-HWND Panel Mode, async `gk-icon://` protocol, full IME safety + self-healing composition recovery | 120–240 Hz zero-stutter compositor; 100% token check; 0 hardcoded CSS |
| **Query & Search Engine (`crates/gk-core`)** | Concurrent cancellable `QueryEngine`, `CompiledSearchQuery` (bitmask pre-filter + case-insensitive `nucleo-matcher` + polyphone Pinyin + fullwidth/IME apostrophe normalization + 1-edit Damerau-Levenshtein typo rescue), SQLite WAL `FrecencyStore`, deterministic `merge_and_sort` | `~0.5–1.5 ms` local search on 500+ apps; 50/50 golden ranking cases |
| **Real Local Providers (`crates/gk-providers`)** | 6-source Windows app scanner (`Taskbar`, `Start Menu`, `Desktop`, `%LOCALAPPDATA%\Programs`, `FOLDERID_AppsFolder`, `App Paths` & `Uninstall` Registry) with canonical `.exe` dedupe, 45+ Windows 11 `ms-settings:` commands, `SmartCalculatorProvider`, `LocalFilesProvider`, `WebQuickProvider` (`?` / `？` + direct URL) | 500+ native Windows apps indexed; QQ / WeChat / bilingual aliases verified |

---

## 2. Six Frontier Architectural Pillars (Next-Gen Upgrade Over Original M04–M14)

Rather than shipping a static list of disconnected features, v0.2–v1.0 organizes all remaining work around **six cohesive architectural pillars**:

```mermaid
flowchart TB
  subgraph Shell["1 · Native Compositor & Spatial Shell"]
    S1["Live WinRT CompositionHostBackdrop (14px/12px real-time blur)"]
    S2["Click-Through Native Backdrop Host Window"]
    S3["60-240fps Magnetic Motion & Adaptive Surface"]
  end

  subgraph Graph["2 · Zero-Latency Local OS Knowledge Graph"]
    G1["Incremental App Index (SQLite + FS Watcher)"]
    G2["Everything IPC + USN Journal Instant File Search"]
    G3["Live Window & Browser Tab Switcher"]
    G4["Foreground Context Affinity Engine"]
  end

  subgraph Flow["3 · Composable Action & Capture Pipeline"]
    F1["Smart Clipboard History (SQLite FTS5 + Dedup Image Store)"]
    F2["Selection-Aware Quick Actions (Capture -> Transform -> Paste Back)"]
    F3["Instant Micro-Tools (Calc/Units/FX/Color/JSON/Window Snap/Snippets)"]
  end

  subgraph AI["4 · Local-First AI & Native MCP Command Hub"]
    A1["Dual Backend: Local Ollama/llama.cpp + BYOK OpenAI/Anthropic/Gemini"]
    A2["Native MCP Client (Stdio/HTTP Local Tool Servers + Confirm Gate)"]
    A3["Inline Streaming Answer Card & Context-Injected Prompts"]
  end

  subgraph Ext["5 · Dual-Tier Extension Ecosystem"]
    E1["Tier 1: Zero-Build Script Commands (PS1/Py/Node/Bat + Frontmatter)"]
    E2["Tier 2: Sandboxed .gkplugin Extensions (@glaykuku/plugin-sdk + Perms)"]
    E3["Local Registry + Curated Git-Backed Catalog"]
  end

  subgraph Spine["6 · Hardening, Accessibility & Release Engineering"]
    H1["Strict Latency/RAM/Leak Budgets + Crash Guard"]
    H2["Windows UIA / Narrator / High-Contrast Certification"]
    H3["NSIS Per-User + Winget/Scoop + Signed Delta Auto-Updater"]
  end

  Shell --> Graph --> Flow
  Graph --> AI
  Flow --> Ext
  AI --> Spine
  Ext --> Spine
```

---

## 3. Phased Delivery Roadmap (v0.2 → v1.0)

### Phase 1 · v0.2 — Daily-Driver Mastery (`M04` + `M05` Completion)
*Goal: Unbeatable daily speed for launching apps, switching live windows, system actions, and micro-tools.*

- **`M04` Production App & Window Engine**:
  - Persist discovered app metadata & icon hashes in SQLite `app_index` (`gk-storage`) for `< 15 ms` cold-start readiness (zero 1.5 s warmup gap after boot).
  - Incremental filesystem/registry refresh via `ReadDirectoryChangesW` on Start Menu & Desktop folders + explicit manual refresh.
  - **Live Window Switcher (`w ` trigger + global high-recency boost)**: enumerate active top-level Windows HWNDs (`EnumWindows` + `DwmGetWindowAttribute` cloaked filter) so Glaykuku jumps straight to an already-open window instead of spawning duplicates.
  - Complete custom icon fallback for UWP/MSIX `shell:AppsFolder` apps via `IShellItemImageFactory::GetImage`.
- **`M05` Instant Micro-Tools & Quicklinks**:
  - Expand `SmartCalculatorProvider`: currency rates (cached local snapshot with optional manual refresh), Unix timestamps (`ts 1734240000` / `now`), date arithmetic (`+14d`), CSS/color conversion (`#60cdff -> rgb/oklch`), percentage & variable chaining.
  - **Quicklinks & Custom Search Templates**: user-defined parameterized URLs (`gh {query}`, `mdn {query}`, `npm {query}`, `bilibili {query}`) editable in Settings, plus direct local path navigation (`C:\...`, `E:\...`, `~`).
  - **Window Management Commands (`>` / global)**: Left Half, Right Half, Center 80%, Maximize, Next Monitor via Win32 `SetWindowPos` + monitor work-area awareness.

### Phase 2 · v0.3 — Instant Files, Smart Clipboard & Profile/Settings (`M06` + `M07` + `M08`)
*Goal: Sub-30ms file recall across millions of files, rock-solid clipboard memory, and full personalization.*

- **`M06` Hyper-Fast File Search**:
  - Native **Everything IPC / SDK bridge** (`platform/windows/everything.rs`) when Everything is running (`<= 15 ms` across millions of NTFS files), seamlessly falling back to Glaykuku's built-in incremental index (`LocalFilesProvider` backed by SQLite + `ReadDirectoryChangesW`).
  - Rich query filter syntax: `ext:pdf`, `in:downloads`, `size:>10mb`, `modified:today`, with inline metadata preview (size, modified time, parent folder, quick actions: Open, Reveal, Copy Path, Open in Terminal).
- **`M07` Smart Clipboard History**:
  - Native Win32 `AddClipboardFormatListener` on the existing message window capturing text, HTML, images (content-hashed PNG in `%LOCALAPPDATA%\Glaykuku\clips\`), and file drop lists.
  - SQLite **FTS5** full-text search, semantic preview chips (color swatches for hex/rgb, domain pills for URLs, dimensions for images), pin/favorite items, automatic exclusion list for password managers (`KeePass`, `1Password`, `Bitwarden`, `Windows Security`) + `CF_CLIPBOARD_VIEWER_IGNORE`, and one-Enter **paste directly back into previous foreground HWND** (`SendInput Ctrl+V` after focus restore).
  - Keyboard-first `DetachedView` split layout (left searchable list, right rich preview pane).
- **`M08` Personalization & Settings Expansion**:
  - Interactive hotkey recorder (press-to-capture with conflict detection), custom avatar picker & circular cropper, provider enable/disable + custom trigger editor, Quicklinks manager, and full `zh-CN` / `en` parity.

### Phase 3 · v0.5 — Dual-Tier Extensions & Power Utilities (`M09` + `M10`)
*Goal: Empower users to automate any workflow in minutes while keeping core binary pristine.*

- **`M09` Dual-Tier Extension Platform**:
  - **Tier 1 · Script Commands**: Drop any `.ps1`, `.py`, `.mjs`, `.bat`, or executable into `%APPDATA%\Glaykuku\scripts\` with header metadata (`# @gk.title`, `# @gk.trigger`, `# @gk.mode inline|clipboard|silent`). Zero build step, instant hot-discovery.
  - **Tier 2 · `.gkplugin` Sandboxed Extensions**: Typed `plugin.json` manifest (explicit capability grants: `clipboard`, `fs.read`, `network`, `shell`), `@glaykuku/plugin-sdk`, isolated WebView/iframe runtime with `window.glaykuku` bridge (ergonomically familiar to uTools/Raycast developers), dev hot-reload, and 5 flagship example plugins (`UUID/ULID`, `JSON/JWT Inspector`, `Color Picker & Palette`, `GitHub Repo Jump`, `Local Todo`).
- **`M10` Native Power Utilities**:
  - **Windows Native OCR** (`Windows.Media.Ocr` WinRT API — 100% offline, zero model downloads!) + screen region capture (`Alt+Shift+O` or `> ocr`) copying extracted Chinese/English text directly to clipboard.
  - **Eyedropper Color Picker** (`> color`) sampling screen pixels with live loupe & copying Hex / RGB / OKLCH.
  - **Text Snippets / Expander** (`snippets` table in SQLite, dynamic placeholders `{date}`, `{clipboard}`, `{cursor}`) & **Selection-Triggered Quick Actions** (capture active selection before bar show to translate, format JSON, hash, or send to AI).

### Phase 4 · v0.7 — Local-First AI & Native MCP Command Hub (`M11`)
*Goal: Turn Glaykuku into a 50ms local-first AI & MCP action surface — private by default, zero SaaS lock-in.*

- **Unified Model Router (`crates/gk-ai`)**:
  - Zero-config auto-detection for local **Ollama / LM Studio / llama.cpp** (`localhost:11434`) plus BYOK OpenAI / Anthropic / Gemini-compatible providers with API keys stored strictly in Windows Credential Manager (`keyring`).
  - Streaming SSE responses directly into an inline expandable answer card (markdown + code copy + token/cost display), never blocking local app search.
- **Native MCP (Model Context Protocol) Client**:
  - Register local stdio/HTTP MCP servers in Settings; expose MCP tools as slash/trigger commands (`@github`, `@obsidian`, `@linear`) with explicit human-in-the-loop confirmation cards before any write/shell/external action executes.
- **Reusable Prompt Templates & Selection Workflows**:
  - One-keystroke actions on currently selected text (Summarize, Translate EN↔ZH, Fix Grammar, Explain Code, Extract JSON) with optional direct paste-back.

### Phase 5 · v1.0 — True Composition Material, Hardening & Distribution (`M12` + `M13` + `M14`)
*Goal: Ship an ultra-stable, accessible, self-updating flagship Windows product.*

- **`M12` Native Compositor Material v2 & Hardening**:
  - Promote `CompositionHostBackdrop` (`WS_EX_NOREDIRECTIONBITMAP` + `CreateHostBackdropBrush` + `CompositionRoundedRectangleGeometry` on an owned native backdrop HWND) to default on Windows 11 22H2+, achieving **real-time live blur** at exact `14px`/`12px` corners AND **true outer shadow click-through** (solving architecture §4.4 completely), with `SnapshotBlur` retained as seamless fallback.
  - Memory & stability certification: idle RAM `<= 65 MB`, cold boot to tray `<= 350 ms`, 7-day soak test with zero GDI/HANDLE leaks, full Windows Narrator / UIA tree verification, fuzz tests on query/pinyin/calc/manifest parsers, strict offline/privacy audit.
- **`M13` Packaging, Signing & Release Pipeline**:
  - Per-user NSIS installer + portable ZIP + `winget` / `Scoop` manifests + signed Tauri delta auto-updater (`tauri-plugin-updater`) with staged release channels (`stable` / `beta`).
- **`M14` Documentation & Community**:
  - Public documentation site, 30-minute plugin & Script Command quickstart, starter template repository, and community plugin catalog PR workflow.

---

## 4. Architecture Guardrails & Quality Budgets

| Budget / Invariant | Target (v1.0) | Enforcement Mechanism |
| :--- | :--- | :--- |
| Bar summon → input focused (P95) | `<= 35 ms` (hard ceiling `50 ms`) | `MetricsStore` telemetry + E2E timing gate |
| Local query keystroke → paint (P95) | `<= 12 ms` (hard ceiling `16 ms`) | `criterion` benchmarks + Playwright perf test |
| Everything file search (P95) | `<= 25 ms` (hard ceiling `30 ms`) | Provider tier budget + integration benchmark |
| Idle resident memory (tray) | `<= 65 MB` (hard ceiling `80 MB`) | Automated Windows Working Set check |
| Zero UI-thread blocking | `0` sync `WebviewWindow` / disk I/O calls on Win32 UI thread | `async` Tauri commands + `spawn_blocking` audit |
| Design token discipline | `0` hardcoded colors/radii/px outside `tokens.css` | `scripts/check-no-hardcoded-css.mjs` in CI |
| Security & Privacy | `0` telemetry bytes; `0` plaintext secrets on disk | `telemetry_none.rs` + `keyring` + capability audit |
