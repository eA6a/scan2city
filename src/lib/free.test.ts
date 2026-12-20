import { describe, expect, it } from 'vitest'
import { canPlaceFree, obbFor, overlaps, solveFree } from './free'
import type { Layout } from './types'

const empty = (): Layout => ({ buildings: [], roads: [], greens: [], curves: [] })

describe('free placement', () => {
  it('detects rotated overlaps (separating axis test)', () => {
    const a = obbFor('tower', 5, 5, 0)
    expect(overlaps(a, obbFor('tower', 6.5, 5, Math.PI / 4))).toBe(true)
    expect(overlaps(a, obbFor('tower', 8, 5, Math.PI / 4))).toBe(false)
  })

  it('hugs a straight road: rotates to face it and stops at the pavement edge', () => {
    const l = empty()
    for (let z = 0; z < 20; z++) l.roads.push(`10,${z}`)
    const s = solveFree(l, 'tower', 12.2, 8, 0)
    expect(s.aligned).toBe(true)
    expect(s.ok).toBe(true)
    expect(Math.abs(Math.sin(s.rot))).toBeCloseTo(1) // turned a quarter to face the road
    expect(s.cx).toBeGreaterThan(11) // clear of the road cell (10..11)
    expect(s.cx).toBeLessThan(12.2)
  })

  it('finds nearby road cells after distant roads and still checks their collision', () => {
    const l = empty()
    for (let x = 0; x < 20; x++) l.roads.push(`${x},0`)
    l.roads.push('10,8')

    const solution = solveFree(l, 'tower', 10, 10, 0)
    expect(solution.aligned).toBe(true)
    expect(solution.ok).toBe(true)
    expect(canPlaceFree(l, obbFor('tower', 10, 9.7, 0))).toBe(false)
  })

  it('does not snap to candidates outside the original radial thresholds', () => {
    const withRoad = empty()
    withRoad.roads.push('12,12')
    expect(solveFree(withRoad, 'tower', 10.4, 10.4, 0).aligned).toBe(false)

    const withCurve = empty()
    withCurve.curves.push({ id: 'distant', pts: [[12.3, 12.3], [14, 12.3]] })
    expect(solveFree(withCurve, 'tower', 10, 10, 0).aligned).toBe(false)
  })

  it('follows a curved avenue', () => {
    const l = empty()
    l.curves.push({ id: 'c', pts: [[2, 10], [10, 6], [18, 10]] })
    const s = solveFree(l, 'midrise', 10, 4.3, 0)
    expect(s.aligned).toBe(true)
    expect(s.ok).toBe(true)
  })

  it('refuses spots that overlap existing buildings or leave the plot', () => {
    const l = empty()
    l.buildings.push({ id: 'a', type: 'tower', x: 4, z: 4, fx: 5, fz: 5, rot: 0, name: 'T', status: 'available' })
    expect(canPlaceFree(l, obbFor('tower', 5.5, 5.5, 0.3))).toBe(false)
    expect(canPlaceFree(l, obbFor('tower', 5.5, 5.5, 0.3), 'a')).toBe(true) // ignoring itself (move tool)
    expect(canPlaceFree(l, obbFor('tower', 0.4, 10, 0))).toBe(false)
  })
})
