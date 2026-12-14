# Glaykuku

A lightweight, Windows-native floating command launcher designed for instant recall, minimal visual footprint, and keyboard-first productivity.

## Overview

Glaykuku delivers a single-row, 12px rounded acrylic floating bar on Windows 10 (21H2+) and Windows 11. Built on **Tauri 2**, **Rust**, and **React 19 / TypeScript**, it combines sub-50ms invocation latency, IME-safe input handling, fuzzy and Pinyin search, and a local-first architecture with zero telemetry.

### Key Characteristics

- **Instant & Quiet**: Single-row floating bar (`680 × 56 px`, `12px` corner radius) with no default expanded list in idle state and a clean 34px borderless avatar on the right.
- **Native Windows Experience**: Windows 11 Fluent geometry, system theme and accent awareness, DPI-aware multi-monitor positioning, and global hotkey invocation (`Alt+Space`, fallback `Alt+Q`).
- **Local-First & Private**: Zero telemetry, per-user installation without administrator privileges, local SQLite storage, and Windows Credential Manager integration for secrets.
- **Extensible Architecture**: Modular Rust workspace (`gk-core`, `gk-providers`, `gk-storage`, `gk-plugin-host`) paired with a strict TypeScript frontend and generated IPC contracts.

## Repository Layout

```text
glaykuku/
├── apps/desktop/        # Tauri 2 desktop shell + React 19 / Vite UI
├── crates/              # Rust workspace crates (core, providers, storage, plugin-host)
├── packages/            # Shared TypeScript packages (ipc-types, plugin-sdk)
├── plugins/examples/    # Official example plugins
├── e2e/                 # Playwright visual regression & WebDriver E2E suites
└── docs/                # Vision, design specification, architecture, quality bar, ADRs
```

See [docs/02-architecture.md](docs/02-architecture.md) for the full system architecture.

## Quick Start

### Prerequisites

- **OS**: Windows 10 (21H2+) or Windows 11
- **Node.js**: v22 LTS or newer
- **pnpm**: v11+
- **Rust**: Stable toolchain (`rustfmt`, `clippy`)
- **Build Tools**: Visual Studio Build Tools ("Desktop development with C++")
- **Runtime**: Microsoft Edge WebView2 Runtime

### Development

```bash
pnpm install
pnpm dev
```

### Verification

```bash
pnpm check
pnpm test:e2e
pnpm test:visual
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

> For full prerequisites, debugging instructions, keyboard shortcuts, and troubleshooting, see [docs/dev-setup.md](docs/dev-setup.md), [docs/shortcuts.md](docs/shortcuts.md), and [docs/lessons-learned.md](docs/lessons-learned.md).

## License

Licensed under the [MIT License](LICENSE).
