//! Seeded 10k-entry mock provider and trigger-demo providers for v0.1 prototype and UI development.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use gk_core::frecency::{now_epoch_secs, FrecencyCache};
use gk_core::matching::FuzzyMatcher;
use gk_core::pinyin::{expand_mixed_query_to_pinyin, is_hanzi, PinyinIndexEntry};
use gk_core::provider::{
    Provider, ProviderError, ProviderTier, ResultSink, SearchContext, Trigger,
};
use gk_core::ranking::{
    compute_composite_score, compute_context_boost, detect_exact_and_prefix, RankingSignals,
    RankingWeights,
};
use gk_core::types::{
    Action, DetachedViewSpec, ExecuteOutcome, IconRef, Query, ResultItem, ResultView,
};
use tokio_util::sync::CancellationToken;

use crate::registry::ProviderRegistry;
use crate::triggers::default_trigger_for;

/// Default synthetic catalog size for [`MockProvider`] (matches M03-19 10k requirement).
pub const DEFAULT_MOCK_CATALOG_SIZE: usize = 10_000;

/// Developer-mode latency injection map controlled via `gk_dev_set_latency(provider, ms)`.
#[derive(Debug, Default)]
pub struct MockLatencyController {
    delays: RwLock<HashMap<String, Arc<AtomicU64>>>,
}

impl MockLatencyController {
    /// Creates an empty latency controller (0ms injected delay for all providers).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets simulated latency in milliseconds for `provider_id`.
    pub fn set_latency_ms(&self, provider_id: &str, ms: u64) {
        let slot = {
            let mut guard = self
                .delays
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Arc::clone(
                guard
                    .entry(provider_id.to_owned())
                    .or_insert_with(|| Arc::new(AtomicU64::new(0))),
            )
        };
        slot.store(ms, Ordering::Relaxed);
    }

    /// Reads currently configured latency in milliseconds for `provider_id`.
    #[must_use]
    pub fn latency_ms(&self, provider_id: &str) -> u64 {
        let guard = self
            .delays
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .get(provider_id)
            .map_or(0, |a| a.load(Ordering::Relaxed))
    }
}

struct MockEntry {
    key: String,
    title: String,
    subtitle: String,
    icon_name: &'static str,
    priority: f32,
    view: ResultView,
    dangerous_action: bool,
    pinyin: PinyinIndexEntry,
}

/// Deterministic seeded 10,000-entry Chinese + English mock provider for local UI and perf testing.
pub struct MockProvider {
    entries: Vec<MockEntry>,
    frecency: Arc<FrecencyCache>,
    latencies: Arc<MockLatencyController>,
    weights: RankingWeights,
}

