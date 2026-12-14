//! Deterministic bar window state machine and single-entry `BarController`.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::commands::{BarHidden, BarShown};
use crate::error::AppError;
use crate::window::positioning::BarPositioner;
use gk_core::geometry::PositionMode;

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
                // Cancel any pending hide queued during Showing.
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
                // Coalesce toggle during Showing: alternate between pending hide and none.
                self.pending = match self.pending {
                    Some(PendingOp::Hide(_)) => None,
                    _ => Some(PendingOp::Hide(HideReason::Toggle)),
                };
                TransitionDirective::NoOp
            }
            BarState::Hiding => {
                // Coalesce toggle during Hiding: alternate between pending show and none.
                self.pending = match self.pending {
                    Some(PendingOp::Show) => None,
                    _ => Some(PendingOp::Show),
                };
                TransitionDirective::NoOp
            }
        }
    }

    /// Completes `Showing -> Visible` and returns any coalesced follow-up transition.
    ///
    /// Returns `None` if called in any state other than [`BarState::Showing`] (illegal transition ignored).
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
    ///
    /// Returns `None` if called in any state other than [`BarState::Hiding`] (illegal transition ignored).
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

/// Thread-safe controller mediating all show/hide/toggle operations for the `bar` window.
#[derive(Debug, Default)]
pub struct BarController {
    machine: Mutex<BarStateMachine>,
    positioner: BarPositioner,
}

impl BarController {
    /// Creates a new controller initialized in [`BarState::Hidden`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            machine: Mutex::new(BarStateMachine::new()),
            positioner: BarPositioner::default(),
        }
    }

    /// Invalidates cached display geometry after monitor topology changes.
    pub fn invalidate_display_cache(&self) {
        self.positioner.invalidate_cache();
    }

    /// Returns the current [`BarState`].
    #[must_use]
    pub fn state(&self) -> BarState {
        self.lock_machine().state()
    }

    /// Shows the floating bar window if currently hidden.
    ///
    /// # Errors
    /// Returns [`AppError`] if the `bar` window cannot be located or shown.
    pub fn show(&self, app: &AppHandle) -> Result<(), AppError> {
        let directive = self.lock_machine().request_show();
        self.execute_directive(app, directive)
    }

    /// Hides the floating bar window if currently visible.
    ///
    /// # Errors
    /// Returns [`AppError`] if the `bar` window cannot be located or hidden.
    pub fn hide(&self, app: &AppHandle, reason: HideReason) -> Result<(), AppError> {
        let directive = self.lock_machine().request_hide(reason);
        self.execute_directive(app, directive)
    }

    /// Toggles the floating bar window.
    ///
    /// # Errors
    /// Returns [`AppError`] if the underlying window operation fails.
    pub fn toggle(&self, app: &AppHandle) -> Result<(), AppError> {
        let directive = self.lock_machine().request_toggle();
        self.execute_directive(app, directive)
    }

    fn execute_directive(
        &self,
        app: &AppHandle,
        initial: TransitionDirective,
    ) -> Result<(), AppError> {
        let mut current = initial;
        // Bounded loop drains at most one coalesced follow-up transition safely.
        for _ in 0..4 {
            match current {
                TransitionDirective::NoOp => return Ok(()),
                TransitionDirective::StartShow => {
                    let Some(window) = app.get_webview_window("bar") else {
                        self.lock_machine().abort_show();
                        return Err(AppError::new("WINDOW_NOT_FOUND", "bar window not found"));
                    };
                    let cfg = gk_storage::load_config(&gk_storage::default_config_path());
                    let mode = PositionMode::from_config_str(&cfg.position_mode);
                    let scale = match self.positioner.position_before_show(&window, mode) {
                        Ok(s) => s,
                        Err(err) => {
                            tracing::warn!(%err, "failed to position bar window; falling back");
                            window.scale_factor().unwrap_or(1.0)
                        }
                    };
                    if let Err(err) = window.show() {
                        self.lock_machine().abort_show();
                        return Err(AppError::internal(format!(
                            "failed to show bar window: {err}"
                        )));
                    }
                    let _ = window.set_focus();
                    let _ = BarShown {
                        monitor_scale: scale,
                    }
                    .emit(app);
                    tracing::debug!(monitor_scale = scale, "bar window shown");

                    current = self
                        .lock_machine()
                        .complete_show()
                        .unwrap_or(TransitionDirective::NoOp);
                }
                TransitionDirective::StartHide(reason) => {
                    if let Some(window) = app.get_webview_window("bar") {
                        if let Err(err) = window.hide() {
                            tracing::warn!(%err, ?reason, "failed to hide bar window");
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

    fn lock_machine(&self) -> std::sync::MutexGuard<'_, BarStateMachine> {
        self.machine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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

        // Illegal completions while Hidden
        assert_eq!(sm.complete_show(), None);
        assert_eq!(sm.complete_hide(), None);
        assert!(!sm.abort_show());
        assert_eq!(sm.request_hide(HideReason::Blur), TransitionDirective::NoOp);
        assert_eq!(sm.state(), BarState::Hidden);

        // Move to Visible
        assert_eq!(sm.request_show(), TransitionDirective::StartShow);
        assert_eq!(sm.complete_hide(), None);
        assert_eq!(sm.complete_show(), Some(TransitionDirective::NoOp));

        // Redundant show / illegal completions while Visible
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

        // First toggle during Showing queues a hide.
        assert_eq!(sm.request_toggle(), TransitionDirective::NoOp);
        assert_eq!(sm.state(), BarState::Showing);

        // Completing show immediately starts hiding.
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

        // Toggle twice during Showing -> cancels pending hide, stays Visible.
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

        // Show requested while Hiding queues StartShow on complete_hide.
        assert_eq!(sm.request_show(), TransitionDirective::NoOp);
        assert_eq!(sm.complete_hide(), Some(TransitionDirective::StartShow));
        assert_eq!(sm.state(), BarState::Showing);
    }
}
