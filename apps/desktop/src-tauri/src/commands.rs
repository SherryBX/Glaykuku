//! Tauri IPC commands and strongly-typed events exported via `tauri-specta`.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use gk_core::provider::SearchContext;
use gk_core::types::{ExecuteOutcome, QueryBatch, ResultItem};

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

/// Emitted when the frosted-glass desktop snapshot refreshes after moving the bar window.
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, tauri_specta::Event,
)]
#[serde(rename_all = "camelCase")]
pub struct BackdropUpdated {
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

/// Emitted whenever the query engine publishes initial or incremental search results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct QueryResults {
    pub seq: u32,
    pub items: Vec<ResultItem>,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Full user settings snapshot synchronized between backend config, Bar, and Settings window.
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, tauri_specta::Event,
)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub hotkey: String,
    pub position_mode: String,
    pub has_remembered_position: bool,
    pub display_mode: String,
    pub theme: String,
    pub locale: String,
    pub autostart: bool,
    pub respond_in_fullscreen: bool,
    pub app_version: String,
}

/// Partial update payload accepted by [`update_settings`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettingsPatch {
    pub hotkey: Option<String>,
    pub position_mode: Option<String>,
    pub reset_position: Option<bool>,
    pub display_mode: Option<String>,
    pub theme: Option<String>,
    pub locale: Option<String>,
    pub autostart: Option<bool>,
    pub respond_in_fullscreen: Option<bool>,
}

/// Emitted when an external entry point (e.g. tray "About") asks an open Settings window to jump.
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type, tauri_specta::Event,
)]
#[serde(rename_all = "camelCase")]
pub struct SettingsNavigated {
    pub section: String,
}

fn validate_settings_patch(patch: &UpdateSettingsPatch) -> Result<(), AppError> {
    if let Some(mode) = &patch.position_mode {
        if !matches!(mode.as_str(), "center" | "top28") {
            return Err(AppError::invalid_argument(format!(
                "unsupported position_mode '{mode}' (expected 'center' or 'top28')"
            )));
        }
    }
    if let Some(mode) = &patch.display_mode {
        if !matches!(mode.as_str(), "inline" | "panel") {
            return Err(AppError::invalid_argument(format!(
                "unsupported display_mode '{mode}' (expected 'inline' or 'panel')"
            )));
        }
    }
    if let Some(theme) = &patch.theme {
        if !matches!(theme.as_str(), "system" | "dark" | "light") {
            return Err(AppError::invalid_argument(format!(
                "unsupported theme '{theme}' (expected 'system', 'dark', or 'light')"
            )));
        }
    }
    if let Some(locale) = &patch.locale {
        if !matches!(locale.as_str(), "zh-CN" | "en") {
            return Err(AppError::invalid_argument(format!(
                "unsupported locale '{locale}' (expected 'zh-CN' or 'en')"
            )));
        }
    }
    if let Some(hotkey) = &patch.hotkey {
        let trimmed = hotkey.trim();
        if trimmed.is_empty() {
            return Err(AppError::invalid_argument("hotkey must not be empty"));
        }
        if crate::hotkey::is_forbidden_hotkey(trimmed) {
            return Err(AppError::invalid_argument(
                "Ctrl+Space conflicts with Chinese IME switching and cannot be bound",
            ));
        }
    }
    Ok(())
}

