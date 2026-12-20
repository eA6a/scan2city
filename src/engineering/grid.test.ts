import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { grid_factors_json, initSync, site_report_json } from '../wasm/pkg/master_plan_wasm.js'

initSync({ module: readFileSync('src/wasm/pkg/master_plan_wasm_bg.wasm') })

describe('grid_factors_json', () => {
  it('gives convergence and scale on a UTM grid and refuses unknown grids', () => {
    // central meridian of zone 33 at 48 N: no convergence, the scale is k0
    const on = JSON.parse(grid_factors_json(JSON.stringify({ epsg: 32633, easting: 500000, northing: 5316972 })))
    expect(Math.abs(on.convergence)).toBeLessThan(1e-9)
    expect(on.scale).toBeCloseTo(0.9996, 9)
    expect(on.lon).toBeCloseTo(15, 9)
    const east = JSON.parse(grid_factors_json(JSON.stringify({ epsg: 32633, easting: 600000, northing: 5340000 })))
    expect(east.convergence).toBeGreaterThan(0.9)
    expect(east.scale).toBeGreaterThan(0.9997)
    expect(() => grid_factors_json(JSON.stringify({ epsg: 3857, easting: 0, northing: 0 }))).toThrow()
  })
})

describe('site_report_json', () => {
  it('measures a lot, its envelope and its runoff', () => {
    const r = JSON.parse(site_report_json(JSON.stringify({ ring: [[0, 0], [30, 0], [30, 40], [0, 40]], front_edge: 0, front: 6, rear: 6, side: 3, runoff_coefficient: 0.9, intensity: 100, slope: 0.02 })))
    expect(r.area).toBeCloseTo(1200, 9)
    expect(r.buildable_area).toBeCloseTo(24 * 28, 6)
    expect(r.envelope).toHaveLength(5) // closed: the first corner again
    expect(r.envelope[4]).toEqual(r.envelope[0])
    expect(r.peak_flow).toBeCloseTo((0.9 * 100 * 0.12) / 360, 12)
  })
})
