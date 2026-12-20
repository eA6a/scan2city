import * as THREE from 'three'
import { hash01 } from '../../lib/grid'
import { floorY, type Inventory, type Unit } from '../../lib/inventory'
import { VILLA } from '../../lib/plans'
import type { Building } from '../../lib/types'
import { DETAILED_VARIANTS, detailedModel } from '../detailed'
import { buildingGeometry, VARIANTS } from '../models'

/**
 * Fits the explorer's floors and homes INSIDE the building as it is drawn, so opening the
 * explorer never changes the building's shape: the model is sliced floor by floor and each
 * floor plate is placed in the largest rectangle that fits its cross-section (round towers,
 * tapering spires and setbacks included).
 */

export interface FloorFit {
  /** Top of the floor slab and storey height (scene units). */
  y: number
  h: number
  /** Scene units per plan metre on this floor, and where the plate centre sits. */
  s: number
  cx: number
  cz: number
}

export interface HouseFit {
  cx: number
  cz: number
  /** Ground box and upper box of the house as modelled. */
  w: number
  d: number
  ux: number
  uz: number
  uw: number
  ud: number
  /** Floor level heights (ground, first, roof) and plan scale inside the ground box. */
  levels: [number, number, number]
  s: number
}

export interface Fit {
  floors: FloorFit[]
  houses: HouseFit[]
  top: number
  /** Footprint span for framing the camera. */
  span: number
}

type P = [number, number]

function hull(pts: P[]): P[] {
  if (pts.length < 3) return pts
  const s = [...pts].sort((a, b) => a[0] - b[0] || a[1] - b[1])
  const cross = (o: P, a: P, b: P) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
  const lower: P[] = []
  for (const p of s) {
    while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], p) <= 0) lower.pop()
    lower.push(p)
  }
  const upper: P[] = []
  for (let i = s.length - 1; i >= 0; i--) {
    const p = s[i]
    while (upper.length >= 2 && cross(upper[upper.length - 2], upper[upper.length - 1], p) <= 0) upper.pop()
    upper.push(p)
  }
  return [...lower.slice(0, -1), ...upper.slice(0, -1)]
}

function area(h: P[]) {
  let a = 0
  for (let i = 0; i < h.length; i++) {
    const [x0, z0] = h[i]
    const [x1, z1] = h[(i + 1) % h.length]
    a += x0 * z1 - x1 * z0
  }
  return Math.abs(a) / 2
}

function centroid(h: P[]): P {
  let a = 0
  let cx = 0
  let cz = 0
  for (let i = 0; i < h.length; i++) {
    const [x0, z0] = h[i]
    const [x1, z1] = h[(i + 1) % h.length]
    const k = x0 * z1 - x1 * z0
    a += k
    cx += (x0 + x1) * k
    cz += (z0 + z1) * k
  }
  if (Math.abs(a) < 1e-9) return h.length ? h[0] : [0, 0]
  return [cx / (3 * a), cz / (3 * a)]
}

/** Inside a convex counter-clockwise polygon (or on its edge). */
function inside(h: P[], x: number, z: number) {
  for (let i = 0; i < h.length; i++) {
    const [x0, z0] = h[i]
    const [x1, z1] = h[(i + 1) % h.length]
    if ((x1 - x0) * (z - z0) - (z1 - z0) * (x - x0) < -1e-9) return false
  }
  return true
}

/** Largest rectangle of the given aspect (w/d), centred at c, that fits the section. */
function fitRect(h: P[], c: P, aspect: number): number {
  let lo = 0
  let hi = 10
  for (let i = 0; i < 32; i++) {
    const m = (lo + hi) / 2
    const hw = (m * aspect) / 2
    const hd = m / 2
    const ok = inside(h, c[0] - hw, c[1] - hd) && inside(h, c[0] + hw, c[1] - hd) && inside(h, c[0] + hw, c[1] + hd) && inside(h, c[0] - hw, c[1] + hd)
    if (ok) lo = m
    else hi = m
  }
  return lo // depth of the rectangle (width = lo * aspect)
}

