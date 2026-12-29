import { WORLD_HEIGHT, type Block } from './data.ts';
import { quantize, type PixelImage, type QuantizeOptions, type Stair } from './quantize.ts';

export const MAP = 128;

/** The one source of truth. Preview, parts list and every block file read only this. */
export interface Build {
  /** Blocks in x (east), y (up), z (south). z = 0 is the extra north row; the map starts at z = 1. */
  size: [number, number, number];
  palette: Block[];
  /** x, y, z, palette index for each block, one after another. */
  blocks: Int32Array;
}

export interface BuildOptions extends Omit<QuantizeOptions, 'maxSteps'> {
  /** Tallest allowed build, support blocks included. */
  maxHeight: number;
  /** Put a support block under every block, or only under those that would fall or pop off. */
  under: 'needed' | 'all';
}

/** Height of every block, from the shades. Row 0 is the north row. Empty pixels split a column into loose pieces. */
function heights(pick: Int32Array, shade: Uint8Array, width: number, rows: number, stair: Stair): Int32Array {
  const y = new Int32Array(width * (rows + 1));
  if (stair === 'off') return y;
  const empty = (x: number, z: number) => z > 0 && pick[(z - 1) * width + x] < 0;
  const shadeAt = (x: number, z: number) => shade[(z - 1) * width + x];
  for (let x = 0; x < width; x++) {
    for (let start = 0; start <= rows; start++) {
      if (empty(x, start)) continue;
      let end = start;
      while (end < rows && !empty(x, end + 1)) end++;
      if (stair === 'valley') {
        // As low as possible: each block sits just above the longer of the two slopes leading down from it.
        for (let z = start + 1; z <= end; z++) {
          const s = shadeAt(x, z);
          y[z * width + x] = s === 0 ? 0 : y[(z - 1) * width + x] + (s === 2 ? 1 : 0);
        }
        for (let z = end - 1, below = 0; z >= start; z--) {
          const s = shadeAt(x, z + 1);
          below = s === 2 ? 0 : below + (s === 0 ? 1 : 0);
          y[z * width + x] = Math.max(y[z * width + x], below);
        }
      } else {
        let low = 0;
        for (let z = start + 1; z <= end; z++) {
          y[z * width + x] = y[(z - 1) * width + x] + shadeAt(x, z) - 1;
          low = Math.min(low, y[z * width + x]);
        }
        for (let z = start; z <= end; z++) y[z * width + x] -= low;
      }
      start = end;
    }
  }
  return y;
}

/** What the user changed by hand: blocks to put in place of others (by ID), and painted spots, which come last. */
export interface Changes { swap: ReadonlyMap<string, Block>; paint: ReadonlyMap<number, Block> }

/** Turns a picture into blocks. Pixels less than half opaque stay empty. `support` is also used for the north row. */
export function makeBuild(img: PixelImage, choices: Block[], support: Block, o: BuildOptions, { swap, paint }: Changes = { swap: new Map(), paint: new Map() }): Build {
  if (!choices.length) throw new Error('Turn on at least one block.');
  const { width, height } = img;
  const mayNeedSupport = o.under === 'all' || [...choices, ...swap.values(), ...paint.values()].some((b) => b.kind === 2);
  const maxSteps = Math.max(0, Math.min(o.maxHeight, WORLD_HEIGHT) - 1 - (mayNeedSupport ? 1 : 0));
  const { pick, shade } = quantize(img, choices.map((b) => b.color), { ...o, maxSteps });
  if (pick.every((p) => p < 0)) throw new Error('This picture is completely transparent. Choose a fill color or another picture.');

  const palette = [...choices, support];
  const indexOf = (b: Block) => {
    const i = palette.findIndex((p) => p.id === b.id);
    return i < 0 ? palette.push(b) - 1 : i;
  };
  // Only the block changes, never the shade, so the heights stay as they are. Empty spots stay empty.
  const swapped = choices.map((b, i) => { const to = swap.get(b.id); return to ? indexOf(to) : i; });
  if (swap.size) pick.forEach((p, i) => { if (p >= 0) pick[i] = swapped[p]; });
  // In the order of the spots, so both apps list the blocks in the same order.
  for (const [i, b] of [...paint].sort((a, b) => a[0] - b[0])) if (pick[i] >= 0) pick[i] = indexOf(b);

  const y = heights(pick, shade, width, height, o.stair);
  const needsSupport = (p: number) => o.under === 'all' || palette[p]?.kind === 2;
  const base = o.under === 'all' || pick.some((p) => p >= 0 && needsSupport(p)) ? 1 : 0;
  const supportIndex = choices.length;
  const blocks = new Int32Array(y.length * 8);
  let n = 0, top = 0;
  for (let z = 0; z <= height; z++) for (let x = 0; x < width; x++) {
    const p = z ? pick[(z - 1) * width + x] : supportIndex;
    if (p < 0) continue;
    const level = y[z * width + x] + base;
    top = Math.max(top, level);
    if (needsSupport(p)) { blocks.set([x, level - 1, z, supportIndex], n); n += 4; }
    blocks.set([x, level, z, p], n);
    n += 4;
  }
  return { size: [width, top + 1, height + 1], palette, blocks: blocks.slice(0, n) };
}

