//! Concurrent, cancellable, budget-enforced query orchestration engine.
//!
//! Key guarantees:
//! - Starting query `seq` immediately cancels any in-flight `seq - 1` provider tasks.
//! - Stale `seq` batches are NEVER emitted to the UI callback.
//! - Fast local providers flush the first frame as soon as all local providers finish OR within
//!   `first_frame_budget` (default 12ms), without waiting for slow file/network providers.
//! - Slow providers merge incrementally (`done = false` -> `done = true`).
//! - Provider panics and errors are isolated per task and logged without crashing the engine.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::merge::merge_and_sort;
use crate::provider::{Provider, ProviderBatch, ProviderTier, ResultSink, SearchContext};
use crate::types::{Query, QueryBatch, ResultItem};

/// Timeout and capacity configuration for [`QueryEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryEngineConfig {
    /// Maximum wait for local providers before flushing the first frame (default 12ms).
    pub first_frame_budget: Duration,
    /// Maximum candidate items included in each emitted [`QueryBatch`].
    pub max_results: usize,
    /// Optional per-tier budget overrides.
    pub local_budget_override: Option<Duration>,
    pub files_budget_override: Option<Duration>,
    pub network_budget_override: Option<Duration>,
}

impl Default for QueryEngineConfig {
    fn default() -> Self {
        Self {
            first_frame_budget: Duration::from_millis(12),
            max_results: 20,
            local_budget_override: None,
            files_budget_override: None,
            network_budget_override: None,
        }
    }
}

impl QueryEngineConfig {
    /// Resolves the effective timeout budget for `tier`.
    #[must_use]
    pub const fn budget_for(&self, tier: ProviderTier) -> Duration {
        match tier {
            ProviderTier::Local => match self.local_budget_override {
                Some(d) => d,
                None => tier.default_budget(),
            },
            ProviderTier::Files => match self.files_budget_override {
                Some(d) => d,
                None => tier.default_budget(),
            },
            ProviderTier::Network => match self.network_budget_override {
                Some(d) => d,
                None => tier.default_budget(),
            },
            ProviderTier::Custom(_) => tier.default_budget(),
        }
    }
}

/// Shared coordinator managing active query sequence numbers, cancellation, and provider fan-out.
pub struct QueryEngine {
    config: QueryEngineConfig,
    active_seq: Arc<AtomicU32>,
    active_cancel: Mutex<Option<CancellationToken>>,
}

impl std::fmt::Debug for QueryEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueryEngine")
            .field("active_seq", &self.active_seq.load(Ordering::Relaxed))
            .field("config", &self.config)
            .finish()
    }
}

impl Default for QueryEngine {
    fn default() -> Self {
        Self::new(QueryEngineConfig::default())
    }
}

impl QueryEngine {
    /// Creates a new [`QueryEngine`] with `config`.
    #[must_use]
    pub fn new(config: QueryEngineConfig) -> Self {
        Self {
            config,
            active_seq: Arc::new(AtomicU32::new(0)),
            active_cancel: Mutex::new(None),
        }
    }

    /// Returns the currently active sequence number.
    #[must_use]
    pub fn active_seq(&self) -> u32 {
        self.active_seq.load(Ordering::Acquire)
    }

    /// Cancels any in-flight provider tasks (e.g. when the bar hides or input clears).
    pub fn cancel_current(&self) {
        let mut guard = self
            .active_cancel
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(token) = guard.take() {
            token.cancel();
        }
    }

