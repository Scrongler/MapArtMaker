import type { Build } from './build.ts';
import type { Block } from './data.ts';

/** Writes NBT, Minecraft's file format. Each method writes one named value; list items have no name. */
class NbtWriter {
  private view = new DataView(new ArrayBuffer(1 << 16));
  private at = 0;

  private room(bytes: number): number {
    if (this.at + bytes > this.view.byteLength) {
      const bigger = new Uint8Array(Math.max(this.view.byteLength * 2, this.at + bytes));
      bigger.set(new Uint8Array(this.view.buffer));
      this.view = new DataView(bigger.buffer);
    }
    const start = this.at;
    this.at += bytes;
    return start;
  }
  // Reserve space first: room() may replace the buffer that this.view points to.
  byte(v: number) { const at = this.room(1); this.view.setUint8(at, v); }
  rawInt(v: number) { const at = this.room(4); this.view.setInt32(at, v); }
  rawString(s: string) {
    // Java's own kind of UTF-8: rare letters are written as two halves of 3 bytes each, not as 4 bytes.
    const bytes = Array.from({ length: s.length }, (_, i) => s.charCodeAt(i)).flatMap((c) =>
      c > 0 && c < 0x80 ? [c] : c < 0x800 ? [0xc0 | (c >> 6), 0x80 | (c & 63)] : [0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63)]);
    const at = this.room(2 + bytes.length);
    this.view.setUint16(at, bytes.length);
    new Uint8Array(this.view.buffer).set(bytes, at + 2);
  }
  private head(type: number, name: string) { this.byte(type); this.rawString(name); }

  flag(name: string, v: number) { this.head(1, name); this.byte(v); }
  int(name: string, v: number) { this.head(3, name); this.rawInt(v); }
  long(name: string, v: number) { this.head(4, name); const at = this.room(8); this.view.setBigInt64(at, BigInt(v)); }
  string(name: string, v: string) { this.head(8, name); this.rawString(v); }
  byteArray(name: string, v: Uint8Array) {
    this.head(7, name);
    this.rawInt(v.length);
    const at = this.room(v.length);
    new Uint8Array(this.view.buffer).set(v, at);
  }
  /** `words` holds the low half of each 64-bit number first. */
  longArray(name: string, words: Uint32Array) {
    this.head(12, name);
    this.rawInt(words.length / 2);
    const start = this.room(words.length * 4);
    for (let i = 0; i < words.length; i += 2) {
      this.view.setUint32(start + i * 4, words[i + 1]);
      this.view.setUint32(start + i * 4 + 4, words[i]);
    }
  }
  compound(name: string, body: () => void) { this.head(10, name); body(); this.byte(0); }
  list(name: string, type: 3 | 10, length: number, item: (i: number) => void) {
    this.head(9, name);
    this.byte(length ? type : 0);
    this.rawInt(length);
    for (let i = 0; i < length; i++) {
      item(i);
      if (type === 10) this.byte(0);
    }
  }
  xyz(name: string, [x, y, z]: number[]) {
    this.compound(name, () => { this.int('x', x); this.int('y', y); this.int('z', z); });
  }
  palette(name: string, blocks: Pick<Block, 'id' | 'props'>[], idField = 'Name', propsField = 'Properties') {
    this.list(name, 10, blocks.length, (i) => {
      const { id, props } = blocks[i];
      this.string(idField, `minecraft:${id}`);
      if (Object.keys(props).length)
        this.compound(propsField, () => { for (const k in props) this.string(k, props[k]); });
    });
  }
  async gzip(): Promise<Uint8Array<ArrayBuffer>> {
    const bytes = new Uint8Array(this.view.buffer, 0, this.at) as Uint8Array<ArrayBuffer>;
    const zipped = new Blob([bytes]).stream().pipeThrough(new CompressionStream('gzip'));
    return new Uint8Array(await new Response(zipped).arrayBuffer());
  }
}

/** Keeps only the blocks the build really uses, so a file never names an unused one. */
function usedPalette({ palette, blocks }: Build) {
  const index = new Map<string, number>();
  const used: Block[] = [];
  const remap = palette.map(() => -1);
  for (let i = 3; i < blocks.length; i += 4) {
    const p = blocks[i];
    if (remap[p] >= 0) continue;
    const key = palette[p].id + JSON.stringify(palette[p].props);
    if (!index.has(key)) index.set(key, used.push(palette[p]) - 1);
    remap[p] = index.get(key)!;
  }
  return { used, remap };
}

