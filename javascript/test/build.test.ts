import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';
import { fileOnlyColors, makeBuild, MAP, mapColors, mapPart, partsLists, type Build, type BuildOptions, type Part } from '../src/build.ts';
import { blocksOf, dataVersion, PRESETS, resolveChoices, resolveSupport, rgbOf, VERSIONS, type Version } from '../src/data.ts';
import { litematic, mapDat, mapDatName, structureNbt } from '../src/export.ts';
import { guide } from '../src/guide.ts';
import { adjust, type PixelImage } from '../src/quantize.ts';
import { zip } from '../src/zip.ts';
import { parseNbt, readLitematic, readStructure, readZip, type Placed, type ReadFile } from './readers.ts';

const V: Version = '26.4.1';
/** Game data straight from Mojang's jar, not the app's trimmed copy. */
const raws = Object.fromEntries(VERSIONS.map((v) => [v, JSON.parse(fs.readFileSync(`data/raw/${v}.json`, 'utf8')).blocks]));
const stateKey = (p: Record<string, string>) => Object.entries(p).map((e) => e.join('=')).join(',');

function picture(width: number, height: number, pixel: (x: number, y: number) => number[]): PixelImage {
  const data = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) data.set(pixel(x, y), (y * width + x) * 4);
  return { width, height, data };
}
const colorful = (x: number, y: number) => [(x * 2) % 256, (y * 2) % 256, (x * y) % 256, 255];
const withHoles = (x: number, y: number) => [(x * 3) % 256, (y * 2) % 256, 90, (x - 64) ** 2 + (y - 120) ** 2 < 900 || y < 3 ? 0 : 255];

const DEFAULTS: BuildOptions = { stair: 'off', match: 'oklab', dither: 'floyd', strength: 1, maxHeight: 384, under: 'needed' };
function make(img: PixelImage, o: Partial<BuildOptions> = {}, preset = 'Everything', v = V, banned: string[] = []) {
  const blocks = resolveChoices(v, PRESETS[preset].choices(v), banned).filter((b) => b !== undefined);
  return makeBuild(img, blocks, resolveSupport(v, PRESETS[preset].support ?? 'cobblestone', banned), { ...DEFAULTS, ...o });
}

/** A second, separate copy of the game's rule from MapItem.update, using the game's own colors. */
function simulate(v: Version, { size: [w, , d], blocks }: ReadFile): number[] {
  const tops: (Placed | undefined)[] = [];
  for (const b of blocks) {
    const color = raws[v][b.id].states[stateKey(b.props)];
    assert.notEqual(color, undefined, `${b.id}[${stateKey(b.props)}] does not exist in ${v}`);
    const c = b.z * w + b.x;
    if (color && b.y > (tops[c]?.y ?? -1)) tops[c] = b;
  }
  const out: number[] = [];
  for (let z = 1; z < d; z++) for (let x = 0; x < w; x++) {
    const b = tops[z * w + x];
    if (!b) { out.push(0); continue; }
    const slope = ((b.y - (tops[(z - 1) * w + x]?.y ?? -64)) * 4) / 5 + (((x + z - 1) & 1) - 0.5) * 0.4;
    out.push(raws[v][b.id].states[stateKey(b.props)] * 4 + (slope > 0.6 ? 2 : slope < -0.6 ? 0 : 1));
  }
  return out;
}

const tally = (parts: Part[]) => Object.fromEntries(parts.map((p) => [p.id, p.count]));
function count(file: ReadFile) {
  const n: Record<string, number> = {};
  for (const b of file.blocks) n[b.id] = (n[b.id] ?? 0) + 1;
  return n;
}
const same = (a: ArrayLike<number>, b: ArrayLike<number>, label: string) => assert.ok(a.length === b.length && Array.prototype.every.call(a, (v, i) => v === b[i]), label);

