/**
 * Floor plans for homes, generated from a few room programmes.
 *
 * Plan frame (metres): u runs along the main facade, v runs inward from it (v = 0 is the
 * facade with the windows). Apartments are laid out in three bands: rooms with windows on the
 * facade, a hall, and service rooms behind it. Villas use the same bands on every level, with
 * windows all round, a dog-leg stair and a roof annex.
 *
 * Walls are derived from the room rectangles, so any arrangement that tiles cleanly gets
 * correct walls, doors and windows. Pure TypeScript: no three.js here.
 */

export type UnitKind = '1br' | '2br' | '3br' | 'villa4' | 'villa5'

export type RoomKind =
  | 'living'
  | 'bedroom'
  | 'master'
  | 'kitchen'
  | 'bath'
  | 'guestwc'
  | 'entry'
  | 'hall'
  | 'balcony'
  | 'maid'
  | 'laundry'
  | 'store'
  | 'majlis'
  | 'dining'
  | 'family'
  | 'stairs'
  | 'terrace'
  | 'garden'

export interface Rect {
  u: number
  v: number
  w: number
  d: number
}

export interface Room extends Rect {
  id: string
  kind: RoomKind
  /** English label; the UI translates it. */
  label: string
  level: number
  outdoor?: boolean
}

export type Axis = 'u' | 'v'

/** A straight wall: axis 'u' runs along u at v = at; axis 'v' runs along v at u = at. */
export interface Wall {
  level: number
  axis: Axis
  at: number
  from: number
  to: number
  exterior: boolean
  rooms: [string, string | null]
}

export type OpeningType = 'door' | 'entrance' | 'window' | 'glassdoor'

export interface Opening {
  level: number
  axis: Axis
  at: number
  from: number
  to: number
  type: OpeningType
  /** Bottom and top of the opening above the floor (m). */
  sill: number
  head: number
  rooms: [string, string | null]
}

export interface Stair extends Rect {
  /** Level the flight starts from (it reaches level + 1). */
  level: number
}

export interface Plan {
  kind: UnitKind
  /** Footprint of the home in the plan frame. */
  w: number
  d: number
  levels: number
  /** Floor-to-floor height and clear ceiling height (m). */
  levelHeight: number
  ceiling: number
  rooms: Room[]
  walls: Wall[]
  openings: Opening[]
  /** Rooms joined without a wall ("a|b", ids sorted). */
  open: string[]
  /** Villa plot (gardens included) and pool, in the plan frame. */
  plot?: Rect
  pool?: Rect
  stairs: Stair[]
  villa: boolean
}

export interface PlanOptions {
  /** The u = 0 / u = w side is an outside wall of the building (corner units get side windows). */
  exposedStart?: boolean
  exposedEnd?: boolean
  /** Corner units reach the corridor only at one end of their back wall. */
  entrySide?: 'start' | 'end'
}

// ---------------------------------------------------------------------------------------------

interface Sub {
  kind: RoomKind
  label: string
  /** Share of the band depth (stacked from the hall side outward). */
  frac: number
  doorTo?: string
}

interface Col {
  kind: RoomKind
  label: string
  /** Base width (m); columns are scaled to fill the band. */
  w: number
  doorTo?: string
  stack?: Sub[]
}

interface Draft extends Room {
  doorTo?: string
}

const EPS = 0.01
const round = (n: number) => Math.round(n * 1000) / 1000
export const pairKey = (a: string, b: string) => (a < b ? `${a}|${b}` : `${b}|${a}`)


/** Apartment programmes: facade band (windows) and back band (services), left to right. */
const APARTMENTS: Record<'1br' | '2br' | '3br', { front: Col[]; back: Col[] }> = {
  '1br': {
    front: [
      { kind: 'bedroom', label: 'Bedroom', w: 3.7 },
      { kind: 'living', label: 'Living & dining', w: 4.7 },
    ],
    back: [
      { kind: 'bath', label: 'Bathroom', w: 2.3 },
      { kind: 'kitchen', label: 'Kitchen', w: 3.3 },
      { kind: 'entry', label: 'Entrance', w: 2.6 },
    ],
  },
  '2br': {
    front: [
      { kind: 'bedroom', label: 'Bedroom 2', w: 3.4 },
      { kind: 'living', label: 'Living & dining', w: 4.7 },
      { kind: 'master', label: 'Master bedroom', w: 3.9 },
    ],
    back: [
      { kind: 'bath', label: 'Bathroom', w: 2.2 },
      { kind: 'kitchen', label: 'Kitchen', w: 3.4 },
      { kind: 'entry', label: 'Entrance', w: 2.3 },
      { kind: 'bath', label: 'Bathroom 2', w: 2.4 },
    ],
  },
  '3br': {
    front: [
      { kind: 'bedroom', label: 'Bedroom 3', w: 3.2 },
      { kind: 'bedroom', label: 'Bedroom 2', w: 3.3 },
      { kind: 'living', label: 'Living & dining', w: 4.6 },
      { kind: 'master', label: 'Master bedroom', w: 3.9 },
    ],
    back: [
      { kind: 'maid', label: 'Maid’s room', w: 2.5 },
      { kind: 'bath', label: 'Bathroom', w: 2.1 },
      { kind: 'kitchen', label: 'Kitchen', w: 3.4 },
      { kind: 'entry', label: 'Entrance', w: 2.3 },
      { kind: 'bath', label: 'Bathroom 2', w: 2.3 },
      { kind: 'laundry', label: 'Laundry', w: 1.6 },
    ],
  },
}

