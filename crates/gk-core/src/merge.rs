//! Deterministic multi-provider result merging, deduplication, and total-order sorting.
//!
//! Selection stability contract for incremental merges:
//! - The backend guarantees a strict deterministic total order:
//!   `(score DESC, provider_priority DESC, title ASC, id ASC)`.
//! - Deduplication collapses items sharing an identical normalized `dedupe_key` (or `id`),
//!   retaining whichever candidate ranks strictly higher under that same total order.
//! - The frontend MUST track user selection by [`ResultItem::id`] across incremental batches
//!   (`done == false` -> `done == true`) so late-arriving slow-provider items never jump the cursor.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::types::ResultItem;

#[inline]
fn sanitize_score(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        f32::NEG_INFINITY
    }
}

/// Deterministic total ordering for two [`ResultItem`] values:
/// `(score DESC, provider_priority DESC, title ASC, id ASC)`.
#[must_use]
pub fn compare_result_items(a: &ResultItem, b: &ResultItem) -> Ordering {
    sanitize_score(b.score)
        .total_cmp(&sanitize_score(a.score))
        .then_with(|| {
            sanitize_score(b.provider_priority).total_cmp(&sanitize_score(a.provider_priority))
        })
        .then_with(|| a.title.cmp(&b.title))
        .then_with(|| a.id.cmp(&b.id))
}

fn canonical_dedupe_key(item: &ResultItem) -> String {
    match item.dedupe_key.as_deref().map(str::trim) {
        Some(key) if !key.is_empty() => format!("k:{}", key.to_ascii_lowercase()),
        _ => format!("id:{}", item.id),
    }
}

/// Merges, deduplicates, sorts deterministically, and caps an arbitrary stream of candidate items.
///
/// Regardless of batch arrival order or interleaving across concurrent providers, identical input
/// multisets always yield bit-for-bit identical output vectors.
#[must_use]
pub fn merge_and_sort<I>(items: I, max_results: usize) -> Vec<ResultItem>
where
    I: IntoIterator<Item = ResultItem>,
{
    if max_results == 0 {
        return Vec::new();
    }

    let mut winners: HashMap<String, ResultItem> = HashMap::new();
    for item in items {
        let key = canonical_dedupe_key(&item);
        match winners.get(&key) {
            Some(existing) if compare_result_items(&item, existing) != Ordering::Less => {}
            _ => {
                winners.insert(key, item);
            }
        }
    }

    let mut merged: Vec<ResultItem> = winners.into_values().collect();
    merged.sort_by(compare_result_items);
    merged.truncate(max_results);
    merged
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::types::{Action, ResultView};

    fn make_item(
        id: &str,
        title: &str,
        score: f32,
        priority: f32,
        dedupe_key: Option<&str>,
    ) -> ResultItem {
        ResultItem {
            id: id.to_owned(),
            provider_id: id.split(':').next().unwrap_or("p").to_owned(),
            title: title.to_owned(),
            subtitle: None,
            icon: None,
            score,
            completion: None,
            actions: vec![Action::new("open", "Open")],
            view: ResultView::Inline,
            dedupe_key: dedupe_key.map(str::to_owned),
            match_indices: Vec::new(),
            provider_priority: priority,
        }
    }

    #[test]
    fn deduplicates_by_case_insensitive_key_retaining_highest_ranked_item() {
        let app = make_item(
            "apps:code",
            "Visual Studio Code",
            0.92,
            0.9,
            Some("C:\\VSCode\\Code.exe"),
        );
        let file = make_item(
            "files:code",
            "Code.exe",
            0.71,
            0.4,
            Some("c:\\vscode\\code.exe"),
        );
        let other = make_item("apps:calc", "Calculator", 0.92, 0.8, None);

        let out = merge_and_sort(vec![file, other, app], 10);
        let ids: Vec<&str> = out.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["apps:code", "apps:calc"]);
    }

    #[test]
    fn breaks_ties_deterministically_by_priority_title_then_id() {
        let a = make_item("p:2", "Alpha", 0.8, 0.5, None);
        let b = make_item("p:1", "Alpha", 0.8, 0.5, None);
        let c = make_item("p:3", "Beta", 0.8, 0.5, None);
        let d = make_item("p:4", "Zeta", 0.8, 0.9, None);

        let out = merge_and_sort(vec![c, a, b, d], 10);
        let ids: Vec<&str> = out.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["p:4", "p:1", "p:2", "p:3"]);
    }

    fn arb_item() -> impl Strategy<Value = ResultItem> {
        (
            "[a-z]{1,4}:[a-z0-9]{1,6}",
            "[A-Za-z0-9 ]{1,12}",
            0u16..=1000u16,
            0u8..=100u8,
            prop::option::of("[a-z]{1,4}"),
        )
            .prop_map(|(id, title, score_milli, prio_pct, dedupe)| {
                make_item(
                    &id,
                    &title,
                    f32::from(score_milli) / 1000.0,
                    f32::from(prio_pct) / 100.0,
                    dedupe.as_deref(),
                )
            })
    }

    proptest! {
        #[test]
        fn arrival_order_and_batch_chunking_produce_identical_sorted_output(
            items in prop::collection::vec(arb_item(), 0..40),
            seed in any::<u64>(),
            max_results in 1usize..30usize,
        ) {
            // Canonical reference run
            let expected = merge_and_sort(items.clone(), max_results);

            // Deterministic Fisher-Yates permutation using seed
            let mut shuffled = items.clone();
            let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            for i in (1..shuffled.len()).rev() {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                #[allow(clippy::cast_possible_truncation)]
                let j = (state as usize) % (i + 1);
                shuffled.swap(i, j);
            }

            let permuted = merge_and_sort(shuffled.clone(), max_results);
            prop_assert_eq!(&expected, &permuted);

            // Incremental two-stage merge (simulating slow provider arriving later)
            let mid = shuffled.len() / 2;
            let mut incremental = Vec::new();
            incremental.extend_from_slice(&shuffled[..mid]);
            let _first_frame = merge_and_sort(incremental.clone(), max_results);
            incremental.extend_from_slice(&shuffled[mid..]);
            let final_frame = merge_and_sort(incremental, max_results);
            prop_assert_eq!(&expected, &final_frame);
        }
    }
}
