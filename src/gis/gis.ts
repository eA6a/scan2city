/**
 * GIS layers written by `mpt extract` (rust/crates/mpt-convert/src/extract.rs): GeoJSON in WGS84,
 * plus `summary.json` (counts, the local frame of the source files, the ground model `dem.f32`).
 * This module turns them into geometry in the extract's local frame (metres, x east, y up,
 * z south, rotated to the source grid like a tileset of the same files) and places that frame
 * relative to a tileset, so the layers sit exactly on the 3D scene.
 */
import * as THREE from 'three'
import { create } from 'zustand'

import { projector, rotateToGrid } from '../lib/osm'
import type { MptTileset } from '../mpt/tileset'

export type LayerKey = 'buildings' | 'roads' | 'paved' | 'centerlines' | 'trees' | 'water' | 'bridges'

/** Draw order and colours (also the legend). */
export const LAYERS: { key: LayerKey; color: string }[] = [
  { key: 'water', color: '#38bdf8' },
  { key: 'paved', color: '#d6d3d1' },
  { key: 'roads', color: '#facc15' },
  { key: 'centerlines', color: '#ef4444' },
  { key: 'bridges', color: '#d946ef' },
  { key: 'buildings', color: '#f97316' },
  { key: 'trees', color: '#22c55e' },
]

export type Crs = MptTileset['crs']

export interface DemMeta {
  file: string
  cell_m: number
  width: number
  height: number
  local_x0: number
  local_z0: number
  /** how the values read; newer extracts put the water surface over water */
  format?: string
}

export interface GisSummary {
  format: 'mpt-gis'
  name: string
  georeferenced: boolean
  frame?: Crs
  dem?: DemMeta
  extent_m?: [number, number]
  layers: Record<string, Record<string, unknown>>
}

type Position = number[]
interface Feature {
  type: 'Feature'
  id?: number
  geometry: { type: 'Polygon'; coordinates: Position[][] } | { type: 'MultiPolygon'; coordinates: Position[][][] } | { type: 'LineString'; coordinates: Position[] } | { type: 'Point'; coordinates: Position }
  properties: Record<string, unknown>
}
export interface FeatureCollection {
  type: 'FeatureCollection'
  features: Feature[]
}

type XZ = [number, number]

/** lon/lat (or source easting/northing when not georeferenced) -> the extract's local frame. */
export function toLocal(frame: Crs | undefined, georeferenced: boolean): (p: Position) => XZ {
  if (georeferenced && frame?.origin) {
    const o = frame.origin
    const project = projector(o.lat, o.lon)
    const rot = frame.rotation ?? 0
    return (p) => rotateToGrid(project(p[1], p[0]), rot)
  }
  const po = frame?.projected?.origin ?? [0, 0, 0]
  return (p) => [p[0] - po[0], -(p[1] - po[1])]
}

const height0 = (c: Crs | undefined) => c?.origin?.h ?? c?.projected?.origin[2] ?? 0

/**
 * Where the extract's frame sits in a tileset's frame: an offset (metres) and a yaw. Frames cut
 * from the same projected grid differ by a plain offset; otherwise both origins are projected
 * on a tangent plane at the tileset's origin.
 */
export function gisPlacement(frame: Crs | undefined, anchor: Crs | null | undefined): { offset: [number, number, number]; rotationY: number } {
  if (!frame || !anchor) return { offset: [0, 0, 0], rotationY: 0 }
  const dy = height0(frame) - height0(anchor)
  const a = anchor.projected
  const g = frame.projected
  if (a && g && a.epsg === g.epsg) {
    return { offset: [g.origin[0] - a.origin[0], dy, -(g.origin[1] - a.origin[1])], rotationY: 0 }
  }
  if (anchor.origin && frame.origin) {
    const [x, z] = rotateToGrid(projector(anchor.origin.lat, anchor.origin.lon)(frame.origin.lat, frame.origin.lon), anchor.rotation ?? 0)
    return { offset: [x, dy, z], rotationY: THREE.MathUtils.degToRad((anchor.rotation ?? 0) - (frame.rotation ?? 0)) }
  }
  return { offset: [0, 0, 0], rotationY: 0 }
}

