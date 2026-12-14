//! Precomputed Chinese Pinyin indexing and matching (full pinyin, initials, polyphones, mixed).
//!
//! Precomputes up to 8 polyphone key combinations per title (`MAX_POLYPHONE_VARIANTS`) together
//! with character-index maps back to the original Unicode title so highlighted spans stay exact.

use nucleo_matcher::pattern::Pattern;
use pinyin::ToPinyinMulti;

use crate::matching::{FuzzyMatcher, MatchOutcome};

/// Hard ceiling on polyphone combinations per title to prevent combinatorial explosion.
pub const MAX_POLYPHONE_VARIANTS: usize = 8;

/// Single indexed ASCII key variant paired with an index map back to original title char offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinyinKeyVariant {
    /// Concatenated lowercase ASCII key (either full pinyin or initials).
    pub key: String,
    /// Maps each character index in `key` to its originating character index in `title`.
    pub char_map: Vec<u32>,
}

/// Precomputed pinyin search index entry for a single title string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinyinIndexEntry {
    pub title: String,
    pub has_hanzi: bool,
    pub full_variants: Vec<PinyinKeyVariant>,
    pub initial_variants: Vec<PinyinKeyVariant>,
}

/// Returns `true` if `ch` is a CJK Unified Ideograph (Hanzi).
#[inline]
#[must_use]
pub fn is_hanzi(ch: char) -> bool {
    matches!(ch as u32,
        0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF
        | 0x20000..=0x2A6DF
    )
}

#[derive(Debug, Clone)]
struct CharToken {
    orig_idx: u32,
    /// Distinct lowercase syllables (for Hanzi) or single ASCII/digit token.
    readings: Vec<String>,
}

impl PinyinIndexEntry {
    /// Precomputes full-pinyin and initial keys (with up to [`MAX_POLYPHONE_VARIANTS`] polyphone
    /// combinations) for `title`.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn build(title: impl Into<String>) -> Self {
        let title = title.into();
        let mut has_hanzi = false;
        let mut tokens: Vec<CharToken> = Vec::new();

        for (idx, ch) in title.chars().enumerate() {
            if let Some(multi) = ch.to_pinyin_multi() {
                has_hanzi = true;
                let mut readings: Vec<String> = Vec::new();
                for py in multi {
                    let plain = py.plain().to_ascii_lowercase();
                    if !plain.is_empty() && !readings.contains(&plain) {
                        readings.push(plain);
                    }
                }
                if readings.is_empty() {
                    readings.push(ch.to_lowercase().to_string());
                }
                tokens.push(CharToken {
                    orig_idx: idx as u32,
                    readings,
                });
            } else if ch.is_alphanumeric() {
                tokens.push(CharToken {
                    orig_idx: idx as u32,
                    readings: vec![ch.to_lowercase().to_string()],
                });
            }
        }

        if !has_hanzi {
            return Self {
                title,
                has_hanzi: false,
                full_variants: Vec::new(),
                initial_variants: Vec::new(),
            };
        }

        // Cartesian expansion capped strictly at MAX_POLYPHONE_VARIANTS (8).
        let mut full_acc: Vec<(String, Vec<u32>)> = vec![(String::new(), Vec::new())];
        let mut init_acc: Vec<(String, Vec<u32>)> = vec![(String::new(), Vec::new())];

