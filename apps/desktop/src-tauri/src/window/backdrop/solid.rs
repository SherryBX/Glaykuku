//! Solid opaque surface fallback backdrop provider (reduced transparency / high contrast / RDP / battery saver).

use gk_core::geometry::PhysicalRect;

use crate::window::backdrop::{BackdropFrame, BackdropKind, BackdropProvider};

/// Degradation [`BackdropProvider`] signaling the frontend to render solid `--gk-solid-bg` with
/// 12px corners, 1px rim, and drop shadow.
#[derive(Debug, Default, Clone, Copy)]
pub struct SolidBackdropProvider;

impl BackdropProvider for SolidBackdropProvider {
    fn kind(&self) -> BackdropKind {
        BackdropKind::Solid
    }

    fn prepare(&self, _bar_rect_physical: PhysicalRect) -> anyhow::Result<BackdropFrame> {
        Ok(BackdropFrame::None)
    }

    fn supports_live(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_provider_returns_none_frame() {
        let provider = SolidBackdropProvider;
        assert_eq!(provider.kind(), BackdropKind::Solid);
        assert!(!provider.supports_live());
        assert_eq!(
            provider
                .prepare(PhysicalRect {
                    x: 0,
                    y: 0,
                    width: 680,
                    height: 56
                })
                .expect("prepare succeeds"),
            BackdropFrame::None
        );
    }
}
