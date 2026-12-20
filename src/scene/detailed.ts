import * as THREE from 'three'
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js'
import type { BuildingType } from '../lib/types'
import { BAY, BAYS, FLOOR, FLOORS, buildingAtlasMaterial, facadeAtlas, surfaceOf, type Style } from './facades'

/**
 * Detailed, textured buildings for the Realistic look: several designs per type with
 * real facades (glass, limestone, brick, white balconies, Gulf sand), shopfront podiums
 * and busy roofs. Faces carry world-scaled UVs so every window is the same real size.
 */

type Parts = Map<Style, THREE.BufferGeometry[]>

class Kit {
  parts: Parts = new Map()
  top = 0

  private push(style: Style, pos: number[], nrm: number[], uv: number[]) {
    const g = new THREE.BufferGeometry()
    g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3))
    g.setAttribute('normal', new THREE.Float32BufferAttribute(nrm, 3))
    g.setAttribute('uv', new THREE.Float32BufferAttribute(uv, 2))
    const list = this.parts.get(style) ?? []
    list.push(g)
    this.parts.set(style, list)
  }

  /** Box resting on y. Sides use the facade style; the top uses `topStyle`. */
  box(w: number, h: number, d: number, x: number, y: number, z: number, style: Style, topStyle: Style = 'roof', uOffset = 0) {
    const pos: number[] = []
    const nrm: number[] = []
    const uv: number[] = []
    const x0 = x - w / 2
    const x1 = x + w / 2
    const z0 = z - d / 2
    const z1 = z + d / 2
    const y1 = y + h
    const U = BAY * BAYS
    const V = FLOOR * FLOORS
    const quad = (a: number[], b: number[], c: number[], dd: number[], n: number[], ua: number[], ub: number[], uc: number[], ud: number[]) => {
      pos.push(...a, ...b, ...c, ...a, ...c, ...dd)
      for (let i = 0; i < 6; i++) nrm.push(...n)
      uv.push(...ua, ...ub, ...uc, ...ua, ...uc, ...ud)
    }
    const side = (ax: number, az: number, bx: number, bz: number, n: number[]) => {
      const len = Math.hypot(bx - ax, bz - az)
      const u0 = uOffset / U
      const u1 = (uOffset + len) / U
      quad([ax, y, az], [bx, y, bz], [bx, y1, bz], [ax, y1, az], n, [u0, y / V], [u1, y / V], [u1, y1 / V], [u0, y1 / V])
    }
    side(x0, z1, x1, z1, [0, 0, 1])
    side(x1, z1, x1, z0, [1, 0, 0])
    side(x1, z0, x0, z0, [0, 0, -1])
    side(x0, z0, x0, z1, [-1, 0, 0])
    this.push(style, pos, nrm, uv)
    // roof
    const t = topStyle === 'helipad' ? 1 : 0.5
    const tu = (px: number) => (topStyle === 'helipad' ? (px - x0) / w : px * t)
    const tv = (pz: number) => (topStyle === 'helipad' ? (pz - z0) / d : pz * t)
    this.push(
      topStyle,
      [x0, y1, z1, x1, y1, z1, x1, y1, z0, x0, y1, z1, x1, y1, z0, x0, y1, z0],
      [0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0],
      [tu(x0), tv(z1), tu(x1), tv(z1), tu(x1), tv(z0), tu(x0), tv(z1), tu(x1), tv(z0), tu(x0), tv(z0)],
    )
    this.top = Math.max(this.top, y1)
    return this
  }

  /** Cylinder (optionally tapered) with the facade wrapped by arc length. */
  cyl(rBot: number, rTop: number, h: number, x: number, y: number, z: number, style: Style, topStyle: Style = 'roof', seg = 28) {
    const pos: number[] = []
    const nrm: number[] = []
    const uv: number[] = []
    const U = BAY * BAYS
    const V = FLOOR * FLOORS
    const y1 = y + h
    const slope = (rBot - rTop) / h
    for (let i = 0; i < seg; i++) {
      const a0 = (i / seg) * Math.PI * 2
      const a1 = ((i + 1) / seg) * Math.PI * 2
      const P = (a: number, r: number, yy: number) => [x + Math.cos(a) * r, yy, z + Math.sin(a) * r]
      const N = (a: number) => {
        const v = new THREE.Vector3(Math.cos(a), slope, Math.sin(a)).normalize()
        return [v.x, v.y, v.z]
      }
      const rm = (rBot + rTop) / 2
      const u0 = (a0 * rm) / U
      const u1 = (a1 * rm) / U
      const p00 = P(a0, rBot, y)
      const p10 = P(a1, rBot, y)
      const p11 = P(a1, rTop, y1)
      const p01 = P(a0, rTop, y1)
      pos.push(...p00, ...p11, ...p10, ...p00, ...p01, ...p11)
      nrm.push(...N(a0), ...N(a1), ...N(a1), ...N(a0), ...N(a0), ...N(a1))
      uv.push(u0, y / V, u1, y1 / V, u1, y / V, u0, y / V, u0, y1 / V, u1, y1 / V)
    }
    this.push(style, pos, nrm, uv)
    if (rTop > 0.05) {
      const cp: number[] = []
      const cn: number[] = []
      const cu: number[] = []
      for (let i = 0; i < seg; i++) {
        const a0 = (i / seg) * Math.PI * 2
        const a1 = ((i + 1) / seg) * Math.PI * 2
        cp.push(x, y1, z, x + Math.cos(a1) * rTop, y1, z + Math.sin(a1) * rTop, x + Math.cos(a0) * rTop, y1, z + Math.sin(a0) * rTop)
        cn.push(0, 1, 0, 0, 1, 0, 0, 1, 0)
        const f = (a: number) => (topStyle === 'helipad' ? [0.5 + Math.cos(a) * 0.5, 0.5 + Math.sin(a) * 0.5] : [x + Math.cos(a) * rTop, z + Math.sin(a) * rTop])
        cu.push(...(topStyle === 'helipad' ? [0.5, 0.5] : [x, z]), ...f(a1), ...f(a0))
      }
      this.push(topStyle, cp, cn, cu)
    }
    this.top = Math.max(this.top, y1)
    return this
  }

  /** Half dome (tiles wrap by angle). */
  dome(r: number, x: number, y: number, z: number, style: Style, seg = 24) {
    const g = new THREE.SphereGeometry(r, seg, 10, 0, Math.PI * 2, 0, Math.PI / 2).translate(x, y, z).toNonIndexed()
    const list = this.parts.get(style) ?? []
    list.push(g)
    this.parts.set(style, list)
    this.top = Math.max(this.top, y + r)
    return this
  }

  /** Parapet, AC units, a water tank and sometimes a skylight: makes roofs read as real. */
  roofKit(w: number, d: number, x: number, y: number, z: number, seed: number, opts: { tank?: boolean; units?: number } = {}) {
    const p = 0.025
    this.box(w, 0.06, p, x, y, z - d / 2 + p / 2, 'trim', 'trim')
    this.box(w, 0.06, p, x, y, z + d / 2 - p / 2, 'trim', 'trim')
    this.box(p, 0.06, d, x - w / 2 + p / 2, y, z, 'trim', 'trim')
    this.box(p, 0.06, d, x + w / 2 - p / 2, y, z, 'trim', 'trim')
    const r = (k: number) => {
      const s = Math.sin(seed * 91.7 + k * 13.1) * 43758.5
      return s - Math.floor(s)
    }
    const n = opts.units ?? 2 + Math.floor(r(1) * 3)
    for (let i = 0; i < n; i++) {
      const ux = x + (r(i + 2) - 0.5) * (w - 0.3)
      const uz = z + (r(i + 7) - 0.5) * (d - 0.3)
      this.box(0.12, 0.07, 0.12, ux, y, uz, 'metal', 'metal')
      this.box(0.08, 0.012, 0.08, ux, y + 0.07, uz, 'dark', 'dark')
    }
    if (opts.tank ?? r(20) > 0.4) this.cyl(0.07, 0.07, 0.12, x + w * 0.28, y, z - d * 0.25, 'tank', 'tank', 12)
    return this
  }

  /** Everything merged into one geometry that draws with the shared atlas material: one call per building. */
  build() {
    const { info } = facadeAtlas()
    const all: THREE.BufferGeometry[] = []
    for (const [style, list] of this.parts) {
      const tile = info[style].rect
      const surf = surfaceOf(info[style])
      for (const g of list) {
        for (const a of ['color', 'aTile', 'aSurf']) if (g.getAttribute(a)) g.deleteAttribute(a)
        const n = g.attributes.position.count
        const t = new Float32Array(n * 4)
        const sf = new Float32Array(n * 4)
        for (let i = 0; i < n; i++) {
          t.set(tile, i * 4)
          sf.set(surf, i * 4)
        }
        g.setAttribute('aTile', new THREE.BufferAttribute(t, 4))
        g.setAttribute('aSurf', new THREE.BufferAttribute(sf, 4))
        all.push(g)
      }
    }
    const geometry = mergeGeometries(all, false)!
    geometry.computeBoundingBox()
    geometry.computeBoundingSphere()
    all.forEach((g) => g.dispose())
    return { geometry, material: buildingAtlasMaterial(), height: this.top }
  }
}