/** Villa: 12 x 14 m house on a 14 x 24 m plot, two floors and a roof annex. */
export const VILLA = { w: 12, d: 14, levelHeight: 3.4, ceiling: 3.1, front: 4, back: 6, side: 1 }

function scaleCols<T extends { w: number }>(cols: T[], width: number) {
  const sum = cols.reduce((n, c) => n + c.w, 0)
  let u = 0
  return cols.map((c, i) => {
    const w = i === cols.length - 1 ? round(width - u) : round((c.w / sum) * width)
    const out = { col: c, u, w }
    u = round(u + w)
    return out
  })
}

class Builder {
  rooms: Draft[] = []
  private ids = new Map<string, number>()

  add(level: number, kind: RoomKind, label: string, u: number, v: number, w: number, d: number, extra: Partial<Draft> = {}) {
    const base = `L${level}.${kind}`
    const n = (this.ids.get(base) ?? 0) + 1
    this.ids.set(base, n)
    const room: Draft = { id: `${base}${n > 1 ? n : ''}`, kind, label, level, u: round(u), v: round(v), w: round(w), d: round(d), ...extra }
    this.rooms.push(room)
    return room
  }

  /** One band of columns between v0 and v1; stacked columns split from the hall side outward. */
  band(level: number, cols: Col[], width: number, v0: number, v1: number, hallSide: 'v0' | 'v1') {
    for (const { col, u, w } of scaleCols(cols, width)) {
      if (!col.stack) {
        this.add(level, col.kind, col.label, u, v0, w, v1 - v0, { doorTo: col.doorTo })
        continue
      }
      const depth = v1 - v0
      let acc = 0
      col.stack.forEach((s, i) => {
        const d = i === col.stack!.length - 1 ? depth - acc : round(depth * s.frac)
        const v = hallSide === 'v0' ? v0 + acc : v1 - acc - d
        this.add(level, s.kind, s.label, u, v, w, d, { doorTo: s.doorTo })
        acc = round(acc + d)
      })
    }
  }
}

// --- walls -----------------------------------------------------------------------------------

function roomAt(rooms: Room[], u: number, v: number): Room | null {
  for (const r of rooms) if (u > r.u + 1e-6 && u < r.u + r.w - 1e-6 && v > r.v + 1e-6 && v < r.v + r.d - 1e-6) return r
  return null
}

/** Walls on one level from the room rectangles: a wall wherever two different rooms (or a room and the outside) meet, except open pairs. */
export function computeWalls(all: Room[], open: Set<string>, level: number): Wall[] {
  const rooms = all.filter((r) => r.level === level)
  const lines = new Map<string, { axis: Axis; at: number; pts: number[] }>()
  const add = (axis: Axis, at: number, a: number, b: number) => {
    const k = `${axis}:${round(at)}`
    const line = lines.get(k) ?? { axis, at: round(at), pts: [] }
    line.pts.push(round(a), round(b))
    lines.set(k, line)
  }
  for (const r of rooms) {
    if (r.outdoor) continue
    add('u', r.v, r.u, r.u + r.w)
    add('u', r.v + r.d, r.u, r.u + r.w)
    add('v', r.u, r.v, r.v + r.d)
    add('v', r.u + r.w, r.v, r.v + r.d)
  }
  const walls: Wall[] = []
  for (const line of lines.values()) {
    const pts = [...new Set(line.pts)].sort((a, b) => a - b)
    let cur: Wall | null = null
    for (let i = 0; i < pts.length - 1; i++) {
      const a = pts[i]
      const b = pts[i + 1]
      if (b - a < 0.005) continue
      const mid = (a + b) / 2
      const [A, B] = line.axis === 'u' ? [roomAt(rooms, mid, line.at - EPS), roomAt(rooms, mid, line.at + EPS)] : [roomAt(rooms, line.at - EPS, mid), roomAt(rooms, line.at + EPS, mid)]
      const ai = !!A && !A.outdoor
      const bi = !!B && !B.outdoor
      let piece: Wall | null = null
      if (ai && bi) {
        if (A!.id !== B!.id && !open.has(pairKey(A!.id, B!.id))) piece = { level, axis: line.axis, at: line.at, from: a, to: b, exterior: false, rooms: [A!.id, B!.id] }
      } else if (ai || bi) {
        const inside = ai ? A! : B!
        const other = ai ? B : A
        piece = { level, axis: line.axis, at: line.at, from: a, to: b, exterior: true, rooms: [inside.id, other?.id ?? null] }
      }
      if (piece && cur && cur.to === a && cur.exterior === piece.exterior && cur.rooms[0] === piece.rooms[0] && cur.rooms[1] === piece.rooms[1]) {
        cur.to = b
      } else {
        if (cur) walls.push(cur)
        cur = piece
      }
      if (!piece && cur) {
        walls.push(cur)
        cur = null
      }
    }
    if (cur) walls.push(cur)
  }
  return walls
}

