import type { CSSProperties } from 'react';
import { useT } from '../i18n';
import type { SearchResultItem } from '../ipc/client';
import { HighlightedText } from './HighlightedText';
import { KeycapGroup } from './KeycapGroup';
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
 * Optional Panel Mode result list (ADR-0003).
 * Caps visible rows strictly at 8 (`PANEL_MAX_ROWS`), slides a GPU-composited magnetic highlight
 * pill behind the active row, and windows smoothly when navigating beyond the 8th candidate.
 */
export function ResultPanel({
  results,
  selectedIndex,
  onSelectIndex,
  onExecuteIndex,
}: ResultPanelProps) {
  const t = useT();

  if (results.length === 0) {
    return null;
  }

  const maxStart = Math.max(0, results.length - PANEL_MAX_ROWS);
  const windowStart = Math.max(0, Math.min(selectedIndex - PANEL_MAX_ROWS + 1, maxStart));
  const visibleRows = results.slice(windowStart, windowStart + PANEL_MAX_ROWS);
  const activeOffset = Math.max(0, Math.min(selectedIndex - windowStart, visibleRows.length - 1));
  const activeStyle = { '--gk-active-row-index': String(activeOffset) } as CSSProperties;

  return (
    <div className={`${styles.panel ?? ''} gk-flyout-glass`.trim()} data-testid="gk-result-panel">
      <span className="gk-flyout-snapshot-left" aria-hidden="true" />
      <span className="gk-flyout-tint" aria-hidden="true" />
      <ul
        id="gk-result-listbox"
        className={`${styles.list ?? ''} gk-scrollable`.trim()}
        role="listbox"
        aria-label={t('bar.resultsListLabel')}
      >
        <li className={styles.activeBackdrop} style={activeStyle} aria-hidden="true" />
        {visibleRows.map((item, offset) => {
          const idx = windowStart + offset;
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
                {primaryLabel ? (
                  <span className={styles.rowActionLabel}>{primaryLabel}</span>
                ) : null}
                <KeycapGroup shortcut="Enter" prominent />
              </span>
            </li>
          );
        })}
      </ul>
      <div className={styles.footer} aria-hidden="true">
        <span className={styles.footerGroup}>
          <span className={styles.footerItem}>
            <KeycapGroup shortcut="↑↓" />
            <span>{t('bar.footerNavigate')}</span>
          </span>
          <span className={styles.footerItem}>
            <KeycapGroup shortcut="Enter" />
            <span>{t('bar.footerOpen')}</span>
          </span>
        </span>
        <span className={styles.footerGroup}>
          <span className={styles.footerItem}>
            <KeycapGroup shortcut="Ctrl+K" />
            <span>{t('bar.footerActions')}</span>
          </span>
        </span>
      </div>
    </div>
  );
}
