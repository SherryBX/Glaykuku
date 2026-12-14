//! Structured local file logging, log retention, and panic hook setup.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::Context;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

/// Number of days of daily log files retained locally.
pub const LOG_RETENTION_DAYS: u64 = 7;

/// Prefix of daily rotating log files.
pub const LOG_FILE_PREFIX: &str = "glaykuku.log";

/// Guard holding the non-blocking log writer thread alive for the process lifetime.
pub struct LogGuard {
    _worker_guard: WorkerGuard,
    log_dir: PathBuf,
}

impl LogGuard {
    /// Returns the directory where logs are written.
    #[must_use]
    pub fn log_dir(&self) -> &Path {
        &self.log_dir
    }
}

/// Resolves the local application log directory (`%LOCALAPPDATA%\Glaykuku\logs`).
#[must_use]
pub fn default_log_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        if !local_app_data.trim().is_empty() {
            return PathBuf::from(local_app_data).join("Glaykuku").join("logs");
        }
    }
    std::env::temp_dir().join("Glaykuku").join("logs")
}

/// Removes log files older than `keep_days` inside `log_dir`.
///
/// Only files whose name starts with [`LOG_FILE_PREFIX`] are eligible for deletion.
pub fn cleanup_old_logs(log_dir: &Path, keep_days: u64) -> usize {
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(keep_days.saturating_mul(86_400)))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return 0;
    };

    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.starts_with(LOG_FILE_PREFIX) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if modified < cutoff && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Builds the `EnvFilter` prioritizing `GK_LOG` and defaulting to `info`.
#[must_use]
pub fn build_env_filter() -> EnvFilter {
    if let Ok(value) = std::env::var("GK_LOG") {
        if !value.trim().is_empty() {
            if let Ok(filter) = EnvFilter::try_new(value) {
                return filter;
            }
        }
    }
    EnvFilter::new("info")
}

/// Initializes daily rotating local file logging and installs the global panic hook.
///
/// # Errors
/// Returns an error if the log directory cannot be created.
pub fn init_logging_in(log_dir: PathBuf) -> anyhow::Result<LogGuard> {
    std::fs::create_dir_all(&log_dir)
        .with_context(|| format!("failed to create log directory {}", log_dir.display()))?;

    let removed = cleanup_old_logs(&log_dir, LOG_RETENTION_DAYS);

    let file_appender = tracing_appender::rolling::daily(&log_dir, LOG_FILE_PREFIX);
    let (non_blocking, worker_guard) = tracing_appender::non_blocking(file_appender);

    let env_filter = build_env_filter();
    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_target(true)
        .with_writer(non_blocking);

    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_target(true)
        .with_writer(std::io::stderr);

    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(file_layer)
        .with(stderr_layer)
        .try_init();

    install_panic_hook();

    tracing::info!(
        log_dir = %log_dir.display(),
        removed_old_logs = removed,
        "Glaykuku logging initialized"
    );

    Ok(LogGuard {
        _worker_guard: worker_guard,
        log_dir,
    })
}

/// Initializes logging in [`default_log_dir`].
///
/// # Errors
/// Returns an error if the default log directory cannot be created.
pub fn init_logging() -> anyhow::Result<LogGuard> {
    init_logging_in(default_log_dir())
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let location = panic_info.location().map_or_else(
            || "unknown".to_owned(),
            |loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
        );
        let payload = if let Some(msg) = panic_info.payload().downcast_ref::<&str>() {
            (*msg).to_owned()
        } else if let Some(msg) = panic_info.payload().downcast_ref::<String>() {
            msg.clone()
        } else {
            "non-string panic payload".to_owned()
        };
        tracing::error!(target: "panic", %location, %payload, "unhandled panic occurred");
        default_hook(panic_info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_log_dir_targets_glaykuku_logs() {
        let dir = default_log_dir();
        let text = dir.to_string_lossy();
        assert!(text.contains("Glaykuku"));
        assert!(text.ends_with("logs"));
    }

    #[test]
    fn cleanup_old_logs_ignores_unrelated_files_and_keeps_recent() {
        let unique = format!(
            "glaykuku-log-test-{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let recent_log = dir.join("glaykuku.log.2099-01-01");
        let unrelated = dir.join("keep-me.txt");
        std::fs::write(&recent_log, "ok").expect("write log");
        std::fs::write(&unrelated, "ok").expect("write unrelated");

        let removed = cleanup_old_logs(&dir, LOG_RETENTION_DAYS);
        assert_eq!(removed, 0);
        assert!(recent_log.exists());
        assert!(unrelated.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn daily_appender_creates_log_file_in_temp_dir() {
        let unique = format!(
            "glaykuku-appender-test-{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        {
            use std::io::Write;
            let mut appender = tracing_appender::rolling::daily(&dir, LOG_FILE_PREFIX);
            writeln!(appender, "test log line").expect("write log line");
        }

        let files: Vec<_> = std::fs::read_dir(&dir)
            .expect("read dir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(LOG_FILE_PREFIX))
            .collect();
        assert_eq!(files.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