/** Shared boundary of two rectangles on the same level (null if they only touch at a corner or not at all). */
export function sharedEdge(a: Rect, b: Rect): { axis: Axis; at: number; from: number; to: number } | null {
  const ov = (a0: number, a1: number, b0: number, b1: number) => [Math.max(a0, b0), Math.min(a1, b1)] as const
  if (Math.abs(a.v + a.d - b.v) < 1e-3 || Math.abs(b.v + b.d - a.v) < 1e-3) {
    const at = Math.abs(a.v + a.d - b.v) < 1e-3 ? b.v : a.v
    const [f, t] = ov(a.u, a.u + a.w, b.u, b.u + b.w)
    if (t - f > 0.05) return { axis: 'u', at, from: f, to: t }
  }
  if (Math.abs(a.u + a.w - b.u) < 1e-3 || Math.abs(b.u + b.w - a.u) < 1e-3) {
    const at = Math.abs(a.u + a.w - b.u) < 1e-3 ? b.u : a.u
    const [f, t] = ov(a.v, a.v + a.d, b.v, b.v + b.d)
    if (t - f > 0.05) return { axis: 'v', at, from: f, to: t }
  }
  return null
}

// --- openings ---------------------------------------------------------------------------------

const BATHS: RoomKind[] = ['bath', 'guestwc', 'laundry']

function windowFor(kind: RoomKind, len: number, villa: boolean): { w: number; sill: number; head: number } | null {
  const tall = villa ? { sill: 0.9, head: 2.4 } : { sill: 0.2, head: 2.65 }
  switch (kind) {
    case 'living':
    case 'family':
    case 'dining':
    case 'majlis':
      return { w: Math.min(len - 0.6, villa ? 2.8 : 3.8), sill: villa ? 0.7 : 0.15, head: tall.head }
    case 'bedroom':
    case 'master':
      return { w: Math.min(len - 0.8, villa ? 2.0 : 2.6), ...tall }
    case 'kitchen':
      return { w: Math.min(len - 0.8, 1.6), sill: 1.05, head: 2.2 }
    case 'bath':
    case 'guestwc':
    case 'laundry':
      return { w: Math.min(len - 0.5, 0.9), sill: 1.6, head: 2.2 }
    case 'maid':
      return { w: Math.min(len - 0.6, 1.0), sill: 1.0, head: 2.2 }
    case 'stairs':
      return villa ? { w: Math.min(len - 0.8, 1.0), sill: 1.3, head: 2.6 } : null
    default:
      return null
  }
}

