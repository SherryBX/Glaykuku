import { useT } from '../i18n';
import type { ResultDisplayMode } from '../state/barStore';
import styles from './AvatarMenu.module.css';

export interface AvatarMenuProps {
  displayMode: ResultDisplayMode;
  theme: 'dark' | 'light';
  onToggleDisplayMode: () => void;
  onToggleTheme: () => void;
  onRefreshIndex?: () => void;
  onResetFrecency: () => void;
  onHideBar: () => void;
}

/**
 * Native 14px Liquid Glass profile menu opened from the borderless 34px right-side avatar.
 */
export function AvatarMenu({
  displayMode,
  theme,
  onToggleDisplayMode,
  onToggleTheme,
  onRefreshIndex,
  onResetFrecency,
  onHideBar,
}: AvatarMenuProps) {
  const t = useT();

  return (
    <div className={styles.wrap}>
      <div
        className={`${styles.menu ?? ''} gk-flyout-glass`.trim()}
        role="menu"
        aria-label={t('bar.avatarLabel')}
        data-testid="gk-avatar-menu"
      >
        <span className="gk-flyout-snapshot-right" aria-hidden="true" />
        <span className="gk-flyout-tint" aria-hidden="true" />
        <span className="gk-material-sheen" aria-hidden="true" />
        <ul className={styles.list}>
          <li role="none">
            <button
              type="button"
              role="menuitem"
              className={styles.itemButton}
              data-testid="gk-avatar-menu-mode"
              onClick={onToggleDisplayMode}
            >
              <span className={styles.itemLeading}>
                <svg
                  className={styles.icon}
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.75"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                >
                  <rect x="3" y="4" width="18" height="5" rx="1.5" />
                  <rect x="3" y="12" width="18" height="8" rx="1.5" />
                </svg>
                <span>{t('bar.menuDisplayMode')}</span>
              </span>
              <span className={styles.badge}>
                {displayMode === 'panel' ? t('bar.modePanel') : t('bar.modeInline')}
              </span>
            </button>
          </li>
          <li role="none">
            <button
              type="button"
              role="menuitem"
              className={styles.itemButton}
              data-testid="gk-avatar-menu-theme"
              onClick={onToggleTheme}
            >
              <span className={styles.itemLeading}>
                <svg
                  className={styles.icon}
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.75"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                >
                  <circle cx="12" cy="12" r="4" />
                  <path d="M12 2v2" />
                  <path d="M12 20v2" />
                  <path d="m4.93 4.93 1.41 1.41" />
                  <path d="m17.66 17.66 1.41 1.41" />
                  <path d="M2 12h2" />
                  <path d="M20 12h2" />
                </svg>
                <span>{t('bar.menuTheme')}</span>
              </span>
              <span className={styles.badge}>
                {theme === 'light' ? t('bar.themeLight') : t('bar.themeDark')}
              </span>
            </button>
          </li>
          {onRefreshIndex ? (
            <li role="none">
              <button
                type="button"
                role="menuitem"
                className={styles.itemButton}
                data-testid="gk-avatar-menu-refresh"
                onClick={onRefreshIndex}
              >
                <span className={styles.itemLeading}>
                  <svg
                    className={styles.icon}
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.75"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    aria-hidden="true"
                  >
                    <path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
                    <path d="M3 3v5h5" />
                    <path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16" />
                    <path d="M16 16h5v5" />
                  </svg>
                  <span>{t('bar.menuRefreshApps')}</span>
                </span>
              </button>
            </li>
          ) : null}
          <li role="none">
            <button
              type="button"
              role="menuitem"
              className={styles.itemButton}
              data-testid="gk-avatar-menu-reset"
              onClick={onResetFrecency}
            >
              <span className={styles.itemLeading}>
                <svg
                  className={styles.icon}
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.75"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                >
                  <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
                  <path d="M3 3v5h5" />
                </svg>
                <span>{t('bar.menuResetLearning')}</span>
              </span>
            </button>
          </li>
          <li role="separator" className={styles.divider} />
          <li role="none">
            <button
              type="button"
              role="menuitem"
              className={styles.itemButton}
              data-testid="gk-avatar-menu-hide"
              onClick={onHideBar}
            >
              <span className={styles.itemLeading}>
                <svg
                  className={styles.icon}
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.75"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                >
                  <path d="M18 6 6 18" />
                  <path d="m6 6 12 12" />
                </svg>
                <span>{t('bar.menuHide')}</span>
              </span>
            </button>
          </li>
        </ul>
      </div>
    </div>
  );
}
