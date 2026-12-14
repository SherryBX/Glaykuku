//! Local-only latency instrumentation (500-sample ring buffers, P50/P95/P99).
//!
//! Strictly local: zero telemetry is ever uploaded off the user's machine.

use std::collections::VecDeque;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::window::bar::FocusAcquisitionStats;

/// Capacity of each local latency ring buffer.
pub const METRICS_RING_CAPACITY: usize = 500;

/// Summary percentiles computed from a ring buffer of latency samples (milliseconds).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LatencySummary {
    pub count: u32,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

impl Default for LatencySummary {
    fn default() -> Self {
        Self {
            count: 0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            max_ms: 0.0,
        }
    }
}

/// Complete local performance report returned by `gk_dump_metrics`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MetricsSnapshot {
    pub bar_show: LatencySummary,
    pub bar_focus: LatencySummary,
    pub focus_direct: u32,
    pub focus_fallback: u32,
    pub focus_blocked: u32,
}

#[derive(Debug)]
struct RingBuffer {
    samples: VecDeque<f64>,
    capacity: usize,
}

impl RingBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(capacity),
            capacity: capacity.max(1),
        }
    }

    fn push(&mut self, value_ms: f64) {
        if !value_ms.is_finite() || value_ms < 0.0 {
            return;
        }
        if self.samples.len() >= self.capacity {
            let _ = self.samples.pop_front();
        }
        self.samples.push_back(value_ms);
    }

    fn summarize(&self) -> LatencySummary {
        if self.samples.is_empty() {
            return LatencySummary::default();
        }
        let mut sorted: Vec<f64> = self.samples.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        LatencySummary {
            count: u32::try_from(sorted.len()).unwrap_or(u32::MAX),
            p50_ms: percentile(&sorted, 0.50),
            p95_ms: percentile(&sorted, 0.95),
            p99_ms: percentile(&sorted, 0.99),
            max_ms: *sorted.last().unwrap_or(&0.0),
        }
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p.clamp(0.0, 1.0)).ceil() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[derive(Debug)]
struct MetricsInner {
    bar_show: RingBuffer,
    bar_focus: RingBuffer,
}

/// Thread-safe local metrics store owned by [`crate::app_state::AppState`].
#[derive(Debug)]
pub struct MetricsStore {
    inner: Mutex<MetricsInner>,
}

impl Default for MetricsStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsStore {
    /// Creates an empty local metrics store with [`METRICS_RING_CAPACITY`] samples per metric.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(MetricsInner {
                bar_show: RingBuffer::new(METRICS_RING_CAPACITY),
                bar_focus: RingBuffer::new(METRICS_RING_CAPACITY),
            }),
        }
    }

    /// Records a backend `bar.show` latency measurement in milliseconds.
    pub fn record_bar_show_ms(&self, duration_ms: f64) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.bar_show.push(duration_ms);
    }

    /// Records a frontend `bar:shown -> input focused` latency measurement in milliseconds.
    pub fn record_bar_focus_ms(&self, duration_ms: f64) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.bar_focus.push(duration_ms);
    }

    /// Computes a local percentile snapshot combined with focus acquisition counters.
    #[must_use]
    pub fn snapshot(&self, focus: FocusAcquisitionStats) -> MetricsSnapshot {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        MetricsSnapshot {
            bar_show: inner.bar_show.summarize(),
            bar_focus: inner.bar_focus.summarize(),
            focus_direct: u32::try_from(focus.direct).unwrap_or(u32::MAX),
            focus_fallback: u32::try_from(focus.fallback).unwrap_or(u32::MAX),
            focus_blocked: u32::try_from(focus.blocked).unwrap_or(u32::MAX),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gk_core::geometry::{compute_bar_rect, BarLayoutSettings, WorkArea};
    use std::time::Instant;

    #[test]
    fn ring_buffer_caps_at_500_and_computes_percentiles() {
        let store = MetricsStore::new();
        for i in 1..=600 {
            store.record_bar_show_ms(f64::from(i));
        }
        // Only samples 101..=600 remain
        let snap = store.snapshot(FocusAcquisitionStats {
            direct: 10,
            fallback: 2,
            blocked: 0,
        });
        assert_eq!(snap.bar_show.count, 500);
        assert!((snap.bar_show.p50_ms - 351.0).abs() <= 1.0);
        assert!((snap.bar_show.p95_ms - 576.0).abs() <= 1.0);
        assert!((snap.bar_show.p99_ms - 596.0).abs() <= 1.0);
        assert!((snap.bar_show.max_ms - 600.0).abs() < f64::EPSILON);
        assert_eq!(snap.focus_direct, 10);
        assert_eq!(snap.focus_fallback, 2);
    }

    #[test]
    fn positioning_and_state_machine_200_samples_well_under_50ms_p95() {
        let store = MetricsStore::new();
        let work = WorkArea {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1400,
        };
        let settings = BarLayoutSettings::default();
        let mut sm = crate::window::bar::BarStateMachine::new();

        for _ in 0..200 {
            let start = Instant::now();
            let _ = sm.request_show();
            let rect = compute_bar_rect(work, 1.5, &settings);
            std::hint::black_box(rect);
            let _ = sm.complete_show();
            store.record_bar_show_ms(start.elapsed().as_secs_f64() * 1000.0);

            let _ = sm.request_hide(crate::window::bar::HideReason::Esc);
            let _ = sm.complete_hide();
        }

        let snap = store.snapshot(FocusAcquisitionStats::default());
        assert_eq!(snap.bar_show.count, 200);
        assert!(
            snap.bar_show.p95_ms < 50.0,
            "expected P95 < 50ms, got {}ms",
            snap.bar_show.p95_ms
        );
    }
}
