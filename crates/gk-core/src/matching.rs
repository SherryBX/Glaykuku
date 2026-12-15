//! High-speed fuzzy subsequence matching and highlight index extraction powered by `nucleo-matcher`.
//!
//! Designed for zero per-item heap allocation on 10k-entry hot loops (`<= 3 ms` budget).

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// Result of matching a query against a single candidate string.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchOutcome {
    /// Normalized relevance score in `(0.0, 1.0]`.
    pub score: f32,
    /// Sorted, deduplicated Unicode character indices matched in the target string.
    pub indices: Vec<u32>,
}

/// Reusable fuzzy matcher wrapping `nucleo_matcher::Matcher` and scratch UTF-32 buffer.
pub struct FuzzyMatcher {
    matcher: Matcher,
    haystack_buf: Vec<char>,
    indices_buf: Vec<u32>,
}

impl std::fmt::Debug for FuzzyMatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FuzzyMatcher").finish_non_exhaustive()
    }
}

impl Default for FuzzyMatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl FuzzyMatcher {
    /// Creates a new matcher using `nucleo-matcher`'s default config.
    #[must_use]
    pub fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            haystack_buf: Vec::with_capacity(128),
            indices_buf: Vec::with_capacity(32),
        }
    }

    /// Pre-parses `query` into a reusable smart-case fuzzy [`Pattern`].
    #[must_use]
    pub fn compile_pattern(query: &str) -> Pattern {
        Pattern::new(
            query,
            CaseMatching::Smart,
            Normalization::Smart,
            AtomKind::Fuzzy,
        )
    }

    /// Pre-parses `query` into a case-insensitive fuzzy [`Pattern`] for launcher search indexes.
    #[must_use]
    pub fn compile_pattern_ignore_case(query: &str) -> Pattern {
        Pattern::new(
            query,
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
        )
    }

    /// Matches a pre-compiled `pattern` (from `raw_query`) against `target`, returning normalized
    /// score in `(0.0, 1.0]` plus matched Unicode character indices.
    pub fn match_compiled(
        &mut self,
        raw_query: &str,
        pattern: &Pattern,
        target: &str,
    ) -> Option<MatchOutcome> {
        let trimmed_q = raw_query.trim();
        if trimmed_q.is_empty() || target.is_empty() {
            return None;
        }

        self.haystack_buf.clear();
        self.indices_buf.clear();
        let hay = Utf32Str::new(target, &mut self.haystack_buf);
        let raw_score = pattern.indices(hay, &mut self.matcher, &mut self.indices_buf)?;
        self.indices_buf.sort_unstable();
        self.indices_buf.dedup();

        let normalized = normalize_match_score(trimmed_q, target, raw_score, &self.indices_buf);
        Some(MatchOutcome {
            score: normalized,
            indices: self.indices_buf.clone(),
        })
    }

    /// Convenience one-shot match against a single `target`.
    pub fn score_and_indices(&mut self, query: &str, target: &str) -> Option<MatchOutcome> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return None;
        }
        let pattern = Self::compile_pattern(trimmed);
        self.match_compiled(trimmed, &pattern, target)
    }

    /// Fast score-only path without allocating an indices vector (for bulk pre-filtering).
    pub fn score_only(&mut self, raw_query: &str, pattern: &Pattern, target: &str) -> Option<f32> {
        let trimmed_q = raw_query.trim();
        if trimmed_q.is_empty() || target.is_empty() {
            return None;
        }
        self.haystack_buf.clear();
        let hay = Utf32Str::new(target, &mut self.haystack_buf);
        let raw_score = pattern.score(hay, &mut self.matcher)?;
        Some(normalize_score_fast(trimmed_q, target, raw_score))
    }
}

/// Checks whether a character at `idx` in `chars` starts a word boundary or camelCase hump.
#[inline]
fn is_word_boundary(chars: &[char], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let Some(&prev) = chars.get(idx - 1) else {
        return false;
    };
    let Some(&curr) = chars.get(idx) else {
        return false;
    };
    if prev.is_whitespace() || matches!(prev, '-' | '_' | '.' | '/' | '\\' | ':' | '(' | '[') {
        return true;
    }
    prev.is_lowercase() && curr.is_uppercase()
}

