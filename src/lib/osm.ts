/**
 * OpenStreetMap -> compact site model.
 *
 * Works with both Overpass (`out geom`) and OSM API (`/map.json`) responses, in the browser
 * and in Node (scripts/fetch-site.ts). Coordinates come out in local metres around the site
 * centre: x = east, z = south (three.js convention, north is -z).
 *
 * Map data © OpenStreetMap contributors, ODbL 1.0.
 */

export type XZ = [number, number]

export interface SiteBuilding {
  /** Height in metres. */
  h: number
  pts: XZ[]
}

export interface SiteRoad {
  /** Width in metres. */
  w: number
  major: boolean
  pts: XZ[]
}

export interface SitePoi {
  kind: PoiKind
  name: string
  nameAr?: string
  x: number
  z: number
  /** Distance from the plot centre in metres. */
  d: number
}

export type PoiKind = 'school' | 'university' | 'hospital' | 'mosque' | 'mall' | 'park' | 'station' | 'supermarket'

export interface SiteMeta {
  id: string
  label: string
  /** Human area name, e.g. "Al Narjis, North Riyadh". */
  area: string
  lat: number
  lon: number
  /** Grid rotation in degrees (clockwise from north) so the plot lines up with the streets. */
  rotation: number
  /** Metres per editor grid cell. */
  cellMeters: number
  /**
   * MPT3D tilesets drawn around the plot (made with the `mpt` converter in rust/crates/mpt-convert):
   * the city context baked from this site (replaces the in-browser geometry), LiDAR scans, models.
   */
  tilesets?: string[]
}

export interface SiteData extends SiteMeta {
  radius: number
  buildings: SiteBuilding[]
  roads: SiteRoad[]
  greens: XZ[][]
  water: XZ[][]
  pois: SitePoi[]
  attribution: string
  fetchedAt: string
}

export const OSM_ATTRIBUTION = '© OpenStreetMap contributors'
export const GRID_CELLS = 20

interface RawWay {
  tags: Record<string, string>
  coords: { lat: number; lon: number }[]
}
interface RawNode {
  tags: Record<string, string>
  lat: number
  lon: number
}

/** Accepts Overpass JSON (ways with `geometry`) or OSM API JSON (ways with `nodes` refs). */
export function normalizeOsm(json: unknown): { ways: RawWay[]; nodes: RawNode[] } {
  const els = (json as { elements?: unknown[] })?.elements
  if (!Array.isArray(els)) throw new Error('Unexpected map data response')
  const nodeIndex = new Map<number, { lat: number; lon: number }>()
  const nodes: RawNode[] = []
  for (const e of els as Record<string, unknown>[]) {
    if (e.type === 'node' && typeof e.lat === 'number' && typeof e.lon === 'number') {
      nodeIndex.set(e.id as number, { lat: e.lat, lon: e.lon })
      if (e.tags) nodes.push({ tags: e.tags as Record<string, string>, lat: e.lat, lon: e.lon })
    }
  }
  const ways: RawWay[] = []
  for (const e of els as Record<string, unknown>[]) {
    if (e.type !== 'way' || !e.tags) continue
    let coords: { lat: number; lon: number }[] = []
    if (Array.isArray(e.geometry)) coords = (e.geometry as ({ lat: number; lon: number } | null)[]).filter(Boolean) as { lat: number; lon: number }[]
    else if (Array.isArray(e.nodes)) coords = (e.nodes as number[]).map((id) => nodeIndex.get(id)).filter(Boolean) as { lat: number; lon: number }[]
    if (coords.length >= 2) ways.push({ tags: e.tags as Record<string, string>, coords })
  }
  return { ways, nodes }
}

const M_PER_DEG_LAT = 110574

export function projector(lat0: number, lon0: number) {
  const kx = 111320 * Math.cos((lat0 * Math.PI) / 180)
  return (lat: number, lon: number): XZ => [(lon - lon0) * kx, -(lat - lat0) * M_PER_DEG_LAT]
}

