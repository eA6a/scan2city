import * as THREE from 'three'
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js'
import type { Opening, Plan, Room, RoomKind, Wall } from '../lib/plans'

/**
 * Geometry for a floor plan, in plan metres: x = u (along the facade), z = v (inward), y up.
 * Shared by the building explorer (low cut walls) and the walk-through (full-height rooms).
 */

export interface WallOptions {
  /** Wall height (m). Openings above it are simply cut off, like an architectural section. */
  height: number
  exteriorThickness?: number
  interiorThickness?: number
  /** Colour of the wall faces and of the cut top. */
  face?: THREE.ColorRepresentation
  cap?: THREE.ColorRepresentation
  /** Vertical offset for the level (m). */
  y?: number
}

const tmpColor = new THREE.Color()

/** Accumulates axis-aligned boxes with per-face colours into one geometry. */
export class BoxSoup {
  pos: number[] = []
  nrm: number[] = []
  col: number[] = []
  uv: number[] = []

  /** Box from (x0,y0,z0) to (x1,y1,z1); `top` colours the upper face. `bottom` adds the underside. */
  box(x0: number, y0: number, z0: number, x1: number, y1: number, z1: number, side: THREE.ColorRepresentation, top: THREE.ColorRepresentation = side, bottom = false) {
    if (x1 - x0 < 1e-4 || y1 - y0 < 1e-4 || z1 - z0 < 1e-4) return
    const s = tmpColor.set(side).toArray()
    const t = new THREE.Color(top).toArray()
    const q = (a: number[], b: number[], c: number[], d: number[], n: number[], color: number[], uvw: [number, number]) => {
      this.pos.push(...a, ...b, ...c, ...a, ...c, ...d)
      for (let i = 0; i < 6; i++) {
        this.nrm.push(...n)
        this.col.push(...color)
      }
      const [uw, vh] = uvw
      this.uv.push(0, 0, uw, 0, uw, vh, 0, 0, uw, vh, 0, vh)
    }
    const dx = x1 - x0
    const dy = y1 - y0
    const dz = z1 - z0
    q([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [0, 0, 1], s, [dx, dy])
    q([x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [0, 0, -1], s, [dx, dy])
    q([x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [1, 0, 0], s, [dz, dy])
    q([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [-1, 0, 0], s, [dz, dy])
    q([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0], [0, 1, 0], t, [dx, dz])
    if (bottom) q([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], [0, -1, 0], s, [dx, dz])
  }

  /** Horizontal rectangle facing up (or down) at height y. */
  plane(x0: number, z0: number, x1: number, z1: number, y: number, color: THREE.ColorRepresentation, down = false) {
    const c = tmpColor.set(color).toArray()
    const a = [x0, y, z1]
    const b = [x1, y, z1]
    const cc = [x1, y, z0]
    const d = [x0, y, z0]
    if (down) this.pos.push(...a, ...cc, ...b, ...a, ...d, ...cc)
    else this.pos.push(...a, ...b, ...cc, ...a, ...cc, ...d)
    for (let i = 0; i < 6; i++) {
      this.nrm.push(0, down ? -1 : 1, 0)
      this.col.push(...c)
    }
    // world-scaled UVs (metres) so textures tile at real size
    if (down) this.uv.push(x0, z1, x1, z0, x1, z1, x0, z1, x0, z0, x1, z0)
    else this.uv.push(x0, z1, x1, z1, x1, z0, x0, z1, x1, z0, x0, z0)
  }

  /** Upright cylinder (or cone) with a top cap; `seg` sides. */
  cyl(x: number, y0: number, z: number, r0: number, r1: number, h: number, color: THREE.ColorRepresentation, seg = 10) {
    const c = tmpColor.set(color).toArray()
    const y1 = y0 + h
    const slope = (r0 - r1) / Math.max(h, 1e-4)
    for (let i = 0; i < seg; i++) {
      const a0 = (i / seg) * Math.PI * 2
      const a1 = ((i + 1) / seg) * Math.PI * 2
      const p = (a: number, r: number, y: number) => [x + Math.cos(a) * r, y, z + Math.sin(a) * r]
      const n = (a: number) => {
        const v = new THREE.Vector3(Math.cos(a), slope, Math.sin(a)).normalize()
        return [v.x, v.y, v.z]
      }
      this.pos.push(...p(a0, r0, y0), ...p(a1, r1, y1), ...p(a1, r0, y0), ...p(a0, r0, y0), ...p(a0, r1, y1), ...p(a1, r1, y1))
      this.nrm.push(...n(a0), ...n(a1), ...n(a1), ...n(a0), ...n(a0), ...n(a1))
      for (let k = 0; k < 6; k++) this.col.push(...c)
      this.uv.push(0, 0, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1)
      if (r1 > 0.001) {
        this.pos.push(x, y1, z, ...p(a1, r1, y1), ...p(a0, r1, y1))
        this.nrm.push(0, 1, 0, 0, 1, 0, 0, 1, 0)
        for (let k = 0; k < 3; k++) this.col.push(...c)
        this.uv.push(0.5, 0.5, 1, 0, 0, 0)
      }
    }
  }

  geometry(): THREE.BufferGeometry | null {
    if (!this.pos.length) return null
    const g = new THREE.BufferGeometry()
    g.setAttribute('position', new THREE.Float32BufferAttribute(this.pos, 3))
    g.setAttribute('normal', new THREE.Float32BufferAttribute(this.nrm, 3))
    g.setAttribute('color', new THREE.Float32BufferAttribute(this.col, 3))
    g.setAttribute('uv', new THREE.Float32BufferAttribute(this.uv, 2))
    g.computeBoundingSphere()
    return g
  }
}

const onWall = (w: Wall, o: Opening) => o.level === w.level && o.axis === w.axis && Math.abs(o.at - w.at) < 1e-6 && o.from >= w.from - 1e-6 && o.to <= w.to + 1e-6

/** Wall boxes for one level, with door and window openings cut out. */
export function wallSoup(plan: Plan, level: number, opts: WallOptions, soup = new BoxSoup()) {
  const H = opts.height
  const te = opts.exteriorThickness ?? 0.24
  const ti = opts.interiorThickness ?? 0.12
  const face = opts.face ?? '#f4f1ec'
  const cap = opts.cap ?? '#3a3631'
  const y0 = opts.y ?? 0
  for (const w of plan.walls) {
    if (w.level !== level) continue
    const t = w.exterior ? te : ti
    const ops = plan.openings.filter((o) => onWall(w, o)).sort((a, b) => a.from - b.from)
    // extend into the corners so walls meet without gaps (outside walls wrap the outer corner)
    const ext = w.exterior ? t : t / 2
    const from = w.from - ext
    const to = w.to + ext
    const seg = (a: number, b: number, ya: number, yb: number) => {
      if (yb > H) yb = H
      if (yb - ya < 0.01 || b - a < 0.01) return
      const off = w.exterior ? (w.rooms[0] && isInsideLower(plan, w) ? t / 2 : -t / 2) : 0
      // exterior walls sit just outside the rooms they enclose
      const c = w.at + off
      if (w.axis === 'u') soup.box(a, y0 + ya, c - t / 2, b, y0 + yb, c + t / 2, face, cap)
      else soup.box(c - t / 2, y0 + ya, a, c + t / 2, y0 + yb, b, face, cap)
    }
    let cur = from
    for (const o of ops) {
      seg(cur, o.from, 0, H)
      if (o.sill > 0) seg(o.from, o.to, 0, o.sill)
      seg(o.from, o.to, o.head, H)
      cur = o.to
    }
    seg(cur, to, 0, H)
  }
  return soup
}

/** True when the room that owns an exterior wall lies on the low side of the wall line. */
function isInsideLower(plan: Plan, w: Wall) {
  const r = plan.rooms.find((x) => x.id === w.rooms[0])
  if (!r) return false
  return w.axis === 'u' ? r.v + r.d / 2 < w.at : r.u + r.w / 2 < w.at
}

export const FLOOR_TINT: Record<RoomKind, string> = {
  living: '#d8b98f',
  bedroom: '#dcc29c',
  master: '#d6b78c',
  kitchen: '#e4e1db',
  bath: '#c9d3d8',
  guestwc: '#c9d3d8',
  entry: '#e8e2d8',
  hall: '#e8e2d8',
  balcony: '#c4b8a6',
  maid: '#e4e1db',
  laundry: '#d9dcde',
  store: '#e4e1db',
  majlis: '#e9dfcf',
  dining: '#d8b98f',
  family: '#d8b98f',
  stairs: '#e8e2d8',
  terrace: '#cdbfa9',
  garden: '#9fbf7a',
}

/** Coloured floor plates for the rooms of one level (explorer plan view). */
export function floorSoup(plan: Plan, level: number, y = 0, soup = new BoxSoup(), tint: Partial<Record<RoomKind, string>> = FLOOR_TINT) {
  for (const r of plan.rooms) {
    if (r.level !== level) continue
    if (r.kind === 'garden') continue
    soup.plane(r.u, r.v, r.u + r.w, r.v + r.d, y, tint[r.kind] ?? '#e5e0d8')
  }
  return soup
}

/** Glass for windows and glass doors (one geometry, transparent material). */
export function glassSoup(plan: Plan, level: number, height: number, y = 0, soup = new BoxSoup()) {
  for (const o of plan.openings) {
    if (o.level !== level || (o.type !== 'window' && o.type !== 'glassdoor')) continue
    const top = Math.min(o.head, height)
    if (top - o.sill < 0.05) continue
    const t = 0.02
    if (o.axis === 'u') soup.box(o.from, y + o.sill, o.at - t, o.to, y + top, o.at + t, '#ffffff')
    else soup.box(o.at - t, y + o.sill, o.from, o.at + t, y + top, o.to, '#ffffff')
  }
  return soup
}

export const roomCentre = (r: Room): [number, number] => [r.u + r.w / 2, r.v + r.d / 2]

export function merge(list: (THREE.BufferGeometry | null)[]): THREE.BufferGeometry | null {
  const gs = list.filter((g): g is THREE.BufferGeometry => !!g)
  if (!gs.length) return null
  if (gs.length === 1) return gs[0]
  const m = mergeGeometries(gs, false)
  gs.forEach((g) => g.dispose())
  return m
}
