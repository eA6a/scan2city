import type * as THREE from 'three'
import { roomLinks, type Link, type Opening, type Plan, type Room, type RoomKind } from '../lib/plans'
import { BoxSoup } from '../scene/planMesh'

/**
 * Furniture for every room, built from boxes and cylinders (one mesh per material).
 * Each room is furnished in a "canonical" frame: its main door on the south wall (z = cd),
 * x from 0 to cw. Rooms are rotated by quarter turns into the plan.
 */

export type Mat = 'fabric' | 'wood' | 'lacquer' | 'metal' | 'stone' | 'linen' | 'plant' | 'rug' | 'screen' | 'glow' | 'water' | 'frieze' | 'door'

export const C = {
  oatmeal: '#d8cdbd',
  sand: '#cbb79c',
  terracotta: '#a85f45',
  sage: '#6f8a72',
  navy: '#3d4a5c',
  walnut: '#6b4a32',
  oak: '#b48c60',
  white: '#f2efe9',
  greige: '#d6cfc4',
  black: '#2a2826',
  brass: '#b8913a',
  chrome: '#c9cdd1',
  marble: '#f1efea',
  porcelain: '#fbfbfa',
  leaf: '#4f7a3f',
  leaf2: '#6c9a4b',
  pot: '#c47d57',
  burgundy: '#6e1f1b',
  red: '#8c2a22',
  gold: '#c9902f',
  linen: '#efebe4',
} as const

export class Kit {
  soups = new Map<Mat, BoxSoup>()
  soup(m: Mat) {
    let s = this.soups.get(m)
    if (!s) this.soups.set(m, (s = new BoxSoup()))
    return s
  }
}

type Side = 'N' | 'S' | 'E' | 'W'

/** Canonical room frame: x across, z towards the door wall, y up from the floor. */
export class Frame {
  cw: number
  cd: number
  door: [number, number] | null = null
  windows = new Set<Side>()
  constructor(
    public r: Room,
    public side: Side,
    public y0: number,
  ) {
    const rotated = side === 'E' || side === 'W'
    this.cw = rotated ? r.d : r.w
    this.cd = rotated ? r.w : r.d
  }

  /** Canonical (x, z) -> plan (u, v). */
  map(x: number, z: number): [number, number] {
    const r = this.r
    switch (this.side) {
      case 'S':
        return [r.u + x, r.v + z]
      case 'N':
        return [r.u + r.w - x, r.v + r.d - z]
      case 'E':
        return [r.u + z, r.v + r.d - x]
      case 'W':
        return [r.u + r.w - z, r.v + x]
    }
  }

  box(k: Kit, m: Mat, x0: number, y0: number, z0: number, x1: number, y1: number, z1: number, color: THREE.ColorRepresentation, top: THREE.ColorRepresentation = color) {
    const [a, b] = this.map(x0, z0)
    const [c, d] = this.map(x1, z1)
    k.soup(m).box(Math.min(a, c), this.y0 + y0, Math.min(b, d), Math.max(a, c), this.y0 + y1, Math.max(b, d), color, top)
  }

  cyl(k: Kit, m: Mat, x: number, z: number, y0: number, r0: number, r1: number, h: number, color: THREE.ColorRepresentation, seg = 10) {
    const [u, v] = this.map(x, z)
    k.soup(m).cyl(u, this.y0 + y0, v, r0, r1, h, color, seg)
  }
}

const MAIN: RoomKind[] = ['hall', 'family', 'stairs', 'living', 'entry']

/** Find the main door side of a room and where its windows are. */
export function frameFor(plan: Plan, links: Link[], r: Room, y0: number): Frame {
  const kindOf = (id: string) => plan.rooms.find((x) => x.id === id)?.kind
  const into = links.filter((l) => l.b === r.id)
  const entry = into.find((l) => MAIN.includes(kindOf(l.a)!)) ?? into[0]
  let side: Side = 'S'
  if (entry) {
    const eps = 0.02
    if (Math.abs(entry.v - r.v) < eps) side = 'N'
    else if (Math.abs(entry.v - (r.v + r.d)) < eps) side = 'S'
    else if (Math.abs(entry.u - r.u) < eps) side = 'W'
    else side = 'E'
  }
  const f = new Frame(r, side, y0)
  // door interval in canonical x (for real openings; open edges count as the whole wall)
  const op = plan.openings.find((o) => o.level === r.level && o.rooms.includes(r.id) && entry && o.rooms.includes(entry.a) && o.type !== 'window')
  if (op) f.door = toCanonical(f, op)
  else f.door = [0, f.cw]
  for (const o of plan.openings) {
    if (o.level !== r.level || o.rooms[0] !== r.id || (o.type !== 'window' && o.type !== 'glassdoor')) continue
    f.windows.add(sideOf(f, o))
  }
  return f
}

