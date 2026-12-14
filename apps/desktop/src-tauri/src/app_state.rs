//! Shared application runtime state managed by Tauri.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::hotkey::HotkeyManager;
use crate::logging::LogGuard;
use crate::metrics::MetricsStore;
use crate::window::backdrop::snapshot::SnapshotFrameStore;
use crate::window::bar::BarController;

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
        let backdrop_frames = Arc::new(SnapshotFrameStore::new());
        Self {
            bar: BarController::with_backdrop_store(Arc::clone(&backdrop_frames)),
            hotkey: HotkeyManager::new(),
            metrics: MetricsStore::new(),
            backdrop_frames,
            #[cfg(windows)]
            session_watcher: Mutex::new(None),
            log_guard: Mutex::new(None),
            shutdown_hooks: Mutex::new(Vec::new()),
            shutting_down: AtomicBool::new(false),
        }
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