/** Ground height (local y) under a local position: bilinear between cell centres, as the converter. */
export function demSampler(meta: DemMeta | undefined, data: Float32Array | null, h0: number): (x: number, z: number) => number {
  if (!meta || !data || data.length < meta.width * meta.height || meta.width < 2 || meta.height < 2) return () => 0
  const { width: w, height: h, cell, local_x0: x0, local_z0: z0 } = { ...meta, cell: meta.cell_m }
  return (x, z) => {
    const fx = Math.min(Math.max((x - x0) / cell - 0.5, 0), w - 1)
    const fz = Math.min(Math.max((z - z0) / cell - 0.5, 0), h - 1)
    const i = Math.min(Math.floor(fx), w - 2)
    const j = Math.min(Math.floor(fz), h - 2)
    const u = fx - i
    const v = fz - j
    const g = (a: number, b: number) => data[b * w + a]
    return (g(i, j) * (1 - u) + g(i + 1, j) * u) * (1 - v) + (g(i, j + 1) * (1 - u) + g(i + 1, j + 1) * u) * v - h0
  }
}

/** A ring without its closing point. */
const open = (r: XZ[]) => (r.length > 1 && r[0][0] === r[r.length - 1][0] && r[0][1] === r[r.length - 1][1] ? r.slice(0, -1) : r)

/**
 * Triangles of a polygon (outer ring + holes) as flat x,z triples, split until no edge is longer
 * than `maxEdge` so a draped fill follows the ground.
 */
export function triangulate(rings: XZ[][], maxEdge = Infinity): number[] {
  const [outer, ...holes] = rings.map(open)
  if (!outer || outer.length < 3) return []
  const v2 = (r: XZ[]) => r.map(([x, z]) => new THREE.Vector2(x, z))
  const pts = [outer, ...holes].flat()
  const faces = THREE.ShapeUtils.triangulateShape(v2(outer), holes.map(v2))
  const out: number[] = []
  const split = (a: XZ, b: XZ, c: XZ, depth: number) => {
    const ab = Math.hypot(a[0] - b[0], a[1] - b[1])
    const bc = Math.hypot(b[0] - c[0], b[1] - c[1])
    const ca = Math.hypot(c[0] - a[0], c[1] - a[1])
    const m = Math.max(ab, bc, ca)
    if (m <= maxEdge || depth >= 10) return void out.push(a[0], a[1], b[0], b[1], c[0], c[1])
    const mid = (p: XZ, q: XZ): XZ => [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2]
    if (m === ab) split(a, mid(a, b), c, depth + 1), split(mid(a, b), b, c, depth + 1)
    else if (m === bc) split(a, b, mid(b, c), depth + 1), split(a, mid(b, c), c, depth + 1)
    else split(a, b, mid(c, a), depth + 1), split(mid(c, a), b, c, depth + 1)
  }
  for (const [i, j, k] of faces) split(pts[i], pts[j], pts[k], 0)
  return out
}

/** Points along a polyline no further apart than `step` (so a draped line follows the ground). */
export function densify(line: XZ[], step: number): XZ[] {
  const out: XZ[] = []
  for (let i = 0; i < line.length - 1; i++) {
    const [a, b] = [line[i], line[i + 1]]
    const n = Math.max(1, Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1]) / step))
    for (let k = 0; k < n; k++) out.push([a[0] + ((b[0] - a[0]) * k) / n, a[1] + ((b[1] - a[1]) * k) / n])
  }
  if (line.length) out.push(line[line.length - 1])
  return out
}

/** Segment pairs (x,y,z,x,y,z) of a polyline at heights from `y`. */
function segments(line: XZ[], y: (x: number, z: number) => number, out: number[]) {
  for (let i = 0; i < line.length - 1; i++) {
    const [a, b] = [line[i], line[i + 1]]
    out.push(a[0], y(a[0], a[1]), a[1], b[0], y(b[0], b[1]), b[1])
  }
}