function toCanonical(f: Frame, o: Opening): [number, number] {
  const r = f.r
  switch (f.side) {
    case 'S':
      return [o.from - r.u, o.to - r.u]
    case 'N':
      return [r.u + r.w - o.to, r.u + r.w - o.from]
    case 'E':
      return [r.v + r.d - o.to, r.v + r.d - o.from]
    case 'W':
      return [o.from - r.v, o.to - r.v]
  }
}

/** Which canonical wall an opening is on. */
function sideOf(f: Frame, o: Opening): Side {
  const mid = (o.from + o.to) / 2
  const [pu, pv] = o.axis === 'u' ? [mid, o.at] : [o.at, mid]
  // invert the frame mapping by testing the four walls
  const r = f.r
  const near = (a: number, b: number) => Math.abs(a - b) < 0.05
  const plan: Record<Side, boolean> = { N: near(pv, r.v), S: near(pv, r.v + r.d), W: near(pu, r.u), E: near(pu, r.u + r.w) }
  const wall = (Object.keys(plan) as Side[]).find((k) => plan[k]) ?? 'N'
  // plan wall -> canonical wall for this frame orientation
  const turn: Record<Side, Record<Side, Side>> = {
    S: { N: 'N', S: 'S', E: 'E', W: 'W' },
    N: { N: 'S', S: 'N', E: 'W', W: 'E' },
    E: { E: 'S', W: 'N', N: 'E', S: 'W' },
    W: { W: 'S', E: 'N', S: 'E', N: 'W' },
  }
  return turn[f.side][wall]
}

// --- pieces -----------------------------------------------------------------------------------

function plant(k: Kit, f: Frame, x: number, z: number, h = 1.2) {
  f.cyl(k, 'lacquer', x, z, 0, 0.17, 0.2, 0.36, C.pot, 10)
  f.cyl(k, 'plant', x, z, 0.32, 0.08, 0.36, h * 0.45, C.leaf, 7)
  f.cyl(k, 'plant', x, z, 0.32 + h * 0.3, 0.32, 0.02, h * 0.55, C.leaf2, 7)
}

function lamp(k: Kit, f: Frame, x: number, z: number, y: number) {
  f.cyl(k, 'metal', x, z, y, 0.07, 0.05, 0.3, C.brass, 8)
  f.cyl(k, 'glow', x, z, y + 0.28, 0.16, 0.11, 0.2, '#fff1d6', 12)
}

function chair(k: Kit, f: Frame, x: number, z: number, facing: Side, color: string = C.oatmeal) {
  const s = 0.23
  f.box(k, 'fabric', x - s, 0.42, z - s, x + s, 0.48, z + s, color)
  for (const [dx, dz] of [
    [-s + 0.03, -s + 0.03],
    [s - 0.03, -s + 0.03],
    [-s + 0.03, s - 0.03],
    [s - 0.03, s - 0.03],
  ])
    f.box(k, 'wood', x + dx - 0.02, 0, z + dz - 0.02, x + dx + 0.02, 0.42, z + dz + 0.02, C.walnut)
  const back: Record<Side, [number, number, number, number]> = {
    N: [x - s, z + s - 0.05, x + s, z + s],
    S: [x - s, z - s, x + s, z - s + 0.05],
    E: [x - s, z - s, x - s + 0.05, z + s],
    W: [x + s - 0.05, z - s, x + s, z + s],
  }
  const [a, b, c, d] = back[facing]
  f.box(k, 'fabric', a, 0.48, b, c, 0.9, d, color)
}

function table(k: Kit, f: Frame, x0: number, z0: number, x1: number, z1: number, h = 0.75, top: string = C.oak) {
  f.box(k, 'wood', x0, h - 0.04, z0, x1, h, z1, top)
  for (const [x, z] of [
    [x0 + 0.06, z0 + 0.06],
    [x1 - 0.06, z0 + 0.06],
    [x0 + 0.06, z1 - 0.06],
    [x1 - 0.06, z1 - 0.06],
  ])
    f.box(k, 'metal', x - 0.025, 0, z - 0.025, x + 0.025, h - 0.04, z + 0.025, C.black)
}

/** Brass coffee pot (dallah) and two small cups: Saudi hospitality on the table. */
function dallah(k: Kit, f: Frame, x: number, z: number, y: number) {
  f.cyl(k, 'metal', x, z, y, 0.07, 0.09, 0.08, C.brass, 12)
  f.cyl(k, 'metal', x, z, y + 0.08, 0.09, 0.035, 0.12, C.brass, 12)
  f.cyl(k, 'metal', x, z, y + 0.2, 0.035, 0.05, 0.06, C.brass, 12)
  f.cyl(k, 'metal', x, z, y + 0.26, 0.04, 0.005, 0.07, C.brass, 8)
  f.cyl(k, 'stone', x + 0.16, z + 0.05, y, 0.025, 0.035, 0.05, C.porcelain, 8)
  f.cyl(k, 'stone', x + 0.16, z - 0.07, y, 0.025, 0.035, 0.05, C.porcelain, 8)
}

