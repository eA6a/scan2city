import { describe, expect, it } from 'vitest'
import { editPoint, isIdentity, NO_EDIT } from './buildingEdits'

const close = (a: number[], b: number[]) => a.forEach((v, i) => expect(v).toBeCloseTo(b[i], 9))

describe('editPoint', () => {
  const pivot: [number, number, number] = [10, 2, 20]
  it('moves east and north (z points south)', () => {
    close(editPoint([11, 5, 20], { ...NO_EDIT, east: 3, north: 4 }, pivot), [14, 5, 16])
  })
  it('turns anticlockwise seen from above', () => {
    // one metre east of the pivot ends one metre north of it after 90 degrees
    close(editPoint([11, 2, 20], { ...NO_EDIT, turn: 90 }, pivot), [10, 2, 19])
  })
  it('stretches the height above the base only', () => {
    close(editPoint([12, 8, 21], { ...NO_EDIT, height: 1.5 }, pivot), [12, 11, 21])
    close(editPoint([12, 2, 21], { ...NO_EDIT, height: 1.5 }, pivot), [12, 2, 21])
  })
  it('knows the identity', () => {
    expect(isIdentity(NO_EDIT)).toBe(true)
    expect(isIdentity({ ...NO_EDIT, turn: 1 })).toBe(false)
  })
})

describe('editsForExport and persistence', async () => {
  const { editsForExport, loadEdits, useBuildingEdits } = await import('./buildingEdits')
  it('sends only edits with a pivot', () => {
    const out = editsForExport({ edits: { a: { ...NO_EDIT, east: 2 }, b: { ...NO_EDIT, turn: 5 } }, pivots: { a: [1, 2, 3] } })
    expect(out).toEqual([{ building_id: 'a', pivot: [1, 2, 3], east: 2, north: 0, turn: 0, height: 1 }])
  })
  it('loads saved edits and ignores broken ones', () => {
    loadEdits({ getItem: () => JSON.stringify({ edits: { x: { ...NO_EDIT, height: 2 } }, pivots: { x: [0, 0, 0] } }) })
    expect(useBuildingEdits.getState().edits.x.height).toBe(2)
    loadEdits({ getItem: () => '{broken' })
    expect(useBuildingEdits.getState().edits.x.height).toBe(2)
  })
})
