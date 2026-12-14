//! Win32 foreground window capture, safe focus restoration, and reliable activation.
//!
//! ## Microsoft `SetForegroundWindow` Foreground Activation Rules
//! Windows restricts which processes may call `SetForegroundWindow` to prevent background apps
//! from stealing focus. A process is permitted to set the foreground window when:
//! - It is the foreground process, was started by the foreground process, or received the last
//!   input event (including a registered global hotkey via `RegisterHotKey`).
//! - When another window holds a foreground lock or races the hotkey callback, temporarily
//!   attaching the current thread's input queue to the foreground window's thread via
//!   `AttachThreadInput(fg_tid, cur_tid, TRUE)` allows `SetForegroundWindow` + `BringWindowToTop`
//!   to succeed. The attachment MUST always be released (`AttachThreadInput(..., FALSE)`), which
//!   is enforced here by [`ThreadInputAttachGuard`].
//! - **UIPI known limitation**: When an administrator-elevated window is in the foreground and
//!   Glaykuku runs as a standard per-user process, Windows UIPI blocks `AttachThreadInput` and
//!   focus claims may fail; this is logged and surfaced as a documented limitation.

use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
    SetForegroundWindow,
};

use crate::platform::{FocusAcquisitionPath, FocusProvider, WindowToken};

/// RAII guard guaranteeing `AttachThreadInput(..., FALSE)` always executes on drop.
struct ThreadInputAttachGuard {
    from_thread: u32,
    to_thread: u32,
    attached: bool,
}

impl ThreadInputAttachGuard {
    fn attach(from_thread: u32, to_thread: u32) -> Self {
        if from_thread == 0 || to_thread == 0 || from_thread == to_thread {
            return Self {
                from_thread,
                to_thread,
                attached: false,
            };
        }
        // SAFETY: `from_thread` and `to_thread` are valid distinct Win32 thread IDs.
        let attached = unsafe { AttachThreadInput(from_thread, to_thread, true) }.as_bool();
        Self {
            from_thread,
            to_thread,
            attached,
        }
    }
}

impl Drop for ThreadInputAttachGuard {
    fn drop(&mut self) {
        if self.attached {
            // SAFETY: Reverses the matching `AttachThreadInput(..., true)` performed in `attach`.
            let _ = unsafe { AttachThreadInput(self.from_thread, self.to_thread, false) };
        }
    }
}

fn to_hwnd(token: WindowToken) -> HWND {
    HWND(token.0 as *mut c_void)
}

/// Win32 implementation of [`FocusProvider`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsFocusProvider;

impl FocusProvider for WindowsFocusProvider {
    fn capture_foreground(&self, exclude_own: Option<WindowToken>) -> Option<WindowToken> {
        // SAFETY: `GetForegroundWindow` takes no pointers and returns a possibly-null `HWND`.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return None;
        }
        let token = WindowToken(hwnd.0 as isize);
        if exclude_own == Some(token) {
            return None;
        }
        Some(token)
    }

    fn restore_foreground(&self, token: WindowToken) -> bool {
        if token.0 == 0 {
            return false;
        }
        let hwnd = to_hwnd(token);
        // SAFETY: `IsWindow` safely validates any arbitrary `HWND` value before use.
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            tracing::debug!("skipping focus restore: previous window no longer exists");
            return false;
        }
        // SAFETY: `hwnd` was just validated via `IsWindow`.
        if unsafe { IsIconic(hwnd) }.as_bool() {
            tracing::debug!("skipping focus restore: previous window is minimized");
            return false;
        }
        // SAFETY: `hwnd` is a live non-minimized window handle.
        let ok = unsafe { SetForegroundWindow(hwnd) }.as_bool();
        tracing::debug!(
            restored = ok,
            "attempted previous foreground window restore"
        );
        ok
    }

    fn is_foreground(&self, target: WindowToken) -> bool {
        if target.0 == 0 {
            return false;
        }
        // SAFETY: `GetForegroundWindow` returns the current desktop foreground handle.
        let current = unsafe { GetForegroundWindow() };
        current.0 as isize == target.0
    }

    fn foreground_belongs_to_current_process(&self) -> bool {
        // SAFETY: `GetForegroundWindow` requires no invariants.
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        // SAFETY: `fg` is non-null and `pid` points to a valid stack `u32`.
        let _ = unsafe { GetWindowThreadProcessId(fg, Some(&raw mut pid)) };
        pid != 0 && pid == std::process::id()
    }

    fn ensure_foreground(&self, target: WindowToken) -> FocusAcquisitionPath {
        if target.0 == 0 {
            return FocusAcquisitionPath::Blocked;
        }
        if self.is_foreground(target) {
            return FocusAcquisitionPath::Direct;
        }

        let target_hwnd = to_hwnd(target);
        // SAFETY: `GetForegroundWindow` returns current foreground HWND (may be null).
        let fg_hwnd = unsafe { GetForegroundWindow() };
        // SAFETY: `GetCurrentThreadId` has no preconditions.
        let cur_tid = unsafe { GetCurrentThreadId() };
        let fg_tid = if fg_hwnd.0.is_null() {
            0
        } else {
            // SAFETY: `fg_hwnd` is non-null; null PID output pointer is explicitly permitted.
            unsafe { GetWindowThreadProcessId(fg_hwnd, None) }
        };

        let _attach_guard = ThreadInputAttachGuard::attach(fg_tid, cur_tid);

        // SAFETY: `target_hwnd` is our own live Tauri window handle.
        let _ = unsafe { SetForegroundWindow(target_hwnd) };
        // SAFETY: `target_hwnd` is our own live Tauri window handle.
        let _ = unsafe { BringWindowToTop(target_hwnd) };

        if self.is_foreground(target) {
            FocusAcquisitionPath::AttachThreadInputFallback
        } else {
            FocusAcquisitionPath::Blocked
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_foreground_handles_null_and_closed_hwnd_gracefully() {
        let provider = WindowsFocusProvider;
        assert!(!provider.restore_foreground(WindowToken(0)));
        // Arbitrary non-existent HWND value must be rejected safely by IsWindow.
        assert!(!provider.restore_foreground(WindowToken(0x7FFF_1234)));
    }

    #[test]
    fn thread_input_attach_guard_noops_on_zero_or_same_thread() {
        let g1 = ThreadInputAttachGuard::attach(0, 123);
        assert!(!g1.attached);
        let g2 = ThreadInputAttachGuard::attach(42, 42);
        assert!(!g2.attached);
    }
}
