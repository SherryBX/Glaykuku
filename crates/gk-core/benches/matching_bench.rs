use criterion::{black_box, criterion_group, criterion_main, Criterion};
use gk_core::frecency::FrecencyCache;
use gk_core::matching::FuzzyMatcher;
use gk_core::merge::merge_and_sort;
use gk_core::pinyin::PinyinIndexEntry;
use gk_core::ranking::{
    compute_composite_score, detect_exact_and_prefix, RankingSignals, RankingWeights,
};
use gk_core::types::{Action, QueryBatch, ResultItem, ResultView};

fn generate_10k_titles() -> Vec<String> {
    let base = [
        "Visual Studio Code",
        "Google Chrome",
        "Microsoft Edge",
        "Windows Terminal",
        "Adobe Photoshop",
        "Slack Desktop",
        "Notion Workspace",
        "Figma Design",
        "Postman API Client",
        "Docker Desktop",
    ];
    let mut out = Vec::with_capacity(10_000);
    for i in 0..10_000usize {
        out.push(format!("{} {}", base[i % base.len()], i));
    }
    out
}

fn generate_2k_chinese_titles() -> Vec<String> {
    let base = [
        "微信",
        "网易云音乐",
        "重庆银行客户端",
        "腾讯会议",
        "QQ音乐",
        "计算器",
        "截图工具",
        "文件资源管理器",
        "飞书文档",
        "百度网盘",
    ];
    let mut out = Vec::with_capacity(2_000);
    for i in 0..2_000usize {
        out.push(format!("{}{}", base[i % base.len()], i));
    }
    out
}

fn bench_fuzzy_match_10k(c: &mut Criterion) {
    let titles = generate_10k_titles();
    let mut matcher = FuzzyMatcher::new();
    let pattern = FuzzyMatcher::compile_pattern("vsc");

    c.bench_function("fuzzy_match_10k_titles", |b| {
        b.iter(|| {
            let mut hits = 0usize;
            for title in &titles {
                if matcher.score_only("vsc", &pattern, title).is_some() {
                    hits += 1;
                }
            }
            black_box(hits)
        });
    });
}

fn bench_pinyin_index_2k(c: &mut Criterion) {
    let titles = generate_2k_chinese_titles();

    c.bench_function("pinyin_index_2k_chinese_titles", |b| {
        b.iter(|| {
            let indexed: Vec<PinyinIndexEntry> = titles
                .iter()
                .map(|t| PinyinIndexEntry::build(t.clone()))
                .collect();
            black_box(indexed.len())
        });
    });
}

fn bench_full_10k_query_rank_merge_serialize(c: &mut Criterion) {
    let mut titles = generate_10k_titles();
    // Mix in Chinese titles so Pinyin + ASCII paths both run across the 10k catalog.
    for (idx, t) in titles.iter_mut().enumerate().step_by(5) {
        *t = format!("微信工具集 {idx}");
    }
    let indexed: Vec<(String, PinyinIndexEntry)> = titles
        .into_iter()
        .enumerate()
        .map(|(i, t)| (format!("mock:{i}"), PinyinIndexEntry::build(t)))
        .collect();
    let frecency = FrecencyCache::new();
    frecency.record("vsc", "mock:0", 1_700_000_000);
    let weights = RankingWeights::default();
    let mut matcher = FuzzyMatcher::new();

    c.bench_function("full_10k_match_pinyin_rank_merge_serialize", |b| {
        b.iter(|| {
            let mut hits = Vec::with_capacity(64);
            for (id, entry) in &indexed {
                if let Some(m) = entry.match_query(&mut matcher, "vsc") {
                    let (exact, prefix) = detect_exact_and_prefix("vsc", &entry.title);
                    let f = frecency.score_for_query("vsc", id, 1_700_000_010);
                    let score = compute_composite_score(
                        &RankingSignals {
                            match_score: m.score,
                            frecency_score: f,
                            provider_priority: 0.85,
                            context_boost: 0.0,
                            exact_match: exact,
                            prefix_match: prefix,
                        },
                        &weights,
                    );
                    hits.push(ResultItem {
                        id: id.clone(),
                        provider_id: "mock".to_owned(),
                        title: entry.title.clone(),
                        subtitle: Some("App".to_owned()),
                        icon: None,
                        score,
                        completion: None,
                        actions: vec![Action::new("open", "Open")],
                        view: ResultView::Inline,
                        dedupe_key: None,
                        match_indices: m.indices,
                        provider_priority: 0.85,
                    });
                }
            }
            let top20 = merge_and_sort(hits, 20);
            let batch = QueryBatch {
                seq: 1,
                items: top20,
                done: true,
                hint: None,
            };
            let json = serde_json::to_string(&batch).unwrap_or_default();
            black_box(json.len())
        });
    });
}

criterion_group!(
    benches,
    bench_fuzzy_match_10k,
    bench_pinyin_index_2k,
    bench_full_10k_query_rank_merge_serialize
);
criterion_main!(benches);
