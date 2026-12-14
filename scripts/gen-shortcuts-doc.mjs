import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

// Keep docs/shortcuts.md strictly generated from apps/desktop/src/bar/shortcuts.ts.
const shortcutsSource = await import('../apps/desktop/src/bar/shortcuts.ts').catch(() => null);
if (!shortcutsSource) {
  console.error('Run with Node >=22.6 TypeScript stripping or tsx.');
  process.exit(1);
}
const md = shortcutsSource.renderShortcutsMarkdown(shortcutsSource.BAR_SHORTCUTS);
const outPath = resolve(process.cwd(), 'docs/shortcuts.md');
writeFileSync(outPath, md, 'utf8');
console.log(`Generated ${outPath} (${shortcutsSource.BAR_SHORTCUTS.length} shortcuts)`);