function placeOpenings(p: { rooms: Draft[]; walls: Wall[]; open: Set<string>; w: number; d: number; villa: boolean; opts: PlanOptions; circulation: Record<number, string>; entrance: 'v0' | 'vd' }): Opening[] {
  const { rooms, walls, w: W, d: D, villa, opts } = p
  const byId = new Map(rooms.map((r) => [r.id, r]))
  const byLabel = (level: number, label: string) => rooms.find((r) => r.level === level && r.label === label)
  const out: Opening[] = []
  const used = new Map<Wall, [number, number][]>()
  const free = (wall: Wall, a: number, b: number) => !(used.get(wall) ?? []).some(([x, y]) => a < y + 0.15 && b > x - 0.15)
  const take = (wall: Wall, a: number, b: number) => used.set(wall, [...(used.get(wall) ?? []), [a, b]])

  const wallsBetween = (a: string, b: string | null) =>
    walls.filter((wl) => (wl.rooms[0] === a && wl.rooms[1] === b) || (wl.rooms[1] === a && wl.rooms[0] === b))

  // Interior doors
  for (const r of rooms) {
    if (r.outdoor || r.kind === 'hall' || r.kind === 'stairs' && villa) continue
    const circ = p.circulation[r.level]
    if (r.id === circ) continue
    const target = r.doorTo ? byLabel(r.level, r.doorTo) : byId.get(circ)
    if (!target) continue
    if (p.open.has(pairKey(r.id, target.id))) continue
    let cands = wallsBetween(r.id, target.id)
    if (!cands.length) {
      // not touching the hall: use the neighbour with the longest wall that is itself open or on circulation
      const nbrs = walls.filter((wl) => !wl.exterior && (wl.rooms[0] === r.id || wl.rooms[1] === r.id))
      cands = nbrs.filter((wl) => {
        const other = byId.get(wl.rooms[0] === r.id ? wl.rooms[1]! : wl.rooms[0])
        return other && (other.id === circ || p.open.has(pairKey(other.id, circ)))
      })
      if (!cands.length) cands = nbrs
    }
    const wall = cands.sort((a, b) => b.to - b.from - (a.to - a.from))[0]
    if (!wall) continue
    const len = wall.to - wall.from
    const want = BATHS.includes(r.kind) || r.kind === 'store' ? 0.8 : 0.9
    const dw = Math.max(0.6, Math.min(want, len - 0.3))
    const towardCentre = wall.axis === 'u' ? r.u + r.w / 2 < W / 2 : r.v + r.d / 2 < D / 2
    const a = len < dw + 0.4 ? wall.from + (len - dw) / 2 : towardCentre ? wall.to - 0.15 - dw : wall.from + 0.15
    take(wall, a, a + dw)
    out.push({ level: r.level, axis: wall.axis, at: wall.at, from: round(a), to: round(a + dw), type: 'door', sill: 0, head: 2.15, rooms: [r.id, wall.rooms[0] === r.id ? wall.rooms[1] : wall.rooms[0]] })
  }

  // Entrance
  const entry = rooms.find((r) => r.kind === 'entry' && r.level === 0)
  if (entry) {
    const lineAt = p.entrance === 'v0' ? 0 : D
    const wall = walls.find((wl) => wl.exterior && wl.axis === 'u' && Math.abs(wl.at - lineAt) < 1e-3 && wl.rooms[0] === entry.id)
    if (wall) {
      const dw = Math.min(villa ? 1.4 : 1.0, wall.to - wall.from - 0.2)
      let a = wall.from + (wall.to - wall.from - dw) / 2
      if (opts.entrySide === 'start') a = Math.max(wall.from + 0.1, 0.2)
      if (opts.entrySide === 'end') a = Math.min(wall.to - 0.1, W - 0.2) - dw
      take(wall, a, a + dw)
      out.push({ level: 0, axis: 'u', at: wall.at, from: round(a), to: round(a + dw), type: 'entrance', sill: 0, head: 2.3, rooms: [entry.id, null] })
    }
  }

  // Windows and glass doors on outside walls
  const windowable = (wl: Wall) => {
    const other = wl.rooms[1] ? byId.get(wl.rooms[1]) : null
    if (other?.outdoor) return true
    if (wl.axis === 'u' && Math.abs(wl.at) < 1e-3) return true
    if (villa) return true
    if (wl.axis === 'v' && Math.abs(wl.at) < 1e-3) return !!opts.exposedStart
    if (wl.axis === 'v' && Math.abs(wl.at - W) < 1e-3) return !!opts.exposedEnd
    return false
  }
  const perRoom = new Map<string, number>()
  for (const wl of walls) {
    if (!wl.exterior || !windowable(wl)) continue
    const r = byId.get(wl.rooms[0])!
    const other = wl.rooms[1] ? byId.get(wl.rooms[1]) : null
    const len = wl.to - wl.from
    if ((perRoom.get(r.id) ?? 0) >= 2) continue
    const outside = other?.outdoor && (other.kind === 'balcony' || other.kind === 'terrace' || (other.kind === 'garden' && wl.at > 0.5))
    if (outside && (r.kind === 'living' || r.kind === 'family' || r.kind === 'stairs' || r.kind === 'bedroom')) {
      const dw = r.kind === 'stairs' ? Math.min(1.0, len - 0.3) : Math.min(len - 0.5, 3.0)
      if (dw < 0.7) continue
      const a = wl.from + (len - dw) / 2
      if (!free(wl, a, a + dw)) continue
      take(wl, a, a + dw)
      out.push({ level: r.level, axis: wl.axis, at: wl.at, from: round(a), to: round(a + dw), type: 'glassdoor', sill: 0, head: 2.5, rooms: [r.id, other!.id] })
      perRoom.set(r.id, (perRoom.get(r.id) ?? 0) + 1)
      continue
    }
    const win = windowFor(r.kind, len, villa)
    if (!win || win.w < 0.6) continue
    const a = wl.from + (len - win.w) / 2
    if (!free(wl, a, a + win.w)) continue
    take(wl, a, a + win.w)
    out.push({ level: r.level, axis: wl.axis, at: wl.at, from: round(a), to: round(a + win.w), type: 'window', sill: win.sill, head: win.head, rooms: [r.id, other?.id ?? null] })
    perRoom.set(r.id, (perRoom.get(r.id) ?? 0) + 1)
  }
  return out
}

// --- programmes -----------------------------------------------------------------------------------

function openPairs(rooms: Room[], circulation: Record<number, string>, openKinds: Record<number, RoomKind[]>) {
  const open = new Set<string>()
  for (const r of rooms) {
    const circ = circulation[r.level]
    if (!circ || r.id === circ || r.outdoor) continue
    if (!(openKinds[r.level] ?? []).includes(r.kind)) continue
    const c = rooms.find((x) => x.id === circ)!
    if (sharedEdge(r, c)) open.add(pairKey(r.id, c.id))
  }
  return open
}

function finish(kind: UnitKind, b: Builder, w: number, d: number, levels: number, circulation: Record<number, string>, openKinds: Record<number, RoomKind[]>, opts: PlanOptions, villa: boolean, extra: Partial<Plan> = {}): Plan {
  const open = openPairs(b.rooms, circulation, openKinds)
  const walls: Wall[] = []
  for (let l = 0; l < levels; l++) walls.push(...computeWalls(b.rooms, open, l))
  const openings = placeOpenings({ rooms: b.rooms, walls, open, w, d, villa, opts, circulation, entrance: villa ? 'v0' : 'vd' })
  const rooms: Room[] = b.rooms.map(({ doorTo: _d, ...r }) => r)
  return {
    kind,
    w,
    d,
    levels,
    levelHeight: villa ? VILLA.levelHeight : 3.5,
    ceiling: villa ? VILLA.ceiling : 3.0,
    rooms,
    walls,
    openings,
    open: [...open],
    stairs: [],
    villa,
    ...extra,
  }
}

