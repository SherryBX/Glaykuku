import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import {
  motionPhaseToClassName,
  scheduleAnimatedHide,
  type AnimatedHideHandle,
  type BarMotionPhase,
} from '../design/motion';
import { events, hideBar, type HideReason } from '../ipc/client';
import { useBarStore } from '../state/barStore';
import { measureAndReportFocusLatency } from './perf';

export interface BarLifecycleCallbacks {
  onShown?: (monitorScale: number) => void;
  onHidden?: () => void;
}

export interface BarLifecycleControls {
  motionPhase: BarMotionPhase;
  motionClassName: string | undefined;
  requestHide: (reason: HideReason) => void;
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
): BarLifecycleControls {
  const setVisible = useBarStore((state) => state.setVisible);
  const setBackdrop = useBarStore((state) => state.setBackdrop);
  const reset = useBarStore((state) => state.reset);
  const [motionPhase, setMotionPhase] = useState<BarMotionPhase>('idle');
  const pendingHideRef = useRef<AnimatedHideHandle | null>(null);
  const callbacksRef = useRef(callbacks);
  callbacksRef.current = callbacks;

  const cancelPendingHide = useCallback(() => {
    pendingHideRef.current?.cancel();
    pendingHideRef.current = null;
  }, []);

  const requestHide = useCallback((reason: HideReason) => {
    if (pendingHideRef.current !== null) {
      return;
    }
    const barEl =
      typeof document !== 'undefined'
        ? document.querySelector<HTMLElement>('[data-gk-bar="true"]')
        : null;
    setMotionPhase('exiting');
    pendingHideRef.current = scheduleAnimatedHide({
      element: barEl,
      onComplete: () => {
        pendingHideRef.current = null;
        void hideBar(reason).catch(() => {
          // Non-Tauri environment fallback.
        });
      },
    });
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return undefined;
    }

    const controller = new AbortController();
    const { signal } = controller;
    const unlisteners: Array<() => void> = [];

    const setup = async () => {
      const [unlistenShown, unlistenBackdrop, unlistenHidden] = await Promise.all([
        events.barShown.listen((event) => {
          if (signal.aborted) {
            return;
          }
          const shownAt = performance.now();
          cancelPendingHide();
          document.documentElement.dataset['backdrop'] = event.payload.backdropKind;
          setBackdrop(event.payload.backdropKind, event.payload.backdropUrl);
          setVisible(true);
          setMotionPhase('entering');
          focusSearchInput(inputRef);
          measureAndReportFocusLatency(shownAt);
          callbacksRef.current.onShown?.(event.payload.monitorScale ?? 1);
        }),
        events.backdropUpdated.listen((event) => {
          if (signal.aborted) {
            return;
          }
          document.documentElement.dataset['backdrop'] = event.payload.backdropKind;
          setBackdrop(event.payload.backdropKind, event.payload.backdropUrl);
        }),
        events.barHidden.listen(() => {
          if (signal.aborted) {
            return;
          }
          cancelPendingHide();
          setMotionPhase('idle');
          setVisible(false);
          reset();
          callbacksRef.current.onHidden?.();
        }),
      ]);
      if (signal.aborted) {
        unlistenShown();
        unlistenBackdrop();
        unlistenHidden();
        return;
      }
      unlisteners.push(unlistenShown, unlistenBackdrop, unlistenHidden);
    };

    void setup().catch(() => {
      // Non-Tauri environment fallback.
    });

    return () => {
      cancelPendingHide();
      controller.abort();
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, [cancelPendingHide, inputRef, reset, setBackdrop, setVisible]);

  return {
    motionPhase,
    motionClassName: motionPhaseToClassName(motionPhase),
    requestHide,
  };
}
