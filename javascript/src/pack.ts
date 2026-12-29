import type { PixelImage } from './quantize.ts';

/** The scaled picture inside a project. Every app scales a little differently, so the build only comes out the same from the same pixels. */
export interface Packed { width: number; height: number; /** Red, green, blue, alpha per pixel: gzip, then base64. */ data: string }

const through = async (bytes: BlobPart, how: ReadableWritablePair<Uint8Array<ArrayBuffer>, BufferSource>) =>
  new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(how)).arrayBuffer());

export async function pack({ width, height, data }: PixelImage): Promise<Packed> {
  const zipped = await through(data as Uint8ClampedArray<ArrayBuffer>, new CompressionStream('gzip'));
  let text = '';
  for (let i = 0; i < zipped.length; i += 32768) text += String.fromCharCode(...zipped.subarray(i, i + 32768));
  return { width, height, data: btoa(text) };
}

/** Undefined when there is nothing, or it is damaged: then the picture is scaled again. */
export async function unpack(packed: unknown): Promise<PixelImage | undefined> {
  try {
    const { width, height, data } = packed as Packed;
    const bytes = await through(Uint8Array.from(atob(data), (c) => c.charCodeAt(0)), new DecompressionStream('gzip'));
    if (bytes.length === width * height * 4) return { width, height, data: new Uint8ClampedArray(bytes.buffer) };
  } catch { /* older projects have none */ }
}