const podium = (k: Kit, w: number, d: number, h = FLOOR) => k.box(w, h, d, 0, 0, 0, 'retail', 'roof')

const TOWERS: ((k: Kit) => Kit)[] = [
  // glass slab with a white crown
  (k) => podium(k, 1.84, 1.84).box(1.3, 4.3, 1.05, 0, FLOOR, 0, 'glass').box(1.1, 0.22, 0.9, 0, FLOOR + 4.3, 0, 'white', 'helipad').roofKit(1.3, 1.05, 0, FLOOR + 4.3, 0, 1, { units: 0, tank: false }),
  // limestone setback tower
  (k) =>
    podium(k, 1.84, 1.84)
      .box(1.5, 2.1, 1.5, 0, FLOOR, 0, 'stone')
      .box(1.18, 1.4, 1.18, 0, FLOOR + 2.1, 0, 'stone')
      .box(0.86, 0.84, 0.86, 0, FLOOR + 3.5, 0, 'stone')
      .roofKit(0.86, 0.86, 0, FLOOR + 4.34, 0, 2)
      .cyl(0.02, 0.01, 0.6, 0, FLOOR + 4.34, 0, 'metal', 'metal', 6),
  // round glass tower with a helipad
  (k) => podium(k, 1.84, 1.84).cyl(0.66, 0.66, 4.5, 0, FLOOR, 0, 'glass', 'helipad').cyl(0.7, 0.7, 0.05, 0, FLOOR + 4.5, 0, 'trim', 'helipad'),
  // tapered green-glass spire
  (k) => podium(k, 1.84, 1.84).cyl(0.78, 0.2, 5.2, 0, FLOOR, 0, 'glassGreen', 'trim', 36).cyl(0.025, 0.006, 0.9, 0, FLOOR + 5.2, 0, 'metal', 'metal', 6),
  // white residential tower with a glass spine
  (k) =>
    podium(k, 1.84, 1.84)
      .box(1.4, 3.9, 1.0, 0, FLOOR, 0, 'white')
      .box(0.42, 4.15, 1.08, 0.18, FLOOR, 0, 'glass', 'trim')
      .roofKit(1.4, 1.0, 0, FLOOR + 3.9, 0, 5),
  // Gulf sand tower
  (k) => podium(k, 1.84, 1.84).box(1.35, 3.6, 1.35, 0, FLOOR, 0, 'sand').box(1.0, 0.5, 1.0, 0, FLOOR + 3.6, 0, 'sand').roofKit(1.0, 1.0, 0, FLOOR + 4.1, 0, 6),
]

