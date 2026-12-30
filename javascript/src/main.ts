import './style.css';
import { version as APP_VERSION } from '../package.json';
import MapWorker from './worker.ts?worker&inline';
import { heightNote, MAP, progressColors, sameSections, SECTION, sectionParts, spotCounts, storage, topBlocks, type BuildOptions, type Part } from './build.ts';
import LIGHTS from './lights.json' with { type: 'json' };
import { addSwap, blocksOf, closest, COLORS, mergePresets, nameOf, packSpots, PRESETS, readSpots, resolveChoices, resolveSupport, rgbOf, swapRare, versionName, VERSIONS, WATER, type Choices, type Spots, type Swaps, type Version } from './data.ts';
import { guide } from './guide.ts';
import { applied, DOWNLOAD_MB, downloadTextures, icon, remembered, useDrawings, useTextures } from './icons.ts';
import { pack, unpack, type Packed } from './pack.ts';
import type { PixelImage } from './quantize.ts';
import { newestOnly } from './queue.ts';
import type { Format, Job, Reply, Request, Result, Style } from './worker.ts';

// The build would put a linked icon in a second file; the logo is already inside the page.
document.querySelector<HTMLLinkElement>('link[rel=icon]')!.href = document.querySelector<HTMLImageElement>('header img')!.src;

const MAX_MAPS = 256; // more than this can run a browser tab out of memory
const BIG_BUILD = 16;

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
$('app-version').textContent = `v${APP_VERSION}`;
const form = $<HTMLFormElement>('settings');
const field = (name: string) => form.elements.namedItem(name) as HTMLInputElement;
const presetSelect = $<HTMLSelectElement>('preset');
const scope = $<HTMLSelectElement>('scope');
const status = $('status'), errorBox = $('error'), hover = $('hover');
const original = $<HTMLCanvasElement>('original'), preview = $<HTMLCanvasElement>('preview');
const before = $<HTMLCanvasElement>('before'), beforeWhat = $<HTMLSelectElement>('before-what'), split = $<HTMLInputElement>('split'), tip = $('block-tip');
const view = $('view'), sheet = $('sheet');
const theme = $<HTMLSelectElement>('theme'), accent = $<HTMLSelectElement>('accent'), background = $<HTMLSelectElement>('background');
const saveButtons = [...document.querySelectorAll<HTMLButtonElement>('[data-format]')];

interface Preset { choices: Choices; banned: string[]; support: string }
interface Saved { form: Record<string, string | boolean>; choices: Choices; banned: string[]; swaps: Swaps; paint: { place?: string; spots: Record<string, number[]> }; have: Record<string, number>; ticked: string[]; finished: { build: number; sections: number[] }; place: string[]; presets: Record<string, Preset>; crop: { picture: string; x: number; y: number }; theme: string; accent: string; background: string }
interface Project extends Omit<Saved, 'presets' | 'crop' | 'theme' | 'accent' | 'background'> { app: string; center: { x: number; y: number }; picture: { name: string; data: string }; pixels?: Packed }
/** Everything a build is made from, for undo and redo. */
interface Step extends Pick<Saved, 'form' | 'choices' | 'banned' | 'swaps'> { paint: typeof paint; center: { x: number; y: number } }

let choices: Choices = {};
let banned: string[] = [];
let presets: Record<string, Preset> = {}, storedPresets = presets; // and as they were last stored
let ticked = new Set<string>();
let finished = new Set<number>(), finishedBuild = 0; // finished sections, and the fingerprint of the build they belong to
const earlier = new Map<number, Set<number>>(); // the finished sections of builds that Undo can bring back
let section = 0;
let sort: { by: 'name' | 'count' | 'stacks'; down: boolean } = { by: 'count', down: true };
let picture: { bitmap: ImageBitmap; name: string; file: File } | undefined;
let center = { x: 0.5, y: 0.5 }, cropOf = ''; // the middle of the crop, and the name and size of the picture it belongs to
let swaps: Swaps = {}, have: Record<string, number> = {}; // have: how many of each block the user already owns
const NO_SPOTS: Spots = new Map();
let paint: { place: string; spots: Spots } = { place: '', spots: NO_SPOTS }; // never changed, only replaced; place: which part of the picture was on the map
let fixed: { framing: string; image: PixelImage } | undefined; // the scaled picture out of a project, for as long as the picture stays put
let now: Step | undefined; // what the newest build is made from
const past: Step[] = [], future: Step[] = [];
let shown: { result: Result; tops?: ReturnType<typeof topBlocks>; step: Step; picture: typeof picture; place: string } | undefined;
let building = ''; // the place of the build that was asked for last
let kept = '', keptProgress = '', downloaded = false; // the swaps and paint, and the progress, that were last saved in a project or came out of one; and whether that was a download
let find = ''; // the block that is lit up on the map
let previewZoom = 1;
let lastBuild = 0, nextId = 1, timer = 0;

// ---- Worker ----

const worker = new MapWorker();
const send = (r: Request) => worker.postMessage(r);
const builds = newestOnly(send);
worker.onerror = (e) => showError(`The image worker stopped: ${e.message}`);
worker.onmessage = ({ data: r }: MessageEvent<Reply>) => {
  if (r.type === 'compared') return; // only the comparison's own worker sends these
  if (r.type === 'file') return save(new Blob([r.bytes]), r.name, exporting);
  builds.done(r.id);
  if (r.type === 'error') {
    if (r.id >= lastBuild) showError(r.message);
    if (r.id === lastBuild) clearResult();
    return;
  }
  if (r.id !== lastBuild) return; // older settings finished late
  const was = shown;
  shown = { result: r, tops: r.build && topBlocks(r.build), step: now!, picture, place: building };
  const undone = keepFinished(was);
  drawColors(preview, r);
  drawColors($<HTMLCanvasElement>('section-map'), r);
  sheet.style.setProperty('--shape', String(r.width / r.height));
  sheet.style.setProperty('--wall-block', `${100 / 7 / (r.width / MAP)}% ${100 / 7 / (r.height / MAP)}%`); // one map covers one block, as in the game
  listScopes();
  listTargets();
  showGuide();
  showHeight();
  saveButtons.forEach((b) => (b.disabled = !r.build && (b.dataset.format === 'litematic' || b.dataset.format === 'nbt')));
  status.textContent = r.build
    ? `Ready. ${r.build.size[0]} wide, ${r.build.size[1]} high, ${r.build.size[2]} long, with the extra north row.`
    : 'Ready. These colors can only be saved as a map file.';
  if (undone) status.textContent += ` ${undone === 1 ? '1 finished section has' : `${undone} finished sections have`} changed, so the tick is gone there.`;
  if (sectionsHidden()) status.textContent += ` ${HIDDEN}`;
  if (r.build && paint.spots.size && !spots().size) status.textContent += ` ${PAINT_HIDDEN}`;
};

const HIDDEN = 'The build changed, so your finished sections are hidden. Undo the change to get them back. Ticking a section now starts a new list.';
/** The finished sections belong to another build. They are kept, in case it comes back. */
const sectionsHidden = () => !!shown?.result.build && finished.size > 0 && shown.result.print !== finishedBuild;

const PAINT_HIDDEN = 'The picture sits differently on the map now, so your painted blocks are hidden. Undo the change to get them back.';

/** After painting or swapping, the finished sections that did not change stay finished, and Undo brings the others back. Returns how many lost their tick. */
function keepFinished(was: typeof shown): number {
  const old = was?.result.build, build = shown!.result.build, step = shown!.step, print = shown!.result.print!, before = finished;
  if (!build || print === finishedBuild) return 0;
  const rest = ({ form, choices, banned, center }: Step) => JSON.stringify([{ ...form, support: '' }, choices, banned, center]);
  const touched = () => was!.step.paint !== step.paint || JSON.stringify(was!.step.swaps) !== JSON.stringify(step.swaps);
  const follows = old && before.size && was!.picture === picture && was!.result.print === finishedBuild && touched() && rest(was!.step) === rest(step);
  const back = earlier.get(print);
  if (!follows && !back) return 0;
  const same = follows ? sameSections(old, build) : [];
  if (before.size) earlier.set(finishedBuild, before);
  if (earlier.size > STEPS) earlier.delete(earlier.keys().next().value!);
  finished = new Set([...[...before].filter((s) => same[s]), ...(back ?? [])]);
  finishedBuild = print;
  remember();
  return [...before].filter((s) => !finished.has(s)).length;
}

function showError(message: string) {
  errorBox.textContent = message;
  errorBox.hidden = false;
  status.textContent = '';
}

function clearResult() {
  shown = undefined;
  listTargets();
  preview.getContext('2d')!.clearRect(0, 0, preview.width, preview.height);
  listScopes();
  showGuide();
  showHeight();
}

function showHeight() {
  const high = shown?.result.build?.size[1], note = $('height-note');
  note.hidden = !high;
  if (!high) return;
  const { text, tall } = heightNote(high, field('stair').value);
  note.textContent = text;
  note.className = tall ? 'warning' : 'note';
}

// ---- Picture ----