/** Points where the model's triangles cross each horizontal plane. */
function slice(geo: THREE.BufferGeometry, ys: number[]): P[][] {
  const pos = geo.attributes.position
  const idx = geo.index
  const n = idx ? idx.count : pos.count
  const out: P[][] = ys.map(() => [])
  const yStep = ys.length > 1 ? ys[1] - ys[0] : 1
  const v = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()]
  for (let t = 0; t < n; t += 3) {
    for (let k = 0; k < 3; k++) v[k].fromBufferAttribute(pos, idx ? idx.getX(t + k) : t + k)
    const minY = Math.min(v[0].y, v[1].y, v[2].y)
    const maxY = Math.max(v[0].y, v[1].y, v[2].y)
    const first = Math.max(0, Math.floor((minY - ys[0]) / yStep) + 1)
    const last = Math.min(ys.length - 1, Math.ceil((maxY - ys[0]) / yStep) - 1)
    for (let j = first; j <= last; j++) {
      const y = ys[j]
      for (let k = 0; k < 3; k++) {
        const a = v[k]
        const b = v[(k + 1) % 3]
        if ((a.y - y) * (b.y - y) < 0) {
          const f = (y - a.y) / (b.y - a.y)
          out[j].push([a.x + (b.x - a.x) * f, a.z + (b.z - a.z) * f])
        }
      }
    }
  }
  return out
}

/** The geometry actually on screen for this building in this look. */
export function displayedGeometry(b: Building, realistic: boolean): THREE.BufferGeometry {
  const n = DETAILED_VARIANTS[b.type]
  if (realistic && n) return detailedModel(b.type, Math.floor(hash01(b.id + 'd') * n)).geometry
  return buildingGeometry(b.type, Math.floor(hash01(b.id) * VARIANTS[b.type]))
}

const cache = new Map<string, Fit>()

/** Old behaviour, used when the drawn shape is unknown (an exhibitor's own model). */
function plainFit(inv: Inventory): Fit {
  const floors = Array.from({ length: inv.floors }, (_, i) => ({ y: floorY(inv, i + 1), h: inv.floorHeight * inv.scale, s: inv.scale, cx: 0, cz: 0 }))
  return { floors, houses: [], top: inv.groundHeight * inv.scale + inv.floors * inv.floorHeight * inv.scale, span: Math.max(inv.plate.w, inv.plate.d) * inv.scale }
}

function villaFit(b: Building, realistic: boolean): Fit {
  // the three houses exactly where the villa row draws them
  const variant = realistic ? Math.floor(hash01(b.id + 'd') * 2) : Math.floor(hash01(b.id) * VARIANTS.villa)
  const houses: HouseFit[] = [0, 1, 2].map((i) => {
    const lx = (i - 1) * 1.0
    const m = (i + variant) % 2 === 0 ? 1 : -1
    const w = 0.74
    const d = 0.7
    return { cx: lx, cz: -0.42, w, d, ux: lx - 0.1 * m, uz: -0.5, uw: 0.46, ud: 0.46, levels: [0.03, 0.45, 0.77], s: Math.min(w / VILLA.w, d / VILLA.d) * 0.96 }
  })
  return { floors: [], houses, top: 0.85, span: 3 }
}