/// Normalizes raw `nucleo-matcher` score into `(0.0, 1.0]` with exact, prefix, and acronym boosts.
fn normalize_match_score(query: &str, target: &str, raw_score: u32, indices: &[u32]) -> f32 {
    let q_lower = query.to_lowercase();
    let t_lower = target.to_lowercase();

    if q_lower == t_lower {
        return 1.0;
    }

    let q_chars_len = q_lower.chars().count().max(1);
    let t_chars: Vec<char> = target.chars().collect();
    let t_len = t_chars.len().max(1);

    // Base asymptotic normalization of nucleo raw score.
    #[allow(clippy::cast_precision_loss)]
    let raw_f = raw_score as f32;
    #[allow(clippy::cast_precision_loss)]
    let expected_strong = (q_chars_len as f32).mul_add(22.0, 24.0);
    let mut score = (raw_f / (raw_f + expected_strong * 0.55)).clamp(0.05, 0.86);

    // Prefix bonus: stronger when target is concise relative to query, with a gentle lift
    // when the query matches a complete whitespace-delimited leading word (e.g. "obs" -> "OBS Studio").
    if t_lower.starts_with(&q_lower) {
        #[allow(clippy::cast_precision_loss)]
        let tightness = (q_chars_len as f32 / t_len as f32).clamp(0.0, 1.0);
        let whole_leading_word = t_chars
            .get(q_chars_len)
            .is_some_and(|ch| ch.is_whitespace());
        let prefix_score = if whole_leading_word && q_chars_len >= 2 {
            0.935 + 0.04 * tightness
        } else {
            0.84 + 0.13 * tightness
        };
        score = score.max(prefix_score);
    }

    // Word-boundary / camelCase acronym & compound word-prefix bonus
    // (e.g. `vsc` -> `Visual Studio Code`, `vscode` -> `V`+`S`+`Code`, `msedge` -> `M`+`s`+`Edge`).
    let initials: String = t_chars
        .iter()
        .enumerate()
        .filter(|&(idx, ch)| ch.is_alphanumeric() && is_word_boundary(&t_chars, idx))
        .flat_map(|(_, ch)| ch.to_lowercase())
        .collect();
    let is_compound_word_prefix = !indices.is_empty()
        && indices[0] == 0
        && indices.iter().enumerate().all(|(k, &idx)| {
            is_word_boundary(&t_chars, idx as usize) || (k > 0 && idx == indices[k - 1] + 1)
        });
    if initials == q_lower && q_chars_len >= 2 {
        score = score.max(0.94);
    } else if is_compound_word_prefix && q_chars_len >= 3 {
        score = score.max(0.92);
    } else if initials.starts_with(&q_lower) && q_chars_len >= 2 {
        score = score.max(0.86);
    } else if !indices.is_empty() {
        let boundary_hits = indices
            .iter()
            .filter(|&&i| is_word_boundary(&t_chars, i as usize))
            .count();
        #[allow(clippy::cast_precision_loss)]
        let boundary_ratio = boundary_hits as f32 / indices.len() as f32;
        if boundary_ratio >= 0.99 && indices.len() >= 2 {
            // Pure word-initial acronym match (e.g., ps -> PhotoShop)
            score = (score + 0.14).min(0.95);
        } else if boundary_ratio >= 0.5 {
            score = (score + 0.06 * boundary_ratio).min(0.94);
        }
    }

    // Mild compactness reward so shorter exact-fit titles beat sprawling sentences.
    #[allow(clippy::cast_precision_loss)]
    let brevity = (q_chars_len as f32 / t_len as f32).clamp(0.0, 1.0);
    (score + 0.025 * brevity).clamp(0.01, 0.995)
}

