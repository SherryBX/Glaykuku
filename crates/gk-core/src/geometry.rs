//! Pure DPI-aware bar geometry and multi-monitor positioning calculations.

use serde::{Deserialize, Serialize};

/// Default logical bar width (px), configurable between 560 and 880 in settings.
pub const DEFAULT_BAR_WIDTH: f64 = 680.0;
/// Fixed logical bar height (px).
pub const BAR_HEIGHT: f64 = 56.0;
/// Left and right shadow margin around the bar (logical px).
pub const WINDOW_MARGIN_X: f64 = 40.0;
/// Top shadow margin above the bar (logical px).
pub const WINDOW_MARGIN_TOP: f64 = 24.0;
/// Bottom shadow margin below the bar (logical px).
pub const WINDOW_MARGIN_BOTTOM: f64 = 56.0;
/// Default vertical offset ratio for the bar top edge inside monitor work area.
pub const TOP_RATIO_DEFAULT: f64 = 0.28;

/// Physical pixel rectangle on the virtual desktop (may contain negative coordinates on left/top monitors).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Monitor work area in physical virtual-screen pixels (excluding taskbar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WorkArea {
    /// Width of the work area in physical pixels.
    #[must_use]
    pub const fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    /// Height of the work area in physical pixels.
    #[must_use]
    pub const fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
}

/// Positioning strategy configured by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PositionMode {
    /// Horizontally centered; bar top placed at 28% of monitor work area height.
    Top28,
    /// Centered both horizontally and vertically in monitor work area (default).
    #[default]
    Center,
    /// Restores the last user-dragged physical outer-window top-left position, clamped to work area.
    Remembered { x: i32, y: i32 },
}

impl PositionMode {
    /// Parses a persisted string mode (`"center"`, `"top28"`), defaulting to [`PositionMode::Center`].
    #[must_use]
    pub fn from_config_str(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "top28" => Self::Top28,
            _ => Self::Center,
        }
    }
}

/// Bar layout parameters influencing window positioning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarLayoutSettings {
    pub bar_width: f64,
    pub mode: PositionMode,
}

impl Default for BarLayoutSettings {
    fn default() -> Self {
        Self {
            bar_width: DEFAULT_BAR_WIDTH,
            mode: PositionMode::Center,
        }
    }
}

