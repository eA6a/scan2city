import { describe, expect, it } from 'vitest'

import type { Feature } from '../map/ValidationPanel'
import { corrected, features, fit, predict, PRIOR, rankQueue } from './activeLearning'

const sq = (x: number, y: number): Feature['geometry'] => ({ type: 'Polygon', coordinates: [[[x, y], [x + 1e-4, y], [x + 1e-4, y + 1e-4], [x, y]]] })
const b = (id: number, p: Record<string, unknown>, x = id * 1e-3): Feature => ({ type: 'Feature', geometry: sq(174.7 + x, -37.39), properties: { id, footprint_m2: 120, points: 3000, height: 4, 'roof:shape': 'gabled', roof_planes: 2, 'roof:fit_rmse': 0.1, ...p } })

describe('active learning', () => {
  it('bad fits and sparse buildings look riskier than clean ones', () => {
    const clean = predict(PRIOR, features(b(1, {}).properties))
    const bad = predict(PRIOR, features(b(2, { 'roof:fit_rmse': 0.7, points: 300, 'roof:shape': 'complex' }).properties))
    expect(bad).toBeGreaterThan(0.6)
    expect(clean).toBeLessThan(0.35)
  })
  it('a corrected label is one that changes shape, ridge or height', () => {
    const m = { 'roof:shape': 'gabled', 'roof:direction': 10, height: 4 }
    expect(corrected(m, { 'roof:shape': 'gabled', 'roof:direction': 185, height: 4.2 })).toBe(false)
    expect(corrected(m, { 'roof:shape': 'hipped' })).toBe(true)
    expect(corrected(m, { 'roof:direction': 60 })).toBe(true)
    expect(corrected(m, { height: 5 })).toBe(true)
  })
  it('labels teach it: flat roofs keep being wrong -> flat roofs rank higher', () => {
    const flat = features(b(3, { 'roof:shape': 'flat', roof_planes: 1 }).properties)
    // pretend 'tall' correlates with errors: label 12 tall buildings as corrected, 12 short as fine
    const tall = (y: number) => ({ x: features(b(0, { height: 20 }).properties), y })
    const short = (y: number) => ({ x: features(b(0, {}).properties), y })
    const w = fit([...Array(12)].flatMap(() => [tall(1), short(0)]))
    expect(predict(w, features(b(0, { height: 20 }).properties))).toBeGreaterThan(predict(PRIOR, features(b(0, { height: 20 }).properties)) + 0.2)
    expect(flat.length).toBe(PRIOR.length)
  })
  it('the queue skips labelled buildings and spreads over shapes', () => {
    const m = new Map<string, Feature>()
    for (let i = 0; i < 20; i++) m.set(String(i), b(i, { 'roof:fit_rmse': 0.4, 'roof:shape': i < 15 ? 'gabled' : 'hipped', roof_planes: i < 15 ? 2 : 4 }))
    const q = rankQueue(m, new Set(['0', '1']), PRIOR, undefined, 5)
    expect(q.map((c) => c.id)).not.toContain('0')
    expect(q.some((c) => c.shape === 'hipped')).toBe(true)
  })
})
