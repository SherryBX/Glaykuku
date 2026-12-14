import type { SearchResultItem } from '../ipc/client';
import styles from './GhostCompletion.module.css';

export interface GhostCompletionProps {
  query: string;
  item: SearchResultItem | undefined;
}

/**
 * Computes the ghost-completion suffix ONLY when `item.completion` begins with `query`
 * (case-insensitive) and extends strictly beyond `query`.
 */
export function computeGhostSuffix(
  query: string,
  item: Pick<SearchResultItem, 'completion'> | undefined,
): string | null {
  const completion = item?.completion;
  if (!query || !completion) {
    return null;
  }
  if (completion.length <= query.length) {
    return null;
  }
  if (!completion.toLocaleLowerCase().startsWith(query.toLocaleLowerCase())) {
    return null;
  }
  return completion.slice(query.length);
}

/**
 * Mirrors the exact typed input text invisibly and renders the remaining completion suffix
 * at 38% opacity (`--gk-text-ghost`) with identical typography metrics.
 */
export function GhostCompletion({ query, item }: GhostCompletionProps) {
  const suffix = computeGhostSuffix(query, item);
  if (!suffix) {
    return null;
  }

  return (
    <span className={styles.overlay} aria-hidden="true" data-testid="gk-ghost-completion">
      <span className={styles.prefixMirror}>{query}</span>
      <span className={styles.suffix}>{suffix}</span>
    </span>
  );
}
