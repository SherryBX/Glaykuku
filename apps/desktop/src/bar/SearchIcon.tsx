import styles from './SearchIcon.module.css';

export interface SearchIconProps {
  loading?: boolean;
  active?: boolean;
}

/**
 * 19px Segoe Fluent–inspired search icon (1.85 stroke, round caps).
 * Swaps to a subtle 16px accent progress ring while slow providers are loading.
 */
export function SearchIcon({ loading = false, active = false }: SearchIconProps) {
  if (loading) {
    return (
      <span className={styles.spinnerWrap} data-testid="gk-search-loading" aria-hidden="true">
        <svg className={styles.spinner} viewBox="0 0 24 24" fill="none">
          <circle
            cx="12"
            cy="12"
            r="9"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeDasharray="40 24"
          />
        </svg>
      </span>
    );
  }

  return (
    <svg
      className={[styles.icon, active ? styles.iconActive : undefined].filter(Boolean).join(' ')}
      data-testid="gk-search-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.65"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <circle cx="11" cy="11" r="7.2" />
      <path d="m20 20-3.8-3.8" />
    </svg>
  );
}