function rug(k: Kit, f: Frame, x0: number, z0: number, x1: number, z1: number) {
  f.box(k, 'rug', x0, 0.002, z0, x1, 0.014, z1, '#ffffff')
}

function sofa(k: Kit, f: Frame, x0: number, z0: number, x1: number, z1: number, backSide: Side, color: string = C.oatmeal, accent: string = C.terracotta) {
  f.box(k, 'fabric', x0, 0.08, z0, x1, 0.42, z1, color)
  const t = 0.2
  const back: Record<Side, [number, number, number, number]> = {
    W: [x0, z0, x0 + t, z1],
    E: [x1 - t, z0, x1, z1],
    N: [x0, z0, x1, z0 + t],
    S: [x0, z1 - t, x1, z1],
  }
  const [a, b, c, d] = back[backSide]
  f.box(k, 'fabric', a, 0.42, b, c, 0.82, d, color)
  // arm rests
  if (backSide === 'W' || backSide === 'E') {
    f.box(k, 'fabric', x0, 0.42, z0, x1, 0.62, z0 + 0.16, color)
    f.box(k, 'fabric', x0, 0.42, z1 - 0.16, x1, 0.62, z1, color)
    const cx = backSide === 'W' ? x0 + t + 0.08 : x1 - t - 0.2
    f.box(k, 'fabric', cx, 0.42, z0 + 0.3, cx + 0.12, 0.74, z0 + 0.72, accent)
    f.box(k, 'fabric', cx, 0.42, z1 - 0.72, cx + 0.12, 0.74, z1 - 0.3, C.sage)
  } else {
    f.box(k, 'fabric', x0, 0.42, z0, x0 + 0.16, 0.62, z1, color)
    f.box(k, 'fabric', x1 - 0.16, 0.42, z0, x1, 0.62, z1, color)
    const cz = backSide === 'N' ? z0 + t + 0.08 : z1 - t - 0.2
    f.box(k, 'fabric', x0 + 0.3, 0.42, cz, x0 + 0.72, 0.74, cz + 0.12, accent)
    f.box(k, 'fabric', x1 - 0.72, 0.42, cz, x1 - 0.3, 0.74, cz + 0.12, C.sage)
  }
  f.box(k, 'metal', x0 + 0.05, 0, z0 + 0.05, x1 - 0.05, 0.08, z1 - 0.05, C.black)
}

// --- Saudi pieces -----------------------------------------------------------------------------

/** Ceiling height of the plan being furnished (set by `furnish`). */
let CEIL = 3.0

/** Carved Najdi gypsum frieze round the top of the walls, with a plain cornice above it. */
function frieze(k: Kit, f: Frame) {
  const { cw, cd } = f
  const y0 = CEIL - 0.44
  const y1 = y0 + 0.3
  const t = 0.02
  f.box(k, 'frieze', 0, y0, 0, cw, y1, t, '#ffffff')
  f.box(k, 'frieze', 0, y0, cd - t, cw, y1, cd, '#ffffff')
  f.box(k, 'frieze', 0, y0, t, t, y1, cd - t, '#ffffff')
  f.box(k, 'frieze', cw - t, y0, t, cw, y1, cd - t, '#ffffff')
  const c = 0.06
  f.box(k, 'stone', 0, y1, 0, cw, y1 + 0.06, c, C.white)
  f.box(k, 'stone', 0, y1, cd - c, cw, y1 + 0.06, cd, C.white)
  f.box(k, 'stone', 0, y1, c, c, y1 + 0.06, cd - c, C.white)
  f.box(k, 'stone', cw - c, y1, c, cw, y1 + 0.06, cd - c, C.white)
}

/** Brass fanoos lantern (standing), warm glass body, pierced cap. */
function lantern(k: Kit, f: Frame, x: number, z: number, y = 0, s = 1) {
  f.cyl(k, 'metal', x, z, y, 0.12 * s, 0.14 * s, 0.05 * s, C.brass, 6)
  f.cyl(k, 'glow', x, z, y + 0.05 * s, 0.1 * s, 0.1 * s, 0.32 * s, '#ffcf8a', 6)
  for (let i = 0; i < 6; i++) {
    const a = (i / 6) * Math.PI * 2 + Math.PI / 6
    f.cyl(k, 'metal', x + Math.cos(a) * 0.105 * s, z + Math.sin(a) * 0.105 * s, y + 0.05 * s, 0.008 * s, 0.008 * s, 0.32 * s, C.brass, 4)
  }
  f.cyl(k, 'metal', x, z, y + 0.37 * s, 0.14 * s, 0.03 * s, 0.17 * s, C.brass, 6)
  f.cyl(k, 'metal', x, z, y + 0.54 * s, 0.025 * s, 0.025 * s, 0.07 * s, C.brass, 6)
}

