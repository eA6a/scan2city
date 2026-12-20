import { describe, expect, it } from 'vitest'
import { anchorFor, canPlace, cellPath, occupancy, totalUnits } from './grid'
import type { Layout } from './types'

const empty = (): Layout => ({ buildings: [], roads: [], greens: [], curves: [] })

describe('grid rules', () => {
  it('paints 4-connected road paths so roads always link up', () => {
    const path = cellPath([0, 0], [3, 2])
    for (let i = 1; i < path.length; i++) {
      const [ax, az] = path[i - 1]
      const [bx, bz] = path[i]
      expect(Math.abs(ax - bx) + Math.abs(az - bz)).toBe(1)
    }
    expect(path.at(-1)).toEqual([3, 2])
  })

  it('clamps footprints inside the plot', () => {
    expect(anchorFor('amenity', 19.9, 19.9)).toEqual([17, 17])
    expect(anchorFor('tower', -3, -3)).toEqual([0, 0])
  })

  it('blocks buildings on roads and other buildings', () => {
    const l = empty()
    l.roads = ['5,5']
    expect(canPlace(l, 'tower', 4, 4)).toBe(false)
    expect(canPlace(l, 'tower', 0, 0)).toBe(true)
    l.buildings.push({ id: 'a', type: 'tower', x: 0, z: 0, name: 'T', status: 'available' })
    expect(canPlace(l, 'midrise', 1, 1)).toBe(false)
  })

  it('counts residences per type', () => {
    const l = empty()
    l.buildings.push({ id: 'a', type: 'tower', x: 0, z: 0, name: 'T', status: 'available' })
    l.buildings.push({ id: 'b', type: 'villa', x: 5, z: 5, name: 'V', status: 'available' })
    l.buildings.push({ id: 'c', type: 'amenity', x: 10, z: 10, name: 'P', status: 'available' })
    expect(totalUnits(l.buildings)).toBe(123) // tower 120 + villa block 3
  })

  it('free-placed buildings occupy the cells under their rotated footprint', () => {
    const occ = occupancy([{ id: 'f', type: 'tower', x: 5, z: 5, fx: 6, fz: 6, rot: Math.PI / 4, name: 'T', status: 'available' }])
    expect(occ.get('5,5')).toBe('f')
    expect(occ.has('0,0')).toBe(false)
  })
})
