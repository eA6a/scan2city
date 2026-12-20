import { describe, expect, it } from 'vitest'

import { enToFrame, frameToEN, geoToPose, poseToGeo, type Anchor } from './geo'

const A: Anchor = { lat: -37.3913, lon: 174.7243, rotation: -1.05 }

describe('workspace camera', () => {
  it('frame <-> east/north round trip, -z is the rotated north', () => {
    const [e, n] = frameToEN({ ...A, rotation: 0 }, 0, -100)
    expect(e).toBeCloseTo(0)
    expect(n).toBeCloseTo(100)
    const [x, z] = enToFrame(A, ...frameToEN(A, 37, -250))
    expect(x).toBeCloseTo(37)
    expect(z).toBeCloseTo(-250)
  })

  it('3D pose -> map camera -> 3D pose is the same view', () => {
    const p = { target: [12.5, 0, -30] as [number, number, number], dist: 90, polar: 0.85, azimuth: -0.6 }
    const g = poseToGeo(A, p, 800)
    expect(g.zoom).toBeGreaterThan(14)
    expect(g.zoom).toBeLessThan(18)
    expect(g.pitch).toBeCloseTo(48.7, 0)
    const q = geoToPose(A, g, 800)
    expect(q.target[0]).toBeCloseTo(12.5, 4)
    expect(q.target[2]).toBeCloseTo(-30, 4)
    expect(q.dist).toBeCloseTo(90, 4)
    expect(q.polar).toBeCloseTo(0.85, 6)
    expect(Math.cos(q.azimuth)).toBeCloseTo(Math.cos(-0.6), 6)
    expect(Math.sin(q.azimuth)).toBeCloseTo(Math.sin(-0.6), 6)
  })

  it('the centre of the tileset is its origin', () => {
    const g = poseToGeo(A, { target: [0, 0, 0], dist: 50, polar: 0, azimuth: 0 }, 800)
    expect(g.lon).toBeCloseTo(A.lon, 9)
    expect(g.lat).toBeCloseTo(A.lat, 9)
    expect(g.bearing).toBeCloseTo(A.rotation, 6)
  })
})
