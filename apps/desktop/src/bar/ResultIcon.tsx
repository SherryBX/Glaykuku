import type { IconRef } from '../ipc/client';

export interface ResultIconProps {
  icon?: IconRef | undefined;
  className?: string;
}

/**
 * Renders a 20px crisp monochrome Segoe-Fluent-inspired SVG icon for built-in results
 * or a local/URL image icon when provided.
 */
export function ResultIcon({ icon, className }: ResultIconProps) {
  if (icon?.kind === 'url') {
    return <img className={className} src={icon.url} alt="" aria-hidden="true" draggable={false} />;
  }

  const name = icon?.kind === 'builtin' ? icon.name : 'spark';

  const path = (() => {
    switch (name) {
      case 'code':
        return (
          <>
            <polyline points="16 18 22 12 16 6" />
            <polyline points="8 6 2 12 8 18" />
          </>
        );
      case 'terminal':
        return (
          <>
            <polyline points="4 17 10 11 4 5" />
            <line x1="12" y1="19" x2="20" y2="19" />
          </>
        );
      case 'globe':
        return (
          <>
            <circle cx="12" cy="12" r="9" />
            <path d="M3 12h18" />
            <path d="M12 3a13 13 0 0 1 0 18 13 13 0 0 1 0-18" />
          </>
        );
      case 'calculator':
      case 'calc':
        return (
          <>
            <rect x="4" y="3" width="16" height="18" rx="2" />
            <line x1="8" y1="7" x2="16" y2="7" />
            <line x1="8" y1="12" x2="10" y2="12" />
            <line x1="14" y1="12" x2="16" y2="12" />
            <line x1="8" y1="16" x2="10" y2="16" />
            <line x1="14" y1="16" x2="16" y2="16" />
          </>
        );
      case 'clipboard':
        return (
          <>
            <rect x="8" y="2" width="8" height="4" rx="1" />
            <path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2" />
          </>
        );
      case 'power':
        return (
          <>
            <path d="M12 2v10" />
            <path d="M18.4 6.6a9 9 0 1 1-12.77.04" />
          </>
        );
      case 'folder':
      case 'files':
        return (
          <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
        );
      default:
        return (
          <>
            <rect x="4" y="4" width="16" height="16" rx="4" />
            <circle cx="12" cy="12" r="3" />
          </>
        );
    }
  })();

  return (
    <svg
      className={className}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {path}
    </svg>
  );
}
