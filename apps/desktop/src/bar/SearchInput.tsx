import type { ChangeEvent, KeyboardEvent, RefObject } from 'react';
import { useT } from '../i18n';
import { useBarStore } from '../state/barStore';

export interface SearchInputProps {
  inputRef?: RefObject<HTMLInputElement | null>;
  onQueryChange?: (value: string) => void;
  onKeyDown?: (event: KeyboardEvent<HTMLInputElement>) => void;
}

export function SearchInput({ inputRef, onQueryChange, onKeyDown }: SearchInputProps) {
  const t = useT();
  const query = useBarStore((state) => state.query);
  const setQuery = useBarStore((state) => state.setQuery);

  const handleChange = (event: ChangeEvent<HTMLInputElement>) => {
    const nextValue = event.target.value;
    setQuery(nextValue);
    onQueryChange?.(nextValue);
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
      onKeyDown={onKeyDown}
      autoComplete="off"
      spellCheck={false}
    />
  );
}
