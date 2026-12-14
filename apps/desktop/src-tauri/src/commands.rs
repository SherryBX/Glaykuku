//! Tauri IPC commands and strongly-typed events exported via `tauri-specta`.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::app_state::AppState;
use crate::error::AppError;
use crate::metrics::MetricsSnapshot;
use crate::window::backdrop::BackdropKind;
use crate::window::bar::HideReason;

const MAX_FRONTEND_LOG_LEN: usize = 2048;

#[cfg(windows)]
pub use crate::platform::windows::appearance::AppearanceState;

#[cfg(not(windows))]
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, tauri_specta::Event,
)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceState {
    pub theme: String,
    pub accent_hex: String,
    pub backdrop_kind: BackdropKind,
    pub transparency_enabled: bool,
    pub high_contrast: bool,
    pub remote_session: bool,
    pub battery_saver: bool,
    pub reduced_motion: bool,
}

/// Returns the current system appearance and degradation snapshot.
#[tauri::command]
pub fn get_appearance() -> AppearanceState {
    #[cfg(windows)]
    {
        crate::platform::windows::appearance::query_appearance_state()
    }
    #[cfg(not(windows))]
    {
        AppearanceState {
            theme: "dark".to_owned(),
            accent_hex: "#60CDFF".to_owned(),
            backdrop_kind: BackdropKind::Snapshot,
            transparency_enabled: true,
            high_contrast: false,
            remote_session: false,
            battery_saver: false,
            reduced_motion: false,
        }
    }
}

/// Emitted when the floating bar window is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct BarShown {
    pub monitor_scale: f64,
    pub backdrop_kind: BackdropKind,
    pub backdrop_url: Option<String>,
}

/// Emitted when the floating bar window is hidden.
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, tauri_specta::Event,
)]
#[serde(rename_all = "camelCase")]
pub struct BarHidden {
    pub reason: HideReason,
}

/// Connectivity verification command returning `"pong <name>"`.
///
/// # Errors
/// Returns [`AppError`] with code `INVALID_ARGUMENT` if `name` is blank.
#[tauri::command]
pub fn ping(name: String) -> Result<String, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid_argument("name must not be empty"));
    }
    Ok(format!("pong {trimmed}"))
}

/// Hides the floating bar window through the centralized [`crate::window::bar::BarController`].
///
/// # Errors
/// Returns [`AppError`] if the underlying window hide operation fails.
#[tauri::command]
pub fn hide_bar(
    app: AppHandle,
    state: State<'_, AppState>,
    reason: HideReason,
) -> Result<(), AppError> {
    state.bar.hide(&app, reason)
}

/// Signals that the pre-warmed bar WebView2 frontend has painted its first frame.
#[tauri::command]
pub fn bar_ready(state: State<'_, AppState>) {
    state.bar.mark_frontend_ready();
}

/// Reports frontend `bar:shown -> input focused` latency into the local metrics ring buffer.
#[tauri::command]
pub fn report_bar_focused(state: State<'_, AppState>, duration_ms: f64) {
    state.metrics.record_bar_focus_ms(duration_ms);
    tracing::debug!(focus_ms = duration_ms, "bar input focus latency recorded");
}

/// Returns local P50/P95/P99 latency metrics (never uploaded; local developer diagnostics only).
#[tauri::command]
pub fn gk_dump_metrics(state: State<'_, AppState>) -> MetricsSnapshot {
    state.metrics.snapshot(state.bar.focus_stats())
}

/// Test-only command compiled exclusively with `--features e2e` to trigger bar toggle from WebDriver.
///
/// # Errors
/// Returns [`AppError`] if toggling the bar window fails.
#[cfg(feature = "e2e")]
#[tauri::command]
pub fn __test_toggle(app: AppHandle, state: State<'_, AppState>) -> Result<bool, AppError> {
    state.bar.toggle(&app)?;
    Ok(state.bar.state() == crate::window::bar::BarState::Visible)
}

/// Records an uncaught frontend error into the backend structured log.
///
/// Callers must never pass raw user search queries or clipboard contents.
///
/// # Errors
/// Returns [`AppError`] with code `INVALID_ARGUMENT` if `message` is blank.
#[tauri::command]
pub fn log_frontend_error(
    level: String,
    message: String,
    source: Option<String>,
    stack: Option<String>,
) -> Result<(), AppError> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid_argument("message must not be empty"));
    }

    let safe_msg = truncate_chars(trimmed, MAX_FRONTEND_LOG_LEN);
    let safe_source = source
        .as_deref()
        .map(|s| truncate_chars(s.trim(), 256))
        .unwrap_or_default();
    let safe_stack = stack
        .as_deref()
        .map(|s| truncate_chars(s.trim(), MAX_FRONTEND_LOG_LEN))
        .unwrap_or_default();

    match level.to_ascii_lowercase().as_str() {
        "warn" | "warning" => {
            tracing::warn!(
                target: "frontend",
                source = %safe_source,
                stack = %safe_stack,
                "{safe_msg}"
            );
        }
        _ => {
            tracing::error!(
                target: "frontend",
                source = %safe_source,
                stack = %safe_stack,
                "{safe_msg}"
            );
        }
    }

    Ok(())
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut out: String = input.chars().take(max_chars).collect();
    if input.chars().count() > max_chars {
        out.push_str("...[truncated]");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_returns_pong() {
        let out = ping("x".to_owned()).expect("ping succeeds");
        assert_eq!(out, "pong x");
    }

    #[test]
    fn ping_rejects_blank_name() {
        let err = ping("   ".to_owned()).expect_err("blank name must fail");
        assert_eq!(err.code, "INVALID_ARGUMENT");
    }

    #[test]
    fn log_frontend_error_accepts_error_and_rejects_empty() {
        assert!(log_frontend_error(
            "error".to_owned(),
            "boom".to_owned(),
            Some("BarApp.tsx:12".to_owned()),
            Some("Error: boom".to_owned()),
        )
        .is_ok());

        let err = log_frontend_error("error".to_owned(), "  ".to_owned(), None, None)
            .expect_err("blank error message must fail");
        assert_eq!(err.code, "INVALID_ARGUMENT");
    }
}
