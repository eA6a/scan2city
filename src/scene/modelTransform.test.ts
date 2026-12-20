import { describe, expect, it } from 'vitest'
import * as THREE from 'three'
import type { Building } from '../lib/types'
import { inventoryFor } from '../lib/inventory'
import type { ModelRef } from '../exhibitor/pack'
import { explorerFit } from './explore/fit'
import { prepareExhibitorModel } from './modelTransform'

const building: Building = { id: 'custom-tower', type: 'tower', x: 0, z: 0, name: 'Custom Tower', status: 'available' }

describe('uploaded model explorer geometry', () => {
  it('uses the rendered model fit and rotation for floor slices', () => {
    const source = new THREE.Group()
    const material = new THREE.MeshStandardMaterial({ color: '#789abc' })
    source.add(new THREE.Mesh(new THREE.BoxGeometry(2, 10, 4), material))
    const model: ModelRef = {
      asset: 'tower',
      target: { kind: 'building', id: building.id, name: building.name },
      fit: 'plot',
      scale: 1,
      rot: Math.PI / 2,
      y: 0,
    }

    const prepared = prepareExhibitorModel(source, model, [2, 2])
    const box = prepared.fitGeometry!.boundingBox!
    const fit = explorerFit(building, inventoryFor(building)!, false, true, prepared.fitGeometry)

    expect(prepared.height).toBeCloseTo(4.6)
    expect(box.min.y).toBeCloseTo(0)
    expect(box.max.y).toBeCloseTo(prepared.height)
    expect(box.max.x - box.min.x).toBeCloseTo(1.84)
    expect(fit.floors).toHaveLength(20)
    expect(fit.floors[0].s).toBeGreaterThan(0)
    expect(fit.floors[0].s).not.toBeCloseTo(inventoryFor(building)!.scale)
    expect((source.children[0] as THREE.Mesh).material).toBe(material)

    prepared.fitGeometry!.dispose()
  })
})
