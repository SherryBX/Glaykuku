import { createRef } from 'react';
import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { SearchInput } from '../bar/SearchInput';
import { focusSearchInput } from '../bar/useBarLifecycle';
import { translate } from '../i18n';
import { useBarStore } from '../state/barStore';

describe('focusSearchInput', () => {
  beforeEach(() => {
    useBarStore.setState({
      query: 'hello',
      results: [],
      selectedIndex: 0,
      visible: true,
      locale: 'zh-CN',
    });
  });

  it('focuses the search input and places caret at end of text', () => {
    const ref = createRef<HTMLInputElement | null>();
    render(<SearchInput inputRef={ref} />);

    const input = screen.getByRole<HTMLInputElement>('combobox', {
      name: translate('bar.ariaLabel', 'zh-CN'),
    });
    expect(document.activeElement).not.toBe(input);

    focusSearchInput(ref);

    expect(document.activeElement).toBe(input);
    expect(input.selectionStart).toBe(5);
    expect(input.selectionEnd).toBe(5);
  });
});
