import { rgbOf } from './data.ts';

export interface PixelImage {
  width: number;
  height: number;
  /** Red, green, blue, alpha per pixel. */
  data: Uint8ClampedArray;
}

export type Stair = 'off' | 'classic' | 'valley' | 'full';
export type Match = 'oklab' | 'cielab' | 'rgb';
export interface QuantizeOptions {
  stair: Stair;
  match: Match;
  dither: string;
  /** 0 to 1. */
  strength: number;
  /** Most height steps between the lowest and highest colored block. */
  maxSteps: number;
}

type Vec3 = [number, number, number];
const LINEAR = Float64Array.from({ length: 256 }, (_, c) => (c / 255 <= 0.04045 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4));

function oklab(r: number, g: number, b: number): Vec3 {
  const R = LINEAR[r], G = LINEAR[g], B = LINEAR[b];
  const l = Math.cbrt(0.4122214708 * R + 0.5363325363 * G + 0.0514459929 * B);
  const m = Math.cbrt(0.2119034982 * R + 0.6806995451 * G + 0.1073969566 * B);
  const s = Math.cbrt(0.0883024619 * R + 0.2817188376 * G + 0.6299787005 * B);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

function cielab(r: number, g: number, b: number): Vec3 {
  const R = LINEAR[r], G = LINEAR[g], B = LINEAR[b];
  const f = (t: number) => (t > 216 / 24389 ? Math.cbrt(t) : ((24389 / 27) * t + 16) / 116);
  const x = f((0.4124564 * R + 0.3575761 * G + 0.1804375 * B) / 0.95047);
  const y = f(0.2126729 * R + 0.7151522 * G + 0.072175 * B);
  const z = f((0.0193339 * R + 0.119192 * G + 0.9503041 * B) / 1.08883);
  return [116 * y - 16, 500 * (x - y), 200 * (y - z)];
}

const SPACES: Record<Match, (r: number, g: number, b: number) => Vec3> = { oklab, cielab, rgb: (r, g, b) => [r, g, b] };

/** Error diffusion: [steps right, rows down, share of the error]. */
const DIFFUSION: Record<string, [number, number, number][]> = {
  floyd: [[1, 0, 7 / 16], [-1, 1, 3 / 16], [0, 1, 5 / 16], [1, 1, 1 / 16]],
  atkinson: [[1, 0, 1 / 8], [2, 0, 1 / 8], [-1, 1, 1 / 8], [0, 1, 1 / 8], [1, 1, 1 / 8], [0, 2, 1 / 8]],
  burkes: [[1, 0, 8 / 32], [2, 0, 4 / 32], [-2, 1, 2 / 32], [-1, 1, 4 / 32], [0, 1, 8 / 32], [1, 1, 4 / 32], [2, 1, 2 / 32]],
  sierra: [[1, 0, 2 / 4], [-1, 1, 1 / 4], [0, 1, 1 / 4]],
};
const ORDERED: Record<string, number[][]> = {
  bayer2: [[0, 2], [3, 1]],
  bayer4: [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]],
};
const ORDERED_SPREAD = 64; // how far, out of 255, ordered dithering may push a channel in total

/**
 * Picks a color and shade for every pixel. `colors` are base map colors.
 * Returns an index into `colors` per pixel (-1: empty) and the shade 0-3.
 * Only shades that the blocks can really make at that spot are considered, so the build never has to be corrected later.
 */
