//! Native Settings window lifecycle (single-instance, theme-synced, deadlock-free).
//!
//! IMPORTANT (Windows WebView2 / Tauri 2): `WebviewWindowBuilder::build()` MUST NEVER be called
//! synchronously on the Win32 main UI thread inside a sync `#[tauri::command]`, tray `on_menu_event`,
//! or `setup()` callback, because WebView2 initialization waits on the main STA message pump and
//! will deadlock if that thread is blocked. All entry points therefore offload window creation
//! onto a worker thread via [`open_settings_window_async`] or [`spawn_open_settings`].

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager, Theme, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event as _;

use crate::app_state::AppState;
use crate::commands::SettingsNavigated;
use crate::error::AppError;
use crate::window::bar::HideReason;

/// Stable Tauri label of the Glaykuku Settings window.
pub const SETTINGS_WINDOW_LABEL: &str = "settings";

static SETTINGS_OPENING: AtomicBool = AtomicBool::new(false);

struct OpeningGuard;
impl Drop for OpeningGuard {
    fn drop(&mut self) {
        SETTINGS_OPENING.store(false, Ordering::Release);
    }
}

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

/// Spawns opening the Settings window on a dedicated background worker thread so Win32 tray
/// callbacks, `setup()`, and single-instance handlers return immediately without blocking WebView2.
pub fn spawn_open_settings(app: &AppHandle, section: Option<&str>) {
    let app_handle = app.clone();
    let sec = section.map(str::to_owned);
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = open_settings_window_blocking(&app_handle, sec.as_deref()) {
            tracing::warn!(%err, section = ?sec, "failed to open settings window");
        }
    });
}

/// Async entry point for the `open_settings` Tauri command (always runs off the WebView2 UI thread).
///
/// # Errors
/// Returns [`AppError`] if the worker task fails or window creation fails.
pub async fn open_settings_window_async(
    app: AppHandle,
    section: Option<String>,
) -> Result<(), AppError> {
    tokio::task::spawn_blocking(move || open_settings_window_blocking(&app, section.as_deref()))
        .await
        .map_err(|err| AppError::internal(format!("settings open worker panicked: {err}")))?
}

/// Opens the Glaykuku Settings window or brings the existing window to the foreground.
///
/// MUST only be invoked from a background thread (never synchronously from the main Win32 UI thread).
fn open_settings_window_blocking(app: &AppHandle, section: Option<&str>) -> Result<(), AppError> {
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

    if SETTINGS_OPENING.swap(true, Ordering::AcqRel) {
        tracing::debug!("settings window creation already in progress; coalescing request");
        return Ok(());
    }
    let _guard = OpeningGuard;

    // Re-check after acquiring guard in case a concurrent call just finished creating the window.
    if let Some(existing) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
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