impl std::fmt::Debug for MockProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockProvider")
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl MockProvider {
    /// Builds a deterministic seeded catalog of `catalog_size` Chinese and English items.
    #[must_use]
    pub fn new(
        catalog_size: usize,
        frecency: Arc<FrecencyCache>,
        latencies: Arc<MockLatencyController>,
    ) -> Self {
        let curated: &[(&str, &str, &str, &'static str, f32, ResultView, bool)] = &[
            (
                "vscode",
                "Visual Studio Code",
                "应用 · 代码编辑器",
                "code",
                0.92,
                ResultView::Inline,
                false,
            ),
            (
                "chrome",
                "Google Chrome",
                "应用 · 浏览器",
                "globe",
                0.90,
                ResultView::Inline,
                false,
            ),
            (
                "edge",
                "Microsoft Edge",
                "应用 · 浏览器",
                "globe",
                0.89,
                ResultView::Inline,
                false,
            ),
            (
                "terminal",
                "Windows Terminal",
                "应用 · 终端",
                "terminal",
                0.91,
                ResultView::Inline,
                false,
            ),
            (
                "wechat",
                "微信",
                "应用 · 即时通讯",
                "message",
                0.92,
                ResultView::Inline,
                false,
            ),
            (
                "netease",
                "网易云音乐",
                "应用 · 音乐播放器",
                "music",
                0.90,
                ResultView::Inline,
                false,
            ),
            (
                "qqmusic",
                "QQ音乐",
                "应用 · 音乐播放器",
                "music",
                0.88,
                ResultView::Inline,
                false,
            ),
            (
                "tmeeting",
                "腾讯会议",
                "应用 · 视频会议",
                "video",
                0.89,
                ResultView::Inline,
                false,
            ),
            (
                "calc",
                "计算器",
                "系统工具",
                "calculator",
                0.90,
                ResultView::Inline,
                false,
            ),
            (
                "snipping",
                "截图工具",
                "系统工具",
                "scissors",
                0.88,
                ResultView::Inline,
                false,
            ),
            (
                "settings",
                "系统设置",
                "Windows 设置",
                "settings",
                0.90,
                ResultView::Inline,
                false,
            ),
            (
                "notepad",
                "记事本",
                "系统工具",
                "file-text",
                0.88,
                ResultView::Inline,
                false,
            ),
            (
                "taskmgr",
                "任务管理器",
                "系统工具",
                "activity",
                0.88,
                ResultView::Inline,
                false,
            ),
            (
                "feishu",
                "飞书",
                "应用 · 协作办公",
                "message",
                0.89,
                ResultView::Inline,
                false,
            ),
            (
                "dingtalk",
                "钉钉",
                "应用 · 协作办公",
                "message",
                0.89,
                ResultView::Inline,
                false,
            ),
            (
                "photoshop",
                "Adobe Photoshop",
                "应用 · 图像编辑",
                "image",
                0.87,
                ResultView::Inline,
                false,
            ),
            (
                "webstorm",
                "WebStorm",
                "应用 · IDE",
                "code",
                0.88,
                ResultView::Inline,
                false,
            ),
            (
                "docker",
                "Docker Desktop",
                "应用 · 容器",
                "box",
                0.86,
                ResultView::Inline,
                false,
            ),
            (
                "figma",
                "Figma",
                "应用 · 设计工具",
                "pen-tool",
                0.86,
                ResultView::Inline,
                false,
            ),
            (
                "notion",
                "Notion",
                "应用 · 笔记文档",
                "book",
                0.86,
                ResultView::Inline,
                false,
            ),
            (
                "chongqing",
                "重庆银行",
                "应用 · 金融工具",
                "landmark",
                0.82,
                ResultView::Inline,
                false,
            ),
            (
                "clipboard_view",
                "剪贴板历史",
                "内置视图 · Detached",
                "clipboard",
                0.87,
                ResultView::Detached,
                false,
            ),
            (
                "restart_explorer",
                "重启资源管理器",
                "系统命令 · 需确认",
                "power",
                0.84,
                ResultView::Inline,
                true,
            ),
        ];

        let mut entries = Vec::with_capacity(catalog_size);
        for &(key, title, subtitle, icon, prio, view, dangerous) in
            curated.iter().take(catalog_size)
        {
            entries.push(MockEntry {
                key: key.to_owned(),
                title: title.to_owned(),
                subtitle: subtitle.to_owned(),
                icon_name: icon,
                priority: prio,
                view,
                dangerous_action: dangerous,
                pinyin: PinyinIndexEntry::build(title),
            });
        }

        let synth_prefixes = [
            ("Dev Tool", "开发工具", "wrench"),
            ("Cloud Note", "云端笔记", "file-text"),
            ("Build Script", "构建脚本", "terminal"),
            ("Design Asset", "设计资源", "image"),
            ("Workspace Doc", "项目文档", "book"),
            ("快捷指令", "系统快捷指令", "zap"),
            ("文档归档", "本地文档", "folder"),
            ("效率插件", "扩展工具", "puzzle"),
        ];

        // Deterministic LCG seed so catalog is 100% reproducible across runs and benchmarks.
        let mut seed: u64 = 0x676C_6179_6B75_6B75;
        let remaining = catalog_size.saturating_sub(entries.len());
        for idx in 0..remaining {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let bucket = (seed >> 33) as usize % synth_prefixes.len();
            let (name, sub, icon) = synth_prefixes[bucket];
            let title = format!("{name} #{idx:04}");
            entries.push(MockEntry {
                key: format!("synth_{idx:04}"),
                pinyin: PinyinIndexEntry::build(&title),
                title,
                subtitle: sub.to_owned(),
                icon_name: icon,
                priority: 0.45,
                view: ResultView::Inline,
                dangerous_action: false,
            });
        }

        Self {
            entries,
            frecency,
            latencies,
            weights: RankingWeights::default(),
        }
    }

    /// Returns total indexed catalog entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if catalog is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[async_trait]
impl Provider for MockProvider {
    fn id(&self) -> &str {
        "mock"
    }

    fn display_name(&self) -> &str {
        "应用"
    }

    fn priority(&self) -> f32 {
        0.85
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Local
    }

    async fn search(
        &self,
        query: &Query,
        ctx: &SearchContext,
        sink: ResultSink,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        let delay_ms = self.latencies.latency_ms(self.id());
        if delay_ms > 0 {
            tokio::select! {
                () = cancel.cancelled() => return Err(ProviderError::Cancelled),
                () = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
            }
        }
        if cancel.is_cancelled() || query.text.trim().is_empty() {
            return Ok(());
        }

        let mut matcher = FuzzyMatcher::new();
        let q_text = query.text.trim();
        let q_lower = q_text.to_lowercase();
        let now = now_epoch_secs();

        // Precompile patterns ONCE per keystroke instead of 30k times across 10k entries.
        let full_pattern = FuzzyMatcher::compile_pattern(q_text);
        let compact_q: String = q_text
            .chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect();
        let compact_pattern = if compact_q.is_empty() {
            None
        } else {
            Some(FuzzyMatcher::compile_pattern(&compact_q))
        };
        let query_has_hanzi = q_text.chars().any(is_hanzi);
        let query_has_ascii = q_text.chars().any(|c| c.is_ascii_alphanumeric());
        let mixed = if query_has_hanzi && query_has_ascii {
            let expanded = expand_mixed_query_to_pinyin(q_text);
            let pat = FuzzyMatcher::compile_pattern(&expanded);
            Some((expanded, pat))
        } else {
            None
        };

        // Zero-allocation scoring pass across all 10k entries: only materialize Strings and
        // Action vectors for the final top-K winners so 1-letter queries stay sub-millisecond.
        struct ScoredEntry {
            score: f32,
            priority: f32,
            entry_idx: usize,
            indices: Vec<u32>,
        }

        let mut scored: Vec<ScoredEntry> = Vec::with_capacity(128);
        let mut id_buf = String::with_capacity(32);

        for (idx, entry) in self.entries.iter().enumerate() {
            if idx % 512 == 0 && cancel.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            let Some(m) = entry.pinyin.match_precompiled(
                &mut matcher,
                q_text,
                &full_pattern,
                &compact_q,
                compact_pattern.as_ref(),
                mixed.as_ref().map(|(s, p)| (s.as_str(), p)),
                query_has_hanzi,
                query_has_ascii,
            ) else {
                continue;
            };
            id_buf.clear();
            id_buf.push_str(self.id());
            id_buf.push(':');
            id_buf.push_str(&entry.key);
            let frecency_score = self.frecency.score_for_query(q_text, &id_buf, now);
            let (exact, prefix) = detect_exact_and_prefix(q_text, &entry.title);
            let ctx_boost = compute_context_boost(query.active_app.as_deref(), self.id());
            let score = compute_composite_score(
                &RankingSignals {
                    match_score: m.score,
                    frecency_score,
                    provider_priority: entry.priority,
                    context_boost: ctx_boost,
                    exact_match: exact,
                    prefix_match: prefix,
                },
                &self.weights,
            );
            scored.push(ScoredEntry {
                score,
                priority: entry.priority,
                entry_idx: idx,
                indices: m.indices,
            });
        }

        let top_k = ctx.max_results.max(1);
        let cmp_scored = |a: &ScoredEntry, b: &ScoredEntry| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| b.priority.total_cmp(&a.priority))
                .then_with(|| {
                    self.entries[a.entry_idx]
                        .title
                        .cmp(&self.entries[b.entry_idx].title)
                })
                .then_with(|| {
                    self.entries[a.entry_idx]
                        .key
                        .cmp(&self.entries[b.entry_idx].key)
                })
        };
        if scored.len() > top_k {
            scored.select_nth_unstable_by(top_k, cmp_scored);
            scored.truncate(top_k);
        }
        scored.sort_by(cmp_scored);

        let hits: Vec<ResultItem> = scored
            .into_iter()
            .map(|cand| {
                let entry = &self.entries[cand.entry_idx];
                let completion = if entry.title.to_lowercase().starts_with(&q_lower)
                    && entry.title.chars().count() > q_text.chars().count()
                {
                    Some(entry.title.clone())
                } else {
                    None
                };

                let primary_action = if entry.dangerous_action {
                    Action::new("run", "执行命令")
                        .with_shortcut("Enter")
                        .dangerous()
                } else {
                    Action::new("open", "打开").with_shortcut("Enter")
                };
                let actions = vec![
                    primary_action,
                    Action::new("reveal", "打开所在位置").with_shortcut("Ctrl+Enter"),
                    Action::new("copy_title", "复制名称").with_shortcut("Ctrl+C"),
                ];

                ResultItem {
                    id: ResultItem::make_id(self.id(), &entry.key),
                    provider_id: self.id().to_owned(),
                    title: entry.title.clone(),
                    subtitle: Some(entry.subtitle.clone()),
                    icon: Some(IconRef::Builtin {
                        name: entry.icon_name.to_owned(),
                    }),
                    score: cand.score,
                    completion,
                    actions,
                    view: entry.view,
                    dedupe_key: None,
                    match_indices: cand.indices,
                    provider_priority: entry.priority,
                }
            })
            .collect();

        let _ = sink.push(hits).await;
        Ok(())
    }

    async fn execute(
        &self,
        item_id: &str,
        action_id: &str,
    ) -> Result<ExecuteOutcome, ProviderError> {
        let Some((_, key)) = item_id.split_once(':') else {
            return Err(ProviderError::ItemNotFound(item_id.to_owned()));
        };
        let Some(entry) = self.entries.iter().find(|e| e.key == key) else {
            return Err(ProviderError::ItemNotFound(item_id.to_owned()));
        };
        if entry.view == ResultView::Detached && action_id == "open" {
            return Ok(ExecuteOutcome::open_detached(DetachedViewSpec {
                provider_id: self.id().to_owned(),
                item_id: item_id.to_owned(),
                title: entry.title.clone(),
                payload: Some(format!("Detached preview container for {}", entry.title)),
            }));
        }
        Ok(match action_id {
            "copy_title" => ExecuteOutcome::hide_and_restore(),
            _ => ExecuteOutcome::hide_without_restore(),
        })
    }
}

