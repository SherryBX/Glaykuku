//! Fullscreen D3D / presentation mode detection via `SHQueryUserNotificationState`.

use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUERY_USER_NOTIFICATION_STATE, QUNS_ACCEPTS_NOTIFICATIONS,
    QUNS_APP, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_QUIET_TIME,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};

/// Platform-neutral summary of Windows shell user notification / fullscreen state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullscreenState {
    Normal,
    Busy,
    D3dFullScreen,
    PresentationMode,
}

/// Converts a raw Win32 `QUERY_USER_NOTIFICATION_STATE` into [`FullscreenState`].
#[must_use]
pub fn classify_notification_state(raw: QUERY_USER_NOTIFICATION_STATE) -> FullscreenState {
    match raw {
        QUNS_RUNNING_D3D_FULL_SCREEN => FullscreenState::D3dFullScreen,
        QUNS_PRESENTATION_MODE => FullscreenState::PresentationMode,
        QUNS_BUSY => FullscreenState::Busy,
        QUNS_ACCEPTS_NOTIFICATIONS | QUNS_NOT_PRESENT | QUNS_QUIET_TIME | QUNS_APP => {
            FullscreenState::Normal
        }
        _ => FullscreenState::Normal,
    }
}

/// Pure policy deciding whether global hotkey invocation should be suppressed.
///
/// By default (`respond_in_fullscreen = false`), Glaykuku stays out of the way during exclusive
/// Direct3D fullscreen games and presentation mode, while still working over regular maximized
/// windows.
#[must_use]
pub const fn should_suppress_hotkey(state: FullscreenState, respond_in_fullscreen: bool) -> bool {
    if respond_in_fullscreen {
        return false;
    }
    matches!(
        state,
        FullscreenState::D3dFullScreen | FullscreenState::PresentationMode
    )
}

/// Queries the live Windows Shell notification state.
#[must_use]
pub fn query_fullscreen_state() -> FullscreenState {
    // SAFETY: `SHQueryUserNotificationState` writes into an out-pointer managed by the windows crate wrapper.
    match unsafe { SHQueryUserNotificationState() } {
        Ok(raw) => classify_notification_state(raw),
        Err(err) => {
            tracing::debug!(%err, "SHQueryUserNotificationState failed; assuming Normal");
            FullscreenState::Normal
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_d3d_and_presentation_unless_explicitly_enabled() {
        assert!(should_suppress_hotkey(
            FullscreenState::D3dFullScreen,
            false
        ));
        assert!(should_suppress_hotkey(
            FullscreenState::PresentationMode,
            false
        ));
        assert!(!should_suppress_hotkey(FullscreenState::Normal, false));
        assert!(!should_suppress_hotkey(FullscreenState::Busy, false));

        assert!(!should_suppress_hotkey(
            FullscreenState::D3dFullScreen,
            true
        ));
        assert!(!should_suppress_hotkey(
            FullscreenState::PresentationMode,
            true
        ));
    }

    #[test]
    fn live_shell_notification_query_succeeds() {
        let state = query_fullscreen_state();
        assert!(matches!(
            state,
            FullscreenState::Normal
                | FullscreenState::Busy
                | FullscreenState::D3dFullScreen
                | FullscreenState::PresentationMode
        ));
    }
}
