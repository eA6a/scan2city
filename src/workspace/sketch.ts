/**
 * 3D drawing on the scan: polylines and polygons digitised on the point cloud and the models, in the
 * tileset's local frame (metres: x east, y up, z south), as survey and CAD programs do it. A click
 * snaps to the nearest scanned point, or to a corner already drawn; constraints keep a segment level
 * or plumb. Drawings are kept per tileset in the browser and export as DXF (3D polylines) and GeoJSON.
 */
import { create } from 'zustand'

export type V3 = [number, number, number]
export type SketchKind = 'line' | 'polygon'
/** none: free; level: same height as the previous corner; plumb: straight above or below it */
export type Constraint = 'none' | 'level' | 'plumb'
/** What a corner snapped to, best first: a scanned point, a corner, the middle of an edge, an edge, a surface. */
export type SnapKind = 'point' | 'corner' | 'intersection' | 'midpoint' | 'perpendicular' | 'edge' | 'surface' | 'free'

export interface Sketch {
  id: number
  kind: SketchKind
  layer: string
  points: V3[]
}

interface SketchState {
  kind: SketchKind
  layer: string
  constraint: Constraint
  /** snap to corners already drawn within this many metres */
  snap: number
  draft: V3[]
  sketches: Sketch[]
  selected: number | null
  /** what the last corner snapped to */
  lastSnap: SnapKind
  /** the drawing being edited, and its corner picked to move */
  editing: number | null
  vertex: number | null
  /** a corner is being dragged (its pick handles are taken away so they do not catch the ray) */
  dragging: boolean
  /** set for a moment after a drag, so the click that ends it is not taken as a new pick */
  justDragged: boolean
  set: (s: Partial<Pick<SketchState, 'kind' | 'layer' | 'constraint' | 'snap' | 'selected'>>) => void
  add: (p: V3, kind?: SnapKind) => void
  /** While editing: a click picks the nearest corner, the next one moves it there. */
  editClick: (p: V3) => void
  /** Pick the corner of the edited drawing within `within` metres of p (for dragging); true if one was picked. */
  grab: (p: V3, within: number) => boolean
  /** Move the picked corner to p (snapped), keeping it picked. */
  dragTo: (p: V3) => void
  edit: (id: number | null) => void
  deleteVertex: () => void
  insertVertex: () => void
  undo: () => void
  finish: () => void
  cancel: () => void
  remove: (id: number) => void
  clear: () => void
}

const dist = (a: V3, b: V3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2])

/** The point of segment a-b nearest p. */
export function nearestOnSegment(p: V3, a: V3, b: V3): V3 {
  const ab: V3 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
  const l = ab[0] ** 2 + ab[1] ** 2 + ab[2] ** 2
  const t = l ? Math.max(0, Math.min(1, ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1] + (p[2] - a[2]) * ab[2]) / l)) : 0
  return [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]
}

/** Where two segments cross (or pass within `tol` metres of each other in 3D): the middle of their closest points. */
export function segmentIntersection([a, b]: [V3, V3], [c, d]: [V3, V3], tol: number): V3 | null {
  const u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]], v = [d[0] - c[0], d[1] - c[1], d[2] - c[2]], w = [a[0] - c[0], a[1] - c[1], a[2] - c[2]]
  const dot = (x: number[], y: number[]) => x[0] * y[0] + x[1] * y[1] + x[2] * y[2]
  const A = dot(u, u), B = dot(u, v), C = dot(v, v), D = dot(u, w), E = dot(v, w)
  const den = A * C - B * B
  if (den < 1e-12 * A * C || !A || !C) return null // parallel
  const s = (B * E - C * D) / den, t = (A * E - B * D) / den
  if (s < 0 || s > 1 || t < 0 || t > 1) return null
  const p: V3 = [a[0] + u[0] * s, a[1] + u[1] * s, a[2] + u[2] * s]
  const q: V3 = [c[0] + v[0] * t, c[1] + v[1] * t, c[2] + v[2] * t]
  return dist(p, q) <= tol ? [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2, (p[2] + q[2]) / 2] : null
}

