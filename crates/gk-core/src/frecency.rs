//! Pure platform-independent frecency decay math and in-memory hot-path cache.
//!
//! Tracks prefix -> item_id usage counts with exponential decay (14-day half-life):
//! `raw = count * 0.5^(delta_t / 14_days)`, saturated into `[0.0, 1.0)`.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Exponential decay half-life in seconds (14 days).
pub const HALF_LIFE_SECS: f64 = 14.0 * 86_400.0;
/// Maximum prefix length (in Unicode scalar values) indexed per query.
pub const MAX_PREFIX_LEN: usize = 6;

/// Single persisted frecency row matching SQLite table `frecency(prefix, item_id, count, last_used)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrecencyRow {
    pub prefix: String,
    pub item_id: String,
    pub count: u32,
    pub last_used: i64,
}

/// Returns current UNIX timestamp in seconds.
#[must_use]
#[allow(clippy::cast_possible_wrap)]
pub fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Extracts lowercased trimmed prefixes of length `1..=min(char_len, 6)`.
#[must_use]
pub fn extract_frecency_prefixes(query: &str) -> Vec<String> {
    let normalized = query.trim().to_lowercase();
    if normalized.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = normalized.chars().take(MAX_PREFIX_LEN).collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut buf = String::new();
    for ch in chars {
        buf.push(ch);
        out.push(buf.clone());
    }
    out
}

/// Computes raw exponentially-decayed frecency score for `count` uses `elapsed_secs` ago.
#[must_use]
pub fn decay_score(count: u32, elapsed_secs: f64) -> f64 {
    if count == 0 {
        return 0.0;
    }
    let dt = elapsed_secs.max(0.0);
    f64::from(count) * 0.5_f64.powf(dt / HALF_LIFE_SECS)
}

/// Smoothly saturates a non-negative raw frecency score into `[0.0, 1.0)`.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn normalize_frecency(raw: f64) -> f32 {
    if raw <= 0.0 || !raw.is_finite() {
        return 0.0;
    }
    (raw / (raw + 3.0)).clamp(0.0, 0.999) as f32
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    count: u32,
    last_used: i64,
}

/// Lock-light in-memory frecency cache designed to serve hot query lookups with zero disk I/O.
#[derive(Default)]
pub struct FrecencyCache {
    entries: RwLock<HashMap<(String, String), Entry>>,
    dirty: Mutex<HashSet<(String, String)>>,
}

impl std::fmt::Debug for FrecencyCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let len = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        f.debug_struct("FrecencyCache")
            .field("entries", &len)
            .finish()
    }
}

impl FrecencyCache {
    /// Creates an empty in-memory cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Hydrates the cache from persisted SQLite rows on startup (does not mark rows dirty).
    pub fn load_rows(&self, rows: impl IntoIterator<Item = FrecencyRow>) {
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for row in rows {
            guard.insert(
                (row.prefix, row.item_id),
                Entry {
                    count: row.count,
                    last_used: row.last_used,
                },
            );
        }
    }

    /// Records a user execution of `item_id` for `query` across all prefixes `1..=min(len, 6)`.
    pub fn record(&self, query: &str, item_id: &str, now_secs: i64) {
        let prefixes = extract_frecency_prefixes(query);
        if prefixes.is_empty() || item_id.trim().is_empty() {
            return;
        }
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut dirty = self
            .dirty
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        for prefix in prefixes {
            let key = (prefix, item_id.to_owned());
            let entry = guard.entry(key.clone()).or_insert(Entry {
                count: 0,
                last_used: now_secs,
            });
            entry.count = entry.count.saturating_add(1);
            entry.last_used = entry.last_used.max(now_secs);
            dirty.insert(key);
        }
    }

