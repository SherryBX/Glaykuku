import {
  useEffect,
  useRef,
  type ChangeEvent,
  type CompositionEvent,
  type KeyboardEvent,
  type RefObject,
} from 'react';
import { useT } from '../i18n';
import { hideBar, type HideReason } from '../ipc/client';
import { useBarStore } from '../state/barStore';
import { dispatchBarKeyDown } from './keyboard';

export interface SearchInputProps {
  inputRef?: RefObject<HTMLInputElement | null>;
  hasGhostCompletion?: boolean;
  onQueryChange?: (value: string) => void;
  onHideBar?: (reason: HideReason) => void;
  onAcceptGhostCompletion?: () => void;
  onExecutePrimary?: () => void;
  onExecuteSecondary?: () => void;
  onExecuteAlternate?: () => void;
  onExecuteFlyoutAction?: () => void;
  onQuickExecuteIndex?: (index: number) => void;
  onCopyCandidate?: () => void;
  onOpenSettings?: () => void;
  onKeyDown?: (event: KeyboardEvent<HTMLInputElement>) => void;
}

export function SearchInput({
  inputRef,
  hasGhostCompletion = false,
  onQueryChange,
  onHideBar,
  onAcceptGhostCompletion,
  onExecutePrimary,
  onExecuteSecondary,
  onExecuteAlternate,
  onExecuteFlyoutAction,
  onQuickExecuteIndex,
  onCopyCandidate,
  onOpenSettings,
  onKeyDown,
}: SearchInputProps) {
  const t = useT();
  const query = useBarStore((state) => state.query);
  const results = useBarStore((state) => state.results);
  const selectedIndex = useBarStore((state) => state.selectedIndex);
  const displayMode = useBarStore((state) => state.displayMode);
  const flyoutOpen = useBarStore((state) => state.flyoutOpen);
  const detachedView = useBarStore((state) => state.detachedView);
  const visible = useBarStore((state) => state.visible);
  const setQuery = useBarStore((state) => state.setQuery);
  const setComposing = useBarStore((state) => state.setComposing);
  const reset = useBarStore((state) => state.reset);
  const stepSelection = useBarStore((state) => state.stepSelection);
  const setFlyoutOpen = useBarStore((state) => state.setFlyoutOpen);
  const stepFlyoutAction = useBarStore((state) => state.stepFlyoutAction);
  const setDetachedView = useBarStore((state) => state.setDetachedView);

  const composingRef = useRef(false);
  const justEndedCompositionRef = useRef(false);
  const clearPostCompTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (!visible) {
      composingRef.current = false;
      justEndedCompositionRef.current = false;
      setComposing(false);
    }
  }, [setComposing, visible]);

  useEffect(() => {
    return () => {
      if (clearPostCompTimerRef.current !== null) {
        clearTimeout(clearPostCompTimerRef.current);
      }
    };
  }, []);

  const handleChange = (event: ChangeEvent<HTMLInputElement>) => {
    const nextValue = event.target.value;
    // Self-heal stale composing state if WebView2 hid/blurred mid-IME without emitting compositionend.
    const native = event.nativeEvent;
    const isRealNonImeInput =
      typeof InputEvent !== 'undefined' &&
      native instanceof InputEvent &&
      !native.isComposing &&
      native.inputType !== 'insertCompositionText' &&
      native.inputType !== 'deleteCompositionText';
    if (composingRef.current && isRealNonImeInput) {
      composingRef.current = false;
      setComposing(false);
    }

    if (!composingRef.current && onQueryChange) {
      // Let `onQueryChange` (`beginQuery`) perform one atomic store update; fall back to `setQuery`
      // only if a custom/test callback did not update the store itself.
      onQueryChange(nextValue);
      if (useBarStore.getState().query !== nextValue) {
        setQuery(nextValue);
      }
    } else {
      setQuery(nextValue);
    }
  };

  const handleCompositionStart = () => {
    composingRef.current = true;
    justEndedCompositionRef.current = false;
    setComposing(true);
    if (clearPostCompTimerRef.current !== null) {
      clearTimeout(clearPostCompTimerRef.current);
      clearPostCompTimerRef.current = null;
    }
  };

  const handleCompositionEnd = (event: CompositionEvent<HTMLInputElement>) => {
    composingRef.current = false;
    setComposing(false);
    // Guard against Sogou/WeChat IME dispatching Enter in the same event-loop turn after compositionend.
    justEndedCompositionRef.current = true;
    if (clearPostCompTimerRef.current !== null) {
      clearTimeout(clearPostCompTimerRef.current);
    }
    clearPostCompTimerRef.current = setTimeout(() => {
      justEndedCompositionRef.current = false;
      clearPostCompTimerRef.current = null;
    }, 0);

    const committed = event.currentTarget.value;
    if (onQueryChange) {
      onQueryChange(committed);
      if (useBarStore.getState().query !== committed) {
        setQuery(committed);
      }
    } else {
      setQuery(committed);
    }
  };

  const handleBlur = () => {
    if (composingRef.current) {
      composingRef.current = false;
      justEndedCompositionRef.current = false;
      setComposing(false);
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    const el = event.currentTarget;
    const selStart = el.selectionStart ?? el.value.length;
    const selEnd = el.selectionEnd ?? el.value.length;
    const hasTextSelection = selStart !== selEnd;
    const caretAtEnd = !hasTextSelection && selEnd === el.value.length;

    const result = dispatchBarKeyDown(event, {
      query,
      isComposing: composingRef.current,
      justEndedComposition: justEndedCompositionRef.current,
      flyoutOpen,
      detachedOpen: detachedView !== null,
      resultCount: results.length,
      hasGhostCompletion,
      caretAtEnd,
      hasTextSelection,
      onClearQuery: () => {
        composingRef.current = false;
        justEndedCompositionRef.current = false;
        setComposing(false);
        reset();
        onQueryChange?.('');
      },
      onHideBar: (reason) => {
        if (onHideBar) {
          onHideBar(reason);
        } else {
          void hideBar(reason).catch(() => {
            // Non-Tauri environment fallback.
          });
        }
      },
      onCloseFlyout: () => {
        setFlyoutOpen(false);
      },
      onCloseDetached: () => {
        setDetachedView(null);
      },
      onToggleFlyout: () => {
        setFlyoutOpen(!flyoutOpen);
      },
      onStepSelection: stepSelection,
      onStepFlyoutAction: stepFlyoutAction,
      ...(onAcceptGhostCompletion ? { onAcceptGhostCompletion } : {}),
      ...(onExecutePrimary ? { onExecutePrimary } : {}),
      ...(onExecuteSecondary ? { onExecuteSecondary } : {}),
      ...(onExecuteAlternate ? { onExecuteAlternate } : {}),
      ...(onExecuteFlyoutAction ? { onExecuteFlyoutAction } : {}),
      ...(onQuickExecuteIndex ? { onQuickExecuteIndex } : {}),
      ...(onCopyCandidate ? { onCopyCandidate } : {}),
      ...(onOpenSettings ? { onOpenSettings } : {}),
    });
    if (!result.handled) {
      onKeyDown?.(event);
    }
  };

  const panelExpanded =
    displayMode === 'panel' &&
    query.trim().length > 0 &&
    results.length > 0 &&
    detachedView === null;
  const isExpanded = panelExpanded || flyoutOpen || detachedView !== null;
  const activeDescendant = panelExpanded ? `gk-panel-option-${String(selectedIndex)}` : undefined;

  return (
    <input
      ref={inputRef}
      type="text"
      role="combobox"
      aria-expanded={isExpanded ? 'true' : 'false'}
      aria-autocomplete="both"
      aria-controls={panelExpanded ? 'gk-result-listbox' : 'gk-inline-result'}
      aria-activedescendant={activeDescendant}
      aria-label={t('bar.ariaLabel')}
      className="gk-search-input"
      placeholder={t('bar.placeholder')}
      value={query}
      onChange={handleChange}
      onCompositionStart={handleCompositionStart}
      onCompositionEnd={handleCompositionEnd}
      onBlur={handleBlur}
      onKeyDown={handleKeyDown}
      autoComplete="off"
      spellCheck={false}
    />
  );
}