/** Bounding box [minLon, minLat, maxLon, maxLat] for a radius in metres. */
export function bboxAround(lat: number, lon: number, radius: number): [number, number, number, number] {
  const dLat = radius / M_PER_DEG_LAT
  const dLon = radius / (111320 * Math.cos((lat * Math.PI) / 180))
  return [lon - dLon, lat - dLat, lon + dLon, lat + dLat]
}

const ROAD_WIDTH: Record<string, number> = {
  motorway: 26,
  trunk: 24,
  primary: 20,
  secondary: 16,
  tertiary: 12,
  motorway_link: 9,
  trunk_link: 9,
  primary_link: 8,
  secondary_link: 8,
  tertiary_link: 7,
  residential: 9,
  unclassified: 8,
  living_street: 6,
  service: 5,
}
const MAJOR = new Set(['motorway', 'trunk', 'primary', 'secondary', 'motorway_link', 'trunk_link'])

function buildingHeight(tags: Record<string, string>, seed: number): number {
  const h = parseFloat(tags.height ?? '')
  if (Number.isFinite(h) && h > 2) return Math.min(h, 300)
  const lv = parseFloat(tags['building:levels'] ?? '')
  if (Number.isFinite(lv) && lv > 0) return Math.min(lv * 3.3 + 1, 300)
  const t = tags.building
  const base =
    t === 'apartments' ? 13 : t === 'commercial' || t === 'retail' || t === 'office' ? 10 : t === 'mosque' ? 9 : t === 'school' ? 8 : t === 'house' || t === 'residential' || t === 'detached' ? 7.5 : t === 'garage' || t === 'shed' || t === 'roof' ? 3.5 : 7
  return base * (0.85 + seed * 0.3)
}

function poiKind(tags: Record<string, string>): PoiKind | null {
  const a = tags.amenity
  if (a === 'school' || a === 'kindergarten') return 'school'
  if (a === 'university' || a === 'college') return 'university'
  if (a === 'hospital' || a === 'clinic') return 'hospital'
  if (a === 'place_of_worship' && (tags.religion === 'muslim' || !tags.religion)) return 'mosque'
  if (tags.shop === 'mall' || tags.shop === 'department_store') return 'mall'
  if (tags.shop === 'supermarket') return 'supermarket'
  if (tags.leisure === 'park') return 'park'
  if (tags.railway === 'station' || tags.public_transport === 'station') return 'station'
  return null
}

/** Rectangle of the editor grid in local metres (axis-aligned in grid space). */
function plotHalf(meta: SiteMeta) {
  return (GRID_CELLS * meta.cellMeters) / 2
}

/** Rotate local ENU metres into grid-aligned space (grid "north" = rotation degrees clockwise from true north). */
export function rotateToGrid([x, z]: XZ, rotationDeg: number): XZ {
  const a = (rotationDeg * Math.PI) / 180
  const c = Math.cos(a)
  const s = Math.sin(a)
  return [x * c + z * s, -x * s + z * c]
}

/** Parts of segment a->b that lie outside the axis-aligned square |x|,|z| <= h. */
function clipOutside(a: XZ, b: XZ, h: number): [XZ, XZ][] {
  const dx = b[0] - a[0]
  const dz = b[1] - a[1]
  let t0 = 0
  let t1 = 1
  const p = [-dx, dx, -dz, dz]
  const q = [a[0] + h, h - a[0], a[1] + h, h - a[1]]
  for (let i = 0; i < 4; i++) {
    if (p[i] === 0) {
      if (q[i] < 0) return [[a, b]] // parallel and outside
    } else {
      const r = q[i] / p[i]
      if (p[i] < 0) t0 = Math.max(t0, r)
      else t1 = Math.min(t1, r)
    }
  }
  if (t0 > t1) return [[a, b]] // no overlap with the square
  const at = (t: number): XZ => [a[0] + dx * t, a[1] + dz * t]
  const out: [XZ, XZ][] = []
  if (t0 > 1e-6) out.push([a, at(t0)])
  if (t1 < 1 - 1e-6) out.push([at(t1), b])
  return out
}

const centroid = (pts: XZ[]): XZ => {
  let x = 0
  let z = 0
  for (const p of pts) {
    x += p[0]
    z += p[1]
  }
  return [x / pts.length, z / pts.length]
}

