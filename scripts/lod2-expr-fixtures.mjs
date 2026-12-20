// Evaluates LoD2 expression cases with MapLibre's own engine and writes the expected results
// for the Rust evaluator's test (rust/crates/mpt-lod2/tests/expr_fixtures.json).
import { writeFileSync } from 'node:fs'
import { createPropertyExpression, featureFilter } from '@maplibre/maplibre-gl-style-spec'

const F = [
  { 'roof:shape': 'gabled', height: 7.5, 'roof:fit_rmse': 0.12, name: 'Hall' },
  { 'roof:shape': 'flat', height: 22, min_height: 3 },
  { height: 3 },
]
const Z = [13, 15.5, 18]
const colors = [
  ['match', ['get', 'roof:shape'], 'flat', '#9aa3ab', ['gabled', 'hipped'], '#b5553c', '#8a8a8a'],
  ['interpolate', ['linear'], ['get', 'height'], 3, '#2b83ba', 8, '#abdda4', 14, '#fdae61', 25, '#d7191c'],
  ['interpolate', ['exponential', 1.5], ['zoom'], 13, 'rgba(255,0,0,0.2)', 18, 'hsl(200, 60%, 40%)'],
  ['interpolate', ['cubic-bezier', 0.4, 0, 0.6, 1], ['get', 'height'], 0, 'black', 30, 'white'],
  ['step', ['coalesce', ['get', 'roof:fit_rmse'], 0], '#1a9850', 0.1, '#fee08b', 0.3, '#d73027'],
  ['case', ['has', 'min_height'], ['rgb', 10, 200, 30], ['>', ['get', 'height'], 5], ['rgba', 0, 0, 255, 0.5], '#ccc'],
  ['to-color', ['concat', '#', 'f80']],
  '#abcdef80',
]
const numbers = [
  ['interpolate', ['linear'], ['zoom'], 14, 0, 16, 1],
  ['*', ['coalesce', ['get', 'height'], 0], 2, ['/', 1, 4]],
  ['-', ['max', ['get', 'height'], 10], ['min', 3, ['coalesce', ['get', 'min_height'], 1]]],
  ['round', ['*', ['get', 'height'], 1.5]],
  ['^', 2, ['floor', ['/', ['coalesce', ['get', 'height'], 0], 4]]],
  ['to-number', ['concat', '1', '2']],
  ['length', ['to-string', ['get', 'roof:shape']]],
  ['%', ['ceil', ['get', 'height']], 4],
  ['interpolate', ['exponential', 2], ['get', 'height'], 0, 0, 25, 100],
]
const filters = [
  ['==', ['get', 'roof:shape'], 'gabled'],
  ['all', ['>', ['get', 'height'], 5], ['!', ['has', 'name']]],
  ['any', ['in', ['get', 'roof:shape'], ['literal', ['flat', 'skillion']]], ['<=', ['zoom'], 13]],
  ['==', 'roof:shape', 'flat'],
  ['in', 'roof:shape', 'flat', 'gabled'],
  ['all', ['>=', 'height', 7], ['!has', 'min_height']],
  ['!=', ['downcase', ['coalesce', ['get', 'name'], '']], 'hall'],
]
const spec = (type) => ({ type, 'property-type': 'data-driven', expression: { interpolated: true, parameters: ['zoom', 'feature'] }, transition: false })
const out = []
for (const [type, list] of [['color', colors], ['number', numbers]])
  for (const e of list) {
    const r = createPropertyExpression(e, 'paint', spec(type))
    if (r.result === 'error') throw new Error(JSON.stringify(e) + ' ' + r.value.map((x) => x.message))
    for (const p of F)
      for (const zoom of Z) {
        const v = r.value.evaluate({ zoom }, { type: 'Polygon', properties: p })
        out.push({ type, expression: e, properties: p, zoom, result: type === 'color' ? (v.a ? [v.r / v.a, v.g / v.a, v.b / v.a, v.a] : [0, 0, 0, 0]) : v })
      }
  }
for (const e of filters) {
  const f = featureFilter(e, 'filter').filter
  for (const p of F) for (const zoom of Z) out.push({ type: 'boolean', filter: true, expression: e, properties: p, zoom, result: f({ zoom }, { type: 3, properties: p }) })
}
writeFileSync(new URL('../rust/crates/mpt-lod2/tests/expr_fixtures.json', import.meta.url), JSON.stringify(out, null, 0))
console.log(`${out.length} cases`)