const MIDRISES: ((k: Kit) => Kit)[] = [
  // limestone courtyard block with shops (homes round a shaded courtyard)
  (k) => {
    const arms: [number, number, number, number][] = [
      [1.76, 0.5, 0, -0.63],
      [1.76, 0.5, 0, 0.63],
      [0.5, 0.76, -0.63, 0],
      [0.5, 0.76, 0.63, 0],
    ]
    for (const [w, d, x, z] of arms) k.box(w, FLOOR, d, x, 0, z, 'retail').box(w, 1.4, d, x, FLOOR, z, 'stone')
    return k.box(0.76, 0.03, 0.76, 0, 0, 0, 'grass', 'grass').roofKit(1.76, 0.5, 0, FLOOR + 1.4, -0.63, 11)
  },
  // limestone block with rooftop water tanks (a Riyadh roofline)
  (k) => k.box(1.7, 1.9, 1.5, 0, 0, 0, 'stone').roofKit(1.7, 1.5, 0, 1.9, 0, 12, { tank: true }).cyl(0.07, 0.07, 0.14, -0.5, 1.9, 0.4, 'tank', 'tank', 12),
  // white balconies with roof garden
  (k) => k.box(1.6, FLOOR, 1.4, 0, 0, 0, 'retail').box(1.6, 1.75, 1.4, 0, FLOOR, 0, 'white').box(1.0, 0.03, 0.7, -0.15, FLOOR + 1.75, 0.15, 'grass', 'grass').roofKit(1.6, 1.4, 0, FLOOR + 1.75, 0, 13, { units: 1 }),
  // Gulf sand with stepped top
  (k) => k.box(1.74, 1.45, 1.74, 0, 0, 0, 'sand').box(1.1, 0.5, 1.1, -0.25, 1.45, -0.25, 'sand').roofKit(1.1, 1.1, -0.25, 1.95, -0.25, 14).box(0.5, 0.03, 0.5, 0.5, 1.45, 0.5, 'deck', 'deck'),
]