function apartmentPlan(kind: '1br' | '2br' | '3br', W: number, D: number, opts: PlanOptions): Plan {
  const prog = APARTMENTS[kind]
  const F = Math.min(5.4, Math.max(4.0, Math.round(D * 0.5 * 20) / 20))
  const H = 1.3
  const b = new Builder()
  b.band(0, prog.front, W, 0, F, 'v1')
  const hall = b.add(0, 'hall', 'Hall', 0, F, W, H)
  let back = prog.back
  if (opts.entrySide) {
    const entry = back.find((c) => c.kind === 'entry')!
    const rest = back.filter((c) => c !== entry)
    back = opts.entrySide === 'start' ? [entry, ...rest] : [...rest, entry]
  }
  b.band(0, back, W, F + H, D, 'v0')
  const living = b.rooms.find((r) => r.kind === 'living')!
  b.add(0, 'balcony', 'Balcony', living.u + 0.25, -1.6, living.w - 0.5, 1.6, { outdoor: true })
  return finish(kind, b, W, D, 1, { 0: hall.id }, { 0: ['living', 'kitchen', 'entry'] }, opts, false)
}

function villaPlan(kind: 'villa4' | 'villa5'): Plan {
  const { w: W, d: D, front, back, side, levelHeight } = VILLA
  const b = new Builder()
  // Ground floor: majlis and dining at the front, family living onto the garden at the back.
  const F0 = 5.4
  const H0 = 1.6
  b.band(
    0,
    [
      { kind: 'guestwc', label: 'Guest WC', w: 1.8, doorTo: 'Majlis' },
      { kind: 'majlis', label: 'Majlis', w: 4.8 },
      { kind: 'entry', label: 'Entrance hall', w: 2.2 },
      { kind: 'dining', label: 'Dining', w: 3.2 },
    ],
    W,
    0,
    F0,
    'v1',
  )
  const hall0 = b.add(0, 'hall', 'Hall', 0, F0, W, H0)
  b.band(
    0,
    [
      { kind: 'living', label: 'Family living', w: 4.4 },
      { kind: 'stairs', label: 'Stairs', w: 2.6 },
      { kind: 'kitchen', label: 'Kitchen', w: 2.8 },
      {
        kind: 'laundry',
        label: 'Laundry',
        w: 2.2,
        stack: [
          { kind: 'laundry', label: 'Laundry', frac: 0.42 },
          { kind: 'maid', label: 'Maid’s room', frac: 0.58, doorTo: 'Laundry' },
        ],
      },
    ],
    W,
    F0 + H0,
    D,
    'v0',
  )
  // First floor: bedrooms round a family lounge.
  const F1 = 5.0
  const H1 = 2.2
  b.band(
    1,
    [
      { kind: 'master', label: 'Master bedroom', w: 4.6 },
      { kind: 'bath', label: 'Master bath', w: 2.2, doorTo: 'Master bedroom' },
      { kind: 'bedroom', label: 'Bedroom 2', w: 5.2 },
    ],
    W,
    0,
    F1,
    'v1',
  )
  const family = b.add(1, 'family', 'Family lounge', 0, F1, W, H1)
  b.band(
    1,
    [
      { kind: 'bedroom', label: 'Bedroom 3', w: 4.4 },
      { kind: 'stairs', label: 'Stairs', w: 2.6 },
      {
        kind: 'bath',
        label: 'Bathroom',
        w: 2.0,
        stack: [
          { kind: 'bath', label: 'Bathroom', frac: 0.5 },
          { kind: 'store', label: 'Closet', frac: 0.5, doorTo: 'Bedroom 4' },
        ],
      },
      { kind: 'bedroom', label: 'Bedroom 4', w: 3.0 },
    ],
    W,
    F1 + H1,
    D,
    'v0',
  )
  // Roof: annex at the back, terrace at the front.
  const Fr = F1 + H1
  b.add(2, 'terrace', 'Roof terrace', 0, 0, W, Fr, { outdoor: true })
  b.band(
    2,
    [
      kind === 'villa5' ? { kind: 'bedroom', label: 'Bedroom 5', w: 4.4, doorTo: 'Stairs' } : { kind: 'family', label: 'Roof lounge', w: 4.4, doorTo: 'Stairs' },
      { kind: 'stairs', label: 'Stairs', w: 2.6 },
      { kind: 'bath', label: 'Bathroom', w: 2.0, doorTo: 'Stairs' },
      { kind: 'store', label: 'Storage', w: 3.0, doorTo: 'Roof terrace' },
    ],
    W,
    Fr,
    D,
    'v0',
  )
  // Gardens (outdoor, walkable in the tour)
  b.add(0, 'garden', 'Front yard', -side, -front, W + side * 2, front, { outdoor: true })
  b.add(0, 'garden', 'Garden & pool', -side, D, W + side * 2, back, { outdoor: true })

  const stairs0 = b.rooms.find((r) => r.level === 0 && r.kind === 'stairs')!
  const stairs2 = b.rooms.find((r) => r.level === 2 && r.kind === 'stairs')!
  const plan = finish(kind, b, W, D, 3, { 0: hall0.id, 1: family.id, 2: stairs2.id }, { 0: ['entry', 'dining', 'living', 'stairs'], 1: ['stairs'], 2: [] }, {}, true, {
    plot: { u: -side, v: -front, w: W + side * 2, d: front + D + back },
    pool: { u: 1.2, v: D + 1.6, w: 6, d: 3 },
  })
  const stairs1 = b.rooms.find((r) => r.level === 1 && r.kind === 'stairs')!
  plan.stairs = [stairs0, stairs1].map((s) => ({ level: s.level, u: s.u, v: s.v, w: s.w, d: s.d }))
  plan.levelHeight = levelHeight
  return plan
}