/** A fill: triangles, the feature of each vertex, outlines, and each feature's own outline. */
export interface Fill {
  positions: Float32Array
  fid: Uint32Array
  outline: number[]
  outlines: number[][]
  props: Record<string, unknown>[]
}

export interface Lines {
  positions: number[]
  /** feature of each segment */
  segFid: number[]
  outlines: number[][]
  props: Record<string, unknown>[]
}

export interface Trees {
  /** x, y (crown top), z, crown radius per tree */
  items: Float32Array
  props: Record<string, unknown>[]
}

export interface GisGeometry {
  fills: Partial<Record<'buildings' | 'roads' | 'paved' | 'water' | 'bridges', Fill>>
  centerlines?: Lines
  trees?: Trees
}

const polygonsOf = (f: Feature): Position[][][] => (f.geometry.type === 'Polygon' ? [f.geometry.coordinates] : f.geometry.type === 'MultiPolygon' ? f.geometry.coordinates : [])

const num = (v: unknown, d = 0) => (typeof v === 'number' && Number.isFinite(v) ? v : d)

/** Lift above the ground model: enough to clear the terrain mesh's own error. */
const LIFT = 0.35

export function buildGeometry(summary: GisSummary, dem: Float32Array | null, fcs: Partial<Record<string, FeatureCollection | null>>): GisGeometry {
  const h0 = height0(summary.frame)
  const ground = demSampler(summary.dem, dem, h0)
  const local = toLocal(summary.frame, summary.georeferenced)
  const out: GisGeometry = { fills: {} }

  /** `level(props, x, z)`: the fill's height; `maxEdge` splits large faces to follow the ground. */
  const fill = (features: Feature[], level: (p: Record<string, unknown>, x: number, z: number) => number, maxEdge: number, walls?: (p: Record<string, unknown>) => number): Fill => {
    const pos: number[] = []
    const fid: number[] = []
    const outline: number[] = []
    const outlines: number[][] = []
    const props: Record<string, unknown>[] = []
    for (const f of features) {
      const id = props.length
      props.push(f.properties)
      const own: number[] = []
      for (const poly of polygonsOf(f)) {
        const rings = poly.map((r) => r.map(local))
        const tri = triangulate(rings, maxEdge)
        for (let k = 0; k < tri.length; k += 2) {
          pos.push(tri[k], level(f.properties, tri[k], tri[k + 1]), tri[k + 1])
          fid.push(id)
        }
        for (const r of rings) {
          const ring = maxEdge < Infinity ? densify(r, maxEdge / 2) : r
          segments(ring, (x, z) => level(f.properties, x, z) + 0.05, own)
          if (walls) {
            // a building: its footprint on the ground and the corners up to the roof
            const base = walls(f.properties)
            segments(r, () => base, own)
            for (const [x, z] of open(r)) own.push(x, base, z, x, level(f.properties, x, z), z)
          }
        }
      }
      outline.push(...own)
      outlines.push(own)
    }
    return { positions: new Float32Array(pos), fid: new Uint32Array(fid), outline, outlines, props }
  }

  const drape = (_: Record<string, unknown>, x: number, z: number) => ground(x, z) + LIFT
  const b = fcs.buildings?.features
  if (b?.length)
    out.fills.buildings = fill(
      b,
      (p) => num(p.roof_top_elev_m, h0) - h0 + 0.3,
      Infinity,
      (p) => num(p.ground_elev_m, h0) - h0 + 0.1,
    )
  const r = fcs.roads?.features
  if (r?.length) {
    const roads = r.filter((f) => f.properties.kind !== 'paved_area')
    const paved = r.filter((f) => f.properties.kind === 'paved_area')
    if (roads.length) out.fills.roads = fill(roads, drape, 3)
    if (paved.length) out.fills.paved = fill(paved, drape, 3)
  }
  const w = fcs.water?.features
  // newer extracts carry the water surface in the DEM (a river falls along its course): drape;
  // older ones have one level per water body
  const surfaceInDem = /water surface/.test(summary.dem?.format ?? '')
  if (w?.length)
    out.fills.water = surfaceInDem
      ? fill(w, (_, x, z) => ground(x, z) + 0.15, 5)
      : fill(w, (p, x, z) => (typeof p.surface_elev_m === 'number' ? p.surface_elev_m - h0 + 0.15 : ground(x, z) + LIFT), Infinity)
  const br = fcs.bridges?.features
  if (br?.length) out.fills.bridges = fill(br, (p, x, z) => (typeof p.deck_elev_m === 'number' ? p.deck_elev_m - h0 + 0.25 : ground(x, z) + LIFT), Infinity)

  const c = fcs.road_centerlines?.features
  if (c?.length) {
    const lines: Lines = { positions: [], segFid: [], outlines: [], props: [] }
    for (const f of c) {
      if (f.geometry.type !== 'LineString') continue
      const id = lines.props.length
      lines.props.push(f.properties)
      const own: number[] = []
      segments(densify(f.geometry.coordinates.map(local), 1.5), (x, z) => ground(x, z) + LIFT + 0.1, own)
      for (let k = 0; k < own.length; k += 6) lines.segFid.push(id)
      lines.positions.push(...own)
      lines.outlines.push(own)
    }
    out.centerlines = lines
  }

  const t = fcs.trees?.features
  if (t?.length) {
    const items: number[] = []
    const props: Record<string, unknown>[] = []
    for (const f of t) {
      if (f.geometry.type !== 'Point') continue
      const [x, z] = local(f.geometry.coordinates)
      const g = typeof f.properties.ground_elev_m === 'number' ? f.properties.ground_elev_m - h0 : ground(x, z)
      items.push(x, g + num(f.properties.height_m, 3) + 0.3, z, Math.max(0.5, num(f.properties.crown_diameter_m, 3) / 2))
      props.push(f.properties)
    }
    out.trees = { items: new Float32Array(items), props }
  }
  return out
}

