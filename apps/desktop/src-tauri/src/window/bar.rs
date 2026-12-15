//! Deterministic bar window state machine and single-entry `BarController`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gk_core::geometry::{PhysicalRect, PositionMode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::app_state::AppState;
use crate::commands::{BackdropUpdated, BarHidden, BarShown};
use crate::error::AppError;
use crate::platform::{
    default_focus_provider, window_token_of, FocusAcquisitionPath, FocusProvider, WindowToken,
};
use crate::window::backdrop::dwm::{apply_dwm_backdrop, DwmBackdropProvider};
use crate::window::backdrop::snapshot::{SnapshotBackdropProvider, SnapshotFrameStore};
use crate::window::backdrop::solid::SolidBackdropProvider;
use crate::window::backdrop::{
    select_backdrop_kind, BackdropEnvironment, BackdropFrame, BackdropKind, BackdropProvider,
};
use crate::window::positioning::{BarPositioner, SNAPSHOT_CANVAS_LOGICAL_HEIGHT};

/// Confirmation delay before hiding after `Focused(false)` to prevent flicker/IME false hides.
pub const BLUR_CONFIRM_DELAY: Duration = Duration::from_millis(80);
/// Maximum time `show()` waits for initial WebView2 first-frame paint before proceeding.
pub const WARMUP_READY_TIMEOUT: Duration = Duration::from_millis(300);

/// Lifecycle states of the Glaykuku floating bar window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarState {
    Hidden,
    Showing,
    Visible,
    Hiding,
}

/// Reason why the floating bar was hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum HideReason {
    Esc,
    Blur,
    Executed,
    Toggle,
    Shutdown,
}

/// Pure policy deciding whether hiding the bar should restore focus to the prior foreground window.
#[must_use]
pub const fn should_restore_previous_focus(reason: HideReason, restore_on_execute: bool) -> bool {
    match reason {
        HideReason::Blur | HideReason::Shutdown => false,
        HideReason::Esc | HideReason::Toggle => true,
        HideReason::Executed => restore_on_execute,
    }
}

/// Pure guard deciding whether a debounced blur event should trigger auto-hide.
#[must_use]
pub const fn should_autohide_after_blur(
    generation_matches: bool,
    bar_visible: bool,
    window_refocused: bool,
    foreground_belongs_to_self: bool,
    autohide_disabled: bool,
) -> bool {
    generation_matches
        && bar_visible
        && !window_refocused
        && !foreground_belongs_to_self
        && !autohide_disabled
}

/// Checks whether the developer override `GK_NO_AUTOHIDE=1` is active.
#[must_use]
pub fn is_autohide_disabled_by_env() -> bool {
    std::env::var("GK_NO_AUTOHIDE")
        .map(|v| {
            let t = v.trim();
            t == "1" || t.eq_ignore_ascii_case("true")
        })
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingOp {
    Show,
    Hide(HideReason),
}

/// Outcome returned by state machine transition requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionDirective {
    /// Proceed with showing the native window.
    StartShow,
    /// Proceed with hiding the native window for the given reason.
    StartHide(HideReason),
    /// Request was coalesced or ignored as a no-op.
    NoOp,
}

/// Pure, re-entrancy-safe state machine governing `Hidden -> Showing -> Visible -> Hiding -> Hidden`.
#[derive(Debug)]
pub struct BarStateMachine {
    state: BarState,
    pending: Option<PendingOp>,
}

