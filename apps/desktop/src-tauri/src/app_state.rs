//! Shared application runtime state managed by Tauri.

use crate::window::bar::BarController;

/// Root Tauri managed state for Glaykuku.
#[derive(Debug, Default)]
pub struct AppState {
    pub bar: BarController,
}

impl AppState {
    /// Creates the default initialized application state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bar: BarController::new(),
        }
    }
}
