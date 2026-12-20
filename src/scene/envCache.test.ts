import { describe, expect, it } from 'vitest'

import { envKey, quantiseSun } from './envCache'

const L = { zenith: '#6f9bd0', horizon: '#dde7ec', ground: '#a8936e', sun: '#fff5e6', skyMid: '#c3d7e8' }

describe('environment cache keys', () => {
  it('nearby suns share a key, distant ones do not', () => {
    const a = [Math.sin(0.5), 0.3, -Math.cos(0.5)]
    const b = [Math.sin(0.52), 0.305, -Math.cos(0.52)]
    expect(envKey(a, L)).toBe(envKey(b, L))
    expect(envKey(a, L)).not.toBe(envKey([Math.sin(1.5), 0.3, -Math.cos(1.5)], L))
    expect(envKey(a, L)).not.toBe(envKey(a, { ...L, sun: '#ff9a55' }))
  })
  it('north is azimuth 0, east 90', () => {
    expect(quantiseSun([0, 0, -1])).toEqual([0, 0])
    expect(quantiseSun([1, 0, 0])).toEqual([90, 0])
    expect(quantiseSun([0, 1, 0])[1]).toBe(90)
  })
})

describe('night and colour snapping', () => {
  it('all deep-night suns share one key; tiny colour drifts do not make new keys', async () => {
    const { snapColour } = await import('./envCache')
    const n1 = [Math.sin(1) * 0.8, -0.5, -Math.cos(1) * 0.8]
    const n2 = [Math.sin(3) * 0.6, -0.8, -Math.cos(3) * 0.6]
    expect(envKey(n1, L)).toBe(envKey(n2, L))
    expect(snapColour('#808080')).toBe(snapColour('#828282'))
  })
})