const cache = new Map<string, Plan>()

/** Plan for a home of the given layout; apartments are fitted to their slot (W x D metres). */
export function generatePlan(kind: UnitKind, W = 0, D = 0, opts: PlanOptions = {}): Plan {
  const key = `${kind}|${W.toFixed(2)}|${D.toFixed(2)}|${opts.exposedStart ? 1 : 0}${opts.exposedEnd ? 1 : 0}|${opts.entrySide ?? ''}`
  let p = cache.get(key)
  if (!p) {
    p = kind === 'villa4' || kind === 'villa5' ? villaPlan(kind) : apartmentPlan(kind, W, D, opts)
    cache.set(key, p)
  }
  return p
}

// --- facts ------------------------------------------------------------------------------------

export const BEDROOM_KINDS: RoomKind[] = ['bedroom', 'master']

export function planFacts(p: Plan) {
  const indoor = p.rooms.filter((r) => !r.outdoor)
  const area = indoor.reduce((n, r) => n + r.w * r.d, 0)
  const outdoor = p.rooms.filter((r) => r.outdoor).reduce((n, r) => n + r.w * r.d, 0)
  return {
    bedrooms: indoor.filter((r) => BEDROOM_KINDS.includes(r.kind)).length,
    bathrooms: indoor.filter((r) => r.kind === 'bath' || r.kind === 'guestwc').length,
    maid: indoor.some((r) => r.kind === 'maid'),
    area: Math.round(area),
    outdoor: Math.round(outdoor),
    plot: p.plot ? Math.round(p.plot.w * p.plot.d) : 0,
  }
}

// --- circulation (for the walk-through) -----------------------------------------------------

export interface Link {
  a: string
  b: string
  /** Midpoint of the doorway or open edge, in the plan frame. */
  u: number
  v: number
  /** Unit normal of the wall line pointing from a to b. */
  nu: number
  nv: number
}

/** Rooms joined by doors, glass doors or open edges (stairs join levels separately). */
export function roomLinks(p: Plan): Link[] {
  const byId = new Map(p.rooms.map((r) => [r.id, r]))
  const links: Link[] = []
  const add = (aId: string, bId: string, axis: Axis, at: number, from: number, to: number) => {
    const a = byId.get(aId)!
    const mid = (from + to) / 2
    const [u, v] = axis === 'u' ? [mid, at] : [at, mid]
    const [cu, cv] = [a.u + a.w / 2, a.v + a.d / 2]
    const [nu, nv] = axis === 'u' ? [0, Math.sign(at - cv) || 1] : [Math.sign(at - cu) || 1, 0]
    links.push({ a: aId, b: bId, u, v, nu, nv })
    links.push({ a: bId, b: aId, u, v, nu: -nu, nv: -nv })
  }
  for (const o of p.openings) {
    if (o.type === 'window' || !o.rooms[1]) continue
    add(o.rooms[0], o.rooms[1], o.axis, o.at, o.from, o.to)
  }
  for (const k of p.open) {
    const [a, b] = k.split('|')
    const e = sharedEdge(byId.get(a)!, byId.get(b)!)
    if (e) add(a, b, e.axis, e.at, e.from, e.to)
  }
  return links
}

/** Shortest room-to-room route on one level (breadth first); returns the doorways to pass. */
export function route(links: Link[], from: string, to: string): Link[] {
  if (from === to) return []
  const prev = new Map<string, Link>()
  const seen = new Set([from])
  const queue = [from]
  while (queue.length) {
    const cur = queue.shift()!
    for (const l of links) {
      if (l.a !== cur || seen.has(l.b)) continue
      seen.add(l.b)
      prev.set(l.b, l)
      if (l.b === to) {
        const path: Link[] = []
        let n = to
        while (n !== from) {
          const l2 = prev.get(n)!
          path.unshift(l2)
          n = l2.a
        }
        return path
      }
      queue.push(l.b)
    }
  }
  return []
}

export interface Viewpoint {
  room: string
  level: number
  u: number
  v: number
  /** Direction to look (plan frame). */
  lu: number
  lv: number
}