/** Vanilla structure file (.nbt). */
export function structureNbt(build: Build, dataVersion: number) {
  const { used, remap } = usedPalette(build);
  const { size, blocks } = build;
  const w = new NbtWriter();
  w.compound('', () => {
    w.int('DataVersion', dataVersion);
    w.list('size', 3, 3, (i) => w.rawInt(size[i]));
    // 26.3 (data version 5023) renamed these fields. Older names would load as air. Litematica files keep the old names.
    if (dataVersion >= 5023) w.palette('palette', used, 'id', 'properties');
    else w.palette('palette', used);
    w.list('blocks', 10, blocks.length / 4, (i) => {
      w.list('pos', 3, 3, (axis) => w.rawInt(blocks[i * 4 + axis]));
      w.int('state', remap[blocks[i * 4 + 3]]);
    });
    w.list('entities', 10, 0, () => {});
  });
  return w.gzip();
}

/** Litematica schematic (.litematic), format version 7.1. */
export function litematic(build: Build, dataVersion: number, name: string) {
  const { used, remap } = usedPalette(build);
  const { size, blocks } = build;
  const [sx, sy, sz] = size;
  const volume = sx * sy * sz;
  const palette = [{ id: 'air', props: {} }, ...used];
  const bits = Math.max(2, 32 - Math.clz32(palette.length - 1));
  if ((volume * bits) / 8 > 2 ** 29) throw new Error('This build is too big for one Litematica file. Turn on "One file per map" and save again.');
  // Block numbers are packed end to end with no gaps, so one can cross from one word into the next.
  const words = new Uint32Array(Math.ceil((volume * bits) / 64) * 2);
  for (let i = 0; i < blocks.length; i += 4) {
    const bit = (blocks[i + 1] * sx * sz + blocks[i + 2] * sx + blocks[i]) * bits;
    const value = remap[blocks[i + 3]] + 1;
    const word = Math.floor(bit / 32), shift = bit % 32;
    words[word] |= value << shift;
    if (shift + bits > 32) words[word + 1] |= value >>> (32 - shift);
  }
  const now = Date.now();
  const w = new NbtWriter();
  w.compound('', () => {
    w.int('MinecraftDataVersion', dataVersion);
    w.int('Version', 7);
    w.int('SubVersion', 1);
    w.compound('Metadata', () => {
      w.string('Name', name);
      w.string('Author', 'Map Art Generator');
      w.string('Description', '');
      w.int('RegionCount', 1);
      w.int('TotalVolume', volume);
      w.int('TotalBlocks', blocks.length / 4);
      w.long('TimeCreated', now);
      w.long('TimeModified', now);
      w.xyz('EnclosingSize', size);
    });
    w.compound('Regions', () => w.compound(name, () => {
      w.xyz('Position', [0, 0, 0]);
      w.xyz('Size', size);
      w.palette('BlockStatePalette', palette);
      w.longArray('BlockStates', words);
      for (const empty of ['TileEntities', 'Entities', 'PendingBlockTicks', 'PendingFluidTicks']) w.list(empty, 10, 0, () => {});
    }));
  });
  return w.gzip();
}

/** A finished, locked map item (.dat). `colors` holds 128 x 128 color IDs. */
export function mapDat(colors: Uint8Array, dataVersion: number) {
  const w = new NbtWriter();
  w.compound('', () => {
    w.int('DataVersion', dataVersion);
    w.compound('data', () => {
      w.string('dimension', 'minecraft:overworld');
      w.int('xCenter', 0);
      w.int('zCenter', 0);
      w.flag('scale', 0);
      w.flag('trackingPosition', 0);
      w.flag('unlimitedTracking', 0);
      w.flag('locked', 1); // otherwise the game redraws it from the world
      w.byteArray('colors', colors);
      w.list('banners', 10, 0, () => {});
      w.list('frames', 10, 0, () => {});
    });
  });
  return w.gzip();
}

/** 26.1 (data version 4786) renamed data/map_5.dat to data/minecraft/maps/5.dat. */
export const mapDatName = (id: number, dataVersion: number) => (dataVersion >= 4786 ? `${id}.dat` : `map_${id}.dat`);