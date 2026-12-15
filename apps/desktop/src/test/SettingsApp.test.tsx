import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { SettingsApp } from '../settings/SettingsApp';
import { useBarStore } from '../state/barStore';

describe('SettingsApp native preferences shell', () => {
  beforeEach(() => {
    useBarStore.setState({ locale: 'zh-CN' });
    document.documentElement.dataset['theme'] = 'dark';
  });

  it('switches navigation sections cleanly and renders appearance, search, and about tabs', () => {
    render(<SettingsApp />);
    expect(screen.getByTestId('gk-settings-section-general')).toBeTruthy();

    fireEvent.click(screen.getByTestId('gk-settings-nav-appearance'));
    expect(screen.getByTestId('gk-settings-section-appearance')).toBeTruthy();
    expect(screen.getByTestId('gk-settings-preview')).toBeTruthy();

    fireEvent.click(screen.getByTestId('gk-settings-theme-light'));
    expect(document.documentElement.dataset['theme']).toBe('light');
    expect(screen.getByTestId('gk-settings-status')).toBeTruthy();

    fireEvent.click(screen.getByTestId('gk-settings-nav-search'));
    expect(screen.getByTestId('gk-settings-section-search')).toBeTruthy();
    expect(screen.getByTestId('gk-settings-refresh-index')).toBeTruthy();

    fireEvent.click(screen.getByTestId('gk-settings-nav-about'));
    expect(screen.getByTestId('gk-settings-section-about')).toBeTruthy();
  });

  it('updates autostart toggle and display mode radio options with immediate feedback', () => {
    render(<SettingsApp />);
    const autostartBtn = screen.getByTestId('gk-settings-autostart-toggle');
    expect(autostartBtn.getAttribute('aria-checked')).toBe('true');

    fireEvent.click(autostartBtn);
    expect(autostartBtn.getAttribute('aria-checked')).toBe('false');

    fireEvent.click(screen.getByTestId('gk-settings-nav-appearance'));
    const panelRadio = screen.getByTestId('gk-settings-mode-panel');
    fireEvent.click(panelRadio);
    expect(panelRadio.getAttribute('aria-checked')).toBe('true');
  });

  it('captures key combinations via the interactive hotkey recorder and supports Escape cancel', () => {
    render(<SettingsApp />);
    const recordBtn = screen.getByTestId('gk-settings-hotkey-record');
    fireEvent.click(recordBtn);
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true, shiftKey: true });

    const hotkeyInput = screen.getByTestId<HTMLInputElement>('gk-settings-hotkey-input');
    expect(hotkeyInput.value).toBe('Ctrl+Shift+K');
    expect(screen.getByTestId('gk-settings-status')).toBeTruthy();

    fireEvent.click(recordBtn);
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(hotkeyInput.value).toBe('Ctrl+Shift+K');
  });
});
