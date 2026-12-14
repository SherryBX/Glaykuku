import type { ChangeEvent } from 'react';
import { useT } from '../i18n';
import { useBarStore } from '../state/barStore';

export interface SearchInputProps {
  onQueryChange?: (value: string) => void;
}

export function SearchInput({ onQueryChange }: SearchInputProps) {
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
      type="text"
      role="combobox"
      aria-expanded="false"
      aria-controls="gk-inline-result"
      aria-label={t('bar.ariaLabel')}
      className="gk-search-input"
      placeholder={t('bar.placeholder')}
      value={query}
      onChange={handleChange}
      autoComplete="off"
      spellCheck={false}
    />
  );
}
