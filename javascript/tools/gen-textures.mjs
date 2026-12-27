// Notes where each block's picture sits inside Mojang's own game file, so the website can fetch just that part from Mojang.
// Writes positions only, never any artwork. Usage: node tools/gen-textures.mjs <client.jar> <its URL at Mojang>
import fs from 'node:fs';
import { blocksOf, VERSIONS } from '../src/data.ts';
import { openJar, topTexture } from '../src/jar.ts';

const [file, url] = process.argv.slice(2);
const b = fs.readFileSync(file);
let end = b.length - 22;
while (b.readUInt32LE(end) !== 0x06054b50) end--;
const entries = new Map();
for (let n = b.readUInt16LE(end + 10), at = b.readUInt32LE(end + 16); n > 0; n--) {
  const length = b.readUInt16LE(at + 28), local = b.readUInt32LE(at + 42);
  const start = local + 30 + b.readUInt16LE(local + 26) + b.readUInt16LE(local + 28);
  entries.set(b.toString('utf8', at + 46, at + 46 + length), { method: b.readUInt16LE(at + 10), start, size: b.readUInt32LE(at + 20) });
  at += 46 + length + b.readUInt16LE(at + 30) + b.readUInt16LE(at + 32);
}

const read = await openJar(new Blob([b]));
const all = new Map(VERSIONS.toReversed().flatMap((v) => blocksOf(v).map((block) => [block.id, block])));
const found = [];
for (const block of all.values()) {
  const path = await topTexture(read, block);
  // One block (the candle) uses an item picture stored far away from the rest; it keeps its drawing.
  if (!path?.startsWith('assets/minecraft/textures/block/')) { console.log('left out:', block.id); continue; }
  const e = entries.get(path);
  if (e.method !== 8) throw new Error(`${path} is not compressed the usual way`);
  found.push([block.id, e.start, e.size]);
}
const start = Math.min(...found.map((f) => f[1])), stop = Math.max(...found.map((f) => f[1] + f[2]));
const blocks = found.map(([id, at, size]) => `${JSON.stringify(id)}:[${at - start},${size}]`).join(',\n');
fs.writeFileSync('src/mojang-textures.json', `{"url":${JSON.stringify(url)},"start":${start},"length":${stop - start},"fileSize":${b.length},"blocks":{\n${blocks}\n}}\n`);
console.log(found.length, 'blocks,', stop - start, 'bytes to fetch');
