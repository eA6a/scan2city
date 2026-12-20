import * as THREE from 'three'
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js'
import type { BuildingType } from '../lib/types'
import { PAL } from './palette'

/** Accumulates primitives with baked vertex colors and merges them into one draw call. */
/** Neutral road grey that sits well in every look. */
const ROAD_GREY = '#6b6a69'

const GLASS = new Set<string>([PAL.glass, PAL.glassDeep])

class ModelBuilder {
  private parts: THREE.BufferGeometry[] = []
  private glass: THREE.BufferGeometry[] = []

  private add(g: THREE.BufferGeometry, color: string) {
    const geo = g.index ? g.toNonIndexed() : g
    const c = new THREE.Color(color)
    const n = geo.attributes.position.count
    const arr = new Float32Array(n * 3)
    for (let i = 0; i < n; i++) {
      arr[i * 3] = c.r
      arr[i * 3 + 1] = c.g
      arr[i * 3 + 2] = c.b
    }
    geo.setAttribute('color', new THREE.BufferAttribute(arr, 3))
    geo.deleteAttribute('uv')
    ;(GLASS.has(color) ? this.glass : this.parts).push(geo)
    return this
  }

  /** Box resting on y (bottom face at y). */
  box(w: number, h: number, d: number, x: number, y: number, z: number, color: string, rotY = 0) {
    const g = new THREE.BoxGeometry(w, h, d)
    if (rotY) g.rotateY(rotY)
    g.translate(x, y + h / 2, z)
    return this.add(g, color)
  }

  cyl(rTop: number, rBot: number, h: number, seg: number, x: number, y: number, z: number, color: string) {
    const g = new THREE.CylinderGeometry(rTop, rBot, h, seg)
    g.translate(x, y + h / 2, z)
    return this.add(g, color)
  }

  /** Half sphere sitting on y. */
  dome(r: number, x: number, y: number, z: number, color: string) {
    const g = new THREE.SphereGeometry(r, 16, 8, 0, Math.PI * 2, 0, Math.PI / 2)
    g.translate(x, y, z)
    return this.add(g, color)
  }

  cone(r: number, h: number, x: number, y: number, z: number, color: string, seg = 8) {
    const g = new THREE.ConeGeometry(r, h, seg)
    g.translate(x, y + h / 2, z)
    return this.add(g, color)
  }

  blob(r: number, x: number, y: number, z: number, color: string, squash = 1) {
    const g = new THREE.IcosahedronGeometry(r, 0)
    g.scale(1, squash, 1)
    g.translate(x, y, z)
    return this.add(g, color)
  }

  /** Square frustum (tapered Najdi tower / minaret), axis-aligned. */
  frustum(wBot: number, wTop: number, h: number, x: number, y: number, z: number, color: string) {
    const g = new THREE.CylinderGeometry(wTop / Math.SQRT2, wBot / Math.SQRT2, h, 4)
    g.rotateY(Math.PI / 4)
    g.translate(x, y + h / 2, z)
    return this.add(g, color)
  }

  /** Thin wall around the edge of a w x d roof whose top is at y. */
  parapet(w: number, d: number, x: number, y: number, z: number, color: string, h = 0.05, t = 0.03) {
    this.box(w, h, t, x, y, z - d / 2 + t / 2, color)
    this.box(w, h, t, x, y, z + d / 2 - t / 2, color)
    this.box(t, h, d - 2 * t, x - w / 2 + t / 2, y, z, color)
    this.box(t, h, d - 2 * t, x + w / 2 - t / 2, y, z, color)
    return this
  }

  /** Najdi shurafat: a row of triangular merlons along the edges of a w x d roof at height y. */
  crenels(w: number, d: number, x: number, y: number, z: number, color: string, size = 0.07, sides: ('n' | 's' | 'e' | 'w')[] = ['n', 's', 'e', 'w']) {
    const step = size * 1.7
    const run = (len: number, along: 'x' | 'z', fixed: number) => {
      const n = Math.max(1, Math.floor(len / step))
      for (let i = 0; i < n; i++) {
        const t = -len / 2 + (i + 0.5) * (len / n)
        const g = new THREE.ConeGeometry(size * 0.62, size, 4)
        g.rotateY(Math.PI / 4)
        if (along === 'x') g.scale(1, 1, 0.35)
        else g.scale(0.35, 1, 1)
        g.translate(along === 'x' ? x + t : fixed, y + size / 2, along === 'x' ? fixed : z + t)
        this.add(g, color)
      }
    }
    const inset = 0.015
    if (sides.includes('n')) run(w, 'x', z - d / 2 + inset)
    if (sides.includes('s')) run(w, 'x', z + d / 2 - inset)
    if (sides.includes('w')) run(d, 'z', x - w / 2 + inset)
    if (sides.includes('e')) run(d, 'z', x + w / 2 - inset)
    return this
  }

  /** Parapet topped with shurafat. */
  najdiRoof(w: number, d: number, x: number, y: number, z: number, color: string, size = 0.07) {
    this.parapet(w, d, x, y, z, color, size * 0.6)
    return this.crenels(w, d, x, y + size * 0.6, z, color, size)
  }

  /** Row of small triangular vents high on a facade, running along x or z through (x, z). */
  vents(len: number, x: number, y: number, z: number, color: string, along: 'x' | 'z' = 'x', size = 0.05) {
    const n = Math.max(1, Math.floor(len / (size * 2.2)))
    for (let i = 0; i < n; i++) {
      const t = -len / 2 + (i + 0.5) * (len / n)
      const g = new THREE.ConeGeometry(size * 0.55, size, 3)
      if (along === 'x') g.scale(1, 1, 0.25)
      else g.scale(0.25, 1, 1)
      g.translate(along === 'x' ? x + t : x, y, along === 'x' ? z : z + t)
      this.add(g, color)
    }
    return this
  }

  /** Date palm: tapered trunk and drooping fronds. */
  palm(x: number, y: number, z: number, h: number, color: string = PAL.palmLeaf) {
    this.cyl(0.022, 0.04, h, 5, x, y, z, PAL.trunk)
    for (let i = 0; i < 7; i++) {
      const a = (i / 7) * Math.PI * 2
      const g = new THREE.ConeGeometry(0.05, h * 0.42, 4)
      g.rotateZ(-Math.PI / 2)
      g.translate(h * 0.21, 0, 0)
      g.scale(1, 0.28, 1)
      g.rotateZ(-0.45 - (i % 2) * 0.2)
      g.rotateY(a)
      g.translate(x, y + h, z)
      this.add(g, i % 2 ? color : PAL.leafDeep)
    }
    return this
  }

  /** Group 0 = opaque (vertex colours), group 1 = glass (reflective, window shader). */
  build() {
    const groups = [mergeGeometries(this.parts, false)!]
    if (this.glass.length) groups.push(mergeGeometries(this.glass, false)!)
    const merged = mergeGeometries(groups, true)!
    merged.computeBoundingBox()
    merged.computeBoundingSphere()
    ;[...this.parts, ...this.glass, ...groups].forEach((p) => p.dispose())
    return merged
  }
}