/** Incense burner (mabkhara): stepped wooden base, brass bowl with glowing coals. */
function mabkhara(k: Kit, f: Frame, x: number, z: number, y = 0) {
  f.box(k, 'wood', x - 0.1, y, z - 0.1, x + 0.1, y + 0.08, z + 0.1, C.walnut)
  f.box(k, 'wood', x - 0.07, y + 0.08, z - 0.07, x + 0.07, y + 0.2, z + 0.07, C.walnut)
  f.cyl(k, 'metal', x, z, y + 0.2, 0.06, 0.09, 0.06, C.gold, 8)
  f.cyl(k, 'glow', x, z, y + 0.25, 0.05, 0.05, 0.012, '#ff8a3d', 8)
}

/** Potted date palm for terraces and corners. */
function potPalm(k: Kit, f: Frame, x: number, z: number, h = 1.8) {
  f.cyl(k, 'lacquer', x, z, 0, 0.24, 0.3, 0.5, '#d9cbb2', 8)
  const top = 0.5 + h * 0.7
  f.cyl(k, 'wood', x, z, 0.5, 0.1, 0.07, top - 0.5, '#8a6a48', 7)
  // drooping outer fronds, a second tier, and the upright young fronds in the centre
  f.cyl(k, 'plant', x, z, top - 0.32, 0.72, 0.1, 0.34, C.leaf2, 9)
  f.cyl(k, 'plant', x, z, top - 0.12, 0.48, 0.06, 0.24, C.leaf, 8)
  f.cyl(k, 'plant', x, z, top, 0.16, 0.01, 0.38, C.leaf2, 6)
}

/** Floor seating (jalsa): firm cushion with a sadu-woven backrest. */
function jalsa(k: Kit, f: Frame, x0: number, z0: number, x1: number, z1: number, back: Side, seat: string = C.burgundy) {
  f.box(k, 'fabric', x0, 0, z0, x1, 0.16, z1, seat)
  const t = 0.18
  const b: Record<Side, [number, number, number, number]> = { N: [x0, z0, x1, z0 + t], W: [x0, z0, x0 + t, z1], E: [x1 - t, z0, x1, z1], S: [x0, z1 - t, x1, z1] }
  const [a, bb, c, dd] = b[back]
  f.box(k, 'rug', a, 0.16, bb, c, 0.62, dd, '#ffffff')
}

// --- rooms ------------------------------------------------------------------------------------

function bedroom(k: Kit, f: Frame, master: boolean) {
  const { cw, cd } = f
  const door = f.door ?? [0, 0.9]
  const doorLeft = (door[0] + door[1]) / 2 < cw / 2
  const bw = master ? 1.8 : cw >= 3.0 ? 1.4 : 1.2
  const bl = 2.05
  const zc = Math.min(Math.max(cd * 0.42, bw / 2 + 0.55), cd - 0.75 - bw / 2 - 0.1)
  // headboard against the side wall away from the door, bed along x
  const head = doorLeft ? cw : 0
  const x0 = doorLeft ? cw - bl : 0
  const x1 = doorLeft ? cw : bl
  f.box(k, 'wood', x0, 0, zc - bw / 2, x1, 0.3, zc + bw / 2, C.walnut)
  f.box(k, 'linen', x0 + (doorLeft ? 0 : 0.08), 0.3, zc - bw / 2 + 0.03, x1 - (doorLeft ? 0.08 : 0), 0.52, zc + bw / 2 - 0.03, C.linen)
  // duvet and throw towards the foot
  const fx0 = doorLeft ? x0 : x0 + bl * 0.35
  const fx1 = doorLeft ? x1 - bl * 0.35 : x1
  f.box(k, 'fabric', fx0, 0.52, zc - bw / 2 + 0.01, fx1, 0.56, zc + bw / 2 - 0.01, master ? C.sand : C.greige)
  const tx0 = doorLeft ? x0 : x1 - 0.45
  f.box(k, 'fabric', tx0, 0.56, zc - bw / 2, tx0 + 0.45, 0.59, zc + bw / 2, master ? C.terracotta : C.sage)
  // pillows and headboard
  const px = doorLeft ? cw - 0.45 : 0.1
  for (const dz of bw > 1.3 ? [-bw / 4, bw / 4] : [0]) f.box(k, 'linen', px, 0.52, zc + dz - 0.3, px + 0.35, 0.68, zc + dz + 0.3, '#ffffff')
  const hx = doorLeft ? head - 0.1 : 0
  f.box(k, 'fabric', hx, 0.3, zc - bw / 2 - 0.1, hx + 0.1, 1.25, zc + bw / 2 + 0.1, master ? C.oatmeal : C.greige)
  // nightstands and lamps
  for (const s of [-1, 1]) {
    const z = zc + s * (bw / 2 + 0.33)
    if (z - 0.23 < 0.05 || z + 0.23 > cd - 0.05) continue
    const nx0 = doorLeft ? cw - 0.48 : 0.02
    f.box(k, 'wood', nx0, 0, z - 0.23, nx0 + 0.46, 0.5, z + 0.23, C.oak)
    lamp(k, f, nx0 + 0.23, z, 0.5)
  }
  // wardrobe on the door wall, away from the door
  const wx0 = doorLeft ? Math.max(door[1] + 0.25, 0.05) : 0.05
  const wx1 = doorLeft ? cw - 0.05 : Math.min(door[0] - 0.25, cw - 0.05)
  const wl = Math.min(wx1 - wx0, 2.6)
  if (wl >= 1.0 && zc + bw / 2 < cd - 0.75) {
    const a = doorLeft ? wx1 - wl : wx0
    f.box(k, 'lacquer', a, 0, cd - 0.62, a + wl, 2.4, cd - 0.02, C.white)
    for (let i = 1; i < Math.round(wl / 0.6); i++) f.box(k, 'metal', a + (wl * i) / Math.round(wl / 0.6) - 0.01, 0.9, cd - 0.64, a + (wl * i) / Math.round(wl / 0.6) + 0.01, 1.4, cd - 0.62, C.brass)
  }
  // rug and an armchair by the window in larger rooms
  const rx0 = doorLeft ? x0 - 0.6 : x1 - 1.4
  rug(k, f, Math.max(0.1, rx0), zc - bw / 2 - 0.4, Math.min(cw - 0.1, rx0 + 2.0), zc + bw / 2 + 0.4)
  if (master && cw > 3.5 && cd > 4.2) {
    const ax = doorLeft ? 0.6 : cw - 0.6
    chair(k, f, ax, 0.65, 'N', C.sage)
    plant(k, f, doorLeft ? 0.35 : cw - 0.35, cd * 0.45, 1.0)
  }
}

