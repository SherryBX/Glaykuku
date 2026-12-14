//! Thread-safe provider registry supporting enable/disable toggles, trigger overrides, and routing.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use gk_core::provider::{Provider, Trigger};
use gk_core::types::Query;

/// Trigger conflict descriptor detected when two enabled providers share an identical prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerConflict {
    pub prefix: String,
    pub first_provider: String,
    pub second_provider: String,
}

/// Resolution output for a raw input string routed through [`ProviderRegistry`].
pub struct RoutedQuery {
    pub query: Query,
    pub providers: Vec<Arc<dyn Provider>>,
    /// Guidance hint populated when the raw input matches a trigger prefix with empty body.
    pub trigger_hint: Option<String>,
}

struct RegisteredEntry {
    provider: Arc<dyn Provider>,
    enabled: bool,
    custom_triggers: Option<Vec<Trigger>>,
}

impl RegisteredEntry {
    fn effective_triggers(&self) -> Vec<Trigger> {
        self.custom_triggers
            .clone()
            .unwrap_or_else(|| self.provider.triggers().to_vec())
    }
}

/// Central registry managing active search providers and prefix trigger routing.
#[derive(Default)]
pub struct ProviderRegistry {
    entries: RwLock<Vec<RegisteredEntry>>,
}

impl std::fmt::Debug for ProviderRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        f.debug_struct("ProviderRegistry")
            .field("provider_count", &count)
            .finish()
    }
}

impl ProviderRegistry {
    /// Creates an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers (or replaces by `id`) a provider, enabled by default.
    pub fn register(&self, provider: Arc<dyn Provider>) {
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let id = provider.id().to_owned();
        if let Some(existing) = guard.iter_mut().find(|e| e.provider.id() == id) {
            existing.provider = provider;
        } else {
            guard.push(RegisteredEntry {
                provider,
                enabled: true,
                custom_triggers: None,
            });
        }
    }