/** Ribbon-window tower: glass core with cream floor slabs, terracotta crown. */
function tower(variant: number) {
  const m = new ModelBuilder()
  const h = [3.9, 4.9, 4.4][variant]
  const stepped = variant === 1
  m.box(1.84, 0.42, 1.84, 0, 0, 0, PAL.mudLight)
  m.box(1.9, 0.06, 1.9, 0, 0.42, 0, PAL.mudDeep)
  const base = 0.48
  const lowerH = stepped ? h * 0.62 : h
  const shaft = (w: number, y0: number, hh: number) => {
    m.box(w, hh, w, 0, y0, 0, PAL.glass)
    // corner piers
    const o = w / 2 - 0.07
    for (const [sx, sz] of [[1, 1], [1, -1], [-1, 1], [-1, -1]]) m.box(0.14, hh, 0.14, sx * o, y0, sz * o, PAL.sand)
    // floor slabs every ~0.42
    const floors = Math.floor(hh / 0.42)
    for (let i = 1; i <= floors; i++) m.box(w + 0.08, 0.15, w + 0.08, 0, y0 + i * (hh / floors) - 0.15, 0, PAL.cream)
  }
  shaft(1.2, base, lowerH)
  let top = base + lowerH
  if (stepped) {
    m.box(1.22, 0.08, 1.22, 0, top, 0, PAL.terracotta)
    shaft(0.92, top + 0.08, h - lowerH)
    top += 0.08 + (h - lowerH)
  }
  m.box(0.8, 0.45, 0.8, 0, top, 0, PAL.mud)
  m.vents(0.6, 0, top + 0.32, 0.405, PAL.mudDeep)
  m.vents(0.6, 0, top + 0.32, -0.405, PAL.mudDeep)
  m.box(1.0, 0.07, 1.0, 0, top + 0.45, 0, PAL.cream)
  m.crenels(1.0, 1.0, 0, top + 0.52, 0, PAL.mudLight, 0.1)
  m.cyl(0.015, 0.05, 0.8, 6, 0.18, top + 0.52, 0.18, PAL.cream)
  return m.build()
}

/** Mid-rise round a shaded courtyard: four arms, one taller accent wing. */
function midrise(variant: number) {
  const m = new ModelBuilder()
  const flip = variant % 2 === 0 ? 1 : -1
  m.box(1.86, 0.1, 1.86, 0, 0, 0, PAL.paving)
  const block = (w: number, hh: number, d: number, x: number, z: number, accent: string) => {
    m.box(w, hh, d, x, 0.1, z, PAL.glassDeep)
    const floors = Math.round(hh / 0.4)
    for (let i = 0; i <= floors; i++) {
      const y = 0.1 + (i * hh) / floors - (i === floors ? 0.12 : 0)
      m.box(w + 0.06, i === 0 ? 0.16 : 0.13, d + 0.06, x, y, z, i === floors ? accent : PAL.cream)
    }
  }
  const H = 1.9
  block(1.7, H, 0.5, 0, -0.6, PAL.mud)
  block(1.7, H, 0.5, 0, 0.6, PAL.mud)
  block(0.5, H, 0.7, -0.6 * flip, 0, PAL.mudDeep)
  block(0.5, H, 0.7, 0.6 * flip, 0, PAL.mud)
  for (const z of [-0.6, 0.6]) m.crenels(1.76, 0.56, 0, 0.1 + H + 0.01, z, PAL.mudLight, 0.08)
  // courtyard garden and a roof pergola
  m.box(0.66, 0.04, 0.66, 0, 0.1, 0, PAL.grass)
  m.blob(0.16, 0, 0.3, 0, PAL.leaf, 0.8)
  m.box(0.6, 0.04, 0.36, -0.4 * flip, 0.1 + H + 0.04, -0.6, PAL.trunk)
  for (const sx of [-0.65, -0.15]) m.box(0.04, 0.16, 0.04, sx * flip, 0.1 + H - 0.1, -0.7, PAL.trunk)
  return m.build()
}

/** Row of three walled private villas with gardens and plunge pools, Najdi details (3x2 cells). */
function villa(variant: number) {
  const m = new ModelBuilder()
  for (let i = 0; i < 3; i++) {
    const lx = (i - 1) * 1.0
    const mirror = (i + variant) % 2 === 0 ? 1 : -1
    m.box(0.96, 0.05, 1.92, lx, 0, 0, PAL.grass)
    // boundary walls (a Saudi villa is always walled) with a timber gate on the street side
    m.box(0.96, 0.2, 0.05, lx, 0.05, -0.94, PAL.mudLight)
    m.box(0.36, 0.2, 0.05, lx - 0.3, 0.05, 0.94, PAL.mudLight)
    m.box(0.36, 0.2, 0.05, lx + 0.3, 0.05, 0.94, PAL.mudLight)
    m.box(0.22, 0.17, 0.03, lx, 0.05, 0.945, PAL.door)
    m.box(0.04, 0.2, 1.86, lx + 0.48, 0.05, 0, PAL.mudLight)
    if (i === 0) m.box(0.04, 0.2, 1.86, lx - 0.48, 0.05, 0, PAL.mudLight)
    // house: plaster ground floor, mud-brick upper floor, crenellated parapets
    m.box(0.74, 0.44, 0.7, lx, 0.05, -0.42, PAL.plaster)
    m.box(0.76, 0.03, 0.72, lx, 0.49, -0.42, PAL.mudDeep)
    m.najdiRoof(0.76, 0.72, lx, 0.52, -0.42, PAL.plaster, 0.06)
    m.box(0.46, 0.3, 0.46, lx - 0.1 * mirror, 0.52, -0.5, PAL.mud)
    m.najdiRoof(0.48, 0.48, lx - 0.1 * mirror, 0.82, -0.5, PAL.mud, 0.06)
    m.vents(0.36, lx - 0.1 * mirror, 0.76, -0.265, PAL.mudDeep)
    // timber roof spouts (mirzab) and the front door
    for (const dx of [-0.25, 0.25]) m.box(0.03, 0.03, 0.08, lx + dx, 0.46, -0.04, PAL.wood)
    m.box(0.14, 0.22, 0.02, lx - 0.22 * mirror, 0.05, -0.065, PAL.door)
    // glazing on garden side
    m.box(0.3, 0.24, 0.02, lx + 0.14 * mirror, 0.1, -0.06, PAL.glassDeep)
    // pool + deck
    m.box(0.62, 0.03, 0.56, lx + 0.12 * mirror, 0.05, 0.44, PAL.paving)
    m.box(0.44, 0.02, 0.36, lx + 0.12 * mirror, 0.075, 0.44, PAL.pool)
    m.palm(lx - 0.3 * mirror, 0.05, 0.72, 0.62)
    m.blob(0.09, lx - 0.32 * mirror, 0.12, 0.3, PAL.leafDeep, 0.85)
  }
  return m.build()
}

