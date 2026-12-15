import type { HideReason } from '../ipc/client';

export interface KeyEventLike {
  key: string;
  keyCode?: number;
  isComposing?: boolean;
  nativeEvent?: {
    isComposing?: boolean;
    keyCode?: number;
  };
  ctrlKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
  metaKey?: boolean;
  preventDefault: () => void;
}

export interface KeyboardDispatchContext {
  query: string;
  isComposing: boolean;
  /** True during the same tick immediately following `compositionend` (Sogou/WeChat IME guard). */
  justEndedComposition?: boolean;
  flyoutOpen?: boolean;
  detachedOpen?: boolean;
  resultCount?: number;
  hasGhostCompletion?: boolean;
  caretAtEnd?: boolean;
  hasTextSelection?: boolean;
  onClearQuery: () => void;
  onHideBar: (reason: HideReason) => void;
  onCloseFlyout?: () => void;
  onCloseDetached?: () => void;
  onToggleFlyout?: () => void;
  onStepSelection?: (delta: number) => void;
  onStepFlyoutAction?: (delta: number) => void;
  onAcceptGhostCompletion?: () => void;
  onExecutePrimary?: () => void;
  onExecuteSecondary?: () => void;
  onExecuteAlternate?: () => void;
  onExecuteFlyoutAction?: () => void;
  onQuickExecuteIndex?: (index: number) => void;
  onCopyCandidate?: () => void;
  onOpenSettings?: () => void;
}

export type KeyboardDispatchAction =
  | 'ime-ignored'
  | 'close-flyout'
  | 'close-detached'
  | 'toggle-flyout'
  | 'clear-query'
  | 'hide-bar'
  | 'step-selection'
  | 'step-flyout'
  | 'accept-completion'
  | 'execute-primary'
  | 'execute-secondary'
  | 'execute-alternate'
  | 'execute-flyout'
  | 'quick-execute'
  | 'copy-candidate'
  | 'open-settings'
  | 'unhandled';

export interface KeyboardDispatchResult {
  handled: boolean;
  action: KeyboardDispatchAction;
}

/**
 * Triple-check IME composition detector guarding against Chromium/WebView2 emitting
 * `keyCode === 229` or `key === "Process"` during Microsoft Pinyin, Sogou, and WeChat IME input.
 */
export function isImeEvent(event: KeyEventLike, externalComposing: boolean): boolean {
  if (externalComposing) {
    return true;
  }
  if (event.isComposing === true || event.nativeEvent?.isComposing === true) {
    return true;
  }
  if (event.keyCode === 229 || event.nativeEvent?.keyCode === 229) {
    return true;
  }
  return event.key === 'Process';
}

/**
 * Unified keyboard dispatcher for the Glaykuku floating bar, ActionFlyout, and DetachedView.
 *
 * Strictly preserves IME safety:
 * 1. Any event during active composition (`isImeEvent`) is ignored without calling `preventDefault`.
 * 2. An `Enter` arriving in the same tick immediately after `compositionend` (Sogou/WeChat commit
 *    quirk) is also ignored so confirming pinyin text never accidentally executes a result.
 */
