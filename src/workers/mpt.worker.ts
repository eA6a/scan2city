/// <reference lib="webworker" />
import { decodeTileBytes, type DecodedTile } from '../mpt/decode'

/**
 * MPT3D tile worker: fetch -> Rust/WASM decode (zstd + columnar streams) -> textures to
 * ImageBitmaps. The GPU buffer and bitmaps are transferred, never copied, to the main thread.
 */
self.onmessage = async (event: MessageEvent<{ id: number; url: string }>) => {
  const { id, url } = event.data
  const post = (msg: unknown, transfer: Transferable[] = []) => (self as unknown as DedicatedWorkerGlobalScope).postMessage(msg, transfer)
  try {
    const res = await fetch(url)
    if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`)
    const tile: DecodedTile = await decodeTileBytes(new Uint8Array(await res.arrayBuffer()))
    const bitmaps = tile.images.flat().filter((b): b is ImageBitmap => !!b)
    post({ id, ok: true, tile }, [tile.buffer, ...bitmaps])
  } catch (error) {
    post({ id, ok: false, error: error instanceof Error ? error.message : String(error) })
  }
}
