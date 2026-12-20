import { parseGpuBuffer, typedView, type MptGpuHeader } from './gpu'

/** A decoded tile as it crosses from the worker: GPU buffer + decoded texture images. */
export interface DecodedTile {
  header: MptGpuHeader
  buffer: ArrayBuffer
  start: number
  /** Per layer, per texture: decoded image, or null where the browser can't decode it (e.g. KTX2). */
  images: (ImageBitmap | null)[][]
}

type Wasm = { decode_mpt_tile(bytes: Uint8Array): Uint8Array }
let wasm: Promise<Wasm> | null = null

function loadWasm(): Promise<Wasm> {
  wasm ??= import('../wasm/pkg/master_plan_wasm.js').then(async (m) => {
    await m.default()
    return m as unknown as Wasm
  })
  return wasm
}

/** Decode `.mpt` bytes with the Rust decoder, then the tile's images with the browser's codecs. */
export async function decodeTileBytes(bytes: Uint8Array): Promise<DecodedTile> {
  const api = await loadWasm()
  const out = api.decode_mpt_tile(bytes)
  // own the bytes in a fresh ArrayBuffer so it can be transferred
  const buffer = out.buffer.byteLength === out.byteLength && out.byteOffset === 0 ? (out.buffer as ArrayBuffer) : out.slice().buffer
  const parsed = parseGpuBuffer(buffer)
  const images = await Promise.all(
    parsed.header.layers.map((l) =>
      l.kind !== 'mesh' || typeof createImageBitmap !== 'function'
        ? Promise.resolve([])
        : Promise.all(
            l.textures.map((t) =>
              createImageBitmap(new Blob([typedView(parsed, t) as Uint8Array<ArrayBuffer>], { type: t.mime }), { premultiplyAlpha: 'none', colorSpaceConversion: 'none' }).catch(() => null),
            ),
          ),
    ),
  )
  return { header: parsed.header, buffer, start: parsed.start, images }
}
