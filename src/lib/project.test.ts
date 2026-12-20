import { describe, expect, it } from 'vitest'
import { demoLayout, expandLayout, fromProjectFile, toProjectFile } from './project'
import { buildingCenter, canPlace, cellToWorld } from './grid'
import { leadsToCsv } from './leads'

describe('project files', () => {
  it('round-trips a layout, including free buildings and avenues', () => {
    const layout = demoLayout()
    layout.buildings.push({ id: 'free-1', type: 'tower', x: 0, z: 0, fx: 0.95, fz: 0.95, rot: 0, name: 'Tower Z', status: 'available' })
    const again = fromProjectFile(JSON.parse(JSON.stringify(toProjectFile(layout, 'x'))))
    const norm = (l: typeof layout) => JSON.stringify({ ...l, buildings: l.buildings.map((b) => Object.fromEntries(Object.entries(b).sort())) })
    expect(norm(again)).toBe(norm(layout))
  })

  it('does not leak buildings between loads', () => {
    const a = demoLayout().buildings.length
    expect(demoLayout().buildings.length).toBe(a)
    const empty = fromProjectFile({ buildings: [] })
    expect(empty.buildings).toHaveLength(0)
    expect(empty.gridSize).toBe(20)
  })

  it('expands editable bounds without moving existing features and round-trips the size', () => {
    const layout = fromProjectFile({
      grid: 20,
      buildings: [{ id: 'existing', type: 'tower', x: 2, z: 3, name: 'Tower', status: 'available' }],
      roads: [[4, 5]],
      greens: [[6, 7]],
      curves: [{ id: 'avenue', pts: [[10, 10], [13, 13]] }],
    })
    const beforeCenter = buildingCenter(layout.buildings[0], layout.gridSize)
    const beforeRoad = cellToWorld(4, 5, layout.gridSize)
    const expanded = expandLayout(layout)
    expect(expanded?.gridSize).toBe(30)
    expect(buildingCenter(expanded!.buildings[0], expanded!.gridSize)).toEqual(beforeCenter)
    expect(cellToWorld(9, 10, expanded!.gridSize)).toEqual(beforeRoad)
    expect(expanded?.roads).toContain('9,10')
    expect(expanded?.greens).toContain('11,12')
    expect(expanded?.curves[0].pts).toEqual([[15, 15], [18, 18]])
    expect(canPlace(expanded!, 'tower', 28, 28)).toBe(true)
    expect(fromProjectFile(JSON.parse(JSON.stringify(toProjectFile(expanded!, 'x')))).gridSize).toBe(30)
  })

  it('drops invalid entries instead of failing', () => {
    const l = fromProjectFile({
      buildings: [
        { type: 'tower', x: 0, z: 0 },
        { type: 'tower', x: 1, z: 1 }, // overlaps the first
        { type: 'spaceship', x: 5, z: 5 },
      ],
      roads: [[30, 30], [1, 'a'], [8, 8]],
    })
    expect(l.buildings).toHaveLength(1)
    expect(l.roads).toEqual(['8,8'])
  })

  it('gives repeated building ids a fresh one', () => {
    const l = fromProjectFile({
      buildings: [
        { id: 'same', type: 'tower', x: 0, z: 0 },
        { id: 'same', type: 'tower', x: 5, z: 5 },
        { id: '  ', type: 'villa', x: 10, z: 10 },
      ],
      roads: [],
    })
    expect(l.buildings).toHaveLength(3)
    expect(new Set(l.buildings.map((b) => b.id)).size).toBe(3)
    expect(l.buildings[0].id).toBe('same')
  })

  it('loads the demo compound in full, new Saudi buildings included', () => {
    const types = demoLayout().buildings.map((b) => b.type)
    expect(types.length).toBe(28)
    for (const t of ['najdi', 'townhouse', 'souq', 'office', 'gate', 'clubhouse', 'clinic', 'hotel', 'sales'] as const) expect(types).toContain(t)
  })
})

describe('lead export', () => {
  it('quotes values and neutralises spreadsheet formulas', () => {
    const csv = leadsToCsv([{ id: '1', email: 'a@b.co', name: '=HYPERLINK("x")', buildingName: 'Tower "A"', buildingType: 'Tower', project: 'P', createdAt: 't' }])
    expect(csv).toContain(`"'=HYPERLINK(""x"")"`)
    expect(csv).toContain('"Tower ""A"""')
  })

  it('exports the chosen residence', () => {
    const csv = leadsToCsv([{ id: '1', email: 'a@b.co', name: 'N', buildingName: 'Tower A', buildingType: 'Tower', unit: '1203 · 2 BR · 110 m²', project: 'P', createdAt: 't' }])
    expect(csv.split('\r\n')[0]).toContain('"Unit"')
    expect(csv).toContain('"1203 · 2 BR · 110 m²"')
  })
})
