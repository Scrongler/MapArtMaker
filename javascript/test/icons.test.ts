import assert from 'node:assert/strict';
import { test } from 'node:test';
import { blocksOf } from '../src/data.ts';
import mojang from '../src/mojang-textures.json' with { type: 'json' };

test('a slow texture download never replaces what the user chose meanwhile', async () => {
  // Just enough of a browser. One stored, empty deflate block is a valid "picture" for every texture.
  const canvas = { getContext: () => ({ drawImage() {}, fillRect() {}, clearRect() {}, putImageData() {}, createImageData: () => ({ data: new Uint8ClampedArray(1024) }) }), toDataURL: () => 'data:image/png;base64,' };
  let arrive = (_: Response) => {};
  const store = new Map<string, string>();
  Object.assign(globalThis, {
    document: { createElement: () => canvas },
    createImageBitmap: async () => ({ width: 16, close() {} }),
    fetch: () => new Promise<Response>((r) => (arrive = r)),
  });
  Object.defineProperty(globalThis, 'localStorage', { value: { getItem: () => null, setItem: (k: string, v: string) => store.set(k, v), removeItem: (k: string) => store.delete(k) } });
  const { downloadTextures, useDrawings } = await import('../src/icons.ts');
  const blocks = blocksOf('26.4.1').filter((b) => b.id === 'stone');
  const [at, size] = (mojang.blocks as Record<string, number[]>).stone;
  const bytes = new Uint8Array(mojang.length);
  bytes.set([1, size - 5, (size - 5) >> 8, ~(size - 5), ~((size - 5) >> 8)], at);
  const answer = () => new Response(bytes, { status: 206 });

  const first = downloadTextures(blocks);
  arrive(answer());
  assert.equal(await first, 1);
  assert.equal(store.size, 1);

  const slow = downloadTextures(blocks);
  useDrawings();
  arrive(answer());
  assert.equal(await slow, 0);
  assert.equal(store.size, 0);
});
