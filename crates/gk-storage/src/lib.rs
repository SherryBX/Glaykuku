//! Local-first configuration and SQLite storage primitives.

use serde::{Deserialize, Serialize};

/// Current schema version for Glaykuku local configuration.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// Minimal versioned config header used for schema migration checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigHeader {
    pub version: u32,
}

/// Returns the active configuration schema version.
#[must_use]
pub fn config_schema_version() -> u32 {
    CONFIG_SCHEMA_VERSION
}

/// Serializes the default config header to JSON.
///
/// # Errors
/// Returns a serialization error if JSON encoding fails.
pub fn default_config_header_json() -> Result<String, serde_json::Error> {
    serde_json::to_string(&ConfigHeader {
        version: CONFIG_SCHEMA_VERSION,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_schema_header() {
        assert!(config_schema_version() >= 1);
        let json = default_config_header_json().expect("header serializes");
        assert!(json.contains("\"version\":1"));
    }
}