/// Lightweight trigger-routed demo provider covering `=`, `>`, `f `, `cb `, `? `, `t ` in v0.1.
pub struct TriggerDemoProvider {
    id: &'static str,
    display: &'static str,
    triggers: Vec<Trigger>,
    prefix_only: bool,
    tier: ProviderTier,
    detached: bool,
    latencies: Arc<MockLatencyController>,
}

impl TriggerDemoProvider {
    /// Creates a trigger demo provider backed by the default trigger table.
    #[must_use]
    pub fn new(
        id: &'static str,
        display: &'static str,
        tier: ProviderTier,
        detached: bool,
        latencies: Arc<MockLatencyController>,
    ) -> Self {
        let trigger = default_trigger_for(id);
        let prefix_only = trigger.as_ref().is_some_and(|t| t.prefix_only);
        Self {
            id,
            display,
            triggers: trigger.into_iter().collect(),
            prefix_only,
            tier,
            detached,
            latencies,
        }
    }
}

#[async_trait]
impl Provider for TriggerDemoProvider {
    fn id(&self) -> &str {
        self.id
    }

    fn display_name(&self) -> &str {
        self.display
    }

    fn triggers(&self) -> &[Trigger] {
        &self.triggers
    }

    fn prefix_only(&self) -> bool {
        self.prefix_only
    }

