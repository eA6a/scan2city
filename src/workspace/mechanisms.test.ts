import * as THREE from 'three'
import { describe, expect, it } from 'vitest'

import { applyBuildingVis, isShown, lod2Filter } from './buildingVis'
import { diffPixels } from './frameClock'
import { claimsFor } from './intent'

describe('click intent', () => {
  it('measure only takes surfaces, annotate only buildings, inspect everything but surfaces', () => {
    expect(claimsFor('measure', 'gis')).toBe(false)
    expect(claimsFor('measure', 'surface')).toBe(true)
    expect(claimsFor('annotate', 'gis')).toBe(false)
    expect(claimsFor('annotate', 'building')).toBe(true)
    expect(claimsFor('inspect', 'gis')).toBe(true)
    expect(claimsFor('inspect', 'surface')).toBe(false)
  })
})

describe('building visibility', () => {
  const mesh = () => {
    const g = new THREE.BufferGeometry()
    g.setAttribute('position', new THREE.BufferAttribute(new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0, 2, 0, 0, 3, 0, 0, 2, 1, 0]), 3))
    g.setIndex(new THREE.BufferAttribute(new Uint32Array([0, 1, 2, 3, 4, 5]), 1))
    const m = new THREE.Mesh(g)
    m.userData.featureIds = new Uint32Array([0, 0, 0, 1, 1, 1])
    m.userData.features = { columns: { building_id: [7, 9] } }
    return m
  }

  it('collapses hidden buildings and restores them exactly', () => {
    const m = mesh()
    expect(applyBuildingVis(m, (id) => id !== '9')).toBe(1)
    expect(Array.from(m.geometry.index!.array)).toEqual([0, 1, 2, 3, 3, 3])
    expect(new THREE.Raycaster(new THREE.Vector3(2.2, 0.2, 5), new THREE.Vector3(0, 0, -1)).intersectObject(m)).toHaveLength(0)
    applyBuildingVis(m, () => true)
    expect(Array.from(m.geometry.index!.array)).toEqual([0, 1, 2, 3, 4, 5])
  })

  it('isolation wins over the hidden list; the map gets the same rule as a filter', () => {
    expect(isShown('3', { hidden: ['3'], isolated: '3' })).toBe(true)
    expect(isShown('4', { hidden: [], isolated: '3' })).toBe(false)
    expect(lod2Filter({ hidden: [], isolated: null })).toBeNull()
    expect(lod2Filter({ hidden: ['5'], isolated: null })).toEqual(['!', ['in', ['to-string', ['get', 'id']], ['literal', ['5']]]])
  })
})

describe('visual diff', () => {
  it('counts differing pixels', () => {
    const a = new Uint8ClampedArray([0, 0, 0, 255, 10, 10, 10, 255])
    const b = new Uint8ClampedArray([0, 0, 0, 255, 200, 10, 10, 255])
    expect(diffPixels(a, b)).toBe(0.5)
    expect(diffPixels(a, a)).toBe(0)
  })
})

describe('hybrid LiDAR / LoD2', () => {
  it('swaps only thin, well-fitted, buildable buildings', async () => {
    const { lod2Wanted, shownIn } = await import('./buildingVis')
    const thin = { points: 500, footprint_m2: 100, 'roof:shape': 'gabled', 'roof:fit_rmse': 0.2 }
    expect(lod2Wanted(thin, 'hybrid', 12)).toBe(true)
    expect(lod2Wanted({ ...thin, points: 3000 }, 'hybrid', 12)).toBe(false)
    expect(lod2Wanted({ ...thin, 'roof:shape': 'complex' }, 'hybrid', 12)).toBe(false)
    expect(lod2Wanted({ ...thin, 'roof:fit_rmse': 0.9 }, 'hybrid', 12)).toBe(false)
    expect(lod2Wanted(thin, 'lidar', 12)).toBe(false)
    expect(lod2Wanted({ points: 9e9, footprint_m2: 1 }, 'lod2', 12)).toBe(true)
    const s = { hidden: [], isolated: null, swapped: new Set(['4']) }
    const lidar = new THREE.Object3D()
    const lod2 = new THREE.Object3D()
    lod2.userData.lod2 = true
    expect([shownIn('4', lidar, s), shownIn('4', lod2, s), shownIn('5', lidar, s), shownIn('5', lod2, s)]).toEqual([false, true, true, false])
  })
})

import { split } from './gpuBudget'

describe('shared GPU budget', () => {
  const MB = 1 << 20
  const cs = [
    { id: 'tiles', view: '3d' as const, weight: 6, min: 48 * MB, max: 384 * MB },
    { id: 'env', view: '3d' as const, weight: 1, min: 2 * MB, max: 40 * MB },
    { id: 'lod2', view: 'map' as const, weight: 2, min: 16 * MB, max: 256 * MB },
  ]
  it('the hidden view keeps only its floor, the active one shares the rest', () => {
    const s = split(cs, '3d', 400 * MB)
    expect(s.get('lod2')).toBe(16 * MB)
    const sum = [...s.values()].reduce((a, b) => a + b, 0)
    expect(sum).toBeLessThanOrEqual(400 * MB + 1)
    expect(s.get('tiles')!).toBeGreaterThan(s.get('env')! * 5)
  })
  it('a capped consumer gives its surplus away', () => {
    const s = split(cs, '3d', 1000 * MB)
    expect(s.get('env')).toBeCloseTo(40 * MB, -3)
    expect(s.get('tiles')).toBeCloseTo(384 * MB, -3)
  })
  it('switching view moves the budget', () => {
    const s = split(cs, 'map', 400 * MB)
    expect(s.get('tiles')).toBe(48 * MB)
    expect(s.get('lod2')!).toBeGreaterThan(200 * MB)
  })
})

describe('shared GPU budget under pressure', () => {
  it('floors shrink to fit a tiny total', () => {
    const MB = 1 << 20
    const s = split([{ id: 'a', view: '3d', weight: 1, min: 48 * MB, max: 384 * MB }, { id: 'b', view: 'map', weight: 1, min: 16 * MB, max: 256 * MB }], 'map', 32 * MB)
    expect(s.get('a')! + s.get('b')!).toBeCloseTo(32 * MB, -2)
  })
})