/** How many spots of the map each block covers, without the extra north row and what is out of sight. */
export function spotCounts(build: Build, tops: ArrayLike<number>): Map<string, number> {
  const counts = new Map<string, number>();
  for (let i = build.size[0]; i < tops.length; i++) { // the first row is the extra north row
    const id = build.palette[tops[i]]?.id;
    if (id) counts.set(id, (counts.get(id) ?? 0) + 1);
  }
  return counts;
}

/** Top block of every column: its height and palette index, or -1 where the column is empty. */
export function topBlocks({ size: [w, , d], blocks }: Build) {
  const y = new Int32Array(w * d).fill(-1);
  const block = new Int32Array(w * d).fill(-1);
  for (let i = 0; i < blocks.length; i += 4) {
    const c = blocks[i + 2] * w + blocks[i];
    if (blocks[i + 1] > y[c]) { y[c] = blocks[i + 1]; block[c] = blocks[i + 3]; }
  }
  return { y, block };
}

/** Draws the map the way the game does: each block is shaded by its height against the block to its north. */
export function mapColors(build: Build): Uint8Array {
  const [w, , d] = build.size;
  const { y, block } = topBlocks(build);
  const ids = new Uint8Array(w * (d - 1));
  for (let c = w; c < w * d; c++) {
    if (block[c] < 0) continue; // empty: color 0, transparent
    const north = y[c - w];
    ids[c - w] = build.palette[block[c]].color * 4 + (y[c] > north ? 2 : y[c] < north ? 0 : 1);
  }
  return ids;
}

/** The map with only the ticked blocks filled in; every other spot stays empty (0). */
export function progressColors({ size: [w], palette }: Build, colors: Uint8Array, top: Int32Array, ticked: ReadonlySet<string>): Uint8Array {
  const done = palette.map((b) => ticked.has(b.id));
  return colors.map((color, i) => (done[top[i + w]] ? color : 0));
}

/** Colors for a map file only: all four shades of all colors, which blocks cannot make. */
export function fileOnlyColors(img: PixelImage, colors: number[], o: QuantizeOptions): Uint8Array {
  const { pick, shade } = quantize(img, colors, o);
  return Uint8Array.from(pick, (p, i) => (p < 0 ? 0 : colors[p] * 4 + shade[i]));
}

/**
 * Cuts one map out of a bigger build. Its north row is the last row of the map above it: the same blocks at the same
 * heights, so files placed next to each other overlap without changing anything.
 */
export function mapPart({ size: [, sy], palette, blocks }: Build, column: number, row: number): Build {
  const x0 = column * MAP, z0 = row * MAP;
  // The blocks are in order of z, so halving finds the first one of a row.
  const first = (z: number) => {
    let low = 0, high = blocks.length / 4;
    while (low < high) { const middle = (low + high) >> 1; if (blocks[middle * 4 + 2] < z) low = middle + 1; else high = middle; }
    return low * 4;
  };
  const out: number[] = [];
  for (let i = first(z0), end = first(z0 + MAP + 1); i < end; i += 4) {
    const x = blocks[i] - x0;
    if (x >= 0 && x < MAP) out.push(x, blocks[i + 1], blocks[i + 2] - z0, blocks[i + 3]);
  }
  return { size: [MAP, sy, MAP + 1], palette, blocks: Int32Array.from(out) };
}

export interface Part {
  id: string;
  color: number;
  count: number;
  stack: number;
}

