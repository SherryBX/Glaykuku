/**
 * Single source of truth for all Glaykuku command bar keyboard shortcuts (M03-18).
 *
 * Used by:
 * - Runtime keyboard dispatch (`keyboard.ts`)
 * - Automated conflict-detection unit tests (`shortcuts.test.ts`)
 * - Generated reference documentation (`docs/shortcuts.md` via `scripts/gen-shortcuts-doc.mjs`)
 */

export type ShortcutScope = 'bar' | 'flyout' | 'detached' | 'global';

export interface ShortcutDefinition {
  id: string;
  keys: string;
  scope: ShortcutScope;
  description: string;
  notes?: string;
}

export const BAR_SHORTCUTS: readonly ShortcutDefinition[] = [
  {
    id: 'global.toggle',
    keys: 'Alt+Space',
    scope: 'global',
    description: 'Show or hide the Glaykuku command bar (fallback: Alt+Q; never Ctrl+Space)',
  },
  {
    id: 'bar.executePrimary',
    keys: 'Enter',
    scope: 'bar',
    description: 'Execute primary action (actions[0]) or confirm dangerous action',
  },
  {
    id: 'bar.executeSecondary',
    keys: 'Ctrl+Enter',
    scope: 'bar',
    description: 'Execute secondary action (actions[1])',
  },
  {
    id: 'bar.executeAlternate',
    keys: 'Alt+Enter',
    scope: 'bar',
    description: 'Open file location / item properties action',
  },
  {
    id: 'bar.openFlyout',
    keys: 'Ctrl+K',
    scope: 'bar',
    description: 'Toggle the on-demand ActionFlyout menu for the active candidate',
  },
  {
    id: 'bar.nextResult',
    keys: 'ArrowDown',
    scope: 'bar',
    description: 'Select the next candidate result',
  },
  {
    id: 'bar.prevResult',
    keys: 'ArrowUp',
    scope: 'bar',
    description: 'Select the previous candidate result',
  },
  {
    id: 'bar.tabCycleOrComplete',
    keys: 'Tab',
    scope: 'bar',
    description: 'Accept ghost completion (single result) or select next candidate',
  },
  {
    id: 'bar.shiftTabPrev',
    keys: 'Shift+Tab',
    scope: 'bar',
    description: 'Select the previous candidate result',
  },
  {
    id: 'bar.rightCompleteOrFlyout',
    keys: 'ArrowRight',
    scope: 'bar',
    description: 'At caret end: accept ghost completion if present, otherwise open ActionFlyout',
  },
  {
    id: 'bar.quickSelect',
    keys: 'Ctrl+1..9',
    scope: 'bar',
    description: 'Execute the Nth candidate primary action directly in inline mode',
  },
  {
    id: 'bar.copyCandidate',
    keys: 'Ctrl+C',
    scope: 'bar',
    description: 'When no input text is selected, copy the active candidate title/path',
  },
  {
    id: 'bar.escape',
    keys: 'Escape',
    scope: 'bar',
    description: 'Clear query if non-empty, otherwise hide the bar (never intercepted during IME)',
  },
  {
    id: 'flyout.next',
    keys: 'ArrowDown',
    scope: 'flyout',
    description: 'Move highlight to the next action in ActionFlyout',
  },
  {
    id: 'flyout.prev',
    keys: 'ArrowUp',
    scope: 'flyout',
    description: 'Move highlight to the previous action in ActionFlyout',
  },
  {
    id: 'flyout.execute',
    keys: 'Enter',
    scope: 'flyout',
    description: 'Execute the highlighted action in ActionFlyout',
  },
  {
    id: 'flyout.close',
    keys: 'Escape',
    scope: 'flyout',
    description: 'Close ActionFlyout and return focus to the command bar',
  },
  {
    id: 'detached.close',
    keys: 'Escape',
    scope: 'detached',
    description: 'Collapse DetachedView back to the single-row command bar',
  },
] as const;

export interface ShortcutConflict {
  scope: ShortcutScope;
  keys: string;
  firstId: string;
  secondId: string;
}

/**
 * Detects duplicate key bindings within the same scope (case-insensitive).
 */
export function detectShortcutConflicts(
  shortcuts: readonly ShortcutDefinition[] = BAR_SHORTCUTS,
): ShortcutConflict[] {
  const seen = new Map<string, ShortcutDefinition>();
  const conflicts: ShortcutConflict[] = [];

  for (const def of shortcuts) {
    const key = `${def.scope}:${def.keys.toLowerCase()}`;
    const existing = seen.get(key);
    if (existing) {
      conflicts.push({
        scope: def.scope,
        keys: def.keys,
        firstId: existing.id,
        secondId: def.id,
      });
    } else {
      seen.set(key, def);
    }
  }
  return conflicts;
}

/**
 * Renders the canonical Markdown table for `docs/shortcuts.md`.
 */
export function renderShortcutsMarkdown(
  shortcuts: readonly ShortcutDefinition[] = BAR_SHORTCUTS,
): string {
  const lines = [
    '# Glaykuku Keyboard Shortcuts',
    '',
    '> Auto-generated from `apps/desktop/src/bar/shortcuts.ts`. Do not edit manually; run `node scripts/gen-shortcuts-doc.mjs`.',
    '',
    '| Scope | Shortcut | Command ID | Description |',
    '| :--- | :--- | :--- | :--- |',
    ...shortcuts.map((s) => `| \`${s.scope}\` | \`${s.keys}\` | \`${s.id}\` | ${s.description} |`),
    '',
  ];
  return lines.join('\n');
}
