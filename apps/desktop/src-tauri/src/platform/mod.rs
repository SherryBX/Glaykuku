//! Platform abstraction boundary. All OS-specific calls stay behind traits in submodules.

use gk_core::geometry::WorkArea;

#[cfg(windows)]
pub mod windows;

/// Resolved display metrics for the active monitor under the cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorMetrics {
    pub work_area: WorkArea,
    pub scale: f64,
}

/// Platform-agnostic query for the monitor containing the mouse cursor.
pub trait MonitorProvider: Send + Sync {
    /// Returns the active monitor work area and DPI scale factor under the current cursor position.
    fn active_monitor_at_cursor(&self) -> Option<MonitorMetrics>;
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