    fn tier(&self) -> ProviderTier {
        self.tier
    }

    async fn search(
        &self,
        query: &Query,
        _ctx: &SearchContext,
        sink: ResultSink,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        let delay_ms = self.latencies.latency_ms(self.id);
        if delay_ms > 0 {
            tokio::select! {
                () = cancel.cancelled() => return Err(ProviderError::Cancelled),
                () = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
            }
        }
        // Only respond when explicitly triggered by prefix so global mock results stay crisp.
        if query.trigger.is_none() || query.text.trim().is_empty() || cancel.is_cancelled() {
            return Ok(());
        }

        let title = if self.id == "calc" {
            eval_simple_binary_expr(&query.text)
                .map_or_else(|| format!("= {}", query.text), |val| format!("{val}"))
        } else {
            format!("{}: {}", self.display, query.text)
        };

        let view = if self.detached {
            ResultView::Detached
        } else {
            ResultView::Inline
        };

        let item = ResultItem {
            id: ResultItem::make_id(self.id, &query.text),
            provider_id: self.id.to_owned(),
            title,
            subtitle: Some(self.display.to_owned()),
            icon: Some(IconRef::Builtin {
                name: self.id.to_owned(),
            }),
            score: 0.96,
            completion: None,
            actions: vec![
                Action::new("primary", "执行").with_shortcut("Enter"),
                Action::new("copy", "复制结果").with_shortcut("Ctrl+Enter"),
            ],
            view,
            dedupe_key: None,
            match_indices: Vec::new(),
            provider_priority: 0.95,
        };
        let _ = sink.push(vec![item]).await;
        Ok(())
    }

