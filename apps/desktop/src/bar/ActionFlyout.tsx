import { Fragment, type ReactNode } from 'react';
import { useT } from '../i18n';
import type { SearchAction } from '../ipc/client';
import styles from './ActionFlyout.module.css';

export interface ActionFlyoutProps {
  actions: SearchAction[];
  selectedIndex: number;
  onSelectIndex: (index: number) => void;
  onExecute: (action: SearchAction) => void;
}

function renderActionIcon(action: SearchAction): ReactNode {
  if (action.dangerous) {
    return (
      <>
        <path d="M3 6h18" />
        <path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2" />
        <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" />
      </>
    );
  }
  switch (action.id) {
    case 'open':
    case 'primary':
      return (
        <>
          <path d="M7 17 17 7" />
          <path d="M8 7h9v9" />
        </>
      );
    case 'reveal':
      return <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />;
    case 'copy':
    case 'copy_title':
      return (
        <>
          <rect x="9" y="9" width="11" height="11" rx="2" />
          <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
        </>
      );
    case 'run':
      return <polygon points="6 4 20 12 6 20 6 4" />;
    default:
      return (
        <>
          <circle cx="12" cy="12" r="8" />
          <path d="m10 9 5 3-5 3V9Z" />
        </>
      );
  }
}

/**
 * On-demand 12px secondary action menu (`Ctrl+K` or `ArrowRight` at caret end).
 * Anchored 8px below the command bar, 280px wide, crafted as a native Windows 11 Fluent flyout.
 */
export function ActionFlyout({
  actions,
  selectedIndex,
  onSelectIndex,
  onExecute,
}: ActionFlyoutProps) {
  const t = useT();

  if (actions.length === 0) {
    return null;
  }

  return (
    <div className={styles.wrap}>
      <div
        className={`${styles.flyout ?? ''} gk-flyout-glass`.trim()}
        role="menu"
        aria-label={t('bar.actionsTitle')}
        data-testid="gk-action-flyout"
      >
        <span className="gk-flyout-snapshot-right" aria-hidden="true" />
        <span className="gk-flyout-tint" aria-hidden="true" />
        <span className="gk-material-sheen" aria-hidden="true" />
        <ul className={styles.list}>
          {actions.map((action, index) => {
            const isSelected = index === selectedIndex;
            const prevAction = index > 0 ? actions[index - 1] : undefined;
            const showDivider =
              action.dangerous === true && prevAction?.dangerous !== true && index > 0;
            const cls = [
              styles.itemButton,
              isSelected ? styles.itemSelected : undefined,
              action.dangerous === true ? styles.itemDanger : undefined,
            ]
              .filter(Boolean)
              .join(' ');
            return (
              <Fragment key={action.id}>
                {showDivider ? <li role="separator" className={styles.divider} /> : null}
                <li role="none">
                  <button
                    type="button"
                    role="menuitem"
                    aria-current={isSelected ? 'true' : undefined}
                    className={cls}
                    data-testid={`gk-flyout-action-${action.id}`}
                    data-selected={isSelected ? 'true' : 'false'}
                    onMouseEnter={() => {
                      onSelectIndex(index);
                    }}
                    onClick={() => {
                      onExecute(action);
                    }}
                  >
                    <span className={styles.itemLeading}>
                      <svg
                        className={styles.actionIcon}
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.75"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        aria-hidden="true"
                      >
                        {renderActionIcon(action)}
                      </svg>
                      <span>{action.title}</span>
                    </span>
                    {action.shortcut ? (
                      <kbd className={styles.shortcut}>{action.shortcut}</kbd>
                    ) : null}
                  </button>
                </li>
              </Fragment>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