impl Default for BarStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl BarStateMachine {
    /// Creates a new state machine initialized in [`BarState::Hidden`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: BarState::Hidden,
            pending: None,
        }
    }

    /// Returns the current lifecycle state.
    #[must_use]
    pub const fn state(&self) -> BarState {
        self.state
    }

    /// Requests transitioning to visible.
    pub fn request_show(&mut self) -> TransitionDirective {
        match self.state {
            BarState::Hidden => {
                self.state = BarState::Showing;
                self.pending = None;
                TransitionDirective::StartShow
            }
            BarState::Hiding => {
                self.pending = Some(PendingOp::Show);
                TransitionDirective::NoOp
            }
            BarState::Showing => {
                self.pending = None;
                TransitionDirective::NoOp
            }
            BarState::Visible => TransitionDirective::NoOp,
        }
    }

    /// Requests transitioning to hidden.
    pub fn request_hide(&mut self, reason: HideReason) -> TransitionDirective {
        match self.state {
            BarState::Visible => {
                self.state = BarState::Hiding;
                self.pending = None;
                TransitionDirective::StartHide(reason)
            }
            BarState::Showing => {
                self.pending = Some(PendingOp::Hide(reason));
                TransitionDirective::NoOp
            }
            BarState::Hiding => {
                self.pending = None;
                TransitionDirective::NoOp
            }
            BarState::Hidden => TransitionDirective::NoOp,
        }
    }

    /// Toggles visibility, coalescing re-entrant toggles during `Showing` or `Hiding`.
    pub fn request_toggle(&mut self) -> TransitionDirective {
        match self.state {
            BarState::Hidden => self.request_show(),
            BarState::Visible => self.request_hide(HideReason::Toggle),
            BarState::Showing => {
                self.pending = match self.pending {
                    Some(PendingOp::Hide(_)) => None,
                    _ => Some(PendingOp::Hide(HideReason::Toggle)),
                };
                TransitionDirective::NoOp
            }
            BarState::Hiding => {
                self.pending = match self.pending {
                    Some(PendingOp::Show) => None,
                    _ => Some(PendingOp::Show),
                };
                TransitionDirective::NoOp
            }
        }
    }

    /// Completes `Showing -> Visible` and returns any coalesced follow-up transition.
    pub fn complete_show(&mut self) -> Option<TransitionDirective> {
        if self.state != BarState::Showing {
            return None;
        }
        self.state = BarState::Visible;
        match self.pending.take() {
            Some(PendingOp::Hide(reason)) => Some(self.request_hide(reason)),
            _ => Some(TransitionDirective::NoOp),
        }
    }

    /// Completes `Hiding -> Hidden` and returns any coalesced follow-up transition.
    pub fn complete_hide(&mut self) -> Option<TransitionDirective> {
        if self.state != BarState::Hiding {
            return None;
        }
        self.state = BarState::Hidden;
        match self.pending.take() {
            Some(PendingOp::Show) => Some(self.request_show()),
            _ => Some(TransitionDirective::NoOp),
        }
    }

    /// Rolls back `Showing -> Hidden` if showing the native window fails.
    pub fn abort_show(&mut self) -> bool {
        if self.state != BarState::Showing {
            return false;
        }
        self.state = BarState::Hidden;
        self.pending = None;
        true
    }
}

/// Snapshot of focus acquisition path counters for observability (local-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FocusAcquisitionStats {
    pub direct: u64,
    pub fallback: u64,
    pub blocked: u64,
}

impl FocusAcquisitionStats {
    /// Total show attempts recorded.
    #[must_use]
    pub const fn total(self) -> u64 {
        self.direct + self.fallback + self.blocked
    }

    /// Fraction of attempts that required the `AttachThreadInput` fallback path (`0.0..=1.0`).
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn fallback_rate(self) -> f64 {
        let total = self.total();
        if total == 0 {
            0.0
        } else {
            self.fallback as f64 / total as f64
        }
    }
}

/// Thread-safe controller mediating all show/hide/toggle operations for the `bar` window.
pub struct BarController {
    machine: Mutex<BarStateMachine>,
    positioner: BarPositioner,
    focus: Box<dyn FocusProvider>,
    snapshot_provider: Arc<SnapshotBackdropProvider>,
    previous_foreground: Mutex<Option<WindowToken>>,
    focus_direct_count: AtomicU64,
    focus_fallback_count: AtomicU64,
    focus_blocked_count: AtomicU64,
    blur_generation: AtomicU64,
    move_generation: AtomicU64,
    dragging: AtomicBool,
    cached_backdrop_env: Mutex<Option<BackdropEnvironment>>,
    cached_position_mode: Mutex<Option<PositionMode>>,
    remembered_position: Mutex<Option<(i32, i32)>>,
    remembered_loaded: AtomicBool,
    last_shown_position: Mutex<Option<(i32, i32)>>,
    frontend_ready: AtomicBool,
    ready_signal: (Mutex<bool>, Condvar),
}

impl std::fmt::Debug for BarController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BarController").finish_non_exhaustive()
    }
}

impl Default for BarController {
    fn default() -> Self {
        Self::new()
    }
}

