import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  HIDE_FALLBACK_TIMEOUT_MS,
  isReducedMotionPreferred,
  motionPhaseToClassName,
  scheduleAnimatedHide,
} from '../design/motion';

const motionCss = readFileSync(resolve(process.cwd(), 'src/design/motion.css'), 'utf8');

describe('motion system', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    delete document.documentElement.dataset['reducedMotion'];
  });

  afterEach(() => {
    vi.useRealTimers();
    delete document.documentElement.dataset['reducedMotion'];
  });

  it('detects reduced motion from data-reduced-motion attribute', () => {
    expect(isReducedMotionPreferred(document)).toBe(false);
    document.documentElement.dataset['reducedMotion'] = 'true';
    expect(isReducedMotionPreferred(document)).toBe(true);
  });

  it('completes hide immediately when reduced motion is enabled', () => {
    const onComplete = vi.fn();
    scheduleAnimatedHide({ reducedMotion: true, onComplete });
    expect(onComplete).toHaveBeenCalledTimes(1);
  });

  it('waits for animationend or falls back after 150ms timeout', () => {
    const onComplete = vi.fn();
    scheduleAnimatedHide({ reducedMotion: false, onComplete });

    vi.advanceTimersByTime(HIDE_FALLBACK_TIMEOUT_MS - 1);
    expect(onComplete).not.toHaveBeenCalled();

    vi.advanceTimersByTime(1);
    expect(onComplete).toHaveBeenCalledTimes(1);
  });

  it('cancels pending hide cleanly when re-shown before timeout', () => {
    const onComplete = vi.fn();
    const handle = scheduleAnimatedHide({ reducedMotion: false, onComplete });
    handle.cancel();

    vi.advanceTimersByTime(HIDE_FALLBACK_TIMEOUT_MS * 2);
    expect(onComplete).not.toHaveBeenCalled();
  });

  it('resolves early on gk-bar-exit animationend without firing twice', () => {
    const el = document.createElement('section');
    const onComplete = vi.fn();
    scheduleAnimatedHide({ element: el, reducedMotion: false, onComplete });

    const evt = new Event('animationend') as AnimationEvent;
    Object.defineProperty(evt, 'animationName', { value: 'gk-bar-exit' });
    el.dispatchEvent(evt);

    expect(onComplete).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(HIDE_FALLBACK_TIMEOUT_MS * 2);
    expect(onComplete).toHaveBeenCalledTimes(1);
  });

  it('maps motion phases to CSS classes and animates only GPU-composited properties', () => {
    expect(motionPhaseToClassName('idle')).toBeUndefined();
    expect(motionPhaseToClassName('entering')).toBe('gk-motion-enter');
    expect(motionPhaseToClassName('exiting')).toBe('gk-motion-exit');

    // Enforce GPU-only animation discipline: no layout/paint properties inside @keyframes.
    const keyframeBlocks = motionCss.match(/@keyframes[\s\S]*?\n\}/g) ?? [];
    expect(keyframeBlocks.length).toBe(2);
    for (const block of keyframeBlocks) {
      expect(block).not.toMatch(
        /\b(width|height|top|left|right|bottom|margin|padding|box-shadow)\s*:/,
      );
      expect(block).toMatch(/\bopacity\s*:/);
      expect(block).toMatch(/\btransform\s*:/);
    }
  });
});
