//! Global hotkey registration, conflict fallback chain, and runtime rebinding.

use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::app_state::AppState;
use crate::error::AppError;

/// Default candidate fallback chain. `Ctrl+Space` is strictly forbidden (IME conflict).
pub const HOTKEY_FALLBACK_CANDIDATES: &[&str] = &["Alt+Space", "Alt+Q", "Super+Alt+Space"];

/// Result of resolving and registering a global hotkey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyRegistration {
    /// Active shortcut string (e.g. `"Alt+Space"` or `"Alt+Q"`).
    pub active: String,
    /// Preferred shortcut that was attempted first.
    pub preferred: String,
    /// True when the preferred shortcut was unavailable and a fallback succeeded.
    pub fell_back: bool,
}

/// Returns `true` if the shortcut conflicts with Chinese IME switching (`Ctrl+Space`).
#[must_use]
pub fn is_forbidden_hotkey(shortcut: &str) -> bool {
    let mut parts: Vec<String> = shortcut
        .split('+')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    parts.sort();
    matches!(
        parts.as_slice(),
        [a, b] if (a == "ctrl" || a == "control") && b == "space"
    )
}

/// Builds the ordered, deduplicated candidate chain excluding any forbidden shortcut.
#[must_use]
pub fn build_candidate_chain(preferred: Option<&str>) -> Vec<String> {
    let mut candidates = Vec::with_capacity(HOTKEY_FALLBACK_CANDIDATES.len() + 1);
    if let Some(pref) = preferred {
        let trimmed = pref.trim();
        if !trimmed.is_empty() && !is_forbidden_hotkey(trimmed) {
            candidates.push(trimmed.to_owned());
        }
    }
    for &fallback in HOTKEY_FALLBACK_CANDIDATES {
        if !is_forbidden_hotkey(fallback)
            && !candidates.iter().any(|c| c.eq_ignore_ascii_case(fallback))
        {
            candidates.push(fallback.to_owned());
        }
    }
    candidates
}

/// Pure fallback resolution helper suitable for deterministic unit testing.
///
/// # Errors
/// Returns an [`AppError`] with code `HOTKEY_CONFLICT` if every candidate fails to register.
pub fn resolve_hotkey_with_fallback<F, E>(
    preferred: Option<&str>,
    mut try_register: F,
) -> Result<HotkeyRegistration, AppError>
where
    F: FnMut(&str) -> Result<(), E>,
    E: std::fmt::Display,
{
    let candidates = build_candidate_chain(preferred);
    let primary = candidates
        .first()
        .cloned()
        .unwrap_or_else(|| HOTKEY_FALLBACK_CANDIDATES[0].to_owned());

    let mut errors = Vec::new();
    for (idx, candidate) in candidates.iter().enumerate() {
        match try_register(candidate) {
            Ok(()) => {
                return Ok(HotkeyRegistration {
                    active: candidate.clone(),
                    preferred: primary,
                    fell_back: idx > 0,
                });
            }
            Err(err) => {
                errors.push(format!("{candidate}: {err}"));
            }
        }
    }

    Err(AppError::new(
        "HOTKEY_CONFLICT",
        format!(
            "failed to register any global hotkey candidate ({})",
            errors.join("; ")
        ),
    ))
}

#[derive(Debug, Default)]
struct HotkeyInner {
    active: Option<String>,
    fallback_notice: Option<String>,
}

/// Manages global shortcut lifecycle and rebinding for Glaykuku.
#[derive(Debug, Default)]
pub struct HotkeyManager {
    inner: Mutex<HotkeyInner>,
}

