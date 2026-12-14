//! Shared application runtime state managed by Tauri.

use std::sync::Mutex;

use crate::hotkey::HotkeyManager;
use crate::metrics::MetricsStore;
use crate::window::bar::BarController;

#[cfg(windows)]
use crate::platform::windows::session::SessionWatcherHandle;

/// Root Tauri managed state for Glaykuku.
#[derive(Debug, Default)]
pub struct AppState {
    pub bar: BarController,
    pub hotkey: HotkeyManager,
    pub metrics: MetricsStore,
    #[cfg(windows)]
    session_watcher: Mutex<Option<SessionWatcherHandle>>,
}

impl AppState {
    /// Creates the default initialized application state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bar: BarController::new(),
            hotkey: HotkeyManager::new(),
            metrics: MetricsStore::new(),
            #[cfg(windows)]
            session_watcher: Mutex::new(None),
        }
    }

    /// Registers the active Windows session/power/display watcher handle.
    #[cfg(windows)]
    pub fn set_session_watcher(&self, handle: SessionWatcherHandle) {
        let mut guard = self
            .session_watcher
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(handle);
    }

    /// Stops and drops any active Windows session watcher during shutdown.
    #[cfg(windows)]
    pub fn stop_session_watcher(&self) {
        let mut guard = self
            .session_watcher
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(mut handle) = guard.take() {
            handle.stop();
        }
    }
}
