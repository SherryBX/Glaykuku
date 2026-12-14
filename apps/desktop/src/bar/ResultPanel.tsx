import { useT } from '../i18n';
import type { SearchResultItem } from '../ipc/client';
import { HighlightedText } from './HighlightedText';
import { ResultIcon } from './ResultIcon';
import styles from './ResultPanel.module.css';

export const PANEL_MAX_ROWS = 8;

export interface ResultPanelProps {
  results: SearchResultItem[];
  selectedIndex: number;
  onSelectIndex: (index: number) => void;
  onExecuteIndex: (index: number) => void;
}

/**
 * Optional Panel Mode result list (ADR-0003; disabled by default).
 * Shows at most 8 rows (48px row height, 8px selected row radius) when the user opts into Panel Mode
 * and the query is non-empty.
 */
export function ResultPanel({
  results,
  selectedIndex,
  onSelectIndex,
  onExecuteIndex,
}: ResultPanelProps) {
  const t = useT();
  const visibleRows = results.slice(0, PANEL_MAX_ROWS);

  if (visibleRows.length === 0) {
    return null;
  }

  return (
    <div className={`${styles.panel ?? ''} gk-flyout-glass`.trim()} data-testid="gk-result-panel">
      <span className="gk-flyout-snapshot-left" aria-hidden="true" />
      <span className="gk-flyout-tint" aria-hidden="true" />
      <span className="gk-material-sheen" aria-hidden="true" />
      <ul
        id="gk-result-listbox"
        className={`${styles.list ?? ''} gk-scrollable`.trim()}
        role="listbox"
        aria-label={t('bar.resultsListLabel')}
      >
        {visibleRows.map((item, idx) => {
          const isSelected = idx === selectedIndex;
          const rowCls = [styles.row, isSelected ? styles.rowSelected : undefined]
            .filter(Boolean)
            .join(' ');
          const primaryLabel = item.actions[0]?.title;
          return (
            <li
              key={item.id}
              id={`gk-panel-option-${String(idx)}`}
              role="option"
              aria-selected={isSelected}
              className={rowCls}
              data-testid={`gk-panel-row-${String(idx)}`}
              onMouseEnter={() => {
                onSelectIndex(idx);
              }}
              onMouseDown={(e) => {
                e.preventDefault();
                onExecuteIndex(idx);
              }}
            >
              <ResultIcon icon={item.icon} size="panel" />
              <div className={styles.meta}>
                <span className={styles.title}>
                  <HighlightedText text={item.title} matchIndices={item.matchIndices} />
                </span>
                {item.subtitle ? <span className={styles.subtitle}>{item.subtitle}</span> : null}
              </div>
              <span className={styles.rowHint} aria-hidden="true">
                {primaryLabel ? <span>{primaryLabel}</span> : null}
                <span>↵</span>
              </span>
            </li>
          );
        })}
      </ul>
      <div className={styles.footer} aria-hidden="true">
        <span className={styles.footerGroup}>
          <span className={styles.footerItem}>
            <kbd className={styles.kbd}>↑↓</kbd>
            <span>{t('bar.footerNavigate')}</span>
          </span>
          <span className={styles.footerItem}>
            <kbd className={styles.kbd}>↵</kbd>
            <span>{t('bar.footerOpen')}</span>
          </span>
        </span>
        <span className={styles.footerGroup}>
          <span className={styles.footerItem}>
            <kbd className={styles.kbd}>Ctrl+K</kbd>
            <span>{t('bar.footerActions')}</span>
          </span>
        </span>
      </div>
    </div>
  );
}