function mosqueKit(k: Kit) {
  k.box(1.9, 0.04, 1.9, 0, 0, 0, 'deck', 'deck')
  k.box(1.3, 0.52, 1.0, -0.1, 0.04, -0.3, 'villa', 'roof')
  k.cyl(0.37, 0.37, 0.12, -0.1, 0.56, -0.3, 'stone', 'trim')
  k.dome(0.37, -0.1, 0.68, -0.3, 'dome')
  k.cyl(0.035, 0.005, 0.18, -0.1, 1.04, -0.3, 'gold', 'gold', 8)
  for (const dx of [-0.5, 0.3]) k.dome(0.13, dx, 0.56, -0.3, 'dome', 16)
  k.cyl(0.09, 0.08, 1.45, 0.68, 0.04, 0.62, 'stone', 'trim', 12)
  k.cyl(0.14, 0.14, 0.05, 0.68, 1.1, 0.62, 'trim', 'trim', 12)
  k.cyl(0.07, 0.07, 0.18, 0.68, 1.49, 0.62, 'stone', 'trim', 12)
  k.cyl(0.08, 0.005, 0.26, 0.68, 1.67, 0.62, 'dome', 'dome', 12)
  k.box(1.3, 0.3, 0.2, -0.1, 0.04, 0.3, 'villa', 'trim')
  k.box(0.6, 0.02, 0.6, -0.1, 0.04, 0.75, 'grass', 'grass')
  return k
}

function mallKit(k: Kit) {
  k.box(2.92, 0.04, 2.92, 0, 0, 0, 'deck', 'deck')
  k.box(2.7, FLOOR * 1.2, 2.4, 0, 0.04, -0.15, 'retail')
  k.box(2.74, 0.46, 2.44, 0, 0.04 + FLOOR * 1.2, -0.15, 'white')
  for (let i = 0; i < 3; i++) k.box(0.5, 0.1, 1.6, -0.8 + i * 0.8, 0.5 + FLOOR * 1.2, -0.15, 'glass', 'glass')
  k.roofKit(2.74, 2.44, 0, 0.5 + FLOOR * 1.2, -0.15, 31, { units: 5 })
  k.box(1.1, 0.04, 0.5, 0, 0.44, 1.2, 'trim', 'trim')
  k.box(1.3, 0.2, 0.04, 0, 0.55, 1.07, 'terracotta', 'terracotta')
  return k
}

