# CompositionHostBackdrop Technical Spike (M02-14)

Self-contained WinRT / DirectComposition prototype validating live 12px rounded-rectangle desktop backdrop blur without DWM's 8px corner-radius ceiling.

## Questions Evaluated

1. Can `WS_EX_NOREDIRECTIONBITMAP` + `ICompositorDesktopInterop::CreateDesktopWindowTarget` + `Compositor::CreateHostBackdropBrush` + `CompositionRoundedRectangleGeometry(12px)` produce a live 12px-clipped backdrop with native `DropShadow` using `windows 0.62`?
2. Can an owned overlay window (`GW_OWNER = host_hwnd`, representing the transparent WebView2 shell) preserve Z-order above the host window and move atomically with `BeginDeferWindowPos` / `DeferWindowPos` / `EndDeferWindowPos`?
3. What are the one-time creation and per-reposition latency costs on live Windows 11 hardware?

## Reproducing

```powershell
cargo run --manifest-path spikes/composition-backdrop/Cargo.toml
```

## Measured Results (Windows 11, Rust 1.100.1, `windows 0.62.2`)

| Metric | Measured Value | Target / Budget |
| :--- | :--- | :--- |
| `DispatcherQueueController` init | `1.58 ms` (`1,581 µs`) | One-time startup |
| Host + Owned Overlay `CreateWindowExW` | `4.34 ms` (`4,340 µs`) | One-time startup |
| `Compositor` + `HostBackdropBrush` + `12px` clip + `DropShadow` | `4.48 ms` (`4,476 µs`) | One-time startup |
| Owned window Z-order (`GW_OWNER == host_hwnd`) | Verified (`true`) | Mandatory |
| Atomic `DeferWindowPos` sync (100 samples) | `P50 = 0.61 ms`, `P95 = 1.27 ms`, `max = 1.47 ms` | `<= 4 ms` |

## Verdict

**Conditionally Feasible (Recommended for v2 / M12).**

- All WinRT Composition APIs compile and execute cleanly via `windows 0.62` with minimal setup latency (`~10.4 ms` cold, `~1.27 ms` P95 atomic move) and true live 12px GPU backdrop blur.
- **Residual integration work deferred to M12**: full WebView2 HWND re-parenting/ownership synchronization with Tauri's `tao` event loop (`WM_WINDOWPOSCHANGING` / DPI change / focus restoration / multi-monitor `WM_DPICHANGED`), plus Win10 21H2 acrylic tint brush composition via `Windows.UI.Composition` `CompositionEffectBrush` (since raw `CreateHostBackdropBrush` alone provides live desktop sampling without Gaussian blur/tint unless paired with a Win2D/Direct2D GaussianBlur + Tint effect graph).
- **v1 decision**: Retain `SnapshotBlur` (`0.71 ms` blur, exact 6-layer CSS optical glass parity) as the v0.1–v1 default; schedule `CompositionHostBackdrop` production integration in M12.
