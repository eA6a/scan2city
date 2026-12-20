import { describe, expect, it } from 'vitest'
import { reshapeClick } from './store'

describe('reshapeClick', () => {
  const sq: [number, number][] = [[0, 0], [10, 0], [10, 10], [0, 10]]
  it('picks the nearest corner, then moves it', () => {
    const a = reshapeClick(sq, null, [9, 8])
    expect(a.corner).toBe(2)
    expect(a.parcel).toBe(sq)
    const b = reshapeClick(sq, 2, [14, 12])
    expect(b.corner).toBeNull()
    expect(b.parcel[2]).toEqual([14, 12])
    expect(b.parcel[0]).toEqual([0, 0])
  })
})