/// Computes the physical outer-window rectangle (bar + shadow margins) for `work_area` at `scale`.
///
/// The bar itself is `settings.bar_width × 56` logical pixels; the outer native window adds
/// `40px` left/right, `24px` top, and `56px` bottom margins to host multi-layer drop shadows.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn compute_bar_rect(
    work_area: WorkArea,
    scale: f64,
    settings: &BarLayoutSettings,
) -> PhysicalRect {
    let safe_scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let bar_w = settings.bar_width.clamp(560.0, 880.0);

    let logical_win_w = bar_w + WINDOW_MARGIN_X * 2.0;
    let logical_win_h = BAR_HEIGHT + WINDOW_MARGIN_TOP + WINDOW_MARGIN_BOTTOM;

    let width = (logical_win_w * safe_scale).round().max(1.0) as u32;
    let height = (logical_win_h * safe_scale).round().max(1.0) as u32;

    let margin_x_px = (WINDOW_MARGIN_X * safe_scale).round() as i32;
    let margin_top_px = (WINDOW_MARGIN_TOP * safe_scale).round() as i32;
    let bar_h_px = (BAR_HEIGHT * safe_scale).round() as i32;
    let bar_w_px = (bar_w * safe_scale).round() as i32;

    let work_w = work_area.width().max(1);
    let work_h = work_area.height().max(1);

    let (raw_x, raw_y) = match settings.mode {
        PositionMode::Top28 => {
            let centered_x = work_area.left + (work_w - width as i32) / 2;
            let bar_top = work_area.top + (f64::from(work_h) * TOP_RATIO_DEFAULT).round() as i32;
            (centered_x, bar_top - margin_top_px)
        }
        PositionMode::Center => {
            let centered_x = work_area.left + (work_w - width as i32) / 2;
            let bar_top = work_area.top + (work_h - bar_h_px) / 2;
            (centered_x, bar_top - margin_top_px)
        }
        PositionMode::Remembered { x, y } => (x, y),
    };

    // Clamp so the visible bar (excluding transparent shadow margins) always stays inside work_area.
    let min_x = work_area.left - margin_x_px;
    let max_x = (work_area.right - bar_w_px - margin_x_px).max(min_x);
    let min_y = work_area.top - margin_top_px;
    let max_y = (work_area.bottom - bar_h_px - margin_top_px).max(min_y);

    PhysicalRect {
        x: raw_x.clamp(min_x, max_x),
        y: raw_y.clamp(min_y, max_y),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_HD: WorkArea = WorkArea {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    #[test]
    fn scales_dimensions_across_standard_windows_dpi_steps() {
        let settings = BarLayoutSettings::default();
        let expected = [
            (1.00, 760u32, 136u32),
            (1.25, 950, 170),
            (1.50, 1140, 204),
            (1.75, 1330, 238),
            (2.00, 1520, 272),
        ];

        for (scale, exp_w, exp_h) in expected {
            let rect = compute_bar_rect(FULL_HD, scale, &settings);
            assert_eq!(rect.width, exp_w, "width mismatch at scale {scale}");
            assert_eq!(rect.height, exp_h, "height mismatch at scale {scale}");

            // Default Center mode places bar vertically centered inside 0..1040
            let margin_top = (WINDOW_MARGIN_TOP * scale).round() as i32;
            let bar_h = (BAR_HEIGHT * scale).round() as i32;
            assert_eq!(
                rect.y + margin_top,
                (1040 - bar_h) / 2,
                "bar centered top mismatch at scale {scale}"
            );

            // Horizontally centered inside 0..1920
            let expected_x = (1920 - exp_w as i32) / 2;
            assert_eq!(rect.x, expected_x, "x mismatch at scale {scale}");
        }
    }

    #[test]
    fn supports_negative_coordinate_secondary_monitor() {
        let left_monitor = WorkArea {
            left: -2560,
            top: -120,
            right: 0,
            bottom: 1280,
        };
        let rect = compute_bar_rect(
            left_monitor,
            1.5,
            &BarLayoutSettings {
                bar_width: DEFAULT_BAR_WIDTH,
                mode: PositionMode::Top28,
            },
        );
        assert_eq!(rect.width, 1140);
        assert_eq!(rect.height, 204);
        // Horizontally centered inside [-2560, 0] -> -2560 + (2560 - 1140)/2 = -1850
        assert_eq!(rect.x, -1850);
        // Bar top at -120 + round(1400 * 0.28) = -120 + 392 = 272 -> window y = 272 - 36 = 236
        assert_eq!(rect.y, 236);
    }

    #[test]
    fn supports_center_and_clamps_remembered_position() {
        let center = compute_bar_rect(
            FULL_HD,
            1.0,
            &BarLayoutSettings {
                bar_width: DEFAULT_BAR_WIDTH,
                mode: PositionMode::Center,
            },
        );
        // bar top = (1040 - 56) / 2 = 492 -> window y = 492 - 24 = 468
        assert_eq!(center.y, 468);

        let clamped_offscreen = compute_bar_rect(
            FULL_HD,
            1.0,
            &BarLayoutSettings {
                bar_width: DEFAULT_BAR_WIDTH,
                mode: PositionMode::Remembered { x: 9999, y: -9999 },
            },
        );
        // Visible bar right edge <= 1920 -> x <= 1920 - 680 - 40 = 1200
        assert_eq!(clamped_offscreen.x, 1200);
        // Visible bar top edge >= 0 -> y >= -24
        assert_eq!(clamped_offscreen.y, -24);
    }
}
