import { inventory as cfg } from '../config/inventory'
import { layoutKey } from '../exhibitor/pack'
import { runtime, unitOverride } from '../exhibitor/runtime'
import { BUILDINGS } from './buildings'
import { buildingCenter, hash01 } from './grid'
import { generatePlan, planFacts, planFromTrace, VILLA, type Plan, type PlanOptions, type UnitKind } from './plans'
import type { Building, BuildingType } from './types'

/**
 * Sales inventory of every residential building: floors, units, layouts, availability and price.
 * Derived deterministically from the building (same id, same units), so nothing has to be stored
 * and the counts always match the unit totals in the HUD.
 *
 * Floor plates are in metres with x to the east and z to the south (north = -z, like the scene).
 */

export type Side = 'N' | 'S' | 'E' | 'W'
export type UnitStatus = 'available' | 'reserved' | 'sold'

export interface PRect {
  x: number
  z: number
  w: number
  d: number
}

export interface Slot {
  rect: PRect
  /** Side with the windows. */
  facade: Side
  kind: UnitKind
  /** Corner units reach the corridor at one end of their back wall. */
  entry?: 'start' | 'end'
}

export interface Plate {
  w: number
  d: number
  slots: Slot[]
  core: PRect[]
  corridor: PRect[]
  courtyard?: PRect
}

/** Plan frame inside the plate: plate = o + u * U + v * V. */
export interface Frame {
  ox: number
  oz: number
  ux: number
  uz: number
  vx: number
  vz: number
  W: number
  D: number
}

export interface Unit {
  id: string
  /** What the buyer sees: "1203" (floor 12, unit 3) or "A2" (villa 2 of block A). */
  code: string
  buildingId: string
  /** Residential floor, 1 = first floor above the lobby. Villas: 0. */
  floor: number
  index: number
  slot: Slot
  kind: UnitKind
  bedrooms: number
  bathrooms: number
  maid: boolean
  /** Internal area, outdoor area (balcony, terrace, garden) and plot (villas), m². */
  area: number
  outdoor: number
  plot: number
  status: UnitStatus
  price: number
  frame: Frame
  planOpts: PlanOptions
  style: 'tower' | 'midrise' | 'villa'
  /** View text from the exhibitor's price list (replaces the computed one). */
  viewOverride?: string
}

export interface Inventory {
  building: Building
  style: 'tower' | 'midrise' | 'villa'
  plate: Plate
  floors: number
  /** Lobby and typical floor heights (m). */
  groundHeight: number
  floorHeight: number
  /** Scene units per metre in the explorer. */
  scale: number
  units: Unit[]
  offPlan: boolean
}

const BASE_W: Record<'1br' | '2br' | '3br', number> = { '1br': 8.4, '2br': 11.0, '3br': 13.6 }

function row(kinds: ('1br' | '2br' | '3br')[], z: number, depth: number, facade: Side, width: number): Slot[] {
  const sum = kinds.reduce((n, k) => n + BASE_W[k], 0)
  let x = 0
  return kinds.map((kind, i) => {
    const w = i === kinds.length - 1 ? width - x : Math.round((BASE_W[kind] / sum) * width * 100) / 100
    const slot: Slot = { rect: { x, z, w, d: depth }, facade, kind }
    x += w
    return slot
  })
}

/** 20-storey tower: six apartments per floor along a central corridor. */
const TOWER_PLATE: Plate = (() => {
  const W = 33
  const R = 10
  const C = 5
  const D = R * 2 + C
  const north = row(['3br', '1br', '2br'], 0, R, 'N', W)
  const south = row(['2br', '1br', '2br'], D - R, R, 'S', W).reverse()
  return {
    w: W,
    d: D,
    slots: [...north, ...south],
    core: [{ x: 12, z: R + 1.2, w: 9, d: C - 2.4 }],
    corridor: [{ x: 0, z: R, w: W, d: C }],
  }
})()

