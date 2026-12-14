import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

const rootDir = join(process.cwd(), 'apps', 'desktop', 'src');
const allowPixelValues = new Set(['0px', '1px']);
const hexColorPattern = /#[0-9a-fA-F]{3,8}\b/g;
const rgbColorPattern = /\brgba?\s*\(/g;
const pixelPattern = /\b\d+(?:\.\d+)?px\b/g;

function walkCssFiles(dir) {
  const results = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...walkCssFiles(full));
    } else if (entry.name.endsWith('.css')) {
      results.push(full);
    }
  }
  return results;
}

const violations = [];
for (const file of walkCssFiles(rootDir)) {
  const rel = relative(process.cwd(), file).replaceAll('\\', '/');
  if (rel.endsWith('/design/tokens.css')) {
    continue;
  }
  const lines = readFileSync(file, 'utf8').split(/\r?\n/);
  lines.forEach((rawLine, index) => {
    const line = rawLine.replace(/\/\*.*?\*\//g, '').trim();
    if (!line || line.startsWith('*') || line.startsWith('//') || line.startsWith('@import')) {
      return;
    }
    // Mask composite helper uses opaque #fff as a geometry mask, not a visual color.
    const isMaskHelper = line.includes('linear-gradient(#fff 0 0)');
    if (!isMaskHelper) {
      for (const m of line.matchAll(hexColorPattern)) {
        violations.push(`${rel}:${index + 1}: hardcoded hex color "${m[0]}" (use tokens.css)`);
      }
      for (const m of line.matchAll(rgbColorPattern)) {
        violations.push(`${rel}:${index + 1}: hardcoded rgb/rgba color "${m[0]}" (use tokens.css)`);
      }
    }
    for (const m of line.matchAll(pixelPattern)) {
      if (!allowPixelValues.has(m[0])) {
        violations.push(`${rel}:${index + 1}: hardcoded pixel value "${m[0]}" (use tokens.css)`);
      }
    }
  });
}

if (violations.length > 0) {
  console.error('CSS token discipline violations found:');
  for (const v of violations) {
    console.error(`  - ${v}`);
  }
  process.exit(1);
}
console.log('CSS token discipline check passed (0 hardcoded colors/dimensions).');
