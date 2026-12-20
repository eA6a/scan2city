import { describe, expect, it } from 'vitest'

import { heightBetween, pathLength, planArea, type MeasurePoint } from './measure'

const M = 111320
const lat = -37.39
const k = Math.cos((lat * Math.PI) / 180) * M
const at = (e: number, n: number, h: number | null = null): MeasurePoint => ({ lon: 174.72 + e / k, lat: lat + n / M, h })

describe('measure', () => {
  it('distance along a path, with heights in 3D', () => {
    expect(pathLength([at(0, 0), at(30, 0), at(30, 40)])).toBeCloseTo(70, 3)
    expect(pathLength([at(0, 0, 0), at(3, 0, 4)])).toBeCloseTo(5, 3)
  })
  it('plan area of a 20 × 10 m rectangle', () => {
    expect(planArea([at(0, 0), at(20, 0), at(20, 10), at(0, 10)])).toBeCloseTo(200, 2)
  })
  it('height between two points, unknown on the map', () => {
    expect(heightBetween([at(0, 0, 2), at(4, 3, 9.5)])).toEqual({ dz: 7.5, horizontal: expect.closeTo(5, 3) })
    expect(heightBetween([at(0, 0), at(1, 0)])!.dz).toBeNull()
  })
})