/**
 * Snap p to corners, then middles of edges, then edges, of `segments`, within `snap` metres
 * (a corner wins over a middle, a middle over an edge, as in CAD object snaps).
 */
export function snapToSegments(p: V3, corners: V3[], segments: [V3, V3][], snap: number, from?: V3): { p: V3; kind: SnapKind } | null {
  const pick = (cands: V3[], kind: SnapKind) => {
    let best: V3 | null = null
    let d0 = snap
    for (const c of cands) if (dist(c, p) < d0) [d0, best] = [dist(c, p), c]
    return best && { p: [...best] as V3, kind }
  }
  return (
    pick(corners, 'corner') ??
    pick(
      segments.flatMap((s, i) => segments.slice(i + 1).map((t) => segmentIntersection(s, t, 0.05))).filter((x): x is V3 => !!x && !corners.some((c) => dist(c, x) < 1e-6)),
      'intersection',
    ) ??
    pick(segments.map(([a, b]) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2] as V3), 'midpoint') ??
    // the foot of the perpendicular from the previous corner
    (from ? pick(segments.map(([a, b]) => nearestOnSegment(from, a, b)).filter((f) => dist(f, from) > 1e-6), 'perpendicular') : null) ??
    pick(segments.map(([a, b]) => nearestOnSegment(p, a, b)), 'edge')
  )
}

/** The edges of drawings (closed for polygons). */
export function segmentsOf(sketches: Pick<Sketch, 'kind' | 'points'>[]): [V3, V3][] {
  return sketches.flatMap((s) => {
    const out: [V3, V3][] = []
    const n = s.points.length
    for (let i = 1; i < n + (s.kind === 'polygon' && n > 2 ? 1 : 0); i++) out.push([s.points[i - 1], s.points[i % n]])
    return out
  })
}

/** The corner a click puts down, and what it snapped to: drawn geometry first, then the constraint. */
export function placeCornerSnap(p: V3, draft: V3[], others: Pick<Sketch, 'kind' | 'points'>[], snap: number, constraint: Constraint): { p: V3; kind: SnapKind | null } {
  const prev = draft[draft.length - 1]
  const drawn = snapToSegments(p, [...others.flatMap((s) => s.points), ...draft], segmentsOf([...others, { kind: 'line', points: draft }]), snap, prev)
  if (drawn) return drawn
  if (prev && constraint === 'level') return { p: [p[0], prev[1], p[2]], kind: null }
  if (prev && constraint === 'plumb') return { p: [prev[0], p[1], prev[2]], kind: null }
  return { p: [...p] as V3, kind: null }
}

/** The corner a click puts down: snapped to drawn corners, then constrained against the previous one. */
export function placeCorner(p: V3, draft: V3[], others: V3[], snap: number, constraint: Constraint): V3 {
  return placeCornerSnap(p, draft, others.map((o) => ({ kind: 'line' as const, points: [o] })), snap, constraint).p
}

const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]

/** Length along the corners, closed for a polygon. */
export function length3d(pts: V3[], closed: boolean): number {
  let d = 0
  for (let i = 1; i < pts.length + (closed && pts.length > 2 ? 1 : 0); i++) d += Math.hypot(...sub(pts[i % pts.length], pts[i - 1]))
  return d
}

/** Area of a polygon in 3D (Newell's method: also right for walls and sloped roofs), and its plan area. */
export function area3d(pts: V3[]): { area: number; plan: number } {
  let [nx, ny, nz] = [0, 0, 0]
  for (let i = 0; i < pts.length; i++) {
    const [a, b] = [pts[i], pts[(i + 1) % pts.length]]
    nx += (a[1] - b[1]) * (a[2] + b[2])
    ny += (a[2] - b[2]) * (a[0] + b[0])
    nz += (a[0] - b[0]) * (a[1] + b[1])
  }
  return { area: Math.hypot(nx, ny, nz) / 2, plan: Math.abs(ny) / 2 }
}

