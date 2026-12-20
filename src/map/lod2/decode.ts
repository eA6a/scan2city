/**
 * MLT tile -> LoD2 batch input, with MapLibre's reference MLT decoder. Each feature is drawn by
 * one tile only: the tile holding its centre (footprints are written whole into every tile they
 * touch), so neighbours never draw a building twice and no cross-tile bookkeeping is needed.
 */
import { decodeTile } from '@maplibre/mlt'
import { tileToLocal, type TileID } from './tileMath'

export const ATTRS = 8
/** `RoofShape::ALL` order in mpt-lod2: the shape code is the index. */
export const SHAPES = ['flat', 'skillion', 'gabled', 'hipped', 'pyramidal', 'half-hipped', 'mansard'] as const
const ALIASES: Record<string, number> = { gable: 2, hip: 3, half_hipped: 5, gambrel: 5, dome: 4, onion: 4, round: 3, saltbox: 2 }

export function shapeCode(s: unknown): number {
  if (typeof s !== 'string') return Number.NaN
  const i = (SHAPES as readonly string[]).indexOf(s)
  return i >= 0 ? i : (ALIASES[s] ?? Number.NaN)
}

export interface FeatureProps {
  id: number
  properties: Record<string, unknown>
}

/** Batch input in SoA arrays, the layout `Lod2Builder.build` takes. */
export interface BatchInput {
  coords: Float64Array
  ringLens: Uint32Array
  featureRings: Uint32Array
  attrs: Float32Array
  ids: Uint32Array
  features: FeatureProps[]
}

const num = (v: unknown, d = Number.NaN) => (typeof v === 'number' && Number.isFinite(v) ? v : typeof v === 'bigint' ? Number(v) : d)

type Ring = { x: number; y: number }[]

function polygonsOf(geometry: unknown): Ring[][] {
  // the reference decoder gives GeoJSON-like rings of {x, y} (tile units)
  const g = geometry as { type?: number | string; coordinates?: unknown }
  const c = g?.coordinates as unknown
  if (!Array.isArray(c) || c.length === 0) return []
  const isPoint = (p: unknown) => p != null && typeof (p as { x?: unknown }).x === 'number'
  // Polygon: Ring[]; MultiPolygon: Ring[][]
  if (Array.isArray(c[0]) && isPoint((c[0] as unknown[])[0])) return [c as Ring[]]
  return c as Ring[][]
}

/** Split a decoded tile into batches of `batchSize` features (most important first: the tiler's order). */
export function tileBatches(bytes: Uint8Array, tile: TileID, sourceLayer: string, batchSize = 256): BatchInput[] {
  const tables = decodeTile(bytes)
  const out: BatchInput[] = []
  for (const table of tables) {
    if (table.name !== sourceLayer) continue
    const extent = table.extent || 4096
    const local = tileToLocal(tile, extent)
    const features = table.getFeatures()
    let cur: { coords: number[]; ringLens: number[]; featureRings: number[]; attrs: number[]; ids: number[]; features: FeatureProps[] } | null = null
    let index = 0
    const flush = () => {
      if (!cur || cur.features.length === 0) return
      out.push({
        coords: Float64Array.from(cur.coords),
        ringLens: Uint32Array.from(cur.ringLens),
        featureRings: Uint32Array.from(cur.featureRings),
        attrs: Float32Array.from(cur.attrs),
        ids: Uint32Array.from(cur.ids),
        features: cur.features,
      })
      cur = null
    }
    for (const f of features) {
      const polys = polygonsOf(f.geometry)
      if (polys.length === 0) continue
      // owner tile: the one holding the outer ring's vertex mean
      const outer = polys[0][0]
      if (!outer || outer.length < 3) continue
      let mx = 0
      let my = 0
      for (const p of outer) {
        mx += p.x
        my += p.y
      }
      mx /= outer.length
      my /= outer.length
      if (mx < 0 || my < 0 || mx >= extent || my >= extent) continue
      const p = f.properties
      const height = num(p.height, num(p.height_m, 6))
      const minHeight = num(p.min_height, 0)
      const shape = shapeCode(p['roof:shape'])
      cur ??= { coords: [], ringLens: [], featureRings: [], attrs: [], ids: [], features: [] }
      // each polygon of a multipolygon is its own LoD2 feature sharing the index
      for (const poly of polys) {
        let rings = 0
        for (const ring of poly) {
          // drop the closing point
          const n = ring.length > 1 && ring[0].x === ring[ring.length - 1].x && ring[0].y === ring[ring.length - 1].y ? ring.length - 1 : ring.length
          if (n < 3) continue
          for (let k = 0; k < n; k++) {
            const [x, y] = local(ring[k].x, ring[k].y)
            cur.coords.push(x, y)
          }
          cur.ringLens.push(n)
          rings++
        }
        if (rings === 0) continue
        cur.featureRings.push(rings)
        cur.attrs.push(height, minHeight, num(p['roof:height'], 0), num(p['roof:direction']), num(p['roof:angle']), shape, p['roof:orientation'] === 'across' ? 1 : 0, 0)
        cur.ids.push(index)
      }
      cur.features.push({ id: num(f.id, index), properties: p })
      index++
      if (cur.features.length >= batchSize) flush()
    }
    flush()
  }
  return out
}