/** Courtyard block: eight apartments round a shaded courtyard with an open gallery. */
const MIDRISE_PLATE: Plate = (() => {
  const W = 32
  const R = 9
  const G = 1.6
  const slot = (x: number, z: number, w: number, d: number, facade: Side, kind: UnitKind, entry?: 'start' | 'end'): Slot => ({ rect: { x, z, w, d }, facade, kind, entry })
  const inner = W - R * 2
  return {
    w: W,
    d: W,
    slots: [
      slot(0, 0, 10.5, R, 'N', '2br', 'end'),
      slot(10.5, 0, 11, R, 'N', '3br'),
      slot(21.5, 0, 10.5, R, 'N', '2br', 'start'),
      slot(W - R, R, R, inner, 'E', '3br'),
      slot(21.5, W - R, 10.5, R, 'S', '2br', 'end'),
      slot(10.5, W - R, 11, R, 'S', '3br'),
      slot(0, W - R, 10.5, R, 'S', '2br', 'start'),
      slot(0, R, R, inner, 'W', '3br'),
    ],
    core: [{ x: W - R - G - 3.6, z: R + G, w: 3.6, d: 3.6 }],
    corridor: [
      { x: R, z: R, w: inner, d: G },
      { x: R, z: W - R - G, w: inner, d: G },
      { x: R, z: R + G, w: G, d: inner - G * 2 },
      { x: W - R - G, z: R + G, w: G, d: inner - G * 2 },
    ],
    courtyard: { x: R + G, z: R + G, w: inner - G * 2, d: inner - G * 2 },
  }
})()

const PLOT_W = VILLA.w + VILLA.side * 2
const PLOT_D = VILLA.front + VILLA.d + VILLA.back

function villaPlate(b: Building): Plate {
  const fives = Math.floor(hash01(b.id + ':mix') * 3)
  return {
    w: PLOT_W * 3,
    d: PLOT_D,
    slots: [0, 1, 2].map((i) => ({ rect: { x: i * PLOT_W, z: 0, w: PLOT_W, d: PLOT_D }, facade: 'N' as Side, kind: (i === fives ? 'villa5' : 'villa4') as UnitKind })),
    core: [],
    corridor: [],
  }
}

export function frameOf(s: Slot, villa = false): Frame {
  const r = s.rect
  if (villa) return { ox: r.x + VILLA.side, oz: r.z + VILLA.front, ux: 1, uz: 0, vx: 0, vz: 1, W: VILLA.w, D: VILLA.d }
  switch (s.facade) {
    case 'N':
      return { ox: r.x, oz: r.z, ux: 1, uz: 0, vx: 0, vz: 1, W: r.w, D: r.d }
    case 'S':
      return { ox: r.x + r.w, oz: r.z + r.d, ux: -1, uz: 0, vx: 0, vz: -1, W: r.w, D: r.d }
    case 'E':
      return { ox: r.x + r.w, oz: r.z, ux: 0, uz: 1, vx: -1, vz: 0, W: r.d, D: r.w }
    case 'W':
      return { ox: r.x, oz: r.z + r.d, ux: 0, uz: -1, vx: 1, vz: 0, W: r.d, D: r.w }
  }
}

/** Plan point (u, v) -> plate point (x, z). */
export const toPlate = (f: Frame, u: number, v: number): [number, number] => [f.ox + u * f.ux + v * f.vx, f.oz + u * f.uz + v * f.vz]

function exposure(plate: Plate, f: Frame): Pick<PlanOptions, 'exposedStart' | 'exposedEnd'> {
  const outside = ([x, z]: [number, number]) => x < 0 || z < 0 || x > plate.w || z > plate.d
  return { exposedStart: outside(toPlate(f, -0.5, f.D / 2)), exposedEnd: outside(toPlate(f, f.W + 0.5, f.D / 2)) }
}

const RESIDENTIAL: Partial<Record<BuildingType, { style: Inventory['style']; floors: number; ground: number; scale: number }>> = {
  tower: { style: 'tower', floors: 20, ground: 4.5, scale: 1.84 / TOWER_PLATE.w },
  construction: { style: 'tower', floors: 20, ground: 4.5, scale: 1.84 / TOWER_PLATE.w },
  midrise: { style: 'midrise', floors: 5, ground: 4.2, scale: 1.84 / MIDRISE_PLATE.w },
  villa: { style: 'villa', floors: 1, ground: 0, scale: 0.96 / PLOT_W },
}

export const isResidential = (type: BuildingType) => type in RESIDENTIAL

const pad2 = (n: number) => String(n).padStart(2, '0')

function statusOf(b: Building, uid: string, offPlan: boolean): UnitStatus {
  if (b.status === 'sold') return 'sold'
  const mix = offPlan ? cfg.offPlanStatusMix : cfg.statusMix
  const r = hash01(`${b.id}:${uid}:status`)
  return r < mix.sold ? 'sold' : r < mix.sold + mix.reserved ? 'reserved' : 'available'
}

const cache = new Map<string, Inventory>()