fn build_app_settings(
    cfg: &gk_storage::AppConfig,
    active_hotkey: Option<String>,
    autostart_enabled: bool,
) -> AppSettings {
    AppSettings {
        hotkey: active_hotkey.unwrap_or_else(|| cfg.hotkey.clone()),
        position_mode: cfg.position_mode.clone(),
        has_remembered_position: cfg.remembered_x.is_some() && cfg.remembered_y.is_some(),
        display_mode: cfg.display_mode.clone(),
        theme: cfg.theme.clone(),
        locale: cfg.locale.clone(),
        autostart: autostart_enabled,
        respond_in_fullscreen: cfg.respond_in_fullscreen,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

impl From<QueryBatch> for QueryResults {
    fn from(batch: QueryBatch) -> Self {
        Self {
            seq: batch.seq,
            items: batch.items,
            done: batch.done,
            hint: batch.hint,
        }
    }
}

/// Submits a search query with monotonic sequence `seq`; results arrive via `query-results` events.
///
/// Cancels any older in-flight query (`seq - 1`), routes by trigger prefix, and pushes first-frame
/// local results within the engine's 12ms budget.
///
/// # Errors
/// Returns [`AppError`] if dispatching the query fails.
#[tauri::command]
pub async fn query(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    seq: u32,
) -> Result<(), AppError> {
    use tauri_specta::Event as _;
    let routed = state.providers.route_query(&text, seq, None);
    let ctx = SearchContext::default();
    let app_handle = app.clone();
    #[cfg(windows)]
    let icon_cache = std::sync::Arc::clone(&state.icon_cache);
    let _handle = state.query_engine.dispatch(
        routed.query,
        routed.providers,
        routed.trigger_hint,
        ctx,
        move |mut batch| {
            #[cfg(windows)]
            for item in &mut batch.items {
                if let Some(gk_core::types::IconRef::File { path }) = &item.icon {
                    let url = icon_cache.register_path(path);
                    item.icon = Some(gk_core::types::IconRef::Url { url });
                }
            }
            let payload = QueryResults::from(batch);
            if let Err(err) = payload.emit(&app_handle) {
                tracing::debug!(%err, "failed to emit query-results event");
            }
        },
    );
    Ok(())
}

/// Executes an action on a candidate item, records frecency, and applies hide/focus outcome.
///
/// # Errors
/// Returns [`AppError`] if `item_id` or `action_id` is empty, provider is missing, or execution fails.
#[tauri::command]
pub async fn execute(
    app: AppHandle,
    state: State<'_, AppState>,
    item_id: String,
    action_id: String,
    query_prefix: Option<String>,
) -> Result<ExecuteOutcome, AppError> {
    if item_id.trim().is_empty() || action_id.trim().is_empty() {
        return Err(AppError::invalid_argument(
            "item_id and action_id must not be empty",
        ));
    }
    let Some(provider) = state.providers.provider_for_item_id(&item_id) else {
        return Err(AppError::new(
            "PROVIDER_NOT_FOUND",
            format!("no provider owns item '{item_id}'"),
        ));
    };

    let outcome = provider
        .execute(&item_id, &action_id)
        .await
        .map_err(|err| AppError::internal(format!("action execution failed: {err}")))?;

    if let Some(prefix) = query_prefix.as_deref() {
        if !prefix.trim().is_empty() {
            state.frecency.record_selection(prefix, &item_id);
        }
    }

    if outcome.hide {
        let _ = state
            .bar
            .hide_with_restore(&app, HideReason::Executed, outcome.restore_focus);
    }

    Ok(outcome)
}

/// Dynamically resizes the floating bar window height (logical px) keeping its top edge fixed.
///
/// # Errors
/// Returns [`AppError`] if resizing the window fails.
#[tauri::command]
pub fn resize_bar(
    app: AppHandle,
    state: State<'_, AppState>,
    logical_height: f64,
) -> Result<(), AppError> {
    state.bar.resize_bar(&app, logical_height)
}

/// Starts native OS dragging for the floating bar window and refreshes its frosted backdrop on drop.
///
/// # Errors
/// Returns [`AppError`] if the `bar` window cannot be dragged.
#[tauri::command]
pub async fn start_drag_bar(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    state.bar.start_dragging(&app)
}

/// Clears all learned frecency history from memory and SQLite storage.
///
/// # Errors
/// Returns [`AppError`] if clearing SQLite fails.
#[tauri::command]
pub fn reset_frecency(state: State<'_, AppState>) -> Result<(), AppError> {
    state
        .frecency
        .reset_learning()
        .map_err(|err| AppError::internal(format!("failed to reset frecency: {err}")))
}

/// Triggers an immediate background refresh of installed Windows applications.
#[tauri::command]
pub async fn refresh_index(state: State<'_, AppState>) -> Result<(), AppError> {
    if let Some(apps) = &state.apps_provider {
        apps.refresh_index().await;
    }
    Ok(())
}

/// Opens the native Settings window (or focuses it if already open), optionally jumping to a tab.
///
/// Async command so WebView2 window creation never runs synchronously on the Win32 UI thread.
///
/// # Errors
/// Returns [`AppError`] if the Settings window cannot be created or focused.
#[tauri::command]
pub async fn open_settings(app: AppHandle, section: Option<String>) -> Result<(), AppError> {
    crate::window::settings::open_settings_window_async(app, section).await
}

/// Reads the active persisted Glaykuku settings snapshot off the UI thread.
#[tauri::command]
pub async fn get_settings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppSettings, AppError> {
    let active_hotkey = state.hotkey.active_shortcut();
    let app_handle = app.clone();
    tokio::task::spawn_blocking(move || {
        let cfg = gk_storage::load_config(&gk_storage::default_config_path());
        build_app_settings(
            &cfg,
            active_hotkey,
            crate::autostart::is_enabled(&app_handle),
        )
    })
    .await
    .map_err(|err| AppError::internal(format!("get_settings worker failed: {err}")))
}

/// Validates, persists, and broadcasts live user preference updates across Bar and Settings.
///
/// # Errors
/// Returns [`AppError`] if any setting value is invalid, hotkey rebinding fails, or saving config fails.
#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: UpdateSettingsPatch,
) -> Result<AppSettings, AppError> {
    use tauri_specta::Event as _;

    validate_settings_patch(&patch)?;

    let cfg_path = gk_storage::default_config_path();
    let mut cfg = tokio::task::spawn_blocking({
        let p = cfg_path.clone();
        move || gk_storage::load_config(&p)
    })
    .await
    .map_err(|err| AppError::internal(format!("failed to load config.json: {err}")))?;

    if let Some(new_hotkey) = &patch.hotkey {
        let trimmed = new_hotkey.trim();
        let current = state
            .hotkey
            .active_shortcut()
            .unwrap_or_else(|| cfg.hotkey.clone());
        if !current.eq_ignore_ascii_case(trimmed) {
            let bound = state.hotkey.rebind(&app, trimmed)?;
            cfg.hotkey = bound.clone();
            crate::tray::refresh_tray_tooltip(&app, &bound);
        }
    }

    if let Some(autostart_enabled) = patch.autostart {
        crate::autostart::set_enabled(&app, autostart_enabled)?;
    }

    if let Some(position_mode) = patch.position_mode {
        cfg.position_mode = position_mode;
        cfg.remembered_x = None;
        cfg.remembered_y = None;
        state.bar.clear_remembered_position();
    } else if patch.reset_position == Some(true) {
        cfg.remembered_x = None;
        cfg.remembered_y = None;
        state.bar.clear_remembered_position();
    }
    if let Some(display_mode) = patch.display_mode {
        cfg.display_mode = display_mode;
    }
    if let Some(theme) = patch.theme {
        cfg.theme = theme;
    }
    if let Some(locale) = patch.locale {
        cfg.locale = locale;
    }
    if let Some(respond) = patch.respond_in_fullscreen {
        cfg.respond_in_fullscreen = respond;
    }

    let cfg_to_save = cfg.clone();
    tokio::task::spawn_blocking(move || gk_storage::save_config(&cfg_path, &cfg_to_save))
        .await
        .map_err(|err| AppError::internal(format!("config save worker failed: {err}")))?
        .map_err(|err| AppError::internal(format!("failed to save config.json: {err}")))?;

    state.bar.invalidate_runtime_caches();
    crate::window::settings::sync_settings_window_theme(&app, &cfg.theme);

    let snapshot = build_app_settings(
        &cfg,
        state.hotkey.active_shortcut(),
        crate::autostart::is_enabled(&app),
    );
    if let Err(err) = snapshot.emit(&app) {
        tracing::debug!(%err, "failed to broadcast app-settings update");
    }

    Ok(snapshot)
}

/// Debug-only helper to inject simulated latency (ms) into a provider for slow-provider UI testing.
///
/// # Errors
/// Returns `FORBIDDEN` in release builds or `INVALID_ARGUMENT` if `provider` is blank.
#[tauri::command]
pub fn gk_dev_set_latency(
    state: State<'_, AppState>,
    provider: String,
    ms: u32,
) -> Result<(), AppError> {
    if !cfg!(debug_assertions) {
        return Err(AppError::new(
            "FORBIDDEN",
            "gk_dev_set_latency is only available in debug builds",
        ));
    }
    let trimmed = provider.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid_argument("provider must not be empty"));
    }
    state.dev_latencies.set_latency_ms(trimmed, u64::from(ms));
    tracing::info!(
        provider = trimmed,
        delay_ms = ms,
        "dev provider latency updated"
    );
    Ok(())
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

    #[test]
    fn settings_patch_validation_accepts_valid_and_rejects_forbidden_inputs() {
        let valid = UpdateSettingsPatch {
            hotkey: Some("Alt+Q".to_owned()),
            position_mode: Some("top28".to_owned()),
            reset_position: Some(true),
            display_mode: Some("panel".to_owned()),
            theme: Some("light".to_owned()),
            locale: Some("en".to_owned()),
            autostart: Some(true),
            respond_in_fullscreen: Some(false),
        };
        assert!(validate_settings_patch(&valid).is_ok());

        let forbidden_hotkey = UpdateSettingsPatch {
            hotkey: Some("Ctrl+Space".to_owned()),
            ..UpdateSettingsPatch::default()
        };
        assert_eq!(
            validate_settings_patch(&forbidden_hotkey)
                .expect_err("Ctrl+Space must be rejected")
                .code,
            "INVALID_ARGUMENT"
        );

        let bad_theme = UpdateSettingsPatch {
            theme: Some("neon".to_owned()),
            ..UpdateSettingsPatch::default()
        };
        assert_eq!(
            validate_settings_patch(&bad_theme)
                .expect_err("invalid theme must be rejected")
                .code,
            "INVALID_ARGUMENT"
        );
    }
}
