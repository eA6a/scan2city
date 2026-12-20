/**
 * URL flags of the tileset preview (`/?tileset=/tiles/x/tileset.json`):
 * - `tileset` (repeatable): MPT3D tilesets to stream; without one (and without `demo`) the main view
 *   streams DEFAULT_TILESET, the Port Waikato LiDAR scene
 * - `sse=4`: pixels of error allowed before refining (default 16)
 * - `camera=orbit`: the showcase rig instead of the city-builder camera
 * - `demo=1`: the sample compound; alone it shows only the compound, with `tileset` both
 *   (the compound sits on its own flat ground, not on the streamed terrain)
 * - `credit=...`: data credit shown in the corner
 * - `gis=/gis/<slug>/` (repeatable): GIS layers from `mpt extract`, laid over the first tileset
 */
const params = new URLSearchParams(typeof location === 'undefined' ? '' : location.search)
/** Port Waikato, NZ: LINZ LiDAR reconstructed by `mpt lidar` (buildings, trees, terrain, aerial photo). */
export const DEFAULT_TILESET = `${import.meta.env.BASE_URL}tiles/port-waikato/tileset.json`
const DEMO_ONLY = params.get('demo') === '1' || params.get('finale') === '1'
const listed = params.getAll('tileset')
/**
 * `site=<slug>`: every layer of one site by convention: /tiles/<slug>/tileset.json,
 * /gis/<slug>/ (GIS layers), /gis/<slug>/mlt/metadata.json (LoD2 map). Without a tileset or demo
 * flag the workspace opens the default site, Port Waikato.
 */
const siteParam = params.get('site')
export const SITE: string | null = siteParam && /^[\w-]{1,64}$/.test(siteParam) ? siteParam : listed.length || DEMO_ONLY ? null : 'port-waikato'
const BASE = import.meta.env.BASE_URL
export const PREVIEW_TILESETS = listed.length || DEMO_ONLY ? listed : SITE && siteParam ? [`${BASE}tiles/${SITE}/tileset.json`] : [DEFAULT_TILESET]
const safe = (d: string | null): d is string => !!d && /^\/[\w\-./]+$/.test(d) && !d.includes('..')
/** GIS layer folders (`mpt extract` output) to draw over the first tileset. */
const listedGis = params.getAll('gis').filter(safe)
export const PREVIEW_GIS = listedGis.length ? listedGis : SITE ? [`${BASE}gis/${SITE}/`] : []
/** `lod2=/gis/<slug>/mlt/metadata.json`: the MapLibre map view with LoD2 buildings from MLT tiles. */
export const PREVIEW_LOD2 = [params.get('lod2')].filter(safe)[0] ?? (SITE ? `${BASE}gis/${SITE}/mlt/metadata.json` : null)
export const PREVIEW_SSE = Number(params.get('sse')) || undefined
export const PREVIEWING = PREVIEW_TILESETS.length > 0
export const CITY_CAMERA = PREVIEWING && params.get('camera') !== 'orbit'
export const SHOW_DEMO = !PREVIEWING || DEMO_ONLY
export const PREVIEW_CREDIT = params.get('credit') ?? 'LiDAR & aerial imagery: Toitū Te Whenua LINZ, CC BY 4.0'
/** `finale=1` (dev only): the flag roundabout and the driver shot used at the end of the promo video. */
export const FINALE = import.meta.env.DEV && params.get('finale') === '1'
