//! Platform abstraction boundary. All OS-specific calls stay behind traits in submodules.

use gk_core::geometry::WorkArea;

#[cfg(windows)]
pub mod windows;

/// Opaque native window handle wrapper (Win32 `HWND` encoded as `isize`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowToken(pub isize);

/// Outcome describing how foreground focus was acquired for the bar window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusAcquisitionPath {
    /// Direct `show()` + `set_focus()` succeeded without Win32 fallback.
    Direct,
    /// Required `AttachThreadInput` + `SetForegroundWindow` + `BringWindowToTop` fallback.
    AttachThreadInputFallback,
    /// Focus could not be claimed (e.g. elevated UIPI foreground process).
    Blocked,
}

/// Resolved display metrics for the active monitor under the cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorMetrics {
    pub work_area: WorkArea,
    pub scale: f64,
}

/// Platform-agnostic query for monitor work area and DPI scale.
pub trait MonitorProvider: Send + Sync {
    /// Returns the active monitor work area and DPI scale factor under the current cursor position.
    fn active_monitor_at_cursor(&self) -> Option<MonitorMetrics>;

    /// Returns the monitor work area and DPI scale factor containing physical point `(x, y)`
    /// (or the nearest monitor if that display was disconnected).
    fn monitor_at_point(&self, _x: i32, _y: i32) -> Option<MonitorMetrics> {
        self.active_monitor_at_cursor()
    }
}

/// Platform-agnostic foreground window capture, restoration, and focus acquisition.
pub trait FocusProvider: Send + Sync {
    /// Captures the current foreground window unless it matches `exclude_own`.
    fn capture_foreground(&self, exclude_own: Option<WindowToken>) -> Option<WindowToken>;

    /// Restores focus to `token` if the window is still valid and not minimized.
    fn restore_foreground(&self, token: WindowToken) -> bool;

    /// Returns `true` if `target` is currently the foreground window.
    fn is_foreground(&self, target: WindowToken) -> bool;

    /// Returns `true` if the current foreground window belongs to the current process.
    fn foreground_belongs_to_current_process(&self) -> bool;

    /// Claims foreground focus for `target`, using Win32 fallback if direct activation failed.
    fn ensure_foreground(&self, target: WindowToken) -> FocusAcquisitionPath;
}

/// Returns the default platform [`MonitorProvider`] implementation.
#[must_use]
pub fn default_monitor_provider() -> Box<dyn MonitorProvider> {
    #[cfg(windows)]
    {
        Box::new(windows::monitor::WindowsMonitorProvider)
    }
    #[cfg(not(windows))]
    {
        Box::new(FallbackMonitorProvider)
    }
}

/// Returns the default platform [`FocusProvider`] implementation.
#[must_use]
pub fn default_focus_provider() -> Box<dyn FocusProvider> {
    #[cfg(windows)]
    {
        Box::new(windows::focus::WindowsFocusProvider)
    }
    #[cfg(not(windows))]
    {
        Box::new(FallbackFocusProvider)
    }
}

/// Extracts an opaque [`WindowToken`] from a Tauri `WebviewWindow`.
#[must_use]
pub fn window_token_of(window: &tauri::WebviewWindow) -> Option<WindowToken> {
    #[cfg(windows)]
    {
        window.hwnd().ok().map(|hwnd| WindowToken(hwnd.0 as isize))
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

#[cfg(not(windows))]
struct FallbackMonitorProvider;

#[cfg(not(windows))]
impl MonitorProvider for FallbackMonitorProvider {
    fn active_monitor_at_cursor(&self) -> Option<MonitorMetrics> {
        Some(MonitorMetrics {
            work_area: WorkArea {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            scale: 1.0,
        })
    }
}

#[cfg(not(windows))]
struct FallbackFocusProvider;

#[cfg(not(windows))]
impl FocusProvider for FallbackFocusProvider {
    fn capture_foreground(&self, _exclude_own: Option<WindowToken>) -> Option<WindowToken> {
        None
    }

    fn restore_foreground(&self, _token: WindowToken) -> bool {
        false
    }

    fn is_foreground(&self, _target: WindowToken) -> bool {
        true
    }

    fn foreground_belongs_to_current_process(&self) -> bool {
        false
    }

    fn ensure_foreground(&self, _target: WindowToken) -> FocusAcquisitionPath {
        FocusAcquisitionPath::Direct
    }
}
