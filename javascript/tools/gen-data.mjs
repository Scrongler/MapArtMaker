// Turns the raw game dumps into src/blocks.json, the only block data the app contains.
// Usage: node tools/gen-data.mjs <downloads folder>   (after dump-blocks.ps1 and Mojang's own --reports)
import fs from 'node:fs';

const downloads = process.argv[2];
const VERSIONS = ['26.4.1', '26.3', '26.2', '26.1.2', '1.21.11', '1.21.10', '1.21.8', '1.21.5', '1.21.4', '1.21.3', '1.21.1'];
const read = (f) => JSON.parse(fs.readFileSync(f, 'utf8'));

/** Blocks left out on purpose: [pattern, reason]. The first match wins. */
const EXCLUDED = [
  [/^(bedrock|reinforced_deepslate|budding_amethyst|chiseled_soulshale|petrified_oak_slab)$/, 'cannot be collected in survival'],
  [/^pale_moss_carpet$/, 'grows up the sides of taller blocks'],
  [/^infested_/, 'releases silverfish when broken'],
  [/^(ice|brittle_ice)$/, 'melts or breaks'],
  [/^tnt$/, 'explodes, and redstone blocks set it off'],
  [/^(piston|sticky_piston|observer)$/, 'moves or sends signals next to redstone'],
  [/^dirt$/, 'turns into grass next to a grass block'],
  [/^(tube|brain|bubble|fire|horn)_coral_block$/, 'dies and changes color without water'],
];

/** Shapes besides full cubes that are easy to place and color a whole map pixel. */
const OTHER_SHAPES = /_(slab|carpet|pressure_plate)$|^(cobweb|white_candle)$/;

const stackSize = (version, item) => {
  const single = `${downloads}/${version}/gen/reports/minecraft/components/item/${item}.json`;
  const entry = fs.existsSync(single) ? read(single) : allItems(version)[`minecraft:${item}`];
  return entry.components['minecraft:max_stack_size'];
};
const cache = {};
const allItems = (v) => (cache[v] ??= read(`${downloads}/${v}/gen/reports/items.json`));

let colors;
const versions = {};
for (const version of VERSIONS) {
  const raw = read(`data/raw/${version}.json`);
  colors ??= raw.colors;
  if (JSON.stringify(colors) !== JSON.stringify(raw.colors)) throw new Error(`Map colors differ in ${version}`);

  const blocks = [];
  const left = {};
  for (const [id, b] of Object.entries(raw.blocks)) {
    // Leaves only stay forever when marked persistent, which is what a player-placed leaf block is.
    const state = b.default.replace('persistent=false', 'persistent=true');
    const color = b.states[state];
    if (color === undefined) throw new Error(`${version} ${id}: no state ${state}`);
    if (!color || b.item === 'air' || !(b.full || OTHER_SHAPES.test(id))) continue;
    const persistent = state !== b.default;
    const reason =
      EXCLUDED.find(([re]) => re.test(id))?.[1] ??
      (b.entity ? 'stores data or does something by itself' : undefined) ??
      (!b.onCobble ? 'does not stay on a plain support block' : undefined) ??
      (/copper/.test(id) && b.ticks ? 'changes color as it rusts; the waxed one is offered' : undefined);
    if (reason) (left[reason] ??= []).push(id);
    // 0: can hold other blocks up. 1: stays by itself. 2: falls or pops off without a block below.
    else blocks.push([id, state, color, stackSize(version, b.item), b.falls || !b.floats ? 2 : b.full && b.sturdyTop ? 0 : 1]);
    if (!reason && b.ticks && !persistent) console.log(`${version} still changes by itself, check: ${id}`);
  }
  const missing = colors.map((_, i) => i).filter((i) => i && !blocks.some((b) => b[2] === i));
  console.log(version, `${blocks.length} blocks, colors without a block: ${missing}`);
  for (const [reason, ids] of Object.entries(left)) console.log(`  left out, ${reason}: ${ids.join(' ')}`);
  versions[version] = { dataVersion: read(`${downloads}/${version}/x/version.json`).world_version, blocks };
}
const body = Object.entries(versions).map(
  ([v, d]) => `"${v}":{"dataVersion":${d.dataVersion},"blocks":[\n${d.blocks.map((b) => JSON.stringify(b)).join(',\n')}\n]}`,
);
fs.writeFileSync('src/blocks.json', `{"colors":${JSON.stringify(colors)},\n"versions":{\n${body.join(',\n')}\n}}\n`);