/** Load an extract's folder (`/gis/<slug>/`). */
export async function loadGis(dir: string): Promise<{ summary: GisSummary; geometry: GisGeometry }> {
  const base = dir.endsWith('/') ? dir : `${dir}/`
  const get = async <T,>(f: string): Promise<T | null> => {
    const r = await fetch(base + f)
    return r.ok ? ((await r.json()) as T) : null
  }
  const summary = await get<GisSummary>('summary.json')
  if (!summary || summary.format !== 'mpt-gis') throw new Error(`${base}summary.json is not an mpt-gis summary`)
  const dem = summary.dem ? await fetch(base + summary.dem.file).then((r) => (r.ok ? r.arrayBuffer().then((b) => new Float32Array(b)) : null)) : null
  const names = ['buildings', 'roads', 'road_centerlines', 'trees', 'water', 'bridges']
  const fcs = Object.fromEntries(await Promise.all(names.map(async (n) => [n, await get<FeatureCollection>(`${n}.geojson`).catch(() => null)])))
  return { summary, geometry: buildGeometry(summary, dem, fcs) }
}

export interface Selected {
  layer: LayerKey
  index: number
  props: Record<string, unknown>
  /** the extract folder the feature belongs to */
  dir: string
}

interface GisState {
  visible: Record<LayerKey, boolean>
  datasets: { dir: string; summary: GisSummary }[]
  selected: Selected | null
  toggle: (k: LayerKey) => void
  select: (s: Selected | null) => void
  addDataset: (dir: string, summary: GisSummary) => void
}

export const useGis = create<GisState>((set) => ({
  visible: { buildings: true, roads: true, paved: true, centerlines: true, trees: true, water: true, bridges: true },
  datasets: [],
  selected: null,
  toggle: (k) => set((s) => ({ visible: { ...s.visible, [k]: !s.visible[k] }, selected: s.selected?.layer === k ? null : s.selected })),
  select: (selected) => set({ selected }),
  addDataset: (dir, summary) => set((s) => ({ datasets: [...s.datasets.filter((d) => d.dir !== dir), { dir, summary }] })),
}))