export function inventoryFor(b: Building): Inventory | null {
  const spec = RESIDENTIAL[b.type]
  if (!spec) return null
  const key = `${b.id}|${b.type}|${b.status}|${b.name}|${runtime.version}`
  const hit = cache.get(key)
  if (hit) return hit
  const villa = spec.style === 'villa'
  const plate = villa ? villaPlate(b) : spec.style === 'midrise' ? MIDRISE_PLATE : TOWER_PLATE
  const offPlan = b.type === 'construction'
  const letter = b.name.match(/ ([A-Z])$/)?.[1] ?? 'V'
  const units: Unit[] = []
  for (let floor = villa ? 0 : 1; floor <= (villa ? 0 : spec.floors); floor++) {
    plate.slots.forEach((slot, index) => {
      const frame = frameOf(slot, villa)
      const planOpts: PlanOptions = villa ? {} : { ...exposure(plate, frame), entrySide: slot.entry }
      const plan = planFor(spec.style, slot.kind, frame, planOpts)
      const facts = planFacts(plan)
      const code = villa ? `${letter}${index + 1}` : `${floor}${pad2(index + 1)}`
      const id = `${b.id}:${code}`
      const jitter = hash01(`${id}:price`)
      const price = villa
        ? Math.round(((cfg.villaPrice[slot.kind] ?? 3_000_000) * (0.97 + jitter * 0.06)) / 10_000) * 10_000
        : Math.round((facts.area * (cfg.ratePerSqm[b.type] ?? 6500) * (1 + cfg.floorPremium * (floor - 1)) * (0.98 + jitter * 0.04)) / 5_000) * 5_000
      // the exhibitor's price list wins over the generated values
      const o = unitOverride(b, code)
      units.push({
        id,
        code,
        buildingId: b.id,
        floor,
        index,
        slot,
        kind: slot.kind,
        bedrooms: o?.bedrooms ?? facts.bedrooms,
        bathrooms: o?.bathrooms ?? facts.bathrooms,
        maid: facts.maid,
        area: o?.area ?? facts.area,
        outdoor: o?.outdoor ?? facts.outdoor,
        plot: facts.plot,
        status: b.status === 'sold' ? 'sold' : (o?.status ?? statusOf(b, code, offPlan)),
        price: o?.price ?? price,
        frame,
        planOpts,
        style: spec.style,
        viewOverride: o?.view,
      })
    })
  }
  const inv: Inventory = { building: b, style: spec.style, plate, floors: spec.floors, groundHeight: spec.ground, floorHeight: 3.5, scale: spec.scale, units, offPlan }
  if (cache.size > 200) cache.clear()
  cache.set(key, inv)
  return inv
}

/** Plan of a home layout: traced over the architect's drawing if the pack has one, else generated. */
function planFor(style: Inventory['style'], kind: UnitKind, f: Frame, opts: PlanOptions): Plan {
  const trace = style === 'villa' ? undefined : runtime.traced.get(layoutKey(style, kind))
  if (trace) {
    try {
      return planFromTrace(kind, trace, f.W, f.D, opts)
    } catch (e) {
      console.warn('Traced plan ignored:', e)
    }
  }
  return generatePlan(kind, f.W, f.D, opts)
}

export const planOf = (u: Unit): Plan => planFor(u.style, u.kind, u.frame, u.planOpts)

export function findUnit(buildings: Building[], unitId: string | null | undefined): { inv: Inventory; unit: Unit } | null {
  if (!unitId) return null
  const b = buildings.find((x) => unitId.startsWith(`${x.id}:`))
  const inv = b ? inventoryFor(b) : null
  const unit = inv?.units.find((u) => u.id === unitId)
  return inv && unit ? { inv, unit } : null
}

// --- explorer geometry (scene units, building-local) ----------------------------------------------

/** Height of the top of floor `floor`'s slab (villas: ground). */
export function floorY(inv: Inventory, floor: number) {
  if (inv.style === 'villa') return 0
  return (inv.groundHeight + (floor - 1) * inv.floorHeight) * inv.scale
}

export function stackHeight(inv: Inventory) {
  if (inv.style === 'villa') return 2 * VILLA.levelHeight * inv.scale
  return (inv.groundHeight + inv.floors * inv.floorHeight) * inv.scale
}

/** Plate point -> building-local scene point (x, z). */
export const plateToLocal = (inv: Inventory, x: number, z: number): [number, number] => [(x - inv.plate.w / 2) * inv.scale, (z - inv.plate.d / 2) * inv.scale]

