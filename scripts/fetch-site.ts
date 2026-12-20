/**
 * Bakes a real-world site from OpenStreetMap into public/sites/<id>.json so the booth runs offline.
 *
 *   npm run site:fetch -- --id narjis --lat 24.834 --lon 46.680 --area "Al Narjis, North Riyadh" --find-vacant
 *   npm run site:fetch -- --id narjis --from-file ./narjis-osm.json --lat 24.834 --lon 46.680 --area "..."
 *
 * --find-vacant  moves the plot to the emptiest 200 m square nearby (per OSM) — for showcase sites.
 *                Leave it off for an exhibitor's exact plot.
 * --rotation N   grid rotation in degrees; default: auto-aligned to the local streets.
 * --from-file    use a saved Overpass / OSM API JSON response instead of downloading.
 *
 * Map data © OpenStreetMap contributors (ODbL). Keep the attribution visible wherever it's shown.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { buildSiteData, estimateRotation, fetchOsm, findVacantCentre } from '../src/lib/osm.ts'

const args = process.argv.slice(2)
const opt = (name: string) => {
  const i = args.indexOf(`--${name}`)
  return i >= 0 ? args[i + 1] : undefined
}
const flag = (name: string) => args.includes(`--${name}`)

const id = opt('id')
const lat = Number(opt('lat'))
const lon = Number(opt('lon'))
if (!id || !/^[a-z0-9-]+$/.test(id) || !Number.isFinite(lat) || !Number.isFinite(lon)) {
  console.error('Usage: npm run site:fetch -- --id <slug> --lat <lat> --lon <lon> [--area "Name"] [--label "Name"] [--radius 1100] [--cell 10] [--rotation auto|deg] [--find-vacant] [--from-file raw.json]')
  process.exit(1)
}
const area = opt('area') ?? `${lat.toFixed(4)}, ${lon.toFixed(4)}`
const label = opt('label') ?? area
const radius = Number(opt('radius') ?? 1100)
const cellMeters = Number(opt('cell') ?? 10)

const fromFile = opt('from-file')
console.log(fromFile ? `Reading ${fromFile}…` : `Downloading OpenStreetMap data around ${lat}, ${lon} (r=${radius + 400} m)…`)
const raw = fromFile ? JSON.parse(readFileSync(fromFile, 'utf8')) : await fetchOsm(lat, lon, radius + 400)

const rotArg = opt('rotation')
let rotation = rotArg && rotArg !== 'auto' ? Number(rotArg) : estimateRotation(raw, lat, lon)
let centre: [number, number] = [lat, lon]
if (flag('find-vacant')) {
  centre = findVacantCentre(raw, lat, lon, { rotation, cellMeters })
  if (!rotArg || rotArg === 'auto') rotation = estimateRotation(raw, centre[0], centre[1])
  console.log(`Vacant plot found at ${centre[0].toFixed(6)}, ${centre[1].toFixed(6)}`)
}

const site = buildSiteData(raw, { id, label, area, lat: centre[0], lon: centre[1], rotation, cellMeters }, radius)
const here = dirname(fileURLToPath(import.meta.url))
const out = resolve(here, '../public/sites', `${id}.json`)
mkdirSync(dirname(out), { recursive: true })
writeFileSync(out, JSON.stringify(site))
console.log(
  `Wrote ${out}\n  ${site.buildings.length} buildings, ${site.roads.length} road pieces, ${site.greens.length} green areas, ${site.pois.length} landmarks, rotation ${rotation}°`,
)
console.log(`  Landmarks: ${site.pois.map((p) => `${p.name} (${p.d} m)`).join(', ') || 'none named nearby'}`)
console.log(`  Update src/config/sites.ts with lat ${site.lat.toFixed(6)}, lon ${site.lon.toFixed(6)}, rotation ${rotation} if they changed.`)
