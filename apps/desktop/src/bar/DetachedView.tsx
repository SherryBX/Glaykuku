import type { ReactNode } from 'react';
import { useT } from '../i18n';
import type { DetachedViewSpec } from '../ipc/client';
import styles from './DetachedView.module.css';

export interface DetachedViewRenderProps {
  providerId: string;
  itemId: string;
  payload: string | undefined;
}

export interface DetachedViewProps {
  spec: DetachedViewSpec;
  renderContent?: (props: DetachedViewRenderProps) => ReactNode;
}

/**
 * Unified 680×420 detached surface container (680×(56+420) total with bar) for large-canvas
 * providers (clipboard history, AI answers, plugins). Focus remains in SearchInput on entry and
 * moves cleanly into the content region via Tab.
 */
export function DetachedView({ spec, renderContent }: DetachedViewProps) {
  const t = useT();

  return (
    <section
      className={`${styles.container ?? ''} gk-flyout-glass`.trim()}
      aria-label={spec.title}
      data-testid="gk-detached-view"
      data-provider-id={spec.providerId}
    >
      <span className="gk-flyout-snapshot-left" aria-hidden="true" />
      <span className="gk-flyout-tint" aria-hidden="true" />
      <span className="gk-material-sheen" aria-hidden="true" />
      <header className={styles.header}>
        <span className={styles.title}>{spec.title}</span>
        <span className={styles.escHint}>{t('bar.detachedEscHint')}</span>
      </header>
      <div
        className={`${styles.body ?? ''} gk-scrollable`.trim()}
        // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
        tabIndex={0}
        data-testid="gk-detached-content"
      >
        {renderContent ? (
          renderContent({
            providerId: spec.providerId,
            itemId: spec.itemId,
            payload: spec.payload,
          })
        ) : (
          <div>
            <p>{t('bar.detachedPlaceholder')}</p>
            <p className={styles.meta}>
              {spec.providerId} · {spec.itemId}
              {spec.payload ? ` — ${spec.payload}` : ''}
            </p>
          </div>
        )}
      </div>
    </section>
  );
}
