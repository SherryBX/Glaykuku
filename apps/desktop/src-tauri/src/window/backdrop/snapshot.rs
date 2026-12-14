//! SnapshotBlur backdrop provider (v1 default, ADR-0002).
//!
//! Captures the desktop region directly behind the bar before `show()`, runs 4× downsampled
//! two-pass box blur, stores the latest BMP frame in memory, and serves it over the custom
//! `gk-backdrop://` URI scheme (avoiding base64 strings over IPC).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use gk_core::blur::snapshot_blur_to_bmp;
use gk_core::geometry::PhysicalRect;

use crate::window::backdrop::{BackdropFrame, BackdropKind, BackdropProvider};

/// Custom URI scheme registered with Tauri for serving in-process blurred backdrop frames.
pub const BACKDROP_PROTOCOL_SCHEME: &str = "gk-backdrop";

#[derive(Debug, Default)]
struct StoredFrame {
    id: u64,
    bmp_bytes: Vec<u8>,
}

/// Process-local store holding only the latest SnapshotBlur BMP frame.
#[derive(Debug, Default)]
pub struct SnapshotFrameStore {
    next_id: AtomicU64,
    latest: Mutex<StoredFrame>,
}

impl SnapshotFrameStore {
    /// Creates an empty frame store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the current frame with `bmp_bytes` and returns its unique asset URL.
    #[must_use]
    pub fn store_frame(&self, bmp_bytes: Vec<u8>) -> String {
        let id = self.next_id.fetch_add(1, Ordering::AcqRel) + 1;
        let mut guard = self
            .latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.id = id;
        guard.bmp_bytes = bmp_bytes;
        format_frame_url(id)
    }

    /// Reads the stored BMP bytes if `requested_id` matches the active process frame.
    #[must_use]
    pub fn get_frame(&self, requested_id: u64) -> Option<Vec<u8>> {
        let guard = self
            .latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.id == requested_id && !guard.bmp_bytes.is_empty() {
            Some(guard.bmp_bytes.clone())
        } else {
            None
        }
    }
}

/// Formats the custom protocol URL consumed by WebView2 on Windows (`http://gk-backdrop.localhost/frame/<id>`).
#[must_use]
pub fn format_frame_url(frame_id: u64) -> String {
    #[cfg(windows)]
    {
        format!("http://{BACKDROP_PROTOCOL_SCHEME}.localhost/frame/{frame_id}")
    }
    #[cfg(not(windows))]
    {
        format!("{BACKDROP_PROTOCOL_SCHEME}://localhost/frame/{frame_id}")
    }
}

/// Parses the numeric frame ID from a `gk-backdrop` protocol request URI path (`/frame/<id>`).
#[must_use]
pub fn parse_frame_id_from_path(path: &str) -> Option<u64> {
    let trimmed = path.trim().trim_start_matches('/');
    let rest = trimmed.strip_prefix("frame/")?;
    rest.split('/').next()?.parse::<u64>().ok()
}

/// SnapshotBlur [`BackdropProvider`] implementation.
#[derive(Debug, Clone)]
pub struct SnapshotBackdropProvider {
    store: Arc<SnapshotFrameStore>,
}

impl SnapshotBackdropProvider {
    /// Creates a SnapshotBlur provider writing frames into `store`.
    #[must_use]
    pub fn new(store: Arc<SnapshotFrameStore>) -> Self {
        Self { store }
    }
}

impl BackdropProvider for SnapshotBackdropProvider {
    fn kind(&self) -> BackdropKind {
        BackdropKind::Snapshot
    }

    fn prepare(&self, bar_rect_physical: PhysicalRect) -> anyhow::Result<BackdropFrame> {
        #[cfg(windows)]
        let raw_bgra =
            crate::platform::windows::capture::capture_screen_region_bgra(bar_rect_physical)?;
        #[cfg(not(windows))]
        let raw_bgra = vec![
            32u8;
            (bar_rect_physical.width as usize)
                .saturating_mul(bar_rect_physical.height as usize)
                .saturating_mul(4)
        ];

        let bmp =
            snapshot_blur_to_bmp(&raw_bgra, bar_rect_physical.width, bar_rect_physical.height);
        if bmp.is_empty() {
            return Ok(BackdropFrame::None);
        }
        let asset_url = self.store.store_frame(bmp);
        Ok(BackdropFrame::Image { asset_url })
    }

    fn supports_live(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_and_serves_only_latest_frame_id() {
        let store = SnapshotFrameStore::new();
        let url1 = store.store_frame(b"BM1".to_vec());
        assert!(url1.ends_with("/frame/1"));
        assert_eq!(parse_frame_id_from_path("/frame/1"), Some(1));
        assert_eq!(store.get_frame(1), Some(b"BM1".to_vec()));

        let url2 = store.store_frame(b"BM2".to_vec());
        assert!(url2.ends_with("/frame/2"));
        assert_eq!(store.get_frame(1), None);
        assert_eq!(store.get_frame(2), Some(b"BM2".to_vec()));
        assert_eq!(parse_frame_id_from_path("/other/2"), None);
    }
}