function schoolKit(k: Kit) {
  k.box(2.92, 0.03, 1.92, 0, 0, 0, 'deck', 'deck')
  k.box(1.7, 0.7, 0.7, -0.55, 0.03, -0.55, 'sand')
  k.box(0.7, 0.7, 1.3, -1.05, 0.03, -0.25, 'sand')
  k.roofKit(1.7, 0.7, -0.55, 0.73, -0.55, 41, { units: 2 })
  k.box(1.5, 0.015, 1.0, 0.55, 0.03, 0.35, 'court', 'court')
  return k
}

function constructionKit(k: Kit) {
  k.box(1.92, 0.03, 1.92, 0, 0, 0, 'concrete', 'concrete')
  for (const [x, z, w, d] of [[0, -0.94, 1.92, 0.03], [0, 0.94, 1.92, 0.03], [-0.94, 0, 0.03, 1.92], [0.94, 0, 0.03, 1.92]] as const) k.box(w, 0.16, d, x, 0.03, z, 'trim', 'trim')
  k.box(0.4, 3.4, 0.4, 0.1, 0.03, 0.1, 'concrete', 'concrete')
  const floors = 9
  for (let i = 0; i <= floors; i++) k.box(1.3, 0.05, 1.1, 0, 0.03 + i * 0.36, 0, 'concrete', 'concrete')
  for (const [x, z] of [[-0.6, -0.5], [0.6, -0.5], [-0.6, 0.5], [0.6, 0.5]] as const) k.box(0.06, floors * 0.36, 0.06, x, 0.03, z, 'concrete', 'concrete')
  k.box(1.26, 4 * 0.36, 1.06, 0, 0.08, 0, 'glass', 'concrete')
  k.box(0.3, 0.2, 0.25, -0.6, 0.03, 0.7, 'white', 'roof')
  return k
}

/** Three private villas (3x2 cells): stucco walls, roof terraces, pools and lawns. */
function villaRow(k: Kit, variant: number) {
  for (let i = 0; i < 3; i++) {
    const lx = (i - 1) * 1.0
    const m = (i + variant) % 2 === 0 ? 1 : -1
    k.box(0.96, 0.03, 1.92, lx, 0, 0, 'grass', 'grass')
    k.box(0.74, 0.42, 0.7, lx, 0.03, -0.42, 'villa', 'trim')
    k.box(0.46, 0.32, 0.46, lx - 0.1 * m, 0.45, -0.5, 'villa', 'roof')
    k.box(0.5, 0.04, 0.52, lx - 0.1 * m, 0.77, -0.5, 'terracotta', 'terracotta')
    k.box(0.62, 0.03, 0.56, lx + 0.12 * m, 0.03, 0.44, 'deck', 'deck')
    k.box(0.44, 0.012, 0.36, lx + 0.12 * m, 0.06, 0.44, 'pool', 'pool')
    k.box(0.96, 0.12, 0.03, lx, 0.03, 0.95, 'trim', 'trim')
  }
  return k
}

const cache = new Map<string, ReturnType<Kit['build']>>()

export const DETAILED_VARIANTS: Partial<Record<BuildingType, number>> = { tower: TOWERS.length, midrise: MIDRISES.length, villa: 2, mosque: 1, mall: 1, school: 1, construction: 1 }

export function detailedModel(type: BuildingType, variant: number) {
  const key = `${type}:${variant}`
  let m = cache.get(key)
  if (!m) {
    const k = new Kit()
    if (type === 'tower') TOWERS[variant % TOWERS.length](k)
    else if (type === 'midrise') MIDRISES[variant % MIDRISES.length](k)
    else if (type === 'mosque') mosqueKit(k)
    else if (type === 'mall') mallKit(k)
    else if (type === 'school') schoolKit(k)
    else if (type === 'construction') constructionKit(k)
    else villaRow(k, variant)
    m = k.build()
    cache.set(key, m)
  }
  return m
}
