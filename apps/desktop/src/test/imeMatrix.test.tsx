import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BarApp } from '../bar/BarApp';
import { SearchInput } from '../bar/SearchInput';
import type { SearchResultItem } from '../ipc/client';
import { useBarStore } from '../state/barStore';

const WECHAT_ITEM: SearchResultItem = {
  id: 'mock:wechat',
  providerId: 'mock',
  title: '微信',
  subtitle: '应用',
  score: 0.96,
  actions: [{ id: 'open', title: '打开', shortcut: 'Enter' }],
};

describe('M03-11 IME safety matrix (Microsoft Pinyin, Sogou IME, WeChat IME)', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    useBarStore.setState({
      query: '',
      seq: 0,
      results: [WECHAT_ITEM],
      selectedId: WECHAT_ITEM.id,
      selectedIndex: 0,
      loading: false,
      hint: null,
      errorMessage: null,
      displayMode: 'inline',
      flyoutOpen: false,
      flyoutActionIndex: 0,
      confirmDangerousKey: null,
      detachedView: null,
      visible: true,
      locale: 'zh-CN',
    });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('Microsoft Pinyin: composition Enter commits text without executing; next Enter executes', () => {
    const onQueryChange = vi.fn();
    const onExecutePrimary = vi.fn();
    const onHideBar = vi.fn();

    render(
      <SearchInput
        onQueryChange={onQueryChange}
        onExecutePrimary={onExecutePrimary}
        onHideBar={onHideBar}
      />,
    );
    const input = screen.getByRole<HTMLInputElement>('combobox');

    // Start typing "weixin" in Microsoft Pinyin
    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: 'weixin' } });
    expect(onQueryChange).not.toHaveBeenCalled();

    // User presses Enter to commit raw English "weixin" while still composing (keyCode 229)
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 229, isComposing: true });
    expect(onExecutePrimary).not.toHaveBeenCalled();

    // IME fires compositionEnd -> exactly ONE search query emitted
    fireEvent.compositionEnd(input, { target: { value: 'weixin' } });
    expect(onQueryChange).toHaveBeenCalledTimes(1);
    expect(onQueryChange).toHaveBeenCalledWith('weixin');

    // Advance past same-tick guard; user intentionally presses Enter -> executes
    vi.runAllTimers();
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onExecutePrimary).toHaveBeenCalledTimes(1);
    expect(onHideBar).not.toHaveBeenCalled();
  });

  it('Sogou IME: suppresses same-tick Enter arriving right after compositionEnd', () => {
    const onQueryChange = vi.fn();
    const onExecutePrimary = vi.fn();

    render(<SearchInput onQueryChange={onQueryChange} onExecutePrimary={onExecutePrimary} />);
    const input = screen.getByRole<HTMLInputElement>('combobox');

    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: 'wei xin' } });
    expect(onQueryChange).not.toHaveBeenCalled();

    // Sogou commits "微信" via compositionEnd AND synchronously dispatches keydown(Enter) in same tick
    fireEvent.change(input, { target: { value: '微信' } });
    fireEvent.compositionEnd(input);
    fireEvent.keyDown(input, { key: 'Enter', isComposing: false });

    expect(onQueryChange).toHaveBeenCalledTimes(1);
    expect(onQueryChange).toHaveBeenCalledWith('微信');
    // Critical: same-tick Enter MUST NOT trigger premature execution
    expect(onExecutePrimary).not.toHaveBeenCalled();

    // Next macrotask: real user Enter DOES execute
    vi.runAllTimers();
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onExecutePrimary).toHaveBeenCalledTimes(1);
  });

  it('WeChat IME: ignores ArrowUp/ArrowDown/Escape during composition so candidate selection & bar stay intact', () => {
    const onQueryChange = vi.fn();
    const onHideBar = vi.fn();
    const onExecutePrimary = vi.fn();
    useBarStore.setState({
      results: [WECHAT_ITEM, { ...WECHAT_ITEM, id: 'mock:vscode', title: 'Visual Studio Code' }],
      selectedId: WECHAT_ITEM.id,
      selectedIndex: 0,
    });

    render(
      <SearchInput
        onQueryChange={onQueryChange}
        onHideBar={onHideBar}
        onExecutePrimary={onExecutePrimary}
      />,
    );
    const input = screen.getByRole<HTMLInputElement>('combobox');

    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: 'wx' } });

    // ArrowDown/ArrowUp/Escape while WeChat IME candidate window is open (keyCode 229 / Process)
    fireEvent.keyDown(input, { key: 'ArrowDown', keyCode: 229 });
    fireEvent.keyDown(input, { key: 'Process', keyCode: 229 });
    fireEvent.keyDown(input, { key: 'Escape', keyCode: 229 });

    expect(useBarStore.getState().selectedIndex).toBe(0);
    expect(onHideBar).not.toHaveBeenCalled();
    expect(onQueryChange).not.toHaveBeenCalled();
    expect(onExecutePrimary).not.toHaveBeenCalled();
  });

  it('recovers composing flag after bar hide/blur without compositionEnd and suppresses false no-results during IME', () => {
    const onQueryChange = vi.fn();
    useBarStore.setState({
      query: '',
      seq: 0,
      lastResultSeq: 0,
      results: [],
      selectedId: null,
      selectedIndex: 0,
      isComposing: false,
      visible: true,
    });

    const { unmount } = render(<SearchInput onQueryChange={onQueryChange} />);
    const input = screen.getByRole<HTMLInputElement>('combobox');

    // Start composing, then hide the bar without WebView2 ever firing compositionEnd.
    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: 'q' } });
    expect(onQueryChange).not.toHaveBeenCalled();
    expect(useBarStore.getState().isComposing).toBe(true);

    act(() => {
      useBarStore.getState().setVisible(false);
    });
    expect(useBarStore.getState().isComposing).toBe(false);

    // Reopen and type "qq" in English mode -> must dispatch immediately instead of staying stuck!
    act(() => {
      useBarStore.getState().setVisible(true);
    });
    fireEvent.change(input, { target: { value: 'qq' } });
    expect(onQueryChange).toHaveBeenCalledWith('qq');
    unmount();

    // Verify BarApp does NOT flash "no results" while IME is composing preedit text.
    useBarStore.setState({
      query: '',
      seq: 0,
      lastResultSeq: 0,
      results: [],
      selectedId: null,
      selectedIndex: 0,
      loading: false,
      isComposing: false,
      visible: true,
    });
    render(<BarApp />);
    const barInput = screen.getByRole<HTMLInputElement>('combobox');
    fireEvent.compositionStart(barInput);
    fireEvent.change(barInput, { target: { value: 'qq' } });
    expect(screen.queryByTestId('gk-inline-no-results')).not.toBeInTheDocument();
  });
});
