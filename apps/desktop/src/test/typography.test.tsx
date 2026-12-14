import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { SearchInput } from '../bar/SearchInput';
import { useBarStore } from '../state/barStore';

const tokensCss = readFileSync(resolve(process.cwd(), 'src/design/tokens.css'), 'utf8');
const stylesCss = readFileSync(resolve(process.cwd(), 'src/styles.css'), 'utf8');

function extractToken(css: string, name: string): string {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = new RegExp(`${escaped}\\s*:\\s*([^;]+);`).exec(css);
  return match?.[1]?.replace(/\s+/g, ' ').trim() ?? '';
}

describe('Windows 11 / Windows 10 CJK + Latin typography', () => {
  beforeEach(() => {
    useBarStore.setState({
      query: '打开 Visual Studio Code',
      results: [],
      selectedIndex: 0,
      visible: true,
      locale: 'zh-CN',
    });
  });

  it('orders Segoe UI Variable before Win10 Segoe UI and Microsoft YaHei UI CJK fallback', () => {
    for (const token of ['--gk-font-display', '--gk-font-text', '--gk-font-small']) {
      const stack = extractToken(tokensCss, token);
      const varIdx = stack.indexOf('Segoe UI Variable');
      const win10Idx = stack.indexOf("'Segoe UI'");
      const cjkIdx = stack.indexOf('Microsoft YaHei UI');
      const genericIdx = stack.indexOf('sans-serif');

      expect(varIdx).toBeGreaterThanOrEqual(0);
      expect(win10Idx).toBeGreaterThan(varIdx);
      expect(cjkIdx).toBeGreaterThan(win10Idx);
      expect(genericIdx).toBeGreaterThan(cjkIdx);
    }
  });

  it('configures optical sizing, kerning/ligatures, and tabular numeric counters', () => {
    expect(extractToken(tokensCss, '--gk-font-feature-input')).toContain("'kern' 1");
    expect(extractToken(tokensCss, '--gk-font-feature-numeric')).toContain("'tnum' 1");
    expect(stylesCss).toContain('font-optical-sizing: auto');
    expect(stylesCss).toContain('font-feature-settings: var(--gk-font-feature-input)');
    expect(stylesCss).toContain('text-rendering: optimizeLegibility');
  });

  it('renders mixed CJK and Latin query text in SearchInput without truncation loss', () => {
    render(<SearchInput />);
    const input = screen.getByRole<HTMLInputElement>('combobox');
    expect(input.value).toBe('打开 Visual Studio Code');
    expect(input.className).toContain('gk-search-input');
  });
});
