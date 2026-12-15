# Glaykuku — Design System (`DESIGN.md`)

> Single source of visual truth for Glaykuku's Windows-native floating command bar, secondary flyouts, and native Settings window. All concrete token values live exclusively in [tokens.css](file:///e:/WebstormProject/项目/Glaykuku/apps/desktop/src/design/tokens.css) and are enforced by `scripts/check-no-hardcoded-css.mjs` and `apps/desktop/src/design/tokens.test.ts`.

## 1. Visual World & Aesthetic Direction

**Architectural Smoked Glass & Warm Ceramic Minimalism** — informed by **Linear** (precision hierarchy, whisper-thin surfaces, disciplined monochrome), **Cosmos / Curated** (editorial stillness, generous micro-rhythm, zero decorative chrome), **60fps.design** (GPU-composited magnetic spring selection glide), and **Windows 11 Fluent / macOS Sequoia** (true desktop depth without glossy gimmickry).

- **Dark Mode (Default) — Luminous Smoked Obsidian Glass**: Airy architectural charcoal-obsidian frosted glass (`rgba(24, 26, 34, 0.58)` → `rgba(12, 14, 20, 0.66)` over `saturate(162%) brightness(0.84)` desktop blur), razor-thin `1 px` CNC-milled rim, luminous `1 px` top inner specular lip (`inset 0 1px 0 rgba(255, 255, 255, 0.115)`), crisp pure-white matched glyphs (`#ffffff`) over calm secondary metadata (`rgba(224, 228, 238, 0.76)` unmatched / `rgba(208, 212, 224, 0.74)` subtitles), and de-boxed borderless frosted chips & pills. Zero glossy glare streak, zero noise grain.
- **Light Mode — Airy Frosted Quartz Glass**: Translucent frosted ceramic glass (`rgba(255, 255, 255, 0.74)` → `rgba(244, 246, 252, 0.66)` over `saturate(155%) brightness(1.06)` desktop blur), luminous `1 px` top inner specular lip, calm ink typography (`rgba(16, 17, 22, 0.95)`), sculpted porcelain keycaps with pixel-aligned vector arrow glyphs, and elevated luminous selection pill (zero harsh solid-black button blocks).
- **Borderless Iconography & Geometric Emblem**:
  - Far-right `34 px` circular avatar uses a bespoke geometric orbital-aperture + diamond-prism brand mark as fallback and carries **strictly zero outer border, zero ring, zero shadow, zero status dot**.
  - Native Windows app icons (`gk-icon://`) float borderlessly (`.tileImage`) without redundant rounded-square cages; builtin monochrome vector glyphs sit inside subtle borderless tonal medallions.

## 2. Geometry & Spatial Rhythm

| Token | Value | Purpose |
| :--- | :--- | :--- |
| `--gk-bar-width` / `--gk-bar-height` | `680px` × `56px` | Floating single-row command bar |
| `--gk-bar-radius` | `14px` | Taut architectural bar corner radius |
| `--gk-flyout-radius` | `12px` | Result panel, action flyout, avatar menu, settings cards |
| `--gk-chip-radius` / `--gk-panel-row-radius` | `8px` | Inline result chip & magnetic row highlight pill |
| `--gk-control-radius` | `5px` | Split sculptural keycaps (`KeycapGroup`: `[Ctrl] [↵]`, `[↑] [↓]`, `[Ctrl] [K]`) & inner controls |
| `--gk-avatar-size` | `34px` | Borderless circular avatar |
| `--gk-panel-row-height` | `46px` | Swiss single-baseline horizontal panel row rhythm (max 8 visible rows) |
| `--gk-flyout-offset` | `8px` | Breathing gap between bar and floating panel |

## 3. Typography & Hierarchy

