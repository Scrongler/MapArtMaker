import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';

const at = (file: string) => new URL('../../rust/tests/' + file, import.meta.url);

/** The Rust app is held to the same file, so this also keeps the two apps the same. After a change on purpose, renew it with make-golden.mjs. */
test('colors, blocks and files are the stored ones', async () => {
  const { golden } = await import(at('make-golden.mjs').href);
  const now = JSON.parse(JSON.stringify(await golden())), stored = JSON.parse(fs.readFileSync(at('golden.json'), 'utf8'));
  stored.cases.forEach((c: unknown, i: number) => assert.deepEqual(now.cases[i], c));
  assert.deepEqual(now, stored);
});