        for tok in &tokens {
            if tok.readings.len() == 1 {
                let r = &tok.readings[0];
                let first_char = r.chars().next();
                for (s, map) in &mut full_acc {
                    s.push_str(r);
                    for _ in r.chars() {
                        map.push(tok.orig_idx);
                    }
                }
                if let Some(fc) = first_char {
                    for (s, map) in &mut init_acc {
                        s.push(fc);
                        map.push(tok.orig_idx);
                    }
                }
            } else {
                let mut next_full = Vec::with_capacity(
                    (full_acc.len() * tok.readings.len()).min(MAX_POLYPHONE_VARIANTS),
                );
                'outer_full: for (base_s, base_map) in &full_acc {
                    for r in &tok.readings {
                        if next_full.len() >= MAX_POLYPHONE_VARIANTS {
                            break 'outer_full;
                        }
                        let mut s = base_s.clone();
                        let mut map = base_map.clone();
                        s.push_str(r);
                        for _ in r.chars() {
                            map.push(tok.orig_idx);
                        }
                        next_full.push((s, map));
                    }
                }
                full_acc = next_full;

                let mut next_init = Vec::with_capacity(
                    (init_acc.len() * tok.readings.len()).min(MAX_POLYPHONE_VARIANTS),
                );
                let mut distinct_initials: Vec<char> = Vec::new();
                for r in &tok.readings {
                    if let Some(fc) = r.chars().next() {
                        if !distinct_initials.contains(&fc) {
                            distinct_initials.push(fc);
                        }
                    }
                }
                'outer_init: for (base_s, base_map) in &init_acc {
                    for &fc in &distinct_initials {
                        if next_init.len() >= MAX_POLYPHONE_VARIANTS {
                            break 'outer_init;
                        }
                        let mut s = base_s.clone();
                        let mut map = base_map.clone();
                        s.push(fc);
                        map.push(tok.orig_idx);
                        next_init.push((s, map));
                    }
                }
                init_acc = next_init;
            }
        }

        let full_variants = full_acc
            .into_iter()
            .map(|(key, char_map)| PinyinKeyVariant { key, char_map })
            .collect();
        let initial_variants = init_acc
            .into_iter()
            .map(|(key, char_map)| PinyinKeyVariant { key, char_map })
            .collect();

        Self {
            title,
            has_hanzi: true,
            full_variants,
            initial_variants,
        }
    }

    /// Matches `query` against the original title and all precomputed Pinyin keys (full, initials,
    /// and mixed Hanzi+Pinyin), returning the best score with highlight indices mapped back to the
    /// original title character positions.
    pub fn match_query(&self, matcher: &mut FuzzyMatcher, query: &str) -> Option<MatchOutcome> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return None;
        }
        let full_pattern = FuzzyMatcher::compile_pattern(trimmed);
        let compact_q: String = trimmed
            .chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect();
        let compact_pattern = if compact_q.is_empty() {
            None
        } else {
            Some(FuzzyMatcher::compile_pattern(&compact_q))
        };
        let query_has_hanzi = trimmed.chars().any(is_hanzi);
        let query_has_ascii = trimmed.chars().any(|c| c.is_ascii_alphanumeric());
        let mixed = if query_has_hanzi && query_has_ascii {
            let expanded = expand_mixed_query_to_pinyin(trimmed);
            let pat = FuzzyMatcher::compile_pattern(&expanded);
            Some((expanded, pat))
        } else {
            None
        };
        self.match_precompiled(
            matcher,
            trimmed,
            &full_pattern,
            &compact_q,
            compact_pattern.as_ref(),
            mixed.as_ref().map(|(s, p)| (s.as_str(), p)),
            query_has_hanzi,
            query_has_ascii,
        )
    }

    /// Zero-compilation hot-loop variant reusing precompiled `Pattern`s across thousands of entries.
    #[allow(clippy::too_many_arguments)]
    pub fn match_precompiled(
        &self,
        matcher: &mut FuzzyMatcher,
        trimmed: &str,
        full_pattern: &Pattern,
        compact_q: &str,
        compact_pattern: Option<&Pattern>,
        mixed_expanded: Option<(&str, &Pattern)>,
        query_has_hanzi: bool,
        query_has_ascii: bool,
    ) -> Option<MatchOutcome> {
        if trimmed.is_empty() {
            return None;
        }

        let mut best = matcher.match_compiled(trimmed, full_pattern, &self.title);
        if !self.has_hanzi {
            return best;
        }

        // Pure Hanzi query -> direct match on title only.
        if query_has_hanzi && !query_has_ascii {
            return best;
        }

        // Mixed Hanzi + ASCII query (e.g. "微x", "wei信", "qq音乐"):
        if query_has_hanzi && query_has_ascii {
            if !hanzi_subsequence_exists(trimmed, &self.title) {
                return best;
            }
            if let Some((expanded, pattern)) = mixed_expanded {
                for variant in &self.full_variants {
                    if let Some(m) = matcher.match_compiled(expanded, pattern, &variant.key) {
                        let mapped = map_indices_to_original(&m.indices, &variant.char_map);
                        let adjusted = (m.score * 0.96).clamp(0.01, 0.97);
                        update_best(&mut best, adjusted, mapped);
                    }
                }
            }
            return best;
        }

        // Pure ASCII / alphanumeric query (e.g., "wx", "weixin", "cq", "qqyy", "wyy").
        let Some(pattern) = compact_pattern else {
            return best;
        };
        if compact_q.is_empty() {
            return best;
        }

        // 1. Initials match (e.g., "wx" -> "微信", "wyy" -> "网易云音乐", "cq" -> "重庆").
        for (variant_idx, variant) in self.initial_variants.iter().enumerate() {
            if let Some(m) = matcher.match_compiled(compact_q, pattern, &variant.key) {
                let mapped = map_indices_to_original(&m.indices, &variant.char_map);
                let polyphone_penalty = if variant_idx == 0 { 0.0 } else { 0.05 };
                let bonus = if variant.key == compact_q {
                    0.95 - polyphone_penalty
                } else if variant.key.starts_with(compact_q) {
                    (m.score * 0.94).max(0.86) - polyphone_penalty
                } else {
                    m.score * 0.85 - polyphone_penalty
                };
                update_best(&mut best, bonus.clamp(0.01, 0.96), mapped);
            }
        }

        // 2. Full pinyin match (e.g., "weixin" -> "微信", "wangyiyun" -> "网易云音乐").
        for (variant_idx, variant) in self.full_variants.iter().enumerate() {
            if let Some(m) = matcher.match_compiled(compact_q, pattern, &variant.key) {
                let mapped = map_indices_to_original(&m.indices, &variant.char_map);
                let polyphone_penalty = if variant_idx == 0 { 0.0 } else { 0.04 };
                let bonus = if variant.key == compact_q {
                    0.97 - polyphone_penalty
                } else if variant.key.starts_with(compact_q) {
                    (m.score * 0.95).max(0.88) - polyphone_penalty
                } else {
                    m.score * 0.82 - polyphone_penalty
                };
                update_best(&mut best, bonus.clamp(0.01, 0.97), mapped);
            }
        }

        best
    }
}

