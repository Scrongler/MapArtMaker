import { fileOnlyColors, fingerprint, makeBuild, MAP, mapColors, mapPart, partsLists, type Build, type BuildOptions, type Part } from './build.ts';
import { COLORS, dataVersion, resolveChanges, resolveChoices, resolveSupport, WATER, type Choices, type Spots, type Swaps, type Version } from './data.ts';
import { litematic, mapDat, mapDatName, structureNbt } from './export.ts';
import { adjust, type PixelImage } from './quantize.ts';
import { zip } from './zip.ts';

export type Format = 'litematic' | 'nbt' | 'dat';
export interface Job {
  image: PixelImage;
  version: Version;
  choices: Choices;
  banned: string[];
  support: string;
  swaps: Swaps;
  /** Only for the picture in full size. */
  spots?: Spots;
  brightness: number;
  contrast: number;
  saturation: number;
  options: BuildOptions;
}
export type Style = Pick<BuildOptions, 'dither' | 'match'>;
export type Request =
  | { type: 'build'; id: number; job: Job }
  | { type: 'compare'; id: number; job: Job; styles: Style[] }
  | { type: 'export'; id: number; format: Format; split: boolean; firstMap: number; name: string };
export interface Result {
  width: number;
  height: number;
  colors: Uint8Array;
  /** Missing when the colors cannot be made with blocks. */
  build?: Build;
  /** The fingerprint of the build. */
  print?: number;
  parts: { whole: Part[]; maps: Part[][] };
}
export type Reply =
  | ({ type: 'built'; id: number } & Result)
  | { type: 'compared'; id: number; index: number; width: number; height: number; colors: Uint8Array }
  | { type: 'file'; id: number; name: string; bytes: Uint8Array<ArrayBuffer> }
  | { type: 'error'; id: number; message: string };

let current: { result: Result; dataVersion: number } | undefined;

function run(job: Job): Result {
  const { image, version, options } = job;
  const blocks = resolveChoices(version, job.choices, job.banned);
  const { width, height } = image;
  if (options.stair === 'full') {
    const colors = Array.from({ length: COLORS }, (_, c) => c).filter((c) => c === WATER || blocks[c]);
    return { width, height, colors: fileOnlyColors(image, colors, { ...options, maxSteps: 0 }), parts: { whole: [], maps: [] } };
  }
  const support = resolveSupport(version, job.support, job.banned);
  const build = makeBuild(image, blocks.filter((b) => b !== undefined), support, options, resolveChanges(version, job.swaps, job.spots ?? new Map(), job.banned));
  return { width, height, colors: mapColors(build), build, print: fingerprint(build), parts: partsLists(build) };
}

async function save({ format, split, firstMap, name }: Request & { type: 'export' }) {
  if (!current) throw new Error('Choose a picture first.');
  const { result, dataVersion } = current;
  const { build, colors, width, height } = result;
  const columns = width / MAP, rows = height / MAP;
  const write = (b: Build, title: string) => (format === 'nbt' ? structureNbt(b, dataVersion) : litematic(b, dataVersion, title));

  if (format !== 'dat' && !build) throw new Error('These colors only work as map files. Choose another staircasing mode to save blocks.');
  if (format !== 'dat' && (!split || columns * rows === 1)) return { name: `${name}.${format}`, bytes: await write(build!, name) };

  const files = [];
  for (let row = 0; row < rows; row++) for (let column = 0; column < columns; column++) {
    if (format === 'dat') {
      const map = new Uint8Array(MAP * MAP);
      for (let z = 0; z < MAP; z++) {
        const at = (row * MAP + z) * width + column * MAP;
        map.set(colors.subarray(at, at + MAP), z * MAP);
      }
      files.push({ name: mapDatName(firstMap + files.length, dataVersion), bytes: await mapDat(map, dataVersion) });
    } else {
      const title = `${name}_row${row + 1}_col${column + 1}`;
      files.push({ name: `${title}.${format}`, bytes: await write(mapPart(build!, column, row), title) });
    }
  }
  return files.length === 1 ? files[0] : { name: `${name}_${format}.zip`, bytes: await zip(files) };
}

self.onmessage = async ({ data: msg }: MessageEvent<Request>) => {
  const reply = (r: Reply) => self.postMessage(r);
  try {
    if (msg.type !== 'export') adjust(msg.job.image, msg.job.brightness, msg.job.contrast, msg.job.saturation);
    if (msg.type === 'compare') {
      msg.styles.forEach((style, index) => {
        const { width, height, colors } = run({ ...msg.job, options: { ...msg.job.options, ...style } });
        reply({ type: 'compared', id: msg.id, index, width, height, colors });
      });
    } else if (msg.type === 'build') {
      current = undefined;
      const result = run(msg.job);
      current = { result, dataVersion: dataVersion(msg.job.version) };
      reply({ type: 'built', id: msg.id, ...result });
    } else {
      reply({ type: 'file', id: msg.id, ...(await save(msg)) });
    }
  } catch (e) {
    reply({ type: 'error', id: msg.id, message: e instanceof Error ? e.message : String(e) });
  }
};