impl HotkeyManager {
    /// Creates an empty hotkey manager prior to registration.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HotkeyInner::default()),
        }
    }

    /// Returns the currently registered shortcut string, if any.
    #[must_use]
    pub fn active_shortcut(&self) -> Option<String> {
        self.lock_inner().active.clone()
    }

    /// Takes any one-time fallback notice so it can be displayed in the tray once.
    #[must_use]
    pub fn take_fallback_notice(&self) -> Option<String> {
        self.lock_inner().fallback_notice.take()
    }

    /// Registers the preferred hotkey or falls back along [`HOTKEY_FALLBACK_CANDIDATES`].
    ///
    /// # Errors
    /// Returns [`AppError`] if all candidate hotkeys fail to register.
    pub fn register_initial(
        &self,
        app: &AppHandle,
        preferred: Option<&str>,
    ) -> Result<HotkeyRegistration, AppError> {
        let registration = resolve_hotkey_with_fallback(preferred, |candidate| {
            register_toggle_shortcut(app, candidate)
        })?;

        let mut inner = self.lock_inner();
        inner.active = Some(registration.active.clone());
        if registration.fell_back {
            let notice = format!(
                "Hotkey {} is occupied; switched to {}.",
                registration.preferred, registration.active
            );
            tracing::warn!(
                preferred = %registration.preferred,
                active = %registration.active,
                "global hotkey fell back due to conflict"
            );
            inner.fallback_notice = Some(notice);
        } else {
            tracing::info!(active = %registration.active, "global hotkey registered");
        }
        drop(inner);

        // Persist resolved active hotkey into local config.
        let cfg_path = gk_storage::default_config_path();
        let mut cfg = gk_storage::load_config(&cfg_path);
        if cfg.hotkey != registration.active {
            cfg.hotkey.clone_from(&registration.active);
            if let Err(err) = gk_storage::save_config(&cfg_path, &cfg) {
                tracing::warn!(%err, "failed to persist active hotkey to config.json");
            }
        }

        Ok(registration)
    }

    /// Rebinds the global shortcut at runtime (used by M08 Settings).
    ///
    /// Restores the previous binding if registering `new_shortcut` fails.
    ///
    /// # Errors
    /// Returns [`AppError`] if `new_shortcut` is forbidden, blank, or cannot be registered.
    pub fn rebind(&self, app: &AppHandle, new_shortcut: &str) -> Result<String, AppError> {
        let trimmed = new_shortcut.trim();
        if trimmed.is_empty() {
            return Err(AppError::invalid_argument("hotkey must not be empty"));
        }
        if is_forbidden_hotkey(trimmed) {
            return Err(AppError::invalid_argument(
                "Ctrl+Space conflicts with Chinese IME switching and cannot be bound",
            ));
        }

        let previous = self.active_shortcut();
        if let Some(prev) = &previous {
            let _ = app.global_shortcut().unregister(prev.as_str());
        }

        match register_toggle_shortcut(app, trimmed) {
            Ok(()) => {
                self.lock_inner().active = Some(trimmed.to_owned());
                let cfg_path = gk_storage::default_config_path();
                let mut cfg = gk_storage::load_config(&cfg_path);
                cfg.hotkey = trimmed.to_owned();
                let _ = gk_storage::save_config(&cfg_path, &cfg);
                tracing::info!(active = %trimmed, "global hotkey rebound");
                Ok(trimmed.to_owned())
            }
            Err(err) => {
                if let Some(prev) = previous {
                    let _ = register_toggle_shortcut(app, &prev);
                }
                Err(AppError::new(
                    "HOTKEY_CONFLICT",
                    format!("failed to bind {trimmed}: {err}"),
                ))
            }
        }
    }

    /// Ensures the active shortcut is still registered (re-registers after sleep/session unlock).
    pub fn ensure_registered(&self, app: &AppHandle) {
        let Some(active) = self.active_shortcut() else {
            return;
        };
        if app.global_shortcut().is_registered(active.as_str()) {
            return;
        }
        tracing::warn!(hotkey = %active, "global hotkey lost after session event; re-registering");
        if let Err(err) = register_toggle_shortcut(app, &active) {
            tracing::error!(hotkey = %active, %err, "failed to re-register active hotkey");
        }
    }

    /// Unregisters all shortcuts owned by this process during shutdown.
    pub fn unregister_all(&self, app: &AppHandle) {
        if let Err(err) = app.global_shortcut().unregister_all() {
            tracing::warn!(%err, "failed to unregister global shortcuts on shutdown");
        }
        self.lock_inner().active = None;
    }

    fn lock_inner(&self) -> std::sync::MutexGuard<'_, HotkeyInner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn register_toggle_shortcut(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(shortcut, |app_handle, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                let state = app_handle.state::<AppState>();
                if state.bar.state() == crate::window::bar::BarState::Hidden
                    && is_suppressed_by_fullscreen_policy()
                {
                    tracing::debug!(
                        "suppressing global hotkey due to fullscreen/presentation mode"
                    );
                    return;
                }
                if let Err(err) = state.bar.toggle(app_handle) {
                    tracing::warn!(%err, "failed to toggle bar from global hotkey");
                }
            }
        })
        .map_err(|err| err.to_string())
}

fn is_suppressed_by_fullscreen_policy() -> bool {
    #[cfg(windows)]
    {
        let cfg = gk_storage::load_config(&gk_storage::default_config_path());
        let fs_state = crate::platform::windows::fullscreen::query_fullscreen_state();
        crate::platform::windows::fullscreen::should_suppress_hotkey(
            fs_state,
            cfg.respond_in_fullscreen,
        )
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_list_never_contains_ctrl_space() {
        for candidate in HOTKEY_FALLBACK_CANDIDATES {
            assert!(
                !is_forbidden_hotkey(candidate),
                "forbidden hotkey found in defaults: {candidate}"
            );
        }
        assert!(is_forbidden_hotkey("Ctrl+Space"));
        assert!(is_forbidden_hotkey("control + space"));
        assert!(is_forbidden_hotkey("SPACE+CTRL"));
        assert!(!is_forbidden_hotkey("Alt+Space"));
        assert!(!is_forbidden_hotkey("Alt+Q"));

        let chain = build_candidate_chain(Some("Ctrl+Space"));
        assert!(!chain.iter().any(|c| is_forbidden_hotkey(c)));
        assert_eq!(chain[0], "Alt+Space");
    }

    #[test]
    fn falls_back_from_alt_space_to_alt_q_when_occupied() {
        let reg = resolve_hotkey_with_fallback(Some("Alt+Space"), |candidate| {
            if candidate == "Alt+Space" {
                Err("occupied by PowerToys Run")
            } else {
                Ok(())
            }
        })
        .expect("fallback should succeed");

        assert_eq!(reg.preferred, "Alt+Space");
        assert_eq!(reg.active, "Alt+Q");
        assert!(reg.fell_back);
    }

    #[test]
    fn falls_back_to_third_candidate_and_errors_when_all_occupied() {
        let reg = resolve_hotkey_with_fallback(None, |candidate| {
            if candidate == "Super+Alt+Space" {
                Ok(())
            } else {
                Err("occupied")
            }
        })
        .expect("third candidate succeeds");
        assert_eq!(reg.active, "Super+Alt+Space");
        assert!(reg.fell_back);

        let err = resolve_hotkey_with_fallback::<_, &str>(None, |_| Err("busy"))
            .expect_err("all busy must fail");
        assert_eq!(err.code, "HOTKEY_CONFLICT");
    }
}