/** Standalone Najdi villa (2x2): walled courtyard, mud-brick house with a round burj, majlis, pool and palms. */
function najdi(variant: number) {
  const m = new ModelBuilder()
  const f = variant % 2 === 0 ? 1 : -1
  m.box(1.94, 0.04, 1.94, 0, 0, 0, PAL.sandDeep)
  m.box(1.0, 0.012, 0.9, 0.3 * f, 0.04, 0.42, PAL.paving)
  // perimeter wall with shurafat and a carved timber gate
  const W = 1.9
  const wallH = 0.24
  m.box(W, wallH, 0.06, 0, 0.04, -W / 2 + 0.03, PAL.mud)
  m.box(0.06, wallH, W, -W / 2 + 0.03, 0.04, 0, PAL.mud)
  m.box(0.06, wallH, W, W / 2 - 0.03, 0.04, 0, PAL.mud)
  m.box(0.7, wallH, 0.06, -0.6, 0.04, W / 2 - 0.03, PAL.mud)
  m.box(0.7, wallH, 0.06, 0.6, 0.04, W / 2 - 0.03, PAL.mud)
  m.box(0.58, 0.06, 0.08, 0, 0.04 + wallH + 0.04, W / 2 - 0.03, PAL.mud)
  m.box(0.08, wallH + 0.1, 0.08, -0.25, 0.04, W / 2 - 0.03, PAL.mudDeep)
  m.box(0.08, wallH + 0.1, 0.08, 0.25, 0.04, W / 2 - 0.03, PAL.mudDeep)
  m.box(0.42, wallH - 0.02, 0.03, 0, 0.04, W / 2 - 0.01, PAL.door)
  m.crenels(W, W, 0, 0.04 + wallH, 0, PAL.mud, 0.07)
  // main house (two storeys) on the back half
  const hx = -0.15 * f
  m.box(1.3, 0.5, 0.78, hx, 0.04, -0.46, PAL.mudLight)
  m.box(1.32, 0.04, 0.8, hx, 0.54, -0.46, PAL.mudDeep)
  m.najdiRoof(1.32, 0.8, hx, 0.58, -0.46, PAL.mudLight, 0.07)
  m.box(0.74, 0.42, 0.62, hx - 0.25 * f, 0.58, -0.52, PAL.mud)
  m.najdiRoof(0.76, 0.64, hx - 0.25 * f, 1.0, -0.52, PAL.mud, 0.07)
  m.vents(0.6, hx - 0.25 * f, 0.92, -0.205, PAL.mudDeep)
  m.vents(1.1, hx, 0.47, -0.065, PAL.mudDeep)
  // majlis wing and a shaded riwaq (colonnade) facing the courtyard
  m.box(0.56, 0.4, 0.6, 0.62 * f, 0.04, -0.1, PAL.plaster)
  m.najdiRoof(0.58, 0.62, 0.62 * f, 0.44, -0.1, PAL.plaster, 0.06)
  m.box(1.1, 0.04, 0.24, hx + 0.05 * f, 0.4, 0.04, PAL.plaster)
  for (let i = 0; i < 5; i++) m.box(0.05, 0.36, 0.05, hx - 0.45 + i * 0.25, 0.04, 0.13, PAL.plaster)
  for (const dx of [-0.3, 0, 0.3]) m.box(0.03, 0.03, 0.09, hx + dx, 0.5, -0.03, PAL.wood)
  m.box(0.16, 0.28, 0.02, hx, 0.04, -0.06, PAL.door)
  for (const dx of [-0.4, 0.4]) m.box(0.12, 0.16, 0.02, hx + dx, 0.18, -0.065, PAL.wood)
  // round tapered burj on the back corner
  const bx = -0.7 * f
  m.cyl(0.13, 0.17, 1.1, 10, bx, 0.04, -0.7, PAL.mud)
  m.cyl(0.15, 0.15, 0.04, 10, bx, 1.14, -0.7, PAL.mudDeep)
  for (let i = 0; i < 8; i++) {
    const a = (i / 8) * Math.PI * 2
    m.cone(0.035, 0.08, bx + Math.cos(a) * 0.12, 1.18, -0.7 + Math.sin(a) * 0.12, PAL.mud, 4)
  }
  // courtyard: pool, palms, shaded parking
  m.box(0.7, 0.03, 0.42, 0.28 * f, 0.04, 0.42, PAL.paving)
  m.box(0.58, 0.02, 0.3, 0.28 * f, 0.065, 0.42, PAL.pool)
  m.palm(-0.62 * f, 0.04, 0.32, 0.72)
  m.palm(-0.8 * f, 0.04, 0.62, 0.58)
  m.palm(0.78 * f, 0.04, 0.78, 0.66)
  m.box(0.46, 0.02, 0.4, -0.5 * f, 0.3, 0.66, PAL.cream)
  for (const sx of [-0.2, 0.2]) m.box(0.025, 0.26, 0.025, -0.5 * f + sx, 0.04, 0.5, PAL.cream)
  m.box(0.16, 0.07, 0.32, -0.5 * f, 0.04, 0.68, CAR_COLORS[variant % CAR_COLORS.length])
  m.blob(0.1, 0.1 * f, 0.12, 0.72, PAL.leafDeep, 0.8)
  return m.build()
}

/** Row of four Salmani-style townhouses (3x2): pale stone, vertical slit windows, stepped parapets. */
function townhouse(variant: number) {
  const m = new ModelBuilder()
  const n = 4
  const uw = 2.92 / n
  m.box(2.94, 0.04, 1.94, 0, 0, 0, PAL.paving)
  for (let i = 0; i < n; i++) {
    const x = -1.46 + uw * (i + 0.5)
    const odd = (i + variant) % 2
    const stone = odd ? PAL.plaster : PAL.mudLight
    const s = odd ? -1 : 1
    // front-yard wall with a gate, party walls between plots
    m.box(uw * 0.62, 0.16, 0.04, x - uw * 0.19, 0.04, 0.95, stone)
    m.box(uw * 0.12, 0.16, 0.04, x + uw * 0.44, 0.04, 0.95, stone)
    if (i < n - 1) m.box(0.03, 0.16, 0.9, x + uw / 2, 0.04, 0.5, stone)
    // house: ground floor, recessed upper floor and a cantilevered mud-coloured box
    m.box(uw - 0.04, 0.46, 0.9, x, 0.04, -0.45, stone)
    m.box(uw - 0.08, 0.36, 0.7, x, 0.5, -0.55, stone)
    m.box(uw * 0.55, 0.3, 0.2, x - 0.1 * s, 0.54, -0.12, PAL.mud)
    m.box(uw * 0.45, 0.2, 0.02, x - 0.1 * s, 0.58, -0.015, PAL.glassDeep)
    // vertical slit windows and the front door
    for (let k = -1; k <= 1; k++) m.box(0.035, 0.3, 0.02, x + k * 0.12 - 0.06 * s, 0.1, 0.0, PAL.glassDeep)
    m.box(0.12, 0.26, 0.02, x + 0.24 * s, 0.04, 0.0, PAL.door)
    // stepped Salmani parapet
    m.parapet(uw - 0.08, 0.7, x, 0.86, -0.55, stone, 0.05)
    m.crenels(uw - 0.08, 0.7, x, 0.91, -0.55, stone, 0.06, ['s'])
    m.box(0.22, 0.12, 0.22, x - 0.15 * s, 0.86, -0.72, stone)
    // yard: car shade and a palm
    m.box(0.36, 0.02, 0.4, x - 0.08, 0.3, 0.55, PAL.cream)
    for (const dx of [-0.24, 0.08]) m.box(0.02, 0.26, 0.02, x + dx, 0.04, 0.72, PAL.cream)
    if ((i + variant) % 3 !== 1) m.box(0.15, 0.07, 0.3, x - 0.08, 0.04, 0.55, CAR_COLORS[(i * 3 + variant) % CAR_COLORS.length])
    m.palm(x + 0.25, 0.04, 0.72, 0.5)
  }
  return m.build()
}

