//! Core platform-independent domain primitives for Glaykuku.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Product identifier constant shared across crates.
pub const PRODUCT_NAME: &str = "Glaykuku";

/// Core domain error shared across crates.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Provided input violated an invariant.
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

/// Basic runtime metadata for diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppMetadata {
    pub product: String,
    pub version: String,
}

/// Returns the crate version string.
#[must_use]
pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Builds core metadata snapshot.
#[must_use]
pub fn app_metadata() -> AppMetadata {
    AppMetadata {
        product: PRODUCT_NAME.to_owned(),
        version: core_version().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_product_and_version() {
        let meta = app_metadata();
        assert_eq!(meta.product, "Glaykuku");
        assert!(!meta.version.is_empty());
        let err = CoreError::InvalidInput("empty".to_owned());
        assert!(err.to_string().contains("empty"));
    }
}