const work = () => JSON.stringify([swaps, packSpots(paint.spots)]);
const progress = ({ have, ticked, finished }: Partial<Saved>) => JSON.stringify([have ?? {}, ticked ?? [], finished?.sections?.length ? finished : 0]);
const LOSE = 'Your painted blocks, swaps and collected ticks will be removed, and Undo cannot bring them back. To keep them, cancel and save the project first.\n\nOpen it anyway?';
const LOSE_PROJECT = 'The project replaces your painted blocks, swaps, collected ticks, finished sections and Have numbers, and Undo cannot bring them back. To keep them, cancel and save your own project first.\n\nOpen it anyway?';
const ARRIVED = 'Did your saved project arrive in your downloads? This page cannot see that. If it did not, cancel and save it again.\n\nOpen it anyway?';
/** Asks before work that is in no project gets lost. A project also replaces the progress; another picture only takes the ticks. */
function mayLose(project?: Project) {
  const done = progress(settings()), blocks = work();
  const free = project ? [progress({}), progress(project)].includes(done) : !ticked.size;
  if (blocks === '[{},{}]' && free) return true;
  const saved = ['[{},{}]', kept].includes(blocks) && (free || done === keptProgress);
  return (saved && !downloaded) || confirm(saved ? ARRIVED : project ? LOSE_PROJECT : LOSE);
}

async function load(file: File | undefined, asked = false): Promise<void> {
  if (!file) return;
  if (/\.json$/i.test(file.name)) return openProject(file);
  if (/\.jar$/i.test(file.name)) return loadTextures(file);
  errorBox.hidden = true;
  try {
    const bitmap = await createImageBitmap(file); // GIF: first frame
    const opened = `${file.name} ${file.size}`;
    if (opened !== cropOf && !asked && !mayLose()) return bitmap.close();
    picture?.bitmap.close();
    const name = file.name.replace(/\.[^.]*$/, '').replace(/[^\p{L}\p{N} _-]/gu, '').trim() || 'map-art';
    picture = { bitmap, name, file };
    undithers = '';
    $<HTMLButtonElement>('project-save').disabled = false;
    $('examples').hidden = true;
    compareBox.hidden = false;
    if (opened !== cropOf) { // the same picture keeps its crop, paint, swaps and ticks
      [swaps, paint, fixed, now] = [{}, { place: '', spots: NO_SPOTS }, undefined, undefined];
      ticked = new Set();
      past.length = future.length = 0;
      earlier.clear();
      showSteps();
      center = { x: 0.5, y: 0.5 };
      field('zoom').value = '1';
    }
    cropOf = opened;
    showTab('pictures');
    changed();
  } catch {
    showError(`"${file.name}" could not be opened as a picture. Use a PNG, JPG, WEBP or GIF file.`);
  }
}

/** The part of the picture that Crop keeps, for the shape of the canvas. */
function cropArea({ width, height }: ImageBitmap, shape: number) {
  const zoom = Number(field('zoom').value);
  const w = Math.min(width, height * shape) / zoom, h = w / shape;
  const clamp = (v: number, half: number) => Math.max(half, Math.min(1 - half, v));
  center = { x: clamp(center.x, w / width / 2), y: clamp(center.y, h / height / 2) };
  return { x: center.x * width - w / 2, y: center.y * height - h / 2, w, h };
}

function drawPicture(canvas: HTMLCanvasElement, bitmap: ImageBitmap) {
  const { width, height } = canvas;
  const g = canvas.getContext('2d')!;
  const fit = field('fit').value;
  let [x, y, w, h] = [0, 0, width, height];
  if (fit === 'pad') {
    const scale = Math.min(width / bitmap.width, height / bitmap.height);
    [w, h] = [Math.max(1, Math.round(bitmap.width * scale)), Math.max(1, Math.round(bitmap.height * scale))];
    [x, y] = [Math.floor((width - w) / 2), Math.floor((height - h) / 2)];
    g.fillStyle = field('padColor').value;
    g.fillRect(0, 0, width, height);
  }
  g.clearRect(x, y, w, h);
  if (field('fill').value === 'color') {
    g.fillStyle = field('fillColor').value;
    g.fillRect(x, y, w, h);
  }
  g.imageSmoothingQuality = 'high';
  const from = fit === 'crop' ? cropArea(bitmap, number('columns') / number('rows')) : { x: 0, y: 0, w: bitmap.width, h: bitmap.height };
  g.drawImage(bitmap, from.x, from.y, from.w, from.h, x, y, w, h);
  return g;
}

// ---- Settings ----

const number = (name: string) => {
  const el = field(name);
  const v = el.valueAsNumber;
  return Number.isFinite(v) ? Math.round(Math.max(Number(el.min), Math.min(Number(el.max), v))) : Number(el.defaultValue);
};
const version = () => field('version').value as Version;

/** Which part of the picture is on the map. Painted spots belong to one place. */
const place = () => JSON.stringify([number('columns'), number('rows'), field('fit').value, ...(field('fit').value === 'crop' ? [field('zoom').value, center.x.toFixed(6), center.y.toFixed(6)] : [])]);
/** Everything that goes into scaling the picture. */
const framing = () => JSON.stringify([place(), ...['padColor', 'fill', 'fillColor'].map((name) => field(name).value)]);
const spots = () => (paint.place === place() ? paint.spots : NO_SPOTS);

/** The switches that only change how the map is shown. */
const VIEW = ['mapGrid', 'chunkGrid', 'wall'];
function showView() {
  const columns = number('columns'), rows = number('rows');
  for (const [id, on, across, down] of [
    ['map-lines', field('mapGrid').checked, columns, rows],
    ['chunk-lines', field('chunkGrid').checked, columns * 8, rows * 8],
  ] as const) {
    $(id).hidden = !on;
    $(id).style.backgroundSize = `${100 / across}% ${100 / down}%`;
  }
  view.classList.toggle('on-wall', field('wall').checked);
}

/** Call after any change: updates what is visible now and rebuilds once things settle. */
function changed() {
  for (const el of form.querySelectorAll<HTMLElement>('[data-when]')) {
    const [name, values] = el.dataset.when!.split('=');
    el.hidden = !values.split(',').includes(field(name).value);
  }
  const columns = number('columns'), rows = number('rows'), maps = columns * rows;
  $('crop-hint').textContent = field('fit').value === 'crop' ? 'drag to move, scroll to zoom' : '';
  showView();
  const warning = $('size-warning');
  warning.hidden = maps <= BIG_BUILD;
  warning.textContent = `${maps} maps is a very large build: at least ${(maps * MAP * MAP).toLocaleString('en')} blocks. It can also take a while to preview.`;
  styleButtons.forEach((b, i) => (b.ariaPressed = String(field('dither').value === STYLES[i].dither && field('match').value === STYLES[i].match)));

  remember();
  if (!picture) return;
  const long = Math.max(columns, rows);
  original.width = Math.max(1, Math.round((512 * columns) / long));
  original.height = Math.max(1, Math.round((512 * rows) / long));
  drawPicture(original, picture.bitmap);
  // A finger that moves up or down scrolls the page, unless the crop can move that way.
  original.style.touchAction = field('fit').value === 'crop' && cropArea(picture.bitmap, columns / rows).h < picture.bitmap.height ? 'none' : 'pan-y';
  if (beforeWhat.value === 'original') drawBefore(); // the other one takes long, so it waits until things settle
  errorBox.hidden = true;
  status.textContent = 'Working…';
  saveButtons.forEach((b) => (b.disabled = true));
  clearTimeout(timer);
  lastBuild = nextId++; // anything still running is out of date
  builds.skip();
  timer = window.setTimeout(rebuild, 150);
}

function rebuild() {
  record();
  building = place();
  compare();
  const columns = number('columns'), rows = number('rows');
  if (columns * rows > MAX_MAPS) {
    clearResult();
    return showError(`${columns} × ${rows} is ${columns * rows} maps. This app can make up to ${MAX_MAPS} at once, so split the picture into parts.`);
  }
  builds.ask({ type: 'build', id: lastBuild, job: { ...makeJob(columns * MAP, rows * MAP), spots: spots() } });
  if (beforeWhat.value === 'none') drawBefore();
}

const undithered = styleWorker((_, r) => (r ? drawColors(before, r) : (before.width = MAP)));
let undithers = '';
function drawBefore() {
  if (!picture) return;
  if (beforeWhat.value === 'original') {
    [before.width, before.height] = [original.width, original.height];
    before.getContext('2d')!.drawImage(original, 0, 0);
    undithers = '';
    return;
  }
  // Dithering and its strength don't change this picture, so it stays while their settings move.
  const { form: all, choices, banned } = settings();
  const wanted = JSON.stringify([{ ...all, dither: '', strength: '' }, choices, banned, swaps, center]);
  if (wanted === undithers) return;
  undithers = wanted;
  undithered(makeJob(number('columns') * MAP, number('rows') * MAP), [{ dither: 'none', match: field('match').value as Style['match'] }]);
}
beforeWhat.onchange = () => {
  if (split.value === '0') { split.value = '50'; split.dispatchEvent(new Event('input')); }
  if (number('columns') * number('rows') <= MAX_MAPS) drawBefore();
};

// How the game would light the map: only laid over the preview, so nothing is built again and no file changes.
const light = $<HTMLSelectElement>('light');
light.append(...LIGHTS.map((l, i) => new Option(l.name, String(i))));
light.onchange = () => {
  const { map, wall, note } = LIGHTS[Number(light.value)];
  sheet.style.setProperty('--light', map);
  sheet.style.setProperty('--wall-light', wall);
  $('light-note').textContent = note;
  $('light-note').hidden = !note;
};

