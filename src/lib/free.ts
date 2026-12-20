import { AVENUE_HALF, sampleCurve } from './curves'
import { BUILDINGS, GRID } from './buildings'
import { key, parseKey } from './grid'
import type { Building, BuildingType, Curve, Layout } from './types'

/**
 * Free placement: buildings at any position and angle, snapping to roads like a city builder.
 * Everything here is in grid units (0..GRID); world = grid - GRID/2.
 */

export interface OBB {
  cx: number
  cz: number
  hw: number
  hd: number
  /** rotation about +y (three.js convention): local x -> (cos, -sin), local z -> (sin, cos) */
  rot: number
}

const axes = (o: OBB) => {
  const c = Math.cos(o.rot)
  const s = Math.sin(o.rot)
  return { ax: [c, -s] as const, az: [s, c] as const }
}

/** Collision box: a little smaller than the cells so buildings can sit side by side. */
export function obbFor(type: BuildingType, cx: number, cz: number, rot: number, inset = 0.06): OBB {
  const { w, d } = BUILDINGS[type]
  return { cx, cz, hw: w / 2 - inset, hd: d / 2 - inset, rot }
}

export function buildingOBB(b: Building): OBB {
  const { w, d } = BUILDINGS[b.type]
  return b.fx !== undefined && b.fz !== undefined ? obbFor(b.type, b.fx, b.fz, b.rot ?? 0) : obbFor(b.type, b.x + w / 2, b.z + d / 2, 0)
}

export function corners(o: OBB): [number, number][] {
  const { ax, az } = axes(o)
  return [
    [1, 1],
    [1, -1],
    [-1, -1],
    [-1, 1],
  ].map(([i, j]) => [o.cx + ax[0] * o.hw * i + az[0] * o.hd * j, o.cz + ax[1] * o.hw * i + az[1] * o.hd * j])
}

/** Separating-axis test for two oriented rectangles. */
export function overlaps(a: OBB, b: OBB): boolean {
  const A = axes(a)
  const B = axes(b)
  const dx = b.cx - a.cx
  const dz = b.cz - a.cz
  for (const n of [A.ax, A.az, B.ax, B.az]) {
    const ra = a.hw * Math.abs(A.ax[0] * n[0] + A.ax[1] * n[1]) + a.hd * Math.abs(A.az[0] * n[0] + A.az[1] * n[1])
    const rb = b.hw * Math.abs(B.ax[0] * n[0] + B.ax[1] * n[1]) + b.hd * Math.abs(B.az[0] * n[0] + B.az[1] * n[1])
    if (Math.abs(dx * n[0] + dz * n[1]) >= ra + rb) return false
  }
  return true
}

export function distanceToOBB(o: OBB, px: number, pz: number): number {
  const { ax, az } = axes(o)
  const vx = px - o.cx
  const vz = pz - o.cz
  const lx = Math.abs(vx * ax[0] + vz * ax[1]) - o.hw
  const lz = Math.abs(vx * az[0] + vz * az[1]) - o.hd
  return Math.hypot(Math.max(lx, 0), Math.max(lz, 0))
}

const cellOBB = (x: number, z: number, shrink = 0): OBB => ({ cx: x + 0.5, cz: z + 0.5, hw: 0.5 - shrink, hd: 0.5 - shrink, rot: 0 })

/** Grid cells a free building covers (used by painting and grid placement). */
export function obbCells(o: OBB, size = GRID): [number, number][] {
  const cs = corners(o)
  const xs = cs.map((c) => c[0])
  const zs = cs.map((c) => c[1])
  const out: [number, number][] = []
  for (let x = Math.max(0, Math.floor(Math.min(...xs))); x <= Math.min(size - 1, Math.floor(Math.max(...xs))); x++)
    for (let z = Math.max(0, Math.floor(Math.min(...zs))); z <= Math.min(size - 1, Math.floor(Math.max(...zs))); z++)
      if (overlaps(o, cellOBB(x, z, 0.12))) out.push([x, z])
  return out
}

const SPATIAL_BUCKET_SIZE = 3

interface SpatialPoint {
  x: number
  z: number
  order: number
}

interface AvenueSample extends SpatialPoint {
  tx: number
  tz: number
}

