import type { ExhibitorPack, TracedPlan, UnitRow } from './pack'

/**
 * The active exhibitor pack, unpacked for the rest of the app (plain module state, no React):
 * inventory overrides, traced plans and object URLs for images and models.
 */
export const runtime = {
  /** Bumped whenever a pack is applied, so cached inventories rebuild. */
  version: 0,
  pack: null as ExhibitorPack | null,
  units: new Map<string, UnitRow>(),
  traced: new Map<string, TracedPlan>(),
  /** layout key -> object URL of the architect's plan image. */
  planImages: new Map<string, string>(),
  /** asset id -> object URL (3D models, logo). */
  assetUrls: new Map<string, string>(),
}

const norm = (s: string) => s.trim().toLowerCase()
export const unitKey = (building: string, unit: string) => `${norm(building)}|${norm(unit)}`

/** Price-list row for a unit, matched by building name or id. */
export function unitOverride(b: { id: string; name: string }, code: string): UnitRow | undefined {
  if (!runtime.units.size) return undefined
  return runtime.units.get(unitKey(b.name, code)) ?? runtime.units.get(unitKey(b.id, code))
}

export function setRuntimeUnits(rows: UnitRow[]) {
  runtime.units = new Map(rows.map((r) => [unitKey(r.building, r.unit), r]))
  runtime.version++
}

export function setRuntimeTraced(traced: Record<string, TracedPlan>) {
  runtime.traced = new Map(Object.entries(traced))
  runtime.version++
}
