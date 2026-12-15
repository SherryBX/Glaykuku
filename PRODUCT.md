# Glaykuku — Product Context

## What Glaykuku Is

Glaykuku is a local-first, Windows-native floating command launcher built with Tauri 2, Rust, and React 19. One global shortcut (`Alt+Space`) summons a serene, single-row frosted-glass bar anywhere on the desktop; a few keystrokes find installed applications, Windows settings, local files, live calculations, or web queries; `Enter` executes and vanishes cleanly back to the user's previous window.

## Target Users

- Windows 10/11 power users, software engineers, designers, and writers who switch between apps, files, calculations, clipboard items, and AI/dev workflows hundreds of times a day.
- People who have tried PowerToys Run, uTools, Flow Launcher, Listary, or Raycast on macOS and want something unmistakably native, quieter, faster, and crafted to the same industrial standard as Linear, Cosmos, and macOS Sequoia/Tahoe.

## Product Principles (Priority Order)

1. **Instantaneous**: Summon to first-focus `<= 50 ms` (target `<= 30 ms`), local search keystroke-to-render `<= 16 ms` (P95 `<= 4 ms` in Release), 120–240 Hz frame pacing with zero WebView2 compositor stutter.
2. **Quiet by Default**: Idle state is strictly a single 680 × 56 px floating bar with a borderless 34 px circular avatar on the far right. Zero default drop-down clutter, zero unread dots, zero banners, zero promotional surfaces.
3. **Architectural Native Craft**: Calibrated matte frosted glass (`14 px` taut bar frame, `12 px` secondary flyouts, `5–8 px` inner controls), restrained monochrome smoked obsidian (dark) and warm alabaster porcelain (light), zero glossy glare or neon borders.
4. **Keyboard-First, Pointer-Effortless**: Full keyboard navigation (`↑↓`, `Tab`, `Ctrl+K`, `Ctrl+1..9`, `Ctrl+,`, `Esc`), IME-safe Chinese/English/mixed/fullwidth input, draggable bar with remembered per-monitor position.
5. **Local-First & Zero Telemetry**: All indexes, frecency scores, and preferences live locally (`%APPDATA%\Glaykuku`, `%LOCALAPPDATA%\Glaykuku`). Secrets stay in Windows Credential Manager. No telemetry, no mandatory account, no administrator privileges required.
6. **Composable & Extensible**: Core stays lean and sub-80 MB idle; Script Commands, `.gkplugin` sandboxed extensions, and local/BYOK MCP AI tools extend capabilities cleanly without bloating startup.

## Surface Modes

| Surface | Mode | Primary Success Criterion |
| :--- | :--- | :--- |
| Floating Command Bar (`index.html`) | **Operate** | Zero-friction sub-second capture, recognition, selection, and execution; interface recedes immediately after action. |
| Secondary Flyouts (`ResultPanel`, `ActionFlyout`, `AvatarMenu`, `DetachedView`) | **Operate** | Instant visual scanning, magnetic keyboard focus feedback, calm shortcut legibility, zero nested-box clutter. |
| Native Settings (`settings.html`) | **Operate** | Effortless configuration with immediate live preview and zero page-load lag or modal friction. |
| Architecture & Plugin Docs (`docs/`) | **Read** | Clear structural reference and fast onboarding for contributors and plugin authors. |

## Non-Goals (v1)

- Cross-platform macOS/Linux runtime (Windows 10 21H2+ / Windows 11 is the sole v1 platform).
- Mandatory cloud account or telemetry pipeline.
- Heavy built-in browser/notes/chat suite inside the core binary.
