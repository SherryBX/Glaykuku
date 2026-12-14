//! DWM Acrylic fallback backdrop provider (Windows 11 22H2+ transient backdrop + 8px round corners).

use gk_core::geometry::PhysicalRect;

use crate::window::backdrop::{BackdropFrame, BackdropKind, BackdropProvider};

/// Fallback [`BackdropProvider`] delegating blur and drop shadow to Windows DWM.
#[derive(Debug, Default, Clone, Copy)]
pub struct DwmBackdropProvider;

impl BackdropProvider for DwmBackdropProvider {
    fn kind(&self) -> BackdropKind {
        BackdropKind::Dwm
    }

    fn prepare(&self, _bar_rect_physical: PhysicalRect) -> anyhow::Result<BackdropFrame> {
        Ok(BackdropFrame::None)
    }

    fn supports_live(&self) -> bool {
        true
    }
}

/// Applies or clears native Win11 DWM transient acrylic backdrop (`DWMSBT_TRANSIENTWINDOW`) and
/// system 8px corner preference (`DWMWCP_ROUND`) on `hwnd_raw`.
///
/// On Windows 10 or older builds where `DWMWA_SYSTEMBACKDROP_TYPE` is unsupported, returns `false`
/// gracefully without failing window display.
#[cfg(windows)]
#[must_use]
pub fn apply_dwm_backdrop(hwnd_raw: isize, enable: bool) -> bool {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    };

    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);

    let backdrop_type = if enable {
        DWMSBT_TRANSIENTWINDOW.0
    } else {
        DWMSBT_NONE.0
    };
    let corner_pref = if enable {
        DWMWCP_ROUND.0
    } else {
        DWMWCP_DONOTROUND.0
    };

    // SAFETY: `hwnd` is our owned window handle and `backdrop_type` is a valid stack `i32`.
    let res_backdrop = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const backdrop_type).cast(),
            u32::try_from(std::mem::size_of::<i32>()).unwrap_or(4),
        )
    };
    // SAFETY: `hwnd` is our owned window handle and `corner_pref` is a valid stack `i32`.
    let res_corner = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner_pref).cast(),
            u32::try_from(std::mem::size_of::<i32>()).unwrap_or(4),
        )
    };

    res_backdrop.is_ok() && res_corner.is_ok()
}

#[cfg(not(windows))]
#[must_use]
pub fn apply_dwm_backdrop(_hwnd_raw: isize, _enable: bool) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dwm_provider_reports_live_and_handles_null_hwnd_safely() {
        let provider = DwmBackdropProvider;
        assert_eq!(provider.kind(), BackdropKind::Dwm);
        assert!(provider.supports_live());
        assert_eq!(
            provider
                .prepare(PhysicalRect {
                    x: 0,
                    y: 0,
                    width: 680,
                    height: 56
                })
                .expect("prepare succeeds"),
            BackdropFrame::None
        );
        assert!(!apply_dwm_backdrop(0, true));
    }
}
