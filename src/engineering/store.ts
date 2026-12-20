/** Engineering panel state the 3D scene shares: the area, picking it on the terrain, the contours. */
import { create } from 'zustand'
import type { Area } from './ground'
import type { DifferenceMap, EarthworkReport, ImportGeometry, ImportReport, TerrainReport } from './types'

interface EngineeringState {
  open: boolean
  /** Area centre and size in the tileset's local metres; text, as typed. */
  cx: string
  cz: string
  size: string
  /** The next click on the terrain sets the centre. */
  picking: boolean
  terrain: TerrainReport | null
  showContours: boolean
  imported: { file: File; report: ImportReport; geometry: ImportGeometry } | null
  showImported: boolean
  earthwork: EarthworkReport | null
  showEarthwork: boolean
  /** A parcel drawn by clicks on the terrain, local x and z; null: the area square is the parcel. */
  parcel: [number, number][] | null
  /** The next clicks on the terrain add corners to the parcel. */
  drawing: boolean
  /** Moving corners: a click picks the nearest corner, the next one puts it there. */
  reshaping: boolean
  corner: number | null
  /** The building envelope of the last site analysis, local x and z, and the height it may rise to. */
  envelope: [number, number][] | null
  maxHeight: number
  set: (s: Partial<Omit<EngineeringState, 'set'>>) => void
}

export const useEngineering = create<EngineeringState>((set) => ({
  open: false,
  cx: '0',
  cz: '0',
  size: '200',
  picking: false,
  terrain: null,
  showContours: true,
  imported: null,
  showImported: true,
  earthwork: null,
  showEarthwork: true,
  parcel: null,
  drawing: false,
  reshaping: false,
  corner: null,
  envelope: null,
  maxHeight: 12,
  set,
}))

export function areaOf(s: Pick<EngineeringState, 'cx' | 'cz' | 'size'>): Area {
  const h = Math.max(1, Number(s.size) || 200) / 2
  const [x, z] = [Number(s.cx) || 0, Number(s.cz) || 0]
  return { minX: x - h, maxX: x + h, minZ: z - h, maxZ: z + h }
}

/** Cut, no change, fill. */
export const CUT_FILL_COLORS = ['#dc2626', '#f5f5f4', '#2563eb'] as const
const CUT_FILL_RGB = CUT_FILL_COLORS.map((c) => [1, 3, 5].map((i) => (parseInt(c.slice(i, i + 2), 16) / 255)))

/** The cut/fill map as a coloured mesh on the higher of ground and design, so that neither hides it;
 * full colour at ±`range` metres. */
export function differenceMesh(m: DifferenceMap, range: number, lift: number) {
  const at = new Int32Array(m.dz.length).fill(-1)
  const positions: number[] = []
  const colors: number[] = []
  m.dz.forEach((dz, i) => {
    const h = m.design[i]
    if (dz == null || h == null) return
    at[i] = positions.length / 3
    const [column, row] = [i % m.columns, Math.floor(i / m.columns)]
    positions.push(m.west + (column + 0.5) * m.cell, h - Math.min(dz, 0) + lift, -(m.north - (row + 0.5) * m.cell))
    const t = Math.min(1, Math.abs(dz) / (range || 1))
    const end = CUT_FILL_RGB[dz < 0 ? 0 : 2]
    for (let k = 0; k < 3; k++) colors.push((CUT_FILL_RGB[1][k] + t * (end[k] - CUT_FILL_RGB[1][k])) ** 2.2) // linear, as three.js wants
  })
  const indices: number[] = []
  for (let r = 1; r < m.rows; r++)
    for (let c = 1; c < m.columns; c++) {
      const i = r * m.columns + c
      const [a, b, d, e] = [at[i - m.columns - 1], at[i - m.columns], at[i - 1], at[i]]
      if (a >= 0 && d >= 0 && e >= 0) indices.push(a, d, e)
      if (a >= 0 && e >= 0 && b >= 0) indices.push(a, e, b)
    }
  return { positions: new Float32Array(positions), colors: new Float32Array(colors), indices: new Uint32Array(indices) }
}

/** Contour lines as line-segment vertices [x, height, z], raised by `lift` metres. */
export function contourSegments(contours: TerrainReport['contours'], index: boolean, lift: number): Float32Array {
  const lines = contours.filter((c) => c.index === index)
  const out = new Float32Array(lines.reduce((n, c) => n + Math.max(0, c.coords.length - 1) * 6, 0))
  let k = 0
  for (const c of lines)
    for (let i = 1; i < c.coords.length; i++)
      for (const [x, z] of [c.coords[i - 1], c.coords[i]]) {
        out[k++] = x
        out[k++] = c.z + lift
        out[k++] = z
      }
  return out
}

/** Local x, z (z south) <-> easting, northing for the engineering crates. */
export const toEN = (r: [number, number][]): [number, number][] => r.map(([x, z]) => [x, -z])
export const fromEN = (r: [number, number][]): [number, number][] => r.map(([e, n]) => [e, -n])

/** Line segments around a ring at height y, closing it unless its last corner repeats the first. */
export function ringSegments(ring: [number, number][], y: number): Float32Array {
  const pts = ring.length > 1 && ring[0][0] === ring[ring.length - 1][0] && ring[0][1] === ring[ring.length - 1][1] ? ring.slice(0, -1) : ring
  const out: number[] = []
  for (let i = 0; i < pts.length; i++) {
    const [a, b] = [pts[i], pts[(i + 1) % pts.length]]
    if (pts.length < 3 && i === pts.length - 1) break
    out.push(a[0], y, a[1], b[0], y, b[1])
  }
  return new Float32Array(out)
}

/** The parcel after a click while reshaping: the first click picks the nearest corner, the second moves it. */
export function reshapeClick(parcel: [number, number][], corner: number | null, at: [number, number]): { parcel: [number, number][]; corner: number | null } {
  if (corner == null) {
    let best = 0
    parcel.forEach((p, i) => {
      if (Math.hypot(p[0] - at[0], p[1] - at[1]) < Math.hypot(parcel[best][0] - at[0], parcel[best][1] - at[1])) best = i
    })
    return { parcel, corner: parcel.length ? best : null }
  }
  return { parcel: parcel.map((p, i) => (i === corner ? at : p)), corner: null }
}