const seedOf = (n: number) => {
  const s = Math.sin(n * 12.9898) * 43758.5453
  return s - Math.floor(s)
}

/**
 * Builds the site model. Everything inside the plot square (plus a small margin) is cleared,
 * so the compound sits on vacant land; roads crossing the plot are clipped at its edge.
 */
export function buildSiteData(json: unknown, meta: SiteMeta, radius: number): SiteData {
  const { ways, nodes } = normalizeOsm(json)
  const project = projector(meta.lat, meta.lon)
  const half = plotHalf(meta)
  const clear = half + meta.cellMeters * 0.6
  const toGrid = (lat: number, lon: number) => rotateToGrid(project(lat, lon), meta.rotation)
  const inside = ([x, z]: XZ, h: number) => Math.abs(x) <= h && Math.abs(z) <= h
  const near = ([x, z]: XZ) => Math.hypot(x, z) <= radius * 1.05

  const buildings: SiteBuilding[] = []
  const roads: SiteRoad[] = []
  const greens: XZ[][] = []
  const water: XZ[][] = []
  const poiCandidates: SitePoi[] = []

  ways.forEach((w, i) => {
    const t = w.tags
    const pts = w.coords.map((c) => toGrid(c.lat, c.lon))
    if (t.building && t.building !== 'no') {
      if (pts.length < 4) return
      const c = centroid(pts)
      if (inside(c, clear) || !near(c)) return
      const ring = pts.slice(0, -1) // closed ways repeat the first node
      buildings.push({ h: Math.round(buildingHeight(t, seedOf(i)) * 10) / 10, pts: ring.map(round) })
    } else if (t.highway && ROAD_WIDTH[t.highway] && t.area !== 'yes') {
      const w0 = ROAD_WIDTH[t.highway] * (t.lanes ? Math.min(Math.max(parseFloat(t.lanes) / 2, 0.8), 1.6) : 1)
      // split into pieces outside the plot
      let current: XZ[] = []
      for (let k = 0; k < pts.length - 1; k++) {
        const parts = clipOutside(pts[k], pts[k + 1], half - meta.cellMeters * 0.2)
        for (const [a, b] of parts) {
          const last = current[current.length - 1]
          if (last && Math.hypot(last[0] - a[0], last[1] - a[1]) < 0.01) current.push(b)
          else {
            if (current.length >= 2) roads.push({ w: w0, major: MAJOR.has(t.highway), pts: current.map(round) })
            current = [a, b]
          }
        }
      }
      if (current.length >= 2) roads.push({ w: w0, major: MAJOR.has(t.highway), pts: current.map(round) })
    } else if (t.leisure === 'park' || t.leisure === 'garden' || t.leisure === 'pitch' || t.landuse === 'grass' || t.landuse === 'recreation_ground' || t.landuse === 'cemetery' || t.natural === 'scrub') {
      if (pts.length < 4 || inside(centroid(pts), clear)) return
      greens.push(pts.slice(0, -1).map(round))
    } else if (t.natural === 'water' || t.leisure === 'swimming_pool' || t.landuse === 'reservoir') {
      if (pts.length < 4 || inside(centroid(pts), clear)) return
      water.push(pts.slice(0, -1).map(round))
    }
    const kind = poiKind(t)
    if (kind && (t['name:en'] || t.name)) {
      const c = centroid(pts)
      poiCandidates.push({ kind, name: t['name:en'] || t.name, nameAr: t['name:ar'] || (t['name:en'] ? t.name : undefined), x: c[0], z: c[1], d: Math.hypot(c[0], c[1]) })
    }
  })

  for (const n of nodes) {
    const kind = poiKind(n.tags)
    if (!kind || !(n.tags['name:en'] || n.tags.name)) continue
    const [x, z] = toGrid(n.lat, n.lon)
    poiCandidates.push({ kind, name: n.tags['name:en'] || n.tags.name, nameAr: n.tags['name:ar'] || (n.tags['name:en'] ? n.tags.name : undefined), x, z, d: Math.hypot(x, z) })
  }

  return {
    ...meta,
    radius,
    buildings,
    roads,
    greens,
    water,
    pois: pickPois(poiCandidates, half, radius),
    attribution: OSM_ATTRIBUTION,
    fetchedAt: new Date().toISOString(),
  }
}

