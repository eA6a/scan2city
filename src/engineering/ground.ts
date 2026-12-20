/**
 * Ground points for engineering analysis, straight from an MPT3D tileset: the finest tiles that
 * overlap an area, decoded with the Rust decoder, ASPRS class 2 (ground) only, in the tileset's
 * local metres. Axes: the tileset frame is y-up, so a ground point is [x, z, height].
 * Tilesets without a point cloud (web / mobile profiles) fall back to the vertices of their
 * "terrain" mesh, the ground surface `mpt lidar` built from the same class-2 points.
 */
import { parseGpuBuffer, typedView, type MptMeshLayer, type MptPointLayer, type ParsedTile, type View } from '../mpt/gpu'
import type { MptTileNode, MptTileset } from '../mpt/tileset'

/** Plan-view rectangle in the tileset's local frame: x and z, metres. */
export interface Area {
  minX: number
  minZ: number
  maxX: number
  maxZ: number
}

export const GROUND_CLASS = 2

const overlaps = (n: MptTileNode, a: Area) => n.bounds.max[0] >= a.minX && n.bounds.min[0] <= a.maxX && n.bounds.max[2] >= a.minZ && n.bounds.min[2] <= a.maxZ

/** Content of the most detailed tiles over the area (leaves, or tiles whose children carry none there). */
export function finestTiles(root: MptTileNode, area: Area): string[] {
  const out: string[] = []
  const walk = (n: MptTileNode): boolean => {
    if (!overlaps(n, area)) return false
    let childHit = false
    for (const c of n.children ?? []) childHit = walk(c) || childHit
    // with additive refinement the parent's points are part of the full-detail set too
    if (n.content && (!childHit || n.refine === 'add')) out.push(n.content)
    return childHit || !!n.content
  }
  walk(root)
  return out
}

/** Fetch and use tiles one after the other, so that only one is in memory. */
export async function eachTile(ts: MptTileset, area: Area, fetchTile: TileFetcher, use: (bytes: Uint8Array) => void) {
  for (const c of finestTiles(ts.root as MptTileNode, area)) use(await fetchTile(c))
}

/** Append [x, z, height] of positions `i` (filtered by `keep`) inside `area`. */
function pushPositions(t: ParsedTile, l: { offset: [number, number, number]; scale: [number, number, number] }, v: View, n: number, area: Area, out: number[], keep?: (i: number) => boolean) {
  const q = typedView(t, v)
  const norm = v.type === 'u16n' ? 1 / 65535 : v.type === 'i16n' ? 1 / 32767 : v.type === 'u8n' ? 1 / 255 : 1
  const [ox, oy, oz] = l.offset
  const [sx, sy, sz] = l.scale.map((s) => s * norm)
  for (let i = 0; i < n; i++) {
    if (keep && !keep(i)) continue
    const x = ox + q[i * 3] * sx
    const z = oz + q[i * 3 + 2] * sz
    if (x < area.minX || x > area.maxX || z < area.minZ || z > area.maxZ) continue
    out.push(x, z, oy + q[i * 3 + 1] * sy)
  }
}

/** Ground points of a tile inside `area`, appending [x, z, height] triples. */
export function groundPoints(t: ParsedTile, area: Area, out: number[], classes: ReadonlySet<number> = new Set([GROUND_CLASS])) {
  for (const layer of t.header.layers) {
    if (layer.kind !== 'points') continue
    const l = layer as MptPointLayer
    const cls = l.attributes.classification ? (typedView(t, l.attributes.classification) as Uint8Array) : null
    if (!cls) continue // without classes ground can't be told from canopy and roofs
    pushPositions(t, l, l.attributes.position, l.pointCount, area, out, (i) => classes.has(cls[i]))
  }
}

/** Vertices of the tile's "terrain" mesh inside `area` (fallback for tilesets without points). */
export function terrainVertices(t: ParsedTile, area: Area, out: number[]) {
  for (const layer of t.header.layers) {
    if (layer.kind !== 'mesh' || layer.name !== 'terrain') continue
    const l = layer as MptMeshLayer
    pushPositions(t, l, l.attributes.position, l.vertexCount, area, out)
  }
}

