//! SQLite WAL-backed frecency persistence paired with a zero-I/O in-memory query cache.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gk_core::frecency::{now_epoch_secs, FrecencyCache, FrecencyRow};
use rusqlite::{params, Connection};
use thiserror::Error;
use tokio::task::JoinHandle;

/// Storage errors produced by [`FrecencyStore`].
#[derive(Debug, Error)]
pub enum FrecencyStorageError {
    #[error("failed to create storage directory: {0}")]
    Io(#[from] std::io::Error),
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

/// Resolves the canonical local SQLite path (`%LOCALAPPDATA%\Glaykuku\data.db`).
#[must_use]
pub fn default_data_db_path() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        if !local_app_data.trim().is_empty() {
            return PathBuf::from(local_app_data)
                .join("Glaykuku")
                .join("data.db");
        }
    }
    std::env::temp_dir().join("Glaykuku").join("data.db")
}

/// Persistent SQLite WAL frecency store with non-blocking in-memory read cache and batched flush.
pub struct FrecencyStore {
    cache: Arc<FrecencyCache>,
    conn: Arc<Mutex<Connection>>,
}

impl std::fmt::Debug for FrecencyStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrecencyStore")
            .field("cache", &self.cache)
            .finish_non_exhaustive()
    }
}

impl FrecencyStore {
    /// Opens or creates the SQLite database at `db_path` in WAL mode and hydrates the memory cache.
    ///
    /// # Errors
    /// Returns [`FrecencyStorageError`] if directory creation or SQLite initialization fails.
    pub fn open(db_path: &Path) -> Result<Self, FrecencyStorageError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        Self::init_connection(conn)
    }

    /// Creates an in-memory SQLite store (useful for ephemeral sessions and tests).
    ///
    /// # Errors
    /// Returns [`FrecencyStorageError`] if SQLite initialization fails.
    pub fn open_in_memory() -> Result<Self, FrecencyStorageError> {
        let conn = Connection::open_in_memory()?;
        Self::init_connection(conn)
    }

    fn init_connection(conn: Connection) -> Result<Self, FrecencyStorageError> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 3000;
             CREATE TABLE IF NOT EXISTS frecency (
                 prefix TEXT NOT NULL,
                 item_id TEXT NOT NULL,
                 count INTEGER NOT NULL,
                 last_used INTEGER NOT NULL,
                 PRIMARY KEY (prefix, item_id)
             );",
        )?;

        let cache = Arc::new(FrecencyCache::new());
        {
            let mut stmt =
                conn.prepare("SELECT prefix, item_id, count, last_used FROM frecency")?;
            let rows = stmt.query_map([], |row| {
                let count_i64: i64 = row.get(2)?;
                Ok(FrecencyRow {
                    prefix: row.get(0)?,
                    item_id: row.get(1)?,
                    count: u32::try_from(count_i64.max(0)).unwrap_or(u32::MAX),
                    last_used: row.get(3)?,
                })
            })?;
            let mut hydrated = Vec::new();
            for row in rows {
                hydrated.push(row?);
            }
            cache.load_rows(hydrated);
        }

        Ok(Self {
            cache,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Returns a handle to the non-blocking in-memory [`FrecencyCache`] for hot query paths.
    #[must_use]
    pub fn cache(&self) -> Arc<FrecencyCache> {
        Arc::clone(&self.cache)
    }

    /// Zero-I/O query-path lookup returning normalized frecency `[0.0, 1.0)`.
    #[must_use]
    pub fn score_for_query(&self, query: &str, item_id: &str) -> f32 {
        self.cache.score_for_query(query, item_id, now_epoch_secs())
    }

    /// Zero-I/O query-path lookup using an explicit timestamp `now_secs`.
    #[must_use]
    pub fn score_for_query_at(&self, query: &str, item_id: &str, now_secs: i64) -> f32 {
        self.cache.score_for_query(query, item_id, now_secs)
    }

    /// Records a selection into the in-memory cache (never blocks on disk I/O).
    pub fn record_selection(&self, query: &str, item_id: &str) {
        self.cache.record(query, item_id, now_epoch_secs());
    }

    /// Records a selection using an explicit UNIX timestamp (for deterministic tests).
    pub fn record_selection_at(&self, query: &str, item_id: &str, now_secs: i64) {
        self.cache.record(query, item_id, now_secs);
    }

    /// Flushes all pending dirty cache entries into SQLite inside a single transaction.
    ///
    /// # Errors
    /// Returns [`FrecencyStorageError`] if SQLite commit fails.
    pub fn flush(&self) -> Result<usize, FrecencyStorageError> {
        let dirty_rows = self.cache.drain_dirty_rows();
        if dirty_rows.is_empty() {
            return Ok(0);
        }
        let mut guard = self
            .conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let tx = guard.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO frecency (prefix, item_id, count, last_used)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(prefix, item_id) DO UPDATE SET
                   count = excluded.count,
                   last_used = excluded.last_used",
            )?;
            for row in &dirty_rows {
                stmt.execute(params![
                    row.prefix,
                    row.item_id,
                    i64::from(row.count),
                    row.last_used
                ])?;
            }
        }
        tx.commit()?;
        Ok(dirty_rows.len())
    }

    /// Spawns a background Tokio task flushing dirty records every `interval` (e.g., 2 seconds).
    #[must_use]
    pub fn spawn_periodic_flusher(self: &Arc<Self>, interval: Duration) -> JoinHandle<()> {
        let store = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                let s = Arc::clone(&store);
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(err) = s.flush() {
                        tracing::warn!(%err, "background frecency flush failed");
                    }
                })
                .await;
            }
        })
    }

    /// Clears all learned frecency data from both memory cache and SQLite table.
    ///
    /// # Errors
    /// Returns [`FrecencyStorageError`] if clearing the SQLite table fails.
    pub fn reset_learning(&self) -> Result<(), FrecencyStorageError> {
        self.cache.reset();
        let guard = self
            .conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.execute("DELETE FROM frecency", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_across_reopen_handles_concurrency_and_resets_cleanly() {
        let dir =
            std::env::temp_dir().join(format!("glaykuku-frecency-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db_path = dir.join("data.db");

        let t0 = 1_700_000_000_i64;
        {
            let store = Arc::new(FrecencyStore::open(&db_path).expect("open sqlite"));
            // Simulate concurrent writes across 4 threads
            let mut handles = Vec::new();
            for worker in 0..4 {
                let s = Arc::clone(&store);
                handles.push(std::thread::spawn(move || {
                    for i in 0..5 {
                        s.record_selection_at("vscode", "apps:vscode", t0 + worker * 10 + i);
                    }
                }));
            }
            for h in handles {
                h.join().expect("worker joined");
            }
            let flushed = store.flush().expect("flush succeeds");
            assert_eq!(flushed, 6); // prefixes: v, vs, vsc, vsco, vscod, vscode
        }

        // Reopen fresh from disk and verify hydration + decay
        let reopened = FrecencyStore::open(&db_path).expect("reopen sqlite");
        let fresh = reopened.score_for_query_at("vsc", "apps:vscode", t0 + 100);
        assert!(fresh > 0.85, "expected hydrated score > 0.85, got {fresh}");

        let after_30d = reopened.score_for_query_at("vsc", "apps:vscode", t0 + 30 * 86_400);
        assert!(
            after_30d < fresh,
            "expected 30d decay: {after_30d} < {fresh}"
        );

        reopened.reset_learning().expect("reset succeeds");
        assert_eq!(
            reopened.score_for_query_at("vsc", "apps:vscode", t0 + 100),
            0.0
        );

        drop(reopened);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
