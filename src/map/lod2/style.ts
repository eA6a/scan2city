/**
 * LoD2 paint properties as MapLibre style expressions, evaluated per feature with MapLibre's own
 * expression engine (`@maplibre/maplibre-gl-style-spec`) into a small RGBA table per tile: row 0
 * walls, row 1 roofs, one texel per feature. The shaders look colours up by feature index, so
 * restyling never touches geometry; tables are re-evaluated only when a property changes, or on
 * zoom change for zoom-dependent expressions.
 */
import { createPropertyExpression, featureFilter, type FilterSpecification } from '@maplibre/maplibre-gl-style-spec'

export interface Lod2Paint {
  'roof-color'?: unknown
  'roof-opacity'?: unknown
  'wall-color'?: unknown
  'wall-opacity'?: unknown
  /** multiplies building heights (e.g. ['interpolate', ['linear'], ['zoom'], 14, 0, 15, 1] to grow buildings in) */
  'height-scale'?: unknown
}

export const DEFAULT_PAINT: Required<Lod2Paint> = {
  'roof-color': ['match', ['get', 'roof:shape'], 'flat', '#9aa3ab', 'gabled', '#b5553c', 'hipped', '#a0603f', 'half-hipped', '#9b4f3a', 'mansard', '#6f5a4e', 'pyramidal', '#8c6450', 'skillion', '#7b8794', '#8a8a8a'],
  'roof-opacity': 1,
  'wall-color': '#ece6dc',
  'wall-opacity': 1,
  'height-scale': 1,
}

type Kind = 'color' | 'number'
const spec = (type: Kind) => ({ type, 'property-type': 'data-driven', expression: { interpolated: true, parameters: ['zoom', 'feature'] }, transition: false }) as const

interface Compiled {
  kind: string
  evaluate(globals: { zoom: number }, feature?: unknown): unknown
}

function compile(name: string, value: unknown, type: Kind): Compiled {
  const r = createPropertyExpression(value as never, `paint.${name}`, spec(type) as never)
  if (r.result === 'error') throw new Error(`${name}: ${(r.value as { message: string }[]).map((e) => e.message).join('; ')}`)
  return r.value as unknown as Compiled
}

export interface Feature {
  id: number
  properties: Record<string, unknown>
}

export class Lod2Style {
  private paint: Required<Lod2Paint> = { ...DEFAULT_PAINT }
  private compiled = new Map<keyof Lod2Paint, Compiled>()
  private filterFn: ReturnType<typeof featureFilter>['filter'] | null = null
  /** bumps whenever a property or the filter changes */
  revision = 0

  constructor(paint: Lod2Paint = {}, filter?: unknown) {
    for (const [k, v] of Object.entries(paint)) if (v !== undefined) this.setPaintProperty(k as keyof Lod2Paint, v)
    for (const k of Object.keys(DEFAULT_PAINT) as (keyof Lod2Paint)[]) if (!this.compiled.has(k)) this.setPaintProperty(k, DEFAULT_PAINT[k])
    this.setFilter(filter)
  }

  setPaintProperty(name: keyof Lod2Paint, value: unknown): void {
    if (!(name in DEFAULT_PAINT)) throw new Error(`unknown LoD2 paint property ${name}`)
    const v = value ?? DEFAULT_PAINT[name]
    this.compiled.set(name, compile(name, v, name.endsWith('color') ? 'color' : 'number'))
    ;(this.paint as Record<string, unknown>)[name] = v
    this.revision++
  }

  getPaintProperty(name: keyof Lod2Paint): unknown {
    return this.paint[name]
  }

  setFilter(filter: unknown): void {
    this.filterFn = filter == null ? null : featureFilter(filter as FilterSpecification, 'filter').filter
    this.revision++
  }

  /** True when some table value depends on zoom (re-evaluate on zoom change). */
  get zoomDependent(): boolean {
    for (const c of this.compiled.values()) if (c.kind === 'camera' || c.kind === 'composite') return true
    return false
  }

  /** The height scale at a zoom (feature-constant expressions only; data-driven scales use 1). */
  heightScale(zoom: number): number {
    const c = this.compiled.get('height-scale')!
    if (c.kind === 'source' || c.kind === 'composite') return 1
    const v = c.evaluate({ zoom })
    return typeof v === 'number' && Number.isFinite(v) ? Math.max(0, v) : 1
  }

  /**
   * Fill `table` (RGBA8, width `width`, 2 rows per `width` features: walls then roofs) for
   * `features`; filtered-out features get alpha 0, which the shaders discard.
   */
  evaluate(features: Feature[], zoom: number, width: number, table?: Uint8Array): Uint8Array {
    const rows = Math.max(1, Math.ceil(features.length / width)) * 2
    const out = table && table.length === width * rows * 4 ? table : new Uint8Array(width * rows * 4)
    const g = { zoom }
    const rc = this.compiled.get('roof-color')!
    const ro = this.compiled.get('roof-opacity')!
    const wc = this.compiled.get('wall-color')!
    const wo = this.compiled.get('wall-opacity')!
    const put = (i: number, c: unknown, o: unknown) => {
      const col = c as { r: number; g: number; b: number; a: number } | undefined
      const op = typeof o === 'number' ? Math.max(0, Math.min(1, o)) : 1
      out[i] = Math.round((col?.r ?? 0.5) * 255)
      out[i + 1] = Math.round((col?.g ?? 0.5) * 255)
      out[i + 2] = Math.round((col?.b ?? 0.5) * 255)
      out[i + 3] = Math.round((col?.a ?? 1) * op * 255)
    }
    for (let k = 0; k < features.length; k++) {
      const f = { type: 'Polygon', id: features[k].id, properties: features[k].properties }
      const row = Math.floor(k / width) * 2
      const col = k % width
      const wall = ((row * width) + col) * 4
      const roof = (((row + 1) * width) + col) * 4
      if (this.filterFn && !this.filterFn(g, { ...f, type: 3 })) {
        out[wall + 3] = 0
        out[roof + 3] = 0
        continue
      }
      put(wall, wc.evaluate(g, f), wo.evaluate(g, f))
      put(roof, rc.evaluate(g, f), ro.evaluate(g, f))
    }
    return out
  }
}