/** Nearest named place per kind (two for common kinds), outside the plot, within the radius. */
function pickPois(list: SitePoi[], half: number, radius: number): SitePoi[] {
  const quota: Record<PoiKind, number> = { mosque: 1, school: 2, park: 1, mall: 1, supermarket: 1, hospital: 1, university: 1, station: 1 }
  const seen = new Set<string>()
  const out: SitePoi[] = []
  for (const p of [...list].sort((a, b) => a.d - b.d)) {
    if (p.d < half || p.d > radius) continue
    if (seen.has(p.name) || quota[p.kind] <= 0) continue
    seen.add(p.name)
    quota[p.kind]--
    out.push({ ...p, x: Math.round(p.x), z: Math.round(p.z), d: Math.round(p.d) })
    if (out.length >= 8) break
  }
  return out
}

const round = ([x, z]: XZ): XZ => [Math.round(x * 10) / 10, Math.round(z * 10) / 10]

/** Overpass QL for everything the site model uses. */
export function overpassQuery(lat: number, lon: number, radius: number) {
  const a = `(around:${Math.round(radius)},${lat},${lon})`
  return `[out:json][timeout:60];(
way["building"]${a};
way["highway"]${a};
way["leisure"~"park|garden|pitch|swimming_pool"]${a};
way["landuse"~"grass|recreation_ground|cemetery|reservoir"]${a};
way["natural"~"water|scrub"]${a};
node["amenity"~"school|kindergarten|university|college|hospital|clinic|place_of_worship"]["name"]${a};
node["shop"~"mall|department_store|supermarket"]["name"]${a};
node["railway"="station"]${a};
way["amenity"~"school|university|hospital|place_of_worship"]["name"]${a};
way["shop"="mall"]["name"]${a};
);out tags geom;`
}

/** Fetches live map data: Overpass first, then the OSM API as a fallback for small areas. */
export async function fetchOsm(lat: number, lon: number, radius: number, fetcher: typeof fetch = fetch): Promise<unknown> {
  const errors: string[] = []
  for (const url of ['https://overpass-api.de/api/interpreter', 'https://overpass.private.coffee/api/interpreter']) {
    try {
      const res = await fetcher(url, {
        method: 'POST',
        body: new URLSearchParams({ data: overpassQuery(lat, lon, radius) }),
      })
      if (res.ok) return await res.json()
      errors.push(`${new URL(url).host}: HTTP ${res.status}`)
    } catch (e) {
      errors.push(`${new URL(url).host}: ${(e as Error).message}`)
    }
  }
  const [a, b, c, d] = bboxAround(lat, lon, Math.min(radius, 900))
  try {
    const res = await fetcher(`https://api.openstreetmap.org/api/0.6/map.json?bbox=${a},${b},${c},${d}`)
    if (res.ok) return await res.json()
    errors.push(`api.openstreetmap.org: HTTP ${res.status}`)
  } catch (e) {
    errors.push(`api.openstreetmap.org: ${(e as Error).message}`)
  }
  throw new Error(`Couldn’t download map data (${errors.join('; ')})`)
}