function living(k: Kit, f: Frame, villa: boolean) {
  const { cw, cd } = f
  const deep = cd >= 4.4
  const lounge = deep ? Math.min(cd * 0.58, 3.6) : cd - 0.4
  const zc = lounge / 2 + 0.2
  const sw = Math.min(2.4, lounge - 0.4)
  // sofa against the west wall facing a TV wall on the east
  sofa(k, f, 0.12, zc - sw / 2, 1.05, zc + sw / 2, 'W', villa ? C.oatmeal : C.sand)
  if (cw > 3.4) {
    table(k, f, 1.55, zc - 0.5, 2.35, zc + 0.5, 0.4, C.walnut)
    dallah(k, f, 1.85, zc, 0.4)
  }
  rug(k, f, 0.9, zc - 1.25, Math.min(cw - 0.6, 3.4), zc + 1.25)
  if (cw > 3.6) {
    f.box(k, 'wood', cw - 0.45, 0, zc - 0.95, cw - 0.03, 0.5, zc + 0.95, C.walnut)
    f.box(k, 'screen', cw - 0.08, 1.0, zc - 0.7, cw - 0.03, 1.8, zc + 0.7, C.black)
    chair(k, f, Math.min(cw - 1.0, 2.9), 0.55, 'N', C.terracotta)
  }
  plant(k, f, cw - 0.35, 0.35, 1.5)
  // sadu cushions on the sofa, a lantern and the gypsum frieze
  for (const dz of [-sw / 4, sw / 4]) f.box(k, 'rug', 0.3, 0.42, zc + dz - 0.22, 0.42, 0.78, zc + dz + 0.22, '#ffffff')
  lantern(k, f, 0.35, Math.max(0.35, zc - sw / 2 - 0.35), 0, 1.4)
  if (villa) frieze(k, f)
  // dining near the hall
  if (deep) {
    const tz = Math.min(cd - 1.05, lounge + 1.0)
    const tw = villa ? 1.8 : 1.4
    const tx = cw / 2
    table(k, f, tx - tw / 2, tz - 0.45, tx + tw / 2, tz + 0.45)
    const n = villa ? 3 : 2
    for (let i = 0; i < n; i++) {
      const x = tx - tw / 2 + (tw / n) * (i + 0.5)
      chair(k, f, x, tz - 0.72, 'S')
      chair(k, f, x, tz + 0.72, 'N')
    }
  }
}

