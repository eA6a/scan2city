import * as THREE from 'three'
import type { Plan, Room, RoomKind } from '../lib/plans'
import { BoxSoup, glassSoup, wallSoup } from '../scene/planMesh'
import { C, furnish, Kit, type Mat } from './furniture'
import { bathTexture, friezeTexture, grassTexture, najdiDoorTexture, paverTexture, porcelainTexture, saduTexture, woodTexture } from './textures'

/**
 * Builds a walkable home from its plan, in metres (x = u, z = v, y up).
 * Every level has two wall sets: full height for walking, and cut at chest height for the
 * dollhouse view. The tour swaps them by camera height.
 */

export interface InteriorLevel {
  level: number
  group: THREE.Group
  full: THREE.Group
  cut: THREE.Group
  furniture: THREE.Group
  /** Things hanging from the ceiling: hidden in the dollhouse view. */
  ceiling: THREE.Group
  floors: THREE.Mesh[]
}

export interface Interior {
  root: THREE.Group
  levels: InteriorLevel[]
  dispose: () => void
}

type FloorMat = 'wood' | 'porcelain' | 'bath' | 'paver' | 'grass'

const FLOOR_OF: Record<RoomKind, FloorMat> = {
  living: 'wood',
  bedroom: 'wood',
  master: 'wood',
  family: 'wood',
  dining: 'wood',
  majlis: 'porcelain',
  kitchen: 'porcelain',
  entry: 'porcelain',
  hall: 'porcelain',
  maid: 'porcelain',
  laundry: 'porcelain',
  store: 'porcelain',
  stairs: 'porcelain',
  bath: 'bath',
  guestwc: 'bath',
  balcony: 'paver',
  terrace: 'paver',
  garden: 'grass',
}

let shared: ReturnType<typeof makeMaterials> | null = null

function makeMaterials() {
  const floor = (map: THREE.Texture, roughness: number) => new THREE.MeshStandardMaterial({ map, roughness, metalness: 0 })
  const vc = (roughness: number, metalness = 0, extra: Partial<THREE.MeshStandardMaterialParameters> = {}) => new THREE.MeshStandardMaterial({ vertexColors: true, roughness, metalness, ...extra })
  const furniture: Record<Mat, THREE.Material> = {
    fabric: vc(0.95),
    wood: vc(0.55),
    lacquer: vc(0.35),
    metal: vc(0.3, 0.75),
    stone: vc(0.18, 0.02),
    linen: vc(1),
    plant: vc(0.8, 0, { flatShading: true }),
    rug: new THREE.MeshStandardMaterial({ map: saduTexture(), roughness: 1 }),
    screen: vc(0.12, 0.3),
    glow: vc(0.6, 0, { emissive: new THREE.Color('#ffd7a1'), emissiveIntensity: 1.6 }),
    water: new THREE.MeshStandardMaterial({ color: '#dff4fb', transparent: true, opacity: 0.22, roughness: 0.05, depthWrite: false }),
    frieze: new THREE.MeshStandardMaterial({ map: friezeTexture(), roughness: 0.9, emissive: new THREE.Color('#f3efe8'), emissiveIntensity: 0.06 }),
    door: new THREE.MeshStandardMaterial({ map: najdiDoorTexture(), roughness: 0.7 }),
  }
  return {
    // a touch of self-light on walls and ceilings stands in for bounced daylight
    wall: vc(0.92, 0, { emissive: new THREE.Color('#f3efe8'), emissiveIntensity: 0.08 }),
    floors: {
      wood: floor(woodTexture(), 0.5),
      porcelain: floor(porcelainTexture(), 0.22),
      bath: floor(bathTexture(), 0.35),
      paver: floor(paverTexture(), 0.85),
      grass: floor(grassTexture(), 1),
    } as Record<FloorMat, THREE.MeshStandardMaterial>,
    glass: new THREE.MeshStandardMaterial({ color: '#cfe6ee', transparent: true, opacity: 0.16, roughness: 0.04, metalness: 0.1, depthWrite: false }),
    frame: new THREE.MeshStandardMaterial({ color: '#34373a', roughness: 0.4, metalness: 0.6 }),
    ceiling: new THREE.MeshStandardMaterial({ color: '#f7f5f1', roughness: 1, emissive: new THREE.Color('#fbf7ef'), emissiveIntensity: 0.42 }),
    downlight: new THREE.MeshStandardMaterial({ color: '#fff8ec', emissive: new THREE.Color('#fff2dc'), emissiveIntensity: 2.2 }),
    slab: new THREE.MeshStandardMaterial({ color: '#d9d3ca', roughness: 0.9 }),
    pool: new THREE.MeshStandardMaterial({ color: '#2fa7c2', roughness: 0.04, metalness: 0.15, emissive: new THREE.Color('#0f5868'), emissiveIntensity: 0.35, transparent: true, opacity: 0.92 }),
    furniture,
  }
}

