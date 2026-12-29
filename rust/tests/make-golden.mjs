// Runs the original app's own code on many settings and writes down fingerprints of everything it makes.
// Usage, from the project folder: node rust/tests/make-golden.mjs
// The website's own test calls golden() and compares it with the stored file.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { gunzipSync } from 'node:zlib';
import { fileOnlyColors, makeBuild, mapColors, mapPart, partsLists } from '../../javascript/src/build.ts';
import { dataVersion, PRESETS, resolveChoices, resolveSupport, VERSIONS } from '../../javascript/src/data.ts';
import { litematic, mapDat, structureNbt } from '../../javascript/src/export.ts';
import { guide } from '../../javascript/src/guide.ts';
import { adjust } from '../../javascript/src/quantize.ts';
import { zip } from '../../javascript/src/zip.ts';

const print = (bytes) => createHash('sha256').update(bytes).digest('hex');

/** The same test pictures are drawn by golden.rs. */
export function picture(kind, width, height) {
  const data = new Uint8ClampedArray(width * height * 4);
  let seed = 12345;
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    const noise = seed >>> 24;
    const px = kind === 'smooth' ? [(x * 2) % 256, (y * 2) % 256, (x + y) % 256, 255]
      : kind === 'noise' ? [noise, (seed >>> 16) & 255, (seed >>> 8) & 255, 255]
      : [(x * 3) % 256, (y * 2) % 256, 90, (x - 64) ** 2 + (y - 120) ** 2 < 900 || y < 3 || noise < 12 ? 0 : 255]; // holes
    data.set(px, (y * width + x) * 4);
  }
  return { width, height, data };
}

export async function golden() {
Date.now = () => 1234567890123;
const cases = [];
const presets = Object.keys(PRESETS).filter((p) => p !== 'None');
const dithers = ['none', 'floyd', 'atkinson', 'burkes', 'sierra', 'bayer2', 'bayer4'];
let n = 0;
for (const version of VERSIONS) for (const stair of ['off', 'classic', 'valley', 'full']) for (const image of ['smooth', 'noise', 'holes']) {
  n++;
  cases.push({
    version, stair, image, preset: presets[n % presets.length], dither: dithers[n % 7], match: ['oklab', 'cielab', 'rgb'][n % 3],
    strength: [100, 100, 63][n % 3 && n % 5 ? 0 : 2], maxHeight: [384, 20, 384, 5][n % 4], under: n % 5 ? 'needed' : 'all',
    columns: 1 + (n % 7 === 0 ? 1 : 0), rows: 1 + (n % 6 === 0 ? 1 : 0), adjust: n % 4 ? [0, 0, 0] : [12, -25, 40],
    banned: n % 3 ? [] : ['white_wool', 'cobblestone', 'pink_carpet', 'oak_planks', 'clay'],
  });
}
for (const c of cases) {
  const img = picture(c.image, c.columns * 128, c.rows * 128);
  adjust(img, ...c.adjust);
  const preset = PRESETS[c.preset];
  const blocks = resolveChoices(c.version, preset.choices(c.version), c.banned);
  c.choices = blocks.map((b) => b?.id ?? null);
  const options = { stair: c.stair, match: c.match, dither: c.dither, strength: c.strength / 100, maxHeight: c.maxHeight, under: c.under };
  const dv = dataVersion(c.version);
  if (c.stair === 'full') {
    const colors = Array.from({ length: 62 }, (_, i) => i).filter((i) => i === 12 || blocks[i]);
    const map = fileOnlyColors(img, colors, { ...options, maxSteps: 0 });
    c.out = { colors: print(map), dat: print(gunzipSync(await mapDat(map.subarray(0, 16384), dv))) };
    continue;
  }
  const support = resolveSupport(c.version, preset.support ?? 'cobblestone', c.banned);
  const build = makeBuild(img, blocks.filter(Boolean), support, options);
  const parts = partsLists(build);
  const list = (p) => p.map((x) => `${x.id} ${x.color} ${x.count} ${x.stack}`).join('\n');
  const last = mapPart(build, c.columns - 1, c.rows - 1);
  c.out = {
    support: support.id, size: build.size, colors: print(mapColors(build)), parts: print(list(parts.whole)), maps: print(parts.maps.map(list).join('\n\n')),
    nbt: print(gunzipSync(await structureNbt(build, dv))), litematic: print(gunzipSync(await litematic(build, dv, 'Tëst 1'))),
    lastMap: print(gunzipSync(await litematic(last, dv, 'last'))),
  };
}
const files = [{ name: 'a.nbt', bytes: new Uint8Array([1, 2, 3]) }, { name: 'é_row1.dat', bytes: new Uint8Array(70000).fill(7) }];
const spots = [[0, 0, 100, 2, 2, 91], [-65, 1000, -64, 1, 3, 384], [63, -64, 319, 1, 1, 1]].map((a) => { const g = guide(...a); return { in: a, fits: g.fits, highest: g.highest, spots: g.spots.map((s) => [s.row, s.column, ...s.x, ...s.z, ...s.file, ...s.middle].join(' ')) }; });
return { cases, zip: print(await zip(files)), guide: spots };
}

if (import.meta.main) {
  const all = await golden();
  fs.writeFileSync(new URL('golden.json', import.meta.url), JSON.stringify(all, null, 1));
  console.log(all.cases.length, 'cases written');
}
