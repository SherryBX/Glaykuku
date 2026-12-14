//! Shared application runtime state managed by Tauri.

use crate::hotkey::HotkeyManager;
use crate::metrics::MetricsStore;
use crate::window::bar::BarController;

/// Root Tauri managed state for Glaykuku.
#[derive(Debug, Default)]
pub struct AppState {
    pub bar: BarController,
    pub hotkey: HotkeyManager,
    pub metrics: MetricsStore,
}

impl AppState {
    /// Creates the default initialized application state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bar: BarController::new(),
            hotkey: HotkeyManager::new(),
            metrics: MetricsStore::new(),
        }
    }
}
