//! Unified IPC error model serialized as `{ code, message }`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Structured IPC error returned to the frontend.
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize, specta::Type)]
#[error("[{code}] {message}")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    /// Creates an error with a stable machine-readable code and message.
    #[must_use]
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// Creates an `INVALID_ARGUMENT` error.
    #[must_use]
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new("INVALID_ARGUMENT", message)
    }

    /// Creates an `INTERNAL_ERROR` error.
    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("INTERNAL_ERROR", message)
    }
}

impl From<gk_core::CoreError> for AppError {
    fn from(value: gk_core::CoreError) -> Self {
        match value {
            gk_core::CoreError::InvalidInput(msg) => Self::invalid_argument(msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_code_and_message() {
        let err = AppError::invalid_argument("name must not be empty");
        let val = serde_json::to_value(&err).expect("AppError serializes");
        assert_eq!(val["code"], "INVALID_ARGUMENT");
        assert_eq!(val["message"], "name must not be empty");
    }
}
