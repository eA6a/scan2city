import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { checkpoint_report_json, decode_mpt_tile, ScanModel, earthwork_json, import_report_json, initSync, terrain_export, terrain_report_json, traverse_report_json } from '../wasm/pkg/master_plan_wasm.js'
import type { MptTileset } from '../mpt/tileset'
import { parseAngle, parseCheckpoints, parseTraverse } from './client'
import { eachTile, finestTiles, groundHeight, growToPoints, loadGround, projectedToLocal, thinToGrid, trianglesArea, type Area } from './ground'
import { contourSegments, differenceMesh } from './store'
import type { BuildingsReport, CheckpointReport, EarthworkReport, ImportReport, TerrainReport, TraverseReport } from './types'

initSync({ module: readFileSync('src/wasm/pkg/master_plan_wasm_bg.wasm') })

const landxml = (json: string) => new TextDecoder().decode(terrain_export(json).bytes)

describe('engineering helpers', () => {
  it('thins to a grid keeping the lowest point per cell', () => {
    const flat = [0, 0, 5, 0.1, 0.1, 1, 10, 10, 3, 10.1, 10.1, 7]
    const pts = thinToGrid(flat, 2)
    expect(pts.map((p) => p[2]).sort()).toEqual([1, 3])
  })

  it('parses checkpoint CSV, skipping headers', () => {
    expect(parseCheckpoints('id,x,y,z\nA,1,2,3\n\nB;4;5;6.5')).toEqual([
      { id: 'A', x: 1, y: 2, z: 3 },
      { id: 'B', x: 4, y: 5, z: 6.5 },
    ])
  })

  it('rejects a malformed line instead of dropping it', () => {
    expect(() => parseCheckpoints('A,1,2,3\nB,,5,6')).toThrow('line 2')
  })

  it('reads decimal and d-m-s angles', () => {
    expect(parseAngle('90.25')).toBe(90.25)
    expect(parseAngle('90-15-00')).toBe(90.25)
    expect(parseAngle('90°15\'00"')).toBe(90.25)
    expect(parseAngle('90-75-00')).toBeNaN()
    expect(parseAngle('')).toBeNaN()
  })

  it('converts projected checkpoints to the local frame', () => {
    expect(projectedToLocal([1000, 2000, -8], { id: 'A', x: 1010, y: 1980, z: 2 })).toEqual({ id: 'A', x: 10, y: 20, z: 10 })
  })

  it('grows the area only to points over the tileset', () => {
    const bounds = { min: [-100, 0, -100] as [number, number, number], max: [100, 1, 100] as [number, number, number] }
    expect(growToPoints({ minX: 0, minZ: 0, maxX: 10, maxZ: 10 }, [{ x: 50, y: 5 }, { x: 1e6, y: 5 }], bounds)).toEqual({ minX: 0, minZ: 0, maxX: 55, maxZ: 10 })
  })

  it('turns contours into line segments', () => {
    const contours = [{ z: 5, index: true, coords: [[0, 1], [2, 3], [4, 5]] as [number, number][] }, { z: 6, index: false, coords: [[0, 0], [1, 1]] as [number, number][] }]
    expect([...contourSegments(contours, true, 1)]).toEqual([0, 6, 1, 2, 6, 3, 2, 6, 3, 4, 6, 5])
  })

  it('calculates cut and fill and draws the map', () => {
    // a level 20 m platform on ground rising 1 in 10: 100 m³ each way
    const ground = [-20, 20].flatMap((x) => [-20, 20].map((z) => [x, z, 5 + 0.1 * x]))
    const positions = new Float32Array([-10, 5, 10, 10, 5, 10, 10, 5, -10, -10, 5, -10])
    const indices = new Uint32Array([0, 1, 2, 0, 2, 3])
    expect(trianglesArea(positions, indices, 5)).toEqual({ minX: -15, minZ: -15, maxX: 15, maxZ: 15 })
    const r = JSON.parse(earthwork_json(JSON.stringify({ ground, positions: [...positions], indices: [...indices], cell: 1 }))) as EarthworkReport
    expect(r.cut).toBeCloseTo(100, 4)
    expect(r.fill).toBeCloseTo(100, 4)
    const m = differenceMesh(r.map, 1, 0.5)
    expect(m.positions.length).toBe(400 * 3)
    expect(m.indices.length).toBe(19 * 19 * 6)
    expect([...m.positions.slice(0, 3)]).toEqual([-9.5, 5.5, -9.5])
    // in the cut the map follows the ground: 5 + 0.1 x
    expect(m.positions[19 * 3 + 1]).toBeCloseTo(5 + 0.95 + 0.5, 4)
    // west is fill (blue), east is cut (red)
    expect(m.colors[2]).toBeGreaterThan(m.colors[0])
    expect(m.colors[19 * 3]).toBeGreaterThan(m.colors[19 * 3 + 2])
  })

  it('adjusts a traverse through WASM', () => {
    const stations = parseTraverse('id,angle,dist\nA,90-00-00,100.3\nB,90,50\nC,90,100\nD,90,50')
    const r = JSON.parse(traverse_report_json(JSON.stringify({ easting: 0, northing: 0, azimuth: 90, stations, transit: false }))) as TraverseReport
    expect(r.linear_misclosure).toBeCloseTo(0.3, 6)
    expect(r.precision).toBeCloseTo(1001, 3)
    expect(r.passes).toBe(false)
  })

  it('picks only the finest tiles over an area', () => {
    const leaf = (x: number, c: string) => ({ bounds: { min: [x, 0, 0] as [number, number, number], max: [x + 10, 1, 10] as [number, number, number] }, error: 0, content: c })
    const root = { bounds: { min: [0, 0, 0] as [number, number, number], max: [20, 1, 10] as [number, number, number] }, error: 5, content: 'root', refine: 'replace' as const, children: [leaf(0, 'a'), leaf(10, 'b')] }
    expect(finestTiles(root, { minX: 1, minZ: 1, maxX: 5, maxZ: 5 })).toEqual(['a'])
  })
})

