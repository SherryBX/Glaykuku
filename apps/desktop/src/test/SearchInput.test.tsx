import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { SearchInput } from '../bar/SearchInput';
import { translate } from '../i18n';
import { useBarStore } from '../state/barStore';

describe('SearchInput', () => {
  beforeEach(() => {
    useBarStore.setState({
      query: '',
      results: [],
      selectedIndex: 0,
      visible: false,
      locale: 'zh-CN',
    });
  });

  it('renders localized combobox placeholder and updates bar store on input', async () => {
    const user = userEvent.setup();
    const onQueryChange = vi.fn();

    render(<SearchInput onQueryChange={onQueryChange} />);

    const input = screen.getByRole('combobox', { name: translate('bar.ariaLabel', 'zh-CN') });
    expect(input).toHaveAttribute('placeholder', translate('bar.placeholder', 'zh-CN'));

    await user.type(input, 'vscode');

    expect(useBarStore.getState().query).toBe('vscode');
    expect(onQueryChange).toHaveBeenLastCalledWith('vscode');
  });

  it('switches placeholder when locale changes to English', () => {
    useBarStore.getState().setLocale('en');
    render(<SearchInput />);

    const input = screen.getByRole('combobox', { name: translate('bar.ariaLabel', 'en') });
    expect(input).toHaveAttribute('placeholder', translate('bar.placeholder', 'en'));
  });
});
