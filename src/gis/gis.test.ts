import { describe, expect, it } from 'vitest'

import { buildGeometry, demSampler, densify, gisPlacement, toLocal, triangulate, type Crs, type GisSummary } from './gis'

const frame = (E: number, N: number, h: number, lat = -37.388, lon = 174.727, rotation = -1.05): Crs =>
  ({ origin: { lat, lon, h }, projected: { epsg: 2193, origin: [E, N, h] }, rotation }) as Crs

describe('gisPlacement', () => {
  it('offsets frames on the same projected grid (x east, z south)', () => {
    const p = gisPlacement(frame(1752879, 5860679, -6), frame(1752800, 5860700, -4))
    expect(p.offset).toEqual([79, -2, 21])
    expect(p.rotationY).toBe(0)
  })
  it('falls back to a tangent plane across grids and stays put with no anchor', () => {
    const a = frame(0, 0, 0, -37.388, 174.727, 0)
    const g = { ...frame(0, 0, 0, -37.388, 174.728, 0), projected: { epsg: 32760, origin: [0, 0, 0] } } as Crs
    const p = gisPlacement(g, a)
    expect(p.offset[0]).toBeCloseTo(88.5, 0) // 0.001° of longitude at 37.4° S
    expect(Math.abs(p.offset[2])).toBeLessThan(0.5)
    expect(gisPlacement(g, null)).toEqual({ offset: [0, 0, 0], rotationY: 0 })
  })
})

describe('toLocal', () => {
  it('uses source easting/northing when not georeferenced', () => {
    expect(toLocal(frame(100, 200, 0), false)([110, 190])).toEqual([10, 10])
  })
  it('puts the origin at zero and north at -z', () => {
    const f = frame(0, 0, 0, -37.388, 174.727, 0)
    const at = toLocal(f, true)
    const [x0, z0] = at([174.727, -37.388])
    expect(Math.abs(x0) + Math.abs(z0)).toBeLessThan(1e-6)
    const [, zn] = at([174.727, -37.387])
    expect(zn).toBeLessThan(-100)
  })
})

describe('demSampler', () => {
  // 2×2 cells of 10 m, west edge x=0, north edge z=0; values are absolute heights
  const meta = { file: 'dem.f32', cell_m: 10, width: 2, height: 2, local_x0: 0, local_z0: 0 }
  const data = new Float32Array([10, 20, 30, 40])
  const y = demSampler(meta, data, 5)
  it('hits cell centres exactly and interpolates between them', () => {
    expect(y(5, 5)).toBe(5) // 10 - h0
    expect(y(15, 15)).toBe(35)
    expect(y(10, 10)).toBe(20)
  })
  it('clamps outside the grid and degrades to 0 without data', () => {
    expect(y(-100, -100)).toBe(5)
    expect(demSampler(meta, null, 5)(5, 5)).toBe(0)
  })
})

describe('triangulate', () => {
  const square: [number, number][] = [
    [0, 0],
    [10, 0],
    [10, 10],
    [0, 10],
    [0, 0],
  ]
  const area = (t: number[]) => {
    let s = 0
    for (let i = 0; i < t.length; i += 6) s += Math.abs((t[i + 2] - t[i]) * (t[i + 5] - t[i + 1]) - (t[i + 4] - t[i]) * (t[i + 3] - t[i + 1])) / 2
    return s
  }
  it('covers the polygon minus its holes', () => {
    expect(area(triangulate([square]))).toBeCloseTo(100)
    const hole: [number, number][] = [
      [4, 4],
      [6, 4],
      [6, 6],
      [4, 6],
    ]
    expect(area(triangulate([square, hole]))).toBeCloseTo(96)
  })
  it('splits until no edge exceeds maxEdge', () => {
    const t = triangulate([square], 3)
    expect(area(t)).toBeCloseTo(100)
    for (let i = 0; i < t.length; i += 6) {
      const [ax, az, bx, bz, cx, cz] = t.slice(i, i + 6)
      expect(Math.max(Math.hypot(ax - bx, az - bz), Math.hypot(bx - cx, bz - cz), Math.hypot(cx - ax, cz - az))).toBeLessThanOrEqual(3)
    }
  })
})

