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
  flyoutOpen?: boolean;
  onClearQuery: () => void;
  onHideBar: (reason: HideReason) => void;
  onCloseFlyout?: () => void;
}

export type KeyboardDispatchAction =
  'ime-ignored' | 'close-flyout' | 'clear-query' | 'hide-bar' | 'unhandled';

export interface KeyboardDispatchResult {
  handled: boolean;
  action: KeyboardDispatchAction;
}

/**
 * Detects whether an input keyboard event belongs to an active IME composition session.
 * Guards against Chromium/WebView2 emitting `keyCode === 229` or `Process` during Chinese IME input.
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
 * Unified keyboard dispatcher for the Glaykuku floating bar.
 *
 * Escape lifecycle:
 * 1. Active IME composition -> never intercept (IME cancels composition itself).
 * 2. Open secondary flyout -> close flyout only.
 * 3. Non-empty query -> clear query, keep bar open.
 * 4. Empty query -> hide bar with reason `"esc"`.
 */
export function dispatchBarKeyDown(
  event: KeyEventLike,
  ctx: KeyboardDispatchContext,
): KeyboardDispatchResult {
  if (isImeEvent(event, ctx.isComposing)) {
    return { handled: false, action: 'ime-ignored' };
  }

  if (event.key === 'Escape') {
    event.preventDefault();
    if (ctx.flyoutOpen === true && ctx.onCloseFlyout) {
      ctx.onCloseFlyout();
      return { handled: true, action: 'close-flyout' };
    }
    if (ctx.query.length > 0) {
      ctx.onClearQuery();
      return { handled: true, action: 'clear-query' };
    }
    ctx.onHideBar('esc');
    return { handled: true, action: 'hide-bar' };
  }

  return { handled: false, action: 'unhandled' };
}
