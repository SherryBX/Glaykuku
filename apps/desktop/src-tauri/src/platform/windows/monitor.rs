//! Multi-monitor work area and per-monitor DPI queries via Win32 APIs.

use gk_core::geometry::WorkArea;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::platform::{MonitorMetrics, MonitorProvider};

const STANDARD_DPI: f64 = 96.0;

/// Win32 implementation querying the cursor's monitor work area and effective DPI.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsMonitorProvider;

fn query_monitor_for_point(point: POINT) -> Option<MonitorMetrics> {
    // SAFETY: `MonitorFromPoint` is safe with any `POINT` and `MONITOR_DEFAULTTONEAREST`.
    let hmonitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    if hmonitor.is_invalid() {
        tracing::warn!("MonitorFromPoint returned invalid HMONITOR");
        return None;
    }

    let mut info = MONITORINFO {
        cbSize: u32::try_from(std::mem::size_of::<MONITORINFO>()).unwrap_or(40),
        ..Default::default()
    };
    // SAFETY: `hmonitor` is a valid non-null handle and `info.cbSize` is initialized.
    let got_info = unsafe { GetMonitorInfoW(hmonitor, &raw mut info) };
    if !got_info.as_bool() {
        tracing::warn!("GetMonitorInfoW failed");
        return None;
    }

    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    // SAFETY: `hmonitor` is valid and `dpi_x`/`dpi_y` point to writable stack `u32` values.
    let dpi_res =
        unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) };
    let scale = if dpi_res.is_ok() && dpi_x > 0 {
        f64::from(dpi_x) / STANDARD_DPI
    } else {
        1.0
    };

    let rc = info.rcWork;
    Some(MonitorMetrics {
        work_area: WorkArea {
            left: rc.left,
            top: rc.top,
            right: rc.right,
            bottom: rc.bottom,
        },
        scale,
    })
}

impl MonitorProvider for WindowsMonitorProvider {
    fn active_monitor_at_cursor(&self) -> Option<MonitorMetrics> {
        let mut cursor = POINT::default();
        // SAFETY: `GetCursorPos` writes into a valid mutable `POINT` stack struct.
        let got_cursor = unsafe { GetCursorPos(&raw mut cursor) };
        if got_cursor.is_err() {
            tracing::warn!("GetCursorPos failed while resolving active monitor");
            return None;
        }
        query_monitor_for_point(cursor)
    }

    fn monitor_at_point(&self, x: i32, y: i32) -> Option<MonitorMetrics> {
        query_monitor_for_point(POINT { x, y })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_active_monitor_with_valid_dimensions_and_scale() {
        let provider = WindowsMonitorProvider;
        let metrics = provider
            .active_monitor_at_cursor()
            .expect("Windows monitor query should succeed");
        assert!(metrics.work_area.width() > 0);
        assert!(metrics.work_area.height() > 0);
        assert!(metrics.scale >= 0.5 && metrics.scale <= 5.0);
    }
}