fn normalize_score_fast(query: &str, target: &str, raw_score: u32) -> f32 {
    if target.eq_ignore_ascii_case(query) {
        return 1.0;
    }
    let q_len = query.chars().count().max(1);
    let t_len = target.chars().count().max(1);
    #[allow(clippy::cast_precision_loss)]
    let raw_f = raw_score as f32;
    #[allow(clippy::cast_precision_loss)]
    let expected_strong = (q_len as f32).mul_add(22.0, 24.0);
    let mut score = (raw_f / (raw_f + expected_strong * 0.55)).clamp(0.05, 0.88);
    if target.len() >= query.len()
        && target
            .get(..query.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(query))
    {
        #[allow(clippy::cast_precision_loss)]
        let tightness = (q_len as f32 / t_len as f32).clamp(0.0, 1.0);
        score = score.max(0.84 + 0.13 * tightness);
    }
    score.clamp(0.01, 0.995)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_35_plus_fuzzy_acronym_camel_space_number_and_emoji_cases() {
        let mut m = FuzzyMatcher::new();

        let positive_cases: &[(&str, &str)] = &[
            // Exact & case-insensitive
            ("chrome", "Chrome"),
            ("Google Chrome", "Google Chrome"),
            ("NOTEPAD", "NOTEPAD"),
            // Acronyms & word boundaries
            ("vsc", "Visual Studio Code"),
            ("vscode", "Visual Studio Code"),
            ("ps", "Adobe Photoshop"),
            ("wt", "Windows Terminal"),
            ("msedge", "Microsoft Edge"),
            ("obs", "OBS Studio"),
            ("ff", "Mozilla Firefox"),
            ("tg", "Telegram Desktop"),
            ("dc", "Discord"),
            ("gh", "GitHub Desktop"),
            ("np", "Notepad++"),
            ("ws", "WebStorm"),
            // CamelCase humps
            ("gc", "GitCommit"),
            ("qec", "QueryEngineConfig"),
            ("bsm", "BarStateMachine"),
            ("hbb", "HostBackdropBrush"),
            ("cc", "ColorConverter"),
            // Spaces & multi-word
            ("vis code", "Visual Studio Code"),
            ("win term", "Windows Terminal"),
            ("task mgr", "Task Manager"),
            ("dev tools", "Developer Tools"),
            ("file exp", "File Explorer"),
            // Numbers & punctuation
            ("7z", "7-Zip File Manager"),
            ("365", "Microsoft 365"),
            ("win11", "Windows 11 Settings"),
            ("c++", "Visual C++ Redistributable"),
            ("v2.0", "Glaykuku v2.0"),
            // CJK & Unicode & Emoji
            ("微信", "微信 WeChat"),
            ("设置", "系统设置"),
            ("计算器", "Windows 计算器"),
            ("🎉", "🎉 Release Party"),
            ("🚀", "🚀 Launch Glaykuku"),
        ];

        assert!(positive_cases.len() >= 35);
        for &(query, target) in positive_cases {
            let res = m.score_and_indices(query, target);
            assert!(
                res.is_some(),
                "expected query '{query}' to match target '{target}'"
            );
            let out = res.expect("checked Some");
            assert!(
                out.score > 0.0 && out.score <= 1.0,
                "invalid score {} for '{query}' -> '{target}'",
                out.score
            );
            assert!(
                !out.indices.is_empty(),
                "expected non-empty highlight indices for '{query}' -> '{target}'"
            );
            // Indices must be valid char positions in target
            let max_idx = target.chars().count() as u32;
            assert!(out.indices.iter().all(|&i| i < max_idx));
        }
    }

    #[test]
    fn prefers_exact_then_prefix_then_acronym_over_scattered_match() {
        let mut m = FuzzyMatcher::new();

        let exact = m.score_and_indices("code", "Code").expect("exact");
        let prefix = m.score_and_indices("code", "Code Runner").expect("prefix");
        let scattered = m
            .score_and_indices("code", "My Custom Order Delivery Engine")
            .expect("scattered");
        assert!(exact.score > prefix.score, "{exact:?} vs {prefix:?}");
        assert!(
            prefix.score > scattered.score,
            "{prefix:?} vs {scattered:?}"
        );

        // Whole leading word beats mid-word prefix (e.g. "obs" -> "OBS Studio" > "Obsidian")
        let whole_word = m
            .score_and_indices("obs", "OBS Studio")
            .expect("obs studio");
        let mid_word = m.score_and_indices("obs", "Obsidian").expect("obsidian");
        assert!(
            whole_word.score > mid_word.score,
            "{whole_word:?} vs {mid_word:?}"
        );

        // Case-insensitive launcher pattern handles mixed-case queries reliably
        let pat_wech = FuzzyMatcher::compile_pattern_ignore_case("Wech");
        assert!(m.match_compiled("Wech", &pat_wech, "WeChat").is_some());
        let pat_qq = FuzzyMatcher::compile_pattern_ignore_case("Qq");
        assert!(m.match_compiled("Qq", &pat_qq, "QQ").is_some());

        let vsc_acronym = m
            .score_and_indices("vsc", "Visual Studio Code")
            .expect("vsc");
        let vsc_scattered = m
            .score_and_indices("vsc", "Device Service Checker Log")
            .expect("scattered");
        assert!(
            vsc_acronym.score > vsc_scattered.score,
            "acronym {vsc_acronym:?} should beat scattered {vsc_scattered:?}"
        );
    }

    #[test]
    fn enforces_smart_case_and_rejects_empty_or_non_matching_queries() {
        let mut m = FuzzyMatcher::new();
        assert!(m.score_and_indices("", "Chrome").is_none());
        assert!(m.score_and_indices("   ", "Chrome").is_none());
        assert!(m.score_and_indices("xyz123", "Chrome").is_none());
        // Smart case: uppercase letter in query requires case match
        assert!(m.score_and_indices("VSC", "visual studio code").is_none());
        assert!(m.score_and_indices("VSC", "Visual Studio Code").is_some());
    }
}
