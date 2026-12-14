# Development Setup Guide

This guide walks through setting up a local Windows development environment for **Glaykuku** from a clean checkout.

## Prerequisites

Install the following tools on **Windows 10 (21H2+)** or **Windows 11**:

1. **Node.js 22 LTS or newer** — version hint tracked in [`.nvmrc`](../.nvmrc) (`engines.node >= 22.0.0`).
2. **pnpm 11+** — pinned via `packageManager` in [`package.json`](../package.json).
3. **Rust Toolchain (`rustup`)** — pinned in [`rust-toolchain.toml`](../rust-toolchain.toml) with `rustfmt` and `clippy` components installed automatically.
4. **Visual Studio Build Tools 2022** — install the **Desktop development with C++** workload (MSVC v143 toolset + Windows 10/11 SDK).
5. **Microsoft Edge WebView2 Runtime** — pre-installed on Windows 11; available from Microsoft's Evergreen Standalone Installer on Windows 10.

## First-Time Setup

```powershell
git clone https://github.com/SherryBX/Glaykuku.git
cd Glaykuku
pnpm install
```

`pnpm install` installs workspace dependencies and automatically registers local Git hooks via `lefthook` (`pre-commit` formatting/linting and `commit-msg` Conventional Commits validation).

## Common Commands

| Command | Purpose |
| :--- | :--- |
| `pnpm dev` | Launch the Vite dev server and Tauri 2 desktop application |
| `pnpm build` | Build the optimized Tauri desktop executable (`--no-bundle`) |
| `pnpm lint` | Run ESLint (`strictTypeChecked`) and Prettier checks across the workspace |
| `pnpm format` | Format all JS/TS/CSS/JSON files with Prettier |
| `pnpm typecheck` | Type-check all TypeScript workspace packages (`strict`, `exactOptionalPropertyTypes`) |
| `pnpm test` | Run frontend unit tests (Vitest + Testing Library + happy-dom) |
| `pnpm check` | Run `lint`, `typecheck`, and `test` in sequence |
| `pnpm gen:ipc` | Regenerate TypeScript IPC bindings (`packages/ipc-types/src/bindings.ts`) from Rust |
| `cargo fmt --all -- --check` | Check Rust formatting across all workspace crates |
| `cargo clippy --workspace --all-targets -- -D warnings` | Run strict Clippy lints across all Rust targets |
| `cargo test --workspace` | Run all Rust unit and integration tests |

## Workspace Directory Guide

```text
Glaykuku/
├── apps/desktop/
│   ├── src/
│   │   ├── bar/         # Floating bar UI components
│   │   ├── settings/    # On-demand settings window UI
│   │   ├── design/      # CSS custom properties (tokens.css) and motion/material assets
│   │   ├── ipc/         # Typed wrappers around generated @glaykuku/ipc-types bindings
│   │   ├── state/       # Zustand stores
│   │   ├── i18n/        # zh-CN and en message catalogs
│   │   └── test/        # Vitest unit/component test suites
│   └── src-tauri/       # Tauri 2 Rust host, IPC commands, logging, Windows platform wrappers
├── crates/
│   ├── gk-core/         # Platform-independent domain primitives, matching, ranking, privacy
│   ├── gk-providers/    # Provider traits and built-in search providers
│   ├── gk-storage/      # Versioned configuration and SQLite storage
│   └── gk-plugin-host/  # Plugin manifest parsing, permissions, and runtime host
├── packages/
│   ├── ipc-types/       # Auto-generated TypeScript IPC bindings (@glaykuku/ipc-types)
│   └── plugin-sdk/      # Public SDK types and runtime bridge (@glaykuku/plugin-sdk)
├── plugins/examples/    # Official example plugins
├── e2e/                 # Playwright visual regression and tauri-driver E2E suites
└── docs/                # Vision, pixel design spec, architecture, quality bar, ADRs
```

## Debugging

### WebView2 DevTools

In debug builds (`pnpm dev` or `tauri build --debug`), focus the Glaykuku window and press `Ctrl+Shift+I` (or right-click → **Inspect**) to open Microsoft Edge WebView2 DevTools.

### Structured Backend Logs

Backend logs use `tracing` with daily rotation stored under:

```text
%LOCALAPPDATA%\Glaykuku\logs\glaykuku.log.YYYY-MM-DD
```

- Log retention is **7 days** (older files are purged automatically at startup).
- Override log verbosity using the `GK_LOG` environment variable:

```powershell
$env:GK_LOG = "debug"
pnpm dev
```

- Uncaught frontend `window.onerror` and `unhandledrejection` errors are forwarded via `log_frontend_error` (rate-limited to 20 reports/minute).
- **Privacy rule**: never log raw user search queries or clipboard contents; wrap sensitive strings with `gk_core::redact()`.

## Troubleshooting

### Missing MSVC Linker (`link.exe not found`)

Install **Visual Studio Build Tools 2022** with the **Desktop development with C++** workload and restart your terminal so the MSVC environment is available.

### Missing WebView2 Runtime

On Windows 10 systems where WebView2 is absent, download and install the **Microsoft Edge WebView2 Evergreen Standalone Installer** (x64).

### Vite Dev Port `1420` Already in Use

`vite.config.ts` sets `strictPort: true` on port `1420` so Tauri's `devUrl` always binds deterministically. Check and terminate the conflicting process:

```powershell
Get-NetTCPConnection -LocalPort 1420 -ErrorAction SilentlyContinue | Select-Object OwningProcess
```

### Out-of-Date IPC Bindings in CI

Whenever you modify Rust `#[tauri::command]` signatures or `tauri_specta::Event` structs, regenerate and commit the TypeScript bindings:

```powershell
pnpm gen:ipc
```

### pnpm Ignored Build Scripts

Approved native build scripts (`esbuild`, `lefthook`) are explicitly declared under `allowBuilds` in `pnpm-workspace.yaml`. If adding a new package that requires postinstall scripts, approve it explicitly with `pnpm approve-builds <pkg>` and commit the updated `pnpm-workspace.yaml`.