function kitchen(k: Kit, f: Frame) {
  const { cw, cd } = f
  const backWin = f.windows.has('N')
  // run of base cabinets on the back wall, fridge at the end
  const fridge = cw > 2.4
  const runEnd = fridge ? cw - 0.8 : cw - 0.05
  f.box(k, 'lacquer', 0.05, 0.1, 0.02, runEnd, 0.86, 0.62, C.greige)
  f.box(k, 'stone', 0.03, 0.86, 0.0, runEnd + 0.02, 0.9, 0.65, C.marble)
  f.box(k, 'metal', 0.05, 0, 0.06, runEnd, 0.1, 0.58, C.black)
  // hob and sink
  f.box(k, 'screen', cw * 0.25 - 0.3, 0.9, 0.12, cw * 0.25 + 0.3, 0.905, 0.55, C.black)
  f.box(k, 'metal', cw * 0.6 - 0.35, 0.86, 0.14, cw * 0.6 + 0.35, 0.902, 0.52, C.chrome)
  f.cyl(k, 'metal', cw * 0.6, 0.08, 0.9, 0.015, 0.015, 0.3, C.chrome, 6)
  if (!backWin) {
    f.box(k, 'lacquer', 0.05, 1.5, 0.02, runEnd, 2.25, 0.37, C.white)
    f.box(k, 'stone', 0.05, 0.9, 0.0, runEnd, 1.5, 0.02, '#e8e2d8')
  }
  if (fridge) f.box(k, 'metal', cw - 0.78, 0, 0.02, cw - 0.05, 2.0, 0.7, C.chrome)
  // L-run on the side wall
  if (cd >= 2.8) {
    const z1 = Math.min(cd - 1.0, 2.8)
    f.box(k, 'lacquer', 0.02, 0.1, 0.62, 0.62, 0.86, z1, C.greige)
    f.box(k, 'stone', 0.0, 0.86, 0.62, 0.65, 0.9, z1, C.marble)
  }
  // island in big kitchens
  if (cw >= 3.4 && cd >= 3.4) {
    const zc = cd * 0.62
    f.box(k, 'wood', cw / 2 - 0.6, 0, zc - 0.4, cw / 2 + 0.9, 0.86, zc + 0.4, C.oak)
    f.box(k, 'stone', cw / 2 - 0.65, 0.86, zc - 0.45, cw / 2 + 0.95, 0.9, zc + 0.45, C.marble)
    for (const x of [cw / 2 - 0.2, cw / 2 + 0.5]) {
      f.cyl(k, 'metal', x, zc + 0.75, 0, 0.03, 0.03, 0.65, C.black, 6)
      f.cyl(k, 'fabric', x, zc + 0.75, 0.65, 0.19, 0.19, 0.07, C.terracotta, 12)
    }
  }
}

function bath(k: Kit, f: Frame, small: boolean) {
  const { cw, cd } = f
  // vanity and mirror on the back wall
  const vw = Math.min(1.0, cw - 0.4)
  const vx = small ? cw / 2 : Math.min(cw - vw / 2 - 0.1, cw * 0.62)
  f.box(k, 'wood', vx - vw / 2, 0.35, 0.02, vx + vw / 2, 0.82, 0.5, C.walnut)
  f.box(k, 'stone', vx - vw / 2, 0.82, 0.02, vx + vw / 2, 0.86, 0.52, C.porcelain)
  f.cyl(k, 'stone', vx, 0.27, 0.86, 0.18, 0.15, 0.1, C.porcelain, 14)
  f.box(k, 'stone', vx - vw / 2 + 0.05, 1.15, 0.0, vx + vw / 2 - 0.05, 2.0, 0.02, '#cfd8dc')
  // toilet against the west wall
  const tz = Math.min(cd - 0.75, 1.05)
  f.box(k, 'stone', 0.02, 0, tz - 0.2, 0.22, 0.75, tz + 0.2, C.porcelain)
  f.box(k, 'stone', 0.22, 0, tz - 0.18, 0.62, 0.4, tz + 0.18, C.porcelain)
  if (small) return
  // walk-in shower with a glass screen in the far corner
  if (cw >= 1.9 && cd >= 2.4) {
    const sx = cw - 0.95
    f.box(k, 'stone', sx, 0, cd - 1.25, cw - 0.02, 0.04, cd - 0.95, '#d7dde0')
    f.box(k, 'stone', sx, 0, 0.6, cw - 0.02, 0.03, cd - 0.02, '#d7dde0')
    f.box(k, 'water', sx, 0.04, cd - 1.25, sx + 0.02, 2.0, cd - 0.02, '#ffffff')
    f.cyl(k, 'metal', cw - 0.3, cd - 0.3, 2.0, 0.12, 0.12, 0.02, C.chrome, 12)
  }
}

function majlis(k: Kit, f: Frame) {
  const { cw, cd } = f
  const d = 0.72
  // floor seating (jalsa) with sadu backrests along three walls, leaving the door wall open
  jalsa(k, f, 0.05, 0.05, cw - 0.05, 0.05 + d, 'N')
  jalsa(k, f, 0.05, 0.05 + d, 0.05 + d, cd - 0.9, 'W')
  jalsa(k, f, cw - 0.05 - d, 0.05 + d, cw - 0.05, cd - 0.9, 'E')
  frieze(k, f)
  // brass lanterns in the two far corners and on the tray
  lantern(k, f, 0.4, 0.4, 0.16, 1.2)
  lantern(k, f, cw - 0.4, 0.4, 0.16, 1.2)
  mabkhara(k, f, cw / 2 + 0.22, cd * 0.48 - 0.12, 0.3)
  // gold arm cushions
  for (const z of [1.3, cd - 1.5]) {
    if (z < 0.9 || z > cd - 1.0) continue
    f.box(k, 'fabric', 0.24, 0.16, z, 0.7, 0.36, z + 0.2, C.gold)
    f.box(k, 'fabric', cw - 0.7, 0.16, z, cw - 0.24, 0.36, z + 0.2, C.gold)
  }
  rug(k, f, d + 0.2, d + 0.2, cw - d - 0.2, cd - 1.0)
  // low tray table with the coffee pot
  f.cyl(k, 'metal', cw / 2, cd * 0.48, 0, 0.36, 0.36, 0.3, C.brass, 18)
  dallah(k, f, cw / 2 - 0.08, cd * 0.48, 0.3)
  // incense corner by the door
  mabkhara(k, f, cw - 0.3, cd - 0.6)
  potPalm(k, f, 0.4, cd - 0.55, 1.6)
}

