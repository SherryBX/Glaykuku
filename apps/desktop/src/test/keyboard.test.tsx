import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { dispatchBarKeyDown } from '../bar/keyboard';
import { SearchInput } from '../bar/SearchInput';
import { translate } from '../i18n';
import { useBarStore } from '../state/barStore';

describe('Bar keyboard lifecycle & two-stage Escape', () => {
  beforeEach(() => {
    useBarStore.setState({
      query: '',
      results: [],
      selectedIndex: 0,
      visible: true,
      locale: 'zh-CN',
    });
  });

  it('clears non-empty query on first Escape and hides bar on second Escape', () => {
    const onHideBar = vi.fn();
    useBarStore.getState().setQuery('notepad');
    render(<SearchInput onHideBar={onHideBar} />);

    const input = screen.getByRole<HTMLInputElement>('combobox', {
      name: translate('bar.ariaLabel', 'zh-CN'),
    });

    // First Escape clears input, does not hide.
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(useBarStore.getState().query).toBe('');
    expect(onHideBar).not.toHaveBeenCalled();

    // Second Escape on empty input hides bar with reason "esc".
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(onHideBar).toHaveBeenCalledTimes(1);
    expect(onHideBar).toHaveBeenCalledWith('esc');
  });

  it('ignores Escape during IME composition and resumes normal lifecycle after compositionEnd', () => {
    const onHideBar = vi.fn();
    const onQueryChange = vi.fn();
    render(<SearchInput onHideBar={onHideBar} onQueryChange={onQueryChange} />);

    const input = screen.getByRole<HTMLInputElement>('combobox', {
      name: translate('bar.ariaLabel', 'zh-CN'),
    });

    // Simulate Chinese IME composition sequence
    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: 'zhongwen' } });
    expect(onQueryChange).not.toHaveBeenCalled();

    // Pressing Escape mid-composition must neither clear query nor hide bar
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(useBarStore.getState().query).toBe('zhongwen');
    expect(onHideBar).not.toHaveBeenCalled();

    // Commit Chinese text via compositionEnd
    fireEvent.change(input, { target: { value: '中文' } });
    fireEvent.compositionEnd(input);
    expect(onQueryChange).toHaveBeenLastCalledWith('中文');

    // Now Escape clears query, then second Escape hides bar
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(useBarStore.getState().query).toBe('');
    expect(onHideBar).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: 'Escape' });
    expect(onHideBar).toHaveBeenCalledWith('esc');
  });

  it('ignores keyCode 229 and native isComposing events at dispatcher level', () => {
    const onClearQuery = vi.fn();
    const onHideBar = vi.fn();
    const preventDefault = vi.fn();

    const r1 = dispatchBarKeyDown(
      { key: 'Escape', keyCode: 229, preventDefault },
      { query: 'abc', isComposing: false, onClearQuery, onHideBar },
    );
    expect(r1).toEqual({ handled: false, action: 'ime-ignored' });

    const r2 = dispatchBarKeyDown(
      { key: 'Escape', nativeEvent: { isComposing: true }, preventDefault },
      { query: '', isComposing: false, onClearQuery, onHideBar },
    );
    expect(r2).toEqual({ handled: false, action: 'ime-ignored' });
    expect(preventDefault).not.toHaveBeenCalled();
    expect(onClearQuery).not.toHaveBeenCalled();
    expect(onHideBar).not.toHaveBeenCalled();
  });
});
