import * as THREE from 'three'
import { GRID } from './buildings'
import { key, parseKey } from './grid'
import type { Curve, Layout } from './types'

/** Half the asphalt width of an avenue, in grid units (1 unit = 1 cell). */
export const AVENUE_HALF = 0.52
/** Cells within this distance of the centreline count as occupied. */
const CLEARANCE = 0.62

/** Grid point (0..GRID) -> world x/z (grid centred on the origin). */
export const gridToWorld = ([x, z]: [number, number], size = GRID): [number, number] => [x - size / 2, z - size / 2]

/** Evenly spaced points along the smoothed road, in world space (y = 0). */
export function sampleCurve(pts: [number, number][], step = 0.12, size = GRID): THREE.Vector3[] {
  const v = pts.map((p) => {
    const [x, z] = gridToWorld(p, size)
    return new THREE.Vector3(x, 0, z)
  })
  if (v.length < 2) return v
  const curve = v.length === 2 ? new THREE.LineCurve3(v[0], v[1]) : new THREE.CatmullRomCurve3(v, false, 'centripetal')
  const n = Math.max(2, Math.ceil(curve.getLength() / step))
  return curve.getSpacedPoints(n)
}

/** Cells the road passes over (grid keys). */
export function curveCells(pts: [number, number][], size = GRID): Set<string> {
  const out = new Set<string>()
  for (const p of sampleCurve(pts, 0.2, size)) {
    const gx = p.x + size / 2
    const gz = p.z + size / 2
    for (let x = Math.floor(gx - CLEARANCE); x <= Math.floor(gx + CLEARANCE); x++) {
      for (let z = Math.floor(gz - CLEARANCE); z <= Math.floor(gz + CLEARANCE); z++) {
        if (x < 0 || z < 0 || x >= size || z >= size) continue
        // distance from the sample to the cell's nearest point
        const dx = Math.max(x - gx, 0, gx - (x + 1))
        const dz = Math.max(z - gz, 0, gz - (z + 1))
        if (Math.hypot(dx, dz) < CLEARANCE - 0.22) out.add(key(x, z))
      }
    }
  }
  return out
}

export function allCurveCells(curves: Curve[], size = GRID): Set<string> {
  const out = new Set<string>()
  for (const c of curves) for (const k of curveCells(c.pts, size)) out.add(k)
  return out
}

/**
 * Snap a pointer position to something worth connecting to: an existing avenue end,
 * a grid road tile centre, or a cell edge midpoint; otherwise a quarter-cell grid.
 */
export function snapPoint(layout: Layout, gx: number, gz: number, draft: [number, number][] = []): [number, number] {
  const size = layout.gridSize ?? GRID
  let best: [number, number] | null = null
  let bestD = 0.7
  const consider = (p: [number, number]) => {
    const d = Math.hypot(p[0] - gx, p[1] - gz)
    if (d < bestD) {
      bestD = d
      best = p
    }
  }
  for (const c of layout.curves) {
    consider(c.pts[0])
    consider(c.pts[c.pts.length - 1])
  }
  if (draft.length > 2) consider(draft[0]) // close a loop
  for (const k of layout.roads) {
    const [x, z] = parseKey(k)
    consider([x + 0.5, z + 0.5])
  }
  if (best) return best
  const q = (v: number) => Math.min(Math.max(Math.round(v * 4) / 4, 0), size)
  return [q(gx), q(gz)]
}

/** Total length in cells (= metres / cell size). */
export function curveLength(pts: [number, number][], size = GRID) {
  const s = sampleCurve(pts, 0.25, size)
  let l = 0
  for (let i = 1; i < s.length; i++) l += s[i].distanceTo(s[i - 1])
  return l
}
