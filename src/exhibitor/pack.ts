import type { Branding } from '../config/branding'
import type { UnitStatus } from '../lib/inventory'
import type { RoomKind } from '../lib/plans'
import type { BuildingType, ProjectFile } from '../lib/types'

/**
 * An exhibitor pack: everything the booth team collects from one exhibitor, in one file.
 * Prepared on any laptop in the office, then imported on the booth kiosk (works offline).
 *
 * pack.json + assets/<id> files inside a zip with the .mpb extension.
 */

export const PACK_FORMAT = 'mpb-exhibitor-pack'
export const PACK_VERSION = 1

/** One row of the exhibitor's price list (any field left out keeps the generated value). */
export interface UnitRow {
  /** Building name as shown in the app (or its id). */
  building: string
  /** Unit number, e.g. 1203 or A2. */
  unit: string
  bedrooms?: number
  bathrooms?: number
  area?: number
  outdoor?: number
  price?: number
  status?: UnitStatus
  /** Free text, e.g. "Sea view". */
  view?: string
}

/** A room traced over the architect's plan (metres, facade at the top). */
export interface TracedRoom {
  kind: RoomKind
  label?: string
  u: number
  v: number
  w: number
  d: number
}

export interface TracedPlan {
  w: number
  d: number
  rooms: TracedRoom[]
}

export type ModelTarget = { kind: 'building'; id: string; name: string } | { kind: 'type'; type: BuildingType }

/** An architect's 3D model placed in the master plan. */
export interface ModelRef {
  asset: string
  target: ModelTarget
  /** 'plot': scaled to sit inside the plot; 'metres': model units are metres (real size). */
  fit: 'plot' | 'metres'
  /** Extra scale on top of the fit, rotation (radians) and height offset (scene units). */
  scale: number
  rot: number
  y: number
}

export interface AssetMeta {
  name: string
  type: string
  size: number
}

export interface ExhibitorPack {
  format: typeof PACK_FORMAT
  version: typeof PACK_VERSION
  id: string
  /** Display name of the pack (usually the project). */
  name: string
  createdAt: string
  updatedAt: string
  brand: Partial<Omit<Branding, 'logo'>>
  logoAsset?: string
  /** Master plan and site; absent = keep the plan already on the screen. */
  layout?: ProjectFile
  units: UnitRow[]
  /** Architect's floor plan images, keyed by layout ("tower:2br", "villa:villa4:1"). */
  planImages: Record<string, string>
  /** Plans traced over those images, keyed by layout ("tower:2br"). */
  tracedPlans: Record<string, TracedPlan>
  models: ModelRef[]
  assets: Record<string, AssetMeta>
}

export function emptyPack(name: string): ExhibitorPack {
  const now = new Date().toISOString()
  return {
    format: PACK_FORMAT,
    version: PACK_VERSION,
    id: crypto.randomUUID(),
    name,
    createdAt: now,
    updatedAt: now,
    brand: {},
    units: [],
    planImages: {},
    tracedPlans: {},
    models: [],
    assets: {},
  }
}

/** Light structural check for imported packs (they come from files). */
export function isPack(x: unknown): x is ExhibitorPack {
  const p = x as ExhibitorPack
  return !!p && p.format === PACK_FORMAT && typeof p.id === 'string' && typeof p.name === 'string' && Array.isArray(p.units) && Array.isArray(p.models) && typeof p.assets === 'object'
}

/** Layout key for plans: building style + home layout (+ villa level). */
export const layoutKey = (style: string, kind: string, level?: number) => (level === undefined ? `${style}:${kind}` : `${style}:${kind}:${level}`)
