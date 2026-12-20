import { use } from 'react'
import * as THREE from 'three'
import type { DecodedTile } from './decode'
import { buildTileObject, type BuildOptions } from './gpu'
import type { MptTileset, MptTileNode } from './tileset'

/**
 * Loads MPT3D tiles on a small pool of workers (decode never blocks rendering), with a
 * main-thread fallback where workers aren't available.
 */

type Pending = { resolve: (t: DecodedTile) => void; reject: (e: Error) => void }

class TilePool {
  private workers: Worker[] = []
  private pending = new Map<number, Pending>()
  private next = 0
  private disabled = typeof Worker === 'undefined'

  private worker(): Worker | null {
    if (this.disabled) return null
    if (!this.workers.length) {
      const n = Math.max(1, Math.min(4, (globalThis.navigator?.hardwareConcurrency ?? 4) - 1))
      try {
        for (let i = 0; i < n; i++) {
          const w = new Worker(new URL('../workers/mpt.worker.ts', import.meta.url), { type: 'module' })
          w.onmessage = (e: MessageEvent<{ id: number; ok: boolean; tile?: DecodedTile; error?: string }>) => {
            const p = this.pending.get(e.data.id)
            if (!p) return
            this.pending.delete(e.data.id)
            if (e.data.ok) p.resolve(e.data.tile!)
            else p.reject(new Error(e.data.error))
          }
          this.workers.push(w)
        }
      } catch {
        this.disabled = true
        return null
      }
    }
    return this.workers[this.next++ % this.workers.length]
  }

  async decode(url: string): Promise<DecodedTile> {
    const w = this.worker()
    if (!w) {
      const { decodeTileBytes } = await import('./decode')
      const res = await fetch(url)
      if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`)
      return decodeTileBytes(new Uint8Array(await res.arrayBuffer()))
    }
    const id = this.next++
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject })
      w.postMessage({ id, url })
    })
  }
}

export const tilePool = new TilePool()

export async function loadTile(url: string, opts?: BuildOptions): Promise<{ object: THREE.Group; bytes: number }> {
  const t = await tilePool.decode(url)
  const object = buildTileObject(t, { ...opts, images: t.images })
  return { object, bytes: t.buffer.byteLength + t.images.flat().reduce((s, b) => s + (b ? b.width * b.height * 4 : 0), 0) }
}

const tilesets = new Map<string, Promise<MptTileset>>()

export function loadTileset(url: string): Promise<MptTileset> {
  let p = tilesets.get(url)
  if (!p) {
    p = fetch(url).then(async (res) => {
      if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`)
      const ts = (await res.json()) as MptTileset
      if (ts.format !== 'mpt-tileset') throw new Error(`${url} isn’t an MPT3D tileset`)
      return ts
    })
    p.catch(() => tilesets.delete(url))
    tilesets.set(url, p)
  }
  return p
}

export const resolveUrl = (base: string, rel: string) => new URL(rel, new URL(base, globalThis.location?.href ?? 'http://localhost/')).href

export const isMptUrl = (url: string) => /\.mpt(\?|#|$)/i.test(url) || /tileset\.json(\?|#|$)/i.test(url)

/** Finest content of a tileset (follows the first child down: a model's LOD chain ends at full detail). */
function finest(node: MptTileNode): string | undefined {
  let best = node.content
  for (const c of node.children ?? []) best = finest(c) ?? best
  return best
}

const models = new Map<string, Promise<THREE.Group>>()

/** A whole model, for placing like a glTF scene (`.mpt` tile, or a model tileset at full detail). */
export function loadMptModel(url: string): Promise<THREE.Group> {
  let p = models.get(url)
  if (!p) {
    p = (async () => {
      let tileUrl = url
      if (/tileset\.json(\?|#|$)/i.test(url)) {
        const content = finest((await loadTileset(url)).root)
        if (!content) throw new Error(`${url} has no tile content`)
        tileUrl = resolveUrl(url, content)
      }
      return (await loadTile(tileUrl)).object
    })()
    p.catch(() => models.delete(url))
    models.set(url, p)
  }
  return p
}

/** Suspends like drei's useGLTF; returns the shared scene (clone it before changing it). */
export function useMptModel(url: string): THREE.Group {
  return use(loadMptModel(url))
}

useMptModel.preload = (url: string) => void loadMptModel(url).catch(() => undefined)
