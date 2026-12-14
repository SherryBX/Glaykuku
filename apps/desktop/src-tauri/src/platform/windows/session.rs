//! Win32 hidden top-level message listener for power resume, session unlock, display topology
//! changes, and system theme/accessibility broadcasts.
//!
//! Uses a hidden 0×0 top-level window (not `HWND_MESSAGE`) because Windows delivers broadcast
//! messages (`WM_POWERBROADCAST`, `WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`) only to top-level
//! windows.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    PostQuitMessage, PostThreadMessageW, RegisterClassW, TranslateMessage, CW_USEDEFAULT, MSG,
    PBT_APMPOWERSTATUSCHANGE, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_QUIT, WM_SETTINGCHANGE, WM_THEMECHANGED,
    WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED, WTS_CONSOLE_CONNECT,
    WTS_SESSION_UNLOCK,
};

/// System events translated from Win32 broadcast and WTS session messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvent {
    /// Machine resumed from sleep/hibernation or user unlocked / reconnected session.
    ResumeOrUnlock,
    /// Monitor count, resolution, or DPI topology changed.
    DisplayChanged,
    /// System theme, accent color, transparency, or high-contrast setting changed.
    SettingsChanged,
}

/// Pure classifier mapping Win32 `(msg, wparam)` to a semantic [`SessionEvent`].
#[must_use]
pub fn classify_session_message(msg: u32, wparam: usize) -> Option<SessionEvent> {
    match msg {
        WM_POWERBROADCAST => {
            let event_code = u32::try_from(wparam).ok()?;
            if event_code == PBT_APMRESUMEAUTOMATIC || event_code == PBT_APMRESUMESUSPEND {
                Some(SessionEvent::ResumeOrUnlock)
            } else if event_code == PBT_APMPOWERSTATUSCHANGE {
                Some(SessionEvent::SettingsChanged)
            } else {
                None
            }
        }
        WM_WTSSESSION_CHANGE => {
            let event_code = u32::try_from(wparam).ok()?;
            if event_code == WTS_SESSION_UNLOCK || event_code == WTS_CONSOLE_CONNECT {
                Some(SessionEvent::ResumeOrUnlock)
            } else {
                None
            }
        }
        WM_DISPLAYCHANGE => Some(SessionEvent::DisplayChanged),
        WM_SETTINGCHANGE | WM_THEMECHANGED => Some(SessionEvent::SettingsChanged),
        _ => None,
    }
}

type SessionCallback = Arc<dyn Fn(SessionEvent) + Send + Sync>;

static SESSION_CALLBACK: OnceLock<std::sync::Mutex<Option<SessionCallback>>> = OnceLock::new();

fn callback_slot() -> &'static std::sync::Mutex<Option<SessionCallback>> {
    SESSION_CALLBACK.get_or_init(|| std::sync::Mutex::new(None))
}

