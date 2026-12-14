import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BarApp } from '../bar/BarApp';
import { computeGhostSuffix } from '../bar/GhostCompletion';
import { formatLiveAnnouncement } from '../bar/InlineChip';
import type { SearchResultItem } from '../ipc/client';
import { useBarStore } from '../state/barStore';

const SAMPLE_ITEMS: SearchResultItem[] = [
  {
    id: 'mock:vscode',
    providerId: 'mock',
    title: 'Visual Studio Code',
    subtitle: '应用 · 代码编辑器',
    icon: { kind: 'builtin', name: 'code' },
    score: 0.96,
    completion: 'Visual Studio Code',
    actions: [
      { id: 'open', title: '打开', shortcut: 'Enter' },
      { id: 'reveal', title: '打开所在位置', shortcut: 'Ctrl+Enter' },
      { id: 'uninstall', title: '卸载应用', dangerous: true },
    ],
  },
  {
    id: 'mock:wechat',
    providerId: 'mock',
    title: '微信',
    subtitle: '应用 · 即时通讯',
    icon: { kind: 'builtin', name: 'message' },
    score: 0.91,
    actions: [{ id: 'open', title: '打开', shortcut: 'Enter' }],
  },
  {
    id: 'mock:clipboard',
    providerId: 'mock',
    title: '剪贴板历史',
    subtitle: '内置视图',
    icon: { kind: 'builtin', name: 'clipboard' },
    score: 0.87,
    view: 'detached',
    actions: [{ id: 'open', title: '打开', shortcut: 'Enter' }],
  },
];