/** Where to stand in a room for the tour: just inside its doorway, looking towards its windows. */
export function viewpointOf(p: Plan, links: Link[], room: Room): Viewpoint {
  const cu = room.u + room.w / 2
  const cv = room.v + room.d / 2
  const wins = p.openings.filter((o) => o.rooms[0] === room.id && (o.type === 'window' || o.type === 'glassdoor') && o.level === room.level)
  const win = wins.sort((a, b) => b.to - b.from - (a.to - a.from))[0]
  const target: [number, number] = win ? (win.axis === 'u' ? [(win.from + win.to) / 2, win.at] : [win.at, (win.from + win.to) / 2]) : [cu, cv]
  if (room.outdoor) {
    // look away from the house
    const awayV = room.kind === 'terrace' ? -1 : room.kind === 'balcony' ? -1 : room.v >= p.d - 0.01 ? 1 : -1
    return { room: room.id, level: room.level, u: cu, v: room.kind === 'balcony' ? cv : cv - awayV * room.d * 0.2, lu: 0, lv: awayV }
  }
  const MAIN: RoomKind[] = ['hall', 'family', 'stairs', 'living', 'entry']
  const kindOf = (id: string) => p.rooms.find((r) => r.id === id)?.kind
  const into = links.filter((l) => l.b === room.id)
  const entry = into.find((l) => MAIN.includes(kindOf(l.a)!)) ?? into[0]
  let u = cu
  let v = cv
  if (entry) {
    // the estate-agent angle: just inside the doorway, in the corner nearest to it, looking across the room
    const inset = Math.min(0.7, Math.min(room.w, room.d) * 0.25)
    u = entry.u + entry.nu * inset
    v = entry.v + entry.nv * inset
    const along = entry.nv !== 0 ? 'u' : 'v'
    const span = along === 'u' ? room.w : room.d
    if (span > 2.6) {
      const lo = (along === 'u' ? room.u : room.v) + 0.6
      const hi = (along === 'u' ? room.u + room.w : room.v + room.d) - 0.6
      const cur = along === 'u' ? u : v
      const snapped = cur - lo < hi - cur ? lo : hi
      if (along === 'u') u = snapped
      else v = snapped
    }
    // stay inside the room
    u = Math.min(Math.max(u, room.u + 0.35), room.u + room.w - 0.35)
    v = Math.min(Math.max(v, room.v + 0.35), room.v + room.d - 0.35)
  }
  let lu = target[0] - u
  let lv = target[1] - v
  if (Math.hypot(lu, lv) < 0.8) {
    lu = cu - u || 0.01
    lv = cv - v || 0.01
  }
  const n = Math.hypot(lu, lv) || 1
  return { room: room.id, level: room.level, u, v, lu: lu / n, lv: lv / n }
}

/** Order rooms are visited in the auto tour. */
const TOUR_ORDER: RoomKind[] = ['entry', 'majlis', 'living', 'dining', 'kitchen', 'balcony', 'family', 'master', 'bedroom', 'bath', 'maid', 'terrace', 'garden']

export function tourRooms(p: Plan): Room[] {
  const rank = (r: Room) => {
    const i = TOUR_ORDER.indexOf(r.kind)
    return (i < 0 ? 99 : i) + r.level * 100
  }
  return p.rooms
    .filter((r) => TOUR_ORDER.includes(r.kind) && !(r.kind === 'bath' && r.w * r.d < 3) && !(r.kind === 'garden' && r.label === 'Front yard'))
    .sort((a, b) => rank(a) - rank(b) || a.u - b.u)
}

// --- plans traced over an architect's drawing ---------------------------------------------------

export interface TraceRoom {
  kind: RoomKind
  label?: string
  u: number
  v: number
  w: number
  d: number
}

export interface TraceInput {
  w: number
  d: number
  rooms: TraceRoom[]
}

const OUTDOOR_KINDS: RoomKind[] = ['balcony', 'terrace', 'garden']

export const TRACE_KINDS: RoomKind[] = ['living', 'master', 'bedroom', 'kitchen', 'bath', 'entry', 'hall', 'majlis', 'dining', 'maid', 'laundry', 'store', 'guestwc', 'balcony']

const BASE_LABEL: Partial<Record<RoomKind, string>> = {
  living: 'Living & dining',
  master: 'Master bedroom',
  bedroom: 'Bedroom',
  kitchen: 'Kitchen',
  bath: 'Bathroom',
  entry: 'Entrance',
  hall: 'Hall',
  majlis: 'Majlis',
  dining: 'Dining',
  maid: 'Maid’s room',
  laundry: 'Laundry',
  store: 'Storage',
  guestwc: 'Guest WC',
  balcony: 'Balcony',
  family: 'Family lounge',
  terrace: 'Roof terrace',
  garden: 'Garden & pool',
  stairs: 'Stairs',
}

/** "Bedroom", "Bedroom 2"… so traced rooms get the same names (and translations) as generated ones. */
export function traceLabels(rooms: TraceRoom[]): string[] {
  const seen = new Map<RoomKind, number>()
  return rooms.map((r) => {
    if (r.label?.trim()) return r.label.trim()
    const n = (seen.get(r.kind) ?? 0) + 1
    seen.set(r.kind, n)
    const base = BASE_LABEL[r.kind] ?? 'Room'
    return n > 1 ? `${base} ${n}` : base
  })
}

const traceCache = new Map<string, Plan>()

