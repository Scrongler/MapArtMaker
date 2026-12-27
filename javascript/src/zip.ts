const CRC = Uint32Array.from({ length: 256 }, (_, n) => {
  for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
  return n;
});
function crc32(bytes: Uint8Array): number {
  let c = ~0;
  for (const b of bytes) c = CRC[(c ^ b) & 255] ^ (c >>> 8);
  return ~c >>> 0;
}

/** Packs files into a ZIP without compressing them again; everything put in here is gzipped already. */
export async function zip(files: { name: string; bytes: Uint8Array<ArrayBuffer> }[]): Promise<Uint8Array<ArrayBuffer>> {
  const body: Uint8Array<ArrayBuffer>[] = [];
  const directory: Uint8Array<ArrayBuffer>[] = [];
  let offset = 0;
  const bytesOf = (fields: [size: 2 | 4, value: number][], tail: Uint8Array) => {
    const head = fields.reduce((sum, [size]) => sum + size, 0);
    const out = new Uint8Array(head + tail.length);
    const view = new DataView(out.buffer);
    let at = 0;
    for (const [size, value] of fields) {
      if (size === 2) view.setUint16(at, value, true);
      else view.setUint32(at, value, true);
      at += size;
    }
    out.set(tail, head);
    return out;
  };
  for (const { name, bytes } of files) {
    const path = new TextEncoder().encode(name);
    // version 2.0, UTF-8 names, stored, date 1980-01-01
    const shared: [2 | 4, number][] = [
      [2, 20], [2, 0x800], [2, 0], [2, 0], [2, 0x21], [4, crc32(bytes)], [4, bytes.length], [4, bytes.length], [2, path.length], [2, 0],
    ];
    const local = bytesOf([[4, 0x04034b50], ...shared], path);
    directory.push(bytesOf([[4, 0x02014b50], [2, 20], ...shared, [2, 0], [2, 0], [2, 0], [4, 0], [4, offset]], path));
    body.push(local, bytes);
    offset += local.length + bytes.length;
  }
  const directorySize = directory.reduce((sum, d) => sum + d.length, 0);
  const end = bytesOf(
    [[4, 0x06054b50], [2, 0], [2, 0], [2, files.length], [2, files.length], [4, directorySize], [4, offset], [2, 0]],
    new Uint8Array(),
  );
  return new Uint8Array(await new Blob([...body, ...directory, end]).arrayBuffer());
}