describe('densify', () => {
  it('keeps the ends and spaces points by at most step', () => {
    const d = densify(
      [
        [0, 0],
        [10, 0],
      ],
      1.5,
    )
    expect(d[0]).toEqual([0, 0])
    expect(d.at(-1)).toEqual([10, 0])
    expect(d.length).toBe(8) // ceil(10 / 1.5) = 7 steps, plus the end point
    for (let i = 1; i < d.length; i++) expect(Math.hypot(d[i][0] - d[i - 1][0], d[i][1] - d[i - 1][1])).toBeLessThanOrEqual(1.5)
  })
})

describe('buildGeometry', () => {
  it('maps every fill vertex and line segment back to its feature', () => {
    const summary = { format: 'mpt-gis', name: 't', georeferenced: false, frame: frame(0, 0, 0), layers: {} } as unknown as GisSummary
    const poly = (x: number, props: object) => ({
      type: 'Feature',
      properties: props,
      geometry: {
        type: 'Polygon',
        coordinates: [
          [
            [x, 0],
            [x + 10, 0],
            [x + 10, 10],
            [x, 10],
            [x, 0],
          ],
        ],
      },
    })
    const g = buildGeometry(summary, null, {
      buildings: { type: 'FeatureCollection', features: [poly(0, { id: 1, ground_elev_m: 0, roof_top_elev_m: 6 }), poly(20, { id: 2, ground_elev_m: 0, roof_top_elev_m: 3 })] },
      road_centerlines: {
        type: 'FeatureCollection',
        features: [
          {
            type: 'Feature',
            properties: { id: 7 },
            geometry: {
              type: 'LineString',
              coordinates: [
                [0, 0],
                [0, 6],
              ],
            },
          },
        ],
      },
    } as never)
    const b = g.fills.buildings!
    expect(b.props.map((p) => p.id)).toEqual([1, 2])
    expect(b.fid.length).toBe(b.positions.length / 3)
    expect(new Set(b.fid)).toEqual(new Set([0, 1]))
    const c = g.centerlines!
    expect(c.segFid.length).toBe(c.positions.length / 6)
    expect(c.segFid.every((f) => f === 0)).toBe(true)
  })
})

describe('water', () => {
  // a pond over a DEM that falls 10 m to the east; frame height 0, so DEM values are scene heights
  const dem = { file: 'dem.f32', cell_m: 10, width: 2, height: 2, local_x0: 0, local_z0: 0 }
  const data = new Float32Array([20, 10, 20, 10])
  const pond = {
    type: 'FeatureCollection',
    features: [
      {
        type: 'Feature',
        properties: { id: 1, surface_elev_m: 12 },
        geometry: {
          type: 'Polygon',
          coordinates: [
            [
              [0, 0],
              [20, 0],
              [20, -20],
              [0, -20],
              [0, 0],
            ],
          ],
        },
      },
    ],
  }
  const heights = (format?: string) => {
    const summary = { format: 'mpt-gis', name: 't', georeferenced: false, frame: frame(0, 0, 0), dem: { ...dem, format }, layers: {} } as unknown as GisSummary
    const p = buildGeometry(summary, data, { water: pond } as never).fills.water!.positions
    const ys: number[] = []
    for (let i = 1; i < p.length; i += 3) ys.push(p[i])
    return ys
  }
  it('drapes on the DEM when it carries the water surface', () => {
    const ys = heights('float32; over water, the water surface')
    expect(Math.max(...ys) - Math.min(...ys)).toBeGreaterThan(5)
  })
  it('keeps one level per water body for older extracts', () => {
    for (const y of heights('float32')) expect(y).toBeCloseTo(12.15, 4)
  })
})