/** A plan from rooms traced over the architect's drawing, fitted to the unit (W x D metres). */
export function planFromTrace(kind: UnitKind, t: TraceInput, W: number, D: number, opts: PlanOptions = {}): Plan {
  const key = `${kind}|${JSON.stringify(t)}|${W.toFixed(2)}|${D.toFixed(2)}|${opts.exposedStart ? 1 : 0}${opts.exposedEnd ? 1 : 0}|${opts.entrySide ?? ''}`
  const hit = traceCache.get(key)
  if (hit) return hit
  if (!t.rooms.length || t.w <= 0 || t.d <= 0) throw new Error('Empty trace')
  const sx = W / t.w
  const sz = D / t.d
  const b = new Builder()
  const labels = traceLabels(t.rooms)
  t.rooms.forEach((r, i) => b.add(0, r.kind, labels[i], r.u * sx, r.v * sz, r.w * sx, r.d * sz, { outdoor: OUTDOOR_KINDS.includes(r.kind) }))
  // a balcony in front of the living room if the drawing shows none
  if (!b.rooms.some((r) => r.outdoor)) {
    const living = b.rooms.find((r) => r.kind === 'living' && r.v < 0.05)
    if (living && living.w > 1.4) b.add(0, 'balcony', 'Balcony', living.u + 0.25, -1.6, living.w - 0.5, 1.6, { outdoor: true })
  }
  const circ = b.rooms.find((r) => r.kind === 'hall') ?? b.rooms.find((r) => r.kind === 'entry') ?? b.rooms.find((r) => r.kind === 'living') ?? b.rooms[0]
  const plan = finish(kind, b, W, D, 1, { 0: circ.id }, { 0: ['living', 'kitchen', 'entry', 'dining'] }, opts, false)
  if (traceCache.size > 200) traceCache.clear()
  traceCache.set(key, plan)
  return plan
}

/** Start a trace from a generated plan (indoor rooms; the balcony is added back automatically). */
export function traceFromPlan(p: Plan): TraceInput {
  return {
    w: p.w,
    d: p.d,
    rooms: p.rooms.filter((r) => r.level === 0 && !r.outdoor).map((r) => ({ kind: r.kind, label: r.label, u: r.u, v: r.v, w: r.w, d: r.d })),
  }
}

export interface TraceIssue {
  /** English message key for the UI (translated), with values. */
  message: string
  vars?: Record<string, string>
  blocking: boolean
}

/** What's wrong with a trace, in plain words (overlaps, gaps, no entrance, unreachable rooms). */
export function validateTrace(t: TraceInput): TraceIssue[] {
  const issues: TraceIssue[] = []
  const labels = traceLabels(t.rooms)
  const indoor = t.rooms.map((r, i) => ({ r, label: labels[i] })).filter((x) => !OUTDOOR_KINDS.includes(x.r.kind))
  for (let i = 0; i < t.rooms.length; i++) {
    const a = t.rooms[i]
    if (a.u < -0.01 || a.v < -0.01 || a.u + a.w > t.w + 0.01 || a.v + a.d > t.d + 0.01) issues.push({ message: '{a} goes outside the outline', vars: { a: labels[i] }, blocking: true })
    if (a.w < 0.6 || a.d < 0.6) issues.push({ message: '{a} is too small', vars: { a: labels[i] }, blocking: true })
    for (let j = i + 1; j < t.rooms.length; j++) {
      const b = t.rooms[j]
      const ou = Math.min(a.u + a.w, b.u + b.w) - Math.max(a.u, b.u)
      const ov = Math.min(a.v + a.d, b.v + b.d) - Math.max(a.v, b.v)
      if (ou > 0.02 && ov > 0.02) issues.push({ message: '{a} and {b} overlap', vars: { a: labels[i], b: labels[j] }, blocking: true })
    }
  }
  if (!indoor.length) return [{ message: 'Draw the rooms over the plan', blocking: true }, ...issues]
  const covered = indoor.reduce((n, x) => n + x.r.w * x.r.d, 0)
  if (covered < t.w * t.d - 1.5) issues.push({ message: '{n} m² of the outline is not covered by rooms', vars: { n: (t.w * t.d - covered).toFixed(1) }, blocking: false })
  const entry = indoor.find((x) => x.r.kind === 'entry' && Math.abs(x.r.v + x.r.d - t.d) < 0.05)
  if (!entry) issues.push({ message: 'Add an Entrance that touches the bottom edge (the corridor side)', blocking: true })
  if (issues.some((x) => x.blocking)) return issues
  // reachability on the plan the trace produces
  try {
    const p = planFromTrace('2br', t, t.w, t.d)
    const links = roomLinks(p)
    const start = p.rooms.find((r) => r.kind === 'hall') ?? p.rooms.find((r) => r.kind === 'entry')!
    const seen = new Set([start.id])
    const queue = [start.id]
    while (queue.length) {
      const c = queue.shift()!
      for (const l of links) if (l.a === c && !seen.has(l.b)) seen.add(l.b), queue.push(l.b)
    }
    for (const r of p.rooms) if (!r.outdoor && !seen.has(r.id)) issues.push({ message: 'No way into {a}: it must touch the hall or a room with a door', vars: { a: r.label }, blocking: true })
  } catch {
    issues.push({ message: 'This trace cannot be turned into a plan yet', blocking: true })
  }
  return issues
}
