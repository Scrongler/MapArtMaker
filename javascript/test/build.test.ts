import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';
import { gunzipSync } from 'node:zlib';
import { fileOnlyColors, fingerprint, sameSections, heightNote, makeBuild, MAP, mapColors, mapPart, partsLists, progressColors, SECTION, sectionParts, spotCounts, storage, topBlocks, type Build, type BuildOptions, type Part } from '../src/build.ts';
import { addSwap, blocksOf, closest, dataVersion, mergePresets, packSpots, readSpots, resolveChanges, PRESETS, resolveChoices, resolveSupport, rgbOf, swapRare, VERSIONS, type Version } from '../src/data.ts';
import { litematic, mapDat, mapDatName, structureNbt } from '../src/export.ts';
import LIGHTS from '../src/lights.json' with { type: 'json' };
import { guide } from '../src/guide.ts';
import { pack, unpack } from '../src/pack.ts';
import { adjust, type PixelImage } from '../src/quantize.ts';
import { newestOnly } from '../src/queue.ts';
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

test('progress picture: ticked blocks fill in everywhere, the rest stays empty', () => {
  const build = make(picture(MAP * 2, MAP, withHoles), { stair: 'classic', under: 'all' });
  const colors = mapColors(build), { block } = topBlocks(build);
  const progress = (ids: string[]) => progressColors(build, colors, block, new Set(ids));
  same(progress([]), colors.map(() => 0), 'nothing ticked');
  same(progress(build.palette.map((b) => b.id)), colors, 'everything ticked');
  const one = build.palette[block[MAP * 2 * 5 + 7]];
  same(progress([one.id]), colors.map((c) => (c >> 2 === one.color ? c : 0)), 'one ticked');
  // Blocks that only hold up others, or only sit in the north row, change nothing.
  const seen = new Set(Array.from(block.slice(MAP * 2)).filter((p) => p >= 0).map((p) => build.palette[p].id));
  same(progress(build.palette.map((b) => b.id).filter((id) => !seen.has(id))), colors.map(() => 0), 'hidden blocks');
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
  // The rule by name must agree with the game's own list of falling blocks, in every version.
  for (const v of VERSIONS) {
    const chosen = Object.values(PRESETS['No gravity blocks'].choices(v)).filter((id) => id !== null);
    assert.ok(chosen.length > 55, v);
    assert.ok(!chosen.some((id) => raws[v][id].falls), v);
    const falling = blocksOf(v).filter((b) => raws[v][b.id].falls).map((b) => b.id);
    assert.equal(falling.length, 19, v);
    assert.ok(falling.every((id) => /^(red_)?sand$|^gravel$|_concrete_powder$/.test(id)), v);
    assert.ok(!Object.values(PRESETS['Survival friendly'].choices(v)).some((id) => v === '1.21.3' && id?.includes('pale_')), v);
  }
});

// The game's own sum for light, from its lightmap.fsh in 26.1. Block light is 0 to 15; the sky is always in full view.
function gameLight(block: number, skyColor: number[], skyFactor: number): string {
  const brightness = (level: number) => level / 15 / (4 - (3 * level) / 15), mix = (a: number, b: number, t: number) => a + (b - a) * t;
  const white = 0.9 * (2 * block / 15 - 1) ** 2, tint = [255, 0xd8, 0x8c].map((c) => mix(c / 255, 1, white)); // #FFD88C
  const lit = tint.map((t, i) => Math.min(1, 10 / 255 + skyColor[i] * skyFactor + t * brightness(block) * 1.4));
  const top = Math.max(...lit), raised = (1 - (1 - top) ** 4) / top; // Brightness is at its default, halfway
  return '#' + lit.map((c) => Math.round(mix(c, c * raised, 0.5) * 255).toString(16).padStart(2, '0')).join('');
}