function dining(k: Kit, f: Frame) {
  const { cw, cd } = f
  const tw = Math.min(2.2, cw - 1.4)
  const tz = cd / 2
  table(k, f, cw / 2 - tw / 2, tz - 0.5, cw / 2 + tw / 2, tz + 0.5, 0.75, C.walnut)
  const n = Math.max(2, Math.floor(tw / 0.6))
  for (let i = 0; i < n; i++) {
    const x = cw / 2 - tw / 2 + (tw / n) * (i + 0.5)
    chair(k, f, x, tz - 0.78, 'S', C.sand)
    chair(k, f, x, tz + 0.78, 'N', C.sand)
  }
  f.box(k, 'wood', 0.05, 0, 0.6, 0.5, 0.85, Math.min(cd - 0.6, 2.4), C.walnut)
  dallah(k, f, 0.27, 0.95, 0.85)
  lantern(k, f, 0.27, Math.min(cd - 0.8, 2.1), 0.85)
  potPalm(k, f, cw - 0.4, 0.4, 1.6)
  frieze(k, f)
}

function entry(k: Kit, f: Frame) {
  const { cw, cd } = f
  f.box(k, 'wood', 0.03, 0, cd * 0.25, 0.4, 0.82, cd * 0.25 + 1.1, C.walnut)
  f.box(k, 'stone', 0.0, 1.1, cd * 0.25 + 0.15, 0.02, 2.0, cd * 0.25 + 0.95, '#cfd8dc')
  // welcome console: dallah, incense and a lantern, as a Saudi home greets guests
  dallah(k, f, 0.2, cd * 0.25 + 0.3, 0.82)
  mabkhara(k, f, 0.2, cd * 0.25 + 0.8, 0.82)
  lantern(k, f, cw - 0.3, cd - 0.35, 0, 1.3)
  potPalm(k, f, cw - 0.35, 0.35, 1.3)
  frieze(k, f)
}

function maid(k: Kit, f: Frame) {
  const { cw, cd } = f
  f.box(k, 'wood', 0.05, 0, 0.3, 0.95, 0.3, 2.3 < cd ? 2.35 : cd - 0.1, C.oak)
  f.box(k, 'linen', 0.08, 0.3, 0.33, 0.92, 0.5, 2.3 < cd ? 2.32 : cd - 0.13, C.linen)
  if (cw > 1.9) f.box(k, 'lacquer', cw - 0.6, 0, 0.1, cw - 0.05, 2.1, 1.0, C.white)
}

function laundry(k: Kit, f: Frame) {
  const { cw } = f
  for (let i = 0; i < Math.min(2, Math.floor((cw - 0.1) / 0.62)); i++) {
    const x = 0.08 + i * 0.64
    f.box(k, 'lacquer', x, 0, 0.03, x + 0.6, 0.85, 0.63, '#fbfbfb')
    f.cyl(k, 'screen', x + 0.3, 0.63, 0.25, 0.2, 0.2, 0.01, '#3b4248', 16)
  }
  f.box(k, 'wood', 0.05, 1.6, 0.0, cw - 0.05, 1.63, 0.35, C.oak)
}

function store(k: Kit, f: Frame) {
  const { cw, cd } = f
  for (const y of [0.4, 0.9, 1.4, 1.9]) f.box(k, 'wood', 0.05, y, 0.05, 0.45, y + 0.03, cd - 0.9, C.oak)
  if (cw > 1.6) for (const y of [0.4, 1.2, 1.9]) f.box(k, 'wood', cw - 0.45, y, 0.05, cw - 0.05, y + 0.03, cd - 0.9, C.oak)
}

function balcony(k: Kit, f: Frame) {
  const { cw, cd } = f
  // door is on the building side (south in the frame): furniture towards the railing
  chair(k, f, 0.55, cd * 0.45, 'E', C.sage)
  f.cyl(k, 'metal', 1.15, cd * 0.45, 0, 0.28, 0.28, 0.5, C.black, 14)
  chair(k, f, 1.75, cd * 0.45, 'W', C.sage)
  for (let x = 2.6; x < cw - 0.4; x += 0.9) f.box(k, 'lacquer', x, 0, 0.05, x + 0.7, 0.42, 0.4, C.greige), f.cyl(k, 'plant', x + 0.35, 0.22, 0.42, 0.28, 0.05, 0.5, C.leaf2, 7)
  lantern(k, f, cw - 0.3, cd - 0.3, 0, 1.2)
}