/** Souq (3x2): mud-brick shops along a lane shaded with palm-frond lattice, gateway and watchtower. */
function souq(variant: number) {
  const m = new ModelBuilder()
  m.box(2.94, 0.04, 1.94, 0, 0, 0, PAL.paving)
  const AWN = [PAL.terracotta, PAL.door, PAL.sandDeep, PAL.terracottaDeep]
  // two rows of shops either side of the lane, shopfronts facing in
  for (const [z, face] of [[-0.62, 1], [0.62, -1]] as const) {
    m.box(2.6, 0.42, 0.56, 0, 0.04, z, PAL.mud)
    m.najdiRoof(2.62, 0.58, 0, 0.46, z, PAL.mud, 0.065)
    m.vents(2.4, 0, 0.38, z - face * 0.285, PAL.mudDeep)
    for (let i = 0; i < 8; i++) {
      const x = -1.14 + i * 0.326
      m.box(0.2, 0.24, 0.02, x, 0.04, z + face * 0.285, PAL.wood)
      m.box(0.26, 0.015, 0.14, x, 0.3, z + face * 0.35, AWN[(i + variant + (face > 0 ? 0 : 2)) % AWN.length])
      // crates of dates and spices
      if ((i + variant) % 2 === 0) m.box(0.12, 0.05, 0.08, x, 0.04, z + face * 0.36, i % 4 ? PAL.mudDeep : PAL.terracotta)
    }
  }
  // the lane: timber posts and a lattice of palm-frond (jareed) shading
  for (let i = 0; i < 7; i++) {
    const x = -1.2 + i * 0.4
    for (const z of [-0.3, 0.3]) m.box(0.04, 0.46, 0.04, x, 0.04, z, PAL.wood)
  }
  for (let i = 0; i < 12; i++) m.box(0.04, 0.015, 0.66, -1.22 + i * 0.222, 0.5, 0, PAL.wood)
  for (const z of [-0.31, 0.31]) m.box(2.5, 0.015, 0.04, 0, 0.515, z, PAL.wood)
  // tapered square watchtower and the gateway
  m.frustum(0.34, 0.24, 1.15, 1.25, 0.04, -0.72, PAL.mudLight)
  m.najdiRoof(0.26, 0.26, 1.25, 1.19, -0.72, PAL.mudLight, 0.06)
  for (const z of [-0.3, 0.3]) m.box(0.1, 0.7, 0.1, -1.38, 0.04, z, PAL.mudLight)
  m.box(0.12, 0.14, 0.72, -1.38, 0.74, 0, PAL.mudLight)
  m.crenels(0.12, 0.72, -1.38, 0.88, 0, PAL.mudLight, 0.06, ['e', 'w'])
  m.palm(-1.3, 0.04, 0.88, 0.6)
  m.palm(1.3, 0.04, 0.86, 0.66)
  return m.build()
}

/** Office tower (2x2): stone podium, glass shaft wrapped in a mashrabiya screen, crenellated crown. */
function office(variant: number) {
  const m = new ModelBuilder()
  const h = variant ? 4.4 : 3.8
  m.box(1.9, 0.04, 1.9, 0, 0, 0, PAL.paving)
  m.box(1.7, 0.5, 1.7, 0, 0.04, 0, PAL.glassDeep)
  m.box(1.74, 0.08, 1.74, 0, 0.54, 0, PAL.mudLight)
  for (let i = 0; i < 6; i++) {
    const t = -0.75 + i * 0.3
    for (const [x, z] of [[t, 0.86], [t, -0.86], [0.86, t], [-0.86, t]]) m.box(0.06, 0.5, 0.06, x, 0.04, z, PAL.mudLight)
  }
  const W = 1.16
  m.box(W, h, W, 0, 0.62, 0, PAL.glass)
  // mashrabiya: dense vertical fins on every face, with a horizontal band every quarter of the height
  const fins = 12
  for (let i = 0; i < fins; i++) {
    const t = -W / 2 + (i + 0.5) * (W / fins)
    for (const [x, z, alongX] of [[t, W / 2 + 0.03, 1], [t, -W / 2 - 0.03, 1], [W / 2 + 0.03, t, 0], [-W / 2 - 0.03, t, 0]]) {
      m.box(alongX ? 0.022 : 0.05, h, alongX ? 0.05 : 0.022, x, 0.62, z, PAL.sand)
    }
  }
  for (let k = 1; k < 4; k++) m.box(W + 0.12, 0.06, W + 0.12, 0, 0.62 + (k * h) / 4, 0, PAL.sandDeep)
  const top = 0.62 + h
  m.box(W + 0.12, 0.3, W + 0.12, 0, top, 0, PAL.mudLight)
  m.vents(W, 0, top + 0.2, (W + 0.12) / 2 + 0.005, PAL.mudDeep)
  m.vents(W, 0, top + 0.2, -(W + 0.12) / 2 - 0.005, PAL.mudDeep)
  m.crenels(W + 0.12, W + 0.12, 0, top + 0.3, 0, PAL.mudLight, 0.1)
  for (const [x, z, hh] of [[-0.82, 0.82, 0.6], [0.82, -0.82, 0.6], [0.82, 0.82, 0.55]]) m.palm(x, 0.04, z, hh)
  return m.build()
}

