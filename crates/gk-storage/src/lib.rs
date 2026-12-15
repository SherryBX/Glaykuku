//! Local-first configuration and SQLite storage primitives.

pub mod frecency;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Current schema version for Glaykuku local configuration.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// Default bar invocation shortcut (`Alt+Space`).
pub const DEFAULT_HOTKEY: &str = "Alt+Space";

/// Minimal versioned config header used for schema migration checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigHeader {
    pub version: u32,
}

/// Persisted user configuration stored at `%APPDATA%\Glaykuku\config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default = "config_schema_version")]
    pub version: u32,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default = "default_position_mode")]
    pub position_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remembered_x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remembered_y: Option<i32>,
    #[serde(default = "default_display_mode")]
    pub display_mode: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub respond_in_fullscreen: bool,
    #[serde(default)]
    pub autostart_prompted: bool,
    #[serde(default = "default_locale")]
    pub locale: String,
}

fn default_hotkey() -> String {
    DEFAULT_HOTKEY.to_owned()
}

fn default_position_mode() -> String {
    "center".to_owned()
}

fn default_display_mode() -> String {
    "inline".to_owned()
}

fn default_theme() -> String {
    "system".to_owned()
}

fn default_locale() -> String {
    "zh-CN".to_owned()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_SCHEMA_VERSION,
            hotkey: default_hotkey(),
            position_mode: default_position_mode(),
            remembered_x: None,
            remembered_y: None,
            display_mode: default_display_mode(),
            theme: default_theme(),
            respond_in_fullscreen: false,
            autostart_prompted: false,
            locale: default_locale(),
        }
    }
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

/// Resolves the canonical config path (`%APPDATA%\Glaykuku\config.json`).
#[must_use]
pub fn default_config_path() -> PathBuf {
    if let Ok(app_data) = std::env::var("APPDATA") {
        if !app_data.trim().is_empty() {
            return PathBuf::from(app_data).join("Glaykuku").join("config.json");
        }
    }
    std::env::temp_dir().join("Glaykuku").join("config.json")
}

/// Loads [`AppConfig`] from `path`, returning defaults when absent or unreadable.
#[must_use]
pub fn load_config(path: &Path) -> AppConfig {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return AppConfig::default();
    };
    serde_json::from_str::<AppConfig>(&raw).unwrap_or_default()
}

/// Persists [`AppConfig`] atomically to `path` (write temp file then rename).
///
/// # Errors
/// Returns an I/O error if directory creation, serialization, or file write fails.
pub fn save_config(path: &Path, config: &AppConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, format!("{json}\n"))?;
    std::fs::rename(&tmp, path)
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

    #[test]
    fn round_trips_app_config_on_disk() {
        let dir = std::env::temp_dir().join(format!("glaykuku-cfg-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let cfg = AppConfig {
            hotkey: "Alt+Q".to_owned(),
            respond_in_fullscreen: true,
            ..AppConfig::default()
        };
        save_config(&path, &cfg).expect("save succeeds");
        let loaded = load_config(&path);
        assert_eq!(loaded, cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deserializes_legacy_config_with_new_defaults() {
        let legacy =
            r#"{"version":1,"hotkey":"Alt+Space","positionMode":"center","locale":"zh-CN"}"#;
        let cfg: AppConfig = serde_json::from_str(legacy).expect("legacy config parses");
        assert_eq!(cfg.display_mode, "inline");
        assert_eq!(cfg.theme, "system");
        assert_eq!(cfg.remembered_x, None);
        assert_eq!(cfg.remembered_y, None);
    }
}