/** Slots and chests for a list, as numbers to collect in: a part stack takes a whole slot, and a chest has 27. */
export function storage(parts: Pick<Part, 'count' | 'stack'>[]) {
  const slots = parts.reduce((sum, p) => sum + Math.ceil(p.count / p.stack), 0);
  return { slots, chests: Math.ceil(slots / 27), doubles: Math.ceil(slots / 54) };
}

/** Above this a build counts as tall: a lot of climbing and long falls. */
const TALL = 100;
export function heightNote(high: number, stair: string): { text: string; tall: boolean } {
  const text = `This build is ${high} block${high === 1 ? '' : 's'} high.`;
  if (high <= TALL) return { text, tall: false };
  return { text: `${text} That is tall, so expect a lot of climbing. To make it lower, choose ${stair === 'classic' ? '"On (valley)", ' : ''}a lower "Max height" under More settings, or "Off (flat)".`, tall: true };
}

function toParts(palette: Block[], counts: Int32Array): Part[] {
  const parts = new Map<string, Part>();
  palette.forEach(({ id, color, stack }, i) => {
    if (!counts[i]) return;
    const p = parts.get(id);
    if (p) p.count += counts[i];
    else parts.set(id, { id, color, stack, count: counts[i] });
  });
  return [...parts.values()].sort((a, b) => b.count - a.count);
}

/** Width and length of a section, the same as a chunk. */
export const SECTION = 16;
/** What one section needs. Sections go row by row; the extra north row belongs to the top ones. */
export function sectionParts({ size: [w], palette, blocks }: Build, section: number): Part[] {
  const counts = new Int32Array(palette.length);
  for (let i = 0; i < blocks.length; i += 4) {
    const row = Math.floor(Math.max(0, blocks[i + 2] - 1) / SECTION);
    if (row * (w / SECTION) + Math.floor(blocks[i] / SECTION) === section) counts[blocks[i + 3]]++;
  }
  return toParts(palette, counts);
}

/** For each section: is it the same in both builds? */
export function sameSections(a: Build, b: Build): boolean[] {
  const across = a.size[0] / SECTION;
  const prints = ({ size, palette, blocks }: Build) => {
    const out = new Int32Array(across * ((size[2] - 1) / SECTION)).fill(0x811c9dc5 | 0);
    const ids = palette.map(({ id }) => { let hash = 0; for (const c of id) hash = (Math.imul(hash, 31) + c.charCodeAt(0)) | 0; return hash; });
    for (let i = 0; i < blocks.length; i += 4) {
      const [x, y, z] = [blocks[i], blocks[i + 1], blocks[i + 2]];
      const s = Math.floor(Math.max(0, z - 1) / SECTION) * across + Math.floor(x / SECTION);
      for (const n of [x, y, z, ids[blocks[i + 3]]]) out[s] = Math.imul(out[s] ^ n, 0x01000193);
    }
    return out;
  };
  const now = prints(b);
  return Array.from(prints(a), (n, i) => a.size[0] === b.size[0] && n === now[i]);
}

/** A number that tells builds apart (FNV-1a), the same in both apps. */
export function fingerprint({ size, palette, blocks }: Build): number {
  let hash = 0x811c9dc5;
  const add = (n: number) => { hash = Math.imul(hash ^ n, 0x01000193); };
  size.forEach(add);
  for (const { id } of palette) for (const c of id) add(c.charCodeAt(0));
  blocks.forEach(add);
  return hash >>> 0;
}

/** Parts for the whole build, and for each map's own file, which includes its north row. Maps go row by row. */
export function partsLists({ size: [w, , d], palette, blocks }: Build): { whole: Part[]; maps: Part[][] } {
  const columns = Math.ceil(w / MAP), rows = Math.ceil((d - 1) / MAP);
  const whole = new Int32Array(palette.length);
  const maps = Array.from({ length: columns * rows }, () => new Int32Array(palette.length));
  for (let i = 0; i < blocks.length; i += 4) {
    const column = Math.floor(blocks[i] / MAP), z = blocks[i + 2], p = blocks[i + 3];
    whole[p]++;
    if (z % MAP === 0 && z / MAP < rows) maps[(z / MAP) * columns + column][p]++; // north row of the map below
    if (z > 0) maps[Math.floor((z - 1) / MAP) * columns + column][p]++;
  }
  return { whole: toParts(palette, whole), maps: maps.map((c) => toParts(palette, c)) };
}
