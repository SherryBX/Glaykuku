import { translate, useT, type Locale } from '../i18n';
import type { SearchResultItem } from '../ipc/client';
import { useBarStore } from '../state/barStore';
import { HighlightedText } from './HighlightedText';
import { ResultIcon } from './ResultIcon';
import styles from './InlineChip.module.css';

export interface InlineChipProps {
  query: string;
  results: SearchResultItem[];
  selectedIndex: number;
  loading: boolean;
  isComposing?: boolean;
  pendingQuery?: boolean;
  hint: string | null;
  errorMessage: string | null;
  confirmDangerous: boolean;
  onExecutePrimary?: () => void;
  onExpandPanel?: () => void;
}

/**
 * Formats the screen-reader polite announcement for the active inline result candidate.
 */
export function formatLiveAnnouncement(
  item: SearchResultItem,
  selectedIndex: number,
  total: number,
  locale: Locale,
): string {
  const source = item.subtitle ?? item.providerId;
  const pos = selectedIndex + 1;
  if (locale === 'en') {
    return `${item.title}, ${source}, item ${String(pos)} of ${String(total)}`;
  }
  return `${item.title}，${source}，第 ${String(pos)} 项共 ${String(total)} 项`;
}

/**
 * Single-row inline result chip (ADR-0003 default display mode).
 *
 * Renders to the left of the borderless avatar, constrained to 45% of bar width with ellipsis,
 * 6px radius, 120ms crossfade + 4px horizontal slide keyed strictly by `item.id`.
 */
export function InlineChip({
  query,
  results,
  selectedIndex,
  loading,
  isComposing = false,
  pendingQuery = false,
  hint,
  errorMessage,
  confirmDangerous,
  onExecutePrimary,
  onExpandPanel,
}: InlineChipProps) {
  const t = useT();
  const locale = useBarStore((state) => state.locale);

  if (errorMessage) {
    return (
      <div
        className={`${styles.chip ?? ''} ${styles.chipError ?? ''}`.trim()}
        role="status"
        aria-live="assertive"
        data-testid="gk-inline-error"
      >
        <span className={styles.dangerText}>{errorMessage}</span>
      </div>
    );
  }

  if (confirmDangerous) {
    return (
      <div
        className={`${styles.chip ?? ''} ${styles.chipDanger ?? ''}`.trim()}
        role="status"
        aria-live="assertive"
        data-testid="gk-inline-confirm-danger"
      >
        <span className={styles.dangerText}>{t('bar.confirmDangerous')}</span>
      </div>
    );
  }

  const selected = results[selectedIndex];
  if (selected) {
    const announcement = formatLiveAnnouncement(selected, selectedIndex, results.length, locale);
    return (
      <>
        <div className={styles.chip} data-testid="gk-inline-chip">
          <button
            type="button"
            className={styles.chipPrimary}
            onClick={onExecutePrimary}
            tabIndex={-1}
          >
            <ResultIcon icon={selected.icon} size="chip" />
            <span className={styles.textGroup}>
              <span className={styles.title} data-testid="gk-inline-chip-title">
                <HighlightedText text={selected.title} matchIndices={selected.matchIndices} />
              </span>
              {selected.subtitle ? (
                <span className={styles.subtitle}>· {selected.subtitle}</span>
              ) : null}
            </span>
          </button>
          <button
            type="button"
            className={`${styles.counter ?? ''} gk-tabular-nums`.trim()}
            data-testid="gk-inline-chip-counter"
            title={t('bar.expandPanelHint')}
            aria-label={t('bar.expandPanelHint')}
            onClick={onExpandPanel}
            tabIndex={-1}
          >
            {selectedIndex + 1}/{results.length}
          </button>
          <button
            type="button"
            className={styles.returnPill}
            aria-hidden="true"
            onClick={onExecutePrimary}
            tabIndex={-1}
          >
            ↵
          </button>
        </div>
        <span className={styles.srOnly} aria-live="polite" data-testid="gk-inline-live">
          {announcement}
        </span>
      </>
    );
  }

  if (hint) {
    const resolvedHint = translate(hint, locale);
    return (
      <div
        className={`${styles.chip ?? ''} ${styles.chipHint ?? ''}`.trim()}
        aria-live="polite"
        data-testid="gk-inline-hint"
      >
        <span className={styles.subtitle}>{resolvedHint}</span>
      </div>
    );
  }

  if (query.trim().length > 0 && !loading && !isComposing && !pendingQuery) {
    return (
      <div
        className={`${styles.chip ?? ''} ${styles.chipHint ?? ''}`.trim()}
        aria-live="polite"
        data-testid="gk-inline-no-results"
      >
        <span className={styles.subtitle}>{t('bar.noResultsHint')}</span>
      </div>
    );
  }

  return null;
}