/** A distant Najdi old town on the horizon: mud walls, round towers, crenellated houses. */
export function najdiOldTown() {
  const m = new ModelBuilder()
  const R = 6
  const N = 9
  // irregular ring of walls between round towers
  const pts: [number, number][] = []
  for (let i = 0; i < N; i++) {
    const a = (i / N) * Math.PI * 2
    const r = R * (0.85 + 0.3 * Math.abs(Math.sin(i * 2.3)))
    pts.push([Math.cos(a) * r, Math.sin(a) * r * 0.7])
  }
  for (let i = 0; i < N; i++) {
    const [ax, az] = pts[i]
    const [bx, bz] = pts[(i + 1) % N]
    const len = Math.hypot(bx - ax, bz - az)
    const rot = -Math.atan2(bz - az, bx - ax)
    m.box(len, 0.9, 0.25, (ax + bx) / 2, 0, (az + bz) / 2, PAL.mud, rot)
    m.cyl(0.45, 0.6, 1.8, 10, ax, 0, az, PAL.mudDeep)
    for (let k = 0; k < 8; k++) {
      const a = (k / 8) * Math.PI * 2
      m.cone(0.1, 0.24, ax + Math.cos(a) * 0.38, 1.8, az + Math.sin(a) * 0.38, PAL.mudDeep, 4)
    }
  }
  // houses packed inside
  for (let i = 0; i < 22; i++) {
    const r1 = Math.sin(i * 12.9898) * 43758.5453
    const r2 = Math.sin(i * 78.233) * 43758.5453
    const u = r1 - Math.floor(r1)
    const v = r2 - Math.floor(r2)
    const a = u * Math.PI * 2
    const rr = Math.sqrt(v) * R * 0.7
    const x = Math.cos(a) * rr
    const z = Math.sin(a) * rr * 0.65
    const w = 0.9 + u * 0.9
    const d = 0.8 + v * 0.8
    const h = 0.8 + ((u * 7) % 1) * 1.2
    m.box(w, h, d, x, 0, z, i % 3 ? PAL.mud : PAL.mudLight)
    m.crenels(w, d, x, h, z, i % 3 ? PAL.mud : PAL.mudLight, 0.22)
  }
  // a tall square citadel tower
  m.frustum(1.6, 1.1, 3.6, 0.6, 0, -0.4, PAL.mudLight)
  m.najdiRoof(1.1, 1.1, 0.6, 3.6, -0.4, PAL.mudLight, 0.26)
  for (let i = 0; i < 6; i++) m.palm(-R - 1 + i * 0.7, 0, R * 0.8 + (i % 2) * 0.5, 2.2 + (i % 3) * 0.4)
  return m.build()
}

/** Park with fountain, crossing paths, shade pavilion and round trees (3x3 cells). */
function park() {
  const m = new ModelBuilder()
  m.box(2.92, 0.06, 2.92, 0, 0, 0, PAL.grass)
  m.box(2.92, 0.02, 0.3, 0, 0.06, 0, PAL.paving)
  m.box(0.3, 0.02, 2.92, 0, 0.06, 0, PAL.paving)
  m.cyl(0.62, 0.62, 0.03, 20, 0, 0.06, 0, PAL.paving)
  m.cyl(0.5, 0.52, 0.14, 20, 0, 0.08, 0, PAL.cream)
  m.cyl(0.44, 0.44, 0.02, 20, 0, 0.21, 0, PAL.pool)
  m.cyl(0.05, 0.09, 0.32, 8, 0, 0.08, 0, PAL.cream)
  m.cyl(0.18, 0.08, 0.06, 10, 0, 0.4, 0, PAL.cream)
  m.cyl(0.14, 0.14, 0.01, 10, 0, 0.46, 0, PAL.pool)
  // pavilion
  const px = 0.82
  const pz = -0.82
  m.box(0.8, 0.03, 0.8, px, 0.06, pz, PAL.paving)
  for (const [sx, sz] of [[1, 1], [1, -1], [-1, 1], [-1, -1]]) m.box(0.04, 0.42, 0.04, px + sx * 0.3, 0.09, pz + sz * 0.3, PAL.cream)
  m.box(0.78, 0.06, 0.78, px, 0.5, pz, PAL.mud)
  m.crenels(0.78, 0.78, px, 0.56, pz, PAL.mud, 0.06)
  // play area
  m.box(0.7, 0.025, 0.7, -0.82, 0.06, 0.82, PAL.sandDeep)
  m.box(0.08, 0.28, 0.08, -0.95, 0.08, 0.7, PAL.terracotta)
  m.box(0.36, 0.04, 0.12, -0.8, 0.28, 0.7, PAL.glass)
  m.box(0.22, 0.12, 0.22, -0.66, 0.08, 0.98, PAL.pool)
  // trees
  for (const [tx, tz, r] of [[-0.85, -0.85, 0.32], [0.88, 0.86, 0.3], [-0.35, -1.15, 0.2], [1.18, 0.3, 0.2], [-1.15, 0.2, 0.22], [0.35, 1.15, 0.2]]) {
    m.cyl(0.035, 0.05, 0.3, 5, tx, 0.06, tz, PAL.trunk)
    m.blob(r, tx, 0.36 + r * 0.6, tz, r > 0.25 ? PAL.leaf : PAL.leafDeep, 0.9)
  }
  return m.build()
}

/** Roundabout (3x3): ring road, landscaped island, arms reaching each cell edge. */
function roundabout() {
  const m = new ModelBuilder()
  m.cyl(1.5, 1.5, 0.04, 40, 0, 0, 0, PAL.sidewalk)
  for (const [ax, az, rot] of [[0, -1.12, 0], [0, 1.12, 0], [-1.12, 0, Math.PI / 2], [1.12, 0, Math.PI / 2]] as const) {
    m.box(0.74, 0.04, 0.76, ax, 0.04, az, ROAD_GREY, rot)
  }
  m.cyl(1.32, 1.32, 0.045, 40, 0, 0.04, 0, ROAD_GREY)
  // lane dashes around the ring
  for (let i = 0; i < 18; i++) {
    const a = (i / 18) * Math.PI * 2
    m.box(0.04, 0.006, 0.16, Math.cos(a) * 1.0, 0.085, Math.sin(a) * 1.0, PAL.marking, -a)
  }
  m.cyl(0.66, 0.68, 0.1, 32, 0, 0.04, 0, PAL.cream)
  m.cyl(0.6, 0.6, 0.04, 32, 0, 0.14, 0, PAL.grass)
  // island planting: a tall palm cluster and shrubs
  m.cyl(0.035, 0.06, 0.9, 6, 0, 0.18, 0, PAL.trunk)
  for (let i = 0; i < 6; i++) {
    const a = (i / 6) * Math.PI * 2
    m.blob(0.22, Math.cos(a) * 0.2, 1.08, Math.sin(a) * 0.2, i % 2 ? PAL.leaf : PAL.leafDeep, 0.35)
  }
  for (let i = 0; i < 7; i++) {
    const a = (i / 7) * Math.PI * 2 + 0.3
    m.blob(0.1, Math.cos(a) * 0.42, 0.22, Math.sin(a) * 0.42, i % 2 ? PAL.leaf : PAL.grassDeep, 0.8)
  }
  return m.build()
}

const CAR_COLORS = ['#f7f3ea', '#e07a5f', '#3d8fa6', '#f2c879', '#7fb69a', '#9aa3ad', '#2f3a45', '#c9c2b8']

