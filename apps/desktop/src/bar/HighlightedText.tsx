import { memo } from 'react';
import styles from './HighlightedText.module.css';

export interface HighlightedTextProps {
  text: string;
  matchIndices?: number[] | undefined;
}

/**
 * Renders `text` with Unicode codepoint-aligned `<mark>` highlights for `matchIndices` returned
 * by `gk-core::search_index`. Keeps `textContent` bit-for-bit identical to `text`.
 */
export const HighlightedText = memo(function HighlightedText({
  text,
  matchIndices,
}: HighlightedTextProps) {
  if (!matchIndices || matchIndices.length === 0) {
    return <>{text}</>;
  }

  const chars = Array.from(text);
  const indexSet = new Set<number>();
  for (const idx of matchIndices) {
    if (Number.isInteger(idx) && idx >= 0 && idx < chars.length) {
      indexSet.add(idx);
    }
  }
  if (indexSet.size === 0) {
    return <>{text}</>;
  }

  const runs: Array<{ text: string; matched: boolean; start: number }> = [];
  let cursor = 0;
  while (cursor < chars.length) {
    const matched = indexSet.has(cursor);
    const start = cursor;
    let slice = '';
    while (cursor < chars.length && indexSet.has(cursor) === matched) {
      slice += chars[cursor] ?? '';
      cursor += 1;
    }
    runs.push({ text: slice, matched, start });
  }

  return (
    <>
      {runs.map((run) =>
        run.matched ? (
          <mark key={run.start} className={styles.match}>
            {run.text}
          </mark>
        ) : (
          <span key={run.start} className={styles.dimmed}>
            {run.text}
          </span>
        ),
      )}
    </>
  );
});
