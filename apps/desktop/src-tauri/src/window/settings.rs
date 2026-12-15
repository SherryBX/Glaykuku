//! Native Settings window lifecycle (single-instance, theme-synced, non-blocking).

use tauri::{AppHandle, Manager, Theme, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event as _;

use crate::app_state::AppState;
use crate::commands::SettingsNavigated;
use crate::error::AppError;
use crate::window::bar::HideReason;

/// Stable Tauri label of the Glaykuku Settings window.
pub const SETTINGS_WINDOW_LABEL: &str = "settings";

const SETTINGS_DEFAULT_WIDTH: f64 = 760.0;
const SETTINGS_DEFAULT_HEIGHT: f64 = 560.0;
const SETTINGS_MIN_WIDTH: f64 = 600.0;
const SETTINGS_MIN_HEIGHT: f64 = 440.0;

fn resolve_native_theme(theme: &str) -> Option<Theme> {
    match theme.trim().to_ascii_lowercase().as_str() {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    }
}

fn resolve_initial_bg_color(theme: &str) -> tauri::window::Color {
    let is_light = match theme.trim().to_ascii_lowercase().as_str() {
        "light" => true,
        "dark" => false,
        _ => {
            #[cfg(windows)]
            {
                crate::platform::windows::appearance::query_appearance_state().theme == "light"
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    };
    if is_light {
        tauri::window::Color(246, 247, 249, 255)
    } else {
        tauri::window::Color(17, 18, 22, 255)
    }
}

fn normalize_section(section: Option<&str>) -> Option<&'static str> {
    match section.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("general") => Some("general"),
        Some("appearance") => Some("appearance"),
        Some("search") => Some("search"),
        Some("about") => Some("about"),
        _ => None,
    }
}

/// Opens the Glaykuku Settings window or brings the existing window to the foreground.
///
/// Hides the always-on-top floating bar first so it never obscures Settings.
///
/// # Errors
/// Returns [`AppError`] if creating or focusing the WebviewWindow fails.
pub fn open_settings_window(app: &AppHandle, section: Option<&str>) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let _ = state.bar.hide_with_restore(app, HideReason::Blur, false);

    let target_section = normalize_section(section);

    if let Some(existing) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        let _ = existing.unminimize();
        existing
            .show()
            .map_err(|err| AppError::internal(format!("failed to show settings window: {err}")))?;
        let _ = existing.set_focus();
        if let Some(sec) = target_section {
            let _ = SettingsNavigated {
                section: sec.to_owned(),
            }
            .emit(app);
        }
        return Ok(());
    }

    let cfg = gk_storage::load_config(&gk_storage::default_config_path());
    let title = if cfg.locale.trim().to_ascii_lowercase().starts_with("en") {
        "Glaykuku Settings"
    } else {
        "Glaykuku 设置"
    };
    let url = match target_section {
        Some(sec) => format!("settings.html?section={sec}"),
        None => "settings.html".to_owned(),
    };

    let mut builder =
        WebviewWindowBuilder::new(app, SETTINGS_WINDOW_LABEL, WebviewUrl::App(url.into()))
            .title(title)
            .inner_size(SETTINGS_DEFAULT_WIDTH, SETTINGS_DEFAULT_HEIGHT)
            .min_inner_size(SETTINGS_MIN_WIDTH, SETTINGS_MIN_HEIGHT)
            .center()
            .resizable(true)
            .decorations(true)
            .visible(true)
            .focused(true)
            .background_color(resolve_initial_bg_color(&cfg.theme));

    if let Some(native_theme) = resolve_native_theme(&cfg.theme) {
        builder = builder.theme(Some(native_theme));
    }

    let window = builder
        .build()
        .map_err(|err| AppError::internal(format!("failed to create settings window: {err}")))?;

    let _ = window.set_focus();
    tracing::info!(section = ?target_section, "opened native Glaykuku settings window");
    Ok(())
}

/// Syncs the native Windows titlebar and background theme of an open Settings window.
pub fn sync_settings_window_theme(app: &AppHandle, theme: &str) {
    let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) else {
        return;
    };
    if let Err(err) = window.set_theme(resolve_native_theme(theme)) {
        tracing::debug!(%err, "failed to sync settings window native theme");
    }
    let _ = window.set_background_color(Some(resolve_initial_bg_color(theme)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_known_settings_sections() {
        assert_eq!(normalize_section(Some("about")), Some("about"));
        assert_eq!(normalize_section(Some(" Appearance ")), Some("appearance"));
        assert_eq!(normalize_section(Some("unknown")), None);
        assert_eq!(normalize_section(None), None);
    }

    #[test]
    fn maps_theme_strings_to_native_tauri_theme() {
        assert_eq!(resolve_native_theme("dark"), Some(Theme::Dark));
        assert_eq!(resolve_native_theme("light"), Some(Theme::Light));
        assert_eq!(resolve_native_theme("system"), None);
    }
}
