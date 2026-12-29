import raw from './blocks.json' with { type: 'json' };

export interface Block {
  id: string;
  /** Block state properties, e.g. { axis: 'y' }. */
  props: Record<string, string>;
  /** Base map color, 1-61. */
  color: number;
  stack: number;
  /** 0: can hold other blocks up. 1: stays by itself. 2: falls or pops off without a block below. */
  kind: number;
}

export type Version = keyof typeof raw.versions;
export const VERSIONS = Object.keys(raw.versions) as Version[];
export const dataVersion = (v: Version) => raw.versions[v].dataVersion;
export const COLORS = raw.colors.length;
export const WATER = 12;
/** Which game versions each entry covers, where it is more than one. */
const COVERS: Partial<Record<Version, string>> = {
  '26.1.2': '26.1 to 26.1.2', '1.21.10': '1.21.9 / 1.21.10', '1.21.8': '1.21.6 to 1.21.8', '1.21.3': '1.21.2 / 1.21.3', '1.21.1': '1.21 / 1.21.1',
};
export const versionName = (v: Version) => COVERS[v] ?? v;
/** All supported versions have a 384 block tall overworld. */
export const WORLD_HEIGHT = 384;

const parsed = new Map<Version, Block[]>();
export function blocksOf(v: Version): Block[] {
  let list = parsed.get(v);
  if (!list) {
    list = raw.versions[v].blocks.map(([id, state, color, stack, kind]) => ({
      id: id as string,
      props: state ? Object.fromEntries((state as string).split(',').map((p) => p.split('='))) : {},
      color: color as number,
      stack: stack as number,
      kind: kind as number,
    }));
    parsed.set(v, list);
  }
  return list;
}

/** The game's multipliers for shades 0-3: darker, normal, lighter, darkest (map files only). */
export const SHADES = [180, 220, 255, 135];

/** Color ID (base x 4 + shade) to red, green, blue. */
export function rgbOf(colorId: number): [number, number, number] {
  const base = raw.colors[colorId >> 2];
  const m = SHADES[colorId & 3];
  const f = (c: number) => Math.floor((c * m) / 255);
  return [f(base >> 16), f((base >> 8) & 255), f(base & 255)];
}

/** Usual choice per color: easy to get, plain full blocks first. Other colors use the first cheap block. */
const FAVOURITES = [
  /^(grass_block|smooth_sandstone|mushroom_stem|redstone_block|packed_ice|iron_block|oak_leaves|clay|granite|cobblestone|oak_planks|quartz_block|prismarine_bricks|spruce_planks|netherrack|deepslate|glowstone)$/,
  /^(white|orange|magenta|light_blue|yellow|lime|pink|gray|light_gray|cyan|purple|blue|brown|green|red|black)_(wool|terracotta)$/,
  /_planks$/,
  /^waxed_\w+_copper$/,
];

/** The preferred block for each color among `blocks`, indexed by color. */
function preferred(blocks: Block[]): (Block | undefined)[] {
  const palette: (Block | undefined)[] = [];
  for (const re of FAVOURITES) for (const b of blocks) if (re.test(b.id)) palette[b.color] ??= b;
  for (const costly of [false, true]) for (const kind of [0, 1, 2]) for (const b of blocks)
    if (b.kind === kind && EXPENSIVE.test(b.id) === costly) palette[b.color] ??= b;
  return palette;
}

/** Block chosen for each color: an ID, or null when the color is switched off. Missing means the usual block. */
export type Choices = Record<number, string | null>;

/** Applies the never-use list: another block of the same color steps in, or the color drops out. */
export function resolveChoices(v: Version, choices: Choices, banned: string[]): (Block | undefined)[] {
  const allowed = blocksOf(v).filter((b) => !banned.includes(b.id));
  const usual = preferred(allowed);
  return Array.from({ length: COLORS }, (_, c) =>
    choices[c] === null ? undefined : (allowed.find((b) => b.color === c && b.id === choices[c]) ?? usual[c]),
  );
}

export function resolveSupport(v: Version, id: string, banned: string[]): Block {
  const allowed = blocksOf(v).filter((b) => b.kind === 0 && !banned.includes(b.id));
  const block = allowed.find((b) => b.id === id) ?? allowed.find((b) => b.id === 'cobblestone') ?? allowed[0];
  if (!block) throw new Error('Every block that can be used as support is on the never-use list.');
  return block;
}

/** Rare, costly or slow to collect in survival. */
const EXPENSIVE =
  /diamond|emerald|gold|iron_block|raw_|lapis|netherite|ancient|coal_block|redstone|slime|sponge|copper|obsidian|anchor|sea_lantern|prismarine|froglight|_ore$|amethyst|lodestone|honey|resin|sculk|glazed|blue_ice|light_weighted|bookshelf|sniffer|nylium|mycelium|podzol|coral|chiseled_packed|grass_block/;

