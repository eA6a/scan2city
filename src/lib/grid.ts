import { BUILDINGS, GRID, MAX_GRID_SIZE } from './buildings'
import { allCurveCells } from './curves'
import { buildingOBB, obbCells } from './free'
import type { Building, BuildingType, Layout } from './types'

export const key = (x: number, z: number) => `${x},${z}`
export const gridSizeOf = (layout: Pick<Layout, 'gridSize'>) =>
  Number.isInteger(layout.gridSize) && layout.gridSize! >= GRID && layout.gridSize! <= MAX_GRID_SIZE ? layout.gridSize! : GRID

export const parseKey = (k: string): [number, number] => {
  const [x, z] = k.split(',').map(Number)
  return [x, z]
}

/** World position of a cell's center. The grid is centered on the origin, 1 world unit per cell. */
export const cellToWorld = (x: number, z: number, size = GRID): [number, number] => [x - size / 2 + 0.5, z - size / 2 + 0.5]

/** Continuous grid coordinate (0..GRID) from a world position. */
export const worldToGrid = (wx: number, wz: number, size = GRID): [number, number] => [wx + size / 2, wz + size / 2]

export const inBounds = (x: number, z: number, size = GRID) => x >= 0 && z >= 0 && x < size && z < size

export function footprint(type: BuildingType, x: number, z: number): [number, number][] {
  const { w, d } = BUILDINGS[type]
  const cells: [number, number][] = []
  for (let i = 0; i < w; i++) for (let j = 0; j < d; j++) cells.push([x + i, z + j])
  return cells
}

/** Center of a building's footprint in world space. */
export function buildingCenter(b: Pick<Building, 'type' | 'x' | 'z'> & { fx?: number; fz?: number }, size = GRID): [number, number] {
  if (b.fx !== undefined && b.fz !== undefined) return [b.fx - size / 2, b.fz - size / 2]
  const { w, d } = BUILDINGS[b.type]
  return [b.x + w / 2 - size / 2, b.z + d / 2 - size / 2]
}

/** Map of cell key -> building id for every occupied cell. */
export function occupancy(buildings: Building[], size = GRID): Map<string, string> {
  const m = new Map<string, string>()
  for (const b of buildings) {
    const cells = b.fx !== undefined ? obbCells(buildingOBB(b), size) : footprint(b.type, b.x, b.z)
    for (const [x, z] of cells) m.set(key(x, z), b.id)
  }
  return m
}

/** Anchor (min corner) for a footprint centered under a continuous grid point, clamped inside the grid. */
export function anchorFor(type: BuildingType, gx: number, gz: number, size = GRID): [number, number] {
  const { w, d } = BUILDINGS[type]
  const x = Math.min(Math.max(Math.round(gx - w / 2), 0), size - w)
  const z = Math.min(Math.max(Math.round(gz - d / 2), 0), size - d)
  return [x, z]
}

export function canPlace(layout: Layout, type: BuildingType, x: number, z: number): boolean {
  const size = gridSizeOf(layout)
  const occ = occupancy(layout.buildings, size)
  const roads = new Set(layout.roads)
  // avenues are meant to run into roundabouts
  const avenues = type === 'roundabout' ? new Set<string>() : allCurveCells(layout.curves, size)
  return footprint(type, x, z).every(([cx, cz]) => {
    const k = key(cx, cz)
    return inBounds(cx, cz, size) && !occ.has(k) && !roads.has(k) && !avenues.has(k)
  })
}

/** 4-connected cell path from a to b (x first, then z) so painted roads always connect. */
export function cellPath(a: [number, number], b: [number, number]): [number, number][] {
  const out: [number, number][] = []
  let [x, z] = a
  out.push([x, z])
  while (x !== b[0] || z !== b[1]) {
    const dx = b[0] - x
    const dz = b[1] - z
    if (Math.abs(dx) >= Math.abs(dz) && dx !== 0) x += Math.sign(dx)
    else z += Math.sign(dz)
    out.push([x, z])
  }
  return out
}

/** Small deterministic hash -> [0,1). */
export function hash01(s: string): number {
  let h = 2166136261
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i)
    h = Math.imul(h, 16777619)
  }
  h ^= h >>> 13
  h = Math.imul(h, 0x5bd1e995)
  h ^= h >>> 15
  return (h >>> 0) / 4294967296
}

export function totalUnits(buildings: Building[]): number {
  return buildings.reduce((n, b) => n + BUILDINGS[b.type].units, 0)
}

export function nextName(buildings: Building[], type: BuildingType): string {
  const label = type === 'amenity' ? 'Park' : BUILDINGS[type].label
  const used = new Set(buildings.filter((b) => b.type === type).map((b) => b.name))
  for (let i = 0; i < 26; i++) {
    const n = `${label} ${String.fromCharCode(65 + i)}`
    if (!used.has(n)) return n
  }
  return `${label} ${buildings.length + 1}`
}
