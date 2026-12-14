use std::collections::HashMap;

use gk_core::matching::FuzzyMatcher;
use gk_core::merge::merge_and_sort;
use gk_core::pinyin::PinyinIndexEntry;
use gk_core::ranking::{
    compute_composite_score, compute_context_boost, detect_exact_and_prefix, RankingSignals,
    RankingWeights,
};
use gk_core::types::{Action, ResultItem, ResultView};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenFixture {
    catalog: Vec<CatalogItem>,
    cases: Vec<GoldenCase>,
}

#[derive(Debug, Deserialize)]
struct CatalogItem {
    id: String,
    provider: String,
    title: String,
    priority: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenCase {
    query: String,
    expected_top: String,
    #[serde(default)]
    active_app: Option<String>,
    #[serde(default)]
    frecency_boost: HashMap<String, f32>,
}

#[test]
fn golden_ranking_suite_passes_all_50_cases() {
    let fixture: GoldenFixture =
        serde_json::from_str(include_str!("ranking_golden.json")).expect("parse golden fixture");
    assert!(
        fixture.cases.len() >= 40,
        "golden suite must cover >= 40 queries"
    );

    let indexed: Vec<(&CatalogItem, PinyinIndexEntry)> = fixture
        .catalog
        .iter()
        .map(|item| (item, PinyinIndexEntry::build(&item.title)))
        .collect();

    let weights = RankingWeights::default();
    let mut matcher = FuzzyMatcher::new();

    for case in &fixture.cases {
        let mut candidates = Vec::new();
        for (item, py_entry) in &indexed {
            let Some(m) = py_entry.match_query(&mut matcher, &case.query) else {
                continue;
            };
            let (exact, prefix) = detect_exact_and_prefix(&case.query, &item.title);
            let frecency = case.frecency_boost.get(&item.id).copied().unwrap_or(0.0);
            let ctx_boost = compute_context_boost(case.active_app.as_deref(), &item.provider);
            let score = compute_composite_score(
                &RankingSignals {
                    match_score: m.score,
                    frecency_score: frecency,
                    provider_priority: item.priority,
                    context_boost: ctx_boost,
                    exact_match: exact,
                    prefix_match: prefix,
                },
                &weights,
            );
            candidates.push(ResultItem {
                id: item.id.clone(),
                provider_id: item.provider.clone(),
                title: item.title.clone(),
                subtitle: None,
                icon: None,
                score,
                completion: None,
                actions: vec![Action::new("open", "Open")],
                view: ResultView::Inline,
                dedupe_key: None,
                match_indices: m.indices,
                provider_priority: item.priority,
            });
        }

        let ranked = merge_and_sort(candidates, 5);
        assert!(
            !ranked.is_empty(),
            "golden query '{}' returned no results (expected '{}')",
            case.query,
            case.expected_top
        );
        assert_eq!(
            ranked[0].id,
            case.expected_top,
            "golden query '{}' ranked '{}' #1 instead of '{}'; top3={:?}",
            case.query,
            ranked[0].id,
            case.expected_top,
            ranked
                .iter()
                .take(3)
                .map(|r| (&r.id, r.score))
                .collect::<Vec<_>>()
        );
    }
}