const scene = 'waikato-2024-scene'
describe.skipIf(!existsSync(join(scene, 'tileset.json')))('engineering on Waikato 2024 LiDAR', () => {
  const loadTileset = () => JSON.parse(readFileSync(join(scene, 'tileset.json'), 'utf8')) as MptTileset
  const fetchTile = async (c: string) => new Uint8Array(readFileSync(join(scene, c)))
  const area: Area = { minX: -100, minZ: -100, maxX: 100, maxZ: 100 }

  it('builds a terrain report from real ground points', async () => {
    const ts = loadTileset()
    const g = await loadGround(ts, area, fetchTile, decode_mpt_tile, 50_000)
    expect(g.groundPoints).toBeGreaterThan(1000)
    const r = JSON.parse(terrain_report_json(JSON.stringify({ points: g.points, contour_interval: 1 }))) as TerrainReport
    // a 200 m square, covered by the TIN of its points
    expect(r.area_2d).toBeGreaterThan(0.95 * 200 * 200)
    expect(r.area_2d).toBeLessThanOrEqual(200 * 200 + 1e-6)
    expect(r.area_3d).toBeGreaterThanOrEqual(r.area_2d)
    expect(r.volume_above_datum).toBeGreaterThan(0)
    expect(r.contours.length).toBeGreaterThan(0)
    for (const c of r.contours) expect(c.z).toBeGreaterThanOrEqual(r.z_min)
    console.log(`ground ${g.groundPoints} pts in ${g.tiles} tiles, used ${g.points.length}; z ${r.z_min.toFixed(2)}..${r.z_max.toFixed(2)}; vol ${r.volume_above_datum.toFixed(0)} m3; ${r.contours.length} contours`)
  }, 120_000)

  it('exports the surface in the tileset CRS', async () => {
    const ts = loadTileset()
    const g = await loadGround(ts, area, fetchTile, decode_mpt_tile, 2_000)
    const text = landxml(JSON.stringify({ points: g.points, format: 'landxml', name: ts.name, projected: ts.crs.projected, contour_interval: 0 }))
    const [n, e] = text.match(/<P id="1">([\d.]+) ([\d.]+)/)!.slice(1).map(Number)
    const [e0, n0] = ts.crs.projected!.origin
    expect(Math.abs(e - e0)).toBeLessThanOrEqual(100)
    expect(Math.abs(n - n0)).toBeLessThanOrEqual(100)
    expect(text).toContain('epsgCode="2193"')
  }, 120_000)

  it('reads its own export back in place', async () => {
    const ts = loadTileset()
    const g = await loadGround(ts, area, fetchTile, decode_mpt_tile, 2_000)
    const projected = ts.crs.projected
    const text = landxml(JSON.stringify({ points: g.points, format: 'landxml', name: ts.name, projected, contour_interval: 0 }))
    const ground = (await groundHeight(ts, 0, 0, fetchTile, decode_mpt_tile))!
    const { min, max } = ts.root.bounds
    const r = JSON.parse(import_report_json(new TextEncoder().encode(text), JSON.stringify({ projected, bounds: [min[0], min[2], max[0], max[2]], centre: [0, 0], ground }))) as ImportReport
    expect(r.placement).toBe('crs')
    const heights = g.points.map((p) => p[2])
    expect(r.local_min[1]).toBeCloseTo(Math.min(...heights), 2)
    expect(r.local_max[1]).toBeCloseTo(Math.max(...heights), 2)
    expect(ground).toBeGreaterThan(Math.min(...heights) - 1)
    expect(ground).toBeLessThan(Math.max(...heights) + 1)
  }, 120_000)

  it('measures and exports the scanned buildings', async () => {
    const ts = loadTileset()
    const m = new ScanModel(area.minX, area.minZ, area.maxX, area.maxZ)
    await eachTile(ts, area, fetchTile, (b) => m.add_tile(b))
    const r = JSON.parse(m.report_json()) as BuildingsReport
    expect(r.buildings.length).toBeGreaterThan(0)
    expect(r.scan!.median).toBeLessThan(0.1)
    const options = JSON.stringify({ name: ts.name, projected: ts.crs.projected, ground: [], thickness: 0.2 })
    const f = m.export(options, 'cityjson')
    const city = JSON.parse(new TextDecoder().decode(f.bytes))
    expect(f.extension).toBe('city.json')
    expect(Object.keys(city.CityObjects)).toHaveLength(r.buildings.length)
    // the model stays usable for the next format
    expect(new TextDecoder().decode(m.export(options, 'ifc').bytes)).toContain('=IFCBUILDING(')
    m.free()
  }, 120_000)

  it('ground points checked against themselves have zero error', async () => {
    const ts = loadTileset()
    const g = await loadGround(ts, area, fetchTile, decode_mpt_tile, 20_000)
    const cps = g.points.filter((_, i) => i % 500 === 0).map((p, i) => ({ id: `cp${i}`, x: p[0], y: p[1], z: p[2] }))
    const r = JSON.parse(checkpoint_report_json(JSON.stringify({ surface: g.points, checkpoints: cps, tolerance: 0.1 }))) as CheckpointReport
    expect(r.used).toBe(cps.length)
    expect(r.rmse_z).toBeLessThan(1e-6)
    expect(r.passes).toBe(true)
  }, 120_000)
})