export const interiorMaterials = () => (shared ??= makeMaterials())

const mesh = (g: THREE.BufferGeometry | null, m: THREE.Material, shadow = true) => {
  if (!g) return null
  const x = new THREE.Mesh(g, m)
  x.castShadow = shadow
  x.receiveShadow = true
  return x
}

/** Steps of a dog-leg stair from `level` to `level + 1`: up the west half, landing, back down the east half. */
function stairSoup(s: { u: number; v: number; w: number; d: number }, y0: number, rise: number, limit: number, soup: BoxSoup) {
  const n = 9
  const h = rise / 2 / n
  const tread = 0.28
  const half = s.w / 2
  const start = s.v + 0.9
  const landing = start + n * tread
  for (let i = 0; i < n; i++) {
    const top = y0 + h * (i + 1)
    if (top - y0 > limit) break
    soup.box(s.u + 0.05, top - h, start + i * tread, s.u + half - 0.05, top, start + (i + 1) * tread, '#e9e4dc', '#f4f0ea')
    soup.box(s.u + 0.05, y0, start + i * tread, s.u + half - 0.05, top - h, start + (i + 1) * tread, '#cfc8bd')
  }
  if (rise / 2 <= limit) {
    soup.box(s.u + 0.05, y0 + rise / 2 - 0.25, landing, s.u + s.w - 0.05, y0 + rise / 2, landing + 1.15, '#e9e4dc', '#f4f0ea')
    for (let i = 0; i < n; i++) {
      const top = y0 + rise / 2 + h * (i + 1)
      if (top - y0 > limit) break
      const z1 = landing - i * tread
      soup.box(s.u + half + 0.05, top - h, z1 - tread, s.u + s.w - 0.05, top, z1, '#e9e4dc', '#f4f0ea')
    }
  }
  return { start, landing, half }
}

/** Waypoints up a dog-leg stair (plan u, v and height), for walking between levels. */
export function stairPath(s: { u: number; v: number; w: number; d: number }, y0: number, rise: number): [number, number, number][] {
  const n = 9
  const start = s.v + 0.9
  const landing = start + n * 0.28
  const qx = s.u + s.w / 4
  const ex = s.u + (s.w * 3) / 4
  return [
    [qx, start - 0.4, y0],
    [qx, landing - 0.1, y0 + rise / 2],
    [s.u + s.w / 2, landing + 0.5, y0 + rise / 2],
    [ex, landing - 0.1, y0 + rise / 2],
    [ex, start - 0.3, y0 + rise],
  ]
}

function addFloor(soups: Map<FloorMat, BoxSoup>, r: Room, y: number, v0 = r.v, v1 = r.v + r.d) {
  const m = FLOOR_OF[r.kind]
  let s = soups.get(m)
  if (!s) soups.set(m, (s = new BoxSoup()))
  s.plane(r.u, v0, r.u + r.w, v1, y, '#ffffff')
}

