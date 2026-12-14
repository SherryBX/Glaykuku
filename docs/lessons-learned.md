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