export function unitCentre(inv: Inventory, u: Unit): [number, number, number] {
  const f = u.frame
  const [px, pz] = toPlate(f, f.W / 2, f.D / 2)
  const [x, z] = plateToLocal(inv, px, pz)
  return [x, floorY(inv, u.floor), z]
}

// --- orientation and views -------------------------------------------------------------------

const NORMALS: Record<Side, [number, number]> = { N: [0, -1], S: [0, 1], E: [1, 0], W: [-1, 0] }

/** World direction the unit's windows face. */
export function facadeWorld(b: Building, s: Slot): [number, number] {
  const [nx, nz] = NORMALS[s.facade]
  const r = b.rot ?? 0
  const c = Math.cos(r)
  const sn = Math.sin(r)
  return [nx * c + nz * sn, -nx * sn + nz * c]
}

export const COMPASS8 = ['North', 'North-east', 'East', 'South-east', 'South', 'South-west', 'West', 'North-west'] as const

/** Compass bearing (degrees clockwise from true north) of the unit's windows. */
export function bearingOf(b: Building, s: Slot, gridRotationDeg = 0) {
  const [wx, wz] = facadeWorld(b, s)
  const t = (gridRotationDeg * Math.PI) / 180
  const north = [-Math.sin(t), -Math.cos(t)]
  const east = [Math.cos(t), -Math.sin(t)]
  const deg = (Math.atan2(wx * east[0] + wz * east[1], wx * north[0] + wz * north[1]) * 180) / Math.PI
  return (deg + 360) % 360
}

export const compassName = (deg: number) => COMPASS8[Math.round(deg / 45) % 8]

/** What the windows look onto, from the plan around the building. */
export function viewOf(inv: Inventory, u: Unit, buildings: Building[]): string {
  if (u.viewOverride) return u.viewOverride
  if (inv.style === 'villa') return 'Private garden & pool'
  const b = inv.building
  const [cx, cz] = buildingCenter(b)
  const [lx, , lz] = unitCentre(inv, u)
  const r = b.rot ?? 0
  const px = cx + lx * Math.cos(r) + lz * Math.sin(r)
  const pz = cz - lx * Math.sin(r) + lz * Math.cos(r)
  const [nx, nz] = facadeWorld(b, u.slot)
  const rank: Partial<Record<BuildingType, [number, string]>> = { amenity: [3, 'Park view'], mosque: [2, 'Mosque view'], school: [1, 'Open view'], mall: [1, 'Boulevard view'], souq: [1, 'Souq view'] }
  let best: [number, string, number] | null = null
  for (const o of buildings) {
    if (o.id === b.id) continue
    const hit = rank[o.type]
    if (!hit) continue
    const [ox, oz] = buildingCenter(o)
    const dx = ox - px
    const dz = oz - pz
    const dist = Math.hypot(dx, dz)
    if (dist > 9 || (dx * nx + dz * nz) / dist < 0.4) continue
    if (!best || hit[0] > best[0] || (hit[0] === best[0] && dist < best[2])) best = [hit[0], hit[1], dist]
  }
  if (best) return best[1]
  if (u.floor >= inv.floors * 0.6) return 'Skyline view'
  return inv.style === 'midrise' ? 'Garden view' : 'Community view'
}

export const KIND_LABEL: Record<UnitKind, string> = {
  '1br': '1 bedroom',
  '2br': '2 bedrooms',
  '3br': '3 bedrooms',
  villa4: '4-bedroom villa',
  villa5: '5-bedroom villa',
}

export const KIND_SHORT: Record<UnitKind, string> = { '1br': '1 BR', '2br': '2 BR', '3br': '3 BR', villa4: '4 BR', villa5: '5 BR' }

export function unitsByKind(inv: Inventory) {
  const m = new Map<UnitKind, { total: number; available: number; from: number }>()
  for (const u of inv.units) {
    const e = m.get(u.kind) ?? { total: 0, available: 0, from: Infinity }
    e.total++
    if (u.status === 'available') {
      e.available++
      e.from = Math.min(e.from, u.price)
    }
    m.set(u.kind, e)
  }
  return [...m.entries()].sort((a, b) => a[0].localeCompare(b[0]))
}

/** Sanity: the explorer must show exactly as many homes as the HUD counts. */
export const expectedUnits = (type: BuildingType) => BUILDINGS[type].units

/** Explorer filter: bedrooms (null = any) and available homes only. */
export const matchesFilter = (u: Unit, beds: number | null, availableOnly: boolean) =>
  (!availableOnly || u.status === 'available') && (beds === null || u.bedrooms === beds)
