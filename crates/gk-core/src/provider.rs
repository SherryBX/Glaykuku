//! Search provider trait, streaming result sink, trigger definition, and execution budget types.

use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::types::{ExecuteOutcome, Query, ResultItem};

/// Latency budget classification for a [`Provider`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderTier {
    /// Local in-memory index (apps, calculator, commands): default 8ms budget.
    #[default]
    Local,
    /// Local filesystem / Everything index: default 30ms budget.
    Files,
    /// Network or AI provider: default 600ms budget.
    Network,
    /// Explicit custom budget in milliseconds.
    Custom(u64),
}

impl ProviderTier {
    /// Default timeout budget for this tier.
    #[must_use]
    pub const fn default_budget(self) -> Duration {
        match self {
            Self::Local => Duration::from_millis(8),
            Self::Files => Duration::from_millis(30),
            Self::Network => Duration::from_millis(600),
            Self::Custom(ms) => Duration::from_millis(ms),
        }
    }

    /// Returns `true` if this provider participates in the fast first-frame local barrier.
    #[must_use]
    pub const fn is_local(self) -> bool {
        matches!(self, Self::Local)
    }
}

/// Prefix trigger routing a query directly to a specific provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trigger {
    /// Prefix string (e.g., `"="`, `">"`, `"f "`, `"cb "`, `"? "`, `"t "`).
    pub prefix: String,
    /// Localization key or fallback guidance copy shown when the query equals the prefix alone.
    pub hint: String,
    /// Whether this trigger routes exclusively (provider will not participate in global queries).
    #[serde(default)]
    pub prefix_only: bool,
}

impl Trigger {
    /// Creates a trigger definition.
    #[must_use]
    pub fn new(prefix: impl Into<String>, hint: impl Into<String>, prefix_only: bool) -> Self {
        Self {
            prefix: prefix.into(),
            hint: hint.into(),
            prefix_only,
        }
    }
}

/// Per-query execution context passed to every provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchContext {
    pub locale: String,
    pub max_results: usize,
}

impl Default for SearchContext {
    fn default() -> Self {
        Self {
            locale: "zh-CN".to_owned(),
            max_results: 20,
        }
    }
}

/// Errors produced during provider search or execution.
#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("provider search cancelled")]
    Cancelled,
    #[error("item not found: {0}")]
    ItemNotFound(String),
    #[error("action not found: {0}")]
    ActionNotFound(String),
    #[error("execution failed: {0}")]
    ExecutionFailed(String),
    #[error("internal provider error: {0}")]
    Internal(String),
}

/// Incremental batch envelope pushed from a single provider to the query engine.
#[derive(Debug, Clone)]
pub struct ProviderBatch {
    pub provider_id: String,
    pub items: Vec<ResultItem>,
}

/// Streaming sink allowing a provider to emit partial result batches before finishing.
#[derive(Debug, Clone)]
pub struct ResultSink {
    provider_id: String,
    tx: mpsc::Sender<ProviderBatch>,
    cancel: CancellationToken,
}

impl ResultSink {
    /// Creates a sink bound to `provider_id`, channel `tx`, and `cancel` token.
    #[must_use]
    pub fn new(
        provider_id: impl Into<String>,
        tx: mpsc::Sender<ProviderBatch>,
        cancel: CancellationToken,
    ) -> Self {
        Self {
            provider_id: provider_id.into(),
            tx,
            cancel,
        }
    }

    /// Sends a batch of items to the query engine.
    ///
    /// Returns `false` if the query was cancelled or the receiver was dropped, signaling the
    /// provider to abort early.
    pub async fn push(&self, items: Vec<ResultItem>) -> bool {
        if self.cancel.is_cancelled() || items.is_empty() {
            return !self.cancel.is_cancelled();
        }
        self.tx
            .send(ProviderBatch {
                provider_id: self.provider_id.clone(),
                items,
            })
            .await
            .is_ok()
    }

    /// Non-blocking variant of [`Self::push`] for synchronous providers.
    #[must_use]
    pub fn try_push(&self, items: Vec<ResultItem>) -> bool {
        if self.cancel.is_cancelled() || items.is_empty() {
            return !self.cancel.is_cancelled();
        }
        self.tx
            .try_send(ProviderBatch {
                provider_id: self.provider_id.clone(),
                items,
            })
            .is_ok()
    }
}

/// Unified search and action execution interface implemented by every built-in and plugin provider.
#[async_trait]
pub trait Provider: Send + Sync {
    /// Stable lowercase identifier (e.g., `"apps"`, `"calc"`, `"files"`).
    fn id(&self) -> &str;

    /// Human-readable display label for UI source badges.
    fn display_name(&self) -> &str {
        self.id()
    }

    /// Trigger prefixes that route directly to this provider.
    fn triggers(&self) -> &[Trigger] {
        &[]
    }

    /// Returns `true` when this provider should ONLY be queried via its triggers, never globally.
    fn prefix_only(&self) -> bool {
        false
    }

    /// Normalized provider priority in `[0.0, 1.0]` used in composite ranking and tie-breaking.
    fn priority(&self) -> f32 {
        0.5
    }

    /// Latency budget tier governing first-frame waiting and per-provider timeout.
    fn tier(&self) -> ProviderTier {
        ProviderTier::Local
    }

    /// Runs a cancellable search and pushes one or more result batches into `sink`.
    async fn search(
        &self,
        query: &Query,
        ctx: &SearchContext,
        sink: ResultSink,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError>;

    /// Executes `action_id` on `item_id`.
    async fn execute(
        &self,
        item_id: &str,
        action_id: &str,
    ) -> Result<ExecuteOutcome, ProviderError>;

    /// Optional background initialization hook called on startup.
    async fn warmup(&self) {}
}
