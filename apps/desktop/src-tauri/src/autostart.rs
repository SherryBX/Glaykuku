//! Per-user Windows autostart (`HKCU\...\Run`, no administrator rights required).

use tauri::AppHandle;
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

use crate::error::AppError;

/// CLI flag passed by Windows Run key so autostart launches stay completely silent in the tray.
pub const AUTOSTART_ARG: &str = "--autostart";

/// Builds the Tauri autostart plugin configured with [`AUTOSTART_ARG`].
#[must_use]
pub fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![AUTOSTART_ARG]))
}

/// Returns `true` when the process was launched with `--autostart`.
#[must_use]
pub fn is_silent_autostart(args: &[String]) -> bool {
    matches!(
        gk_core::launch::parse_launch_intent(args),
        gk_core::launch::LaunchIntent::SilentAutostart
    )
}

/// Queries whether per-user autostart is currently enabled in `HKCU\...\Run`.
#[must_use]
pub fn is_enabled(app: &AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

/// Enables or disables per-user autostart.
///
/// # Errors
/// Returns [`AppError`] if updating the user Run registry key fails.
pub fn set_enabled(app: &AppHandle, enable: bool) -> Result<bool, AppError> {
    let manager = app.autolaunch();
    let res = if enable {
        manager.enable()
    } else {
        manager.disable()
    };
    res.map_err(|err| AppError::internal(format!("failed to update autostart: {err}")))?;
    tracing::info!(enabled = enable, "updated per-user autostart setting");
    Ok(enable)
}

/// Toggles per-user autostart and returns the new enabled state.
///
/// # Errors
/// Returns [`AppError`] if toggling the registry key fails.
pub fn toggle(app: &AppHandle) -> Result<bool, AppError> {
    let next = !is_enabled(app);
    set_enabled(app, next)
}

/// Applies the first-run default (enabled, per M01-11) once and persists the prompted flag.
pub fn apply_first_run_default(app: &AppHandle) {
    let cfg_path = gk_storage::default_config_path();
    let mut cfg = gk_storage::load_config(&cfg_path);
    if cfg.autostart_prompted {
        return;
    }

    if let Err(err) = set_enabled(app, true) {
        tracing::warn!(%err, "failed to enable default per-user autostart on first run");
    }
    cfg.autostart_prompted = true;
    if let Err(err) = gk_storage::save_config(&cfg_path, &cfg) {
        tracing::warn!(%err, "failed to persist autostart_prompted flag");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_silent_autostart_flag() {
        let with_flag = vec!["glaykuku.exe".to_owned(), AUTOSTART_ARG.to_owned()];
        let without_flag = vec!["glaykuku.exe".to_owned()];
        assert!(is_silent_autostart(&with_flag));
        assert!(!is_silent_autostart(&without_flag));
    }
}