    /// Enables or disables a registered provider by `provider_id`. Returns `false` if not found.
    pub fn set_enabled(&self, provider_id: &str, enabled: bool) -> bool {
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = guard.iter_mut().find(|e| e.provider.id() == provider_id) {
            entry.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// Returns whether `provider_id` is currently registered and enabled.
    #[must_use]
    pub fn is_enabled(&self, provider_id: &str) -> bool {
        let guard = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .iter()
            .find(|e| e.provider.id() == provider_id)
            .is_some_and(|e| e.enabled)
    }

    /// Overrides the trigger prefix list for `provider_id` (user-configurable triggers).
    pub fn set_custom_triggers(&self, provider_id: &str, triggers: Vec<Trigger>) -> bool {
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = guard.iter_mut().find(|e| e.provider.id() == provider_id) {
            entry.custom_triggers = Some(triggers);
            true
        } else {
            false
        }
    }

    /// Looks up a provider by `provider_id` regardless of enablement.
    #[must_use]
    pub fn get(&self, provider_id: &str) -> Option<Arc<dyn Provider>> {
        let guard = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .iter()
            .find(|e| e.provider.id() == provider_id)
            .map(|e| Arc::clone(&e.provider))
    }

    /// Resolves the provider owning a canonical `item_id` formatted as `"{provider_id}:{key}"`.
    #[must_use]
    pub fn provider_for_item_id(&self, item_id: &str) -> Option<Arc<dyn Provider>> {
        let (provider_id, _) = item_id.split_once(':')?;
        self.get(provider_id)
    }

    /// Lists all currently enabled providers.
    #[must_use]
    pub fn enabled_providers(&self) -> Vec<Arc<dyn Provider>> {
        let guard = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .iter()
            .filter(|e| e.enabled)
            .map(|e| Arc::clone(&e.provider))
            .collect()
    }

    /// Detects duplicate trigger prefixes across enabled providers (case-insensitive).
    #[must_use]
    pub fn detect_trigger_conflicts(&self) -> Vec<TriggerConflict> {
        let guard = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut seen: HashMap<String, String> = HashMap::new();
        let mut conflicts = Vec::new();
        for entry in guard.iter().filter(|e| e.enabled) {
            for trig in entry.effective_triggers() {
                let normalized = trig.prefix.to_ascii_lowercase();
                if let Some(first) = seen.get(&normalized) {
                    if first != entry.provider.id() {
                        conflicts.push(TriggerConflict {
                            prefix: trig.prefix,
                            first_provider: first.clone(),
                            second_provider: entry.provider.id().to_owned(),
                        });
                    }
                } else {
                    seen.insert(normalized, entry.provider.id().to_owned());
                }
            }
        }
        conflicts
    }

    /// Routes `raw` text to either a matched trigger provider or all global enabled providers.
    ///
    /// Longer trigger prefixes match before shorter ones (e.g., `"cb "` before `"c"`).
    /// When `raw` matches a trigger with an empty remainder, `trigger_hint` is populated so the
    /// UI chip can display provider guidance copy.
    #[must_use]
    pub fn route_query(&self, raw: &str, seq: u32, active_app: Option<String>) -> RoutedQuery {
        let guard = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let mut best_match: Option<(usize, Trigger, Arc<dyn Provider>)> = None;
        let raw_lower = raw.to_ascii_lowercase();

        for entry in guard.iter().filter(|e| e.enabled) {
            for trig in entry.effective_triggers() {
                if trig.prefix.is_empty() {
                    continue;
                }
                let prefix_lower = trig.prefix.to_ascii_lowercase();
                if raw_lower.starts_with(&prefix_lower) {
                    let len = trig.prefix.len();
                    let better = best_match
                        .as_ref()
                        .is_none_or(|(best_len, _, _)| len > *best_len);
                    if better {
                        best_match = Some((len, trig, Arc::clone(&entry.provider)));
                    }
                }
            }
        }

        if let Some((prefix_len, trig, provider)) = best_match {
            let body = raw[prefix_len..].trim().to_owned();
            let trigger_hint = if body.is_empty() {
                Some(trig.hint.clone())
            } else {
                None
            };
            let query = Query {
                raw: raw.to_owned(),
                text: body,
                seq,
                trigger: Some(trig.prefix),
                active_app,
            };
            return RoutedQuery {
                query,
                providers: vec![provider],
                trigger_hint,
            };
        }

        let providers = guard
            .iter()
            .filter(|e| e.enabled && !e.provider.prefix_only())
            .map(|e| Arc::clone(&e.provider))
            .collect();

        let query = Query {
            raw: raw.to_owned(),
            text: raw.trim().to_owned(),
            seq,
            trigger: None,
            active_app,
        };
        RoutedQuery {
            query,
            providers,
            trigger_hint: None,
        }
    }

    /// Calls [`Provider::warmup`] concurrently on all currently enabled providers.
    pub async fn warmup_all(&self) {
        let providers = self.enabled_providers();
        let mut handles = Vec::with_capacity(providers.len());
        for provider in providers {
            handles.push(tokio::spawn(async move {
                provider.warmup().await;
            }));
        }
        for handle in handles {
            let _ = handle.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use gk_core::provider::{ProviderError, ResultSink, SearchContext};
    use gk_core::types::{Action, ExecuteOutcome, ResultItem, ResultView};
    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;

    use super::*;

    struct MockBatchProvider {
        id: &'static str,
        triggers: Vec<Trigger>,
        prefix_only: bool,
        should_fail: bool,
        batches: usize,
        pushed_batches: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl Provider for MockBatchProvider {
        fn id(&self) -> &str {
            self.id
        }

        fn triggers(&self) -> &[Trigger] {
            &self.triggers
        }

        fn prefix_only(&self) -> bool {
            self.prefix_only
        }

        async fn search(
            &self,
            query: &Query,
            _ctx: &SearchContext,
            sink: ResultSink,
            cancel: CancellationToken,
        ) -> Result<(), ProviderError> {
            if self.should_fail {
                return Err(ProviderError::Internal("simulated failure".to_owned()));
            }
            for batch_idx in 0..self.batches {
                if cancel.is_cancelled() {
                    return Err(ProviderError::Cancelled);
                }
                let item = ResultItem {
                    id: ResultItem::make_id(self.id, &format!("{batch_idx}")),
                    provider_id: self.id.to_owned(),
                    title: format!("{} #{batch_idx}", query.text),
                    subtitle: None,
                    icon: None,
                    score: 0.9 - (batch_idx as f32 * 0.1),
                    completion: None,
                    actions: vec![Action::new("open", "Open")],
                    view: ResultView::Inline,
                    dedupe_key: None,
                    match_indices: Vec::new(),
                    provider_priority: self.priority(),
                };
                if !sink.push(vec![item]).await {
                    return Err(ProviderError::Cancelled);
                }
                self.pushed_batches.fetch_add(1, Ordering::Relaxed);
                tokio::task::yield_now().await;
            }
            Ok(())
        }

        async fn execute(
            &self,
            _item_id: &str,
            _action_id: &str,
        ) -> Result<ExecuteOutcome, ProviderError> {
            Ok(ExecuteOutcome::hide_and_restore())
        }
    }

    #[tokio::test]
    async fn mock_provider_supports_batching_cancellation_and_error_isolation() {
        let pushed = Arc::new(AtomicUsize::new(0));
        let ok_provider = Arc::new(MockBatchProvider {
            id: "ok",
            triggers: vec![],
            prefix_only: false,
            should_fail: false,
            batches: 3,
            pushed_batches: Arc::clone(&pushed),
        });
        let bad_provider = Arc::new(MockBatchProvider {
            id: "bad",
            triggers: vec![],
            prefix_only: false,
            should_fail: true,
            batches: 1,
            pushed_batches: Arc::new(AtomicUsize::new(0)),
        });

        // 1. Batched delivery succeeds cleanly
        let (tx, mut rx) = mpsc::channel(8);
        let cancel = CancellationToken::new();
        let query = Query::new("hello", 1);
        let ctx = SearchContext::default();
        let ok_res = ok_provider
            .search(
                &query,
                &ctx,
                ResultSink::new("ok", tx.clone(), cancel.clone()),
                cancel.clone(),
            )
            .await;
        assert!(ok_res.is_ok());

        // 2. Error from bad provider does not corrupt channel or affect ok provider results
        let bad_res = bad_provider
            .search(
                &query,
                &ctx,
                ResultSink::new("bad", tx, cancel.clone()),
                cancel,
            )
            .await;
        assert!(bad_res.is_err());

        let mut received = Vec::new();
        while let Some(batch) = rx.recv().await {
            received.extend(batch.items);
        }
        assert_eq!(received.len(), 3);
        assert_eq!(pushed.load(Ordering::Relaxed), 3);

        // 3. Pre-cancelled token prevents any batch from being pushed
        let cancelled_pushed = Arc::new(AtomicUsize::new(0));
        let cancel_provider = MockBatchProvider {
            id: "cancel_me",
            triggers: vec![],
            prefix_only: false,
            should_fail: false,
            batches: 5,
            pushed_batches: Arc::clone(&cancelled_pushed),
        };
        let (tx2, mut rx2) = mpsc::channel(8);
        let cancel2 = CancellationToken::new();
        cancel2.cancel();
        let res2 = cancel_provider
            .search(
                &query,
                &ctx,
                ResultSink::new("cancel_me", tx2, cancel2.clone()),
                cancel2,
            )
            .await;
        assert!(matches!(res2, Err(ProviderError::Cancelled)));
        assert_eq!(cancelled_pushed.load(Ordering::Relaxed), 0);
        assert!(rx2.recv().await.is_none());
    }

    #[test]
    fn registry_handles_enable_disable_triggers_and_conflict_detection() {
        let registry = ProviderRegistry::new();
        let apps = Arc::new(MockBatchProvider {
            id: "apps",
            triggers: vec![],
            prefix_only: false,
            should_fail: false,
            batches: 1,
            pushed_batches: Arc::new(AtomicUsize::new(0)),
        });
        let calc = Arc::new(MockBatchProvider {
            id: "calc",
            triggers: vec![Trigger::new("=", "输入要计算的表达式", false)],
            prefix_only: false,
            should_fail: false,
            batches: 1,
            pushed_batches: Arc::new(AtomicUsize::new(0)),
        });
        let files = Arc::new(MockBatchProvider {
            id: "files",
            triggers: vec![Trigger::new("f ", "输入文件名或路径", true)],
            prefix_only: true,
            should_fail: false,
            batches: 1,
            pushed_batches: Arc::new(AtomicUsize::new(0)),
        });

        registry.register(apps);
        registry.register(calc);
        registry.register(files);

        // Global query excludes prefix_only provider ("files")
        let global = registry.route_query("vscode", 1, None);
        let ids: Vec<&str> = global.providers.iter().map(|p| p.id()).collect();
        assert_eq!(ids, vec!["apps", "calc"]);
        assert!(global.trigger_hint.is_none());

        // Exact prefix trigger shows guidance hint and routes exclusively
        let exact_trig = registry.route_query("f ", 2, None);
        assert_eq!(exact_trig.providers.len(), 1);
        assert_eq!(exact_trig.providers[0].id(), "files");
        assert_eq!(exact_trig.trigger_hint.as_deref(), Some("输入文件名或路径"));
        assert!(exact_trig.query.text.is_empty());

        // Prefix trigger with body strips prefix
        let body_trig = registry.route_query("=2+2", 3, None);
        assert_eq!(body_trig.providers.len(), 1);
        assert_eq!(body_trig.providers[0].id(), "calc");
        assert_eq!(body_trig.query.text, "2+2");
        assert!(body_trig.trigger_hint.is_none());

        // Disabling provider removes it from routing
        assert!(registry.set_enabled("calc", false));
        assert!(!registry.is_enabled("calc"));
        let after_disable = registry.route_query("=2+2", 4, None);
        assert_eq!(after_disable.providers.len(), 1);
        assert_eq!(after_disable.providers[0].id(), "apps");

        // Conflict detection when two enabled providers share a trigger
        assert!(registry.set_enabled("calc", true));
        assert!(registry.set_custom_triggers("apps", vec![Trigger::new("=", "dup", false)]));
        let conflicts = registry.detect_trigger_conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].prefix, "=");
    }
}