/** "24.83, 46.68", a Google Maps link (@lat,lon or ?q=lat,lon) or an OSM link. */
export function parseLatLon(input: string): [number, number] | null {
  const s = input.trim()
  const patterns = [/@(-?\d+\.\d+),\s*(-?\d+\.\d+)/, /[?&](?:q|query|ll)=(-?\d+\.\d+),\s*(-?\d+\.\d+)/, /#map=\d+\/(-?\d+\.\d+)\/(-?\d+\.\d+)/, /^(-?\d+(?:\.\d+)?)\s*[, ]\s*(-?\d+(?:\.\d+)?)$/]
  for (const re of patterns) {
    const m = s.match(re)
    if (m) {
      const lat = parseFloat(m[1])
      const lon = parseFloat(m[2])
      if (Math.abs(lat) <= 90 && Math.abs(lon) <= 180) return [lat, lon]
    }
  }
  return null
}

/** Place-name search via Nominatim (OSM). */
export async function geocode(query: string, fetcher: typeof fetch = fetch): Promise<{ lat: number; lon: number; name: string }[]> {
  const url = `https://nominatim.openstreetmap.org/search?format=json&limit=5&accept-language=en&q=${encodeURIComponent(query)}`
  const res = await fetcher(url)
  if (!res.ok) throw new Error(`Search failed (HTTP ${res.status})`)
  const list = (await res.json()) as { lat: string; lon: string; display_name: string }[]
  return list.map((r) => ({ lat: parseFloat(r.lat), lon: parseFloat(r.lon), name: r.display_name }))
}

/** Dominant street direction (degrees, 0–90) near the centre, so the grid lines up with the block. */
export function estimateRotation(json: unknown, lat: number, lon: number, within = 450): number {
  const { ways } = normalizeOsm(json)
  const project = projector(lat, lon)
  const bins = new Float64Array(90)
  for (const w of ways) {
    if (!w.tags.highway || !ROAD_WIDTH[w.tags.highway]) continue
    const pts = w.coords.map((c) => project(c.lat, c.lon))
    for (let i = 0; i < pts.length - 1; i++) {
      const [x0, z0] = pts[i]
      const [x1, z1] = pts[i + 1]
      const mx = (x0 + x1) / 2
      const mz = (z0 + z1) / 2
      if (Math.hypot(mx, mz) > within) continue
      const len = Math.hypot(x1 - x0, z1 - z0)
      // bearing clockwise from north, folded into 0..90
      const bearing = ((Math.atan2(x1 - x0, -(z1 - z0)) * 180) / Math.PI + 360) % 90
      const weight = len * (MAJOR.has(w.tags.highway) ? 2 : 1)
      for (let k = -3; k <= 3; k++) bins[(Math.round(bearing) + k + 90) % 90] += weight * (1 - Math.abs(k) / 4)
    }
  }
  let best = 0
  for (let i = 1; i < 90; i++) if (bins[i] > bins[best]) best = i
  // prefer the smaller rotation (e.g. 80° == -10°)
  return best > 45 ? best - 90 : best
}

/**
 * Finds the emptiest plot-sized square near (lat, lon) — vacant land according to OSM —
 * and returns its centre. Used when baking a showcase site, not for an exhibitor's exact plot.
 */
export function findVacantCentre(json: unknown, lat: number, lon: number, meta: Pick<SiteMeta, 'rotation' | 'cellMeters'>, search = 450): [number, number] {
  const { ways } = normalizeOsm(json)
  const project = projector(lat, lon)
  const half = (GRID_CELLS * meta.cellMeters) / 2 + meta.cellMeters
  const centres = ways
    .filter((w) => w.tags.building)
    .map((w) => rotateToGrid(centroid(w.coords.map((c) => project(c.lat, c.lon))), meta.rotation))
  const roadPts = ways
    .filter((w) => w.tags.highway && ROAD_WIDTH[w.tags.highway])
    .flatMap((w) => w.coords.map((c) => rotateToGrid(project(c.lat, c.lon), meta.rotation)))
  let best: { x: number; z: number; score: number } = { x: 0, z: 0, score: Infinity }
  const step = meta.cellMeters * 2.5
  for (let x = -search; x <= search; x += step) {
    for (let z = -search; z <= search; z += step) {
      let count = 0
      for (const [bx, bz] of centres) if (Math.abs(bx - x) < half && Math.abs(bz - z) < half) count++
      // a plot should touch the street network: penalize squares far from any road
      let roadGap = Infinity
      for (const [rx, rz] of roadPts) roadGap = Math.min(roadGap, Math.max(Math.abs(rx - x), Math.abs(rz - z)) - half)
      const score = count * 10 + Math.max(0, roadGap) * 0.2 + Math.hypot(x, z) * 0.01
      if (score < best.score) best = { x, z, score }
    }
  }
  // back from grid space to lat/lon
  const a = (meta.rotation * Math.PI) / 180
  const ex = best.x * Math.cos(a) - best.z * Math.sin(a)
  const ez = best.x * Math.sin(a) + best.z * Math.cos(a)
  return [lat - ez / M_PER_DEG_LAT, lon + ex / (111320 * Math.cos((lat * Math.PI) / 180))]
}
