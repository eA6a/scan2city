/**
 * The measure tool, shared by both views: points are lon/lat plus a height in metres (known when
 * picked on the 3D model, null on the flat map). Distance follows the polyline (3D when every
 * point has a height), area is the polygon's plan area, height is the vertical between two points.
 */
import { create } from 'zustand'

export type MeasureMode = 'distance' | 'area' | 'height'
export interface MeasurePoint {
  lon: number
  lat: number
  /** metres above the model's datum; null when picked on the map */
  h: number | null
}

const M_PER_DEG = 111320
const DEG = Math.PI / 180

/** local east/north metres of each point around the first one */
export function toPlane(pts: MeasurePoint[]): [number, number][] {
  if (!pts.length) return []
  const { lon: lon0, lat: lat0 } = pts[0]
  const k = Math.cos(lat0 * DEG) * M_PER_DEG
  return pts.map((p) => [(p.lon - lon0) * k, (p.lat - lat0) * M_PER_DEG])
}

export function pathLength(pts: MeasurePoint[]): number {
  const xy = toPlane(pts)
  let d = 0
  for (let i = 1; i < pts.length; i++) {
    const dz = pts[i].h != null && pts[i - 1].h != null ? pts[i].h! - pts[i - 1].h! : 0
    d += Math.hypot(xy[i][0] - xy[i - 1][0], xy[i][1] - xy[i - 1][1], dz)
  }
  return d
}

/** plan area (m²) of the closed polygon through the points */
export function planArea(pts: MeasurePoint[]): number {
  const xy = toPlane(pts)
  let a = 0
  for (let i = 0; i < xy.length; i++) {
    const [x0, y0] = xy[i]
    const [x1, y1] = xy[(i + 1) % xy.length]
    a += x0 * y1 - x1 * y0
  }
  return Math.abs(a) / 2
}

/** vertical and horizontal distance between the first two points (vertical null without heights) */
export function heightBetween(pts: MeasurePoint[]): { dz: number | null; horizontal: number } | null {
  if (pts.length < 2) return null
  const [a, b] = toPlane(pts.slice(0, 2))
  return { dz: pts[0].h != null && pts[1].h != null ? Math.abs(pts[1].h - pts[0].h) : null, horizontal: Math.hypot(b[0] - a[0], b[1] - a[1]) }
}

interface MeasureState {
  mode: MeasureMode
  points: MeasurePoint[]
  setMode: (m: MeasureMode) => void
  add: (p: MeasurePoint) => void
  undo: () => void
  clear: () => void
}

export const useMeasure = create<MeasureState>((set) => ({
  mode: 'distance',
  points: [],
  setMode: (mode) => set({ mode, points: [] }),
  // height takes two points: a third click starts over
  add: (p) => set((s) => ({ points: s.mode === 'height' && s.points.length >= 2 ? [p] : [...s.points, p] })),
  undo: () => set((s) => ({ points: s.points.slice(0, -1) })),
  clear: () => set({ points: [] }),
}))