test('the lights are what the game works out', () => {
  // From the game's day.json: the sky fades from white at tick 11270 to #7A7AFF and 24% at 13140. Sunset is tick 12500.
  const at = (tick: number) => Math.min(1, Math.max(0, (tick - 11270) / (13140 - 11270)));
  const light = (tick: number, block: number) => gameLight(block, [122 / 255, 122 / 255, 1].map((c) => 1 + (c - 1) * at(tick)), 1 - 0.76 * at(tick));
  const [now, day, sunset, night, torches, glow] = LIGHTS;
  assert.deepEqual([now.map, now.wall], ['#ffffff', '#ffffff']);
  assert.deepEqual([day.map, sunset.map, night.map, torches.map, glow.map], [light(6000, 0), light(12500, 0), light(18000, 0), light(18000, 10), light(18000, 13)]);
  assert.deepEqual([day.wall, sunset.wall, night.wall, torches.wall, glow.wall], [day.map, sunset.map, night.map, torches.map, night.map]);
});

test('sections: together they are the whole build, and a changed build is noticed', () => {
  const build = make(picture(MAP * 2, MAP, withHoles), { stair: 'classic', under: 'all' });
  const across = (MAP * 2) / SECTION, sum = new Map<string, number>();
  for (let s = 0; s < across * (MAP / SECTION); s++) for (const p of sectionParts(build, s)) sum.set(p.id, (sum.get(p.id) ?? 0) + p.count);
  assert.deepEqual(sum, new Map(partsLists(build).whole.map((p) => [p.id, p.count])));
  const last = make(picture(MAP, MAP, () => [90, 90, 90, 255]), {});
  const total = (s: number) => sectionParts(last, s).reduce((n, p) => n + p.count, 0);
  assert.deepEqual([total(0), total(7), total(8), total(63)], [17 * 16, 17 * 16, 16 * 16, 16 * 16]); // the north row is with the top ones
  assert.equal(fingerprint(build), 1514754671); // the Rust test has the same number
  const other = { ...build, blocks: build.blocks.slice() };
  other.blocks[3] ^= 1;
  assert.notEqual(fingerprint(other), fingerprint(build));
});

