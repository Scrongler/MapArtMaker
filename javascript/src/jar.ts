import type { Block } from './data.ts';

/** Returns a file from the archive, or undefined when it is not there. */
export type Read = (path: string) => Promise<Uint8Array<ArrayBuffer> | undefined>;

/** Opens a Minecraft game file (.jar, which is a ZIP). Throws when it is something else. */
export async function openJar(file: Blob): Promise<Read> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const view = new DataView(bytes.buffer);
  let end = bytes.length - 22;
  while (end >= 0 && view.getUint32(end, true) !== 0x06054b50) end--;
  if (end < 0) throw new Error('Not a ZIP file');
  const entries = new Map<string, { method: number; size: number; at: number }>();
  for (let n = view.getUint16(end + 10, true), at = view.getUint32(end + 16, true); n > 0; n--) {
    if (view.getUint32(at, true) !== 0x02014b50) throw new Error('Damaged ZIP file');
    const length = view.getUint16(at + 28, true);
    const name = new TextDecoder().decode(bytes.subarray(at + 46, at + 46 + length));
    entries.set(name, { method: view.getUint16(at + 10, true), size: view.getUint32(at + 20, true), at: view.getUint32(at + 42, true) });
    at += 46 + length + view.getUint16(at + 30, true) + view.getUint16(at + 32, true);
  }
  return async (path) => {
    const entry = entries.get(path);
    if (!entry) return;
    const start = entry.at + 30 + view.getUint16(entry.at + 26, true) + view.getUint16(entry.at + 28, true);
    const data = bytes.slice(start, start + entry.size);
    if (entry.method === 0) return data;
    return inflate(data);
  };
}

export async function inflate(data: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
  return new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).arrayBuffer());
}

type Sprite = string | { sprite: string }; // 26.1 and newer may wrap the name in an object
interface Model { parent?: string; textures?: Record<string, Sprite>; elements?: { to: number[]; faces: Record<string, { texture: string }> }[] }

const pathOf = (id: string, folder: string, type: string) => `assets/minecraft/${folder}/${id.replace('minecraft:', '')}.${type}`;

/** Finds the picture on top of a block, the side a map shows, by following the game's own block models. */
export async function topTexture(read: Read, { id, props }: Pick<Block, 'id' | 'props'>): Promise<string | undefined> {
  if (id === 'white_candle') return pathOf('item/white_candle', 'textures', 'png'); // its block picture is a cut-out sheet
  const json = async (path: string) => {
    const bytes = await read(path);
    return bytes && JSON.parse(new TextDecoder().decode(bytes));
  };
  const state = await json(pathOf(id, 'blockstates', 'json'));
  if (!state) return;
  const fits = (key: string) => !key || key.split(',').every((pair) => { const [k, v] = pair.split('='); return props[k] === v; });
  const pick = state.variants ? state.variants[Object.keys(state.variants).find(fits) ?? ''] : state.multipart?.[0].apply;

  let next: string | undefined = (Array.isArray(pick) ? pick[0] : pick)?.model;
  const textures: Record<string, Sprite> = {};
  let elements: Model['elements'];
  for (let depth = 0; next && depth < 20; depth++) {
    const model: Model | undefined = await json(pathOf(next, 'models', 'json'));
    for (const [k, v] of Object.entries(model?.textures ?? {})) textures[k] ??= v; // the child wins over its parent
    elements ??= model?.elements;
    next = model?.parent;
  }
  const top = elements?.filter((e) => e.faces.up).sort((a, b) => b.to[1] - a.to[1])[0];
  const face = top?.faces.up ?? Object.values(elements?.[0]?.faces ?? {})[0];
  let name: Sprite | undefined = face?.texture;
  for (let depth = 0; typeof name === 'string' && name.startsWith('#') && depth < 20; depth++) name = textures[name.slice(1)];
  if (typeof name === 'object') name = name.sprite;
  return name && !name.startsWith('#') ? pathOf(name, 'textures', 'png') : undefined;
}