/** Visitor parking (2x2): striped bays, parked cars, shade trees. */
function parking(variant: number) {
  const m = new ModelBuilder()
  m.box(1.92, 0.05, 1.92, 0, 0, 0, PAL.sidewalk)
  m.box(1.8, 0.02, 1.8, 0, 0.05, 0, '#9d968f')
  // two rows of bays either side of an aisle
  for (const row of [-0.58, 0.58]) {
    for (let i = 0; i <= 6; i++) m.box(0.025, 0.004, 0.5, -0.78 + i * 0.26, 0.072, row, PAL.marking)
    for (let i = 0; i < 6; i++) {
      const seed = Math.sin((i + 1) * (row > 0 ? 3.1 : 7.7) * (variant + 1)) * 1000
      const r = seed - Math.floor(seed)
      if (r < 0.28) continue // empty bay
      const x = -0.65 + i * 0.26
      const c = CAR_COLORS[Math.floor(r * 100) % CAR_COLORS.length]
      m.box(0.16, 0.07, 0.34, x, 0.07, row, c)
      m.box(0.13, 0.06, 0.17, x, 0.14, row + (row > 0 ? 0.02 : -0.02), '#cfe3ea')
    }
  }
  m.box(1.8, 0.004, 0.025, 0, 0.072, 0, PAL.marking)
  for (const [tx, tz] of [[-0.9, -0.9], [0.9, 0.9], [0.9, -0.9], [-0.9, 0.9]]) {
    m.cyl(0.03, 0.04, 0.3, 5, tx, 0.05, tz, PAL.trunk)
    m.blob(0.2, tx, 0.42, tz, PAL.leaf, 0.85)
  }
  return m.build()
}

const DOME = '#3f8f82'
const YELLOW = '#e3b23c'
const CONCRETE = '#b9b4ab'

/** Mosque (2x2): courtyard, prayer hall, central dome, minaret. */
function mosque() {
  const m = new ModelBuilder()
  m.box(1.9, 0.05, 1.9, 0, 0, 0, PAL.paving)
  m.box(1.3, 0.52, 1.0, -0.1, 0.05, -0.3, PAL.cream)
  m.box(1.36, 0.05, 1.06, -0.1, 0.57, -0.3, PAL.sand)
  m.cyl(0.36, 0.38, 0.12, 16, -0.1, 0.62, -0.3, PAL.cream)
  m.dome(0.36, -0.1, 0.74, -0.3, DOME)
  m.cone(0.04, 0.16, -0.1, 1.08, -0.3, YELLOW, 6)
  for (const dx of [-0.48, 0.28]) m.dome(0.13, dx, 0.62, -0.3, DOME)
  m.crenels(1.36, 1.06, -0.1, 0.62, -0.3, PAL.sand, 0.06)
  // Najdi minaret: square, tapering, with a crenellated gallery
  m.frustum(0.24, 0.15, 1.5, 0.68, 0.05, 0.62, PAL.mudLight)
  m.box(0.24, 0.05, 0.24, 0.68, 1.12, 0.62, PAL.sand)
  m.crenels(0.24, 0.24, 0.68, 1.17, 0.62, PAL.sand, 0.05)
  m.box(0.12, 0.2, 0.12, 0.68, 1.55, 0.62, PAL.mudLight)
  m.cone(0.09, 0.22, 0.68, 1.75, 0.62, DOME, 4)
  // arcade + courtyard trees
  for (let i = 0; i < 5; i++) m.box(0.06, 0.3, 0.06, -0.7 + i * 0.3, 0.05, 0.3, PAL.cream)
  m.box(1.3, 0.05, 0.2, -0.1, 0.35, 0.3, PAL.sand)
  m.palm(-0.6, 0.05, 0.75, 0.6)
  m.palm(0.2, 0.05, 0.78, 0.5)
  return m.build()
}

/** Mall (3x3): shopfront podium, glass band, skylights, entrance canopy. */
function mall() {
  const m = new ModelBuilder()
  m.box(2.92, 0.05, 2.92, 0, 0, 0, PAL.paving)
  m.box(2.7, 0.4, 2.4, 0, 0.05, -0.15, PAL.glassDeep)
  m.box(2.74, 0.45, 2.44, 0, 0.45, -0.15, PAL.cream)
  m.box(2.78, 0.06, 2.48, 0, 0.9, -0.15, PAL.mud)
  m.crenels(2.78, 2.48, 0, 0.96, -0.15, PAL.mud, 0.08)
  // mashrabiya screen across the upper shopfront
  for (let i = 0; i < 26; i++) m.box(0.025, 0.36, 0.03, -1.3 + i * 0.104, 0.5, 1.085, PAL.mudLight)
  for (let i = 0; i < 3; i++) m.box(0.5, 0.12, 1.6, -0.8 + i * 0.8, 0.96, -0.15, PAL.glass)
  m.box(1.0, 0.04, 0.5, 0, 0.42, 1.2, PAL.terracotta)
  for (const dx of [-0.45, 0.45]) m.box(0.05, 0.37, 0.05, dx, 0.05, 1.4, PAL.cream)
  m.box(1.2, 0.18, 0.04, 0, 0.62, 1.07, PAL.terracottaDeep)
  for (const dx of [-1.25, 1.25]) m.palm(dx, 0.05, 1.3, 0.7)
  return m.build()
}

/** School (3x2): two-storey teaching block and a sports court. */
function school() {
  const m = new ModelBuilder()
  m.box(2.92, 0.04, 1.92, 0, 0, 0, PAL.paving)
  m.box(1.7, 0.62, 0.7, -0.55, 0.04, -0.55, PAL.sand)
  m.box(0.7, 0.62, 1.3, -1.05, 0.04, -0.25, PAL.sand)
  for (const y of [0.2, 0.45]) {
    m.box(1.72, 0.1, 0.72, -0.55, y, -0.55, PAL.glassDeep)
    m.box(0.72, 0.1, 1.32, -1.05, y, -0.25, PAL.glassDeep)
  }
  m.box(1.76, 0.05, 0.76, -0.55, 0.66, -0.55, PAL.terracotta)
  m.box(0.76, 0.05, 1.36, -1.05, 0.66, -0.25, PAL.terracotta)
  m.crenels(1.76, 0.76, -0.55, 0.71, -0.55, PAL.sand, 0.06, ['n', 's', 'e'])
  m.crenels(0.76, 1.36, -1.05, 0.71, -0.25, PAL.sand, 0.06, ['w', 's'])
  // sports court
  m.box(1.5, 0.02, 1.0, 0.55, 0.04, 0.35, '#5f9e74')
  m.box(1.4, 0.004, 0.02, 0.55, 0.062, 0.35, PAL.marking)
  m.box(0.02, 0.004, 0.9, 0.55, 0.062, 0.35, PAL.marking)
  for (const dx of [-0.15, 1.25]) m.box(0.03, 0.16, 0.2, dx, 0.06, 0.35, PAL.cream)
  m.blob(0.16, 1.2, 0.25, -0.6, PAL.leaf, 0.9)
  return m.build()
}

