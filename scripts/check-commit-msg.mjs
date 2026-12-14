import { readFileSync } from 'node:fs';

const msgFile = process.argv[2];
if (!msgFile) {
  console.error('Missing commit message file path.');
  process.exit(1);
}

const firstLine = readFileSync(msgFile, 'utf8').split(/\r?\n/, 1)[0]?.trim() ?? '';
const pattern =
  /^(feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert)(\([a-z0-9._/-]+\))?!?: .+/;

if (!pattern.test(firstLine) && !firstLine.startsWith('Merge ')) {
  console.error(`Invalid commit message: "${firstLine}"`);
  console.error('Expected Conventional Commits format, e.g. "feat(query): add fuzzy ranking".');
  process.exit(1);
}
