import type { SiteMeta } from './osm'

export type BuildingType = 'tower' | 'midrise' | 'villa' | 'amenity' | 'roundabout' | 'parking' | 'mosque' | 'mall' | 'school' | 'construction' | 'najdi' | 'townhouse' | 'souq' | 'office' | 'gate' | 'clubhouse' | 'clinic' | 'hotel' | 'sales' | 'expo'
export type Tool = BuildingType | 'road' | 'avenue' | 'green' | 'delete' | 'move'
export type Mode = 'editor' | 'showcase'
export type Status = 'available' | 'sold'

export interface Building {
  id: string
  type: BuildingType
  /** Min-corner cell of the footprint. */
  x: number
  z: number
  name: string
  /** Optional Arabic display name. */
  nameAr?: string
  status: Status
  /** Free placement: centre in grid units and rotation (radians). Absent = snapped to the grid. */
  fx?: number
  fz?: number
  rot?: number
}

export interface Layout {
  buildings: Building[]
  /** Editable square area in grid cells; absent in legacy in-memory layouts means GRID. */
  gridSize?: number
  /** Cell keys "x,z". */
  roads: string[]
  greens: string[]
  /** Free-form curved roads: control points in grid units (0..GRID), smoothed into a spline. */
  curves: Curve[]
}

export interface Curve {
  id: string
  pts: [number, number][]
}

export interface ProjectFile {
  version: 1
  name: string
  grid: number
  buildings: Building[]
  roads: [number, number][]
  greens: [number, number][]
  curves?: Curve[]
  /** Real-world site the plan sits on (absent = fictional demo site). */
  site?: SiteMeta
}

export interface Lead {
  id: string
  email: string
  name: string
  buildingName: string
  buildingType: string
  /** Residence the visitor chose in the building explorer, e.g. "1203 · 2 BR · 110 m²". */
  unit?: string
  project: string
  createdAt: string
}

export interface Offer {
  id: string
  ref: string
  company: string
  contact: string
  email: string
  phone: string
  project: string
  location: string
  packageId: string
  timeline: string
  notes: string
  residences: number
  buildings: number
  createdAt: string
  /** Small JPEG data URL of the plan at the time of the offer. */
  thumb: string
}
