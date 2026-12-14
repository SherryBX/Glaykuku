//! Tauri IPC commands and strongly-typed events exported via `tauri-specta`.

use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// Emitted when the floating bar window is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct BarShown {
    pub monitor_scale: f64,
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
}