/** Highest minus lowest corner. */
export const rise = (pts: V3[]) => (pts.length ? Math.max(...pts.map((p) => p[1])) - Math.min(...pts.map((p) => p[1])) : 0)

const KEY = () => `mpt-sketches:${typeof location === 'undefined' ? '' : new URLSearchParams(location.search).get('tileset') ?? 'default'}`

export const useSketch = create<SketchState>((set, get) => ({
  kind: 'line',
  layer: 'Sketch',
  constraint: 'none',
  snap: 0.25,
  draft: [],
  sketches: [],
  selected: null,
  lastSnap: 'free',
  editing: null,
  vertex: null,
  dragging: false,
  justDragged: false,
  set,
  add: (p, kind = 'surface') => {
    const s = get()
    const placed = placeCornerSnap(p, s.draft, s.sketches, s.snap, s.constraint)
    const q = placed.p
    set({ lastSnap: placed.kind ?? kind })
    const last = s.draft[s.draft.length - 1]
    // a double-click to finish lands twice on the same corner
    if (last && Math.hypot(q[0] - last[0], q[1] - last[1], q[2] - last[2]) < 1e-6) return
    set({ draft: [...s.draft, q] })
  },
  undo: () => set((s) => ({ draft: s.draft.slice(0, -1) })),
  edit: (id) => set({ editing: id, vertex: null, selected: id ?? get().selected, draft: [] }),
  editClick: (p) =>
    set((s) => {
      const k = s.sketches.find((x) => x.id === s.editing)
      if (!k) return s
      if (s.vertex == null) {
        let best = 0
        k.points.forEach((q, i) => dist(q, p) < dist(k.points[best], p) && (best = i))
        return { vertex: best }
      }
      // snapped to the other drawings and to the rest of this one
      const rest = { ...k, points: k.points.filter((_, i) => i !== s.vertex) }
      const others = [...s.sketches.filter((x) => x.id !== k.id), rest]
      const placed = placeCornerSnap(p, [], others, s.snap, 'none')
      const points = k.points.map((q, i) => (i === s.vertex ? placed.p : q))
      return { sketches: s.sketches.map((x) => (x.id === k.id ? { ...x, points } : x)), vertex: null, lastSnap: placed.kind ?? 'surface' }
    }),
  grab: (p, within) => {
    const s = get()
    const k = s.sketches.find((x) => x.id === s.editing)
    if (!k) return false
    let best = -1
    let d0 = within
    k.points.forEach((q, i) => dist(q, p) < d0 && ([d0, best] = [dist(q, p), i]))
    if (best < 0) return false
    set({ vertex: best })
    return true
  },
  dragTo: (p) =>
    set((s) => {
      const k = s.sketches.find((x) => x.id === s.editing)
      if (!k || s.vertex == null) return s
      const rest = { ...k, points: k.points.filter((_, i) => i !== s.vertex) }
      const placed = placeCornerSnap(p, [], [...s.sketches.filter((x) => x.id !== k.id), rest], s.snap, 'none')
      const points = k.points.map((q, i) => (i === s.vertex ? placed.p : q))
      return { sketches: s.sketches.map((x) => (x.id === k.id ? { ...x, points } : x)), lastSnap: placed.kind ?? 'surface' }
    }),
  deleteVertex: () =>
    set((s) => {
      const k = s.sketches.find((x) => x.id === s.editing)
      if (!k || s.vertex == null || k.points.length <= (k.kind === 'polygon' ? 3 : 2)) return s
      return { sketches: s.sketches.map((x) => (x.id === k.id ? { ...x, points: x.points.filter((_, i) => i !== s.vertex) } : x)), vertex: null }
    }),
  insertVertex: () =>
    set((s) => {
      const k = s.sketches.find((x) => x.id === s.editing)
      if (!k || s.vertex == null) return s
      const n = k.points.length
      const j = s.vertex + 1
      if (j >= n && k.kind === 'line') return s
      const [a, b] = [k.points[s.vertex], k.points[j % n]]
      const mid: V3 = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2]
      const points = [...k.points.slice(0, j), mid, ...k.points.slice(j)]
      return { sketches: s.sketches.map((x) => (x.id === k.id ? { ...x, points } : x)), vertex: j }
    }),
  finish: () =>
    set((s) => {
      const need = s.kind === 'polygon' ? 3 : 2
      if (s.draft.length < need) return { draft: [] }
      const id = Math.max(0, ...s.sketches.map((k) => k.id)) + 1
      return { sketches: [...s.sketches, { id, kind: s.kind, layer: s.layer || 'Sketch', points: s.draft }], draft: [], selected: id }
    }),
  cancel: () => set({ draft: [] }),
  remove: (id) => set((s) => ({ sketches: s.sketches.filter((k) => k.id !== id), selected: s.selected === id ? null : s.selected, editing: s.editing === id ? null : s.editing, vertex: null })),
  clear: () => set({ sketches: [], draft: [], selected: null }),
}))

