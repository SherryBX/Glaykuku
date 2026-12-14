//! Pluggable 12px backdrop strategy abstraction (ADR-0002).

pub mod dwm;
pub mod snapshot;
pub mod solid;

use gk_core::geometry::PhysicalRect;
use serde::{Deserialize, Serialize};

/// Active backdrop rendering strategy for the Glaykuku floating bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum BackdropKind {
    /// Captures and blurs the desktop behind the bar immediately before show (12px anti-aliased).
    #[default]
    Snapshot,
    /// Native Windows DWM Acrylic / transient window backdrop (system 8px corner fallback).
    Dwm,
    /// Opaque solid surface fallback (reduced transparency, RDP, battery saver, high contrast).
    Solid,
}

impl BackdropKind {
    /// Parses a backdrop strategy string (`"snapshot"`, `"dwm"`, `"solid"`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "snapshot" => Some(Self::Snapshot),
            "dwm" | "acrylic" => Some(Self::Dwm),
            "solid" => Some(Self::Solid),
            _ => None,
        }
    }
}

/// Output produced by [`BackdropProvider::prepare`] prior to showing the bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BackdropFrame {
    /// No custom frame image required (DWM native or solid CSS fallback).
    None,
    /// Blurred desktop snapshot served over the custom `gk-backdrop://` protocol.
    Image { asset_url: String },
}

/// Environment signals governing automatic visual degradation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackdropEnvironment {
    pub transparency_enabled: bool,
    pub high_contrast: bool,
    pub remote_session: bool,
    pub battery_saver: bool,
}

impl Default for BackdropEnvironment {
    fn default() -> Self {
        Self {
            transparency_enabled: true,
            high_contrast: false,
            remote_session: false,
            battery_saver: false,
        }
    }
}

impl BackdropEnvironment {
    /// Returns `true` when any Windows accessibility or power condition requires solid fallback.
    #[must_use]
    pub const fn requires_solid_fallback(self) -> bool {
        !self.transparency_enabled
            || self.high_contrast
            || self.remote_session
            || self.battery_saver
    }
}

/// Resolves active [`BackdropKind`] according to priority:
/// explicit `GK_BACKDROP` env override > environment degradation > user setting > default Snapshot.
#[must_use]
pub fn select_backdrop_kind(
    env_override: Option<&str>,
    user_setting: Option<BackdropKind>,
    env: BackdropEnvironment,
) -> BackdropKind {
    if let Some(raw) = env_override {
        if let Some(kind) = BackdropKind::parse(raw) {
            return kind;
        }
    }
    if env.requires_solid_fallback() {
        return BackdropKind::Solid;
    }
    user_setting.unwrap_or(BackdropKind::Snapshot)
}

/// Pluggable backend backdrop provider (ADR-0002).
pub trait BackdropProvider: Send + Sync {
    /// Strategy identifier.
    fn kind(&self) -> BackdropKind;

    /// Prepares the backdrop frame for the bar's physical screen rectangle prior to `show()`.
    ///
    /// # Errors
    /// Returns an error if capturing or configuring the backdrop fails.
    fn prepare(&self, bar_rect_physical: PhysicalRect) -> anyhow::Result<BackdropFrame>;

    /// Whether the backdrop updates live as desktop content behind the bar moves.
    fn supports_live(&self) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_matrix_honors_env_override_degradation_and_user_preference() {
        let normal = BackdropEnvironment::default();

        // Default -> Snapshot
        assert_eq!(
            select_backdrop_kind(None, None, normal),
            BackdropKind::Snapshot
        );

        // User preference respected in normal environment
        assert_eq!(
            select_backdrop_kind(None, Some(BackdropKind::Dwm), normal),
            BackdropKind::Dwm
        );
        assert_eq!(
            select_backdrop_kind(None, Some(BackdropKind::Solid), normal),
            BackdropKind::Solid
        );

        // Each of the 4 degradation flags forces Solid even if user prefers Snapshot/Dwm
        for degraded in [
            BackdropEnvironment {
                transparency_enabled: false,
                ..normal
            },
            BackdropEnvironment {
                high_contrast: true,
                ..normal
            },
            BackdropEnvironment {
                remote_session: true,
                ..normal
            },
            BackdropEnvironment {
                battery_saver: true,
                ..normal
            },
        ] {
            assert_eq!(
                select_backdrop_kind(None, Some(BackdropKind::Snapshot), degraded),
                BackdropKind::Solid
            );
            assert_eq!(
                select_backdrop_kind(None, Some(BackdropKind::Dwm), degraded),
                BackdropKind::Solid
            );
        }

        // Explicit GK_BACKDROP env override wins over degradation for testing/debugging
        let rdp = BackdropEnvironment {
            remote_session: true,
            ..normal
        };
        assert_eq!(
            select_backdrop_kind(Some("dwm"), Some(BackdropKind::Snapshot), rdp),
            BackdropKind::Dwm
        );
        assert_eq!(
            select_backdrop_kind(Some("snapshot"), None, rdp),
            BackdropKind::Snapshot
        );
        // Invalid env override is ignored
        assert_eq!(
            select_backdrop_kind(Some("unknown"), None, rdp),
            BackdropKind::Solid
        );
    }
}
