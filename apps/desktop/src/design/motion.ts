export type BarMotionPhase = 'idle' | 'entering' | 'exiting';

/** Show animation duration in ms (matches --gk-duration-show). */
export const SHOW_ANIMATION_MS = 140;
/** Hide animation duration in ms (matches --gk-duration-hide). */
export const HIDE_ANIMATION_MS = 90;
/** Hard fallback timeout before notifying backend hide even if animationend never fires. */
export const HIDE_FALLBACK_TIMEOUT_MS = 150;

/**
 * Resolves whether motion should be disabled based on Windows SPI_GETCLIENTAREAANIMATION
 * (`data-reduced-motion="true"`) or CSS media query `prefers-reduced-motion: reduce`.
 */
export function isReducedMotionPreferred(doc: Document | null = null): boolean {
  const targetDoc = doc ?? (typeof document !== 'undefined' ? document : null);
  if (targetDoc?.documentElement.dataset['reducedMotion'] === 'true') {
    return true;
  }
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }
  return false;
}

export function motionPhaseToClassName(phase: BarMotionPhase): string | undefined {
  if (phase === 'entering') {
    return 'gk-motion-enter';
  }
  if (phase === 'exiting') {
    return 'gk-motion-exit';
  }
  return undefined;
}

export interface AnimatedHideHandle {
  cancel: () => void;
}

export interface ScheduleAnimatedHideOptions {
  element?: HTMLElement | null;
  reducedMotion?: boolean;
  fallbackTimeoutMs?: number;
  onComplete: () => void;
}

/**
 * Coordinates the 90ms hide animation before invoking the backend hide command.
 *
 * - If reduced motion is active, `onComplete` runs immediately (`0ms`).
 * - Otherwise listens for `animationend` (`gk-bar-exit`) on `element`, backed by a
 *   guaranteed `150ms` fallback timeout so the bar can never get stuck visible.
 */
export function scheduleAnimatedHide(options: ScheduleAnimatedHideOptions): AnimatedHideHandle {
  const {
    element = null,
    reducedMotion = isReducedMotionPreferred(),
    fallbackTimeoutMs = HIDE_FALLBACK_TIMEOUT_MS,
    onComplete,
  } = options;

  if (reducedMotion || fallbackTimeoutMs <= 0) {
    onComplete();
    return { cancel: () => undefined };
  }

  let settled = false;
  let timerId: ReturnType<typeof setTimeout> | null = null;

  const cleanup = () => {
    if (timerId !== null) {
      clearTimeout(timerId);
      timerId = null;
    }
    if (element) {
      element.removeEventListener('animationend', handleAnimationEnd);
    }
  };

  const finish = () => {
    if (settled) {
      return;
    }
    settled = true;
    cleanup();
    onComplete();
  };

  const handleAnimationEnd = (event: AnimationEvent) => {
    if (event.target !== element) {
      return;
    }
    if (event.animationName && event.animationName !== 'gk-bar-exit') {
      return;
    }
    finish();
  };

  if (element) {
    element.addEventListener('animationend', handleAnimationEnd);
  }
  timerId = setTimeout(finish, fallbackTimeoutMs);

  return {
    cancel: () => {
      if (settled) {
        return;
      }
      settled = true;
      cleanup();
    },
  };
}