unsafe extern "system" fn session_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(event) = classify_session_message(msg, wparam.0) {
        let cb = callback_slot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(handler) = cb {
            handler(event);
        }
    }

    match msg {
        WM_CLOSE => {
            // SAFETY: `hwnd` is the valid message window currently processing `WM_CLOSE`.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: Unregisters WTS notification registered when this window was created.
            let _ = unsafe { WTSUnRegisterSessionNotification(hwnd) };
            // SAFETY: Signals the dedicated message-loop thread to exit cleanly.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            // SAFETY: Standard Win32 fallback window procedure with unmodified arguments.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Handle controlling the background Win32 session watcher thread.
pub struct SessionWatcherHandle {
    hwnd_raw: Arc<AtomicIsize>,
    win_thread_id: Arc<AtomicU32>,
    stop_requested: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for SessionWatcherHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionWatcherHandle")
            .finish_non_exhaustive()
    }
}

impl SessionWatcherHandle {
    /// Starts the hidden Win32 window message loop on a dedicated background thread and waits
    /// until the hidden HWND is initialized so [`Self::stop`] can never race startup.
    #[must_use]
    pub fn start(callback: SessionCallback) -> Self {
        {
            let mut slot = callback_slot()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *slot = Some(callback);
        }

        let hwnd_raw = Arc::new(AtomicIsize::new(0));
        let win_thread_id = Arc::new(AtomicU32::new(0));
        let stop_requested = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::sync_channel::<bool>(1);

        let hwnd_slot = Arc::clone(&hwnd_raw);
        let tid_slot = Arc::clone(&win_thread_id);
        let stop_slot = Arc::clone(&stop_requested);

        let thread = std::thread::Builder::new()
            .name("gk-win-session".to_owned())
            .spawn(move || run_message_loop(&hwnd_slot, &tid_slot, &stop_slot, &ready_tx))
            .ok();

        let _ = ready_rx.recv_timeout(Duration::from_secs(2));

        Self {
            hwnd_raw,
            win_thread_id,
            stop_requested,
            thread,
        }
    }

    /// Requests graceful shutdown of the hidden Win32 message loop and joins the thread.
    pub fn stop(&mut self) {
        self.stop_requested.store(true, Ordering::Release);
        let raw = self.hwnd_raw.swap(0, Ordering::AcqRel);
        if raw != 0 {
            let hwnd = HWND(raw as *mut c_void);
            // SAFETY: `hwnd` is our owned message window handle; posting `WM_CLOSE` is thread-safe.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        let tid = self.win_thread_id.load(Ordering::Acquire);
        if tid != 0 {
            // SAFETY: Posting `WM_QUIT` to the watcher's Win32 thread guarantees `GetMessageW` exits
            // even if window destruction raced with message queue creation.
            let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        let mut slot = callback_slot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = None;
    }
}

impl Drop for SessionWatcherHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_message_loop(
    hwnd_slot: &AtomicIsize,
    tid_slot: &AtomicU32,
    stop_requested: &AtomicBool,
    ready_tx: &mpsc::SyncSender<bool>,
) {
    // SAFETY: `GetCurrentThreadId` has no preconditions.
    tid_slot.store(unsafe { GetCurrentThreadId() }, Ordering::Release);

    let class_name = w!("GlaykukuSessionWatcherClass");
    // SAFETY: Passing `None` queries the current executable's module handle safely.
    let hmodule = unsafe { GetModuleHandleW(None) }.ok();
    let hinstance = hmodule.map_or(HINSTANCE::default(), Into::into);

    let wc = WNDCLASSW {
        lpfnWndProc: Some(session_wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name,
        ..Default::default()
    };

    // SAFETY: `wc` holds valid static class name and `session_wnd_proc` function pointer.
    let _ = unsafe { RegisterClassW(&raw const wc) };

    // SAFETY: Creates an invisible 0×0 tool window belonging to the current thread.
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name,
            w!("GlaykukuSessionWatcher"),
            WS_OVERLAPPED,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        )
    }) else {
        tracing::warn!("failed to create hidden Win32 session watcher window");
        let _ = ready_tx.try_send(false);
        return;
    };

    hwnd_slot.store(hwnd.0 as isize, Ordering::Release);

    // SAFETY: `hwnd` is a newly created valid window handle on this thread.
    if let Err(err) = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } {
        tracing::warn!(%err, "WTSRegisterSessionNotification failed");
    }

    let _ = ready_tx.try_send(true);

    let mut msg = MSG::default();
    while !stop_requested.load(Ordering::Acquire) {
        // SAFETY: Standard Win32 message loop pumping messages for this thread's hidden window.
        let status = unsafe { GetMessageW(&raw mut msg, None, 0, 0) };
        if status.0 <= 0 {
            break;
        }
        // SAFETY: `msg` was just populated by `GetMessageW`.
        let _ = unsafe { TranslateMessage(&raw const msg) };
        // SAFETY: `msg` was just populated by `GetMessageW`.
        let _ = unsafe { DispatchMessageW(&raw const msg) };
    }

    let remaining = hwnd_slot.swap(0, Ordering::AcqRel);
    if remaining != 0 {
        let h = HWND(remaining as *mut c_void);
        // SAFETY: `h` belongs to this thread and has not yet been destroyed.
        let _ = unsafe { WTSUnRegisterSessionNotification(h) };
        // SAFETY: `h` belongs to this thread.
        let _ = unsafe { DestroyWindow(h) };
    }
    tid_slot.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_power_unlock_display_and_settings_messages() {
        assert_eq!(
            classify_session_message(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize),
            Some(SessionEvent::ResumeOrUnlock)
        );
        assert_eq!(
            classify_session_message(WM_POWERBROADCAST, PBT_APMRESUMESUSPEND as usize),
            Some(SessionEvent::ResumeOrUnlock)
        );
        assert_eq!(
            classify_session_message(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK as usize),
            Some(SessionEvent::ResumeOrUnlock)
        );
        assert_eq!(
            classify_session_message(WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT as usize),
            Some(SessionEvent::ResumeOrUnlock)
        );
        assert_eq!(
            classify_session_message(WM_DISPLAYCHANGE, 0),
            Some(SessionEvent::DisplayChanged)
        );
        assert_eq!(
            classify_session_message(WM_SETTINGCHANGE, 0),
            Some(SessionEvent::SettingsChanged)
        );
        assert_eq!(classify_session_message(0x9999, 0), None);
    }

    #[test]
    fn starts_and_stops_hidden_session_watcher_cleanly() {
        let mut handle = SessionWatcherHandle::start(Arc::new(|_event| {}));
        assert_ne!(handle.hwnd_raw.load(Ordering::Acquire), 0);
        handle.stop();
        assert_eq!(handle.hwnd_raw.load(Ordering::Acquire), 0);
        assert_eq!(handle.win_thread_id.load(Ordering::Acquire), 0);
    }
}
