import type { CSSProperties, PointerEvent, ReactNode } from 'react';
import { useT } from '../i18n';
import { hideBar, startDragBar, type HideReason } from '../ipc/client';
import styles from './BarShell.module.css';

const DRAG_THRESHOLD_PX = 4;

export interface BarShellProps {
  leftSlot?: ReactNode;
  triggerLabel?: string | null;
  children: ReactNode;
  chip?: ReactNode;
  rightSlot?: ReactNode;
  flyout?: ReactNode;
  backdropImageUrl?: string | null;
  motionClassName?: string;
  onHideBar?: (reason: HideReason) => void;
}

/**
 * Returns `true` when the pointer target sits outside the bar surface and any secondary flyout.
 */
export function isOutsideBarSurface(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) {
    return false;
  }
  return target.closest('[data-gk-bar="true"], [data-gk-flyout="true"]') === null;
}

/**
 * Determines how a primary pointer-down inside the floating bar should trigger native OS dragging:
 * - `'none'` on interactive buttons/links/options or a non-empty text input (preserves text selection);
 * - `'threshold'` on an empty text input (clicking focuses immediately; dragging >4px moves the bar);
 * - `'immediate'` on non-interactive bar chrome (glass frame, padding, search icon).
 */
export function canStartBarDrag(target: EventTarget | null): 'immediate' | 'threshold' | 'none' {
  if (!(target instanceof Element)) {
    return 'none';
  }
  if (
    target.closest(
      'button, a, [role="button"], [role="option"], [role="menuitem"], [data-no-drag="true"]',
    ) !== null
  ) {
    return 'none';
  }
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return target.value.length === 0 ? 'threshold' : 'none';
  }
  return 'immediate';
}

export function BarShell({
  leftSlot,
  triggerLabel,
  children,
  chip,
  rightSlot,
  flyout,
  backdropImageUrl,
  motionClassName,
  onHideBar,
}: BarShellProps) {
  const t = useT();

  const handleStagePointerDown = (event: PointerEvent<HTMLElement>) => {
    if (!isOutsideBarSurface(event.target)) {
      return;
    }
    if (onHideBar) {
      onHideBar('blur');
    } else {
      void hideBar('blur').catch(() => {
        // Non-Tauri environment fallback.
      });
    }
  };

  const handleBarPointerDown = (event: PointerEvent<HTMLElement>) => {
    if (event.button !== 0 || typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) {
      return;
    }
    const mode = canStartBarDrag(event.target);
    if (mode === 'none') {
      return;
    }
    if (mode === 'immediate') {
      event.preventDefault();
      void startDragBar().catch(() => {
        // Ignore outside native Tauri shell.
      });
      return;
    }

    const startX = event.clientX;
    const startY = event.clientY;
    const cleanup = () => {
      window.removeEventListener('pointermove', onMove, true);
      window.removeEventListener('pointerup', cleanup, true);
      window.removeEventListener('pointercancel', cleanup, true);
    };
    const onMove = (moveEvent: globalThis.PointerEvent) => {
      if (Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY) >= DRAG_THRESHOLD_PX) {
        cleanup();
        void startDragBar().catch(() => {
          // Ignore outside native Tauri shell.
        });
      }
    };
    window.addEventListener('pointermove', onMove, true);
    window.addEventListener('pointerup', cleanup, true);
    window.addEventListener('pointercancel', cleanup, true);
  };

  const anchorStyle: CSSProperties | undefined = backdropImageUrl
    ? ({ '--gk-snapshot-image': `url("${backdropImageUrl}")` } as CSSProperties)
    : undefined;

  const barClassNames = [styles.bar, 'gk-bar', 'gk-material', motionClassName]
    .filter(Boolean)
    .join(' ');

  return (
    <main
      className={`${styles.stage ?? ''} gk-stage`.trim()}
      data-testid="gk-stage"
      aria-label={t('bar.ariaLabel')}
      onPointerDown={handleStagePointerDown}
    >
      <div
        className={styles.anchor}
        style={anchorStyle}
        data-has-snapshot={backdropImageUrl ? 'true' : 'false'}
      >
        <section
          className={barClassNames}
          data-gk-bar="true"
          data-testid="gk-bar"
          onPointerDown={handleBarPointerDown}
        >
          <span className="gk-material-snapshot" aria-hidden="true" />
          <span className="gk-material-tint" aria-hidden="true" />
          {leftSlot}
          {triggerLabel ? (
            <span className={styles.triggerPill} data-testid="gk-trigger-pill" aria-hidden="true">
              {triggerLabel}
            </span>
          ) : null}
          <div className={styles.inputSlot}>{children}</div>
          {chip ? (
            <div className={styles.chipSlot} data-slot="chip" data-testid="gk-chip-slot">
              {chip}
            </div>
          ) : null}
          {rightSlot}
        </section>
        {flyout ? (
          <div
            className={`${styles.flyoutSlot ?? ''} gk-flyout-slot`.trim()}
            data-gk-flyout="true"
            data-testid="gk-flyout-slot"
          >
            {flyout}
          </div>
        ) : null}
      </div>
    </main>
  );
}
