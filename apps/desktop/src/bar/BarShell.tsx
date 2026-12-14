import type { CSSProperties, PointerEvent, ReactNode } from 'react';
import { useT } from '../i18n';
import { hideBar, type HideReason } from '../ipc/client';
import styles from './BarShell.module.css';

export interface BarShellProps {
  leftSlot?: ReactNode;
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

export function BarShell({
  leftSlot,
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
      <div className={styles.anchor} style={anchorStyle}>
        <section className={barClassNames} data-gk-bar="true" data-testid="gk-bar">
          <span className="gk-material-snapshot" aria-hidden="true" />
          <span className="gk-material-tint" aria-hidden="true" />
          <span className="gk-material-sheen" aria-hidden="true" />
          {leftSlot}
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
