import styles from './KeycapGroup.module.css';

export interface KeycapGroupProps {
  /** Shortcut string such as `"Enter"`, `"Ctrl+Enter"`, `"Ctrl+K"`, `"Alt+Enter"`, or `"↑↓"`. */
  shortcut: string;
  /** Optional tone override for high-emphasis active return keycaps. */
  prominent?: boolean;
}

function formatKeyToken(token: string): string {
  switch (token.toLowerCase()) {
    case 'enter':
    case 'return':
      return '↵';
    case 'escape':
    case 'esc':
      return 'Esc';
    case 'space':
      return 'Space';
    case 'arrowup':
      return '↑';
    case 'arrowdown':
      return '↓';
    default:
      return token;
  }
}

function renderKeyGlyph(token: string) {
  if (token === '↑') {
    return (
      <svg className={styles.glyph} viewBox="0 0 10 10" fill="none" aria-hidden="true">
        <path
          d="M5 8.5V1.8M2.2 4.6L5 1.8L7.8 4.6"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    );
  }
  if (token === '↓') {
    return (
      <svg className={styles.glyph} viewBox="0 0 10 10" fill="none" aria-hidden="true">
        <path
          d="M5 1.5V8.2M2.2 5.4L5 8.2L7.8 5.4"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    );
  }
  return token;
}

/**
 * Splits a chord string (`"Ctrl+Enter"`) into individual precision-sculpted keycaps (`[Ctrl] [↵]`),
 * matching Linear / Raycast / macOS keyboard affordances uniformly across bar, flyout, and settings.
 */
export function KeycapGroup({ shortcut, prominent = false }: KeycapGroupProps) {
  const tokens =
    shortcut === '↑↓'
      ? ['↑', '↓']
      : shortcut
          .split('+')
          .map((part) => part.trim())
          .filter(Boolean)
          .map(formatKeyToken);

  if (tokens.length === 0) {
    return null;
  }

  return (
    <span className={styles.group} aria-hidden="true">
      {tokens.map((token, idx) => {
        const isArrow = token === '↑' || token === '↓';
        return (
          <kbd
            key={`${token}-${String(idx)}`}
            className={[
              styles.key,
              isArrow ? styles.keyIcon : undefined,
              prominent ? styles.keyProminent : undefined,
            ]
              .filter(Boolean)
              .join(' ')}
          >
            {renderKeyGlyph(token)}
          </kbd>
        );
      })}
    </span>
  );
}