/** The picture at the given size, with all current settings. */
function makeJob(across: number, down: number): Job {
  const canvas = document.createElement('canvas');
  canvas.width = across;
  canvas.height = down;
  const image = fixed?.framing === framing() && fixed.image.width === across && fixed.image.height === down
    ? fixed.image
    : drawPicture(canvas, picture!.bitmap).getImageData(0, 0, canvas.width, canvas.height);
  const { data, width, height } = image;
  const options: BuildOptions = {
    stair: field('stair').value as BuildOptions['stair'],
    match: field('match').value as BuildOptions['match'],
    under: field('under').value as BuildOptions['under'],
    dither: field('dither').value,
    strength: number('strength') / 100,
    maxHeight: number('maxHeight'),
  };
  return {
    image: { data, width, height }, version: version(), choices, banned, support: field('support').value, swaps, options,
    brightness: number('brightness'), contrast: number('contrast'), saturation: number('saturation'),
  };
}

const placeInputs = [...$('place').querySelectorAll('input')];
function settings() {
  const values: Saved['form'] = {};
  for (const el of form.querySelectorAll<HTMLInputElement>('[name]')) values[el.name] = el.type === 'checkbox' ? el.checked : el.value;
  return { form: values, choices, banned, swaps, paint: { place: paint.place, spots: packSpots(paint.spots) }, have, ticked: [...ticked], finished: { build: finishedBuild, sections: [...finished] }, place: placeInputs.map((el) => el.value) };
}

const STORE = 'map-art-generator';
/** Takes over presets that another tab has stored meanwhile. */
function syncPresets() {
  const stored = readPresets(JSON.parse(localStorage.getItem(STORE) ?? 'null')?.presets);
  if (!stored) return;
  const was = JSON.stringify(presets);
  storedPresets = presets = mergePresets(storedPresets, presets, stored);
  if (JSON.stringify(presets) !== was) listPresets(presetSelect.value);
}
addEventListener('storage', (e) => { if (e.key === STORE) syncPresets(); });
function remember() {
  try {
    syncPresets();
  } catch { /* unreadable: it is replaced below */ }
  try {
    localStorage.setItem(STORE, JSON.stringify({ ...settings(), presets, crop: { picture: cropOf, ...center }, theme: theme.value, accent: accent.value, background: background.value } satisfies Saved));
    storedPresets = presets;
  } catch { /* private windows may not allow saving; the app still works */ }
}

function restore() {
  let saved: Partial<Saved> = {};
  try {
    saved = JSON.parse(localStorage.getItem(STORE) ?? '{}') ?? {};
  } catch { /* unreadable: start fresh */ }
  storedPresets = presets = readPresets(saved.presets) ?? {};
  const { picture: name, x, y } = saved.crop ?? {};
  if (typeof name === 'string' && Number.isFinite(x) && Number.isFinite(y)) [cropOf, center] = [name, { x: x!, y: y! }];
  for (const [el, value] of [[theme, saved.theme], [accent, saved.accent], [background, saved.background]] as const) {
    el.value = value ?? '';
    if (!el.value) el.selectedIndex = 0;
  }
  showLook();
  applySettings(saved);
}

/** Puts stored settings back, ignoring anything this version does not know. */
function applySettings(saved: Partial<Saved>) {
  if (saved.form?.version && VERSIONS.includes(saved.form.version as Version)) field('version').value = saved.form.version as string;
  banned = []; // the old never-use list must not reject the support block being restored
  fillSupport();
  for (const [name, value] of Object.entries(saved.form ?? {})) {
    const el = field(name);
    if (!el || name === 'version') continue;
    if (typeof value === 'boolean') el.checked = value;
    else {
      el.value = value;
      if (el.tagName === 'SELECT' && !el.value) (el as unknown as HTMLSelectElement).selectedIndex = 0;
    }
  }
  const pairs = (all: unknown, ok: (v: unknown) => boolean) => Object.fromEntries(Object.entries(all ?? {}).filter(([, v]) => ok(v)));
  if (saved.swaps) swaps = pairs(saved.swaps, (id) => typeof id === 'string');
  if (saved.paint) paint = { place: String(saved.paint.place), spots: readSpots(saved.paint.spots) };
  if (saved.have) have = pairs(saved.have, (n) => Number.isInteger(n) && (n as number) > 0);
  if (Array.isArray(saved.ticked)) ticked = new Set(saved.ticked.filter((id) => typeof id === 'string'));
  if (Array.isArray(saved.finished?.sections)) {
    finished = new Set(saved.finished.sections.filter((n) => Number.isInteger(n) && n >= 0));
    finishedBuild = saved.finished.build;
  }
  if (Array.isArray(saved.place)) placeInputs.forEach((el, i) => (el.value = String(saved.place![i] ?? el.defaultValue)));
  const now = readPreset({ choices: saved.choices ?? {}, banned: saved.banned ?? [], support: field('support').value });
  if (now) ({ choices, banned } = now);
}

// ---- Undo and redo ----

const STEPS = 100;
function step(): Step {
  const { form, choices, banned } = settings();
  for (const name of [...VIEW, 'split', 'firstMap']) delete form[name]; // these change no block
  return { form, choices: { ...choices }, banned: [...banned], swaps, paint, center: { ...center } };
}
/** Notes the newest settings as a step, unless nothing changed. A drag is one step, because it only settles once. */
function record() {
  const next = step(), rest = ({ paint, ...rest }: Step) => JSON.stringify(rest);
  if (now && now.paint === next.paint && rest(now) === rest(next)) return;
  if (now) {
    past.push(now);
    if (past.length > STEPS) past.shift();
    future.length = 0;
  }
  now = next;
  showSteps();
}
function showSteps() {
  $<HTMLButtonElement>('undo').disabled = !past.length;
  $<HTMLButtonElement>('redo').disabled = !future.length;
}
function travel(from: Step[], to: Step[]) {
  if (!picture || !now) return;
  record(); // the last change may not have settled yet
  const next = from.pop();
  if (!next) return;
  to.push(now);
  now = next;
  ({ swaps, paint } = next);
  center = { ...next.center };
  applySettings({ form: next.form, choices: next.choices, banned: next.banned });
  listPresets();
  blocksChanged();
  showSteps();
}
$('undo').onclick = () => travel(past, future);
$('redo').onclick = () => travel(future, past);
addEventListener('keydown', (e) => {
  const key = e.key.toLowerCase();
  if (!(e.ctrlKey || e.metaKey) || e.altKey || (key !== 'z' && key !== 'y')) return;
  if ((e.target as HTMLElement).closest?.('input:not([type=range], [type=checkbox], [type=radio], [type=color], [type=file])')) return; // it undoes its own typing
  e.preventDefault();
  if (key === 'y' || e.shiftKey) travel(future, past);
  else travel(past, future);
});

// ---- Compare settings ----

const STYLES: Style[] = [
  { dither: 'floyd', match: 'oklab' }, { dither: 'atkinson', match: 'oklab' }, { dither: 'bayer4', match: 'oklab' },
  { dither: 'none', match: 'oklab' }, { dither: 'floyd', match: 'cielab' }, { dither: 'floyd', match: 'rgb' },
];
const compareBox = $<HTMLDetailsElement>('compare');
const styleButtons = STYLES.map((style) => {
  const button = document.createElement('button');
  button.type = 'button';
  const label = (['dither', 'match'] as const).map((name) => form.querySelector(`[name=${name}] [value=${style[name]}]`)!.textContent).join(', ');
  button.append(document.createElement('canvas'), label);
  button.onclick = () => {
    field('dither').value = style.dither;
    field('match').value = style.match;
    changed();
  };
  return button;
});
$('styles').append(...styleButtons);
compareBox.ontoggle = compare;

const compareStyles = styleWorker((index, r) => {
  if (r) drawColors(styleButtons[index].querySelector('canvas')!, r);
  else for (const b of styleButtons) b.querySelector('canvas')!.width = MAP; // clears it; the build shows the reason
});
/** Draws the picture in every style, never bigger than one map, so it stays quick for any map size. */
function compare() {
  if (!compareBox.open || !picture) return;
  const columns = number('columns'), rows = number('rows'), scale = MAP / Math.max(columns, rows);
  $('compare-note').hidden = columns * rows === 1;
  compareStyles(makeJob(Math.max(1, Math.round(columns * scale)), Math.max(1, Math.round(rows * scale))), STYLES);
}

/** Makes a picture in several styles, in a worker of its own so it never waits for a big build. Only the newest call is shown; without a picture it failed. */
function styleWorker(show: (index: number, r?: Reply & { type: 'compared' }) => void) {
  let worker: Worker | undefined, last = 0;
  const jobs = newestOnly((r: Request & { type: 'compare' }) => worker!.postMessage(r));
  return (job: Job, styles: Style[]) => {
    if (!worker) {
      worker = new MapWorker();
      worker.onmessage = ({ data: r }: MessageEvent<Reply>) => {
        if (r.type !== 'compared' || r.index === styles.length - 1) jobs.done(r.id); // every call has the same number of styles
        if (r.id === last) show(r.type === 'compared' ? r.index : 0, r.type === 'compared' ? r : undefined);
      };
    }
    jobs.ask({ type: 'compare', id: ++last, styles, job });
  };
}

// ---- Block selection ----