export function explorerFit(b: Building, inv: Inventory, realistic: boolean, ownModel: boolean, customGeometry?: THREE.BufferGeometry): Fit {
  if (ownModel && !customGeometry) return inv.style === 'villa' ? villaFit(b, realistic) : plainFit(inv)
  const geo = customGeometry ?? displayedGeometry(b, realistic)
  const key = `${geo.uuid}|${b.id}|${inv.style}|${inv.floors}`
  const hit = cache.get(key)
  if (hit) return hit
  if (inv.style === 'villa') {
    const f = villaFit(b, realistic)
    cache.set(key, f)
    return f
  }
  geo.computeBoundingBox()
  const H = geo.boundingBox!.max.y
  // sample the shape every 2.5 cm of height
  const step = 0.025
  const ys: number[] = []
  for (let y = 0.012; y < H; y += step) ys.push(y)
  const hulls = slice(geo, ys).map(hull)
  const areas = hulls.map(area)
  // ground storey: the podium/shopfront band at the bottom, if the shape changes there
  const base = areas[Math.min(4, areas.length - 1)] || 0
  let bottom = 0.35
  for (let i = 0; i < ys.length && ys[i] < 0.8; i++)
    if (ys[i] > 0.15 && areas[i] < base * 0.85) {
      bottom = ys[i] - step / 2
      break
    }
  // top: the last height where the building still has real floor area (ignores masts and roof kit)
  const maxA = Math.max(...areas.filter((_, i) => ys[i] > bottom), 0.01)
  let top = bottom
  for (let i = 0; i < ys.length; i++) {
    if (ys[i] <= bottom) continue
    if (areas[i] >= Math.max(0.04, maxA * 0.12)) top = ys[i] + step / 2
    else if (ys[i] > bottom + 0.3) break
  }
  const n = inv.floors
  const fh = (top - bottom) / n
  const aspect = inv.plate.w / inv.plate.d
  const floors: FloorFit[] = []
  for (let f = 0; f < n; f++) {
    const y = bottom + f * fh
    // the narrowest section across this storey decides what fits
    let best: { s: number; c: P } | null = null
    for (const yy of [y + fh * 0.15, y + fh * 0.5, y + fh * 0.85]) {
      const j = Math.min(ys.length - 1, Math.max(0, Math.round((yy - 0.012) / step)))
      const h = hulls[j]
      if (h.length < 3) continue
      const c = centroid(h)
      const depth = fitRect(h, c, aspect) * 0.94
      const s = depth / inv.plate.d
      if (!best || s < best.s) best = { s, c }
    }
    const prev = floors[floors.length - 1]
    floors.push(best ? { y, h: fh, s: best.s, cx: best.c[0], cz: best.c[1] } : { y, h: fh, s: prev?.s ?? inv.scale, cx: prev?.cx ?? 0, cz: prev?.cz ?? 0 })
  }
  const box = geo.boundingBox!
  const fit: Fit = { floors, houses: [], top, span: Math.max(box.max.x - box.min.x, box.max.z - box.min.z) }
  cache.set(key, fit)
  return fit
}

/** Plate point (metres) on a floor -> building-local scene point. */
export function fitToLocal(inv: Inventory, f: FloorFit, px: number, pz: number): [number, number] {
  return [f.cx + (px - inv.plate.w / 2) * f.s, f.cz + (pz - inv.plate.d / 2) * f.s]
}

/** Plan metres (u, y, v) of a unit -> building-local scene units. */
export function unitMatrixFit(inv: Inventory, fit: Fit, u: Unit, level = 0): THREE.Matrix4 {
  if (inv.style === 'villa') {
    const h = fit.houses[u.index]
    const s = h.s
    return new THREE.Matrix4().set(s, 0, 0, h.cx - (VILLA.w / 2) * s, 0, s, 0, h.levels[level] + 0.004, 0, 0, s, h.cz - (VILLA.d / 2) * s, 0, 0, 0, 1)
  }
  const f = fit.floors[u.floor - 1]
  const fr = u.frame
  const s = f.s
  const ox = f.cx + (fr.ox - inv.plate.w / 2) * s
  const oz = f.cz + (fr.oz - inv.plate.d / 2) * s
  return new THREE.Matrix4().set(fr.ux * s, 0, fr.vx * s, ox, 0, s, 0, f.y, fr.uz * s, 0, fr.vz * s, oz, 0, 0, 0, 1)
}

/** Centre of a home (building-local), at its floor level. */
export function unitCentreFit(inv: Inventory, fit: Fit, u: Unit): [number, number, number] {
  if (inv.style === 'villa') {
    const h = fit.houses[u.index]
    return [h.cx, 0, h.cz]
  }
  const f = fit.floors[u.floor - 1]
  const r = u.slot.rect
  const [x, z] = fitToLocal(inv, f, r.x + r.w / 2, r.z + r.d / 2)
  return [x, f.y, z]
}