- **Family**: `Segoe UI Variable Display` (bar input & settings headings) + `Segoe UI Variable Text` (titles & UI controls) + `Segoe UI Variable Small` (subtitles, keycaps, footer hints), falling back cleanly to `Segoe UI` / `Microsoft YaHei UI` / `PingFang SC`.
- **Optical Clarity**:
  - Input: `16.5px`, `400` weight, `-0.016em` tracking, `font-optical-sizing: auto`, kerning & ligatures enabled.
  - Result Title & Single-Baseline Metadata: `13.5px`, `500` weight (`--gk-text-chip-title`), matched substrings `600` weight at full luminance (`--gk-match-color`), unmatched substrings softly receded (`0.76` alpha dark / `0.70` alpha light), with quiet `11.5px` inline subtitle (`0.74` alpha dark / `0.76` alpha light) sharing the same horizontal baseline inside `ResultPanel` — zero vertical double-line stacking clutter and verified `>= 4.5:1` WCAG 2.1 AA across all frosted surfaces.
  - Split Keycaps & Tabular Counters: Shared `KeycapGroup` renders individual `20px` sculpted keycaps separated by `4px` (`[↑] [↓]` via pixel-aligned `10px` geometric SVG arrows, `[Ctrl] [K]`, `[Ctrl] [↵]`, `[Ctrl] [,]`); `11px` `500` weight, `font-variant-numeric: tabular-nums`.
  - Contextual Trigger Pills & Native Settings Stage: Prefix triggers (`?`→网页, `=`→计算, `>`→命令, `f `→文件) surface a quiet frosted pill only when active; native Settings includes a live interactive material/mode preview stage and click-to-record hotkey capture (`Esc` cancels).

## 4. Material Layers & Performance Discipline

Each glass surface (`BarShell`, `ResultPanel`, `ActionFlyout`, `AvatarMenu`, `DetachedView`) uses a strict 4-layer GPU-friendly stack inside `overflow: hidden; isolation: isolate;`:
1. `z-index: 0` — Pixel-aligned desktop blurred snapshot (`gk-backdrop://`) with `[data-has-snapshot='true']` disabling redundant CSS `backdrop-filter` for locked 120–240 fps compositor performance.
2. `z-index: 1` — Vertical ambient glass tint gradient + `1 px` top inner rim lip (`--gk-inner-highlight`).
3. `z-index: 4` — `1 px` precision edge frame via `mask-composite: exclude` (`--gk-rim` / `--gk-rim-focus` on focus).
4. `z-index: 5` — Interactive content (with sliding magnetic selection layer at `z-index: 0` inside the list and row content above at `z-index: 1`).

All 4 OS degradation modes remain first-class: `SnapshotBlur` (default), `DwmAcrylic` (fallback), `Solid` (reduced transparency / RDP / battery saver), and `HighContrast` (`forced-colors: active` / `prefers-contrast: more`).

## 5. Motion Choreography (60fps.design Physics)

- Animate **only** GPU-composited `transform` and `opacity` (zero animated `filter: blur`, zero layout properties).
- **Show**: `130ms` `cubic-bezier(0.19, 1, 0.22, 1)` crisp exponential ease-out lift (`5px`) + micro-scale (`0.985 -> 1`).
- **Hide**: `70ms` `cubic-bezier(0.4, 0, 1, 1)` crisp recede (`1 -> 0.988`).
- **Magnetic Selection Glide**: Active highlight indicator in `ResultPanel` glides smoothly across rows via `translate3d(0, calc(offset * rowHeight), 0)` in `130ms` `cubic-bezier(0.19, 1, 0.22, 1)` with zero overshoot.
- **Reduced Motion**: Both `@media (prefers-reduced-motion: reduce)` and `[data-reduced-motion='true']` disable all animations and transitions immediately.

## 6. Hard Design Guardrails

- Zero hardcoded hex/rgba/px values outside `apps/desktop/src/design/tokens.css`.
- Zero one-sided accent bars on rounded boxes, zero gradient text, zero eyebrow kickers above headings, zero noise/grain SVG filters, zero nested double-bordered card clutter.
- Body and placeholder text contrast strictly `>= 4.5:1` across dark and light modes.
