import { describe, expect, it } from 'vitest'

import { skyLook, sunPosition, utcOf } from './sky'

const [LAT, LON] = [-37.3913, 174.7243]

describe('sun position', () => {
  it('southern hemisphere: solar noon sun is due north, high in December, low in June', () => {
    // solar noon at 174.72°E ≈ 00:21 UTC
    const dec = sunPosition(LAT, LON, new Date(Date.UTC(2026, 11, 21, 0, 20)))
    expect(Math.abs(dec.azimuth - 0) < 5 || Math.abs(dec.azimuth - 360) < 5).toBe(true)
    expect(dec.elevation).toBeCloseTo(90 - 37.39 + 23.44, 0)
    const jun = sunPosition(LAT, LON, new Date(Date.UTC(2026, 5, 21, 0, 20)))
    expect(jun.elevation).toBeCloseTo(90 - 37.39 - 23.44, 0)
  })

  it('morning sun in the east, evening in the west, below the horizon at midnight', () => {
    expect(sunPosition(LAT, LON, utcOf('2026-03-20', 8, 13)).azimuth).toBeGreaterThan(45)
    expect(sunPosition(LAT, LON, utcOf('2026-03-20', 8, 13)).azimuth).toBeLessThan(135)
    const eve = sunPosition(LAT, LON, utcOf('2026-03-20', 18, 13)).azimuth
    expect(eve).toBeGreaterThan(225)
    expect(eve).toBeLessThan(315)
    expect(sunPosition(LAT, LON, utcOf('2026-03-20', 0, 13)).elevation).toBeLessThan(-30)
  })

  it('night is dark, fog is short, clouds hide the sun', () => {
    expect(skyLook(-20, 'clear').sunIntensity).toBe(0)
    expect(skyLook(-20, 'clear').night).toBe(1)
    expect(skyLook(40, 'fog').fog[1]).toBeLessThan(60)
    expect(skyLook(40, 'cloudy').sunIntensity).toBeLessThan(skyLook(40, 'clear').sunIntensity)
  })
})
