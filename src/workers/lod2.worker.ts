/// <reference lib="webworker" />
/**
 * LoD2 tile worker: fetch an MLT tile, decode it with MapLibre's reference decoder, build roofs
 * and walls batch by batch with the Rust generator (WASM, shape cache kept across tiles) and post
 * each batch as soon as it is built, so the renderer draws the big buildings of a tile first.
 */
import { tileBatches } from '../map/lod2/decode'
import type { TileID } from '../map/lod2/tileMath'

type Builder = {
  build(coords: Float64Array, ringLens: Uint32Array, featureRings: Uint32Array, attrs: Float32Array, ids: Uint32Array): {
    vertices(): Uint8Array
    indices(): Uint32Array
    built(): number
    cache_hits(): number
    failed(): number
    levels(): Uint32Array
    free(): void
  }
}

export type WorkerRequest = { type: 'load'; job: number; url: string; tile: TileID; sourceLayer: string; batchSize?: number } | { type: 'cancel'; job: number }

export type WorkerReply =
  | {
      type: 'batch'
      job: number
      /** batch number within the tile */
      seq: number
      last: boolean
      vertices: ArrayBuffer
      indices: ArrayBuffer
      features: { id: number; properties: Record<string, unknown> }[]
      stats: { built: number; cacheHits: number; failed: number; levels: number[]; ms: number }
    }
  | { type: 'empty'; job: number }
  | { type: 'error'; job: number; message: string }

let builder: Promise<Builder> | null = null
const cancelled = new Set<number>()

function loadBuilder(): Promise<Builder> {
  builder ??= import('../wasm/pkg/master_plan_wasm.js').then(async (m) => {
    await m.default()
    return new m.Lod2Builder(4096) as unknown as Builder
  })
  return builder
}

const own = (a: Uint8Array | Uint32Array): ArrayBuffer =>
  a.byteOffset === 0 && a.byteLength === a.buffer.byteLength ? (a.buffer as ArrayBuffer) : (a.slice().buffer as ArrayBuffer)

self.onmessage = async (e: MessageEvent<WorkerRequest>) => {
  const msg = e.data
  if (msg.type === 'cancel') {
    cancelled.add(msg.job)
    return
  }
  const { job } = msg
  try {
    const [b, res] = await Promise.all([loadBuilder(), fetch(msg.url)])
    if (cancelled.delete(job)) return
    // a missing tile: 404/204, or an SPA dev server answering with its HTML page
    if (res.status === 404 || res.status === 204 || (res.headers.get('content-type') ?? '').includes('text/html')) {
      self.postMessage({ type: 'empty', job } satisfies WorkerReply)
      return
    }
    if (!res.ok) throw new Error(`${res.status} ${res.statusText}`)
    const bytes = new Uint8Array(await res.arrayBuffer())
    if (cancelled.delete(job)) return
    const batches = tileBatches(bytes, msg.tile, msg.sourceLayer, msg.batchSize ?? 256)
    if (batches.length === 0) {
      self.postMessage({ type: 'empty', job } satisfies WorkerReply)
      return
    }
    for (let seq = 0; seq < batches.length; seq++) {
      // a newer view may have dropped this tile between batches
      if (cancelled.delete(job)) return
      const t0 = performance.now()
      const input = batches[seq]
      const out = b.build(input.coords, input.ringLens, input.featureRings, input.attrs, input.ids)
      const vertices = own(out.vertices())
      const indices = own(out.indices())
      const stats = { built: out.built(), cacheHits: out.cache_hits(), failed: out.failed(), levels: Array.from(out.levels()), ms: performance.now() - t0 }
      out.free()
      const reply: WorkerReply = { type: 'batch', job, seq, last: seq === batches.length - 1, vertices, indices, features: input.features, stats }
      self.postMessage(reply, [vertices, indices])
    }
  } catch (err) {
    self.postMessage({ type: 'error', job, message: String(err) } satisfies WorkerReply)
  }
}