export const PRESETS: Record<string, { choices: (v: Version) => Choices; support?: string }> = {
  Everything: { choices: () => ({}) },
  None: { choices: (v) => only(v, () => false) },
  'Carpet only': { choices: (v) => only(v, (b) => b.id.endsWith('_carpet')) },
  'Wool only': { choices: (v) => only(v, (b) => b.id.endsWith('_wool')) },
  // Wool and carpet share the same 16 colors, so together means carpet on top of wool.
  'Wool + carpet': { choices: (v) => only(v, (b) => b.id.endsWith('_carpet')), support: 'white_wool' },
  'Cheap survival': { choices: (v) => only(v, (b) => !EXPENSIVE.test(b.id)) },
  // The block list holds nothing that is creative only. Pale oak and pale moss were still an experiment before 1.21.4.
  'Survival friendly': { choices: (v) => only(v, (b) => v !== '1.21.3' || !b.id.includes('pale_')) },
  // Not by `kind`: 2 also covers blocks that only pop off, such as carpet.
  'No gravity blocks': { choices: (v) => only(v, (b) => !/^(red_)?sand$|^gravel$|_concrete_powder$/.test(b.id)) },
};

function only(v: Version, keep: (b: Block) => boolean): Choices {
  const palette = preferred(blocksOf(v).filter(keep));
  return Object.fromEntries(Array.from({ length: COLORS }, (_, c) => [c, palette[c]?.id ?? null]));
}

/** Every place of a block gets another one: block ID to block ID. */
export type Swaps = Record<string, string>;
/** Blocks the user painted: the pixel, counted row by row, and the block ID. */
export type Spots = ReadonlyMap<number, string>;

/** Swaps what is on the map now, so blocks that were swapped before go along. */
export function addSwap(swaps: Swaps, from: string, to: string): Swaps {
  const all = Object.entries(swaps).map(([a, b]) => [a, b === from ? to : b]);
  if (!(from in swaps)) all.push([from, to]);
  return Object.fromEntries(all.filter(([a, b]) => a !== b));
}

/** The blocks behind the user's changes. The ones this version does not have, or that are never to be used, change nothing. */
export function resolveChanges(v: Version, swaps: Swaps, spots: Spots, banned: string[]) {
  const usable = new Map(blocksOf(v).filter((b) => !banned.includes(b.id)).map((b) => [b.id, b]));
  const find = <K>(all: Iterable<readonly [K, string]>) => new Map([...all].flatMap(([k, id]) => { const b = usable.get(id); return b ? [[k, b] as const] : []; }));
  return { swap: find(Object.entries(swaps)), paint: find(spots) };
}

/** Swaps every rare block for the closest color among the blocks that are used at least `fewer` times. The ones in `keep` stay. */
export function swapRare(v: Version, swaps: Swaps, counts: Map<string, number>, fewer: number, keep: string[], banned: string[]) {
  const rare = [...counts].filter(([id, n]) => n < fewer && !keep.includes(id));
  let kinds = 0, blocks = 0;
  for (const [id, n] of rare) {
    const to = closest(v, id, banned).find((b) => (counts.get(b.id) ?? 0) >= fewer);
    if (!to) continue;
    swaps = addSwap(swaps, id, to.id);
    kinds++;
    blocks += n;
  }
  return { swaps, kinds, blocks };
}

/** Painted spots as they are stored: block ID to pixels. */
export const packSpots = (spots: Spots) => {
  const out: Record<string, number[]> = {};
  for (const [i, id] of spots) (out[id] ??= []).push(i);
  return out;
};
export const readSpots = (stored: unknown): Spots =>
  new Map(Object.entries(stored ?? {}).flatMap(([id, all]) => (Array.isArray(all) ? all.filter((i) => Number.isInteger(i) && i >= 0).map((i) => [i, id] as const) : [])));

/** Blocks to swap this one for, the closest map color first. */
export function closest(v: Version, id: string, banned: string[]): Block[] {
  const all = blocksOf(v), from = all.find((b) => b.id === id);
  if (!from) return [];
  const want = rgbOf(from.color * 4 + 2);
  const far = (b: Block) => rgbOf(b.color * 4 + 2).reduce((sum, c, i) => sum + (c - want[i]) ** 2, 0);
  return all.filter((b) => b !== from && !banned.includes(b.id)).sort((a, b) => far(a) - far(b));
}

export const nameOf = (id: string) => id.split('_').map((w) => w[0].toUpperCase() + w.slice(1)).join(' ');

/** Brings the presets changed in this window (`before` to `mine`) into the stored ones, which another window may have changed too. */
export function mergePresets<T>(before: Record<string, T>, mine: Record<string, T>, stored: Record<string, T>): Record<string, T> {
  const out = { ...stored };
  for (const name of Object.keys({ ...before, ...mine })) {
    if (JSON.stringify(before[name]) === JSON.stringify(mine[name])) continue;
    if (name in mine) out[name] = mine[name];
    else delete out[name];
  }
  return out;
}