/** Tower under construction (2x2): concrete frame, glazing on the lower floors, site hoarding. */
function construction() {
  const m = new ModelBuilder()
  m.box(1.92, 0.04, 1.92, 0, 0, 0, '#a59b8c')
  for (const [x, z, w, d] of [[0, -0.94, 1.92, 0.03], [0, 0.94, 1.92, 0.03], [-0.94, 0, 0.03, 1.92], [0.94, 0, 0.03, 1.92]]) m.box(w, 0.16, d, x, 0.04, z, '#f2efe8')
  m.box(0.4, 3.4, 0.4, 0.1, 0.04, 0.1, CONCRETE) // core
  const floors = 9
  for (let i = 0; i <= floors; i++) m.box(1.3, 0.05, 1.1, 0, 0.04 + i * 0.36, 0, CONCRETE)
  for (const [x, z] of [[-0.6, -0.5], [0.6, -0.5], [-0.6, 0.5], [0.6, 0.5]]) m.box(0.06, floors * 0.36, 0.06, x, 0.04, z, CONCRETE)
  for (let i = 0; i < 4; i++) m.box(1.26, 0.3, 1.06, 0, 0.09 + i * 0.36, 0, PAL.glass)
  m.box(0.3, 0.2, 0.25, -0.6, 0.04, 0.7, '#f2efe8') // site office
  m.box(0.25, 0.12, 0.2, 0.62, 0.04, 0.72, YELLOW)
  return m.build()
}

/** Compound gate (3x1): two tapering towers, carved lintel, lanes and a palm median. */
function gate() {
  const m = new ModelBuilder()
  m.box(2.94, 0.04, 0.96, 0, 0, 0, PAL.sandDeep)
  for (const x of [-0.31, 0.31]) m.box(0.46, 0.01, 0.96, x, 0.04, 0, ROAD_GREY)
  m.box(0.14, 0.03, 0.96, 0, 0.04, 0, PAL.grass)
  for (const z of [-0.3, 0.05, 0.38]) m.palm(0, 0.05, z, 0.45)
  for (const sx of [-1, 1]) {
    m.frustum(0.3, 0.22, 0.92, sx * 0.64, 0.04, 0, PAL.plaster)
    m.crenels(0.24, 0.24, sx * 0.64, 0.96, 0, PAL.cream, 0.05)
    m.box(0.33, 0.22, 0.27, sx * 1.03, 0.04, 0, PAL.plaster)
  }
  m.box(1.14, 0.17, 0.2, 0, 0.63, 0, PAL.plaster)
  m.vents(1.0, 0, 0.72, -0.105, PAL.mudDeep)
  m.crenels(1.14, 0.2, 0, 0.8, 0, PAL.cream, 0.05, ['n', 's'])
  return m.build()
}

/** Clubhouse with three padel courts under slatted shade and a family pool (3x2). */
function clubhouse() {
  const m = new ModelBuilder()
  m.box(2.94, 0.04, 1.94, 0, 0, 0, PAL.paving)
  m.box(0.8, 0.56, 1.0, -1.07, 0.04, 0.43, PAL.plaster)
  m.najdiRoof(0.82, 1.02, -1.07, 0.6, 0.43, PAL.plaster, 0.05)
  m.box(0.9, 0.025, 0.5, -0.93, 0.04, -0.57, PAL.cream)
  m.box(0.72, 0.01, 0.36, -0.98, 0.065, -0.57, PAL.pool)
  for (let k = 0; k < 3; k++) {
    const x = -0.3 + k * 0.7
    m.box(0.66, 0.012, 1.33, x, 0.04, 0.03, '#2f6fa8')
    m.box(0.66, 0.2, 0.01, x, 0.05, -0.63, PAL.glassDeep)
    m.box(0.66, 0.2, 0.01, x, 0.05, 0.69, PAL.glassDeep)
  }
  for (let k = 0; k < 8; k++) m.box(2.1, 0.01, 0.09, 0.37, 0.58, -0.64 + k * 0.19, PAL.cream)
  for (const x of [-0.66, 1.41]) for (const z of [-0.7, 0.77]) m.cyl(0.015, 0.015, 0.54, 6, x, 0.04, z, '#9aa3ad')
  m.palm(-1.35, 0.04, -0.85, 0.55)
  m.palm(-0.45, 0.04, -0.85, 0.5)
  return m.build()
}

/** Family clinic (2x2): white render block, drop-off canopy, green cross pylon. */
function clinic() {
  const m = new ModelBuilder()
  m.box(1.94, 0.04, 1.94, 0, 0, 0, '#c9c4bb')
  m.box(1.3, 0.55, 0.8, -0.27, 0.04, -0.4, '#f4f1ea')
  m.box(0.67, 0.55, 0.6, -0.6, 0.04, 0.3, '#f4f1ea')
  m.najdiRoof(1.3, 0.8, -0.27, 0.59, -0.4, PAL.plaster, 0.04)
  m.box(0.67, 0.03, 0.47, 0.13, 0.27, 0.23, '#f4f1ea')
  m.box(0.1, 0.7, 0.1, 0.57, 0.04, 0.07, PAL.plaster)
  m.box(0.17, 0.05, 0.03, 0.57, 0.62, 0.12, '#1f9a5a')
  m.box(0.05, 0.17, 0.03, 0.57, 0.56, 0.12, '#1f9a5a')
  for (const [x, z] of [[0.5, 0.6], [0.75, 0.45], [-0.85, 0.85]]) m.palm(x, 0.04, z, 0.5)
  return m.build()
}

/** Heritage hotel (2x2): stepped mud-brick wings round a palm courtyard with a reflecting pool. */
function hotel() {
  const m = new ModelBuilder()
  m.box(1.94, 0.04, 1.94, 0, 0, 0, PAL.paving)
  const F = 0.25
  for (let l = 0; l < 4; l++) {
    const s = l * 0.09
    const c = l % 2 ? PAL.mudLight : PAL.mud
    m.box(1.73 - s, F, 0.53, 0, 0.04 + l * F, -0.67 - s * 0.5 + 0.09 * l * 0.5, c)
    m.crenels(1.73 - s, 0.53, 0, 0.04 + (l + 1) * F, -0.67, PAL.cream, 0.04)
    if (l < 3) {
      for (const sx of [-1, 1]) {
        m.box(0.4 - s * 0.5, F, 1.07, sx * (0.67 + s * 0.25), 0.04 + l * F, 0.13, c)
        m.crenels(0.4 - s * 0.5, 1.07, sx * (0.67 + s * 0.25), 0.04 + (l + 1) * F, 0.13, PAL.cream, 0.04)
      }
    }
  }
  m.box(0.33, 0.02, 1.2, 0, 0.04, 0.13, PAL.cream)
  m.box(0.28, 0.01, 1.15, 0, 0.055, 0.13, PAL.pool)
  for (const z of [-0.3, 0.1, 0.5]) for (const sx of [-1, 1]) m.palm(sx * 0.29, 0.04, z, 0.5)
  m.cyl(0.13, 0.16, 1.15, 12, -0.77, 0.04, -0.8, PAL.mud)
  return m.build()
}

const cache = new Map<string, THREE.BufferGeometry>()

export const VARIANTS: Record<BuildingType, number> = { tower: 3, midrise: 2, villa: 2, amenity: 1, roundabout: 1, parking: 3, mosque: 1, mall: 1, school: 1, construction: 1, najdi: 2, townhouse: 2, souq: 2, office: 2, gate: 1, clubhouse: 1, clinic: 1, hotel: 1, sales: 1, expo: 1 }