export function quantize(img: PixelImage, colors: number[], o: QuantizeOptions) {
  const { width, height, data } = img;
  const space = SPACES[o.match];
  const rgb = [0, 1, 2, 3].map((s) => colors.map((c) => rgbOf(c * 4 + s)));
  const targets = rgb.map((list) => Float64Array.from(list.flatMap(([r, g, b]) => space(r, g, b))));
  const kernel = DIFFUSION[o.dither];
  const ordered = ORDERED[o.dither];
  const error = kernel && new Float32Array(width * height * 3);

  const pick = new Int32Array(width * height).fill(-1);
  const shade = new Uint8Array(width * height);
  // Per column. Valley: steps in the current climb (+) or descent (-). Classic: current, lowest and highest level.
  const run = new Int32Array(width), low = new Int32Array(width), high = new Int32Array(width);

  const channel = (p: number, c: number, push: number) =>
    Math.max(0, Math.min(255, Math.round(data[p * 4 + c] + push + (error ? error[p * 3 + c] : 0))));

  for (let z = 0; z < height; z++) for (let x = 0; x < width; x++) {
    const p = z * width + x;
    if (data[p * 4 + 3] < 128) {
      run[x] = low[x] = high[x] = 0;
      continue;
    }
    const gapNorth = z > 0 && pick[p - width] < 0;
    let shades: number[];
    if (o.stair === 'full') shades = [0, 1, 2, 3];
    else if (gapNorth) shades = [2]; // higher than whatever lies below the gap, so the map always draws it lighter
    else if (o.stair === 'off') shades = [1];
    else {
      const up = o.stair === 'valley' ? run[x] < o.maxSteps : run[x] + 1 - low[x] <= o.maxSteps;
      const down = o.stair === 'valley' ? -run[x] < o.maxSteps : high[x] - run[x] + 1 <= o.maxSteps;
      shades = [1];
      if (up) shades.push(2);
      if (down) shades.push(0);
    }

    const push = ordered ? ((ordered[z % ordered.length][x % ordered.length] + 0.5) / ordered.length ** 2 - 0.5) * ORDERED_SPREAD * o.strength : 0;
    const r = channel(p, 0, push), g = channel(p, 1, push), b = channel(p, 2, push);
    const [t0, t1, t2] = space(r, g, b);
    let min = Infinity, best = 0, bestShade = 1;
    for (const s of shades) {
      const t = targets[s];
      for (let i = 0, k = 0; k < t.length; i++, k += 3) {
        const d = (t[k] - t0) ** 2 + (t[k + 1] - t1) ** 2 + (t[k + 2] - t2) ** 2;
        if (d < min) { min = d; best = i; bestShade = s; }
      }
    }
    pick[p] = best;
    shade[p] = bestShade;

    if (!gapNorth) {
      if (o.stair === 'valley') {
        if (bestShade === 2) run[x] = Math.max(run[x], 0) + 1;
        else if (bestShade === 0) run[x] = Math.min(run[x], 0) - 1;
      } else if (bestShade !== 1) {
        run[x] += bestShade - 1;
        low[x] = Math.min(low[x], run[x]);
        high[x] = Math.max(high[x], run[x]);
      }
    }

    if (kernel) {
      const got = rgb[bestShade][best];
      const miss = [(r - got[0]) * o.strength, (g - got[1]) * o.strength, (b - got[2]) * o.strength];
      for (const [dx, dz, share] of kernel) {
        const nx = x + dx, nz = z + dz;
        if (nx < 0 || nx >= width || nz >= height) continue;
        const q = (nz * width + nx) * 3;
        for (let c = 0; c < 3; c++) error[q + c] += miss[c] * share;
      }
    }
  }
  return { pick, shade };
}

/** Sliders from -100 to 100; 0 changes nothing. */
export function adjust(img: PixelImage, brightness: number, contrast: number, saturation: number): void {
  if (!brightness && !contrast && !saturation) return;
  const { data } = img;
  const c = 1 + contrast / 100, s = 1 + saturation / 100, lift = brightness * 1.28;
  for (let i = 0; i < data.length; i += 4) {
    const grey = 0.299 * data[i] + 0.587 * data[i + 1] + 0.114 * data[i + 2];
    for (let k = i; k < i + 3; k++) data[k] = (grey + (data[k] - grey) * s - 128) * c + 128 + lift;
  }
}