interface SpatialIndex<T extends SpatialPoint> {
  buckets: Map<string, T[]>
}

function bucketKey(x: number, z: number) {
  return `${Math.floor(x / SPATIAL_BUCKET_SIZE)},${Math.floor(z / SPATIAL_BUCKET_SIZE)}`
}

function makeSpatialIndex<T extends SpatialPoint>(points: T[]): SpatialIndex<T> {
  const buckets = new Map<string, T[]>()
  for (const point of points) {
    const bucket = bucketKey(point.x, point.z)
    const entries = buckets.get(bucket)
    if (entries) entries.push(point)
    else buckets.set(bucket, [point])
  }
  return { buckets }
}

function querySpatial<T extends SpatialPoint>(index: SpatialIndex<T>, minX: number, minZ: number, maxX: number, maxZ: number): T[] {
  const found: T[] = []
  for (let x = Math.floor(minX / SPATIAL_BUCKET_SIZE); x <= Math.floor(maxX / SPATIAL_BUCKET_SIZE); x++) {
    for (let z = Math.floor(minZ / SPATIAL_BUCKET_SIZE); z <= Math.floor(maxZ / SPATIAL_BUCKET_SIZE); z++) {
      const entries = index.buckets.get(`${x},${z}`)
      if (entries) {
        for (const point of entries) {
          if (point.x >= minX && point.x <= maxX && point.z >= minZ && point.z <= maxZ) found.push(point)
        }
      }
    }
  }
  return found.sort((a, b) => a.order - b.order)
}

let sampleCache: { curves: Curve[]; size: number; index: SpatialIndex<AvenueSample> } | null = null
function avenueIndex(curves: Curve[], size: number) {
  if (sampleCache?.curves === curves && sampleCache.size === size) return sampleCache.index
  const pts: AvenueSample[] = []
  for (const c of curves) {
    const s = sampleCurve(c.pts, 0.15, size)
    for (let i = 0; i < s.length; i++) {
      const a = s[Math.max(i - 1, 0)]
      const b = s[Math.min(i + 1, s.length - 1)]
      const l = Math.hypot(b.x - a.x, b.z - a.z) || 1
      pts.push({ x: s[i].x + size / 2, z: s[i].z + size / 2, tx: (b.x - a.x) / l, tz: (b.z - a.z) / l, order: pts.length })
    }
  }
  sampleCache = { curves, size, index: makeSpatialIndex(pts) }
  return sampleCache.index
}

interface RoadSample extends SpatialPoint {
  cellX: number
  cellZ: number
}

let roadCache: { roads: string[]; length: number; set: Set<string>; index: SpatialIndex<RoadSample> } | null = null
function roadIndex(roads: string[]) {
  if (roadCache?.roads === roads && roadCache.length === roads.length) return roadCache
  const points = roads.map((road, order) => {
    const [cellX, cellZ] = parseKey(road)
    return { cellX, cellZ, x: cellX + 0.5, z: cellZ + 0.5, order }
  })
  roadCache = { roads, length: roads.length, set: new Set(roads), index: makeSpatialIndex(points) }
  return roadCache
}

function bounds(o: OBB) {
  const cs = corners(o)
  return {
    minX: Math.min(...cs.map(([x]) => x)),
    minZ: Math.min(...cs.map(([, z]) => z)),
    maxX: Math.max(...cs.map(([x]) => x)),
    maxZ: Math.max(...cs.map(([, z]) => z)),
  }
}

/** Is this spot free of buildings, grid roads and avenues, and inside the plot? */
export function canPlaceFree(layout: Layout, o: OBB, ignoreId?: string): boolean {
  const size = layout.gridSize ?? GRID
  if (corners(o).some(([x, z]) => x < -0.01 || z < -0.01 || x > size + 0.01 || z > size + 0.01)) return false
  for (const b of layout.buildings) {
    if (b.id === ignoreId) continue
    // avenues and roundabouts may meet; buildings may not
    if (overlaps(o, buildingOBB(b))) return false
  }
  const roadData = roadIndex(layout.roads)
  const box = bounds(o)
  for (const road of querySpatial(roadData.index, box.minX - 0.5, box.minZ - 0.5, box.maxX + 0.5, box.maxZ + 0.5)) {
    if (overlaps(o, cellOBB(road.cellX, road.cellZ, 0.06))) return false
  }
  const clearance = AVENUE_HALF + 0.1
  const avenueData = avenueIndex(layout.curves, size)
  for (const p of querySpatial(avenueData, box.minX - clearance, box.minZ - clearance, box.maxX + clearance, box.maxZ + clearance)) {
    if (distanceToOBB(o, p.x, p.z) < clearance) return false
  }
  return true
}