    /// Computes the normalized frecency score `[0.0, 1.0)` for `item_id` given `query` at `now_secs`.
    ///
    /// Exact normalized prefix (capped at 6 chars) carries full weight; shorter matching prefixes
    /// contribute smoothly decayed backup signal.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn score_for_query(&self, query: &str, item_id: &str, now_secs: i64) -> f32 {
        let prefixes = extract_frecency_prefixes(query);
        if prefixes.is_empty() {
            return 0.0;
        }
        let guard = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let mut total_raw = 0.0_f64;
        let last_idx = prefixes.len() - 1;
        for (idx, prefix) in prefixes.into_iter().enumerate() {
            if let Some(entry) = guard.get(&(prefix, item_id.to_owned())) {
                let elapsed = (now_secs - entry.last_used).max(0) as f64;
                // Exact prefix gets full weight; shorter prefixes give gentle secondary lift.
                let prefix_factor = if idx == last_idx { 1.0 } else { 0.25 };
                total_raw += decay_score(entry.count, elapsed) * prefix_factor;
            }
        }
        normalize_frecency(total_raw)
    }

    /// Drains modified entries for asynchronous SQLite batch persistence.
    #[must_use]
    pub fn drain_dirty_rows(&self) -> Vec<FrecencyRow> {
        let keys: Vec<(String, String)> = {
            let mut dirty = self
                .dirty
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            dirty.drain().collect()
        };
        if keys.is_empty() {
            return Vec::new();
        }
        let guard = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut rows = Vec::with_capacity(keys.len());
        for (prefix, item_id) in keys {
            if let Some(entry) = guard.get(&(prefix.clone(), item_id.clone())) {
                rows.push(FrecencyRow {
                    prefix,
                    item_id,
                    count: entry.count,
                    last_used: entry.last_used,
                });
            }
        }
        rows
    }

    /// Clears all cached entries and pending dirty keys.
    pub fn reset(&self) {
        self.entries
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.dirty
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ranking::{compute_composite_score, RankingSignals, RankingWeights};

    #[test]
    fn extracts_unicode_prefixes_capped_at_six_chars() {
        assert_eq!(
            extract_frecency_prefixes("  VSCode123 "),
            vec!["v", "vs", "vsc", "vsco", "vscod", "vscode"]
        );
        assert_eq!(
            extract_frecency_prefixes("网易云音乐"),
            vec!["网", "网易", "网易云", "网易云音", "网易云音乐"]
        );
        assert!(extract_frecency_prefixes("   ").is_empty());
    }

    #[test]
    fn three_selections_promote_item_to_first_and_30_days_decays_score() {
        let cache = FrecencyCache::new();
        let t0 = 1_700_000_000_i64;

        // Select "apps:secondary" 3 times for query "co"
        for i in 0..3 {
            cache.record("co", "apps:secondary", t0 + i * 10);
        }

        let f_learned = cache.score_for_query("co", "apps:secondary", t0 + 30);
        let f_unlearned = cache.score_for_query("co", "apps:primary", t0 + 30);
        assert!(f_learned > 0.5, "expected strong frecency, got {f_learned}");
        assert_eq!(f_unlearned, 0.0);

        let w = RankingWeights::default();
        let score_learned = compute_composite_score(
            &RankingSignals {
                match_score: 0.80,
                frecency_score: f_learned,
                provider_priority: 0.7,
                context_boost: 0.0,
                exact_match: false,
                prefix_match: true,
            },
            &w,
        );
        let score_unlearned = compute_composite_score(
            &RankingSignals {
                match_score: 0.90,
                frecency_score: f_unlearned,
                provider_priority: 0.8,
                context_boost: 0.0,
                exact_match: false,
                prefix_match: true,
            },
            &w,
        );
        assert!(
            score_learned > score_unlearned,
            "3x selected item ({score_learned}) should outrank unlearned ({score_unlearned})"
        );

        // 30 days later: 0.5^(30/14) ≈ 0.2264 -> significantly decayed
        let thirty_days_later = t0 + 30 * 86_400;
        let f_decayed = cache.score_for_query("co", "apps:secondary", thirty_days_later);
        assert!(
            f_decayed < f_learned * 0.45,
            "30-day decayed score {f_decayed} should be well below fresh {f_learned}"
        );
    }
}
