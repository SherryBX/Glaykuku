//! Moves and resizes the bar window in physical pixels before showing to avoid cross-monitor flicker.

use std::sync::Mutex;

use gk_core::geometry::{compute_bar_rect, BarLayoutSettings, PhysicalRect, PositionMode};
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::error::AppError;
use crate::platform::{default_monitor_provider, MonitorMetrics, MonitorProvider};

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

    /// Computes target physical rectangle for the monitor under the current cursor.
    #[must_use]
    pub fn resolve_target_rect(&self, settings: &BarLayoutSettings) -> Option<(PhysicalRect, f64)> {
        let metrics = self.provider.active_monitor_at_cursor()?;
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
    /// Returns the resolved DPI scale factor.
    ///
    /// # Errors
    /// Returns [`AppError`] if Tauri fails to set size or position.
    pub fn position_before_show(
        &self,
        window: &WebviewWindow,
        mode: PositionMode,
    ) -> Result<f64, AppError> {
        let settings = BarLayoutSettings {
            mode,
            ..BarLayoutSettings::default()
        };
        let Some((rect, scale)) = self.resolve_target_rect(&settings) else {
            return Ok(window.scale_factor().unwrap_or(1.0));
        };

        window
            .set_size(PhysicalSize::new(rect.width, rect.height))
            .map_err(|err| AppError::internal(format!("failed to size bar window: {err}")))?;
        window
            .set_position(PhysicalPosition::new(rect.x, rect.y))
            .map_err(|err| AppError::internal(format!("failed to position bar window: {err}")))?;

        tracing::debug!(
            x = rect.x,
            y = rect.y,
            width = rect.width,
            height = rect.height,
            scale,
            "positioned bar window before show"
        );
        Ok(scale)
    }
}