/** Sales pavilion (2x2): glazed hall under a floating limestone canopy, reflecting pool, media pylon. */
function sales() {
  const m = new ModelBuilder()
  m.box(1.94, 0.04, 1.94, 0, 0, 0, PAL.paving)
  m.box(1.33, 0.37, 0.93, 0, 0.04, 0.27, PAL.glassDeep)
  m.box(1.73, 0.08, 1.27, 0, 0.41, 0.2, PAL.plaster)
  m.crenels(1.73, 1.27, 0, 0.49, 0.2, PAL.cream, 0.05)
  m.vents(1.6, 0, 0.45, -0.44, PAL.mudDeep)
  m.box(1.2, 0.02, 0.27, 0, 0.04, -0.63, PAL.cream)
  m.box(1.14, 0.01, 0.21, 0, 0.06, -0.63, PAL.pool)
  m.frustum(0.12, 0.08, 0.74, 0.73, 0.04, -0.63, PAL.plaster)
  for (const [x, z] of [[-0.87, 0], [0.87, 0], [-0.8, -0.4]]) m.palm(x, 0.04, z, 0.55)
  return m.build()
}

/** Exhibition centre (5x4): ring of halls round a courtyard of tents, A-frame portals on the facade. */
function expo() {
  const m = new ModelBuilder()
  m.box(4.9, 0.04, 3.9, 0, 0, 0, '#bdb8af')
  const T = 0.8
  for (const [w, d, x, z] of [[4.6, T, 0, 1.0], [4.6, T, 0, -1.0], [T, 1.2, -1.9, 0], [T, 1.2, 1.9, 0]]) {
    m.box(w, 0.32, d, x, 0.04, z, '#dcdde0')
    m.box(w + 0.04, 0.03, d + 0.04, x, 0.36, z, '#eceded')
  }
  m.box(1.5, 0.16, 0.8, -0.6, 0.04, 0, '#f7f7f5')
  m.box(1.1, 0.16, 0.6, 0.85, 0.04, 0.05, '#f7f7f5')
  for (let k = 0; k < 7; k++) {
    const x = -2.0 + k * 0.67
    m.box(0.22, 0.42, 0.12, x, 0.04, 1.47, '#1f2d5c')
    if (k < 6) m.box(0.42, 0.12, 0.01, x + 0.33, 0.12, 1.41, '#3150a8')
  }
  for (let k = 0; k < 12; k++) m.palm(-2.2 + k * 0.4, 0.04, 1.75, 0.3)
  return m.build()
}

const EXTRA: Partial<Record<BuildingType, () => THREE.BufferGeometry>> = { gate, clubhouse, clinic, hotel, sales, expo }

export function buildingGeometry(type: BuildingType, variant: number) {
  const k = `${type}:${variant}`
  let g = cache.get(k)
  if (!g) {
    const extra = EXTRA[type]
    g = extra
      ? extra()
      : type === 'tower'
        ? tower(variant)
        : type === 'midrise'
          ? midrise(variant)
          : type === 'villa'
            ? villa(variant)
            : type === 'roundabout'
              ? roundabout()
              : type === 'parking'
                ? parking(variant)
                : type === 'mosque'
                  ? mosque()
                  : type === 'mall'
                    ? mall()
                    : type === 'school'
                      ? school()
                      : type === 'construction'
                        ? construction()
                        : type === 'najdi'
                          ? najdi(variant)
                          : type === 'townhouse'
                            ? townhouse(variant)
                            : type === 'souq'
                              ? souq(variant)
                              : type === 'office'
                                ? office(variant)
                                : park()
    cache.set(k, g)
  }
  return g
}

export const buildingMaterial = new THREE.MeshStandardMaterial({
  vertexColors: true,
  flatShading: true,
  roughness: 0.82,
  metalness: 0.02,
})

/** Shared uniforms for the curtain-wall shader (driven by the current look). */
export const glassUniforms = {
  uLit: { value: 0.5 },
  uFrame: { value: new THREE.Color('#efe9df') },
}

/**
 * Curtain-wall glass: reflective panes with mullions every window and slab lines every floor,
 * computed from world position so every building gets crisp windows with no textures.
 * A few windows glow warm, so towers look lived-in at golden hour.
 */
export const glassMaterial = (() => {
  const m = new THREE.MeshStandardMaterial({ color: PAL.glassDeep, roughness: 0.08, metalness: 0.65, envMapIntensity: 1.4 })
  m.onBeforeCompile = (shader) => {
    shader.uniforms.uLit = glassUniforms.uLit
    shader.uniforms.uFrame = glassUniforms.uFrame
    shader.vertexShader = shader.vertexShader
      .replace('#include <common>', '#include <common>\nvarying vec3 vWPos;\nvarying vec3 vWN;')
      .replace(
        '#include <begin_vertex>',
        `#include <begin_vertex>
        vWPos = (modelMatrix * vec4(transformed, 1.0)).xyz;
        vWN = normalize(mat3(modelMatrix) * objectNormal);`,
      )
    shader.fragmentShader = shader.fragmentShader
      .replace('#include <common>', '#include <common>\nvarying vec3 vWPos;\nvarying vec3 vWN;\nuniform float uLit;\nuniform vec3 uFrame;')
      .replace(
        'void main() {',
        `void main() {
        float frameMask = 0.0;
        float litMask = 0.0;`,
      )
      .replace(
        '#include <color_fragment>',
        `#include <color_fragment>
        vec3 wn = normalize(vWN);
        if (abs(wn.y) < 0.5) {
          float along = abs(wn.x) > abs(wn.z) ? vWPos.z : vWPos.x;
          float fy = fract(vWPos.y * 2.38);
          float fx = fract(along * 3.6);
          frameMask = clamp(step(fx, 0.09) + step(fy, 0.16), 0.0, 1.0);
          vec2 cell = vec2(floor(along * 3.6), floor(vWPos.y * 2.38));
          float h = fract(sin(dot(cell, vec2(12.9898, 78.233))) * 43758.5453);
          litMask = (1.0 - frameMask) * step(0.8, h) * uLit;
          // panes darken slightly with height variation so facades aren't flat
          diffuseColor.rgb *= 0.85 + 0.25 * fract(h * 7.0);
          diffuseColor.rgb = mix(diffuseColor.rgb, uFrame, frameMask);
        }`,
      )
      .replace(
        '#include <roughnessmap_fragment>',
        `#include <roughnessmap_fragment>
        roughnessFactor = mix(roughnessFactor, 0.75, frameMask);`,
      )
      .replace(
        '#include <metalnessmap_fragment>',
        `#include <metalnessmap_fragment>
        metalnessFactor = mix(metalnessFactor, 0.0, frameMask);`,
      )
      .replace(
        '#include <emissivemap_fragment>',
        `#include <emissivemap_fragment>
        totalEmissiveRadiance += vec3(1.0, 0.74, 0.42) * litMask * 1.1;`,
      )
  }
  return m
})()

export const buildingMaterials = [buildingMaterial, glassMaterial]
