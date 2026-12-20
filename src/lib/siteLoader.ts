import { LIVE_CELL_METERS, LIVE_RADIUS, type SitePreset } from '../config/sites'
import { buildSiteData, estimateRotation, fetchOsm, type SiteData, type SiteMeta } from './osm'

const cache = new Map<string, SiteData>()

function isSiteData(x: unknown): x is SiteData {
  const s = x as SiteData
  return !!s && Array.isArray(s.buildings) && Array.isArray(s.roads) && typeof s.lat === 'number'
}

/** Baked site from /public/sites (offline). */
export async function loadPresetSite(preset: SitePreset): Promise<SiteData> {
  const hit = cache.get(preset.id)
  if (hit) return hit
  const res = await fetch(preset.file)
  if (!res.ok) throw new Error(`${preset.area} isn’t downloaded yet. Run: npm run site:fetch -- --id ${preset.id}`)
  const data = await res.json().catch(() => null)
  if (!isSiteData(data)) throw new Error(`${preset.file} isn’t a valid site file`)
  const site = { ...data, tilesets: preset.tilesets ?? data.tilesets }
  cache.set(preset.id, site)
  return site
}

/** Exhibitor's own plot, fetched live from OpenStreetMap (needs internet). */
export async function loadLiveSite(meta: Omit<SiteMeta, 'rotation' | 'cellMeters'> & Partial<SiteMeta>): Promise<SiteData> {
  const key = `${meta.lat.toFixed(5)},${meta.lon.toFixed(5)}`
  const hit = cache.get(key)
  if (hit) return { ...hit, label: meta.label, area: meta.area }
  const raw = await fetchOsm(meta.lat, meta.lon, LIVE_RADIUS)
  const rotation = meta.rotation ?? estimateRotation(raw, meta.lat, meta.lon)
  const site = buildSiteData(raw, { cellMeters: LIVE_CELL_METERS, ...meta, rotation }, LIVE_RADIUS)
  if (!site.buildings.length && !site.roads.length) throw new Error('No map data around that point. Try a location closer to the city.')
  cache.set(key, site)
  return site
}
