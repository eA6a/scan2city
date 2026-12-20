// Manual LoD2 labels from the map view's annotation panel (dev and preview server).
//   GET  /api/gis/labels?site=<slug>  -> public/gis/<slug>/labels.geojson (empty collection if none)
//   POST /api/gis/labels?site=<slug>  body: GeoJSON FeatureCollection -> written there
// Scored with `mpt validate --buildings buildings.geojson --labels labels.geojson`.
import { existsSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const GIS = resolve(import.meta.dirname, '..', 'public', 'gis')
const MAX = 32 << 20

function send(res, code, body) {
  res.statusCode = code
  res.setHeader('content-type', 'application/json')
  res.end(JSON.stringify(body))
}

/** The labels file of an existing site, or null for a bad slug. */
export function labelsPath(site) {
  if (typeof site !== 'string' || !/^[a-z0-9][a-z0-9_-]{0,63}$/i.test(site)) return null
  const dir = join(GIS, site)
  return existsSync(dir) ? join(dir, 'labels.geojson') : null
}

/** Keep only what the scorer reads: a polygon footprint, an id and the label fields. */
export function cleanLabels(fc) {
  if (!fc || fc.type !== 'FeatureCollection' || !Array.isArray(fc.features)) throw new Error('expected a FeatureCollection')
  const keep = ['id', 'roof:shape', 'roof:direction', 'roof:height', 'roof:angle', 'height', 'min_height', 'footprint_wrong', 'not_building', 'note', 'labelled_at']
  const features = fc.features.map((f, i) => {
    const g = f?.geometry
    if (!g || (g.type !== 'Polygon' && g.type !== 'MultiPolygon') || !Array.isArray(g.coordinates)) throw new Error(`feature ${i}: polygon geometry needed`)
    const p = f.properties ?? {}
    if (p.id === undefined || p.id === null) throw new Error(`feature ${i}: properties.id needed`)
    const properties = {}
    for (const k of keep) if (p[k] !== undefined && p[k] !== null && p[k] !== '') properties[k] = p[k]
    return { type: 'Feature', geometry: { type: g.type, coordinates: g.coordinates }, properties }
  })
  return { type: 'FeatureCollection', features }
}

export function createLabelsService() {
  return (req, res, next) => {
    const u = new URL(req.url ?? '/', 'http://x')
    if (u.pathname !== '/api/gis/labels') return next()
    const file = labelsPath(u.searchParams.get('site'))
    if (!file) return send(res, 400, { error: 'unknown site' })
    if (req.method === 'GET') {
      return send(res, 200, existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : { type: 'FeatureCollection', features: [] })
    }
    if (req.method !== 'POST') return send(res, 405, { error: 'GET or POST' })
    const chunks = []
    let size = 0
    req.on('data', (c) => {
      size += c.length
      if (size > MAX) req.destroy()
      else chunks.push(c)
    })
    req.on('end', () => {
      try {
        const fc = cleanLabels(JSON.parse(Buffer.concat(chunks).toString('utf8')))
        writeFileSync(file + '.tmp', JSON.stringify(fc))
        renameSync(file + '.tmp', file)
        send(res, 200, { saved: fc.features.length })
      } catch (e) {
        send(res, 400, { error: String(e.message ?? e) })
      }
    })
  }
}