function fillSupport() {
  const select = field('support') as unknown as HTMLSelectElement;
  const before = select.value || 'cobblestone';
  const usable = blocksOf(version()).filter((b) => b.kind === 0 && !banned.includes(b.id));
  select.replaceChildren(...usable.map((b) => new Option(nameOf(b.id), b.id)));
  select.value = resolveSupport(version(), before, banned).id;
}

function showPalette() {
  const v = version();
  const chosen = resolveChoices(v, choices, banned);
  const byColor: Record<number, ReturnType<typeof blocksOf>> = {};
  for (const b of blocksOf(v)) (byColor[b.color] ??= []).push(b);
  const rows = [];
  for (let c = 1; c < COLORS; c++) {
    const row = document.createElement('div');
    row.className = 'color';
    row.role = 'radiogroup';
    row.ariaLabel = `Map color ${c}`;
    const shades = document.createElement('span');
    shades.className = 'shades';
    shades.style.background = `linear-gradient(rgb(${rgbOf(c * 4)}) 33%, rgb(${rgbOf(c * 4 + 1)}) 33% 66%, rgb(${rgbOf(c * 4 + 2)}) 66%)`;
    row.append(shades);
    if (c === WATER) {
      row.append('Water is left out: it flows away.');
      row.classList.add('note');
    } else {
      row.append(option(c, '', 'Off: do not use this color', !chosen[c], false));
      for (const b of byColor[c] ?? []) row.append(option(c, b.id, nameOf(b.id), chosen[c] === b, banned.includes(b.id)));
    }
    rows.push(row);
  }
  $('palette').replaceChildren(...rows);
  $('block-names').replaceChildren(...blocksOf(v).filter((b) => !banned.includes(b.id)).map((b) => new Option(nameOf(b.id))));
  $('banned').replaceChildren(
    ...banned.map((id) => {
      const item = document.createElement('li'), button = document.createElement('button');
      button.type = 'button';
      button.textContent = `${nameOf(id)} ×`;
      button.ariaLabel = `Allow ${nameOf(id)} again`;
      button.onclick = () => { banned = banned.filter((b) => b !== id); blocksChanged(); };
      item.append(button);
      return item;
    }),
  );
  search();
}

function option(color: number, id: string, name: string, checked: boolean, off: boolean) {
  const label = document.createElement('label'), input = document.createElement('input');
  Object.assign(input, { type: 'radio', name: `color${color}`, value: id, checked, disabled: off, ariaLabel: name });
  label.dataset.tip = off ? `${name} (never used)` : name;
  label.dataset.name = name.toLowerCase();
  label.className = off ? 'banned' : id ? '' : 'none';
  if (id) label.style.backgroundImage = `url(${icon(id, color)})`;
  label.append(input);
  return label;
}

function search() {
  const words = $<HTMLInputElement>('search').value.trim().toLowerCase();
  for (const row of $('palette').children as HTMLCollectionOf<HTMLElement>) {
    let any = !words;
    for (const label of row.querySelectorAll('label')) {
      label.hidden = !!words && !!label.style.backgroundImage && !label.dataset.name!.includes(words);
      any ||= !label.hidden && !!label.style.backgroundImage;
    }
    row.hidden = !any;
  }
}

function blocksChanged() {
  fillSupport();
  showPalette();
  listTargets();
  changed();
}

/** Checks a preset from a file or from storage before anything uses it. */
function readPreset(p: unknown): Preset | undefined {
  const { choices, banned, support } = (p ?? {}) as Partial<Preset>;
  if (!choices || typeof choices !== 'object' || !Array.isArray(banned) || typeof support !== 'string') return;
  const known = new Set(VERSIONS.flatMap((v) => blocksOf(v).map((b) => b.id)));
  return {
    choices: Object.fromEntries(Object.entries(choices).filter(([c, id]) => Number(c) > 0 && Number(c) < COLORS && (id === null || known.has(id)))),
    banned: banned.filter((id) => known.has(id)),
    support,
  };
}

function readPresets(all: unknown): Record<string, Preset> | undefined {
  if (!all || typeof all !== 'object') return;
  return Object.fromEntries(Object.entries(all).flatMap(([name, p]) => { const clean = readPreset(p); return clean ? [[name, clean]] : []; }));
}

function listPresets(selected = '') {
  if (selected.startsWith('own:') && !presets[selected.slice(4)]) selected = ''; // deleted in another tab
  const own = document.createElement('optgroup');
  own.label = 'Saved by you';
  own.append(...Object.keys(presets).map((n) => new Option(n, `own:${n}`)));
  presetSelect.replaceChildren(new Option('Custom', ''), ...Object.keys(PRESETS).map((n) => new Option(n)), ...(own.children.length ? [own] : []));
  presetSelect.value = selected;
  $<HTMLButtonElement>('preset-delete').disabled = !selected.startsWith('own:');
}

presetSelect.onchange = () => {
  const name = presetSelect.value;
  if (name.startsWith('own:')) {
    const p = presets[name.slice(4)];
    choices = { ...p.choices };
    banned = [...p.banned];
    fillSupport();
    field('support').value = resolveSupport(version(), p.support, banned).id;
  } else if (name) {
    choices = PRESETS[name].choices(version());
    field('support').value = resolveSupport(version(), PRESETS[name].support ?? 'cobblestone', banned).id;
  }
  listPresets(name);
  blocksChanged();
};
const currentPreset = (): Preset => ({ choices: { ...choices }, banned: [...banned], support: field('support').value });
$<HTMLFormElement>('preset-form').onsubmit = (e) => {
  e.preventDefault();
  const input = $<HTMLInputElement>('preset-name'), name = input.value.trim();
  if (!name) return;
  presets = { ...presets, [name]: currentPreset() };
  input.value = '';
  listPresets(`own:${name}`);
  remember();
};
$('preset-delete').onclick = () => {
  const name = presetSelect.value.slice(4);
  if (!confirm(`Delete the preset "${name}"? Undo cannot bring it back.`)) return;
  const { [name]: _, ...rest } = presets;
  presets = rest;
  listPresets();
  remember();
};
$('preset-export').onclick = () => {
  const name = presetSelect.value.replace(/^own:/, '') || 'blocks';
  save(new Blob([JSON.stringify({ name, ...currentPreset() }, null, 2)]), `${name.replace(/[^\p{L}\p{N} _-]/gu, '')}.json`);
};
$<HTMLInputElement>('preset-import').onchange = async (e) => {
  const input = e.target as HTMLInputElement, file = input.files?.[0];
  input.value = '';
  if (!file) return;
  let data: { name?: unknown } | undefined;
  try {
    data = JSON.parse(await file.text());
  } catch { /* handled below */ }
  const preset = readPreset(data);
  if (!preset) return showError(`"${file.name}" is not a preset saved by this app.`);
  const name = String(data!.name || file.name.replace(/\.json$/, '')).slice(0, 40);
  presets = { ...presets, [name]: preset };
  listPresets(`own:${name}`);
  presetSelect.dispatchEvent(new Event('change'));
};

$('palette').onchange = (e) => {
  const { name, value } = e.target as HTMLInputElement;
  choices[Number(name.slice(5))] = value || null;
  listPresets();
  changed();
};
/** How many of a block this map needs, for its tooltip. */
function needed(id?: string) {
  const parts = id && shown?.result.build ? shown.result.parts.whole : undefined, part = parts?.find((p) => p.id === id);
  if (!parts) return '';
  if (!part) return '\nNot used in this map';
  return `\n${part.count} needed${part.count > part.stack ? ` (${amount(part.count, part.stack)})` : ''}`;
}
for (const area of ['palette', 'section-view']) for (const event of ['pointerover', 'focusin']) $(area).addEventListener(event, (e) => {
  const block = (e.target as HTMLElement).closest<HTMLElement>('[data-tip]');
  tip.hidden = !block;
  if (!block) return;
  tip.textContent = block.dataset.tip! + needed(block.querySelector('input')?.value);
  const box = block.getBoundingClientRect(), below = box.bottom + 6;
  tip.style.left = `${Math.min(box.left, document.documentElement.clientWidth - tip.offsetWidth - 8)}px`;
  tip.style.top = `${below + tip.offsetHeight > innerHeight ? box.top - tip.offsetHeight - 6 : below}px`;
});
for (const area of ['palette', 'section-view']) for (const event of ['pointerleave', 'focusout']) $(area).addEventListener(event, () => (tip.hidden = true));
addEventListener('scroll', () => (tip.hidden = true), true); // true: also when only the block list scrolls
$('search').oninput = search;
$<HTMLFormElement>('ban-form').onsubmit = (e) => {
  e.preventDefault();
  const input = $<HTMLInputElement>('ban'), wanted = input.value.trim().toLowerCase();
  const block = blocksOf(version()).find((b) => nameOf(b.id).toLowerCase() === wanted || b.id === wanted);
  if (!block) return showError(`There is no block called "${input.value}" in the list for ${version()}.`);
  input.value = '';
  if (!banned.includes(block.id)) banned.push(block.id);
  listPresets();
  blocksChanged();
};

/** Every block of every version once, newest version last so that it wins. */
const everyBlock = () => [...new Map(VERSIONS.toReversed().flatMap((v) => blocksOf(v).map((b) => [b.id, b]))).values()];