test('chests count whole slots, and only tall builds get a warning', () => {
  const p = (count: number, stack = 64) => ({ count, stack });
  assert.deepEqual(storage([p(64 * 27)]), { slots: 27, chests: 1, doubles: 1 });
  assert.deepEqual(storage([p(64 * 27 + 1)]), { slots: 28, chests: 2, doubles: 1 });
  assert.deepEqual(storage(Array(55).fill(p(1))), { slots: 55, chests: 3, doubles: 2 }); // 55 kinds, not one stack
  assert.deepEqual(storage([p(17, 16)]), { slots: 2, chests: 1, doubles: 1 });
  assert.deepEqual(heightNote(1, 'off'), { text: 'This build is 1 block high.', tall: false });
  assert.equal(heightNote(100, 'classic').tall, false);
  assert.match(heightNote(101, 'classic').text, /101 blocks high.*valley.*Max height.*flat/);
  assert.doesNotMatch(heightNote(101, 'valley').text, /valley/);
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

test('while a build runs, only the newest one waits', () => {
  const sent: number[] = [], builds = newestOnly(({ id }: { id: number }) => sent.push(id));
  for (const id of [1, 2, 3]) builds.ask({ id });
  builds.done(99); // a saved file, not a build
  assert.deepEqual(sent, [1]);
  builds.done(1);
  assert.deepEqual(sent, [1, 3]);
  builds.ask({ id: 4 });
  builds.skip();
  builds.done(3);
  assert.deepEqual(sent, [1, 3]);
  builds.ask({ id: 5 });
  assert.deepEqual(sent, [1, 3, 5]);
});

test('presets from two windows are both kept', () => {
  const before = { a: 1, b: 1, c: 1 };
  // Here: b changed, c deleted, d new. In the other window: a deleted, e new.
  assert.deepEqual(mergePresets(before, { a: 1, b: 2, d: 1 }, { b: 1, c: 1, e: 1 }), { b: 2, d: 1, e: 1 });
});

test('rare letters in a name are written the way Java reads them', async () => {
  const build = make(picture(MAP, MAP, colorful));
  const file = gunzipSync(await litematic(build, dataVersion(V), 'aé𝒜'));
  assert.ok(file.includes(Buffer.from([0, 9, 0x61, 0xc3, 0xa9, 0xed, 0xa0, 0xb5, 0xed, 0xb2, 0x9c]))); // the Rust test has the same bytes
});

test('swaps and paint change blocks, not heights, and only where something is built', () => {
  const img = picture(128, 128, withHoles);
  const blocks = resolveChoices(V, {}, []).filter((b) => b !== undefined);
  const support = resolveSupport(V, 'cobblestone', []);
  const o = { ...DEFAULTS, stair: 'classic' as const };
  const plain = makeBuild(img, blocks, support, o);
  const from = partsLists(plain).whole.find((p) => p.id !== support.id)!.id;
  const to = closest(V, from, [])[0].id;
  const swapped = makeBuild(img, blocks, support, o, resolveChanges(V, { [from]: to }, new Map(), []));
  assert.equal(tally(partsLists(swapped).whole)[from], undefined);
  assert.ok(sameSections(plain, plain).every(Boolean));
  const spot = 70 * 128 + 70, hole = 0;
  const painted = makeBuild(img, blocks, support, o, resolveChanges(V, {}, new Map([[spot, 'diamond_block'], [hole, 'diamond_block']]), []));
  assert.equal(tally(partsLists(painted).whole).diamond_block, 1);
  assert.equal(painted.size[1], plain.size[1]);
  const changed = sameSections(plain, painted).flatMap((same, s) => (same ? [] : [s]));
  assert.deepEqual(changed, [4 * 8 + 4]);
  assert.deepEqual(resolveChanges(V, { [from]: to }, new Map(), [to]).swap.size, 0);
});

test('a later swap takes earlier ones along', () => {
  assert.deepEqual(addSwap(addSwap({}, 'a', 'b'), 'b', 'c'), { a: 'c', b: 'c' });
  assert.deepEqual(addSwap({ a: 'b' }, 'b', 'a'), { b: 'a' });
});

test('rare blocks go to the closest color that is used more often', () => {
  const img = picture(128, 128, withHoles);
  const blocks = resolveChoices(V, {}, []).filter((b) => b !== undefined), support = resolveSupport(V, 'cobblestone', []);
  const build = makeBuild(img, blocks, support, DEFAULTS), counts = spotCounts(build, topBlocks(build).block);
  assert.equal([...counts.values()].reduce((a, b) => a + b), mapColors(build).filter((c) => c).length);
  const fewer = [...counts.values()].sort((a, b) => a - b)[3] + 1, kept = [...counts].find(([, n]) => n < fewer)![0];
  const { swaps, kinds, blocks: spots } = swapRare(V, {}, counts, fewer, [kept, support.id], []);
  assert.ok(kinds > 0 && kinds === Object.keys(swaps).length && spots < kinds * fewer);
  const after = makeBuild(img, blocks, support, DEFAULTS, resolveChanges(V, swaps, new Map(), []));
  for (const [id, n] of spotCounts(after, topBlocks(after).block)) assert.ok(n >= fewer || id === kept || id === support.id, id);
  const small = new Map([['light_blue_wool', 2], ['blue_wool', 30], ['red_wool', 50]]);
  assert.deepEqual(swapRare(V, {}, small, 10, [], []), { swaps: { light_blue_wool: 'blue_wool' }, kinds: 1, blocks: 2 }); // the Rust test has the same
  assert.equal(swapRare(V, {}, small, 99, [], []).kinds, 0); // nothing to go to
});

test('painted spots and the scaled picture come back as they were', async () => {
  const spots = new Map([[3, 'stone'], [9, 'stone'], [4, 'eraser']]);
  assert.deepEqual([...readSpots(packSpots(spots))].sort(), [...spots].sort());
  const img = picture(40, 30, colorful);
  const back = await unpack(await pack(img));
  assert.ok(back && back.width === 40 && back.height === 30);
  same(back.data, img.data, 'pixels');
  assert.equal(await unpack({ width: 1, height: 1, data: 'nonsense' }), undefined);
});