impl BarController {
    /// Creates a new controller initialized in [`BarState::Hidden`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_backdrop_store(Arc::new(SnapshotFrameStore::new()))
    }

    /// Creates a controller wired to a shared [`SnapshotFrameStore`] for `gk-backdrop://` serving.
    #[must_use]
    pub fn with_backdrop_store(store: Arc<SnapshotFrameStore>) -> Self {
        Self {
            machine: Mutex::new(BarStateMachine::new()),
            positioner: BarPositioner::default(),
            focus: default_focus_provider(),
            snapshot_provider: Arc::new(SnapshotBackdropProvider::new(store)),
            previous_foreground: Mutex::new(None),
            focus_direct_count: AtomicU64::new(0),
            focus_fallback_count: AtomicU64::new(0),
            focus_blocked_count: AtomicU64::new(0),
            blur_generation: AtomicU64::new(0),
            move_generation: AtomicU64::new(0),
            dragging: AtomicBool::new(false),
            cached_backdrop_env: Mutex::new(None),
            cached_position_mode: Mutex::new(None),
            remembered_position: Mutex::new(None),
            remembered_loaded: AtomicBool::new(false),
            last_shown_position: Mutex::new(None),
            frontend_ready: AtomicBool::new(false),
            ready_signal: (Mutex::new(false), Condvar::new()),
        }
    }

    /// Marks the pre-warmed WebView2 bar frontend as ready after its first paint.
    pub fn mark_frontend_ready(&self) {
        if self.frontend_ready.swap(true, Ordering::AcqRel) {
            return;
        }
        let (lock, cvar) = &self.ready_signal;
        let mut ready = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *ready = true;
        cvar.notify_all();
        tracing::info!("bar WebView2 frontend reported first-frame ready");
    }

    /// Returns whether the pre-warmed frontend has signaled readiness.
    #[must_use]
    pub fn is_frontend_ready(&self) -> bool {
        self.frontend_ready.load(Ordering::Acquire)
    }

    /// Waits up to `timeout` for the frontend to signal first-frame readiness.
    ///
    /// Fast path is a single atomic load when already warmed up.
    pub fn wait_until_frontend_ready(&self, timeout: Duration) -> bool {
        if self.is_frontend_ready() {
            return true;
        }
        let deadline = Instant::now() + timeout;
        let (lock, cvar) = &self.ready_signal;
        let mut ready = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while !*ready {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            let (guard, wait_res) = cvar
                .wait_timeout(ready, remaining)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            ready = guard;
            if wait_res.timed_out() {
                return *ready;
            }
        }
        true
    }

    /// Handles `WindowEvent::Focused` for the `bar` window with 80ms debounced confirmation.
    pub fn on_window_focus_changed(&self, app: &AppHandle, focused: bool) {
        let generation = self.blur_generation.fetch_add(1, Ordering::AcqRel) + 1;
        if focused {
            tracing::trace!(
                generation,
                "bar window regained focus; cancelling pending blur"
            );
            return;
        }
        if is_autohide_disabled_by_env() {
            tracing::debug!("skipping auto-hide because GK_NO_AUTOHIDE is enabled");
            return;
        }
        if self.dragging.load(Ordering::Acquire) {
            tracing::trace!("skipping blur auto-hide while dragging bar window");
            return;
        }
        if self.state() != BarState::Visible {
            return;
        }

        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(BLUR_CONFIRM_DELAY).await;
            let state = app_handle.state::<AppState>();
            if state.bar.dragging.load(Ordering::Acquire) {
                return;
            }
            let gen_matches = state.bar.blur_generation.load(Ordering::Acquire) == generation;
            let bar_visible = state.bar.state() == BarState::Visible;
            let refocused = app_handle
                .get_webview_window("bar")
                .and_then(|w| w.is_focused().ok())
                .unwrap_or(false);
            let fg_self = state.bar.foreground_belongs_to_self();
            let disabled = is_autohide_disabled_by_env();

            if should_autohide_after_blur(gen_matches, bar_visible, refocused, fg_self, disabled) {
                if let Err(err) = state.bar.hide(&app_handle, HideReason::Blur) {
                    tracing::warn!(%err, "failed to auto-hide bar on blur");
                }
            } else {
                tracing::trace!(
                    gen_matches,
                    bar_visible,
                    refocused,
                    fg_self,
                    disabled,
                    "suppressed blur auto-hide after confirmation delay"
                );
            }
        });
    }

    /// Returns a snapshot of local focus acquisition path counts.
    #[must_use]
    pub fn focus_stats(&self) -> FocusAcquisitionStats {
        FocusAcquisitionStats {
            direct: self.focus_direct_count.load(Ordering::Relaxed),
            fallback: self.focus_fallback_count.load(Ordering::Relaxed),
            blocked: self.focus_blocked_count.load(Ordering::Relaxed),
        }
    }

    fn record_focus_path(&self, path: FocusAcquisitionPath) -> FocusAcquisitionStats {
        match path {
            FocusAcquisitionPath::Direct => {
                self.focus_direct_count.fetch_add(1, Ordering::Relaxed);
            }
            FocusAcquisitionPath::AttachThreadInputFallback => {
                self.focus_fallback_count.fetch_add(1, Ordering::Relaxed);
            }
            FocusAcquisitionPath::Blocked => {
                self.focus_blocked_count.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.focus_stats()
    }

    /// Returns the current [`BarState`].
    #[must_use]
    pub fn state(&self) -> BarState {
        self.lock_machine().state()
    }

    /// Invalidates cached display geometry after monitor topology changes.
    pub fn invalidate_display_cache(&self) {
        self.positioner.invalidate_cache();
    }

    /// Invalidates cached appearance environment and position config (e.g. on `WM_SETTINGCHANGE`).
    pub fn invalidate_runtime_caches(&self) {
        *self
            .cached_backdrop_env
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        *self
            .cached_position_mode
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    fn backdrop_environment(&self) -> BackdropEnvironment {
        let mut guard = self
            .cached_backdrop_env
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(env) = *guard {
            return env;
        }
        let fresh = current_backdrop_environment();
        *guard = Some(fresh);
        fresh
    }

    /// Clears any remembered user-dragged coordinates so the bar returns to its configured mode.
    pub fn clear_remembered_position(&self) {
        *self
            .remembered_position
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.remembered_loaded.store(true, Ordering::Release);
        *self
            .cached_position_mode
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// Records the user's dragged physical outer-window position in memory and persists it off-thread.
    pub fn record_remembered_position(&self, x: i32, y: i32) {
        let changed = {
            let mut guard = self
                .remembered_position
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let prev = *guard;
            *guard = Some((x, y));
            prev != Some((x, y))
        };
        self.remembered_loaded.store(true, Ordering::Release);
        *self
            .last_shown_position
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((x, y));

        if !changed {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn_blocking(move || persist_remembered_position(x, y));
        }
    }

    fn position_mode(&self) -> PositionMode {
        if !self.remembered_loaded.load(Ordering::Acquire) {
            let cfg = gk_storage::load_config(&gk_storage::default_config_path());
            let mut rem = self
                .remembered_position
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !self.remembered_loaded.swap(true, Ordering::AcqRel) {
                *rem = cfg.remembered_x.zip(cfg.remembered_y);
            }
            let mut mode_guard = self
                .cached_position_mode
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *mode_guard = Some(PositionMode::from_config_str(&cfg.position_mode));
            if let Some((x, y)) = *rem {
                return PositionMode::Remembered { x, y };
            }
            return mode_guard.unwrap_or(PositionMode::Center);
        }

        if let Some((x, y)) = *self
            .remembered_position
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            return PositionMode::Remembered { x, y };
        }

        let mut guard = self
            .cached_position_mode
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(mode) = *guard {
            return mode;
        }
        let cfg = gk_storage::load_config(&gk_storage::default_config_path());
        let mode = PositionMode::from_config_str(&cfg.position_mode);
        *guard = Some(mode);
        mode
    }

    /// Returns `true` if the desktop foreground window belongs to Glaykuku (bar, flyout, settings).
    #[must_use]
    pub fn foreground_belongs_to_self(&self) -> bool {
        self.focus.foreground_belongs_to_current_process()
    }

    /// Captures the external foreground window at the earliest point of a hotkey invocation.
    pub fn capture_previous_foreground(&self, app: &AppHandle) {
        let own = app
            .get_webview_window("bar")
            .and_then(|w| window_token_of(&w));
        if let Some(prev) = self.focus.capture_foreground(own) {
            let mut guard = self
                .previous_foreground
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *guard = Some(prev);
        }
    }

    /// Shows the floating bar window if currently hidden.
    ///
    /// # Errors
    /// Returns [`AppError`] if the `bar` window cannot be located or shown.
    pub fn show(&self, app: &AppHandle) -> Result<(), AppError> {
        self.capture_previous_foreground(app);
        let directive = self.lock_machine().request_show();
        self.execute_directive(app, directive, false)
    }

    /// Hides the floating bar window if currently visible.
    ///
    /// # Errors
    /// Returns [`AppError`] if the `bar` window cannot be located or hidden.
    pub fn hide(&self, app: &AppHandle, reason: HideReason) -> Result<(), AppError> {
        self.hide_with_restore(app, reason, false)
    }

    /// Hides the floating bar window with explicit focus restoration control for executed actions.
    ///
    /// # Errors
    /// Returns [`AppError`] if the `bar` window cannot be located or hidden.
    pub fn hide_with_restore(
        &self,
        app: &AppHandle,
        reason: HideReason,
        restore_on_execute: bool,
    ) -> Result<(), AppError> {
        let directive = self.lock_machine().request_hide(reason);
        self.execute_directive(app, directive, restore_on_execute)
    }

    /// Toggles the floating bar window.
    ///
    /// # Errors
    /// Returns [`AppError`] if the underlying window operation fails.
    pub fn toggle(&self, app: &AppHandle) -> Result<(), AppError> {
        if self.state() == BarState::Hidden {
            self.capture_previous_foreground(app);
        }
        let directive = self.lock_machine().request_toggle();
        self.execute_directive(app, directive, false)
    }

    fn execute_directive(
        &self,
        app: &AppHandle,
        initial: TransitionDirective,
        restore_on_execute: bool,
    ) -> Result<(), AppError> {
        let mut current = initial;
        for _ in 0..4 {
            match current {
                TransitionDirective::NoOp => return Ok(()),
                TransitionDirective::StartShow => {
                    let show_span = tracing::info_span!("bar.show");
                    let _entered = show_span.enter();
                    let started_at = Instant::now();

                    if !self.wait_until_frontend_ready(WARMUP_READY_TIMEOUT) {
                        tracing::warn!(
                            timeout_ms = WARMUP_READY_TIMEOUT.as_millis(),
                            "bar frontend did not report ready within warmup budget; showing anyway"
                        );
                    }
                    let Some(window) = app.get_webview_window("bar") else {
                        self.lock_machine().abort_show();
                        return Err(AppError::new("WINDOW_NOT_FOUND", "bar window not found"));
                    };
                    let mode = self.position_mode();
                    let (bar_rect, scale) =
                        match self.positioner.position_before_show(&window, mode) {
                            Ok(result) => result,
                            Err(err) => {
                                tracing::warn!(%err, "failed to position bar window; falling back");
                                (
                                    PhysicalRect {
                                        x: 0,
                                        y: 0,
                                        width: 680,
                                        height: 56,
                                    },
                                    window.scale_factor().unwrap_or(1.0),
                                )
                            }
                        };
                    if let Ok(pos) = window.outer_position() {
                        *self
                            .last_shown_position
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some((pos.x, pos.y));
                    }
                    let backdrop_env = self.backdrop_environment();
                    let env_override = std::env::var("GK_BACKDROP").ok();
                    let backdrop_kind =
                        select_backdrop_kind(env_override.as_deref(), None, backdrop_env);
                    if let Some(tok) = window_token_of(&window) {
                        let _ = apply_dwm_backdrop(tok.0, backdrop_kind == BackdropKind::Dwm);
                    }
                    let provider: &dyn BackdropProvider = match backdrop_kind {
                        BackdropKind::Snapshot => self.snapshot_provider.as_ref(),
                        BackdropKind::Dwm => &DwmBackdropProvider,
                        BackdropKind::Solid => &SolidBackdropProvider,
                    };
                    let backdrop_url = match provider.prepare(bar_rect) {
                        Ok(BackdropFrame::Image { asset_url }) => Some(asset_url),
                        Ok(BackdropFrame::None) => None,
                        Err(err) => {
                            tracing::warn!(%err, ?backdrop_kind, "backdrop prepare failed; continuing gracefully");
                            None
                        }
                    };
                    if let Err(err) = window.show() {
                        self.lock_machine().abort_show();
                        return Err(AppError::internal(format!(
                            "failed to show bar window: {err}"
                        )));
                    }
                    let _ = window.set_focus();
                    let focus_path = window_token_of(&window)
                        .map_or(FocusAcquisitionPath::Direct, |tok| {
                            self.focus.ensure_foreground(tok)
                        });
                    let stats = self.record_focus_path(focus_path);
                    let show_elapsed_ms = started_at.elapsed().as_secs_f64() * 1000.0;
                    app.state::<AppState>()
                        .metrics
                        .record_bar_show_ms(show_elapsed_ms);

                    tracing::info!(
                        monitor_scale = scale,
                        show_ms = show_elapsed_ms,
                        ?backdrop_kind,
                        has_backdrop_frame = backdrop_url.is_some(),
                        ?focus_path,
                        used_fallback =
                            matches!(focus_path, FocusAcquisitionPath::AttachThreadInputFallback),
                        fallback_rate = stats.fallback_rate(),
                        focus_total = stats.total(),
                        "bar window shown"
                    );
                    let _ = BarShown {
                        monitor_scale: scale,
                        backdrop_kind,
                        backdrop_url,
                    }
                    .emit(app);

                    current = self
                        .lock_machine()
                        .complete_show()
                        .unwrap_or(TransitionDirective::NoOp);
                }
                TransitionDirective::StartHide(reason) => {
                    if let Some(window) = app.get_webview_window("bar") {
                        if let Ok(pos) = window.outer_position() {
                            let shown = *self
                                .last_shown_position
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if shown.is_some_and(|p| p != (pos.x, pos.y)) {
                                self.record_remembered_position(pos.x, pos.y);
                            }
                        }
                        if let Err(err) = window.hide() {
                            tracing::warn!(%err, ?reason, "failed to hide bar window");
                        }
                    }

                    let prev = {
                        let mut guard = self
                            .previous_foreground
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        guard.take()
                    };
                    if should_restore_previous_focus(reason, restore_on_execute) {
                        if let Some(prev_token) = prev {
                            let _ = self.focus.restore_foreground(prev_token);
                        }
                    }

                    let _ = BarHidden { reason }.emit(app);
                    tracing::debug!(?reason, "bar window hidden");

                    current = self
                        .lock_machine()
                        .complete_hide()
                        .unwrap_or(TransitionDirective::NoOp);
                }
            }
        }
        Ok(())
    }

    /// Dynamically resizes the bar window height (logical px) while keeping its top edge anchored.
    ///
    /// Used by `ActionFlyout`, optional Panel Mode, and `DetachedView` to expand smoothly downward
    /// without shifting the command bar vertically.
    ///
    /// # Errors
    /// Returns [`AppError`] if the `bar` window cannot be located or resized.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn resize_bar(&self, app: &AppHandle, logical_height: f64) -> Result<(), AppError> {
        let clamped_h = clamp_bar_window_height(logical_height);
        let Some(window) = app.get_webview_window("bar") else {
            return Err(AppError::new("WINDOW_NOT_FOUND", "bar window not found"));
        };
        let scale = window.scale_factor().unwrap_or(1.0);
        let current_size = window
            .outer_size()
            .map_err(|err| AppError::internal(format!("failed to read bar window size: {err}")))?;
        let new_h_px = (clamped_h * scale).round().max(1.0) as u32;
        if current_size.height == new_h_px {
            return Ok(());
        }
        window
            .set_size(tauri::PhysicalSize::new(current_size.width, new_h_px))
            .map_err(|err| AppError::internal(format!("failed to resize bar window: {err}")))?;
        Ok(())
    }

    /// Starts native OS window dragging for the floating bar while suppressing accidental blur hides.
    ///
    /// # Errors
    /// Returns [`AppError`] if the `bar` window cannot be located or dragged.
    pub fn start_dragging(&self, app: &AppHandle) -> Result<(), AppError> {
        let Some(window) = app.get_webview_window("bar") else {
            return Err(AppError::new("WINDOW_NOT_FOUND", "bar window not found"));
        };
        self.dragging.store(true, Ordering::Release);
        let drag_res = window
            .start_dragging()
            .map_err(|err| AppError::internal(format!("failed to drag bar window: {err}")));
        self.dragging.store(false, Ordering::Release);
        if let Ok(pos) = window.outer_position() {
            self.record_remembered_position(pos.x, pos.y);
            self.schedule_backdrop_refresh(app, pos.x, pos.y, Duration::from_millis(16));
        }
        drag_res
    }

    /// Persists user-initiated movement and refreshes the frosted backdrop once movement settles.
    pub fn on_window_moved(&self, app: &AppHandle, win_x: i32, win_y: i32) {
        if self.state() != BarState::Visible || self.dragging.load(Ordering::Acquire) {
            return;
        }
        let moved_from_shown = *self
            .last_shown_position
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            != Some((win_x, win_y));
        if moved_from_shown {
            self.record_remembered_position(win_x, win_y);
        }
        self.schedule_backdrop_refresh(app, win_x, win_y, Duration::from_millis(90));
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn schedule_backdrop_refresh(&self, app: &AppHandle, win_x: i32, win_y: i32, delay: Duration) {
        let gen = self.move_generation.fetch_add(1, Ordering::AcqRel) + 1;
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            let state = app_handle.state::<AppState>();
            if state.bar.move_generation.load(Ordering::Acquire) != gen
                || state.bar.state() != BarState::Visible
                || state.bar.dragging.load(Ordering::Acquire)
            {
                return;
            }
            let backdrop_env = state.bar.backdrop_environment();
            let env_override = std::env::var("GK_BACKDROP").ok();
            let backdrop_kind = select_backdrop_kind(env_override.as_deref(), None, backdrop_env);
            if backdrop_kind != BackdropKind::Snapshot {
                return;
            }
            let Some(window) = app_handle.get_webview_window("bar") else {
                return;
            };
            let scale = window.scale_factor().unwrap_or(1.0);
            let margin_x_px = (gk_core::geometry::WINDOW_MARGIN_X * scale).round() as i32;
            let margin_top_px = (gk_core::geometry::WINDOW_MARGIN_TOP * scale).round() as i32;
            let bar_rect = PhysicalRect {
                x: win_x + margin_x_px,
                y: win_y + margin_top_px,
                width: (gk_core::geometry::DEFAULT_BAR_WIDTH * scale)
                    .round()
                    .max(1.0) as u32,
                height: (SNAPSHOT_CANVAS_LOGICAL_HEIGHT * scale).round().max(1.0) as u32,
            };
            let snapshot_provider = Arc::clone(&state.bar.snapshot_provider);
            let frame_res =
                tokio::task::spawn_blocking(move || snapshot_provider.prepare(bar_rect)).await;
            if let Ok(Ok(BackdropFrame::Image { asset_url })) = frame_res {
                if state.bar.move_generation.load(Ordering::Acquire) == gen
                    && state.bar.state() == BarState::Visible
                {
                    let _ = BackdropUpdated {
                        backdrop_kind,
                        backdrop_url: Some(asset_url),
                    }
                    .emit(&app_handle);
                }
            }
        });
    }

    fn lock_machine(&self) -> std::sync::MutexGuard<'_, BarStateMachine> {
        self.machine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn persist_remembered_position(x: i32, y: i32) {
    let path = gk_storage::default_config_path();
    let mut cfg = gk_storage::load_config(&path);
    if cfg.remembered_x == Some(x) && cfg.remembered_y == Some(y) {
        return;
    }
    cfg.remembered_x = Some(x);
    cfg.remembered_y = Some(y);
    if let Err(err) = gk_storage::save_config(&path, &cfg) {
        tracing::debug!(%err, "failed to persist remembered bar position");
    }
}

/// Clamps dynamic bar window logical height between single-row idle (`136px`) and detached view (`640px`).
#[must_use]
pub fn clamp_bar_window_height(logical_height: f64) -> f64 {
    if !logical_height.is_finite() {
        return 136.0;
    }
    logical_height.clamp(136.0, 640.0)
}

fn current_backdrop_environment() -> BackdropEnvironment {
    #[cfg(windows)]
    {
        let appearance = crate::platform::windows::appearance::query_appearance_state();
        BackdropEnvironment {
            transparency_enabled: appearance.transparency_enabled,
            high_contrast: appearance.high_contrast,
            remote_session: appearance.remote_session,
            battery_saver: appearance.battery_saver,
        }
    }
    #[cfg(not(windows))]
    {
        BackdropEnvironment::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_hidden_and_walks_nominal_cycle() {
        let mut sm = BarStateMachine::new();
        assert_eq!(sm.state(), BarState::Hidden);

        assert_eq!(sm.request_show(), TransitionDirective::StartShow);
        assert_eq!(sm.state(), BarState::Showing);

        assert_eq!(sm.complete_show(), Some(TransitionDirective::NoOp));
        assert_eq!(sm.state(), BarState::Visible);

        assert_eq!(
            sm.request_hide(HideReason::Esc),
            TransitionDirective::StartHide(HideReason::Esc)
        );
        assert_eq!(sm.state(), BarState::Hiding);

        assert_eq!(sm.complete_hide(), Some(TransitionDirective::NoOp));
        assert_eq!(sm.state(), BarState::Hidden);
    }

    #[test]
    fn ignores_illegal_and_redundant_transitions() {
        let mut sm = BarStateMachine::new();

        assert_eq!(sm.complete_show(), None);
        assert_eq!(sm.complete_hide(), None);
        assert!(!sm.abort_show());
        assert_eq!(sm.request_hide(HideReason::Blur), TransitionDirective::NoOp);
        assert_eq!(sm.state(), BarState::Hidden);

        assert_eq!(sm.request_show(), TransitionDirective::StartShow);
        assert_eq!(sm.complete_hide(), None);
        assert_eq!(sm.complete_show(), Some(TransitionDirective::NoOp));

        assert_eq!(sm.request_show(), TransitionDirective::NoOp);
        assert_eq!(sm.complete_show(), None);
        assert_eq!(sm.complete_hide(), None);
        assert!(!sm.abort_show());
        assert_eq!(sm.state(), BarState::Visible);
    }

    #[test]
    fn coalesces_reentrant_toggle_during_showing() {
        let mut sm = BarStateMachine::new();
        assert_eq!(sm.request_toggle(), TransitionDirective::StartShow);
        assert_eq!(sm.state(), BarState::Showing);

        assert_eq!(sm.request_toggle(), TransitionDirective::NoOp);
        assert_eq!(sm.state(), BarState::Showing);

        assert_eq!(
            sm.complete_show(),
            Some(TransitionDirective::StartHide(HideReason::Toggle))
        );
        assert_eq!(sm.state(), BarState::Hiding);
        assert_eq!(sm.complete_hide(), Some(TransitionDirective::NoOp));
        assert_eq!(sm.state(), BarState::Hidden);
    }

    #[test]
    fn double_reentrant_toggle_during_showing_cancels_pending_hide() {
        let mut sm = BarStateMachine::new();
        assert_eq!(sm.request_toggle(), TransitionDirective::StartShow);

        assert_eq!(sm.request_toggle(), TransitionDirective::NoOp);
        assert_eq!(sm.request_toggle(), TransitionDirective::NoOp);
        assert_eq!(sm.complete_show(), Some(TransitionDirective::NoOp));
        assert_eq!(sm.state(), BarState::Visible);
    }

    #[test]
    fn coalesces_show_during_hiding_and_supports_abort_show() {
        let mut sm = BarStateMachine::new();
        assert_eq!(sm.request_show(), TransitionDirective::StartShow);
        assert!(sm.abort_show());
        assert_eq!(sm.state(), BarState::Hidden);

        assert_eq!(sm.request_show(), TransitionDirective::StartShow);
        assert_eq!(sm.complete_show(), Some(TransitionDirective::NoOp));
        assert_eq!(
            sm.request_hide(HideReason::Blur),
            TransitionDirective::StartHide(HideReason::Blur)
        );

        assert_eq!(sm.request_show(), TransitionDirective::NoOp);
        assert_eq!(sm.complete_hide(), Some(TransitionDirective::StartShow));
        assert_eq!(sm.state(), BarState::Showing);
    }

    #[test]
    fn restore_focus_policy_respects_hide_reason() {
        assert!(!should_restore_previous_focus(HideReason::Blur, true));
        assert!(!should_restore_previous_focus(HideReason::Shutdown, true));
        assert!(should_restore_previous_focus(HideReason::Esc, false));
        assert!(should_restore_previous_focus(HideReason::Toggle, false));
        assert!(should_restore_previous_focus(HideReason::Executed, true));
        assert!(!should_restore_previous_focus(HideReason::Executed, false));
    }

    #[test]
    fn tracks_focus_fallback_rate_accurately() {
        let controller = BarController::new();
        assert!((controller.focus_stats().fallback_rate() - 0.0).abs() < f64::EPSILON);

        controller.record_focus_path(FocusAcquisitionPath::Direct);
        controller.record_focus_path(FocusAcquisitionPath::AttachThreadInputFallback);
        controller.record_focus_path(FocusAcquisitionPath::Direct);
        controller.record_focus_path(FocusAcquisitionPath::Blocked);

        let stats = controller.focus_stats();
        assert_eq!(stats.total(), 4);
        assert_eq!(stats.direct, 2);
        assert_eq!(stats.fallback, 1);
        assert_eq!(stats.blocked, 1);
        assert!((stats.fallback_rate() - 0.25).abs() < 1e-9);
    }

    #[test]
    fn autohide_guard_blocks_false_blur_triggers() {
        // True external blur hides
        assert!(should_autohide_after_blur(true, true, false, false, false));
        // Refocused during 80ms debounce window (generation changed) -> stay open
        assert!(!should_autohide_after_blur(
            false, true, false, false, false
        ));
        // Bar already hidden -> no-op
        assert!(!should_autohide_after_blur(
            true, false, false, false, false
        ));
        // Window is focused again -> stay open
        assert!(!should_autohide_after_blur(true, true, true, false, false));
        // Focus moved to own flyout / avatar menu / settings window -> stay open
        assert!(!should_autohide_after_blur(true, true, false, true, false));
        // GK_NO_AUTOHIDE=1 active -> stay open
        assert!(!should_autohide_after_blur(true, true, false, false, true));
    }

    #[test]
    fn warmup_readiness_gate_wakes_immediately_and_times_out_safely() {
        let controller = std::sync::Arc::new(BarController::new());
        assert!(!controller.is_frontend_ready());

        // Timeout cleanly if nobody signals
        assert!(!controller.wait_until_frontend_ready(Duration::from_millis(15)));

        // Signal from another thread wakes waiter well before timeout
        let cloned = std::sync::Arc::clone(&controller);
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            cloned.mark_frontend_ready();
        });
        assert!(controller.wait_until_frontend_ready(Duration::from_millis(200)));
        handle.join().expect("signal thread finishes");

        // Subsequent calls take atomic fast path
        assert!(controller.is_frontend_ready());
        assert!(controller.wait_until_frontend_ready(Duration::from_millis(0)));
    }

    #[test]
    fn remembers_dragged_position_and_clears_back_to_configured_mode() {
        let controller = BarController::new();
        controller.record_remembered_position(420, 260);
        assert_eq!(
            controller.position_mode(),
            PositionMode::Remembered { x: 420, y: 260 }
        );

        controller.clear_remembered_position();
        assert!(!matches!(
            controller.position_mode(),
            PositionMode::Remembered { .. }
        ));
    }
}