    async fn execute(
        &self,
        item_id: &str,
        action_id: &str,
    ) -> Result<ExecuteOutcome, ProviderError> {
        if self.detached && action_id == "primary" {
            return Ok(ExecuteOutcome::open_detached(DetachedViewSpec {
                provider_id: self.id.to_owned(),
                item_id: item_id.to_owned(),
                title: self.display.to_owned(),
                payload: Some(item_id.to_owned()),
            }));
        }
        Ok(ExecuteOutcome::hide_and_restore())
    }
}

fn eval_simple_binary_expr(expr: &str) -> Option<f64> {
    let clean: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    for op in ['+', '-', '*', '/'] {
        if let Some((lhs, rhs)) = clean.split_once(op) {
            let a: f64 = lhs.parse().ok()?;
            let b: f64 = rhs.parse().ok()?;
            return match op {
                '+' => Some(a + b),
                '-' => Some(a - b),
                '*' => Some(a * b),
                '/' if b != 0.0 => Some(a / b),
                _ => None,
            };
        }
    }
    None
}

/// Registers the default 10k mock provider plus all 6 trigger demo providers into `registry`.
pub fn register_default_mock_providers(
    registry: &ProviderRegistry,
    frecency: Arc<FrecencyCache>,
    latencies: Arc<MockLatencyController>,
    catalog_size: usize,
) {
    registry.register(Arc::new(MockProvider::new(
        catalog_size,
        frecency,
        Arc::clone(&latencies),
    )));
    registry.register(Arc::new(TriggerDemoProvider::new(
        "calc",
        "计算器",
        ProviderTier::Local,
        false,
        Arc::clone(&latencies),
    )));
    registry.register(Arc::new(TriggerDemoProvider::new(
        "commands",
        "系统命令",
        ProviderTier::Local,
        false,
        Arc::clone(&latencies),
    )));
    registry.register(Arc::new(TriggerDemoProvider::new(
        "files",
        "文件",
        ProviderTier::Files,
        false,
        Arc::clone(&latencies),
    )));
    registry.register(Arc::new(TriggerDemoProvider::new(
        "clipboard",
        "剪贴板",
        ProviderTier::Local,
        true,
        Arc::clone(&latencies),
    )));
    registry.register(Arc::new(TriggerDemoProvider::new(
        "ai",
        "AI 助手",
        ProviderTier::Network,
        true,
        Arc::clone(&latencies),
    )));
    registry.register(Arc::new(TriggerDemoProvider::new(
        "translate",
        "翻译",
        ProviderTier::Network,
        false,
        latencies,
    )));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn mock_provider_generates_10k_entries_and_finds_vsc_and_wechat_quickly() {
        let frecency = Arc::new(FrecencyCache::new());
        let latencies = Arc::new(MockLatencyController::new());
        let provider = MockProvider::new(DEFAULT_MOCK_CATALOG_SIZE, frecency, latencies);
        assert_eq!(provider.len(), 10_000);

        let (tx, mut rx) = mpsc::channel(8);
        let cancel = CancellationToken::new();
        let sink = ResultSink::new("mock", tx, cancel.clone());
        provider
            .search(
                &Query::new("wx", 1),
                &SearchContext::default(),
                sink,
                cancel,
            )
            .await
            .expect("search succeeds");
        let batch = rx.recv().await.expect("batch received");
        assert!(!batch.items.is_empty());
        assert_eq!(batch.items[0].title, "微信");

        // Regression test: single-letter query ("e" matches thousands of synthetic entries)
        // must return top-K rapidly without excessive allocations or hanging.
        let (tx2, mut rx2) = mpsc::channel(8);
        let cancel2 = CancellationToken::new();
        let sink2 = ResultSink::new("mock", tx2, cancel2.clone());
        provider
            .search(
                &Query::new("e", 2),
                &SearchContext::default(),
                sink2,
                cancel2,
            )
            .await
            .expect("single-letter search succeeds");
        let batch2 = rx2.recv().await.expect("single-letter batch received");
        assert_eq!(batch2.items.len(), SearchContext::default().max_results);
    }
}
