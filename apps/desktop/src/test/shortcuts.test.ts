import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { BAR_SHORTCUTS, detectShortcutConflicts, renderShortcutsMarkdown } from '../bar/shortcuts';

describe('M03-18 centralized keyboard shortcut registry', () => {
  it('has zero conflicting bindings within any scope and never binds Ctrl+Space', () => {
    expect(detectShortcutConflicts(BAR_SHORTCUTS)).toEqual([]);
    expect(BAR_SHORTCUTS.some((s) => s.keys.toLowerCase() === 'ctrl+space')).toBe(false);
  });

  it('detects synthetic duplicate bindings inside the same scope', () => {
    const conflicts = detectShortcutConflicts([
      ...BAR_SHORTCUTS,
      { id: 'dup.test', keys: 'ctrl+k', scope: 'bar', description: 'Duplicate' },
    ]);
    expect(conflicts).toHaveLength(1);
    expect(conflicts[0]?.firstId).toBe('bar.openFlyout');
    expect(conflicts[0]?.secondId).toBe('dup.test');
  });

  it('keeps docs/shortcuts.md generated in exact sync with BAR_SHORTCUTS', () => {
    const docPath = resolve(process.cwd(), '..', '..', 'docs', 'shortcuts.md');
    const actual = readFileSync(docPath, 'utf8').replace(/\r\n/g, '\n');
    expect(actual).toBe(renderShortcutsMarkdown(BAR_SHORTCUTS));
  });
});
