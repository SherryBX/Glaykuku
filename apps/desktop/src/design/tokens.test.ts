import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const currentDir = dirname(fileURLToPath(import.meta.url));
const tokensCss = readFileSync(resolve(currentDir, './tokens.css'), 'utf8');

function extractToken(css: string, tokenName: string): string | null {
  const escaped = tokenName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = new RegExp(`${escaped}\\s*:\\s*([^;]+);`).exec(css);
  return match?.[1]?.trim() ?? null;
}

describe('design/tokens.css specification invariants', () => {
  it('locks critical geometry tokens per docs/01-design-spec.md §1', () => {
    expect(extractToken(tokensCss, '--gk-bar-width')).toBe('680px');
    expect(extractToken(tokensCss, '--gk-bar-height')).toBe('56px');
    expect(extractToken(tokensCss, '--gk-bar-radius')).toBe('20px');
    expect(extractToken(tokensCss, '--gk-bar-pad-left')).toBe('19px');
    expect(extractToken(tokensCss, '--gk-bar-pad-right')).toBe('11px');
    expect(extractToken(tokensCss, '--gk-bar-gap')).toBe('14px');
    expect(extractToken(tokensCss, '--gk-icon-search')).toBe('18px');
    expect(extractToken(tokensCss, '--gk-avatar-size')).toBe('34px');
    expect(extractToken(tokensCss, '--gk-control-radius')).toBe('6px');
    expect(extractToken(tokensCss, '--gk-chip-radius')).toBe('999px');
    expect(extractToken(tokensCss, '--gk-flyout-radius')).toBe('18px');
    expect(extractToken(tokensCss, '--gk-margin-x')).toBe('40px');
    expect(extractToken(tokensCss, '--gk-margin-top')).toBe('24px');
    expect(extractToken(tokensCss, '--gk-margin-bottom')).toBe('56px');
  });

  it('locks typography, motion, theme, solid fallback, and high-contrast blocks', () => {
    expect(extractToken(tokensCss, '--gk-font-size-input')).toBe('16.5px');
    expect(extractToken(tokensCss, '--gk-duration-show')).toBe('170ms');
    expect(extractToken(tokensCss, '--gk-duration-hide')).toBe('95ms');
    expect(extractToken(tokensCss, '--gk-duration-chip')).toBe('150ms');
    expect(extractToken(tokensCss, '--gk-duration-flyout')).toBe('180ms');
    expect(tokensCss).toContain("[data-theme='light']");
    expect(tokensCss).toContain("[data-backdrop='solid']");
    expect(tokensCss).toContain('@media (forced-colors: active)');
    expect(tokensCss).toContain('@media (prefers-reduced-motion: reduce)');
  });
});