/** Everything that must hold for any exported file. */
function checkFile(file: ReadFile, build: Build, parts: Part[], colors: Uint8Array, v: Version, label: string) {
  assert.deepEqual(file.size, build.size, `${label} size`);
  assert.equal(file.dataVersion, dataVersion(v), label);
  same(simulate(v, file), colors, `${label}: colors differ from the preview`);
  assert.deepEqual(count(file), tally(parts), `${label} parts list`);
  const used = new Set([...file.blocks.map((b) => `minecraft:${b.id}`), 'minecraft:air']);
  assert.ok(file.palette.every((n) => used.has(n)), `${label} palette names an unused block`);
  assert.equal(new Set(file.palette).size, file.palette.length, `${label} palette repeats`);
  // Nothing may fall or pop off: ask the game data, not our own flags.
  const taken = new Set(file.blocks.map((b) => `${b.x},${b.y},${b.z}`));
  assert.equal(taken.size, file.blocks.length, `${label}: two blocks in one place`);
  for (const b of file.blocks) {
    const r = raws[v][b.id];
    if (r.falls || !r.floats) assert.ok(taken.has(`${b.x},${b.y - 1},${b.z}`), `${label}: ${b.id} has nothing under it`);
  }
}

const cases: [string, number, number, Partial<BuildOptions>, string, Version, typeof colorful][] = [
  ['flat', 1, 1, {}, 'Everything', V, colorful],
  ['flat 1.21.11', 1, 1, {}, 'Everything', '1.21.11', withHoles],
  ['flat carpet', 1, 1, {}, 'Carpet only', V, colorful],
  ['classic', 1, 1, { stair: 'classic' }, 'Everything', V, colorful],
  ['classic with holes', 1, 2, { stair: 'classic', maxHeight: 40 }, 'Cheap survival', V, withHoles],
  ['valley', 1, 1, { stair: 'valley' }, 'Everything', V, colorful],
  ['valley 2x2 with holes', 2, 2, { stair: 'valley' }, 'Everything', V, withHoles],
  ['valley carpet 2x2', 2, 2, { stair: 'valley' }, 'Wool + carpet', '1.21.11', colorful],
  ['classic carpet 2x2, support everywhere', 2, 2, { stair: 'classic', under: 'all' }, 'Carpet only', V, withHoles],
  ['wool 2x1, support everywhere', 2, 1, { stair: 'valley', under: 'all', dither: 'bayer4' }, 'Wool only', V, colorful],
];
// The remaining versions get one build each, with carpets, falling blocks and heights all possible.
for (const v of VERSIONS.filter((v) => !cases.some((c) => c[5] === v))) cases.push([`valley ${v}`, 1, 1, { stair: 'valley' }, 'Everything', v, colorful]);
for (const [name, columns, rows, options, preset, v, pixel] of cases) {
  test(`${name}: files, preview and parts list agree`, { concurrency: true }, async () => {
    const width = columns * MAP;
    const build = make(picture(width, rows * MAP, pixel), options, preset, v);
    const colors = mapColors(build), parts = partsLists(build);
    checkFile(readLitematic(await litematic(build, dataVersion(v), name)), build, parts.whole, colors, v, 'litematic');
    checkFile(readStructure(await structureNbt(build, dataVersion(v))), build, parts.whole, colors, v, 'nbt');
    assert.ok(build.size[1] <= (options.maxHeight ?? 384));

    // Separate files must be right on their own, and overlap their neighbour without changing a block.
    const everything = new Map<string, string>();
    for (let row = 0; row < rows; row++) for (let column = 0; column < columns; column++) {
      const part = mapPart(build, column, row);
      const own = Uint8Array.from({ length: MAP * MAP }, (_, i) => colors[(row * MAP + Math.floor(i / MAP)) * width + column * MAP + (i % MAP)]);
      const file = readLitematic(await litematic(part, dataVersion(v), 'part'));
      checkFile(file, part, parts.maps[row * columns + column], own, v, `map ${row},${column}`);
      for (const b of file.blocks) {
        const key = `${b.x + column * MAP},${b.y},${b.z + row * MAP}`;
        assert.ok((everything.get(key) ?? b.id) === b.id, 'overlapping files disagree');
        everything.set(key, b.id);
      }
    }
    assert.equal(everything.size, build.blocks.length / 4, 'separate files add up to the whole build');
  });
}

