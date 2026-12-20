import { describe, expect, it } from 'vitest'
import { BUILDINGS } from '../lib/buildings'
import { inventoryFor, planOf } from '../lib/inventory'
import { generatePlan, planFacts, planFromTrace, traceFromPlan, validateTrace } from '../lib/plans'
import type { Building } from '../lib/types'
import { emptyPack, layoutKey } from './pack'
import { decodePack, encodePack } from './packFile'
import { parseCsv, parseNumber, priceTemplate, readPriceList } from './priceList'
import { setRuntimeTraced, setRuntimeUnits } from './runtime'

const tower: Building = { id: 't1', type: 'tower', x: 2, z: 2, name: 'Pearl Tower', status: 'available' }

describe('price list', () => {
  it('parses what spreadsheets export', () => {
    expect(parseCsv('﻿a;b;c\r\n1;"x;y";3\r\n')).toEqual([
      ['a', 'b', 'c'],
      ['1', 'x;y', '3'],
    ])
    expect(parseCsv('a,b\n"say ""hi""",2\n\n')).toEqual([
      ['a', 'b'],
      ['say "hi"', '2'],
    ])
    expect(parseNumber('SAR 1,250,000')).toBe(1250000)
    expect(parseNumber('١٢٥٠٠٠٠')).toBe(1250000)
    expect(parseNumber('')).toBeUndefined()
  })

  it('round-trips the template and reports bad rows', () => {
    const inv = inventoryFor(tower)!
    const csv = priceTemplate([inv])
    const lines = csv.split('\r\n')
    expect(lines).toHaveLength(BUILDINGS.tower.units + 1)
    // edit two rows like a sales manager would
    lines[1] = lines[1].replace(/,\d+,(available|reserved|sold),/, ',1499000,محجوز,')
    lines.push('Pearl Tower,9999,1,2br,2,2,110,6,800000,sold,')
    lines.push('Pearl Tower,102,1,1br,1,1,84,6,lots,available,')
    const known = (b: string, u: string) => b === 'Pearl Tower' && inv.units.some((x) => x.code === u)
    const res = readPriceList(lines.join('\r\n'), known)
    expect(res.unknown).toBe(1)
    expect(res.errors).toHaveLength(1)
    expect(res.errors[0].line).toBe(lines.length)
    const first = res.rows.find((r) => r.unit === inv.units[0].code)!
    expect(first).toMatchObject({ price: 1499000, status: 'reserved' })
  })

  it('accepts Arabic headers and status words', () => {
    const res = readPriceList('المبنى,الوحدة,السعر,الحالة,المساحة الداخلية,المساحة الخارجية\nPearl Tower,101,950000,متاح,120,15', () => true)
    expect(res.errors).toEqual([])
    expect(res.rows[0]).toEqual({ building: 'Pearl Tower', unit: '101', price: 950000, status: 'available', area: 120, outdoor: 15 })
  })

  it('imports indoor/outdoor areas and rejects floor or layout values that conflict with a unit', () => {
    const inv = inventoryFor(tower)!
    const unit = inv.units.find((u) => u.code === '1203')!
    const csv = [
      'building,unit,floor,layout,indoor_m2,outdoor_m2',
      `Pearl Tower,${unit.code},${unit.floor},${unit.kind},110,8`,
      `Pearl Tower,${unit.code},${unit.floor + 1},${unit.kind},111,9`,
      `Pearl Tower,${unit.code},${unit.floor},1br,112,10`,
    ].join('\n')
    const res = readPriceList(csv, (building, code) => building === tower.name && code === unit.code ? { floor: unit.floor, layout: unit.kind } : false)
    expect(res.rows).toContainEqual({ building: tower.name, unit: unit.code, area: 110, outdoor: 8 })
    expect(res.errors).toHaveLength(2)
    expect(res.errors.map((error) => error.message)).toEqual([
      `floor "${unit.floor + 1}" does not match unit ${unit.code} (floor ${unit.floor})`,
      `layout "1br" does not match unit ${unit.code} (${unit.kind})`,
    ])
  })

  it('overrides flow into the inventory', () => {
    setRuntimeUnits([{ building: 'pearl tower', unit: '1203', price: 2_000_000, status: 'available', view: 'Sea view', area: 131 }])
    const u = inventoryFor(tower)!.units.find((x) => x.code === '1203')!
    expect(u).toMatchObject({ price: 2_000_000, status: 'available', area: 131, viewOverride: 'Sea view' })
    setRuntimeUnits([])
    expect(inventoryFor(tower)!.units.find((x) => x.code === '1203')!.viewOverride).toBeUndefined()
  })
})