    /// Dispatches a routed query across `providers`, immediately cancelling any older `seq`.
    ///
    /// Emits `QueryBatch` frames via `emit`, strictly dropping frames if a newer `seq` supersedes
    /// this query before emission.
    pub fn dispatch<F>(
        &self,
        query: Query,
        providers: Vec<Arc<dyn Provider>>,
        trigger_hint: Option<String>,
        ctx: SearchContext,
        emit: F,
    ) -> JoinHandle<()>
    where
        F: Fn(QueryBatch) + Send + Sync + 'static,
    {
        let seq = query.seq;

        // Atomically advance active_seq and swap cancellation token.
        let token = {
            let mut guard = self
                .active_cancel
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let prev_seq = self.active_seq.load(Ordering::Acquire);
            if seq < prev_seq {
                // Out-of-order stale dispatch: drop immediately without disturbing newer query.
                return tokio::spawn(async {});
            }
            self.active_seq.store(seq, Ordering::Release);
            if let Some(prev_token) = guard.take() {
                prev_token.cancel();
            }
            let next_token = CancellationToken::new();
            *guard = Some(next_token.clone());
            next_token
        };

        let active_seq = Arc::clone(&self.active_seq);
        let config = self.config;
        let emit = Arc::new(emit);

        tokio::spawn(async move {
            let is_still_current =
                || !token.is_cancelled() && active_seq.load(Ordering::Acquire) == seq;

            // Empty input: clear immediately with zero provider work.
            if query.raw.trim().is_empty() {
                if is_still_current() {
                    emit(QueryBatch {
                        seq,
                        items: Vec::new(),
                        done: true,
                        hint: None,
                    });
                }
                return;
            }

            // Exact trigger prefix with empty body: surface trigger hint immediately.
            if trigger_hint.is_some() && query.text.is_empty() {
                if is_still_current() {
                    emit(QueryBatch {
                        seq,
                        items: Vec::new(),
                        done: true,
                        hint: trigger_hint,
                    });
                }
                return;
            }

            if providers.is_empty() {
                if is_still_current() {
                    emit(QueryBatch {
                        seq,
                        items: Vec::new(),
                        done: true,
                        hint: None,
                    });
                }
                return;
            }

            enum EngineMsg {
                Batch(ProviderBatch),
                Finished { is_local: bool },
            }

            let (batch_tx, mut batch_rx) = mpsc::channel::<ProviderBatch>(64);
            let (msg_tx, mut msg_rx) = mpsc::channel::<EngineMsg>(128);

            // Forward raw ResultSink batches into unified EngineMsg channel.
            let forward_tx = msg_tx.clone();
            let forward_handle = tokio::spawn(async move {
                while let Some(batch) = batch_rx.recv().await {
                    if forward_tx.send(EngineMsg::Batch(batch)).await.is_err() {
                        break;
                    }
                }
            });

            let mut total_remaining = providers.len();
            let mut local_remaining = providers.iter().filter(|p| p.tier().is_local()).count();

            let shared_query = Arc::new(query);
            let shared_ctx = Arc::new(ctx);

            for provider in providers {
                let is_local = provider.tier().is_local();
                let budget = config.budget_for(provider.tier());
                let provider_id = provider.id().to_owned();
                let sink = ResultSink::new(provider_id.clone(), batch_tx.clone(), token.clone());
                let q = Arc::clone(&shared_query);
                let c = Arc::clone(&shared_ctx);
                let provider_cancel = token.child_token();
                let done_tx = msg_tx.clone();

                tokio::spawn(async move {
                    let inner_cancel = provider_cancel.clone();
                    let search_task =
                        tokio::spawn(
                            async move { provider.search(&q, &c, sink, inner_cancel).await },
                        );
                    let abort_handle = search_task.abort_handle();

                    tokio::select! {
                        () = provider_cancel.cancelled() => {
                            abort_handle.abort();
                        }
                        res = tokio::time::timeout(budget, search_task) => {
                            match res {
                                Ok(Ok(Ok(()))) => {}
                                Ok(Ok(Err(err))) => {
                                    tracing::debug!(provider = %provider_id, %err, "provider search returned error");
                                }
                                Ok(Err(join_err)) => {
                                    if join_err.is_panic() {
                                        tracing::error!(provider = %provider_id, "provider task panicked; isolated from engine");
                                    }
                                }
                                Err(_elapsed) => {
                                    abort_handle.abort();
                                    provider_cancel.cancel();
                                    tracing::debug!(provider = %provider_id, budget_ms = budget.as_millis(), "provider exceeded tier budget");
                                }
                            }
                        }
                    }
                    let _ = done_tx.send(EngineMsg::Finished { is_local }).await;
                });
            }

            // Drop extra sender handles so channel closes once all tasks finish.
            drop(batch_tx);
            drop(msg_tx);

            let mut accumulated: Vec<ResultItem> = Vec::new();
            let mut first_frame_sent = false;
            let mut dirty_since_emit = false;

            let deadline = tokio::time::sleep(config.first_frame_budget);
            tokio::pin!(deadline);

            loop {
                if !is_still_current() {
                    break;
                }

                tokio::select! {
                    biased;
                    () = token.cancelled() => {
                        break;
                    }
                    () = &mut deadline, if !first_frame_sent => {
                        first_frame_sent = true;
                        if is_still_current() {
                            let merged = merge_and_sort(accumulated.iter().cloned(), config.max_results);
                            emit(QueryBatch {
                                seq,
                                items: merged,
                                done: total_remaining == 0,
                                hint: None,
                            });
                            dirty_since_emit = false;
                        }
                        if total_remaining == 0 {
                            break;
                        }
                    }
                    maybe_msg = msg_rx.recv() => {
                        match maybe_msg {
                            Some(EngineMsg::Batch(batch)) => {
                                if !batch.items.is_empty() {
                                    accumulated.extend(batch.items);
                                    dirty_since_emit = true;
                                    if first_frame_sent && is_still_current() {
                                        let merged = merge_and_sort(accumulated.iter().cloned(), config.max_results);
                                        emit(QueryBatch {
                                            seq,
                                            items: merged,
                                            done: false,
                                            hint: None,
                                        });
                                        dirty_since_emit = false;
                                    }
                                }
                            }
                            Some(EngineMsg::Finished { is_local }) => {
                                total_remaining = total_remaining.saturating_sub(1);
                                if is_local {
                                    local_remaining = local_remaining.saturating_sub(1);
                                }

                                if total_remaining == 0 {
                                    // Drain any already-buffered batches from forwarder before final emit.
                                    while let Ok(EngineMsg::Batch(batch)) = msg_rx.try_recv() {
                                        accumulated.extend(batch.items);
                                    }
                                    if is_still_current() {
                                        let merged = merge_and_sort(accumulated.iter().cloned(), config.max_results);
                                        emit(QueryBatch {
                                            seq,
                                            items: merged,
                                            done: true,
                                            hint: None,
                                        });
                                    }
                                    break;
                                }

                                if !first_frame_sent && local_remaining == 0 && dirty_since_emit {
                                    first_frame_sent = true;
                                    if is_still_current() {
                                        let merged = merge_and_sort(accumulated.iter().cloned(), config.max_results);
                                        emit(QueryBatch {
                                            seq,
                                            items: merged,
                                            done: false,
                                            hint: None,
                                        });
                                        dirty_since_emit = false;
                                    }
                                }
                            }
                            None => {
                                if is_still_current() && (!first_frame_sent || dirty_since_emit) {
                                    let merged = merge_and_sort(accumulated.iter().cloned(), config.max_results);
                                    emit(QueryBatch {
                                        seq,
                                        items: merged,
                                        done: true,
                                        hint: None,
                                    });
                                }
                                break;
                            }
                        }
                    }
                }
            }

            forward_handle.abort();
        })
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;

    use super::*;
    use crate::provider::ProviderError;
    use crate::types::{Action, ExecuteOutcome, ResultView};

    struct TimedProvider {
        id: &'static str,
        tier: ProviderTier,
        delay: Duration,
        score: f32,
        should_panic: bool,
    }

    #[async_trait]
    impl Provider for TimedProvider {
        fn id(&self) -> &str {
            self.id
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
            if self.should_panic {
                panic!("simulated provider panic");
            }
            if !self.delay.is_zero() {
                tokio::select! {
                    () = cancel.cancelled() => return Err(ProviderError::Cancelled),
                    () = tokio::time::sleep(self.delay) => {}
                }
            }
            if cancel.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            let item = ResultItem {
                id: ResultItem::make_id(self.id, &query.text),
                provider_id: self.id.to_owned(),
                title: format!("{}:{}", self.id, query.text),
                subtitle: None,
                icon: None,
                score: self.score,
                completion: None,
                actions: vec![Action::new("open", "Open")],
                view: ResultView::Inline,
                dedupe_key: None,
                match_indices: Vec::new(),
                provider_priority: 0.5,
            };
            let _ = sink.push(vec![item]).await;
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

    #[tokio::test(start_paused = true)]
    async fn stale_seq_results_are_never_emitted() {
        let engine = QueryEngine::default();
        let emitted = Arc::new(Mutex::new(Vec::<QueryBatch>::new()));

        let slow = Arc::new(TimedProvider {
            id: "slow",
            tier: ProviderTier::Files,
            delay: Duration::from_millis(20),
            score: 0.8,
            should_panic: false,
        });
        let fast = Arc::new(TimedProvider {
            id: "fast",
            tier: ProviderTier::Local,
            delay: Duration::from_millis(1),
            score: 0.9,
            should_panic: false,
        });

        let e1 = Arc::clone(&emitted);
        let h1 = engine.dispatch(
            Query::new("old", 1),
            vec![Arc::clone(&slow) as Arc<dyn Provider>],
            None,
            SearchContext::default(),
            move |batch| {
                e1.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(batch);
            },
        );

        // Immediately supersede with seq=2
        let e2 = Arc::clone(&emitted);
        let h2 = engine.dispatch(
            Query::new("new", 2),
            vec![fast as Arc<dyn Provider>],
            None,
            SearchContext::default(),
            move |batch| {
                e2.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(batch);
            },
        );

        let _ = tokio::join!(h1, h2);

        let batches = emitted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(!batches.is_empty());
        assert!(
            batches.iter().all(|b| b.seq == 2),
            "stale seq leaked: {batches:?}"
        );
        assert!(batches.last().is_some_and(|b| b.done && b.items.len() == 1));
    }

    #[tokio::test(start_paused = true)]
    async fn slow_provider_does_not_block_fast_local_first_frame() {
        let engine = QueryEngine::default();
        let emitted = Arc::new(Mutex::new(Vec::<(Duration, QueryBatch)>::new()));
        let start = tokio::time::Instant::now();

        let local = Arc::new(TimedProvider {
            id: "apps",
            tier: ProviderTier::Local,
            delay: Duration::from_millis(2),
            score: 0.95,
            should_panic: false,
        });
        let slow_net = Arc::new(TimedProvider {
            id: "net",
            tier: ProviderTier::Network,
            delay: Duration::from_millis(80),
            score: 0.70,
            should_panic: false,
        });

        let log = Arc::clone(&emitted);
        let handle = engine.dispatch(
            Query::new("vscode", 7),
            vec![local as Arc<dyn Provider>, slow_net as Arc<dyn Provider>],
            None,
            SearchContext::default(),
            move |batch| {
                log.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push((start.elapsed(), batch));
            },
        );

        handle.await.expect("dispatch finishes");
        let events = emitted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(
            events.len() >= 2,
            "expected incremental batches, got {events:?}"
        );

        // First frame must arrive well within 12ms containing only local result (`done == false`)
        let (first_t, first_batch) = &events[0];
        assert!(
            *first_t <= Duration::from_millis(12),
            "first frame took {first_t:?}"
        );
        assert!(!first_batch.done);
        assert_eq!(first_batch.items.len(), 1);
        assert_eq!(first_batch.items[0].provider_id, "apps");

        // Final frame contains both merged results (`done == true`)
        let (_, last_batch) = events.last().expect("last batch exists");
        assert!(last_batch.done);
        assert_eq!(last_batch.items.len(), 2);
        assert_eq!(last_batch.items[0].provider_id, "apps");
        assert_eq!(last_batch.items[1].provider_id, "net");
    }

    #[tokio::test(start_paused = true)]
    async fn panicking_provider_is_isolated_from_healthy_providers() {
        let engine = QueryEngine::default();
        let emitted = Arc::new(Mutex::new(Vec::<QueryBatch>::new()));

        let panicker = Arc::new(TimedProvider {
            id: "broken",
            tier: ProviderTier::Local,
            delay: Duration::ZERO,
            score: 1.0,
            should_panic: true,
        });
        let healthy = Arc::new(TimedProvider {
            id: "apps",
            tier: ProviderTier::Local,
            delay: Duration::from_millis(1),
            score: 0.85,
            should_panic: false,
        });

        let log = Arc::clone(&emitted);
        let handle = engine.dispatch(
            Query::new("ok", 10),
            vec![panicker as Arc<dyn Provider>, healthy as Arc<dyn Provider>],
            None,
            SearchContext::default(),
            move |batch| {
                log.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(batch);
            },
        );

        handle.await.expect("engine recovers from provider panic");
        let batches = emitted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let final_batch = batches.last().expect("final batch emitted");
        assert!(final_batch.done);
        assert_eq!(final_batch.items.len(), 1);
        assert_eq!(final_batch.items[0].provider_id, "apps");
    }
}
