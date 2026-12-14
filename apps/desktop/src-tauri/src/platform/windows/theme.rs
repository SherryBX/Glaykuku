//! Windows system appearance queries (taskbar/app light theme, transparency, accent color,
//! high contrast, and reduced motion preferences).

use windows::core::w;
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SystemParametersInfoW, SM_REMOTESESSION, SPI_GETCLIENTAREAANIMATION,
    SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Snapshot of Windows system visual & accessibility preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemAppearance {
    pub app_light_theme: bool,
    pub taskbar_light_theme: bool,
    pub transparency_enabled: bool,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub remote_session: bool,
    pub accent_hex: String,
}

fn read_personalize_dword(value_name: windows::core::PCWSTR) -> Option<u32> {
    let mut data = 0u32;
    let mut size = u32::try_from(std::mem::size_of::<u32>()).unwrap_or(4);
    // SAFETY: `HKEY_CURRENT_USER`, null-terminated wide subkey/value names, and writable `data`/`size`
    // stack pointers satisfy `RegGetValueW`'s preconditions.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            value_name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast()),
            Some(&raw mut size),
        )
    };
    if status.is_ok() {
        Some(data)
    } else {
        None
    }
}

/// Returns `true` when Windows taskbar uses light theme (`SystemUsesLightTheme == 1`).
#[must_use]
pub fn is_taskbar_light_theme() -> bool {
    read_personalize_dword(w!("SystemUsesLightTheme")).unwrap_or(0) != 0
}

/// Returns `true` when Windows apps use light theme (`AppsUseLightTheme == 1`).
#[must_use]
pub fn is_app_light_theme() -> bool {
    read_personalize_dword(w!("AppsUseLightTheme")).unwrap_or(0) != 0
}

/// Returns `true` when Windows transparency effects are enabled (`EnableTransparency == 1`).
#[must_use]
pub fn is_transparency_enabled() -> bool {
    read_personalize_dword(w!("EnableTransparency")).unwrap_or(1) != 0
}

/// Returns `true` when Windows High Contrast mode is enabled.
#[must_use]
pub fn is_high_contrast_enabled() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: u32::try_from(std::mem::size_of::<HIGHCONTRASTW>()).unwrap_or(16),
        ..Default::default()
    };
    // SAFETY: `hc.cbSize` is initialized to the exact struct size as required by `SPI_GETHIGHCONTRAST`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&raw mut hc).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && (hc.dwFlags & HCF_HIGHCONTRASTON) == HCF_HIGHCONTRASTON
}

/// Returns `true` when Windows disables client-area animations ("Animation effects" off).
#[must_use]
pub fn is_reduced_motion_enabled() -> bool {
    let mut animations_enabled = 1i32;
    // SAFETY: `animations_enabled` points to a valid `BOOL` (`i32`) stack slot for `SPI_GETCLIENTAREAANIMATION`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut animations_enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && animations_enabled == 0
}

/// Returns `true` when running inside a Remote Desktop session (`SM_REMOTESESSION != 0`).
#[must_use]
pub fn is_remote_session() -> bool {
    // SAFETY: `GetSystemMetrics` has no safety preconditions.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// Queries the Windows DWM accent color formatted as `#RRGGBB`.
#[must_use]
pub fn system_accent_hex(app_light: bool) -> String {
    let mut color = 0u32;
    let mut opaque = windows::core::BOOL::default();
    // SAFETY: `color` and `opaque` are valid writable stack references for `DwmGetColorizationColor`.
    let res = unsafe { DwmGetColorizationColor(&raw mut color, &raw mut opaque) };
    if res.is_ok() {
        let r = (color >> 16) & 0xFF;
        let g = (color >> 8) & 0xFF;
        let b = color & 0xFF;
        return format!("#{r:02X}{g:02X}{b:02X}");
    }
    if app_light {
        "#005FB8".to_owned()
    } else {
        "#60CDFF".to_owned()
    }
}

/// Captures a complete [`SystemAppearance`] snapshot from Windows.
#[must_use]
pub fn query_system_appearance() -> SystemAppearance {
    let app_light_theme = is_app_light_theme();
    SystemAppearance {
        app_light_theme,
        taskbar_light_theme: is_taskbar_light_theme(),
        transparency_enabled: is_transparency_enabled(),
        high_contrast: is_high_contrast_enabled(),
        reduced_motion: is_reduced_motion_enabled(),
        remote_session: is_remote_session(),
        accent_hex: system_accent_hex(app_light_theme),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_system_appearance_and_valid_accent_hex() {
        let appearance = query_system_appearance();
        assert_eq!(appearance.accent_hex.len(), 7);
        assert!(appearance.accent_hex.starts_with('#'));
        assert!(appearance.accent_hex[1..]
            .chars()
            .all(|c| c.is_ascii_hexdigit()));
    }
}
