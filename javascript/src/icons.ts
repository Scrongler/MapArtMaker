import { rgbOf, type Block } from './data.ts';
import { inflate, openJar, topTexture } from './jar.ts';
import mojang from './mojang-textures.json' with { type: 'json' };

// Our own 16x16 pictures, drawn from a block's name and map color. Real textures come only from the user's own game file or from Mojang.

type Paint = (x: number, y: number, noise: number) => number; // brightness, or 0 for see-through

/** 0 in the middle to 7 at the edge. */
const ring = (x: number, y: number) => Math.floor(Math.max(Math.abs(x - 7.5), Math.abs(y - 7.5)));
const brick = (x: number, y: number) => y % 4 === 3 || (x + (y >> 2) * 4) % 8 === 7;
const crack = (x: number, y: number) => x === 5 + ((y * 7) % 3) + (y >> 2) || (y > 7 && x === 14 - (y >> 1));

/** The first pattern that fits the name is used, so special cases come before general ones. */
const PAINTS: [RegExp, Paint][] = [
  [/glazed/, (x, y) => [1, 0.62, 0.82, 0.5][(ring(x, y) + (x > y ? 2 : 0)) & 3]],
  [/glass/, (x, y) => (x % 15 === 0 || y % 15 === 0 ? 0.9 : x + y === 9 || x + y === 10 ? 1 : 0)],
  [/wool|carpet/, (x, y, n) => 0.78 + (((x + (y >> 1)) & 3) === 0 ? 0 : 0.16) + n * 0.06],
  [/concrete_powder|sand$|gravel/, (_x, _y, n) => 0.68 + n * 0.32],
  [/concrete/, () => 0.92],
  [/leaves|cobweb|roots|grate/, (_x, _y, n) => (n < 0.25 ? 0 : 0.55 + n * 0.45)],
  [/planks|mosaic|bookshelf|_plate|(oak|spruce|birch|jungle|acacia|mangrove|cherry|bamboo|crimson|warped|poplar)_slab/,
    (x, y, n) => (y % 4 === 3 || x === ((y >> 2) * 5 + 3) % 16 ? 0.55 : 0.85 + n * 0.1)],
  [/stripped_.*(_wood|hyphae)/, (x, y, n) => (x % 5 === 0 ? 0.82 : 0.95) + (y % 5 === 0 ? -0.04 : 0) + n * 0.04],
  [/_wood|hyphae/, (x, y, n) => (x % 4 === 0 ? 0.5 : 0.75) + (y % 7 === x % 7 ? 0.12 : 0) + n * 0.06],
  [/stripped/, (x, y) => (ring(x, y) & 1 ? 0.8 : 1)],
  [/_log|_stem|bamboo_block|basalt|hay|pillar/, (x, y) => (ring(x, y) === 7 ? 0.45 : ring(x, y) & 1 ? 0.78 : 0.95)],
  [/chiseled|lodestone|lamp|bulb/, (x, y) => (ring(x, y) === 7 ? 0.55 : ring(x, y) === 4 ? 0.62 : ring(x, y) < 2 ? 0.7 : 0.94)],
  [/cracked/, (x, y) => (crack(x, y) ? 0.3 : brick(x, y) ? 0.58 : 0.92)],
  [/cut_|tile/, (x, y) => (x % 8 === 7 || y % 8 === 7 ? 0.55 : /* lit corner */ x % 8 === 0 || y % 8 === 0 ? 1.05 : 0.88)],
  [/brick/, (x, y) => (brick(x, y) ? 0.58 : 0.92)],
  [/smooth|polished|_block$|quartz|terracotta/, (x, y, n) => (x === 0 || y === 0 ? 1.12 : x === 15 || y === 15 ? 0.65 : 0.86 + n * 0.08)],
  [/cobble/, (x, y, n) => ((x + (y >> 1)) % 5 === 0 || (y + (x >> 2)) % 5 === 0 ? 0.6 : 0.85 + n * 0.15)],
  [/candle/, (x, y) => (x > 5 && x < 10 && y > 5 ? 0.95 : x === 7 && y > 2 ? 0.4 : 0)],
];
const stone: Paint = (_x, _y, n) => 0.7 + n * 0.3;

/** Colored specks for blocks whose map color says little about how they look. */
const SPECKS: [RegExp, [number, number, number]][] = [
  [/coal_ore/, [35, 35, 35]],
  [/copper_ore/, [224, 115, 77]],
  [/diamond_ore/, [93, 236, 245]],
  [/emerald_ore/, [23, 221, 98]],
  [/gold_ore|gilded/, [252, 238, 75]],
  [/iron_ore/, [226, 186, 156]],
  [/lapis_ore/, [45, 95, 215]],
  [/redstone_ore/, [255, 30, 30]],
  [/quartz_ore/, [236, 228, 218]],
  [/ancient_debris/, [140, 105, 92]],
  [/crying|respawn_anchor/, [150, 60, 240]],
  [/magma/, [255, 140, 30]],
  [/sculk/, [20, 175, 180]],
  [/mossy/, [90, 125, 50]],
  [/shroomlight/, [255, 190, 90]],
];
const speck = (x: number, y: number) => ((x >> 1) * 5 + (y >> 1) * 3) % 11 < 2;

