import { describe, expect, it } from 'vitest'
import { generatePlan, planFacts, roomLinks, route, sharedEdge, tourRooms, viewpointOf, type Plan, type Room } from './plans'

const inside = (r: Room, u: number, v: number) => u > r.u && u < r.u + r.w && v > r.v && v < r.v + r.d

function overlaps(rooms: Room[]) {
  for (let i = 0; i < rooms.length; i++)
    for (let j = i + 1; j < rooms.length; j++) {
      const a = rooms[i]
      const b = rooms[j]
      if (a.level !== b.level) continue
      const ou = Math.min(a.u + a.w, b.u + b.w) - Math.max(a.u, b.u)
      const ov = Math.min(a.v + a.d, b.v + b.d) - Math.max(a.v, b.v)
      if (ou > 0.01 && ov > 0.01) return `${a.label} overlaps ${b.label}`
    }
  return null
}

/** Every indoor room on a level is reachable from that level's circulation. */
function reachable(p: Plan, level: number) {
  const links = roomLinks(p)
  const rooms = p.rooms.filter((r) => r.level === level)
  const start = rooms.find((r) => r.kind === 'hall' || r.kind === 'family') ?? rooms.find((r) => r.kind === 'stairs')!
  const seen = new Set([start.id])
  const queue = [start.id]
  while (queue.length) {
    const c = queue.shift()!
    for (const l of links) if (l.a === c && !seen.has(l.b)) seen.add(l.b), queue.push(l.b)
  }
  return rooms.filter((r) => !seen.has(r.id) && !(r.outdoor && r.label === 'Front yard')).map((r) => r.label)
}

const SIZES: [number, number][] = [
  [8.4, 10],
  [9.1, 10],
  [11, 10],
  [11.9, 10],
  [13.6, 10],
  [10.5, 9],
  [11, 9],
  [14, 9],
]

describe('apartment plans', () => {
  for (const kind of ['1br', '2br', '3br'] as const)
    for (const [W, D] of SIZES) {
      it(`${kind} in ${W} x ${D} m tiles, connects and has windows`, () => {
        const p = generatePlan(kind, W, D, { exposedStart: W === 10.5 })
        const indoor = p.rooms.filter((r) => !r.outdoor)
        expect(overlaps(p.rooms)).toBeNull()
        // indoor rooms cover the whole unit rectangle
        const area = indoor.reduce((n, r) => n + r.w * r.d, 0)
        expect(area).toBeCloseTo(W * D, 1)
        for (let u = 0.25; u < W; u += 0.5) for (let v = 0.25; v < D; v += 0.5) expect(indoor.some((r) => inside(r, u, v)), `gap at ${u},${v}`).toBe(true)
        expect(reachable(p, 0)).toEqual([])
        // every bedroom and the living room get daylight
        for (const r of indoor.filter((x) => ['bedroom', 'master', 'living'].includes(x.kind)))
          expect(p.openings.some((o) => o.rooms[0] === r.id && (o.type === 'window' || o.type === 'glassdoor')), `${r.label} has no window`).toBe(true)
        // exactly one front door, on the corridor side
        const doors = p.openings.filter((o) => o.type === 'entrance')
        expect(doors).toHaveLength(1)
        expect(doors[0].at).toBeCloseTo(D)
        // openings sit inside their wall
        for (const o of p.openings) {
          const wall = p.walls.find((w) => w.level === o.level && w.axis === o.axis && Math.abs(w.at - o.at) < 1e-6 && o.from >= w.from - 1e-6 && o.to <= w.to + 1e-6)
          expect(wall, `${o.type} at ${o.axis}=${o.at} [${o.from}, ${o.to}] has no wall`).toBeTruthy()
        }
      })
    }

  it('counts bedrooms and baths', () => {
    expect(planFacts(generatePlan('1br', 8.4, 10))).toMatchObject({ bedrooms: 1, bathrooms: 1, area: 84 })
    expect(planFacts(generatePlan('2br', 11, 10))).toMatchObject({ bedrooms: 2, bathrooms: 2, area: 110 })
    expect(planFacts(generatePlan('3br', 13.6, 10))).toMatchObject({ bedrooms: 3, bathrooms: 2, maid: true })
  })

  it('corner units get side windows and an entrance at the right end', () => {
    const p = generatePlan('2br', 10.5, 9, { exposedStart: true, entrySide: 'end' })
    expect(p.openings.some((o) => o.type === 'window' && o.axis === 'v' && o.at === 0)).toBe(true)
    const door = p.openings.find((o) => o.type === 'entrance')!
    expect(door.to).toBeGreaterThan(10.5 - 0.5)
    expect(door.from).toBeGreaterThan(9)
  })

  it('routes from the entrance to the master bedroom through doorways', () => {
    const p = generatePlan('2br', 11, 10)
    const links = roomLinks(p)
    const entry = p.rooms.find((r) => r.kind === 'entry')!
    const master = p.rooms.find((r) => r.kind === 'master')!
    const path = route(links, entry.id, master.id)
    expect(path.length).toBeGreaterThan(0)
    expect(path[path.length - 1].b).toBe(master.id)
    const vp = viewpointOf(p, links, master)
    expect(inside(master, vp.u, vp.v)).toBe(true)
    expect(Math.hypot(vp.lu, vp.lv)).toBeCloseTo(1)
  })
})

describe('villa plans', () => {
  for (const kind of ['villa4', 'villa5'] as const) {
    it(`${kind}: three levels, all rooms reachable, right bedroom count`, () => {
      const p = generatePlan(kind)
      expect(p.levels).toBe(3)
      expect(overlaps(p.rooms)).toBeNull()
      for (let l = 0; l < 3; l++) expect(reachable(p, l), `level ${l}`).toEqual([])
      const f = planFacts(p)
      expect(f.bedrooms).toBe(kind === 'villa5' ? 5 : 4)
      expect(f.maid).toBe(true)
      expect(f.plot).toBe(14 * 24)
      expect(p.stairs).toHaveLength(2)
      // stairs line up on every level
      const st = p.rooms.filter((r) => r.kind === 'stairs')
      expect(new Set(st.map((r) => `${r.u},${r.w}`)).size).toBe(1)
      expect(p.openings.filter((o) => o.type === 'entrance')).toHaveLength(1)
      expect(tourRooms(p).some((r) => r.kind === 'majlis')).toBe(true)
    })
  }
})

describe('sharedEdge', () => {
  it('finds edges and ignores corners', () => {
    expect(sharedEdge({ u: 0, v: 0, w: 2, d: 2 }, { u: 2, v: 1, w: 2, d: 2 })).toEqual({ axis: 'v', at: 2, from: 1, to: 2 })
    expect(sharedEdge({ u: 0, v: 0, w: 2, d: 2 }, { u: 2, v: 2, w: 2, d: 2 })).toBeNull()
  })
})