describe('traced plans', () => {
  it('a generated plan traced back gives the same rooms and a valid trace', () => {
    const p = generatePlan('2br', 11, 10)
    const t = traceFromPlan(p)
    expect(validateTrace(t).filter((i) => i.blocking)).toEqual([])
    const q = planFromTrace('2br', t, 11, 10)
    expect(planFacts(q)).toMatchObject({ bedrooms: 2, bathrooms: 2, area: 110 })
    expect(q.rooms.some((r) => r.kind === 'balcony')).toBe(true)
    expect(q.openings.filter((o) => o.type === 'entrance')).toHaveLength(1)
  })

  it('explains problems in plain words', () => {
    const bad = { w: 10, d: 9, rooms: [
      { kind: 'living' as const, u: 0, v: 0, w: 6, d: 5 },
      { kind: 'bedroom' as const, u: 5, v: 0, w: 5, d: 5 },
    ] }
    const msgs = validateTrace(bad).map((i) => i.message)
    expect(msgs).toContain('{a} and {b} overlap')
    expect(msgs).toContain('Add an Entrance that touches the bottom edge (the corridor side)')
  })

  it('a pack trace drives every unit of that layout', () => {
    const custom = { w: 12, d: 9.5, rooms: [
      { kind: 'living' as const, u: 0, v: 0, w: 6, d: 5 },
      { kind: 'master' as const, u: 6, v: 0, w: 6, d: 5 },
      { kind: 'hall' as const, u: 0, v: 5, w: 12, d: 1.3 },
      { kind: 'kitchen' as const, u: 0, v: 6.3, w: 4, d: 3.2 },
      { kind: 'entry' as const, u: 4, v: 6.3, w: 3, d: 3.2 },
      { kind: 'bath' as const, u: 7, v: 6.3, w: 5, d: 3.2 },
    ] }
    expect(validateTrace(custom).filter((i) => i.blocking)).toEqual([])
    setRuntimeTraced({ [layoutKey('tower', '2br')]: custom })
    const inv = inventoryFor(tower)!
    const u = inv.units.find((x) => x.kind === '2br')!
    const plan = planOf(u)
    expect(plan.rooms.filter((r) => r.kind === 'master')).toHaveLength(1)
    expect(plan.rooms.some((r) => r.kind === 'bedroom')).toBe(false)
    expect(u.bedrooms).toBe(1)
    setRuntimeTraced({})
  })
})

describe('exhibitor pack file', () => {
  it('zips and unzips a pack with its files', () => {
    const pack = emptyPack('Al Noor Towers')
    pack.brand = { projectName: 'Al Noor Towers', brandColor: '#1f6feb' }
    pack.assets = { logo1: { name: 'logo.png', type: 'image/png', size: 4 } }
    pack.logoAsset = 'logo1'
    const zip = encodePack(pack, { logo1: new Uint8Array([137, 80, 78, 71]) })
    const back = decodePack(zip)
    expect(back.pack).toEqual(pack)
    expect([...back.files.logo1]).toEqual([137, 80, 78, 71])
    expect(() => decodePack(new Uint8Array([1, 2, 3]))).toThrow(/not an exhibitor pack/)
  })
})