async function loadTextures(file: File) {
  errorBox.hidden = true;
  status.textContent = 'Reading textures…';
  try {
    const count = await useTextures(file, everyBlock());
    status.textContent = count ? `Using ${count} real textures from ${file.name}.` : ''; // 0: a newer choice is showing already
    $('block-name').textContent = ''; // may still say that only drawings are shown
  } catch {
    showError(`"${file.name}" is not a Minecraft game file with block textures. Pick the .jar from a version folder.`);
  }
  showPalette();
  listParts();
  showSection();
}
$('textures-size').textContent = DOWNLOAD_MB.toFixed(1);
if (!remembered) downloadTextures(everyBlock()).then((count) => {
  if (!count) return;
  showPalette();
  listParts();
  showSection();
}).catch(() => {
  if (!applied) $('block-name').textContent = 'The real block textures could not be loaded, so you see drawings. Reload the page with internet to try again.';
});
$<HTMLInputElement>('textures').onchange = (e) => {
  const input = e.target as HTMLInputElement, file = input.files?.[0];
  input.value = '';
  if (file) loadTextures(file);
};
$('drawings').onclick = () => {
  useDrawings();
  showPalette();
  listParts();
  showSection();
};

// ---- Preview and materials ----

function drawColors(canvas: HTMLCanvasElement, { width, height, colors }: Pick<Result, 'width' | 'height' | 'colors'>) {
  canvas.width = width;
  canvas.height = height;
  const image = new ImageData(width, height);
  const pixels = new Uint32Array(image.data.buffer);
  const table = Array.from({ length: COLORS * 4 }, (_, c) => {
    const [r, g, b] = rgbOf(c);
    return c < 4 ? 0 : ((255 << 24) | (b << 16) | (g << 8) | r) >>> 0;
  });
  colors.forEach((c, i) => (pixels[i] = table[c]));
  canvas.getContext('2d')!.putImageData(image, 0, 0);
}

function setPreviewZoom(zoom: number) {
  previewZoom = Math.max(1, Math.min(16, zoom));
  const [x, y] = [(view.scrollLeft + view.clientWidth / 2) / sheet.clientWidth, (view.scrollTop + view.clientHeight / 2) / sheet.clientHeight];
  sheet.style.setProperty('--zoom', String(previewZoom));
  view.scrollLeft = x * sheet.clientWidth - view.clientWidth / 2;
  view.scrollTop = y * sheet.clientHeight - view.clientHeight / 2;
}
$('zoom-in').onclick = () => setPreviewZoom(previewZoom * 1.5);
$('zoom-out').onclick = () => setPreviewZoom(previewZoom / 1.5);

split.oninput = () => sheet.style.setProperty('--split', `${split.value}%`);
split.addEventListener('pointerdown', (e) => e.stopPropagation()); // or the map would move along

function listScopes() {
  const maps = shown?.result.parts.maps ?? [], before = scope.value;
  const columns = (shown?.result.width ?? MAP) / MAP;
  scope.replaceChildren(new Option('Whole build', 'whole'));
  if (maps.length > 1) {
    scope.append(new Option('Most needed for any one map', 'most'));
    scope.append(...maps.map((_, i) => new Option(`Map row ${Math.floor(i / columns) + 1}, column ${(i % columns) + 1}`, String(i))));
  }
  scope.value = before;
  if (!scope.value) scope.value = 'whole';
  listParts();
  listSwaps();
  drawFind();
}
scope.onchange = listParts;
$('parts-search').oninput = listParts;

function amount(count: number, stack: number): string {
  const stacks = Math.floor(count / stack), rest = count % stack;
  return [stacks && `${stacks} × ${stack}`, rest].filter(Boolean).join(' + ');
}

/** Lights up every spot of one block on the map and darkens the rest. */
function drawFind() {
  const { result, tops } = shown ?? {}, build = result?.build, canvas = $<HTMLCanvasElement>('find');
  if (!build?.palette.some((b) => b.id === find)) find = '';
  canvas.hidden = !find;
  for (const b of document.querySelectorAll<HTMLButtonElement>('.find')) b.ariaPressed = String(b.value === find);
  if (find) {
    const { width, height, colors } = result!, image = new ImageData(width, height), pixels = new Uint32Array(image.data.buffer);
    [canvas.width, canvas.height] = [width, height];
    colors.forEach((c, i) => (pixels[i] = !c ? 0 : build!.palette[tops!.block[i + width]].id === find ? 0xff4ae9ff : 0xb0000000)); // yellow, so dark blocks show too
    canvas.getContext('2d')!.putImageData(image, 0, 0);
  }
  drawProgress();
}

/** The whole map with only the ticked blocks, whatever the list shows. While a block is lit up, that instead: this picture stays in sight. */
function drawProgress() {
  const { result, tops } = shown ?? {};
  $('progress-box').hidden = !tops;
  if (!result || !tops) return;
  const canvas = $<HTMLCanvasElement>('progress');
  canvas.hidden = !find && !result.parts.whole.some((p) => ticked.has(p.id)); // nothing to see yet
  drawColors(canvas, find ? result : { ...result, colors: progressColors(result.build!, result.colors, tops.block, ticked) });
  if (find) canvas.getContext('2d')!.drawImage($<HTMLCanvasElement>('find'), 0, 0);
  $('progress-title').textContent = find ? nameOf(find) : 'Progress';
  $('progress-note').textContent = !find ? 'Tick a block to fill it in, or click its picture to find it.'
    : spotCounts(result.build!, tops.block).has(find) ? 'in yellow, also on the big map.'
    : 'is only in the north row or under other blocks.';
  canvas.style.width = `min(100%, 38vh * ${result.width / result.height})`;
}

/** What is still to be collected. Ticked means that all of it is there. */
const missing = (p: Part) => (ticked.has(p.id) ? 0 : Math.max(0, p.count - (have[p.id] ?? 0)));
const anyHave = () => listed.some((p) => have[p.id]);

function listParts() {
  const lists = shown?.result.parts ?? { whole: [], maps: [] };
  let parts: Part[];
  if (scope.value === 'whole') parts = lists.whole;
  else if (scope.value === 'most') {
    const most = new Map<string, Part>();
    for (const p of lists.maps.flat()) if (p.count > (most.get(p.id)?.count ?? 0)) most.set(p.id, p);
    parts = [...most.values()].sort((a, b) => b.count - a.count);
  } else parts = lists.maps[Number(scope.value)];

  const words = $<HTMLInputElement>('parts-search').value.trim().toLowerCase();
  const order = (a: Part, b: Part) =>
    sort.by === 'name' ? nameOf(a.id).localeCompare(nameOf(b.id)) : sort.by === 'count' ? a.count - b.count : a.count / a.stack - b.count / b.stack;
  parts = parts.toSorted((a, b) => (sort.down ? order(b, a) : order(a, b)));
  listed = parts;
  for (const id of ['parts-copy', 'parts-txt', 'parts-csv', 'parts-untick']) $<HTMLButtonElement>(id).disabled = !parts.length;

  $('parts').replaceChildren(
    ...parts.filter((p) => nameOf(p.id).toLowerCase().includes(words)).map((part) => {
      const { id, color, count, stack } = part;
      const row = document.createElement('tr'), name = document.createElement('th'), image = document.createElement('img');
      const tick = document.createElement('input'), text = document.createElement('label');
      const cell = document.createElement('div'), show = document.createElement('button');
      Object.assign(show, { type: 'button', className: 'find', value: id, title: 'Find on the map', ariaLabel: `Find ${nameOf(id)} on the map`, ariaPressed: String(id === find) });
      show.append(image);
      show.onclick = () => {
        find = find === id ? '' : id;
        drawFind();
      };
      Object.assign(image, { src: icon(id, color), alt: '', width: 20, height: 20 });
      Object.assign(tick, { type: 'checkbox', id: `tick-${id}`, checked: ticked.has(id), title: 'Collected' });
      const own = document.createElement('input');
      Object.assign(own, { type: 'number', min: '0', step: '1', placeholder: '0', value: String(have[id] ?? ''), ariaLabel: `How many ${nameOf(id)} you have` });
      const showMissing = () => {
        lacks.textContent = missing(part).toLocaleString('en');
        showTotal();
      };
      own.oninput = () => {
        const n = Math.floor(own.valueAsNumber);
        const { [id]: _, ...rest } = have;
        have = n > 0 ? { ...rest, [id]: n } : rest;
        showMissing();
        remember();
      };
      tick.onchange = () => {
        ticked[tick.checked ? 'add' : 'delete'](id);
        row.classList.toggle('collected', tick.checked);
        showMissing();
        drawProgress();
        remember();
      };
      row.classList.toggle('collected', tick.checked);
      text.className = 'name';
      text.textContent = nameOf(id);
      text.htmlFor = tick.id;
      cell.append(tick, show, text);
      name.scope = 'row';
      name.append(cell);
      row.append(name);
      for (const text of [count.toLocaleString('en'), amount(count, stack), (count / stack / 27).toFixed(2), chestsShort({ count, stack })]) row.insertCell().textContent = text;
      row.insertCell().append(own);
      const lacks = row.insertCell();
      lacks.textContent = missing(part).toLocaleString('en');
      return row;
    }),
  );
  showTotal();
}
function showTotal() {
  const parts = listed;
  const total = parts.reduce((sum, p) => sum + p.count, 0);
  const extra = scope.value === 'whole' ? 'with the north row and support blocks' : 'with its own north row; next to a map above, that row is already built';
  const said = scope.value === 'most' ? 'The most of each block that any single map needs' : `${total.toLocaleString('en')} blocks of ${parts.length} kinds, ${extra}`;
  $('total').textContent = !parts.length ? 'Nothing to build yet.' : `${said}. All together: ${chestsLong(parts)}.`;
  if (!anyHave()) return;
  const rest = parts.map((p) => ({ ...p, count: missing(p) })), left = rest.reduce((sum, p) => sum + p.count, 0);
  $('total').textContent += left ? ` Still missing: ${left.toLocaleString('en')} blocks, ${chestsLong(rest)}.` : ' You have everything.';
}
const chestsShort = (part: Pick<Part, 'count' | 'stack'>) => { const { chests, doubles } = storage([part]); return `${chests} (${doubles})`; };
const chestsLong = (parts: Part[]) => {
  const some = (n: number, name: string) => `${n.toLocaleString('en')} ${name}${n === 1 ? '' : 's'}`;
  const { slots, chests, doubles } = storage(parts);
  return `${some(slots, 'slot')} = ${some(chests, 'chest')} or ${some(doubles, 'double chest')}`;
};

