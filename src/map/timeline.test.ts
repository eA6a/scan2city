import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

import { diffVector, dividerFromPointer, parseManifest, pixelDiff, swipeClip, swipeScissor, type FC } from './timeline'

const sq = (x: number, y: number, s: number) => ({ type: 'Polygon', coordinates: [[[x, y], [x + s, y], [x + s, y + s], [x, y + s], [x, y]]] })
const fc = (fs: [Record<string, unknown>, ReturnType<typeof sq>][]): FC => ({ type: 'FeatureCollection', features: fs.map(([properties, geometry]) => ({ type: 'Feature', properties, geometry })) })

describe('parseManifest', () => {
  it('parses the shipped port-waikato manifest, sorted by date, URLs resolved', () => {
    const json = JSON.parse(readFileSync('public/gis/port-waikato/timeline.json', 'utf8'))
    const t = parseManifest(json, 'port-waikato', '/gis/port-waikato/')
    expect(t.errors).toEqual([])
    expect(t.epochs.length).toBe(4)
    expect(t.epochs[0].id).toBe('linz-outlines-2021')
    expect(t.epochs.find((e) => e.id === 'pipeline-preview')!.source).toMatchObject({ url: '/gis/port-waikato/preview.png' })
    expect(t.epochs.find((e) => e.id === 'osm-now')!.source).toMatchObject({ tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'] })
    expect(t.epochs.every((e) => e.attribution.length > 0)).toBe(true)
  })
  it('drops invalid epochs with messages', () => {
    const t = parseManifest({ epochs: [
      { id: 'a', date: '2010', kind: 'raster', attribution: 'x', source: { type: 'raster', tiles: ['t/{z}/{x}/{y}.png'] }, label: 'A' },
      { id: 'a', date: '2011', kind: 'raster', attribution: 'x', source: { type: 'raster', tiles: ['t'] } },
      { id: 'b', date: 'yesterday', kind: 'raster', attribution: 'x', source: {} },
      { id: 'c', date: '2012', kind: 'vector', attribution: '', source: { type: 'geojson', data: 'x' } },
      { id: 'd', date: '2012', kind: 'vector', attribution: 'x', source: { type: 'raster', tiles: ['t'] } },
    ] }, 's', '/gis/s')
    expect(t.epochs.map((e) => e.id)).toEqual(['a'])
    expect(t.epochs[0].label).toEqual({ en: 'A', ar: 'A' })
    expect(t.epochs[0].source).toMatchObject({ tiles: ['/gis/s/t/{z}/{x}/{y}.png'] })
    expect(t.errors.length).toBe(4)
    expect(parseManifest(null, 's').errors.length).toBe(1)
  })
})

describe('swipe math', () => {
  it('clamps the divider and builds clip/scissor', () => {
    expect(dividerFromPointer(150, 100, 200)).toBe(0.25)
    expect(dividerFromPointer(0, 100, 200)).toBe(0.02)
    expect(dividerFromPointer(999, 100, 200)).toBe(0.98)
    expect(dividerFromPointer(5, 0, 0)).toBe(0.5)
    expect(swipeClip(0.25)).toBe('inset(0 0 0 25%)')
    expect(swipeClip(0.25, true)).toBe('inset(0 75% 0 0)')
    expect(swipeScissor(0.5, 800, 600, 2)).toEqual([800, 0, 800, 1200])
  })
})

describe('diffVector', () => {
  const d = 0.0001 // ~10 m
  it('classifies added / removed / changed / same by id', () => {
    const a = fc([[{ id: 1 }, sq(174.7, -37.39, d)], [{ id: 2 }, sq(174.71, -37.39, d)], [{ id: 3, height: 5 }, sq(174.72, -37.39, d)]])
    const b = fc([[{ id: 1 }, sq(174.7, -37.39, d)], [{ id: 3, height: 9 }, sq(174.72, -37.39, d)], [{ id: 4 }, sq(174.73, -37.39, d)], [{ id: 1.5 }, sq(174.74, -37.39, d * 1.5)]])
    const r = diffVector(a, b)
    expect([r.added, r.removed, r.changed, r.same]).toEqual([2, 1, 1, 1])
    const by = (id: number) => r.features.features.find((f) => f.properties?.id === id)?.properties?.diff
    expect(by(2)).toBe('removed')
    expect(by(3)).toBe('changed')
    expect(by(4)).toBe('added')
  })
  it('detects footprint growth and matches different id keys by centroid', () => {
    const a = fc([[{ building_id: 77 }, sq(174.7, -37.39, d)]])
    const b = fc([[{ id: 0 }, sq(174.7, -37.39, d * 1.3)]])
    expect(diffVector(a, b, { idKeyA: 'building_id' }).added).toBe(1)
    const r = diffVector(a, b, { idKeyA: 'building_id', centroidMatch: 10 })
    expect(r.changed).toBe(1)
    expect(r.features.features[0].properties?.diff_key).toBe('77~0')
  })
})

describe('pixelDiff (CPU mirror of the shader)', () => {
  it('is 0 for equal pixels and 1 for black vs white', () => {
    expect(pixelDiff([10, 20, 30], [10, 20, 30])).toBe(0)
    expect(pixelDiff([0, 0, 0], [255, 255, 255])).toBeCloseTo(1)
    expect(pixelDiff([0, 0, 0], [255, 0, 0], 10)).toBe(1)
  })
})
