/**
 * The site's building footprints (`buildings.geojson` next to the LoD2 tiles), loaded once and shared:
 * search by id, the selection highlight and the annotation panel all read this index.
 */
import type { Feature, Geometry } from '../map/ValidationPanel'
import { PREVIEW_LOD2 } from '../scene/preview'

let index: Promise<Map<string, Feature>> | null = null

export function loadBuildings(): Promise<Map<string, Feature>> {
  if (!PREVIEW_LOD2) return Promise.resolve(new Map())
  index ??= fetch(new URL('../buildings.geojson', new URL(PREVIEW_LOD2, location.href)).href)
    .then((r) => (r.ok ? r.json() : { features: [] }))
    .then((fc: { features: Feature[] }) => new Map(fc.features.map((f) => [String(f.properties.id), f])))
    .catch(() => new Map())
  return index
}

let parts: Promise<Map<string, Feature[]>> | null = null

/** Roof planes of the buildings no simple roof fits (`building_parts.geojson`; older sites have none), by building id. */
export function loadParts(): Promise<Map<string, Feature[]>> {
  if (!PREVIEW_LOD2) return Promise.resolve(new Map())
  parts ??= fetch(new URL('../building_parts.geojson', new URL(PREVIEW_LOD2, location.href)).href)
    .then((r) => (r.ok ? r.json() : { features: [] }))
    .then((fc: { features: Feature[] }) => {
      const by = new Map<string, Feature[]>()
      for (const f of fc.features) {
        const id = String(f.properties.id)
        by.set(id, [...(by.get(id) ?? []), f])
      }
      return by
    })
    .catch(() => new Map())
  return parts
}

/** centre of the outer ring's bounding box (lon, lat) */
export function centreOf(g: Geometry): [number, number] {
  const ring = (g.type === 'Polygon' ? g.coordinates[0] : (g.coordinates as number[][][][])[0][0]) as number[][]
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity]
  for (const [x, y] of ring) [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)]
  return [(x0 + x1) / 2, (y0 + y1) / 2]
}
