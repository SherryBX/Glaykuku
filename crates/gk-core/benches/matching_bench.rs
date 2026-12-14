use criterion::{black_box, criterion_group, criterion_main, Criterion};
use gk_core::matching::FuzzyMatcher;
use gk_core::pinyin::PinyinIndexEntry;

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

criterion_group!(benches, bench_fuzzy_match_10k, bench_pinyin_index_2k);
criterion_main!(benches);
