import type { PointerEvent, ReactNode } from 'react';
import { useT } from '../i18n';
import { hideBar, type HideReason } from '../ipc/client';

export interface BarShellProps {
  children: ReactNode;
  flyout?: ReactNode;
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

export function BarShell({ children, flyout, onHideBar }: BarShellProps) {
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

  return (
    <main
      className="gk-stage"
      data-testid="gk-stage"
      aria-label={t('bar.ariaLabel')}
      onPointerDown={handleStagePointerDown}
    >
      <div className="gk-bar-anchor">
        <section className="gk-bar" data-gk-bar="true" data-testid="gk-bar">
          {children}
        </section>
        {flyout ? (
          <div className="gk-flyout-slot" data-gk-flyout="true" data-testid="gk-flyout-slot">
            {flyout}
          </div>
        ) : null}
      </div>
    </main>
  );
}
