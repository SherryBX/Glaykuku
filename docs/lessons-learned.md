# Lessons Learned

Engineering pitfalls, platform quirks, and reusable fixes captured at milestone closeouts.

## M00 · Engineering Bootstrap (2026-12-14)

- **pnpm 11 build script policy**: pnpm 11 renamed `onlyBuiltDependencies` to `allowBuilds` in `pnpm-workspace.yaml`. Native postinstall packages (`esbuild`, `lefthook`) must be explicitly approved via `pnpm approve-builds <pkg>` so CI `--frozen-lockfile` succeeds non-interactively.
- **Tauri 2.13 + Rust MSRV & `tauri-specta 2.0.0-rc.30`**: Tauri 2.13 requires Rust >= 1.92 (pinned to `1.100.1` in `rust-toolchain.toml`). With `tauri-specta =2.0.0-rc.30` + `specta =2.0.0-rc.29` + `specta-typescript =0.0.16`, `collect_commands!` reads Tauri 2.13 command metadata directly—`#[specta::specta]` is no longer required, `mount_events(app)` returns a `Result` (`?`), and unit returns `Result<(), AppError>` map to `Promise<null>` in TypeScript.
- **Rust 1.100 manifest unused-dependency lints**: Cargo 1.100 warns on both crate-level and workspace-level unused dependencies by default; declare only actively used crates in `[workspace.dependencies]` and member manifests to keep builds warning-free.
- **Vitest DOM cleanup without `globals: true`**: Register `afterEach(() => cleanup())` explicitly in `apps/desktop/src/test/setup.ts` so `@testing-library/react` unmounts between tests.
- **GitHub Actions Windows CI**: `dtolnay/rust-toolchain@master` requires an explicit `toolchain:` input (`1.100.1`), and setting `LEFTHOOK: 0` avoids hook setup noise during `pnpm install --frozen-lockfile`.

## M01 · Window Shell (2026-12-14)

- **Win32 broadcast message loop lifecycle**: Hidden broadcast windows receiving `WM_POWERBROADCAST`, `WM_DISPLAYCHANGE`, and `WM_SETTINGCHANGE` must be top-level (`WS_OVERLAPPED` + `WS_EX_TOOLWINDOW`, not `HWND_MESSAGE`). Always synchronize startup via an `mpsc::sync_channel` until `CreateWindowExW` completes and terminate with both `PostMessageW(WM_CLOSE)` and `PostThreadMessageW(WM_QUIT)` so `stop()` never races `GetMessageW`.
- **`windows 0.62` type locations**: `BOOL` lives under `windows::core::BOOL` rather than `windows::Win32::Foundation::BOOL`.
- **Tauri 2 tray `TaskbarCreated` support**: Verified in `tray-icon 0.27.0` that Windows `RegisterWindowMessageA("TaskbarCreated")` and UIPI message filter allowlist are already built in.
- **Playwright Edge E2E on Windows**: Configuring `channel: 'msedge'` executes against the pre-installed Microsoft Edge (same Chromium/WebView2 rendering engine) both locally and on GitHub Actions `windows-latest` without downloading separate Chromium binaries.

## M02 · Visual System & Material (2026-12-14)

- **CSS glass layer stacking over snapshot backdrops**: In an `isolation: isolate` stacking context, the parent element's own `background` paints underneath all children (even `z-index: 0`). Rendering `var(--gk-tint)` on a dedicated `.gk-material-tint` layer (`z-index: 1`) above `.gk-material-snapshot` (`z-index: 0`) ensures identical 6-layer optical glass composition for both live `gk-backdrop://` snapshots and CSS `backdrop-filter`.
- **12px rounded corner anti-aliasing across fractional DPIs**: Relying on `.bar`'s single outer `border-radius: var(--gk-bar-radius); overflow: hidden;` clip instead of duplicating `border-radius` on interior child layers prevents double-AA corner seams across 100%, 125%, 150%, 175%, and 200% Windows DPI scales.
- **WCAG >= 4.5:1 text contrast over bright wallpapers**: Bright sapphire-cobalt wallpaper regions easily pull translucent placeholder text below 4.5:1 unless `--gk-tint` carries a protective scrim (`rgba(15, 23, 42, 0.38–0.64)`) and `--gk-text-placeholder` uses >= 0.84 alpha (dark) / >= 0.72 alpha (light); verified 6.01:1–8.42:1 via pixel-level Visual QA subagent audit.
- **React callback-ref stability with animated hide timers**: Default object parameters (`callbacks = {}`) inside `useEffect` dependency arrays tear down listeners and cancel in-flight exit animations on every state-driven re-render. Store hook callbacks in a `useRef` so exit animation handles survive phase transitions cleanly.
- **WinRT `CompositionHostBackdrop` spike (`windows 0.62`)**: `WS_EX_NOREDIRECTIONBITMAP` + `ICompositorDesktopInterop` + `CreateHostBackdropBrush` + `CompositionRoundedRectangleGeometry(12px)` + `DropShadow` + owned-window `BeginDeferWindowPos` works reliably on Windows 11 (`~10.4 ms` one-time setup, `1.27 ms` P95 atomic move), while `SnapshotBlur` (`0.71 ms` blur for 800×200) remains the simplest zero-risk v0.1–v1 default until M12 adds a full DirectComposition blur+tint effect graph.