let listed: Part[] = [];
$('parts-head').onclick = (e) => {
  const button = (e.target as HTMLElement).closest('button');
  if (!button) return;
  const by = button.dataset.sort as typeof sort.by;
  sort = { by, down: sort.by === by ? !sort.down : by !== 'name' };
  for (const th of $('parts-head').children) th.removeAttribute('aria-sort');
  button.parentElement!.ariaSort = sort.down ? 'descending' : 'ascending';
  listParts();
};
const partsText = () =>
  listed.map((p) => `[${ticked.has(p.id) ? 'x' : ' '}] ${nameOf(p.id)}: ${p.count} (${amount(p.count, p.stack)}), ${chestsLong([p])}${anyHave() ? `, have ${have[p.id] ?? 0}, missing ${missing(p)}` : ''}`).join('\r\n') + `\r\nTotal: ${chestsLong(listed)}\r\n`;
$('parts-copy').onclick = async () => {
  try {
    await navigator.clipboard.writeText(partsText());
    status.textContent = 'Copied the materials list.';
  } catch {
    showError('The browser did not allow copying. Use the TXT button instead.');
  }
};
$('parts-txt').onclick = () => save(new Blob([partsText()]), `${picture!.name}_materials.txt`);
$('parts-csv').onclick = () => {
  const more = anyHave(); // two more columns, only when they are used
  const lines = listed.map((p) => [nameOf(p.id), `minecraft:${p.id}`, p.count, p.stack, (p.count / p.stack).toFixed(2), (p.count / p.stack / 27).toFixed(2), ticked.has(p.id) ? 'yes' : 'no', ...Object.values(storage([p])), ...(more ? [have[p.id] ?? 0, missing(p)] : [])].join(','));
  lines.push(['Total', '', listed.reduce((sum, p) => sum + p.count, 0), '', '', '', '', ...Object.values(storage(listed)), ...(more ? ['', listed.reduce((sum, p) => sum + missing(p), 0)] : [])].join(','));
  save(new Blob([[`Block,ID,Amount,Stack size,Stacks,Shulker boxes,Collected,Slots,Chests,Double chests${more ? ',Have,Missing' : ''}`, ...lines, ''].join('\r\n')]), `${picture!.name}_materials.csv`);
};
$('parts-untick').onclick = () => {
  if (!ticked.size || !confirm('Untick all blocks? Undo cannot bring the ticks back.')) return;
  ticked.clear();
  listParts();
  drawProgress();
  remember();
};

// ---- Swap a block, and paint ----

const swapBox = $<HTMLDetailsElement>('swap-box'), swapFrom = $<HTMLSelectElement>('swap-from'), swapTo = $<HTMLSelectElement>('swap-to');
const paintOn = $<HTMLInputElement>('paint-on'), paintWith = $<HTMLSelectElement>('paint-block');
const ERASER = 'eraser';
let paintPicked = false; // the user chose a block to paint with
paintWith.onchange = () => (paintPicked = true);
const blockOptions = (ids: string[]) => ids.map((id) => new Option(nameOf(id), id));
function refill(select: HTMLSelectElement, options: HTMLElement[]) {
  const before = select.value;
  select.replaceChildren(...options);
  select.value = before;
  if (!select.value) select.selectedIndex = 0;
}

/** The blocks to choose from for swapping and painting. */
function listTargets() {
  const here = shown?.result.build ? shown.result.parts.whole.map((p) => p.id) : [];
  showRare();
  swapBox.hidden = !here.length;
  $('paint-clear').toggleAttribute('disabled', !spots().size);
  const group = (label: string, options: HTMLElement[]) => { const g = document.createElement('optgroup'); g.label = label; g.append(...options); return g; };
  const all = blocksOf(version()).map((b) => b.id).filter((id) => !banned.includes(id)).sort();
  refill(paintWith, [group('In this map', blockOptions(here.filter((id) => all.includes(id)))), group('All blocks', blockOptions(all.filter((id) => !here.includes(id)))), group('Take paint away', [new Option('Eraser', ERASER)])]);
  if (!paintPicked) paintWith.selectedIndex = 0; // the most used block
  if (!here.length) return;
  refill(swapFrom, blockOptions(here));
  listSwapTo();
}
function listSwapTo() {
  refill(swapTo, blockOptions(closest(version(), swapFrom.value, banned).map((b) => b.id)));
  showSwap();
}
/** Draws the map as it will look, before anything is swapped. */
function showSwap() {
  const { result, tops } = shown ?? {};
  if (!swapBox.open || !result?.build || !tops) return;
  const from = swapFrom.value, to = blocksOf(version()).find((b) => b.id === swapTo.value);
  if (!to) return;
  const { palette, size: [w] } = result.build;
  let count = 0;
  const colors = result.colors.map((c, i) => (c && palette[tops.block[i + w]].id === from ? (count++, to.color * 4 + (c & 3)) : c));
  const holds = from === field('support').value && to.kind !== 0 ? ` ${nameOf(to.id)} cannot hold other blocks up, so ${nameOf(from)} stays where it does that.` : '';
  $('swap-note').textContent = `The closest colors are at the top of the list. ${count ? `${count.toLocaleString('en')} spots change, and the map will look like this:` : 'The map will look the same:'}${holds}`;
  const canvas = $<HTMLCanvasElement>('swap-map');
  drawColors(canvas, { ...result, colors });
  canvas.style.width = `min(100%, 38vh * ${result.width / result.height})`;
}
swapFrom.onchange = listSwapTo;
swapTo.onchange = swapBox.ontoggle = showSwap;
$('swap-go').onclick = () => {
  const from = swapFrom.value, to = blocksOf(version()).find((b) => b.id === swapTo.value);
  if (!to) return;
  swaps = addSwap(swaps, from, to.id);
  if (spots().size) paint = { ...paint, spots: new Map([...paint.spots].map(([i, id]) => [i, id === from ? to.id : id])) };
  if (field('support').value === from && to.kind === 0) field('support').value = to.id;
  listSwaps();
  changed();
};

const rareBox = $('rare-box'), rareFewer = $<HTMLInputElement>('rare-fewer');
/** The swaps that take the rare blocks away. Painted ones were chosen by hand, and the support block is needed anyway. */
function rare() {
  const { result, tops } = shown ?? {}, fewer = Math.max(2, Math.min(999, Math.floor(rareFewer.valueAsNumber) || 10));
  return result?.build && tops && { fewer, ...swapRare(version(), swaps, spotCounts(result.build, tops.block), fewer, [field('support').value, ...spots().values()], banned) };
}
function showRare() {
  const found = rare();
  rareBox.hidden = !found;
  if (!found) return;
  const { fewer, kinds, blocks } = found;
  $<HTMLButtonElement>('rare-go').disabled = !kinds;
  $('rare-note').textContent = kinds
    ? `${kinds} ${kinds === 1 ? 'kind' : 'kinds'} of blocks, ${blocks.toLocaleString('en')} ${blocks === 1 ? 'spot' : 'spots'} in all. Each gets the closest color that this map uses more often. Blocks you painted stay.`
    : `Nothing to replace: no block is used fewer than ${fewer} times. Blocks you painted stay.`;
}
rareFewer.oninput = showRare;
$('rare-go').onclick = () => {
  const found = rare();
  if (!found?.kinds) return;
  swaps = found.swaps;
  listSwaps();
  changed();
};
function listSwaps() {
  $('swaps').replaceChildren(...Object.entries(swaps).map(([from, to]) => {
    const item = document.createElement('li'), button = document.createElement('button');
    button.type = 'button';
    button.textContent = `${nameOf(from)} → ${nameOf(to)} ×`;
    button.ariaLabel = `Stop swapping ${nameOf(from)} for ${nameOf(to)}`;
    button.onclick = () => {
      const { [from]: _, ...rest } = swaps;
      swaps = rest;
      listSwaps();
      changed();
    };
    item.append(button);
    return item;
  }));
}