/** Which rows of the picture are filled, so slabs, carpets and plates look like what they are. */
const topRow = (id: string) => (id.endsWith('_slab') ? 8 : /_(carpet|plate)$/.test(id) ? 12 : 0);

/** Grey textures that the game colors itself. From 26.3's BlockColors and its color maps, for a plains biome. */
const TINTS: Record<string, string> = {
  grass_block: '#91bd59', spruce_leaves: '#619961', birch_leaves: '#80a755',
  oak_leaves: '#77ab2f', jungle_leaves: '#77ab2f', acacia_leaves: '#77ab2f', dark_oak_leaves: '#77ab2f', mangrove_leaves: '#77ab2f',
};

const STORE = 'map-art-generator-textures';
const cache = new Map<string, string>();
try {
  for (const [id, url] of Object.entries(JSON.parse(localStorage.getItem(STORE) ?? '{}')))
    if (typeof url === 'string' && url.startsWith('data:image/png;base64,')) cache.set(id, url);
} catch { /* unreadable: use the drawings */ }
export const remembered = cache.size > 0;

// The user's choices are numbered from 1 and the automatic download is 0, so a slow one never replaces a newer choice.
let choices = 0;
/** Number of the choice that is showing now. */
export let applied = 0;

/** Takes the real textures out of a Minecraft game file. Blocks it does not have keep their drawing. Returns how many it found. */
export async function useTextures(file: Blob, blocks: Block[]): Promise<number> {
  const choice = ++choices;
  const read = await openJar(file);
  return keepTextures(choice, blocks, async (block) => {
    const path = await topTexture(read, block);
    return path && read(path);
  });
}

export const DOWNLOAD_MB = mojang.length / 1e6;

/** Fetches the real textures from Mojang: only the part of the game file that holds them, never all of it. */
export async function downloadTextures(blocks: Block[]): Promise<number> {
  const { url, start, length } = mojang;
  const response = await fetch(url, { credentials: 'omit', referrerPolicy: 'no-referrer', headers: { Range: `bytes=${start}-${start + length - 1}` } });
  if (response.status !== 206) {
    response.body?.cancel();
    throw new Error(`Mojang answered ${response.status}`);
  }
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes.length !== length) throw new Error('Incomplete download');
  const places: Record<string, number[]> = mojang.blocks;
  return keepTextures(0, blocks, async ({ id }) => places[id] && inflate(bytes.slice(places[id][0], places[id][0] + places[id][1])));
}

/** Turns pictures into icons and remembers them. Returns 0 when the user has made a newer choice meanwhile. */
async function keepTextures(choice: number, blocks: Block[], pictureOf: (block: Block) => Promise<Uint8Array<ArrayBuffer> | undefined | ''>): Promise<number> {
  const found: Record<string, string> = {};
  for (const block of blocks) {
    const png = await pictureOf(block);
    if (!png) continue;
    const picture = await createImageBitmap(new Blob([png], { type: 'image/png' }));
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 16;
    const g = canvas.getContext('2d')!;
    g.imageSmoothingEnabled = false;
    const draw = () => g.drawImage(picture, 0, 0, picture.width, picture.width, 0, 0, 16, 16); // animated ones are tall: first frame
    draw();
    if (TINTS[block.id]) {
      g.globalCompositeOperation = 'multiply';
      g.fillStyle = TINTS[block.id];
      g.fillRect(0, 0, 16, 16);
      g.globalCompositeOperation = 'destination-in'; // the holes between leaves stay open
      draw();
    }
    g.clearRect(0, 0, 16, topRow(block.id));
    found[block.id] = canvas.toDataURL();
    picture.close();
  }
  const count = Object.keys(found).length;
  if (!count) throw new Error('No block textures inside');
  if (choice < applied) return 0;
  applied = choice;
  cache.clear();
  for (const id in found) cache.set(id, found[id]);
  try {
    localStorage.setItem(STORE, JSON.stringify(found));
  } catch { /* they still work until the app closes */ }
  return count;
}

export function useDrawings(): void {
  applied = ++choices;
  cache.clear();
  try {
    localStorage.removeItem(STORE);
  } catch { /* nothing was stored */ }
}

export function icon(id: string, color: number): string {
  let url = cache.get(id);
  if (url) return url;
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 16;
  const g = canvas.getContext('2d')!;
  const image = g.createImageData(16, 16);
  const rgb = rgbOf(color * 4 + 2);
  const paint = PAINTS.find(([re]) => re.test(id))?.[1] ?? stone;
  const specks = SPECKS.find(([re]) => re.test(id))?.[1];
  let seed = 7;
  for (const c of id) seed = (seed * 31 + c.charCodeAt(0)) >>> 0;
  for (let y = 0; y < 16; y++) for (let x = 0; x < 16; x++) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    const m = y < topRow(id) ? 0 : paint(x, y, (seed >>> 16) / 65536);
    if (!m) continue;
    // The added part keeps the pattern visible on black blocks, where brightness alone would not show.
    const pixel = specks && speck(x, y) ? specks : rgb.map((v) => v * m + (m - 0.8) * 50);
    image.data.set([...pixel, 255], (y * 16 + x) * 4);
  }
  g.putImageData(image, 0, 0);
  url = canvas.toDataURL();
  cache.set(id, url);
  return url;
}
