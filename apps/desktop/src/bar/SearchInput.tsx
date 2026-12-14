import { useRef, type ChangeEvent, type KeyboardEvent, type RefObject } from 'react';
import { useT } from '../i18n';
import { hideBar, type HideReason } from '../ipc/client';
import { useBarStore } from '../state/barStore';
import { dispatchBarKeyDown } from './keyboard';

export interface SearchInputProps {
  inputRef?: RefObject<HTMLInputElement | null>;
  onQueryChange?: (value: string) => void;
  onHideBar?: (reason: HideReason) => void;
  onKeyDown?: (event: KeyboardEvent<HTMLInputElement>) => void;
}

export function SearchInput({ inputRef, onQueryChange, onHideBar, onKeyDown }: SearchInputProps) {
  const t = useT();
  const query = useBarStore((state) => state.query);
  const setQuery = useBarStore((state) => state.setQuery);
  const reset = useBarStore((state) => state.reset);
  const composingRef = useRef(false);

  const handleChange = (event: ChangeEvent<HTMLInputElement>) => {
    const nextValue = event.target.value;
    setQuery(nextValue);
    if (!composingRef.current) {
      onQueryChange?.(nextValue);
    }
  };

  const handleCompositionStart = () => {
    composingRef.current = true;
  };

  const handleCompositionEnd = (event: React.CompositionEvent<HTMLInputElement>) => {
    composingRef.current = false;
    const committed = event.currentTarget.value;
    setQuery(committed);
    onQueryChange?.(committed);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    const result = dispatchBarKeyDown(event, {
      query,
      isComposing: composingRef.current,
      onClearQuery: () => {
        reset();
        onQueryChange?.('');
      },
      onHideBar: (reason) => {
        if (onHideBar) {
          onHideBar(reason);
        } else {
          void hideBar(reason).catch(() => {
            // Non-Tauri environment fallback.
          });
        }
      },
    });
    if (!result.handled) {
      onKeyDown?.(event);
    }
  };

  return (
    <input
      ref={inputRef}
      type="text"
      role="combobox"
      aria-expanded="false"
      aria-controls="gk-inline-result"
      aria-label={t('bar.ariaLabel')}
      className="gk-search-input"
      placeholder={t('bar.placeholder')}
      value={query}
      onChange={handleChange}
      onCompositionStart={handleCompositionStart}
      onCompositionEnd={handleCompositionEnd}
      onKeyDown={handleKeyDown}
      autoComplete="off"
      spellCheck={false}
    />
  );
}
