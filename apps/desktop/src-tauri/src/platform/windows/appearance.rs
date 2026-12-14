//! Unified Windows appearance and degradation detector (transparency, high contrast,
//! Remote Desktop session, battery saver, light/dark theme, accent color, and reduced motion).

use serde::{Deserialize, Serialize};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::platform::windows::theme;
use crate::window::backdrop::{select_backdrop_kind, BackdropEnvironment, BackdropKind};

/// Complete appearance snapshot pushed to the frontend via `appearance-changed` and `get_appearance`.
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, tauri_specta::Event,
)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceState {
    /// `"dark"` or `"light"`
    pub theme: String,
    /// Resolved Windows accent color as `#RRGGBB`
    pub accent_hex: String,
    /// Resolved active backdrop strategy (`snapshot` | `dwm` | `solid`)
    pub backdrop_kind: BackdropKind,
    pub transparency_enabled: bool,
    pub high_contrast: bool,
    pub remote_session: bool,
    pub battery_saver: bool,
    pub reduced_motion: bool,
}

/// Queries Windows Energy/Battery Saver status via `GetSystemPowerStatus` (`SystemStatusFlag == 1`).
#[must_use]
pub fn is_battery_saver_active() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` points to a valid writable `SYSTEM_POWER_STATUS` stack struct.
    let res = unsafe { GetSystemPowerStatus(&raw mut status) };
    res.is_ok() && status.SystemStatusFlag == 1
}

/// Builds a full [`AppearanceState`] snapshot from live Windows settings + optional `GK_BACKDROP`.
#[must_use]
pub fn query_appearance_state() -> AppearanceState {
    let sys = theme::query_system_appearance();
    let battery_saver = is_battery_saver_active();
    let env = BackdropEnvironment {
        transparency_enabled: sys.transparency_enabled,
        high_contrast: sys.high_contrast,
        remote_session: sys.remote_session,
        battery_saver,
    };
    let env_override = std::env::var("GK_BACKDROP").ok();
    let backdrop_kind = select_backdrop_kind(env_override.as_deref(), None, env);

    AppearanceState {
        theme: if sys.app_light_theme {
            "light".to_owned()
        } else {
            "dark".to_owned()
        },
        accent_hex: sys.accent_hex,
        backdrop_kind,
        transparency_enabled: sys.transparency_enabled,
        high_contrast: sys.high_contrast,
        remote_session: sys.remote_session,
        battery_saver,
        reduced_motion: sys.reduced_motion,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_appearance_state_is_well_formed() {
        let state = query_appearance_state();
        assert!(state.theme == "dark" || state.theme == "light");
        assert_eq!(state.accent_hex.len(), 7);
        assert!(state.accent_hex.starts_with('#'));
    }
}
