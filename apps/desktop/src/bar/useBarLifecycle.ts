import { useEffect, type RefObject } from 'react';
import { events } from '../ipc/client';
import { useBarStore } from '../state/barStore';
import { measureAndReportFocusLatency } from './perf';

export interface BarLifecycleCallbacks {
  onShown?: (monitorScale: number) => void;
  onHidden?: () => void;
}

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function focusSearchInput(inputRef: RefObject<HTMLInputElement | null>): void {
  const focusNow = () => {
    const el = inputRef.current;
    if (!el) {
      return;
    }
    el.focus({ preventScroll: true });
    el.setSelectionRange(el.value.length, el.value.length);
  };

  focusNow();
  if (typeof window !== 'undefined' && typeof window.requestAnimationFrame === 'function') {
    window.requestAnimationFrame(focusNow);
  }
}

export function useBarLifecycle(
  inputRef: RefObject<HTMLInputElement | null>,
  callbacks: BarLifecycleCallbacks = {},
): void {
  const setVisible = useBarStore((state) => state.setVisible);
  const setBackdrop = useBarStore((state) => state.setBackdrop);
  const reset = useBarStore((state) => state.reset);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return undefined;
    }

    const controller = new AbortController();
    const { signal } = controller;
    const unlisteners: Array<() => void> = [];

    const setup = async () => {
      const [unlistenShown, unlistenHidden] = await Promise.all([
        events.barShown.listen((event) => {
          if (signal.aborted) {
            return;
          }
          const shownAt = performance.now();
          document.documentElement.dataset['backdrop'] = event.payload.backdropKind;
          setBackdrop(event.payload.backdropKind, event.payload.backdropUrl);
          setVisible(true);
          focusSearchInput(inputRef);
          measureAndReportFocusLatency(shownAt);
          callbacks.onShown?.(event.payload.monitorScale ?? 1);
        }),
        events.barHidden.listen(() => {
          if (signal.aborted) {
            return;
          }
          setVisible(false);
          reset();
          callbacks.onHidden?.();
        }),
      ]);
      if (signal.aborted) {
        unlistenShown();
        unlistenHidden();
        return;
      }
      unlisteners.push(unlistenShown, unlistenHidden);
    };

    void setup().catch(() => {
      // Non-Tauri environment fallback.
    });

    return () => {
      controller.abort();
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, [callbacks, inputRef, reset, setBackdrop, setVisible]);
}
