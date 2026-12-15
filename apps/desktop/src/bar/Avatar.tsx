import { useEffect, useState, type MouseEvent } from 'react';
import { useT } from '../i18n';
import styles from './Avatar.module.css';

export interface AvatarProps {
  src?: string | null;
  src2x?: string | null;
  displayName?: string;
  onOpenMenu?: () => void;
}

/**
 * Extracts a single display initial: first CJK character or uppercased ASCII/Unicode letter.
 */
export function extractAvatarInitial(displayName: string | undefined): string {
  const trimmed = displayName?.trim() ?? '';
  if (trimmed.length === 0) {
    return 'G';
  }
  const first = Array.from(trimmed)[0];
  return first ? first.toLocaleUpperCase() : 'G';
}

/**
 * 34px circular borderless avatar positioned on the far right of the Glaykuku bar.
 */
export function Avatar({ src, src2x, displayName, onOpenMenu }: AvatarProps) {
  const t = useT();
  const [imageFailed, setImageFailed] = useState(false);

  useEffect(() => {
    setImageFailed(false);
  }, [src, src2x]);

  const showImage = Boolean(src) && !imageFailed;
  const label = t('bar.avatarLabel');
  const hasDisplayName = Boolean(displayName?.trim());
  const initial = extractAvatarInitial(displayName);
  const srcSet = src && src2x ? `${src} 1x, ${src2x} 2x` : undefined;

  const handleContextMenu = (event: MouseEvent<HTMLButtonElement>) => {
    event.preventDefault();
    onOpenMenu?.();
  };

  return (
    <button
      type="button"
      className={styles.avatarButton}
      data-testid="gk-avatar"
      aria-label={label}
      onClick={() => {
        onOpenMenu?.();
      }}
      onContextMenu={handleContextMenu}
    >
      {showImage && src ? (
        <img
          className={styles.avatarImage}
          data-testid="gk-avatar-img"
          src={src}
          srcSet={srcSet}
          alt={displayName ? `${displayName} (${label})` : label}
          draggable={false}
          onError={() => {
            setImageFailed(true);
          }}
        />
      ) : (
        <span className={styles.avatarFallback} data-testid="gk-avatar-fallback" aria-hidden="true">
          {hasDisplayName ? (
            initial
          ) : (
            <svg
              className={styles.avatarEmblem}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.4"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <circle cx="12" cy="12" r="7.5" opacity="0.42" />
              <path
                d="M12 6.2 15.8 12 12 17.8 8.2 12Z"
                fill="currentColor"
                stroke="none"
                opacity="0.9"
              />
              <circle cx="12" cy="12" r="1.4" fill="var(--gk-solid-bg)" stroke="none" />
            </svg>
          )}
        </span>
      )}
    </button>
  );
}
