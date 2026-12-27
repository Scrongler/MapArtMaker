import assert from 'node:assert/strict';
import { test } from 'node:test';
import { deflateRawSync } from 'node:zlib';
import { blocksOf, VERSIONS } from '../src/data.ts';
import { openJar, topTexture } from '../src/jar.ts';
import mojang from '../src/mojang-textures.json' with { type: 'json' };
import { zip } from '../src/zip.ts';

/** A tiny pretend game file. Every entry is compressed, like in the real one. */
async function gameFile(files: Record<string, unknown>) {
  const bytes = await zip(Object.entries(files).map(([name, data]) => ({ name: `assets/minecraft/${name}`, bytes: new Uint8Array(deflateRawSync(JSON.stringify(data))) })));
  const view = new DataView(bytes.buffer);
  for (let i = 0; i < bytes.length - 4; i++) { // mark the entries as compressed
    if (view.getUint32(i, true) === 0x04034b50) view.setUint16(i + 8, 8, true);
    if (view.getUint32(i, true) === 0x02014b50) view.setUint16(i + 10, 8, true);
  }
  return openJar(new Blob([bytes]));
}

test('finds the top texture through parents, states and wrapped names', async () => {
  const up = (texture: string, height: number) => ({ to: [16, height, 16], faces: { up: { texture }, north: { texture: '#side' } } });
  const read = await gameFile({
    'blockstates/log.json': { variants: { 'axis=x': { model: 'minecraft:block/wrong' }, 'axis=y': [{ model: 'minecraft:block/log' }, { model: 'minecraft:block/wrong' }] } },
    'models/block/log.json': { parent: 'block/column', textures: { end: 'minecraft:block/log_top', side: 'block/log' } },
    'models/block/column.json': { textures: { end: 'block/not_this' }, elements: [up('#side', 4), up('#up', 16)] },
    'blockstates/glass.json': { variants: { '': { model: 'block/glass' } } },
    'models/block/glass.json': { parent: 'block/column', textures: { up: { sprite: 'minecraft:block/glass', force_translucent: true } } },
    'blockstates/stem.json': { multipart: [{ when: { north: 'true' }, apply: { model: 'block/face' } }] },
    'models/block/face.json': { textures: { t: 'block/stem' }, elements: [{ to: [16, 16, 0], faces: { north: { texture: '#t' } } }] },
  });
  // '#up' in the log leads nowhere until the model names it, so the glass proves the lookup and the log proves the element order.
  assert.equal(await topTexture(read, { id: 'glass', props: {} }), 'assets/minecraft/textures/block/glass.png');
  assert.equal(await topTexture(read, { id: 'stem', props: {} }), 'assets/minecraft/textures/block/stem.png');
  assert.equal(await topTexture(read, { id: 'log', props: { axis: 'y' } }), undefined);
  assert.equal(await topTexture(read, { id: 'missing', props: {} }), undefined);
});

test('refuses files that are not a game file', async () => {
  await assert.rejects(openJar(new Blob(['just some text, long enough to look inside'])));
  await assert.rejects(openJar(new Blob([])));
});

test('the list of places in Mojang\'s file covers every block except the candle', () => {
  const places: Record<string, number[]> = mojang.blocks;
  const missing = new Set(VERSIONS.flatMap((v) => blocksOf(v).map((b) => b.id)).filter((id) => !places[id]));
  assert.deepEqual([...missing], ['white_candle']);
  for (const [at, size] of Object.values(places)) assert.ok(at >= 0 && size > 0 && at + size <= mojang.length);
  assert.ok(mojang.url.startsWith('https://piston-data.mojang.com/') && mojang.length < 1e6);
});