paintOn.onchange = () => {
  $('paint-bar').hidden = !paintOn.checked;
  view.classList.toggle('painting', paintOn.checked);
};
$('paint-clear').onclick = () => {
  paint = { place: '', spots: NO_SPOTS };
  changed();
};
/** The pixel of the map under the pointer. */
function spotAt(e: PointerEvent) {
  if (!shown) return;
  const { width, height } = shown.result, box = preview.getBoundingClientRect();
  const x = Math.floor(((e.clientX - box.left) / box.width) * width), z = Math.floor(((e.clientY - box.top) / box.height) * height);
  return x < 0 || z < 0 || x >= width || z >= height ? undefined : { x, z };
}
let stroke: Map<number, string> | undefined, last = { x: 0, z: 0 };
/** Paints a line from the last spot, as wide as the brush. The preview shows it at once; the build follows when the button is let go. */
function strokeTo(to: { x: number; z: number }) {
  const { width, height, colors } = shown!.result, reach = (Number($<HTMLSelectElement>('brush').value) - 1) / 2, id = paintWith.value, block = blocksOf(version()).find((b) => b.id === id);
  const g = preview.getContext('2d')!, steps = Math.max(1, Math.abs(to.x - last.x), Math.abs(to.z - last.z));
  for (let i = 0; i <= steps; i++) {
    const [cx, cz] = [Math.round(last.x + ((to.x - last.x) * i) / steps), Math.round(last.z + ((to.z - last.z) * i) / steps)];
    for (let z = Math.max(0, cz - reach); z <= Math.min(height - 1, cz + reach); z++) for (let x = Math.max(0, cx - reach); x <= Math.min(width - 1, cx + reach); x++) {
      const at = z * width + x;
      if (!colors[at] || stroke!.has(at)) continue; // nothing is built there, or it is painted already
      stroke!.set(at, id);
      if (!block) continue;
      g.fillStyle = `rgb(${rgbOf(block.color * 4 + (colors[at] & 3))})`;
      g.fillRect(x, z, 1, 1);
    }
  }
  last = to;
}
view.addEventListener('pointerdown', (e) => {
  const spot = spotAt(e);
  if (!paintOn.checked || e.button !== 0 || !spot || !shown?.result.build || !sheet.contains(e.target as Node)) return;
  if (shown.picture !== picture || shown.place !== place()) return; // the map on screen is not the one being made
  if (e.altKey) {
    const block = shown.tops!.block[(spot.z + 1) * shown.result.width + spot.x];
    if (block >= 0) [paintWith.value, paintPicked] = [shown.result.build.palette[block].id, true];
    return;
  }
  stroke = new Map();
  last = spot;
  strokeTo(spot);
});
view.addEventListener('pointermove', (e) => {
  const spot = stroke && spotAt(e);
  if (spot) strokeTo(spot);
});
for (const event of ['pointerup', 'pointercancel']) view.addEventListener(event, () => {
  const done = stroke;
  stroke = undefined;
  if (!done?.size) return;
  const all = new Map(spots());
  for (const [i, id] of done) if (id === ERASER) all.delete(i); else all.set(i, id);
  paint = { place: place(), spots: all };
  changed();
});

// ---- Sections ----

const sectionX = $<HTMLInputElement>('section-x'), sectionZ = $<HTMLInputElement>('section-z'), sectionDone = $<HTMLInputElement>('section-done');
const sectionsAcross = () => shown!.result.width / SECTION;
const sectionCount = () => sectionsAcross() * (shown!.result.height / SECTION);

const finishedHere = () => (sectionsHidden() ? new Set<number>() : finished);

/** The whole map with the finished sections covered, and the chosen section block by block. */
function showSection() {
  const { result, tops } = shown ?? {}, build = result?.build;
  $('sections').hidden = !build;
  if (!result || !build || !tops) return;
  const across = sectionsAcross(), count = sectionCount(), down = count / across, done = finishedHere();
  if (section >= count) section = 0;
  const column = section % across, row = Math.floor(section / across);
  [sectionX.max, sectionZ.max, sectionX.value, sectionZ.value] = [across, down, column + 1, row + 1].map(String);
  sectionDone.checked = done.has(section);
  $<HTMLButtonElement>('section-next').disabled = done.size >= count;
  $('section-count').textContent = `${done.size.toLocaleString('en')} of ${count.toLocaleString('en')} sections finished.`;
  $('section-cleared').textContent = sectionsHidden() ? HIDDEN : '';

  $('section-pick').style.width = `min(100%, 290px, ${(290 * across) / down}px)`;
  const marks = $<HTMLCanvasElement>('section-marks'), g = marks.getContext('2d')!; // one pixel per section
  [marks.width, marks.height] = [across, down];
  g.fillStyle = '#2f9e6bcc';
  for (const s of done) g.fillRect(s % across, Math.floor(s / across), 1, 1);
  Object.assign($('section-here').style, { left: `${(column / across) * 100}%`, top: `${(row / down) * 100}%`, width: `${100 / across}%`, height: `${100 / down}%` });

  const [x0, y0, z0] = buildPlace(build).origin;
  const left = x0 + column * SECTION, top = z0 + 1 + row * SECTION;
  $('section-place').textContent = `This section covers X ${left} to ${left + SECTION - 1}, Z ${top} to ${top + SECTION - 1}.${row ? '' : ` The first row here, at Z ${z0}, is the extra north row.`}`;
  const cells: HTMLElement[] = [];
  for (let z = row && row * SECTION + 1; z <= (row + 1) * SECTION; z++) for (let x = column * SECTION; x < (column + 1) * SECTION; x++) {
    const i = z * result.width + x, block = build.palette[tops.block[i]];
    const cell = document.createElement(block ? 'img' : 'i');
    if (block) {
      Object.assign(cell, { src: icon(block.id, block.color), alt: '' });
      cell.dataset.block = block.id;
      cell.dataset.tip = `${nameOf(block.id)}\nX ${x0 + x}, Y ${y0 + tops.y[i]}, Z ${z0 + z}`;
    }
    cells.push(cell);
  }
  $('section-view').replaceChildren(...cells);
  $('section-view').classList.remove('finding');
  $('section-spot').textContent = 'Point at a block to see its name and place.';
  $('section-parts').replaceChildren(
    ...sectionParts(build, section).map(({ id, color, count, stack }) => {
      const li = document.createElement('li'), image = document.createElement('img');
      Object.assign(image, { src: icon(id, color), alt: '' });
      li.append(image, `${nameOf(id)}: ${count} (${amount(count, stack)})`);
      li.onpointerenter = () => {
        for (const cell of cells) cell.classList.toggle('found', cell.dataset.block === id);
        $('section-view').classList.toggle('finding', cells.some((cell) => cell.dataset.block === id)); // support blocks can all be out of sight
      };
      li.onpointerleave = () => $('section-view').classList.remove('finding');
      return li;
    }),
  );
}
function goToSection(column: number, row: number) {
  const across = sectionsAcross(), clamp = (v: number, most: number) => Math.max(0, Math.min(most - 1, Math.floor(v) || 0));
  section = clamp(row, sectionCount() / across) * across + clamp(column, across);
  showSection();
}
sectionX.onchange = sectionZ.onchange = () => goToSection(sectionX.valueAsNumber - 1, sectionZ.valueAsNumber - 1);
$('section-pick').onclick = (e) => {
  const { left, top, width, height } = $('section-pick').getBoundingClientRect(), across = sectionsAcross();
  goToSection(((e.clientX - left) / width) * across, ((e.clientY - top) / height) * (sectionCount() / across));
};
sectionDone.onchange = () => {
  if (sectionsHidden()) earlier.clear(); // a new list
  finished = finishedHere();
  if (!sectionDone.checked) earlier.forEach((sections) => sections.delete(section));
  finished[sectionDone.checked ? 'add' : 'delete'](section);
  finishedBuild = shown!.result.print!;
  showSection();
  remember();
};
$('section-next').onclick = () => {
  const count = sectionCount(), done = finishedHere();
  do section = (section + 1) % count; while (done.has(section)); // the button is off when all are finished
  showSection();
};
$('section-view').onpointerover = (e) => {
  const { tip } = (e.target as HTMLElement).dataset;
  if (tip) $('section-spot').textContent = tip.replace('\n', ': ');
};

// ---- Build guide ----

function buildPlace({ size: [width, height, length] }: NonNullable<Result['build']>) {
  const [x, z, y] = placeInputs.map((el) => (Number.isFinite(el.valueAsNumber) ? Math.floor(el.valueAsNumber) : Number(el.defaultValue)));
  return guide(x, z, y, width / MAP, (length - 1) / MAP, height);
}

function showGuide() {
  showSection();
  const build = shown?.result.build;
  $('guide').hidden = !build;
  if (!build) return;
  const [width, height, length] = build.size;
  const { origin, spots, fits, highest } = buildPlace(build);
  const at = (p: number[]) => p.join(', ');
  $('guide-size').textContent = `Size: ${width} blocks west to east, ${length} north to south, ${height} high.`;
  const warning = $('guide-warning');
  warning.hidden = fits;
  warning.textContent = `At this height the build does not fit in the world. The lowest block must be between Y = -64 and Y = ${highest}.`;
  $('guide-steps').replaceChildren(
    ...[
      `Load the .litematic in Litematica and set the placement origin to ${at(origin)}. That is the lowest north-west corner. Do not rotate or mirror it.`,
      'The row along the north edge is only there for shading. It lies just outside the map, but build it too.',
      'Leave nothing above the build: the map shows the highest block in every spot.',
      'When it is done, stand in the middle of each map with an empty map in your hand and use it. Walk around until every part is filled in. Do not zoom the map out.',
      'Lock each map with a glass pane in a cartography table, so later changes do not alter it.',
      ...(spots.length > 1 ? ['Using one file per map? Place each file at the spot in the table, all at the same height. Each one overlaps the last row of the map above with identical blocks, so nothing gets damaged.'] : []),
    ].map((text) => {
      const li = document.createElement('li');
      li.textContent = text;
      return li;
    }),
  );
  $('guide-maps').replaceChildren(
    ...spots.map((s) => {
      const row = document.createElement('tr'), name = document.createElement('th');
      name.scope = 'row';
      name.textContent = `Row ${s.row + 1}, column ${s.column + 1}`;
      row.append(name);
      for (const text of [`${s.x[0]} to ${s.x[1]}`, `${s.z[0]} to ${s.z[1]}`, at(s.file), `X ${s.middle[0]}, Z ${s.middle[1]}`]) row.insertCell().textContent = text;
      return row;
    }),
  );
}
$('place').oninput = () => {
  showGuide();
  remember();
};
$('place').onsubmit = (e) => e.preventDefault();

