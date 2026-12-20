import { describe, expect, it } from 'vitest'
import { BUILDINGS } from './buildings'
import { bearingOf, compassName, findUnit, inventoryFor, planOf, stackHeight, unitsByKind, viewOf } from './inventory'
import type { Building, BuildingType } from './types'

const make = (type: BuildingType, extra: Partial<Building> = {}): Building => ({ id: `${type}-1`, type, x: 4, z: 4, name: `${BUILDINGS[type].label} A`, status: 'available', ...extra })

describe('inventory', () => {
  for (const type of ['tower', 'midrise', 'villa', 'construction'] as BuildingType[]) {
    it(`${type}: unit count matches the HUD and ids are unique`, () => {
      const inv = inventoryFor(make(type))!
      expect(inv.units).toHaveLength(BUILDINGS[type].units)
      expect(new Set(inv.units.map((u) => u.id)).size).toBe(inv.units.length)
      expect(new Set(inv.units.map((u) => u.code)).size).toBe(inv.units.length)
      for (const u of inv.units) {
        expect(u.price).toBeGreaterThan(100_000)
        expect(u.area).toBeGreaterThan(50)
        expect(u.bedrooms).toBeGreaterThan(0)
      }
      expect(stackHeight(inv)).toBeGreaterThan(0.3)
    })
  }

  it('is deterministic and respects a sold-out building', () => {
    const a = inventoryFor(make('tower'))!
    const b = inventoryFor({ ...make('tower') })!
    expect(a.units.map((u) => u.status)).toEqual(b.units.map((u) => u.status))
    const sold = inventoryFor(make('tower', { status: 'sold' }))!
    expect(sold.units.every((u) => u.status === 'sold')).toBe(true)
    const statuses = new Set(a.units.map((u) => u.status))
    expect(statuses.has('available') && statuses.has('sold') && statuses.has('reserved')).toBe(true)
  })

  it('numbers apartments by floor and villas by block letter', () => {
    const t = inventoryFor(make('tower'))!
    expect(t.units[0].code).toBe('101')
    expect(t.units.find((u) => u.floor === 12 && u.index === 2)!.code).toBe('1203')
    const v = inventoryFor(make('villa'))!
    expect(v.units.map((u) => u.code)).toEqual(['A1', 'A2', 'A3'])
    expect(v.units.some((u) => u.kind === 'villa5')).toBe(true)
  })

  it('prices rise with the floor', () => {
    const t = inventoryFor(make('tower'))!
    const low = t.units.filter((u) => u.floor === 2 && u.index === 0)[0]
    const high = t.units.filter((u) => u.floor === 19 && u.index === 0)[0]
    expect(high.price).toBeGreaterThan(low.price)
  })

  it('unit mix and lookups', () => {
    const t = inventoryFor(make('tower'))!
    const mix = Object.fromEntries(unitsByKind(t).map(([k, e]) => [k, e.total]))
    expect(mix).toEqual({ '1br': 40, '2br': 60, '3br': 20 })
    const m = inventoryFor(make('midrise'))!
    expect(Object.fromEntries(unitsByKind(m).map(([k, e]) => [k, e.total]))).toEqual({ '2br': 20, '3br': 20 })
    const found = findUnit([make('tower')], t.units[7].id)!
    expect(found.unit.code).toBe(t.units[7].code)
    expect(planOf(found.unit).rooms.length).toBeGreaterThan(5)
  })

  it('facing follows the building rotation and the site', () => {
    const t = inventoryFor(make('tower'))!
    const north = t.units[0]
    expect(compassName(bearingOf(t.building, north.slot))).toBe('North')
    expect(compassName(bearingOf({ ...t.building, rot: -Math.PI / 2 }, north.slot))).toBe('East')
    // grid turned 90°: true north points along -x, so the -z facade faces east (same maths as the compass)
    expect(compassName(bearingOf(t.building, north.slot, 90))).toBe('East')
    expect(viewOf(t, t.units.find((u) => u.floor === 20)!, [t.building])).toBe('Skyline view')
  })
})
