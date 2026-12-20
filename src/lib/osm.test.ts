import { describe, expect, it } from 'vitest'
import { buildSiteData, estimateRotation, parseLatLon } from './osm'

// Synthetic OSM-shaped data around a point: a street grid rotated 12°, houses, a road through the plot.
const lat0 = 24.834
const lon0 = 46.68
const rot = (12 * Math.PI) / 180
const mLat = 110574
const mLon = 111320 * Math.cos((lat0 * Math.PI) / 180)
const ll = (x: number, z: number) => {
  const ex = x * Math.cos(rot) - z * Math.sin(rot)
  const ez = x * Math.sin(rot) + z * Math.cos(rot)
  return { lat: lat0 - ez / mLat, lon: lon0 + ex / mLon }
}
function fixture() {
  const elements: unknown[] = []
  let id = 1
  const way = (tags: Record<string, string>, pts: [number, number][]) => elements.push({ type: 'way', id: id++, tags, geometry: pts.map(([x, z]) => ll(x, z)) })
  for (let k = -964; k <= 1076; k += 120) {
    way({ highway: 'residential' }, [[k, -1100], [k, 1100]])
    way({ highway: 'residential' }, [[-1100, k], [1100, k]])
  }
  way({ highway: 'tertiary' }, [[-1100, 0], [1100, 0]])
  for (let x = -400; x < 400; x += 40) for (let z = -400; z < 400; z += 40) way({ building: 'house' }, [[x, z], [x + 16, z], [x + 16, z + 20], [x, z + 20], [x, z]])
  elements.push({ type: 'node', id: id++, ...ll(300, 200), tags: { amenity: 'school', name: 'Test School', 'name:ar': 'مدرسة' } })
  elements.push({ type: 'node', id: id++, ...ll(20, 10), tags: { shop: 'mall', name: 'Inside Plot Mall' } })
  return { elements }
}

describe('OpenStreetMap site model', () => {
  const raw = fixture()

  it('aligns the grid with the local streets', () => {
    expect(estimateRotation(raw, lat0, lon0)).toBe(12)
  })

  it('clears the plot and clips roads at its edge', () => {
    const site = buildSiteData(raw, { id: 't', label: 't', area: 't', lat: lat0, lon: lon0, rotation: 12, cellMeters: 10 }, 1000)
    expect(site.buildings.length).toBeGreaterThan(100)
    expect(site.buildings.some((b) => b.pts.every(([x, z]) => Math.abs(x) < 95 && Math.abs(z) < 95))).toBe(false)
    expect(site.roads.some((r) => r.pts.some(([x, z]) => Math.abs(x) < 90 && Math.abs(z) < 90))).toBe(false)
  })

  it('lists named landmarks outside the plot, with Arabic names', () => {
    const site = buildSiteData(raw, { id: 't', label: 't', area: 't', lat: lat0, lon: lon0, rotation: 12, cellMeters: 10 }, 1000)
    expect(site.pois.map((p) => p.name)).toEqual(['Test School'])
    expect(site.pois[0].nameAr).toBe('مدرسة')
  })

  it('reads coordinates from text and map links', () => {
    expect(parseLatLon('24.83, 46.68')).toEqual([24.83, 46.68])
    expect(parseLatLon('https://www.google.com/maps/place/x/@24.8341,46.6802,17z')).toEqual([24.8341, 46.6802])
    expect(parseLatLon('https://www.openstreetmap.org/#map=17/24.83410/46.68020')).toEqual([24.8341, 46.6802])
    expect(parseLatLon('Al Narjis')).toBeNull()
  })
})
