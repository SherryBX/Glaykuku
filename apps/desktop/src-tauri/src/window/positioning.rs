//! Moves and resizes the bar window in physical pixels before showing to avoid cross-monitor flicker.

use std::sync::Mutex;

use gk_core::geometry::{compute_bar_rect, BarLayoutSettings, PhysicalRect, PositionMode};
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::error::AppError;
use crate::platform::{default_monitor_provider, MonitorMetrics, MonitorProvider};

/// Logical height (px) captured for the continuous frosted-glass canvas covering the 56px bar,
/// 8px gap, and any below-bar floating flyout/panel/detached surface (`56 + 8 + 456 = 520`).
pub const SNAPSHOT_CANVAS_LOGICAL_HEIGHT: f64 = 520.0;

/// Coordinates multi-monitor physical placement and display topology cache invalidation.
pub struct BarPositioner {
    provider: Box<dyn MonitorProvider>,
    last_metrics: Mutex<Option<MonitorMetrics>>,
}

impl std::fmt::Debug for BarPositioner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BarPositioner").finish_non_exhaustive()
    }
}

impl Default for BarPositioner {
    fn default() -> Self {
        Self::new(default_monitor_provider())
    }
}

impl BarPositioner {
    /// Creates a positioner backed by `provider`.
    #[must_use]
    pub fn new(provider: Box<dyn MonitorProvider>) -> Self {
        Self {
            provider,
            last_metrics: Mutex::new(None),
        }
    }

    /// Clears cached monitor metrics (invoked on `WM_DISPLAYCHANGE`).
    pub fn invalidate_cache(&self) {
        let mut guard = self
            .last_metrics
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = None;
        tracing::debug!("cleared monitor positioning cache");
    }

    /// Computes target physical rectangle for the target monitor (remembered point or active cursor).
    #[must_use]
    pub fn resolve_target_rect(&self, settings: &BarLayoutSettings) -> Option<(PhysicalRect, f64)> {
        let metrics = match settings.mode {
            PositionMode::Remembered { x, y } => self
                .provider
                .monitor_at_point(x.saturating_add(380), y.saturating_add(52))
                .or_else(|| self.provider.active_monitor_at_cursor())?,
            PositionMode::Center | PositionMode::Top28 => {
                self.provider.active_monitor_at_cursor()?
            }
        };
        {
            let mut guard = self
                .last_metrics
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *guard = Some(metrics);
        }
        let rect = compute_bar_rect(metrics.work_area, metrics.scale, settings);
        Some((rect, metrics.scale))
    }

    /// Positions and sizes `window` in physical pixels BEFORE calling `window.show()`.
    ///
    /// Returns `(bar_surface_rect_physical, scale)` where `bar_surface_rect_physical` is the exact
    /// physical screen rectangle of the visible 680×56 bar (excluding transparent shadow margins),
    /// ensuring pixel-aligned SnapshotBlur capture at all DPI scales.
    ///
    /// # Errors
    /// Returns [`AppError`] if Tauri fails to set size or position.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn position_before_show(
        &self,
        window: &WebviewWindow,
        mode: PositionMode,
    ) -> Result<(PhysicalRect, f64), AppError> {
        let settings = BarLayoutSettings {
            mode,
            ..BarLayoutSettings::default()
        };
        let Some((rect, scale)) = self.resolve_target_rect(&settings) else {
            let fallback_scale = window.scale_factor().unwrap_or(1.0);
            return Ok((
                PhysicalRect {
                    x: 0,
                    y: 0,
                    width: (gk_core::geometry::DEFAULT_BAR_WIDTH * fallback_scale).round() as u32,
                    height: (gk_core::geometry::BAR_HEIGHT * fallback_scale).round() as u32,
                },
                fallback_scale,
            ));
        };

        let needs_size = window.outer_size().map_or(true, |sz| {
            sz.width != rect.width || sz.height != rect.height
        });
        if needs_size {
            window
                .set_size(PhysicalSize::new(rect.width, rect.height))
                .map_err(|err| AppError::internal(format!("failed to size bar window: {err}")))?;
        }
        let needs_pos = window
            .outer_position()
            .map_or(true, |pos| pos.x != rect.x || pos.y != rect.y);
        if needs_pos {
            window
                .set_position(PhysicalPosition::new(rect.x, rect.y))
                .map_err(|err| {
                    AppError::internal(format!("failed to position bar window: {err}"))
                })?;
        }

        let margin_x_px = (gk_core::geometry::WINDOW_MARGIN_X * scale).round() as i32;
        let margin_top_px = (gk_core::geometry::WINDOW_MARGIN_TOP * scale).round() as i32;
        let bar_rect = PhysicalRect {
            x: rect.x + margin_x_px,
            y: rect.y + margin_top_px,
            width: (settings.bar_width * scale).round().max(1.0) as u32,
            height: (SNAPSHOT_CANVAS_LOGICAL_HEIGHT * scale).round().max(1.0) as u32,
        };

        tracing::debug!(
            win_x = rect.x,
            win_y = rect.y,
            bar_x = bar_rect.x,
            bar_y = bar_rect.y,
            bar_w = bar_rect.width,
            bar_h = bar_rect.height,
            scale,
            "positioned bar window before show"
        );
        Ok((bar_rect, scale))
    }
}
