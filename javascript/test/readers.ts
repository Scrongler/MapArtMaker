// Reads exported files back. Written apart from src/export.ts on purpose, so a mistake there cannot hide here.
import { crc32, gunzipSync } from 'node:zlib';

export interface Placed { x: number; y: number; z: number; id: string; props: Record<string, string> }
export interface ReadFile { size: number[]; dataVersion: number; palette: string[]; blocks: Placed[]; root: any }

export function parseNbt(bytes: Uint8Array): any {
  const b = gunzipSync(bytes);
  let at = 0;
  const str = () => { const n = b.readUInt16BE(at); at += 2 + n; return b.toString('utf8', at - n, at); };
  const int = () => { at += 4; return b.readInt32BE(at - 4); };
  const value = (type: number): any => {
    switch (type) {
      case 1: return b.readInt8(at++);
      case 3: return int();
      case 4: at += 8; return b.readBigInt64BE(at - 8);
      case 7: { const n = int(); at += n; return [...b.subarray(at - n, at)]; }
      case 8: return str();
      case 9: { const t = b.readUInt8(at++); return Array.from({ length: int() }, () => value(t)); }
      case 10: {
        const o: any = {};
        for (let t; (t = b.readUInt8(at++)); ) { const k = str(); if (k in o) throw new Error(`Twice: ${k}`); o[k] = value(t); }
        return o;
      }
      case 12: return Array.from({ length: int() }, () => { at += 8; return b.readBigUInt64BE(at - 8); });
      default: throw new Error(`Unexpected NBT type ${type} at ${at}`);
    }
  };
  if (b.readUInt8(at++) !== 10 || str() !== '') throw new Error('Root must be an unnamed compound');
  const root = value(10);
  if (at !== b.length) throw new Error('Bytes left over after the root');
  return root;
}

const names = (p: any[]) => p.map((e) => e.Name);
const placed = (e: any, x: number, y: number, z: number): Placed => ({ x, y, z, id: e.Name.replace('minecraft:', ''), props: e.Properties ?? {} });

export function readStructure(bytes: Uint8Array): ReadFile {
  const root = parseNbt(bytes);
  // The game reads only its own version's field names: 26.3 renamed them.
  if (root.DataVersion >= 5023) root.palette = root.palette.map((e: any) => ({ Name: e.id, Properties: e.properties, wrong: e.Name ?? e.Properties }));
  if (root.palette.some((e: any) => !e.Name || e.wrong)) throw new Error('Wrong field names in the palette');
  const blocks = root.blocks.map((b: any) => placed(root.palette[b.state], b.pos[0], b.pos[1], b.pos[2]));
  return { size: root.size, dataVersion: root.DataVersion, palette: names(root.palette), blocks, root };
}

/** Follows Litematica's LitematicaBitArray.getAt with 64-bit numbers. */
export function readLitematic(bytes: Uint8Array): ReadFile {
  const root = parseNbt(bytes);
  const region: any = Object.values(root.Regions)[0];
  const { x: sx, y: sy, z: sz } = region.Size;
  const palette = region.BlockStatePalette;
  const longs: bigint[] = region.BlockStates;
  const bits = Math.max(2, (palette.length - 1).toString(2).length);
  if (longs.length !== Math.ceil((sx * sy * sz * bits) / 64)) throw new Error('Wrong BlockStates length');
  const blocks: Placed[] = [];
  for (let y = 0, i = 0; y < sy; y++) for (let z = 0; z < sz; z++) for (let x = 0; x < sx; x++, i++) {
    const start = i * bits, a = start >> 6, end = ((i + 1) * bits - 1) >> 6, offset = BigInt(start & 63);
    let v = longs[a] >> offset;
    if (a !== end) v |= longs[end] << (64n - offset);
    const p = Number(v & ((1n << BigInt(bits)) - 1n));
    if (p) blocks.push(placed(palette[p], x, y, z));
  }
  return { size: [sx, sy, sz], dataVersion: root.MinecraftDataVersion, palette: names(palette), blocks, root };
}

/** Reads a ZIP through its directory at the end, the way real unzip tools do, and checks every checksum. */
export function readZip(bytes: Uint8Array): Record<string, Uint8Array> {
  const b = Buffer.from(bytes);
  const end = b.length - 22;
  if (b.readUInt32LE(end) !== 0x06054b50) throw new Error('No ZIP directory');
  const files: Record<string, Uint8Array> = {};
  let at = b.readUInt32LE(end + 16);
  for (let i = 0; i < b.readUInt16LE(end + 10); i++) {
    if (b.readUInt32LE(at) !== 0x02014b50) throw new Error('Bad ZIP directory entry');
    const size = b.readUInt32LE(at + 20), nameLength = b.readUInt16LE(at + 28), local = b.readUInt32LE(at + 42);
    const name = b.toString('utf8', at + 46, at + 46 + nameLength);
    const start = local + 30 + b.readUInt16LE(local + 26) + b.readUInt16LE(local + 28);
    if (b.readUInt32LE(local) !== 0x04034b50) throw new Error('Bad ZIP file entry');
    files[name] = b.subarray(start, start + size);
    if (crc32(files[name]) !== b.readUInt32LE(at + 16)) throw new Error(`Wrong checksum: ${name}`);
    at += 46 + nameLength;
  }
  if (at !== end) throw new Error('ZIP directory has the wrong size');
  return files;
}