export function buildInterior(plan: Plan, opts: { cutHeight: number }): Interior {
  const M = interiorMaterials()
  const root = new THREE.Group()
  const owned: THREE.BufferGeometry[] = []
  const add = (parent: THREE.Object3D, o: THREE.Object3D | null) => {
    if (!o) return
    parent.add(o)
    o.traverse((c) => {
      if ((c as THREE.Mesh).geometry) owned.push((c as THREE.Mesh).geometry)
    })
  }
  const LH = plan.levelHeight
  const H = plan.ceiling
  const levels: InteriorLevel[] = []
  const flightLevels = new Set(plan.stairs.map((s) => s.level))

  for (let l = 0; l < plan.levels; l++) {
    const y = l * LH
    const group = new THREE.Group()
    const full = new THREE.Group()
    const cut = new THREE.Group()
    const ceiling = new THREE.Group()
    const furniture = new THREE.Group()
    group.add(full, cut, ceiling, furniture)
    const rooms = plan.rooms.filter((r) => r.level === l)
    const indoor = rooms.filter((r) => !r.outdoor)
    const kit = furnish(plan, new Kit(), (lv) => lv * LH, l)

    // floors and the slab under them
    const floorSoups = new Map<FloorMat, BoxSoup>()
    const slab = new BoxSoup()
    for (const r of rooms) {
      if (r.kind === 'garden') continue
      if (r.kind === 'stairs' && l > 0) {
        // void over the flight below, landing strip at the front
        addFloor(floorSoups, r, y + 0.003, r.v, r.v + 0.9)
        slab.box(r.u, y - 0.3, r.v, r.u + r.w, y, r.v + 0.9, '#d9d3ca')
        continue
      }
      addFloor(floorSoups, r, y + 0.003)
      slab.box(r.u - (r.outdoor ? 0 : 0.24), y - 0.3, r.v - (r.outdoor ? 0 : 0.24), r.u + r.w + (r.outdoor ? 0 : 0.24), y, r.v + r.d + (r.outdoor ? 0 : 0.24), '#d9d3ca')
    }
    // floors are returned separately: the scene mounts them so they can take taps
    const floors: THREE.Mesh[] = []
    for (const [m, s] of floorSoups) {
      const fm = mesh(s.geometry(), M.floors[m], false)
      if (fm) {
        fm.userData.level = l
        floors.push(fm)
        owned.push(fm.geometry)
      }
    }
    add(group, mesh(slab.geometry(), M.slab))

    // walls: full height and dollhouse cut
    add(full, mesh(wallSoup(plan, l, { height: H, face: '#f3f0ea', cap: '#f3f0ea', y }).geometry(), M.wall))
    add(cut, mesh(wallSoup(plan, l, { height: opts.cutHeight, face: '#f3f0ea', cap: '#3a3631', y }).geometry(), M.wall))
    add(full, mesh(glassSoup(plan, l, H, y).geometry(), M.glass, false))
    add(cut, mesh(glassSoup(plan, l, opts.cutHeight, y).geometry(), M.glass, false))

    // window frames, door leaves and the front door
    const frames = new BoxSoup()
    const leaves = new BoxSoup()
    for (const o of plan.openings) {
      if (o.level !== l) continue
      const t = 0.05
      const along = (a: number, b: number, y0: number, y1: number, depth = 0.08) =>
        o.axis === 'u' ? frames.box(a, y + y0, o.at - depth / 2, b, y + y1, o.at + depth / 2, '#34373a') : frames.box(o.at - depth / 2, y + y0, a, o.at + depth / 2, y + y1, b, '#34373a')
      if (o.type === 'window' || o.type === 'glassdoor') {
        along(o.from, o.from + t, o.sill, o.head)
        along(o.to - t, o.to, o.sill, o.head)
        along(o.from, o.to, o.head - t, o.head)
        along(o.from, o.to, o.sill, o.sill + t)
        const len = o.to - o.from
        const parts = Math.max(1, Math.round(len / 1.4))
        for (let i = 1; i < parts; i++) along(o.from + (len * i) / parts - t / 2, o.from + (len * i) / parts + t / 2, o.sill, o.head)
        // the majlis keeps its privacy behind a timber mashrabiya lattice
        const owner = plan.rooms.find((r) => o.rooms.includes(r.id) && r.kind === 'majlis')
        if (owner && o.type === 'window') {
          const into = o.axis === 'u' ? Math.sign(owner.v + owner.d / 2 - o.at) || 1 : Math.sign(owner.u + owner.w / 2 - o.at) || 1
          const at = o.at + into * 0.07
          const lat = kit.soup('wood')
          const bar = (a: number, b: number, y0: number, y1: number) =>
            o.axis === 'u' ? lat.box(a, y + y0, at - 0.012, b, y + y1, at + 0.012, C.walnut) : lat.box(at - 0.012, y + y0, a, at + 0.012, y + y1, b, C.walnut)
          const cell = 0.12
          for (let a = o.from + cell; a < o.to - 0.02; a += cell) bar(a - 0.012, a + 0.012, o.sill, o.head)
          for (let h = o.sill + cell; h < o.head - 0.02; h += cell) bar(o.from, o.to, h - 0.012, h + 0.012)
        }
        continue
      }
      const room = plan.rooms.find((r) => r.id === o.rooms[0])
      const into = room ? (o.axis === 'u' ? Math.sign(room.v + room.d / 2 - o.at) || 1 : Math.sign(room.u + room.w / 2 - o.at) || 1) : 1
      const len = o.to - o.from
      const lh = Math.min(o.head - 0.02, 2.12)
      if (o.type === 'entrance') {
        // painted Najdi timber front door with a brass pull
        if (o.axis === 'u') kit.soup('door').box(o.from + 0.03, y, o.at - 0.03, o.to - 0.03, y + lh, o.at + 0.03, '#ffffff')
        else kit.soup('door').box(o.at - 0.03, y, o.from + 0.03, o.at + 0.03, y + lh, o.to - 0.03, '#ffffff')
        const hx = o.axis === 'u' ? o.to - 0.18 : o.at
        const hz = o.axis === 'u' ? o.at : o.to - 0.18
        frames.box(hx - 0.02, y + 0.8, hz - 0.08, hx + 0.02, y + 1.6, hz + 0.08, '#b8913a')
        continue
      }
      // interior door open against the wall, hinged at `from`
      if (o.axis === 'u') {
        const z0 = into > 0 ? o.at : o.at - len
        leaves.box(o.from + 0.02, y, z0 + (into > 0 ? 0.05 : 0), o.from + 0.06, y + lh, z0 + len - (into > 0 ? 0 : 0.05), '#d9c3a3')
      } else {
        const x0 = into > 0 ? o.at : o.at - len
        leaves.box(x0 + (into > 0 ? 0.05 : 0), y, o.from + 0.02, x0 + len - (into > 0 ? 0 : 0.05), y + lh, o.from + 0.06, '#d9c3a3')
      }
    }
    add(full, mesh(frames.geometry(), M.frame))
    add(full, mesh(leaves.geometry(), M.furniture.wood))

    // ceilings with downlights (no ceiling over a stairwell that continues up)
    const ceil = new BoxSoup()
    const lights = new BoxSoup()
    for (const r of indoor) {
      if (r.kind === 'stairs' && flightLevels.has(l)) continue
      ceil.plane(r.u - 0.15, r.v - 0.15, r.u + r.w + 0.15, r.v + r.d + 0.15, y + H, '#f7f5f1', true)
      const nx = Math.max(1, Math.round(r.w / 2.2))
      const nz = Math.max(1, Math.round(r.d / 2.2))
      for (let i = 0; i < nx; i++)
        for (let j = 0; j < nz; j++) lights.cyl(r.u + (r.w * (i + 0.5)) / nx, y + H - 0.012, r.v + (r.d * (j + 0.5)) / nz, 0.07, 0.07, 0.01, '#ffffff', 12)
    }
    add(ceiling, mesh(ceil.geometry(), M.ceiling, true))
    add(ceiling, mesh(lights.geometry(), M.downlight, false))

    // stairs: full flight for walking, cut flight for the dollhouse
    for (const s of plan.stairs.filter((st) => st.level === l)) {
      const fullS = new BoxSoup()
      stairSoup(s, y, LH, LH, fullS)
      const cutS = new BoxSoup()
      stairSoup(s, y, LH, opts.cutHeight, cutS)
      add(full, mesh(fullS.geometry(), M.floors.porcelain))
      add(cut, mesh(cutS.geometry(), M.floors.porcelain))
    }

    // balcony railings, terrace parapets, stairwell rails
    const rails = new BoxSoup()
    const railGlass = new BoxSoup()
    // rendered bodies (vertex coloured), unlike `rails` which take the dark frame material
    const parapets = new BoxSoup()
    const merlons = (u0: number, v0: number, u1: number, v1: number, top: number, c: string, soup = parapets) => {
      const alongU = u1 - u0 >= v1 - v0
      const L = alongU ? u1 - u0 : v1 - v0
      const n = Math.max(1, Math.floor(L / 0.6))
      for (let i = 0; i < n; i++) {
        const m = (alongU ? u0 : v0) + (L * (i + 0.5)) / n
        for (const [w, dy] of [[0.36, 0], [0.24, 0.12], [0.12, 0.24]] as const) {
          if (alongU) soup.box(m - w / 2, top + dy, v0, m + w / 2, top + dy + 0.12, v1, c)
          else soup.box(u0, top + dy, m - w / 2, u1, top + dy + 0.12, m + w / 2, c)
        }
      }
    }
    for (const r of rooms) {
      if (r.kind === 'balcony') {
        railGlass.box(r.u, y, r.v, r.u + r.w, y + 1.05, r.v + 0.03, '#ffffff')
        railGlass.box(r.u, y, r.v, r.u + 0.03, y + 1.05, r.v + r.d, '#ffffff')
        railGlass.box(r.u + r.w - 0.03, y, r.v, r.u + r.w, y + 1.05, r.v + r.d, '#ffffff')
        rails.box(r.u, y + 1.05, r.v - 0.02, r.u + r.w, y + 1.1, r.v + 0.05, '#34373a')
      }
      if (r.kind === 'terrace') {
        // limestone parapet crowned with stepped shurfat
        const c = '#e4d6bd'
        const runs: [number, number, number, number][] = [
          [r.u - 0.2, r.v - 0.2, r.u + r.w + 0.2, r.v],
          [r.u - 0.2, r.v, r.u, r.v + r.d],
          [r.u + r.w, r.v, r.u + r.w + 0.2, r.v + r.d],
        ]
        for (const [a, b, cc, d] of runs) {
          parapets.box(a, y, b, cc, y + 1.1, d, c)
          merlons(a, b, cc, d, y + 1.1, c)
        }
      }
      if (r.kind === 'stairs' && l > 0) {
        rails.box(r.u + r.w / 2, y, r.v + 0.88, r.u + r.w, y + 1.0, r.v + 0.92, '#34373a')
        rails.box(r.u + r.w / 2 - 0.02, y, r.v + 0.9, r.u + r.w / 2 + 0.02, y + 1.0, r.v + r.d - 0.1, '#34373a')
      }
    }
    add(group, mesh(rails.geometry(), M.frame))

    // villa exterior, Salmani style: limestone floor bands, a carved triangle frieze under the
    // roofline and a crenellated parapet. Walk view only: in the dollhouse the walls are cut
    // below these heights.
    if (plan.plot && indoor.length) {
      const T = 0.26
      const u0 = Math.min(...indoor.map((r) => r.u)) - T
      const v0 = Math.min(...indoor.map((r) => r.v)) - T
      const u1 = Math.max(...indoor.map((r) => r.u + r.w)) + T
      const v1 = Math.max(...indoor.map((r) => r.v + r.d)) + T
      const stone = '#d9c7a6'
      const ring = (soup: BoxSoup, y0: number, y1: number, out: number, c: string) => {
        soup.box(u0 - out, y0, v0 - out, u1 + out, y1, v0, c)
        soup.box(u0 - out, y0, v1, u1 + out, y1, v1 + out, c)
        soup.box(u0 - out, y0, v0, u0, y1, v1, c)
        soup.box(u1, y0, v0, u1 + out, y1, v1, c)
      }
      const ext = new BoxSoup()
      ring(ext, y + H, y + H + 0.28, 0.1, stone)
      const topLevel = !plan.rooms.some((r) => r.level === l + 1 && !r.outdoor)
      if (topLevel) {
        const fr = new BoxSoup()
        ring(fr, y + H - 0.34, y + H - 0.04, 0.03, '#ffffff')
        add(full, mesh(fr.geometry(), M.furniture.frieze, false))
        // roof parapet with shurfat
        const py = y + H + 0.28
        const pt = 0.2
        const sides: [number, number, number, number][] = [
          [u0, v0, u1, v0 + pt],
          [u0, v1 - pt, u1, v1],
          [u0, v0 + pt, u0 + pt, v1 - pt],
          [u1 - pt, v0 + pt, u1, v1 - pt],
        ]
        for (const [a, b, c, d] of sides) {
          ext.box(a, py, b, c, py + 0.6, d, stone)
          merlons(a, b, c, d, py + 0.6, stone, ext)
        }
      }
      add(full, mesh(ext.geometry(), M.wall))
    }
    add(group, mesh(parapets.geometry(), M.wall))
    add(group, mesh(railGlass.geometry(), M.glass, false))

    // villa plot: lawn, paths, boundary wall with a gate, pool and palms
    if (l === 0 && plan.plot) {
      const p = plan.plot
      const lawn = new BoxSoup()
      lawn.plane(p.u, p.v, p.u + p.w, p.v + p.d, -0.02, '#ffffff')
      add(group, mesh(lawn.geometry(), M.floors.grass, false))
      const path = new BoxSoup()
      path.plane(p.u, p.v, p.u + p.w, 0, 0.001, '#ffffff')
      path.plane(p.u, plan.d, p.u + p.w, plan.d + 1.4, 0.001, '#ffffff')
      add(group, mesh(path.geometry(), M.floors.paver, false))
      // boundary wall: 3 m limestone-coloured render on a stone plinth, stepped shurfat on top
      const wall = new BoxSoup()
      const wc = '#e2d2b6'
      const plinth = '#bfa987'
      const WH = 3.0
      const gate = [plan.w / 2 - 2.2, plan.w / 2 + 2.2]
      const runs: [number, number, number, number][] = [
        [p.u - 0.25, p.v - 0.25, gate[0], p.v],
        [gate[1], p.v - 0.25, p.u + p.w + 0.25, p.v],
        [p.u - 0.25, p.v + p.d, p.u + p.w + 0.25, p.v + p.d + 0.25],
        [p.u - 0.25, p.v, p.u, p.v + p.d],
        [p.u + p.w, p.v, p.u + p.w + 0.25, p.v + p.d],
      ]
      for (const [a, b, c, d] of runs) {
        wall.box(a - 0.02, 0, b - 0.02, c + 0.02, 0.5, d + 0.02, plinth)
        wall.box(a, 0.5, b, c, WH, d, wc)
        // shurfat: stepped merlons along the run
        const alongX = c - a > d - b
        const L = alongX ? c - a : d - b
        const n = Math.max(1, Math.floor(L / 0.7))
        for (let i = 0; i < n; i++) {
          const m = (alongX ? a : b) + (L * (i + 0.5)) / n
          for (const [w, y0] of [[0.42, 0], [0.28, 0.14], [0.14, 0.28]] as const) {
            if (alongX) wall.box(m - w / 2, WH + y0, b, m + w / 2, WH + y0 + 0.14, d, wc)
            else wall.box(a, WH + y0, m - w / 2, c, WH + y0 + 0.14, m + w / 2, wc)
          }
        }
      }
      for (const gx of gate) wall.box(gx - 0.35, 0, p.v - 0.35, gx + 0.35, WH + 0.5, p.v + 0.1, plinth)
      add(group, mesh(wall.geometry(), M.wall))
      // painted timber gate leaf, half open
      kit.soup('door').box(gate[0] + 0.35, 0, p.v - 0.18, plan.w / 2, 2.6, p.v - 0.1, '#ffffff')
      // white tensile car shade with an SUV in the front yard
      // (parked just inside the car gate, along the front wall: Riyadh front yards are shallow)
      const cx0 = Math.max(p.u + 0.3, plan.w / 2 - 2.9)
      const cx1 = Math.min(p.u + p.w - 0.3, plan.w / 2 + 2.9)
      const cz0 = p.v + 0.3
      const cz1 = Math.min(cz0 + 3.0, -0.4)
      if (cx1 - cx0 > 4.9 && cz1 - cz0 > 2.2) {
        kit.soup('linen').box(cx0, 2.6, cz0, cx1, 2.66, cz1, '#f6f4ee')
        for (const x of [cx0 + 0.2, cx1 - 0.2]) kit.soup('metal').box(x - 0.05, 0, cz1 - 0.12, x + 0.05, 2.6, cz1 - 0.02, C.chrome)
        const xc = (cx0 + cx1) / 2
        const zc = (cz0 + cz1) / 2
        kit.soup('lacquer').box(xc - 2.4, 0.35, zc - 0.95, xc + 2.4, 1.2, zc + 0.95, '#f1f1ee')
        kit.soup('screen').box(xc - 1.6, 1.2, zc - 0.88, xc + 1.4, 1.85, zc + 0.88, '#1d2a30')
        for (const [dx, dz] of [[-1.5, -0.9], [1.5, -0.9], [-1.5, 0.9], [1.5, 0.9]]) kit.soup('metal').cyl(xc + dx, 0, zc + dz, 0.36, 0.36, 0.7, C.black, 10)
      }
      if (plan.pool) {
        const q = plan.pool
        const coping = new BoxSoup()
        coping.box(q.u - 0.35, -0.02, q.v - 0.35, q.u + q.w + 0.35, 0.05, q.v, '#efe9df')
        coping.box(q.u - 0.35, -0.02, q.v + q.d, q.u + q.w + 0.35, 0.05, q.v + q.d + 0.35, '#efe9df')
        coping.box(q.u - 0.35, -0.02, q.v, q.u, 0.05, q.v + q.d, '#efe9df')
        coping.box(q.u + q.w, -0.02, q.v, q.u + q.w + 0.35, 0.05, q.v + q.d, '#efe9df')
        add(group, mesh(coping.geometry(), M.wall))
        const water = new BoxSoup()
        water.plane(q.u, q.v, q.u + q.w, q.v + q.d, -0.08, '#ffffff')
        add(group, mesh(water.geometry(), M.pool, false))
        // loungers
        for (const x of [q.u + q.w + 1.0, q.u + q.w + 2.0]) {
          kit.soup('fabric').box(x, 0.12, q.v + 0.2, x + 0.7, 0.3, q.v + 2.1, '#f1ece2')
          kit.soup('wood').box(x + 0.05, 0, q.v + 0.25, x + 0.65, 0.12, q.v + 2.05, C.oak)
        }
      }
      for (const [u, v, h] of [
        [p.u + 0.8, plan.d + 4.8, 5.5],
        [p.u + p.w - 0.9, plan.d + 2.2, 6.5],
        [p.u + 0.9, -2.8, 4.8],
      ]) {
        kit.soup('wood').cyl(u, 0, v, 0.2, 0.15, h, '#8a6a48', 8)
        kit.soup('wood').cyl(u, h - 0.7, v, 0.22, 0.4, 0.6, '#9c7a4c', 8) // skirt of dry fronds
        for (let i = 0; i < 10; i++) {
          const a = (i / 10) * Math.PI * 2
          const r = i % 2 ? 1.25 : 0.85
          kit.soup('plant').cyl(u + Math.cos(a) * r, h - 0.5 - (i % 2) * 0.3, v + Math.sin(a) * r, 0.04, 0.55, 0.45, i % 2 ? C.leaf : C.leaf2, 5)
        }
        kit.soup('plant').cyl(u, h - 0.1, v, 0.9, 0.05, 0.7, C.leaf, 7)
        for (let i = 0; i < 4; i++) {
          const a = (i / 4) * Math.PI * 2 + 0.4
          kit.soup('fabric').cyl(u + Math.cos(a) * 0.32, h - 0.75, v + Math.sin(a) * 0.32, 0.05, 0.14, 0.35, '#c0782d', 6) // date bunches
        }
      }
    }

    for (const [m, soup] of kit.soups) {
      const fm = mesh(soup.geometry(), M.furniture[m], m !== 'glow' && m !== 'water' && m !== 'rug')
      add(furniture, fm)
    }

    levels.push({ level: l, group, full, cut, ceiling, furniture, floors })
    root.add(group)
  }

  return {
    root,
    levels,
    dispose: () => owned.forEach((g) => g.dispose()),
  }
}
