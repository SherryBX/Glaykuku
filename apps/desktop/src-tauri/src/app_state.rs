//! Shared application runtime state managed by Tauri.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gk_core::engine::{QueryEngine, QueryEngineConfig};
use gk_providers::local_windows::{
    register_real_windows_providers_with_scanner, WindowsAppsProvider,
};
use gk_providers::mock::{
    register_default_mock_providers, MockLatencyController, DEFAULT_MOCK_CATALOG_SIZE,
};
use gk_providers::registry::ProviderRegistry;
use gk_storage::frecency::{default_data_db_path, FrecencyStore};

use crate::hotkey::HotkeyManager;
use crate::logging::LogGuard;
use crate::metrics::MetricsStore;
use crate::window::backdrop::snapshot::SnapshotFrameStore;
use crate::window::bar::BarController;

#[cfg(windows)]
use crate::platform::windows::apps::NativeWindowsAppScanner;
#[cfg(windows)]
use crate::platform::windows::icons::IconCache;
#[cfg(windows)]
use crate::platform::windows::session::SessionWatcherHandle;

type ShutdownHook = Box<dyn FnOnce() + Send>;

/// Root Tauri managed state for Glaykuku.
pub struct AppState {
    pub bar: BarController,
    pub hotkey: HotkeyManager,
    pub metrics: MetricsStore,
    pub backdrop_frames: Arc<SnapshotFrameStore>,
    #[cfg(windows)]
    pub icon_cache: Arc<IconCache>,
    pub apps_provider: Option<Arc<WindowsAppsProvider>>,
    pub query_engine: Arc<QueryEngine>,
    pub providers: Arc<ProviderRegistry>,
    pub frecency: Arc<FrecencyStore>,
    pub dev_latencies: Arc<MockLatencyController>,
    #[cfg(windows)]
    session_watcher: Mutex<Option<SessionWatcherHandle>>,
    log_guard: Mutex<Option<LogGuard>>,
    shutdown_hooks: Mutex<Vec<ShutdownHook>>,
    shutting_down: AtomicBool,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("shutting_down", &self.shutting_down.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    /// Creates the default initialized application state.
    #[must_use]
    pub fn new() -> Self {
        Self::with_catalog_size(if cfg!(test) {
            64
        } else {
            DEFAULT_MOCK_CATALOG_SIZE
        })
    }

    /// Creates an application state with a configurable mock catalog size (faster in unit tests).
    #[must_use]
    pub fn with_catalog_size(catalog_size: usize) -> Self {
        let backdrop_frames = Arc::new(SnapshotFrameStore::new());
        let frecency = Arc::new(if cfg!(test) {
            FrecencyStore::open_in_memory().unwrap_or_else(|_| {
                panic!("in-memory SQLite initialization should not fail in tests")
            })
        } else {
            FrecencyStore::open(&default_data_db_path()).unwrap_or_else(|err| {
                tracing::warn!(%err, "failed to open persistent frecency DB; using in-memory fallback");
                FrecencyStore::open_in_memory()
                    .unwrap_or_else(|e| panic!("in-memory SQLite fallback failed: {e}"))
            })
        });
        let providers = Arc::new(ProviderRegistry::new());
        let dev_latencies = Arc::new(MockLatencyController::new());
        let apps_provider = if cfg!(test) {
            register_default_mock_providers(
                &providers,
                frecency.cache(),
                Arc::clone(&dev_latencies),
                catalog_size,
            );
            None
        } else {
            #[cfg(windows)]
            let scanner = Some(Arc::new(NativeWindowsAppScanner::new())
                as Arc<dyn gk_providers::local_windows::AppCatalogScanner>);
            #[cfg(not(windows))]
            let scanner = None;
            Some(register_real_windows_providers_with_scanner(
                &providers,
                frecency.cache(),
                scanner,
            ))
        };

        let engine_config = if cfg!(debug_assertions) {
            QueryEngineConfig {
                local_budget_override: Some(std::time::Duration::from_millis(100)),
                files_budget_override: Some(std::time::Duration::from_millis(160)),
                ..QueryEngineConfig::default()
            }
        } else {
            QueryEngineConfig {
                // Keep first_frame_budget at 12ms so fast queries still flush in ~1-2ms, while
                // giving Windows cold-wakeup scheduler jitter room so local apps never abort at 8ms.
                local_budget_override: Some(std::time::Duration::from_millis(45)),
                files_budget_override: Some(std::time::Duration::from_millis(90)),
                ..QueryEngineConfig::default()
            }
        };

        let state = Self {
            bar: BarController::with_backdrop_store(Arc::clone(&backdrop_frames)),
            hotkey: HotkeyManager::new(),
            metrics: MetricsStore::new(),
            backdrop_frames,
            #[cfg(windows)]
            icon_cache: Arc::new(IconCache::new()),
            apps_provider,
            query_engine: Arc::new(QueryEngine::new(engine_config)),
            providers,
            frecency: Arc::clone(&frecency),
            dev_latencies,
            #[cfg(windows)]
            session_watcher: Mutex::new(None),
            log_guard: Mutex::new(None),
            shutdown_hooks: Mutex::new(Vec::new()),
            shutting_down: AtomicBool::new(false),
        };

        // Ensure any buffered frecency records are flushed atomically to SQLite on exit.
        state.register_shutdown_hook(Box::new(move || {
            if let Err(err) = frecency.flush() {
                tracing::warn!(%err, "failed to flush frecency store on shutdown");
            }
        }));
        state
    }

    /// Stores the active [`LogGuard`] so `shutdown()` can explicitly drop & flush logs before exit.
    pub fn set_log_guard(&self, guard: LogGuard) {
        let mut slot = self
            .log_guard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = Some(guard);
    }

    /// Registers a one-shot cleanup hook (e.g. closing SQLite connections) executed during shutdown.
    pub fn register_shutdown_hook(&self, hook: ShutdownHook) {
        let mut hooks = self
            .shutdown_hooks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        hooks.push(hook);
    }

    /// Claims the one-time shutdown transition; returns `false` if shutdown already ran.
    pub fn begin_shutdown(&self) -> bool {
        !self.shutting_down.swap(true, Ordering::AcqRel)
    }

    /// Runs all registered shutdown hooks (LIFO) and flushes the log guard.
    pub fn drain_shutdown_hooks_and_flush_logs(&self) {
        let hooks: Vec<ShutdownHook> = {
            let mut guard = self
                .shutdown_hooks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            std::mem::take(&mut *guard)
        };
        for hook in hooks.into_iter().rev() {
            hook();
        }
        // Dropping `LogGuard` triggers `tracing_appender::non_blocking::WorkerGuard` flush.
        let mut log_slot = self
            .log_guard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = log_slot.take();
    }

    /// Registers the active Windows session/power/display watcher handle.
    #[cfg(windows)]
    pub fn set_session_watcher(&self, handle: SessionWatcherHandle) {
        let mut guard = self
            .session_watcher
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(handle);
    }

    /// Stops and drops any active Windows session watcher during shutdown.
    #[cfg(windows)]
    pub fn stop_session_watcher(&self) {
        let mut guard = self
            .session_watcher
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(mut handle) = guard.take() {
            handle.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    #[test]
    fn shutdown_is_idempotent_and_runs_hooks_in_lifo_order() {
        let state = AppState::new();
        let log = Arc::new(Mutex::new(Vec::<u32>::new()));
        let calls = Arc::new(AtomicUsize::new(0));

        for id in [1u32, 2u32] {
            let l = Arc::clone(&log);
            let c = Arc::clone(&calls);
            state.register_shutdown_hook(Box::new(move || {
                c.fetch_add(1, Ordering::Relaxed);
                l.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(id);
            }));
        }

        assert!(state.begin_shutdown());
        state.drain_shutdown_hooks_and_flush_logs();
        // Second shutdown attempt is ignored
        assert!(!state.begin_shutdown());

        assert_eq!(calls.load(Ordering::Relaxed), 2);
        let order = log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        assert_eq!(order, vec![2, 1]);
    }
}
