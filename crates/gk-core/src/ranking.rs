//! Composite candidate ranking formula and configurable weights.
//!
//! Default formula (docs/02-architecture.md §5):
//! `score = 0.55 * match_score + 0.30 * frecency + 0.10 * provider_priority + 0.05 * context_boost`
//! plus bounded exact-match / prefix-match tie-lift bonuses.

use serde::{Deserialize, Serialize};

/// Configurable linear weights for composite candidate scoring.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RankingWeights {
    pub match_weight: f32,
    pub frecency_weight: f32,
    pub priority_weight: f32,
    pub context_weight: f32,
    pub exact_bonus: f32,
    pub prefix_bonus: f32,
}

impl Default for RankingWeights {
    fn default() -> Self {
        Self {
            match_weight: 0.55,
            frecency_weight: 0.30,
            priority_weight: 0.10,
            context_weight: 0.05,
            exact_bonus: 0.08,
            prefix_bonus: 0.04,
        }
    }
}

/// Normalized input signals `[0.0, 1.0]` for scoring a candidate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RankingSignals {
    pub match_score: f32,
    pub frecency_score: f32,
    pub provider_priority: f32,
    pub context_boost: f32,
    pub exact_match: bool,
    pub prefix_match: bool,
}

impl RankingSignals {
    /// Convenience constructor with default zero context/frecency and false bonuses.
    #[must_use]
    pub const fn new(match_score: f32, provider_priority: f32) -> Self {
        Self {
            match_score,
            frecency_score: 0.0,
            provider_priority,
            context_boost: 0.0,
            exact_match: false,
            prefix_match: false,
        }
    }
}

/// Computes the normalized composite relevance score in `[0.0, 1.0]`.
#[must_use]
pub fn compute_composite_score(signals: &RankingSignals, weights: &RankingWeights) -> f32 {
    let m = signals.match_score.clamp(0.0, 1.0);
    let f = signals.frecency_score.clamp(0.0, 1.0);
    let p = signals.provider_priority.clamp(0.0, 1.0);
    let c = signals.context_boost.clamp(0.0, 1.0);

    let weight_sum = (weights.match_weight
        + weights.frecency_weight
        + weights.priority_weight
        + weights.context_weight)
        .max(f32::EPSILON);

    let linear = (m * weights.match_weight
        + f * weights.frecency_weight
        + p * weights.priority_weight
        + c * weights.context_weight)
        / weight_sum;

    let bonus = if signals.exact_match {
        weights.exact_bonus
    } else if signals.prefix_match {
        weights.prefix_bonus
    } else {
        0.0
    };

    (linear + bonus).clamp(0.0, 1.0)
}

/// Computes foreground-application context affinity in `[0.0, 1.0]`.
///
/// For example, browser foreground windows boost `"bookmarks"` / `"web"` candidates, while IDE
/// foreground windows boost `"commands"` / `"files"` candidates.
#[must_use]
pub fn compute_context_boost(active_app: Option<&str>, provider_id: &str) -> f32 {
    let Some(app) = active_app.map(str::to_ascii_lowercase) else {
        return 0.0;
    };
    let is_browser = ["msedge", "chrome", "firefox", "brave", "arc", "edge"]
        .iter()
        .any(|b| app.contains(b));
    if is_browser && matches!(provider_id, "bookmarks" | "web" | "tabs") {
        return 1.0;
    }
    let is_ide = ["code", "webstorm", "idea", "devenv", "rider", "terminal"]
        .iter()
        .any(|ide| app.contains(ide));
    if is_ide && matches!(provider_id, "commands" | "files" | "snippets") {
        return 0.7;
    }
    0.0
}

/// Checks whether `query` is a case-insensitive exact or prefix match of `title`,
/// normalizing fullwidth ASCII and Chinese IME pinyin apostrophes (e.g. `ｑｑ`, `q'q`).
#[must_use]
pub fn detect_exact_and_prefix(query: &str, title: &str) -> (bool, bool) {
    let normalized_q = crate::search_index::normalize_query_text(query);
    let q = normalized_q.trim().to_lowercase();
    let t = title.trim().to_lowercase();
    if q.is_empty() || t.is_empty() {
        return (false, false);
    }
    if q == t {
        return (true, true);
    }
    let q_no_apos: String = q.chars().filter(|&c| c != '\'' && c != '’').collect();
    if !q_no_apos.is_empty() && q_no_apos == t {
        return (true, true);
    }
    if t.starts_with(&q) || (!q_no_apos.is_empty() && t.starts_with(&q_no_apos)) {
        (false, true)
    } else {
        (false, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_weights_match_spec_ratios_and_sum_to_one() {
        let w = RankingWeights::default();
        let sum = w.match_weight + w.frecency_weight + w.priority_weight + w.context_weight;
        assert!((sum - 1.0).abs() < 1e-6);
        assert!((w.match_weight - 0.55).abs() < 1e-6);
        assert!((w.frecency_weight - 0.30).abs() < 1e-6);
        assert!((w.priority_weight - 0.10).abs() < 1e-6);
        assert!((w.context_weight - 0.05).abs() < 1e-6);
    }

    #[test]
    fn frecency_and_context_boost_elevate_preferred_candidates() {
        let w = RankingWeights::default();
        let base = RankingSignals {
            match_score: 0.85,
            frecency_score: 0.0,
            provider_priority: 0.7,
            context_boost: 0.0,
            exact_match: false,
            prefix_match: true,
        };
        let learned = RankingSignals {
            frecency_score: 0.75,
            ..base
        };
        let contextual = RankingSignals {
            context_boost: compute_context_boost(Some("msedge.exe"), "bookmarks"),
            ..base
        };
        assert!(compute_composite_score(&learned, &w) > compute_composite_score(&base, &w));
        assert!(compute_composite_score(&contextual, &w) > compute_composite_score(&base, &w));
    }
}
