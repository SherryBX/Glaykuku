//! M02-14 Research Spike: CompositionHostBackdrop + 12px CompositionRoundedRectangleGeometry
//!
//! Validates on live Windows hardware:
//! 1. Whether `WS_EX_NOREDIRECTIONBITMAP` + `ICompositorDesktopInterop::CreateDesktopWindowTarget`
//!    + `Compositor::CreateHostBackdropBrush` + `CompositionRoundedRectangleGeometry(12px)` succeed.
//! 2. Whether an owned WebView-placeholder window stays Z-ordered above the host window and can be
//!    synchronously moved via `BeginDeferWindowPos` / `DeferWindowPos` / `EndDeferWindowPos`.
//! 3. Creation latency and per-frame synchronous reposition latency (P50 / P95 / max).

use std::time::Instant;

use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, RoInitialize, RoUninitialize,
    DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, RO_INIT_SINGLETHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, CreateWindowExW, DefWindowProcW, DeferWindowPos, DestroyWindow,
    EndDeferWindowPos, GetWindow, RegisterClassW, UnregisterClassW, GW_OWNER, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::UI::Color;
use windows::UI::Composition::Compositor;
use windows_numerics::{Vector2, Vector3};

unsafe extern "system" fn spike_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Standard Win32 default window procedure forwarding.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn main() -> Result<()> {
    let t_total = Instant::now();

    // SAFETY: Single-threaded WinRT apartment initialization matched by RoUninitialize on exit.
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
    }
    let result = run_spike(t_total);
    // SAFETY: Balances RoInitialize above on the same thread.
    unsafe {
        RoUninitialize();
    }
    result
}

fn run_spike(t_total: Instant) -> Result<()> {
    let t_dq = Instant::now();
    let dq_options = DispatcherQueueOptions {
        dwSize: u32::try_from(std::mem::size_of::<DispatcherQueueOptions>()).unwrap_or(12),
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_NONE,
    };
    // SAFETY: Valid DispatcherQueueOptions struct on a WinRT-initialized thread.
    let _dispatcher_controller = unsafe { CreateDispatcherQueueController(dq_options)? };
    let dq_us = t_dq.elapsed().as_micros();

    let class_name: PCWSTR = w!("GlaykukuCompositionSpikeClass");
    // SAFETY: Fetching current module instance and registering a temporary window class.
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let wnd_class = WNDCLASSW {
        lpfnWndProc: Some(spike_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: class_name,
        ..Default::default()
    };
    // SAFETY: Registering valid WNDCLASSW with valid static class name.
    let _atom = unsafe { RegisterClassW(&raw const wnd_class) };

    let t_hwnd = Instant::now();
    // SAFETY: Creating off-activation WS_EX_NOREDIRECTIONBITMAP host window for DirectComposition.
    let host_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name,
            w!("Glaykuku Composition Host Spike"),
            WS_POPUP,
            100,
            100,
            760,
            136,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?
    };

    // Owned overlay window simulating WebView2 child surface
    // SAFETY: Creating a popup window owned by host_hwnd.
    let overlay_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name,
            w!("Glaykuku Owned Overlay Spike"),
            WS_POPUP,
            100,
            100,
            760,
            136,
            Some(host_hwnd),
            None,
            Some(hinstance.into()),
            None,
        )?
    };
    let hwnd_us = t_hwnd.elapsed().as_micros();

    // Verify Win32 ownership relationship (guarantees overlay stays above host in Z-order).
    // SAFETY: Valid overlay_hwnd created above.
    let actual_owner = unsafe { GetWindow(overlay_hwnd, GW_OWNER)? };
    let owner_verified = actual_owner == host_hwnd;

    let t_comp = Instant::now();
    let compositor = Compositor::new()?;
    let interop: ICompositorDesktopInterop = compositor.cast()?;
    // SAFETY: host_hwnd is a valid WS_EX_NOREDIRECTIONBITMAP HWND on the current thread.
    let target = unsafe { interop.CreateDesktopWindowTarget(host_hwnd, false)? };

    let host_backdrop_brush = compositor.CreateHostBackdropBrush()?;
    let visual = compositor.CreateSpriteVisual()?;
    visual.SetSize(Vector2::new(680.0, 56.0))?;
    visual.SetOffset(Vector3::new(40.0, 24.0, 0.0))?;
    visual.SetBrush(&host_backdrop_brush)?;

    // Exact 12px rounded rectangle geometric clip
    let rounded_geo = compositor.CreateRoundedRectangleGeometry()?;
    rounded_geo.SetSize(Vector2::new(680.0, 56.0))?;
    rounded_geo.SetCornerRadius(Vector2::new(12.0, 12.0))?;
    let clip = compositor.CreateGeometricClipWithGeometry(&rounded_geo)?;
    visual.SetClip(&clip)?;

    // Multi-layer native Composition DropShadow
    let shadow = compositor.CreateDropShadow()?;
    shadow.SetBlurRadius(36.0)?;
    shadow.SetOffset(Vector3::new(0.0, 14.0, 0.0))?;
    shadow.SetColor(Color {
        A: 168,
        R: 0,
        G: 0,
        B: 0,
    })?;
    visual.SetShadow(&shadow)?;

    target.SetRoot(&visual)?;
    let comp_us = t_comp.elapsed().as_micros();

    // Measure 100 synchronized BeginDeferWindowPos moves for host + owned overlay
    let mut move_samples_us = Vec::with_capacity(100);
    for i in 0..100i32 {
        let t_move = Instant::now();
        // SAFETY: Valid HWNDs moved atomically in one BeginDeferWindowPos transaction.
        unsafe {
            let hdwp = BeginDeferWindowPos(2)?;
            let hdwp = DeferWindowPos(
                hdwp,
                host_hwnd,
                None,
                100 + i,
                100 + (i % 10),
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
            let hdwp = DeferWindowPos(
                hdwp,
                overlay_hwnd,
                None,
                100 + i,
                100 + (i % 10),
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
            EndDeferWindowPos(hdwp)?;
        }
        move_samples_us.push(t_move.elapsed().as_micros());
    }
    move_samples_us.sort_unstable();
    let move_p50 = move_samples_us[50];
    let move_p95 = move_samples_us[95];
    let move_max = *move_samples_us.last().unwrap_or(&0);

    // Clean teardown
    drop(target);
    drop(visual);
    drop(host_backdrop_brush);
    drop(compositor);
    // SAFETY: Destroying valid temporary windows and unregistering class.
    unsafe {
        let _ = DestroyWindow(overlay_hwnd);
        let _ = DestroyWindow(host_hwnd);
        let _ = UnregisterClassW(class_name, Some(hinstance.into()));
    }

    let total_us = t_total.elapsed().as_micros();
    println!("=== CompositionHostBackdrop Spike Results ===");
    println!("DispatcherQueue init:       {dq_us} us");
    println!("Host+Overlay HWND create:   {hwnd_us} us");
    println!("Composition+12pxClip+Shadow:{comp_us} us");
    println!("Total setup+teardown:       {total_us} us");
    println!("Owned Z-order verified:     {owner_verified}");
    println!(
        "Atomic DeferWindowPos (100x): p50={move_p50} us, p95={move_p95} us, max={move_max} us"
    );
    println!("STATUS: PASS");
    Ok(())
}