export function dispatchBarKeyDown(
  event: KeyEventLike,
  ctx: KeyboardDispatchContext,
): KeyboardDispatchResult {
  if (isImeEvent(event, ctx.isComposing)) {
    return { handled: false, action: 'ime-ignored' };
  }

  // Post-compositionend same-tick Enter suppression (Sogou / WeChat IME commit guard).
  if (ctx.justEndedComposition === true && event.key === 'Enter') {
    return { handled: false, action: 'ime-ignored' };
  }

  const hasCtrl = event.ctrlKey === true && event.altKey !== true && event.metaKey !== true;
  const hasAlt = event.altKey === true && event.ctrlKey !== true && event.metaKey !== true;
  const noMods =
    event.ctrlKey !== true &&
    event.altKey !== true &&
    event.metaKey !== true &&
    event.shiftKey !== true;

  // 1. Escape hierarchy: Flyout -> DetachedView -> Non-empty query -> Hide bar
  if (event.key === 'Escape') {
    event.preventDefault();
    if (ctx.flyoutOpen === true && ctx.onCloseFlyout) {
      ctx.onCloseFlyout();
      return { handled: true, action: 'close-flyout' };
    }
    if (ctx.detachedOpen === true && ctx.onCloseDetached) {
      ctx.onCloseDetached();
      return { handled: true, action: 'close-detached' };
    }
    if (ctx.query.length > 0) {
      ctx.onClearQuery();
      return { handled: true, action: 'clear-query' };
    }
    ctx.onHideBar('esc');
    return { handled: true, action: 'hide-bar' };
  }

  // 1b. Ctrl+, opens native Settings window
  if (hasCtrl && event.key === ',' && ctx.onOpenSettings) {
    event.preventDefault();
    ctx.onOpenSettings();
    return { handled: true, action: 'open-settings' };
  }

  // 2. ActionFlyout modal keyboard scope
  if (ctx.flyoutOpen === true) {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      ctx.onStepFlyoutAction?.(1);
      return { handled: true, action: 'step-flyout' };
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      ctx.onStepFlyoutAction?.(-1);
      return { handled: true, action: 'step-flyout' };
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      ctx.onExecuteFlyoutAction?.();
      return { handled: true, action: 'execute-flyout' };
    }
    if (hasCtrl && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      ctx.onCloseFlyout?.();
      return { handled: true, action: 'close-flyout' };
    }
    return { handled: false, action: 'unhandled' };
  }

  const resultCount = ctx.resultCount ?? 0;

  // 3. Ctrl+K toggles ActionFlyout
  if (hasCtrl && event.key.toLowerCase() === 'k' && resultCount > 0) {
    event.preventDefault();
    ctx.onToggleFlyout?.();
    return { handled: true, action: 'toggle-flyout' };
  }

  // 4. Ctrl+1..9 quick execute Nth result directly
  if (hasCtrl && event.key >= '1' && event.key <= '9') {
    const idx = Number(event.key) - 1;
    if (idx < resultCount) {
      event.preventDefault();
      ctx.onQuickExecuteIndex?.(idx);
      return { handled: true, action: 'quick-execute' };
    }
  }

  // 5. Ctrl+C with empty text selection copies active candidate title/path
  if (
    hasCtrl &&
    event.key.toLowerCase() === 'c' &&
    ctx.hasTextSelection !== true &&
    resultCount > 0 &&
    ctx.onCopyCandidate
  ) {
    event.preventDefault();
    ctx.onCopyCandidate();
    return { handled: true, action: 'copy-candidate' };
  }

  // 6. Enter / Ctrl+Enter / Alt+Enter execution
  if (event.key === 'Enter') {
    if (hasCtrl && ctx.onExecuteSecondary) {
      event.preventDefault();
      ctx.onExecuteSecondary();
      return { handled: true, action: 'execute-secondary' };
    }
    if (hasAlt && ctx.onExecuteAlternate) {
      event.preventDefault();
      ctx.onExecuteAlternate();
      return { handled: true, action: 'execute-alternate' };
    }
    if (noMods && ctx.onExecutePrimary) {
      event.preventDefault();
      ctx.onExecutePrimary();
      return { handled: true, action: 'execute-primary' };
    }
  }

  // 7. Up/Down navigation
  if (event.key === 'ArrowDown' && noMods && resultCount > 0) {
    event.preventDefault();
    ctx.onStepSelection?.(1);
    return { handled: true, action: 'step-selection' };
  }
  if (event.key === 'ArrowUp' && noMods && resultCount > 0) {
    event.preventDefault();
    ctx.onStepSelection?.(-1);
    return { handled: true, action: 'step-selection' };
  }

  // 8. Tab / Shift+Tab: accept ghost completion if single result, else cycle candidates
  if (
    event.key === 'Tab' &&
    event.ctrlKey !== true &&
    event.altKey !== true &&
    event.metaKey !== true
  ) {
    if (event.shiftKey !== true && resultCount === 1 && ctx.hasGhostCompletion === true) {
      event.preventDefault();
      ctx.onAcceptGhostCompletion?.();
      return { handled: true, action: 'accept-completion' };
    }
    if (resultCount > 0 && ctx.detachedOpen !== true) {
      event.preventDefault();
      ctx.onStepSelection?.(event.shiftKey === true ? -1 : 1);
      return { handled: true, action: 'step-selection' };
    }
  }

  // 9. ArrowRight at caret end: accept ghost completion first, else open ActionFlyout
  if (event.key === 'ArrowRight' && noMods && ctx.caretAtEnd === true) {
    if (ctx.hasGhostCompletion === true && ctx.onAcceptGhostCompletion) {
      event.preventDefault();
      ctx.onAcceptGhostCompletion();
      return { handled: true, action: 'accept-completion' };
    }
    if (resultCount > 0 && ctx.onToggleFlyout) {
      event.preventDefault();
      ctx.onToggleFlyout();
      return { handled: true, action: 'toggle-flyout' };
    }
  }

  return { handled: false, action: 'unhandled' };
}