if (typeof window !== 'undefined' && globalThis.localStorage) {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY()) ?? 'null') as Sketch[] | null
    if (Array.isArray(saved)) useSketch.setState({ sketches: saved })
  } catch {
    // ignore a broken entry
  }
  useSketch.subscribe((s, prev) => {
    if (s.sketches === prev.sketches) return
    try {
      localStorage.setItem(KEY(), JSON.stringify(s.sketches))
    } catch {
      // storage blocked: this session only
    }
  })
}

/**
 * DXF (R12, read by AutoCAD, Civil 3D, QGIS...): one 3D POLYLINE per drawing on its layer. Coordinates
 * are easting, northing, height: `toEN` turns the local frame into them (projected when known).
 */
export function sketchesToDxf(sketches: Sketch[], toEN: (p: V3) => V3): string {
  const out: string[] = ['0', 'SECTION', '2', 'ENTITIES']
  const num = (v: number) => v.toFixed(4)
  for (const s of sketches) {
    out.push('0', 'POLYLINE', '8', s.layer, '66', '1', '10', '0', '20', '0', '30', '0', '70', String(8 | (s.kind === 'polygon' ? 1 : 0)))
    for (const p of s.points) {
      const [e, n, h] = toEN(p)
      out.push('0', 'VERTEX', '8', s.layer, '10', num(e), '20', num(n), '30', num(h), '70', '32')
    }
    out.push('0', 'SEQEND', '8', s.layer)
  }
  out.push('0', 'ENDSEC', '0', 'EOF')
  return out.join('\n') + '\n'
}

/** GeoJSON (WGS84 lon, lat, height) with each drawing's layer, length and area. */
export function sketchesToGeoJson(sketches: Sketch[], toLonLat: (p: V3) => V3): string {
  const features = sketches.map((s) => {
    const c = s.points.map(toLonLat)
    const geometry = s.kind === 'polygon' ? { type: 'Polygon', coordinates: [[...c, c[0]]] } : { type: 'LineString', coordinates: c }
    const a = s.kind === 'polygon' ? area3d(s.points) : null
    return {
      type: 'Feature',
      geometry,
      properties: { id: s.id, layer: s.layer, length_m: +length3d(s.points, s.kind === 'polygon').toFixed(3), area_m2: a && +a.area.toFixed(3), plan_area_m2: a && +a.plan.toFixed(3), rise_m: +rise(s.points).toFixed(3) },
    }
  })
  return JSON.stringify({ type: 'FeatureCollection', features }, null, 1)
}

if (import.meta.env.DEV && typeof window !== 'undefined') Object.assign(window, { __sketch: useSketch })