fn hanzi_subsequence_exists(query: &str, title: &str) -> bool {
    let mut title_chars = title.chars();
    for qc in query.chars().filter(|&c| is_hanzi(c)) {
        let found = title_chars.by_ref().any(|tc| tc == qc);
        if !found {
            return false;
        }
    }
    true
}

/// Expands mixed Hanzi + ASCII query into lowercase primary pinyin for precompiled search.
#[must_use]
pub fn expand_mixed_query_to_pinyin(query: &str) -> String {
    let mut out = String::with_capacity(query.len() * 2);
    for ch in query.chars() {
        if let Some(multi) = ch.to_pinyin_multi() {
            if let Some(first) = multi.into_iter().next() {
                out.push_str(&first.plain().to_ascii_lowercase());
                continue;
            }
        }
        if !ch.is_whitespace() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

fn map_indices_to_original(key_indices: &[u32], char_map: &[u32]) -> Vec<u32> {
    let mut mapped: Vec<u32> = key_indices
        .iter()
        .filter_map(|&idx| char_map.get(idx as usize).copied())
        .collect();
    mapped.sort_unstable();
    mapped.dedup();
    mapped
}

fn update_best(best: &mut Option<MatchOutcome>, score: f32, indices: Vec<u32>) {
    if best.as_ref().is_none_or(|prev| score > prev.score) {
        *best = Some(MatchOutcome { score, indices });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_30_plus_chinese_pinyin_initial_polyphone_and_mixed_cases() {
        let mut matcher = FuzzyMatcher::new();

        let cases: &[(&str, &str)] = &[
            // 微信: full, initials, Hanzi, mixed
            ("wx", "微信"),
            ("weixin", "微信"),
            ("微信", "微信"),
            ("微x", "微信"),
            ("wei信", "微信"),
            // 网易云音乐
            ("wyy", "网易云音乐"),
            ("wyyyl", "网易云音乐"),
            ("wangyiyun", "网易云音乐"),
            ("wangyiyunyinle", "网易云音乐"),
            ("网易云", "网易云音乐"),
            // 重庆 (polyphone chong / zhong)
            ("cq", "重庆"),
            ("chongqing", "重庆"),
            ("zq", "重庆"),
            ("cqyh", "重庆银行"),
            // 腾讯会议
            ("txhy", "腾讯会议"),
            ("tengxunhuiyi", "腾讯会议"),
            ("腾讯hy", "腾讯会议"),
            // QQ音乐 (mixed ASCII + CJK)
            ("qqyy", "QQ音乐"),
            ("qqyinle", "QQ音乐"),
            ("qq音乐", "QQ音乐"),
            // Common Windows Chinese apps & utilities
            ("jsq", "计算器"),
            ("jisuanqi", "计算器"),
            ("jt", "截图工具"),
            ("jietu", "截图工具"),
            ("sz", "系统设置"),
            ("shezhi", "系统设置"),
            ("jsb", "记事本"),
            ("jishiben", "记事本"),
            ("rwglq", "任务管理器"),
            ("zyglq", "文件资源管理器"),
            ("bdss", "百度搜索"),
            ("bdwp", "百度网盘"),
            ("fs", "飞书"),
            ("feishu", "飞书"),
            ("dd", "钉钉"),
            ("dingding", "钉钉"),
            ("wps", "WPS Office 办公"),
        ];

        assert!(cases.len() >= 35);
        for &(query, title) in cases {
            let entry = PinyinIndexEntry::build(title);
            let res = entry.match_query(&mut matcher, query);
            assert!(
                res.is_some(),
                "expected pinyin query '{query}' to match '{title}' (initials={:?}, full={:?})",
                entry.initial_variants,
                entry.full_variants
            );
            let out = res.expect("checked Some");
            assert!(out.score > 0.0 && out.score <= 1.0);
            let max_idx = title.chars().count() as u32;
            assert!(
                !out.indices.is_empty() && out.indices.iter().all(|&i| i < max_idx),
                "invalid mapped indices {:?} for '{query}' -> '{title}'",
                out.indices
            );
        }
    }

    #[test]
    fn maps_pinyin_match_indices_accurately_back_to_original_title_chars() {
        let mut matcher = FuzzyMatcher::new();
        let entry = PinyinIndexEntry::build("微信");
        let wx = entry.match_query(&mut matcher, "wx").expect("wx");
        assert_eq!(wx.indices, vec![0, 1]);

        let mixed = entry.match_query(&mut matcher, "wei信").expect("wei信");
        assert_eq!(mixed.indices, vec![0, 1]);

        // False positive guard: mixed query literal Hanzi must exist in title
        let other = PinyinIndexEntry::build("未写");
        assert!(other.match_query(&mut matcher, "微x").is_none());
    }

    #[test]
    fn caps_polyphone_combinations_at_max_8_variants() {
        // Every character has multiple readings (重, 长, 行, 乐, 调)
        let entry = PinyinIndexEntry::build("重长行乐调重长行乐调");
        assert!(entry.full_variants.len() <= MAX_POLYPHONE_VARIANTS);
        assert!(entry.initial_variants.len() <= MAX_POLYPHONE_VARIANTS);
    }
}
