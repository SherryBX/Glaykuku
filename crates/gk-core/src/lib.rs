//! Core platform-independent domain primitives for Glaykuku.

pub mod blur;
pub mod engine;
pub mod frecency;
pub mod geometry;
pub mod launch;
pub mod matching;
pub mod merge;
pub mod pinyin;
pub mod provider;
pub mod ranking;
pub mod search_index;
pub mod types;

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

/// Redacts sensitive user text (such as search queries or clipboard payloads) for logs.
#[must_use]
pub fn redact(text: &str) -> String {
    format!("<redacted len={}>", text.chars().count())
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

    #[test]
    fn redacts_ascii_cjk_and_empty_strings() {
        assert_eq!(redact(""), "<redacted len=0>");
        assert_eq!(redact("secret"), "<redacted len=6>");
        assert_eq!(redact("你好世界"), "<redacted len=4>");
        assert!(!redact("my password").contains("password"));
    }
}
