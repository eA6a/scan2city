import { describe, expect, it } from 'vitest'
import { BUILDINGS } from '../lib/buildings'
import { totalUnits } from '../lib/grid'
import type { Building, BuildingType } from '../lib/types'
import { masterPlanEngine } from './MasterPlanEngine'

describe('MasterPlanEngine', () => {
  it('supports the existing layout JSON shape', async () => {
    const metrics = await masterPlanEngine.analyzeLayout({
      buildings: [{ id: 'tower-1', type: 'tower', x: 1, z: 2 }],
    })
    expect(metrics.building_count).toBe(1)
    expect(metrics.residential_units).toBe(120)
  })

  it('counts residences exactly like the HUD for every building type', async () => {
    const buildings = (Object.keys(BUILDINGS) as BuildingType[]).map(
      (type, i): Building => ({ id: `b${i}`, type, x: 0, z: 0, name: type, status: 'available' }),
    )
    const metrics = await masterPlanEngine.analyzeLayout({ buildings })
    expect(metrics.residential_units).toBe(totalUnits(buildings))
  })
})