test('valley is the lowest build that gives the same colors', () => {
  const build = make(picture(MAP, MAP, colorful), { stair: 'valley' });
  const want = mapColors(build), y = new Int32Array(MAP * 129), top = new Int32Array(MAP * 129);
  for (let i = 0; i < build.blocks.length; i += 4) top[build.blocks[i + 2] * MAP + build.blocks[i]] = build.blocks[i + 1];
  // Start flat and raise blocks only when a shade demands it. This always ends at the lowest answer.
  for (let moved = true; moved; ) {
    moved = false;
    for (let c = MAP; c < y.length; c++) {
      const s = want[c - MAP] & 3, n = c - MAP;
      const here = Math.max(y[c], s === 2 ? y[n] + 1 : s === 1 ? y[n] : 0), north = Math.max(y[n], s === 0 ? y[c] + 1 : s === 1 ? y[c] : 0);
      if (here !== y[c] || north !== y[n]) { y[c] = here; y[n] = north; moved = true; }
    }
  }
  same(top, y, 'a lower build exists');
  const classic = make(picture(MAP, MAP, colorful), { stair: 'classic' });
  const total = (b: Build) => b.blocks.reduce((sum, v, i) => (i % 4 === 1 ? sum + v : sum), 0);
  same(mapColors(classic), want, 'both ways give the same map');
  assert.ok(total(build) < total(classic));
});

test('max height holds, down to the smallest value', () => {
  for (const stair of ['classic', 'valley'] as const) for (const maxHeight of [2, 3, 10]) for (const under of ['needed', 'all'] as const) {
    const h = make(picture(MAP, MAP, (_x, y) => [y * 2, y * 2, y * 2, 255]), { stair, maxHeight, under }, 'Carpet only').size[1];
    assert.ok(h <= maxHeight, `${stair} ${under}: ${h} > ${maxHeight}`);
  }
});

test('blacklisted blocks never appear, and another block steps in', async () => {
  const first = make(picture(MAP, MAP, colorful), { under: 'all' });
  const banned = ['cobblestone', ...new Set(partsLists(first).whole.map((p) => p.id)), 'ancient_debris', 'netherite_block'];
  const second = make(picture(MAP, MAP, colorful), { under: 'all' }, 'Everything', V, banned);
  for (const file of [readLitematic(await litematic(second, 1, 'x')), readStructure(await structureNbt(second, 1))])
    for (const id of banned) assert.ok(!file.palette.includes(`minecraft:${id}`), id);
  assert.ok(!partsLists(second).whole.some((p) => banned.includes(p.id)));
  // A color with no block left drops out.
  const clay = blocksOf(V).filter((b) => b.color === 9).map((b) => b.id);
  assert.equal(resolveChoices(V, {}, clay)[9], undefined);
  assert.equal(resolveChoices(V, { 8: 'white_wool' }, ['white_wool'])[8]!.color, 8);
  // A cheap block steps in for a cheap one, not a rare one such as a froglight.
  assert.match(resolveChoices(V, PRESETS['Cheap survival'].choices(V), ['pink_wool'])[20]!.id, /^pink_|^cherry_/);
});

test('presets use only what they promise', () => {
  const ids = (name: string) => resolveChoices(V, PRESETS[name].choices(V), []).filter((b) => b !== undefined).map((b) => b.id);
  assert.equal(ids('Carpet only').length, 16);
  assert.ok(ids('Carpet only').every((id) => id.endsWith('_carpet')));
  assert.ok(ids('Wool only').every((id) => id.endsWith('_wool')));
  assert.equal(ids('Everything').length, 60); // 61 usable colors, without water
  assert.equal(ids('None').length, 0);
  assert.ok(ids('Cheap survival').length > 35);
  assert.ok(!ids('Cheap survival').some((id) => /gold|diamond|netherite|debris|emerald|lapis/.test(id)));
});

test('every dithering type and color space works, and flat colors stay clean', () => {
  const white = picture(MAP, MAP, () => [...rgbOf(8 * 4 + 1), 255]);
  for (const dither of ['none', 'floyd', 'atkinson', 'burkes', 'sierra', 'bayer2', 'bayer4']) for (const match of ['oklab', 'cielab', 'rgb'] as const) {
    const colors = mapColors(make(picture(MAP, MAP, colorful), { dither, match }));
    assert.ok(new Set(colors).size > 20, `${dither} ${match}`);
    if (!dither.startsWith('bayer')) assert.ok(mapColors(make(white, { dither, match })).every((c) => c === 8 * 4 + 1), `${dither} ${match} exact`);
    assert.deepEqual(mapColors(make(picture(MAP, MAP, colorful), { dither, match, strength: 0 })), mapColors(make(picture(MAP, MAP, colorful), { dither: 'none', match })));
  }
  // Dithering must bring the average closer to the picture than plain matching does.
  const grey = picture(MAP, MAP, () => [120, 120, 120, 255]);
  const off = (dither: string) => {
    const colors = mapColors(make(grey, { dither }, 'Wool only'));
    return Math.abs(colors.reduce((sum, c) => sum + rgbOf(c)[1], 0) / colors.length - 120);
  };
  assert.ok(off('floyd') < 2 && off('floyd') < off('none'));
});