export interface FreeSolution {
  cx: number
  cz: number
  rot: number
  ok: boolean
  /** Snapped to a road edge. */
  aligned: boolean
}

const halfAlong = (o: OBB, nx: number, nz: number) => {
  const { ax, az } = axes(o)
  return o.hw * Math.abs(ax[0] * nx + ax[1] * nz) + o.hd * Math.abs(az[0] * nx + az[1] * nz)
}

/**
 * Where a building goes for a pointer at (gx, gz): hug the nearest road (rotate to follow it,
 * slide back to the pavement edge), otherwise sit under the pointer at the manual angle.
 */
export function solveFree(layout: Layout, type: BuildingType, gx: number, gz: number, manualRot: number, ignoreId?: string, align = true): FreeSolution {
  const base = obbFor(type, gx, gz, manualRot)
  let best: { dist: number; cx: number; cz: number; rot: number } | null = null
  // Against a road only quarter turns make sense (which face looks at the street).
  const quarter = Math.round(manualRot / (Math.PI / 2)) * (Math.PI / 2)

  if (align) {
    // curved avenues
    const avenueData = avenueIndex(layout.curves, layout.gridSize ?? GRID)
    for (const p of querySpatial(avenueData, gx - 2.4, gz - 2.4, gx + 2.4, gz + 2.4)) {
      const d = Math.hypot(gx - p.x, gz - p.z)
      if (d > 2.4 || (best && d >= best.dist)) continue
      let nx = -p.tz
      let nz = p.tx
      if ((gx - p.x) * nx + (gz - p.z) * nz < 0) {
        nx = -nx
        nz = -nz
      }
      const rot = Math.atan2(-p.tz, p.tx) + quarter
      const e = halfAlong({ ...base, rot }, nx, nz)
      const along = (gx - p.x) * p.tx + (gz - p.z) * p.tz
      best = { dist: d, rot, cx: p.x + nx * (AVENUE_HALF + 0.2 + e) + p.tx * along, cz: p.z + nz * (AVENUE_HALF + 0.2 + e) + p.tz * along }
    }
    // straight grid roads: face the nearest road cell's edge
    const roads = roadIndex(layout.roads)
    const fx = Math.floor(gx)
    const fz = Math.floor(gz)
    if (!roads.set.has(key(fx, fz))) {
      for (const road of querySpatial(roads.index, gx - 2.2, gz - 2.2, gx + 2.2, gz + 2.2)) {
        const { cellX: x, cellZ: z } = road
        const dx = gx - road.x
        const dz = gz - road.z
        const d = Math.hypot(dx, dz)
        if (d > 2.2 || (best && d >= best.dist)) continue
        const horizontal = Math.abs(dx) > Math.abs(dz)
        const nx = horizontal ? Math.sign(dx) : 0
        const nz = horizontal ? 0 : Math.sign(dz)
        const rot = (horizontal ? Math.PI / 2 : 0) + quarter
        const e = halfAlong({ ...base, rot }, nx, nz)
        best = horizontal
          ? { dist: d, rot, cx: x + 0.5 + nx * (0.5 + 0.08 + e), cz: gz }
          : { dist: d, rot, cx: gx, cz: z + 0.5 + nz * (0.5 + 0.08 + e) }
      }
    }
  }

  const sol = best ? { cx: best.cx, cz: best.cz, rot: best.rot, aligned: true } : { cx: Math.round(gx * 10) / 10, cz: Math.round(gz * 10) / 10, rot: manualRot, aligned: false }
  return { ...sol, ok: canPlaceFree(layout, obbFor(type, sol.cx, sol.cz, sol.rot), ignoreId) }
}
