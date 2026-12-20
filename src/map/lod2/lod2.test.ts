import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { tileBatches, ATTRS, SHAPES } from './decode'
import { Arena } from './gpuArena'
import { Scheduler, type Job } from './scheduler'
import { countBuildings } from './lod2Layer'
import { Lod2Style } from './style'
import { mercator, tileMatrix, tileToLocal } from './tileMath'

const MLT = join(__dirname, '../../../public/gis/port-waikato/mlt/16')

describe('lod2 style', () => {
  const feats = [
    { id: 1, properties: { 'roof:shape': 'gabled', height: 5 } },
    { id: 2, properties: { 'roof:shape': 'flat', height: 20 } },
  ]
  it('evaluates roof and wall expressions into separate rows', () => {
    const s = new Lod2Style({ 'roof-color': ['match', ['get', 'roof:shape'], 'gabled', '#ff0000', '#0000ff'], 'wall-color': '#00ff00', 'wall-opacity': 0.5 })
    const t = s.evaluate(feats, 16, 4)
    // row 0 walls, row 1 roofs
    expect([...t.slice(0, 4)]).toEqual([0, 255, 0, 128])
    expect([...t.slice(16, 20)]).toEqual([255, 0, 0, 255])
    expect([...t.slice(20, 24)]).toEqual([0, 0, 255, 255])
    expect(s.zoomDependent).toBe(false)
  })
  it('filters, interpolates on data and detects zoom dependence', () => {
    const s = new Lod2Style({ 'roof-opacity': ['interpolate', ['linear'], ['zoom'], 14, 0, 16, 1] }, ['>', ['get', 'height'], 10])
    const t = s.evaluate(feats, 15, 4)
    expect(t[3]).toBe(0) // filtered out
    expect(t[16 + 4 + 3]).toBe(128) // half opacity at z15
    expect(s.zoomDependent).toBe(true)
    const r = s.revision
    s.setPaintProperty('roof-color', ['interpolate', ['linear'], ['get', 'height'], 0, '#000000', 20, '#ffffff'])
    expect(s.revision).toBeGreaterThan(r)
    expect(s.evaluate(feats, 16, 4)[16 + 4]).toBe(255)
  })
  it('rejects invalid expressions', () => {
    expect(() => new Lod2Style({ 'roof-color': ['nope'] })).toThrow()
  })
})

describe('gpu arena', () => {
  it('first-fit allocates, coalesces and refills', () => {
    const a = new Arena(100)
    const x = a.alloc(32)!
    const y = a.alloc(32)!
    const z = a.alloc(32)!
    expect(a.alloc(32)).toBeNull()
    a.release(y, 32)
    a.release(x, 32)
    expect(a.largestFree).toBe(64)
    expect(a.alloc(64)).toBe(0)
    a.release(z, 32)
    expect(a.used).toBe(64)
  })
})

describe('scheduler', () => {
  it('runs by priority, bounds in-flight work and cancels stale tiles', () => {
    const started: Job[] = []
    const cancelled: Job[] = []
    const s = new Scheduler(2, (j) => started.push(j), (j) => cancelled.push(j))
    const t = (x: number, p: number) => ({ tile: { z: 16, x, y: 0 }, priority: p })
    s.want([t(1, 3), t(2, 1), t(3, 2)], () => false)
    expect(started.map((j) => j.tile.x)).toEqual([2, 3])
    s.want([t(1, 0), t(3, 2)], () => false)
    expect(cancelled.map((j) => j.tile.x)).toEqual([2])
    expect(started.map((j) => j.tile.x)).toEqual([2, 3, 1])
    s.done('16/3/0')
    s.done('16/1/0')
    expect(s.pending).toBe(0)
  })
})

describe('tile maths', () => {
  it('places tile-local metres at their mercator position', () => {
    const tile = { z: 16, x: 64573, y: 40116 }
    const local = tileToLocal(tile, 8192)
    const [lx, ly] = local(1000, 2000)
    // identity world matrix: output is mercator units
    const m = tileMatrix([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], tile)
    const mx = m[0] * lx + m[4] * ly + m[12]
    const my = m[1] * lx + m[5] * ly + m[13]
    expect(mx).toBeCloseTo((tile.x + 1000 / 8192) / 65536, 9)
    expect(my).toBeCloseTo((tile.y + 2000 / 8192) / 65536, 9)
    expect(mercator(0, 0)).toEqual([0.5, 0.5])
  })
})

describe('MLT tiles from mpt tiles, decoded by the MapLibre reference decoder', () => {
  it('give LoD2 batches with roof attributes', () => {
    const gis = join(__dirname, '../../../public/gis/port-waikato')
    const read = (n: string) => JSON.parse(readFileSync(join(gis, n), 'utf8')).features as { properties: Record<string, unknown> }[]
    const [all, parts] = [read('buildings.geojson'), read('building_parts.geojson')]
    const inParts = new Set(parts.map((f) => f.properties.id))
    let [features, buildings] = [0, 0]
    for (const x of readdirSync(MLT))
      for (const f of readdirSync(join(MLT, x))) {
        const y = Number(f.replace('.mlt', ''))
        const batches = tileBatches(new Uint8Array(readFileSync(join(MLT, x, f))), { z: 16, x: Number(x), y }, 'buildings', 64)
        for (const b of batches) {
          expect(b.attrs.length).toBe(b.ids.length * ATTRS)
          expect(b.ringLens.reduce((s, n) => s + n, 0) * 2).toBe(b.coords.length)
          for (let k = 0; k < b.ids.length; k++) {
            expect(b.attrs[k * ATTRS]).toBeGreaterThan(0)
            const shape = b.attrs[k * ATTRS + 5]
            expect(Number.isNaN(shape) || (shape >= 0 && shape < SHAPES.length)).toBe(true)
          }
          features += b.features.length
          buildings += countBuildings(b.features)
        }
      }
    // every building, or roof part, is owned by exactly one tile
    expect(features).toBe(all.filter((f) => !inParts.has(f.properties.id)).length + parts.length)
    expect(buildings).toBe(all.length)
  })
})

describe('roof parts', () => {
  const gis = join(__dirname, '../../../public/gis/port-waikato')
  const read = (n: string) => JSON.parse(readFileSync(join(gis, n), 'utf8')).features as { properties: Record<string, unknown> }[]
  it('counts a roof in parts as one building', () => {
    expect(countBuildings([{ properties: { id: 1 } }, { properties: { id: 2, part: 0 } }, { properties: { id: 2, part: 1 } }])).toBe(2)
  })
  it('covers exactly the complex buildings of the site, and the drawn set still counts every building once', () => {
    const [all, parts] = [read('buildings.geojson'), read('building_parts.geojson')]
    const complex = all.filter((f) => f.properties['roof:shape'] === 'complex').map((f) => f.properties.id)
    const ids = new Set(parts.map((f) => f.properties.id))
    expect([...ids].sort()).toEqual([...complex].sort())
    expect(countBuildings([...all.filter((f) => !ids.has(f.properties.id)), ...parts])).toBe(all.length)
  })
})