test('map files: all four shades, locked, one per map', async () => {
  const colors = fileOnlyColors(picture(MAP, MAP, colorful), Array.from({ length: 61 }, (_, i) => i + 1), { ...DEFAULTS, stair: 'full', maxSteps: 0 });
  assert.equal(new Set([...colors].map((c) => c & 3)).size, 4);
  const root = parseNbt(await mapDat(colors, dataVersion(V)));
  assert.equal(root.DataVersion, 5141);
  assert.equal(root.data.locked, 1);
  same(root.data.colors.map((c: number) => c & 255), colors, 'map file colors');
  assert.deepEqual([mapDatName(5, dataVersion('26.4.1')), mapDatName(5, dataVersion('1.21.11'))], ['5.dat', 'map_5.dat']);
});

test('ZIP files read back', async () => {
  const files = [{ name: 'a_row1_col1.nbt', bytes: new Uint8Array([1, 2, 3]) }, { name: 'é.dat', bytes: new Uint8Array(70000).fill(7) }];
  const back = readZip(await zip(files));
  assert.deepEqual(Object.keys(back), files.map((f) => f.name));
  for (const f of files) same(back[f.name], f.bytes, f.name);
});

test('blocks land at the right place and are not mirrored', async () => {
  const build = make(picture(MAP, MAP, (x, y) => (x === 5 && y === 9 ? [255, 0, 0, 255] : [255, 255, 255, 255])), { dither: 'none' });
  for (const file of [readStructure(await structureNbt(build, 1)), readLitematic(await litematic(build, 1, 'a'))])
    assert.deepEqual(file.blocks.filter((b) => b.id === 'redstone_block').map(({ x, y, z }) => [x, y, z]), [[5, 0, 10]]);
});

test('sliders: zero changes nothing, extremes behave', () => {
  const one = (b: number, c: number, s: number) => { const p = picture(1, 1, () => [200, 100, 50, 255]); adjust(p, b, c, s); return [...p.data]; };
  assert.deepEqual(one(0, 0, 0), [200, 100, 50, 255]);
  assert.deepEqual(one(0, -100, 0), [128, 128, 128, 255]);
  assert.equal(new Set(one(0, 0, -100).slice(0, 3)).size, 1);
  assert.ok(one(50, 0, 0)[2] > 50);
});

test('clear messages when there is nothing to build', () => {
  assert.throws(() => make(picture(MAP, MAP, () => [0, 0, 0, 0])), /completely transparent/);
  assert.throws(() => make(picture(MAP, MAP, colorful), {}, 'None'), /at least one block/);
});

test('build guide: maps line up with the game grid, and the height limit is exact', () => {
  const g = guide(0, 0, 100, 2, 2, 91);
  assert.deepEqual(g.origin, [-64, 100, -65]);
  assert.deepEqual(g.spots[3], { row: 1, column: 1, x: [64, 191], z: [64, 191], file: [64, 100, 63], middle: [128, 128] });
  for (const [near, want] of [[-65, -192], [-64, -64], [63, -64], [64, 64], [1000, 960]]) assert.equal(guide(near, 0, 0, 1, 1, 1).spots[0].x[0], want);
  assert.equal(g.highest, 229); // 229 + 91 - 1 = 319, the top block of the world
  assert.deepEqual([228, 229, 230, -64, -65].map((y) => guide(0, 0, y, 1, 1, 91).fits), [true, true, false, true, false]);
});

test('the color table matches the wiki', () => {
  assert.deepEqual([1, 12, 29, 61].map((c) => rgbOf(c * 4 + 2)), [[127, 178, 56], [64, 64, 255], [25, 25, 25], [127, 167, 150]]);
  assert.deepEqual([0, 1, 2, 3].map((s) => rgbOf(4 + s)[0]), [89, 109, 127, 67]); // floor(127 x m / 255)
});