describe('M03-12..17 & M03-21 InlineChip, GhostCompletion, ActionFlyout, PanelMode, DetachedView & A11y', () => {
  beforeEach(() => {
    useBarStore.setState({
      query: '',
      seq: 0,
      results: [],
      selectedId: null,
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

  it('defaults to inline mode (ADR-0003) and computes ghost completion only on matching prefix', () => {
    expect(useBarStore.getState().displayMode).toBe('inline');
    expect(computeGhostSuffix('vis', SAMPLE_ITEMS[0])).toBe('ual Studio Code');
    expect(computeGhostSuffix('Visual Studio Code', SAMPLE_ITEMS[0])).toBeNull();
    expect(computeGhostSuffix('vsc', SAMPLE_ITEMS[0])).toBeNull();
    expect(computeGhostSuffix('', SAMPLE_ITEMS[0])).toBeNull();
  });

  it('renders InlineChip, ghost completion, live announcements, cycles with ArrowDown/Tab, and shows no-results hint', () => {
    useBarStore.setState({
      query: 'vis',
      results: SAMPLE_ITEMS,
      selectedId: SAMPLE_ITEMS[0]?.id ?? null,
      selectedIndex: 0,
    });

    render(<BarApp />);
    const input = screen.getByRole<HTMLInputElement>('combobox');

    const firstItem = SAMPLE_ITEMS[0];
    expect(firstItem).toBeDefined();
    expect(screen.getByTestId('gk-ghost-completion')).toHaveTextContent('visual Studio Code');
    expect(screen.getByTestId('gk-inline-chip-title')).toHaveTextContent('Visual Studio Code');
    expect(screen.getByTestId('gk-inline-chip-counter')).toHaveTextContent('1/3');
    if (firstItem) {
      expect(screen.getByTestId('gk-inline-live')).toHaveTextContent(
        formatLiveAnnouncement(firstItem, 0, 3, 'zh-CN'),
      );
    }

    // ArrowDown cycles to item 2/3
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(screen.getByTestId('gk-inline-chip-title')).toHaveTextContent('微信');
    expect(screen.getByTestId('gk-inline-chip-counter')).toHaveTextContent('2/3');

    // Shift+Tab cycles back to item 1/3
    fireEvent.keyDown(input, { key: 'Tab', shiftKey: true });
    expect(screen.getByTestId('gk-inline-chip-title')).toHaveTextContent('Visual Studio Code');

    // Empty results show default search fallback hint
    act(() => {
      useBarStore.setState({
        query: 'zzzznotfound',
        results: [],
        selectedId: null,
        loading: false,
      });
    });
    expect(screen.getByTestId('gk-inline-no-results')).toHaveTextContent(
      '未找到应用 · 输入 ? 开头进行网页搜索',
    );

    // Loading state swaps search icon to spinner
    act(() => {
      useBarStore.setState({ loading: true });
    });
    expect(screen.getByTestId('gk-search-loading')).toBeInTheDocument();
  });

  it('opens ActionFlyout via Ctrl+K, navigates actions, enforces two-step dangerous confirmation, and closes on Esc', async () => {
    const invokeSpy = vi.fn().mockResolvedValue({ hide: true, restoreFocus: false });
    const win = window as unknown as Record<string, unknown>;
    win['__TAURI_INTERNALS__'] = {
      invoke: invokeSpy,
      transformCallback: () => 1,
      unregisterCallback: () => undefined,
    };
    win['__TAURI_EVENT_PLUGIN_INTERNALS__'] = {
      unregisterListener: () => undefined,
    };

    useBarStore.setState({
      query: 'vscode',
      results: SAMPLE_ITEMS,
      selectedId: SAMPLE_ITEMS[0]?.id ?? null,
      selectedIndex: 0,
    });

    const { unmount } = render(<BarApp />);
    const input = screen.getByRole<HTMLInputElement>('combobox');
    expect(input).toHaveAttribute('aria-expanded', 'false');

    // Ctrl+K opens ActionFlyout
    fireEvent.keyDown(input, { key: 'k', ctrlKey: true });
    expect(screen.getByTestId('gk-action-flyout')).toBeInTheDocument();
    expect(input).toHaveAttribute('aria-expanded', 'true');

    // Move down twice to dangerous 'uninstall' action and press Enter -> asks for confirmation!
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    fireEvent.keyDown(input, { key: 'Enter' });

    expect(screen.getByTestId('gk-inline-confirm-danger')).toHaveTextContent(
      '再按一次 Enter 确认执行',
    );
    expect(invokeSpy).not.toHaveBeenCalledWith('execute', expect.anything());

    // Pressing Enter a second time executes the confirmed dangerous action
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(useBarStore.getState().confirmDangerousKey).toBeNull();

    // Open flyout again and Escape closes only the flyout (keeps query intact)
    fireEvent.keyDown(input, { key: 'k', ctrlKey: true });
    expect(screen.getByTestId('gk-action-flyout')).toBeInTheDocument();
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByTestId('gk-action-flyout')).not.toBeInTheDocument();
    expect(useBarStore.getState().query).toBe('vscode');

    unmount();
    await new Promise((resolve) => setTimeout(resolve, 0));
    delete win['__TAURI_INTERNALS__'];
    delete win['__TAURI_EVENT_PLUGIN_INTERNALS__'];
  });

  it('supports optional Panel Mode (<= 8 rows, combobox aria-activedescendant) and DetachedView expand/collapse', () => {
    const tenItems: SearchResultItem[] = Array.from({ length: 10 }, (_, idx) => ({
      id: `mock:item-${String(idx)}`,
      providerId: 'mock',
      title: `Result ${String(idx)}`,
      subtitle: '应用',
      score: 0.9 - idx * 0.05,
      actions: [{ id: 'open', title: '打开' }],
    }));

    useBarStore.setState({
      query: 'res',
      results: tenItems,
      selectedId: tenItems[0]?.id ?? null,
      selectedIndex: 0,
      displayMode: 'panel',
    });

    render(<BarApp />);
    const input = screen.getByRole<HTMLInputElement>('combobox');

    // Panel mode caps visible rows strictly at 8 and sets aria-expanded / aria-activedescendant
    expect(screen.getByTestId('gk-result-panel')).toBeInTheDocument();
    expect(screen.getAllByRole('option')).toHaveLength(8);
    expect(input).toHaveAttribute('aria-expanded', 'true');
    expect(input).toHaveAttribute('aria-activedescendant', 'gk-panel-option-0');

    // DetachedView opens for detached item and collapses on Escape
    act(() => {
      useBarStore.setState({
        detachedView: {
          providerId: 'clipboard',
          itemId: 'clipboard:root',
          title: '剪贴板历史',
          payload: 'demo',
        },
      });
    });
    expect(screen.getByTestId('gk-detached-view')).toBeInTheDocument();
    expect(screen.getByTestId('gk-detached-content')).toHaveAttribute('tabindex', '0');

    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByTestId('gk-detached-view')).not.toBeInTheDocument();

    // Clicking the borderless avatar opens AvatarMenu, toggles mode, and Esc closes cleanly
    fireEvent.click(screen.getByTestId('gk-avatar'));
    expect(screen.getByTestId('gk-avatar-menu')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('gk-avatar-menu-mode'));
    expect(useBarStore.getState().displayMode).toBe('inline');
    expect(screen.queryByTestId('gk-avatar-menu')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('gk-avatar'));
    expect(screen.getByTestId('gk-avatar-menu')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('gk-avatar-menu')).not.toBeInTheDocument();
  });
});