/** Thin to at most `max` points on a regular plan grid, keeping the lowest point per cell (ground-like). */
export function thinToGrid(flat: number[], max: number): [number, number, number][] {
  const n = flat.length / 3
  const pts: [number, number, number][] = []
  if (n <= max) {
    for (let i = 0; i < n; i++) pts.push([flat[i * 3], flat[i * 3 + 1], flat[i * 3 + 2]])
    return pts
  }
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity
  for (let i = 0; i < n; i++) {
    x0 = Math.min(x0, flat[i * 3]); x1 = Math.max(x1, flat[i * 3])
    y0 = Math.min(y0, flat[i * 3 + 1]); y1 = Math.max(y1, flat[i * 3 + 1])
  }
  const cell = Math.sqrt(((x1 - x0) * (y1 - y0)) / max) || 1
  const nx = Math.max(1, Math.ceil((x1 - x0) / cell) + 1)
  const best = new Map<number, number>()
  for (let i = 0; i < n; i++) {
    const k = Math.floor((flat[i * 3 + 1] - y0) / cell) * nx + Math.floor((flat[i * 3] - x0) / cell)
    const j = best.get(k)
    if (j === undefined || flat[i * 3 + 2] < flat[j * 3 + 2]) best.set(k, i)
  }
  for (const i of best.values()) pts.push([flat[i * 3], flat[i * 3 + 1], flat[i * 3 + 2]])
  return pts
}

export type TileFetcher = (content: string) => Promise<Uint8Array>
export type Decoder = (bytes: Uint8Array) => Uint8Array

/** Ground points of a tileset over an area, thinned to `maxPoints`. */
export async function loadGround(ts: MptTileset, area: Area, fetchTile: TileFetcher, decode: Decoder, maxPoints = 150_000) {
  const tiles = finestTiles(ts.root as MptTileNode, area)
  const flat: number[] = []
  const mesh: number[] = []
  for (const c of tiles) {
    const out = decode(await fetchTile(c))
    const buf = out.byteOffset === 0 && out.byteLength === out.buffer.byteLength ? (out.buffer as ArrayBuffer) : out.slice().buffer
    const t = parseGpuBuffer(buf)
    groundPoints(t, area, flat)
    terrainVertices(t, area, mesh)
  }
  const source: 'ground points' | 'terrain mesh' = flat.length >= 3 ? 'ground points' : 'terrain mesh'
  const use = source === 'ground points' ? flat : mesh
  return { tiles: tiles.length, source, groundPoints: use.length / 3, points: thinToGrid(use, maxPoints) }
}

/** Height of the ground point nearest to x, z, within `radius` metres; undefined where there is none. */
export async function groundHeight(ts: MptTileset, x: number, z: number, fetchTile: TileFetcher, decode: Decoder, radius = 15): Promise<number | undefined> {
  const g = await loadGround(ts, { minX: x - radius, maxX: x + radius, minZ: z - radius, maxZ: z + radius }, fetchTile, decode, Infinity)
  let best: number | undefined
  let d2 = Infinity
  for (const p of g.points) {
    const d = (p[0] - x) ** 2 + (p[1] - z) ** 2
    if (d < d2) [d2, best] = [d, p[2]]
  }
  return best
}

/** Easting, northing, height to the tileset's local x, z (south), height. */
export const projectedToLocal = <T extends { x: number; y: number; z: number }>(origin: [number, number, number], c: T): T => ({ ...c, x: c.x - origin[0], y: origin[1] - c.y, z: c.z - origin[2] })

/** The area grown to cover the points that lie over the tileset, with a margin for the TIN. */
export function growToPoints(area: Area, pts: { x: number; y: number }[], bounds: MptTileNode['bounds'], margin = 5): Area {
  const a = { ...area }
  for (const { x, y } of pts) {
    if (x < bounds.min[0] || x > bounds.max[0] || y < bounds.min[2] || y > bounds.max[2]) continue
    a.minX = Math.min(a.minX, x - margin)
    a.maxX = Math.max(a.maxX, x + margin)
    a.minZ = Math.min(a.minZ, y - margin)
    a.maxZ = Math.max(a.maxZ, y + margin)
  }
  return a
}

/** Plan extent of some triangles of an imported model, with a margin. */
export function trianglesArea(positions: Float32Array, indices: Uint32Array, margin: number): Area {
  const a = { minX: Infinity, minZ: Infinity, maxX: -Infinity, maxZ: -Infinity }
  for (const i of indices) {
    const [x, z] = [positions[i * 3], positions[i * 3 + 2]]
    a.minX = Math.min(a.minX, x - margin)
    a.maxX = Math.max(a.maxX, x + margin)
    a.minZ = Math.min(a.minZ, z - margin)
    a.maxZ = Math.max(a.maxZ, z + margin)
  }
  return a
}