// ---- Projects ----

const NOT_SAVED = 'Your hidden painted blocks are not in the project. To save them too, undo the change that hid them and save again.';
$('project-save').onclick = () => {
  const { file, name } = picture!;
  const reader = new FileReader();
  reader.onerror = () => showError('The picture could not be read again. Choose it once more, then save the project.');
  reader.onload = async () => {
    const columns = number('columns'), rows = number('rows');
    const pixels = columns * rows <= MAX_MAPS ? await pack(makeJob(columns * MAP, rows * MAP).image) : undefined;
    const project: Project = { app: STORE, ...settings(), paint: { spots: packSpots(spots()) }, pixels, center, picture: { name: file.name || name, data: reader.result as string } };
    save(new Blob([JSON.stringify(project)]), `${name}.mapart.json`, $<HTMLButtonElement>('project-save'));
    if (paint.spots.size && !spots().size) status.textContent += ` ${NOT_SAVED}`;
    [kept, keptProgress, downloaded] = [JSON.stringify([project.swaps, project.paint.spots]), progress(project), true];
  };
  reader.readAsDataURL(file);
};

async function openProject(file: File) {
  try {
    const project: Project = JSON.parse(await file.text());
    if (project.app !== STORE || !project.picture.data.startsWith('data:')) throw new Error();
    const blob = await (await fetch(project.picture.data)).blob(), image = await unpack(project.pixels);
    if (!mayLose(project)) return;
    const before = picture;
    await load(new File([blob], String(project.picture.name).replace(/\.json$/i, ''), { type: blob.type }), true);
    if (picture === before) return; // the picture inside is damaged; load() has said so
    [swaps, paint, fixed, now] = [{}, { place: '', spots: NO_SPOTS }, undefined, undefined];
    past.length = future.length = 0;
    earlier.clear();
    showSteps();
    applySettings(project);
    const { x, y } = project.center;
    if (Number.isFinite(x) && Number.isFinite(y)) center = { x, y };
    listPresets();
    blocksChanged(); // this also moves the crop inside the picture
    paint = { ...paint, place: place() };
    if (image) fixed = { framing: framing(), image };
    [kept, keptProgress, downloaded] = [work(), progress(settings()), false];
    remember();
  } catch {
    showError(`"${file.name}" is not a project saved by this app.`);
  }
}
$<HTMLInputElement>('project-open').onchange = (e) => {
  const input = e.target as HTMLInputElement, file = input.files?.[0];
  input.value = '';
  if (file) openProject(file);
};
function showLook() {
  for (const el of [theme, accent, background]) document.documentElement.dataset[el.id] = el.value;
}
theme.onchange = accent.onchange = background.onchange = () => {
  showLook();
  remember();
};

let exporting: HTMLButtonElement | undefined; // the button the worker is saving for
/** Saves a file. The page is not told whether it arrives, or whether a save window was canceled, so it only says that it started. */
function save(blob: Blob, name: string, button?: HTMLButtonElement) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(blob);
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
  status.textContent = `Download started: ${name}.`;
  if (!button) return;
  const words = (button.dataset.words ??= button.textContent!);
  button.style.minWidth = `${button.offsetWidth}px`; // so nothing beside it moves
  button.textContent = '✓ Started';
  setTimeout(() => (button.textContent = words), 1500);
}
saveButtons.forEach((b) => {
  b.onclick = () => {
    if (!picture) return;
    const format = b.dataset.format!, { name } = picture;
    if (format === 'png') return preview.toBlob((blob) => (blob ? save(blob, `${name}_map.png`, b) : showError('The preview could not be saved.')));
    errorBox.hidden = true;
    exporting = b;
    status.textContent = 'Saving…';
    send({ type: 'export', id: nextId++, format: format as Format, split: field('split').checked, firstMap: number('firstMap'), name });
  };
});

// ---- Tabs, only visible on small screens ----

const tabs = [...document.querySelectorAll<HTMLButtonElement>('#tabs button')];
function showTab(name: string) {
  document.querySelector('main')!.dataset.tab = name;
  for (const b of tabs) b.ariaPressed = String(b.dataset.tab === name);
}
for (const b of tabs) b.onclick = () => { showTab(b.dataset.tab!); scrollTo(0, 0); };

// ---- Input ----

form.onsubmit = (e) => e.preventDefault();
form.oninput = (e) => {
  const { name } = e.target as HTMLInputElement;
  if (!name) return; // the look: nothing to build
  if (name === 'version') blocksChanged();
  else if (name === 'split' || name === 'firstMap') remember();
  else if (VIEW.includes(name)) {
    showView();
    remember();
  }
  else changed();
};
$('reset-adjust').onclick = () => {
  for (const name of ['brightness', 'contrast', 'saturation']) field(name).value = '0';
  changed();
};

const fileInput = $<HTMLInputElement>('file');
fileInput.onchange = () => {
  load(fileInput.files?.[0]);
  fileInput.value = ''; // so the same file can be picked again
};
for (const button of $('examples').querySelectorAll('button')) button.onclick = async () => {
  const { src, alt } = button.querySelector('img')!;
  await load(new File([await (await fetch(src)).blob()], `${alt}.jpg`, { type: 'image/jpeg' }));
  view.focus({ preventScroll: true }); // the examples are gone now
};
addEventListener('dragover', (e) => { e.preventDefault(); document.body.classList.add('dropping'); });
addEventListener('dragleave', (e) => { if (!e.relatedTarget) document.body.classList.remove('dropping'); });
addEventListener('drop', (e) => {
  e.preventDefault();
  document.body.classList.remove('dropping');
  load(e.dataTransfer?.files[0]);
});
addEventListener('paste', (e) => load(e.clipboardData?.files[0]));

/** Moves or zooms the crop. dx and dy are fractions of the visible part. */
function moveCrop(dx: number, dy: number, zoomBy = 1) {
  if (!picture || field('fit').value !== 'crop') return;
  const area = cropArea(picture.bitmap, number('columns') / number('rows'));
  center.x += (dx * area.w) / picture.bitmap.width;
  center.y += (dy * area.h) / picture.bitmap.height;
  field('zoom').value = String(Number(field('zoom').value) * zoomBy);
  changed();
}
/** Calls back with how far the pointer moved, as a fraction of the element, while a button is held. */
function onDrag(el: HTMLElement, move: (dx: number, dy: number) => unknown) {
  el.addEventListener('pointerdown', (e) => { if (e.button === 0) el.setPointerCapture(e.pointerId); });
  el.addEventListener('pointermove', (e) => {
    if (el.hasPointerCapture(e.pointerId)) move(e.movementX / el.clientWidth, e.movementY / el.clientHeight);
  });
}
onDrag(original, (dx, dy) => moveCrop(-dx, -dy));
original.addEventListener('wheel', (e) => {
  if (!picture || field('fit').value !== 'crop') return;
  e.preventDefault();
  moveCrop(0, 0, e.deltaY < 0 ? 1.1 : 1 / 1.1);
}, { passive: false });
original.onkeydown = (e) => {
  const step = { ArrowLeft: [-0.02, 0, 1], ArrowRight: [0.02, 0, 1], ArrowUp: [0, -0.02, 1], ArrowDown: [0, 0.02, 1], '+': [0, 0, 1.1], '=': [0, 0, 1.1], '-': [0, 0, 1 / 1.1] }[e.key];
  if (!step) return;
  e.preventDefault();
  moveCrop(step[0], step[1], step[2]);
};
onDrag(view, (dx, dy) => paintOn.checked || view.scrollBy(-dx * view.clientWidth, -dy * view.clientHeight));

view.addEventListener('pointermove', (e) => {
  const spot = spotAt(e);
  if (!shown || !spot) return;
  const { width, build, colors } = shown.result, { x, z } = spot;
  const column = (z + 1) * width + x;
  const block = shown.tops ? shown.tops.block[column] : -1;
  const what = build
    ? block < 0 ? 'empty' : `${nameOf(build.palette[block].id)}, height ${shown.tops!.y[column]}`
    : `color ${colors[z * width + x]}`;
  hover.textContent = `Column ${x + 1}, row ${z + 1}: ${what}`;
});
view.addEventListener('pointerleave', () => (hover.textContent = ''));

field('version').append(...VERSIONS.map((v) => new Option(versionName(v), v)));
restore();
listPresets(Object.keys(choices).length ? '' : 'Everything');
blocksChanged();
listScopes();
