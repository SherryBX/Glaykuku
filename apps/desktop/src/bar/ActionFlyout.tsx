import { useT } from '../i18n';
import type { SearchAction } from '../ipc/client';
import styles from './ActionFlyout.module.css';

export interface ActionFlyoutProps {
  actions: SearchAction[];
  selectedIndex: number;
  onSelectIndex: (index: number) => void;
  onExecute: (action: SearchAction) => void;
}

/**
 * On-demand 12px secondary action menu (`Ctrl+K` or `ArrowRight` at caret end).
 * Anchored 8px below the command bar, 280px wide, sharing the optical glass rim & shadow tokens.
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
        className={styles.flyout}
        role="menu"
        aria-label={t('bar.actionsTitle')}
        data-testid="gk-action-flyout"
      >
        <ul className={styles.list}>
          {actions.map((action, index) => {
            const isSelected = index === selectedIndex;
            const cls = [
              styles.itemButton,
              isSelected ? styles.itemSelected : undefined,
              action.dangerous === true ? styles.itemDanger : undefined,
            ]
              .filter(Boolean)
              .join(' ');
            return (
              <li key={action.id} role="none">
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
                  <span>{action.title}</span>
                  {action.shortcut ? (
                    <kbd className={styles.shortcut}>{action.shortcut}</kbd>
                  ) : null}
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
