import demo from '../../examples/demo-compound.json'
import { BUILDINGS, GRID, GRID_EXPANSION_STEP, MAX_GRID_SIZE } from './buildings'
import { canPlaceFree, obbFor } from './free'
import { canPlace, gridSizeOf, inBounds, key, parseKey } from './grid'
import type { SiteMeta } from './osm'
import type { Building, Layout, ProjectFile } from './types'


/** Validates and normalizes a project file. Invalid entries are dropped rather than failing the load. */
export function fromProjectFile(data: unknown): Layout {
  if (!data || typeof data !== 'object') throw new Error('Not a project file')
  const p = data as Partial<ProjectFile>
  if (!Array.isArray(p.buildings)) throw new Error('Project file has no buildings list')
  const gridSize = Number.isInteger(p.grid) && p.grid! >= GRID && p.grid! <= MAX_GRID_SIZE && (p.grid! - GRID) % GRID_EXPANSION_STEP === 0 ? p.grid! : GRID

  const cells = (list: unknown): string[] =>
    Array.isArray(list)
      ? [
          ...new Set(
            list
              .filter((c): c is [number, number] => Array.isArray(c) && c.length === 2 && c.every(Number.isInteger))
              .filter(([x, z]) => inBounds(x, z, gridSize))
              .map(([x, z]) => key(x, z)),
          ),
        ]
      : []

  const curves = Array.isArray(p.curves)
    ? p.curves
        .filter((c) => c && Array.isArray(c.pts) && c.pts.length >= 2)
        .map((c) => ({
          id: typeof c.id === 'string' && c.id ? c.id : crypto.randomUUID(),
          pts: c.pts.filter((q) => Array.isArray(q) && q.length === 2 && q.every(Number.isFinite)).map(([x, z]) => [Math.min(Math.max(x, 0), gridSize), Math.min(Math.max(z, 0), gridSize)] as [number, number]),
        }))
        .filter((c) => c.pts.length >= 2)
    : []
  const layout: Layout = { gridSize, buildings: [], roads: cells(p.roads), greens: [], curves }
  const roads = new Set(layout.roads)
  layout.greens = cells(p.greens).filter((k) => !roads.has(k))

  const ids = new Set<string>()
  for (const raw of p.buildings as Partial<Building>[]) {
    if (!raw || !raw.type || !(raw.type in BUILDINGS)) continue
    if ((!Number.isInteger(raw.x) || !Number.isInteger(raw.z)) && typeof raw.fx !== 'number') continue
    // ids must be unique (selection, models and leads key on them): a repeated id gets a fresh one
    const id = typeof raw.id === 'string' && raw.id.trim() && !ids.has(raw.id) ? raw.id : crypto.randomUUID()
    ids.add(id)
    const b: Building = {
      id,
      type: raw.type,
      x: raw.x!,
      z: raw.z!,
      name: typeof raw.name === 'string' && raw.name ? raw.name : BUILDINGS[raw.type].label,
      status: raw.status === 'sold' ? 'sold' : 'available',
      ...(typeof raw.nameAr === 'string' && raw.nameAr ? { nameAr: raw.nameAr } : {}),
    }
    const free = typeof raw.fx === 'number' && typeof raw.fz === 'number' && Number.isFinite(raw.fx) && Number.isFinite(raw.fz)
    if (free) {
      const rot = typeof raw.rot === 'number' && Number.isFinite(raw.rot) ? raw.rot : 0
      Object.assign(b, { fx: raw.fx, fz: raw.fz, rot, x: Math.floor(raw.fx!), z: Math.floor(raw.fz!) })
      if (canPlaceFree(layout, obbFor(b.type, b.fx!, b.fz!, rot))) layout.buildings.push(b)
    } else if (canPlace(layout, b.type, b.x, b.z)) layout.buildings.push(b)
  }
  return layout
}

export function toProjectFile(layout: Layout, name: string, site?: SiteMeta | null): ProjectFile {
  const meta: SiteMeta | undefined = site
    ? { id: site.id, label: site.label, area: site.area, lat: site.lat, lon: site.lon, rotation: site.rotation, cellMeters: site.cellMeters }
    : undefined
  return {
    ...(meta ? { site: meta } : {}),
    version: 1,
    name,
    grid: gridSizeOf(layout),
    buildings: layout.buildings,
    roads: layout.roads.map(parseKey),
    greens: layout.greens.map(parseKey),
    curves: layout.curves,
  }
}

export const demoLayout = (): Layout => fromProjectFile(demo)

export function expandLayout(layout: Layout): Layout | null {
  const size = gridSizeOf(layout)
  if (size >= MAX_GRID_SIZE) return null
  const shift = GRID_EXPANSION_STEP / 2
  const moveCells = (cells: string[]) => cells.map((cell) => {
    const [x, z] = parseKey(cell)
    return key(x + shift, z + shift)
  })
  return {
    ...layout,
    gridSize: size + GRID_EXPANSION_STEP,
    buildings: layout.buildings.map((b) => ({
      ...b,
      x: b.x + shift,
      z: b.z + shift,
      ...(b.fx !== undefined ? { fx: b.fx + shift } : {}),
      ...(b.fz !== undefined ? { fz: b.fz + shift } : {}),
    })),
    roads: moveCells(layout.roads),
    greens: moveCells(layout.greens),
    curves: layout.curves.map((c) => ({ ...c, pts: c.pts.map(([x, z]) => [x + shift, z + shift]) })),
  }
}

export function downloadFile(filename: string, content: string | Blob, mime: string) {
  const url = URL.createObjectURL(content instanceof Blob ? content : new Blob([content], { type: mime }))
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  document.body.appendChild(a)
  a.click()
  a.remove()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}

export const slug = (s: string) =>
  s
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/(^-|-$)/g, '') || 'project'