/**
 * Roof terrace as an outdoor majlis: a black goat-hair tent (bait al-sha'ar) with a sadu valance,
 * floor seating on three sides, a fire pit with the dallah on the coals, lanterns and potted palms.
 */
function terrace(k: Kit, f: Frame) {
  const { cw, cd } = f
  const tw = Math.min(cw - 0.6, 4.4)
  const td = Math.min(cd - 0.6, 3.6)
  const x0 = 0.3
  const z0 = 0.3
  const x1 = x0 + tw
  const z1 = z0 + td
  const roof = 2.35
  const black = '#1f1c1a'
  // tent poles and the woven roof with a raised ridge
  for (const x of [x0, (x0 + x1) / 2, x1])
    for (const z of [z0, z1]) f.box(k, 'wood', x - 0.04, 0, z - 0.04, x + 0.04, roof + (x === (x0 + x1) / 2 ? 0.25 : 0), z + 0.04, C.walnut)
  f.box(k, 'fabric', x0 - 0.15, roof, z0 - 0.15, x1 + 0.15, roof + 0.05, z1 + 0.15, black)
  f.box(k, 'fabric', (x0 + x1) / 2 - tw * 0.3, roof + 0.05, z0 - 0.15, (x0 + x1) / 2 + tw * 0.3, roof + 0.2, z1 + 0.15, black)
  // sadu valance hanging along the open front and a back curtain
  f.box(k, 'rug', x0 - 0.15, roof - 0.3, z1 + 0.13, x1 + 0.15, roof, z1 + 0.15, '#ffffff')
  f.box(k, 'fabric', x0 - 0.15, 0.4, z0 - 0.17, x1 + 0.15, roof, z0 - 0.13, black)
  // floor seating and the carpet
  const d = 0.7
  jalsa(k, f, x0 + 0.05, z0 + 0.05, x1 - 0.05, z0 + 0.05 + d, 'N')
  jalsa(k, f, x0 + 0.05, z0 + 0.05 + d, x0 + 0.05 + d, z1 - 0.3, 'W')
  jalsa(k, f, x1 - 0.05 - d, z0 + 0.05 + d, x1 - 0.05, z1 - 0.3, 'E')
  rug(k, f, x0 + d + 0.1, z0 + d + 0.1, x1 - d - 0.1, z1 - 0.1)
  // fire pit (kanoon) with glowing coals and the coffee pot
  const fx = (x0 + x1) / 2
  const fz = (z0 + z1) / 2 + 0.25
  f.cyl(k, 'metal', fx, fz, 0, 0.32, 0.26, 0.22, C.black, 12)
  f.cyl(k, 'glow', fx, fz, 0.2, 0.26, 0.26, 0.03, '#ff7a2e', 12)
  dallah(k, f, fx - 0.1, fz, 0.23)
  lantern(k, f, x0 + 0.2, z1 + 0.25, 0, 1.4)
  lantern(k, f, x1 - 0.2, z1 + 0.25, 0, 1.4)
  for (let x = x1 + 0.9; x < cw - 0.4; x += 1.4) potPalm(k, f, x, 0.5, 1.9)
}

/** Furnish every room of a plan; returns soups by material. */
export function furnish(plan: Plan, kit = new Kit(), levelY = (l: number) => l * plan.levelHeight, onlyLevel?: number) {
  const links = roomLinks(plan)
  CEIL = plan.ceiling
  for (const r of plan.rooms) {
    if (r.kind === 'garden' || r.kind === 'hall' || r.kind === 'stairs') continue
    if (onlyLevel !== undefined && r.level !== onlyLevel) continue
    const f = frameFor(plan, links, r, levelY(r.level))
    switch (r.kind) {
      case 'bedroom':
        bedroom(kit, f, false)
        break
      case 'master':
        bedroom(kit, f, true)
        break
      case 'living':
        living(kit, f, plan.villa)
        break
      case 'family':
        living(kit, f, true)
        break
      case 'kitchen':
        kitchen(kit, f)
        break
      case 'bath':
        bath(kit, f, r.w * r.d < 4)
        break
      case 'guestwc':
        bath(kit, f, true)
        break
      case 'majlis':
        majlis(kit, f)
        break
      case 'dining':
        dining(kit, f)
        break
      case 'entry':
        entry(kit, f)
        break
      case 'maid':
        maid(kit, f)
        break
      case 'laundry':
        laundry(kit, f)
        break
      case 'store':
        store(kit, f)
        break
      case 'balcony':
        balcony(kit, f)
        break
      case 'terrace':
        terrace(kit, f)
        break
    }
  }
  return kit
}
