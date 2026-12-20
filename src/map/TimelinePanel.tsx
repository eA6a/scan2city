/**
 * Timeline panel for the map view: pick two epochs (A, B) from public/gis/<site>/timeline.json and
 * compare them by swipe (a second MapLibre map, camera-synced, clipped at a draggable divider) or diff
 * (GPU heatmap of |A−B| for rasters; added/removed/changed buildings for vector epochs).
 */
import type { FeatureCollection } from 'geojson'
import * as maplibregl from 'maplibre-gl'
import { useEffect, useRef, useState } from 'react'

import { useStore } from '../store/useStore'
import { DIFF_COLORS, createDiffRenderer, diffVector, dividerFromPointer, epochStyle, loadTimeline, swipeClip, type Epoch, type FC, type Timeline } from './timeline'

const T = {
  en: { title: 'Timeline', off: 'Off', swipe: 'Swipe', diff: 'Diff', a: 'A (before)', b: 'B (after)', none: 'No timeline.json for this site', added: 'added', removed: 'removed', changed: 'changed', mixed: 'Diff needs two epochs of the same kind', heat: 'pixel difference' },
  ar: { title: 'الخط الزمني', off: 'إيقاف', swipe: 'سحب', diff: 'فرق', a: 'أ (قبل)', b: 'ب (بعد)', none: 'لا يوجد timeline.json لهذا الموقع', added: 'مضاف', removed: 'محذوف', changed: 'متغير', mixed: 'الفرق يتطلب فترتين من النوع نفسه', heat: 'فرق البكسل' },
}
type Mode = 'off' | 'swipe' | 'diff'

/** A bare camera-synced MapLibre map showing one or more epochs. */
function auxMap(container: HTMLElement, main: maplibregl.Map, epochs: Epoch[], prefix: string, preserve = false) {
  const sources: Record<string, unknown> = {}
  const layers: unknown[] = [{ id: 'bg', type: 'background', paint: { 'background-color': '#eef0ec' } }]
  for (const e of epochs) {
    const s = epochStyle(e, prefix)
    sources[s.sourceId] = s.source
    layers.push(...s.layers)
  }
  const m = new maplibregl.Map({
    container,
    style: { version: 8, sources, layers } as maplibregl.StyleSpecification,
    center: main.getCenter(), zoom: main.getZoom(), bearing: main.getBearing(), pitch: main.getPitch(),
    interactive: false, attributionControl: false,
    canvasContextAttributes: { preserveDrawingBuffer: preserve },
  } as maplibregl.MapOptions)
  const sync = () => m.jumpTo({ center: main.getCenter(), zoom: main.getZoom(), bearing: main.getBearing(), pitch: main.getPitch() })
  main.on('move', sync)
  return { m, dispose: () => { main.off('move', sync); m.remove() } }
}

export default function TimelinePanel({ map, siteBase, site }: { map: maplibregl.Map | null; siteBase: string; site: string }) {
  const lang = useStore((s) => s.lang)
  const t = T[lang === 'ar' ? 'ar' : 'en']
  const [tl, setTl] = useState<Timeline | null>(null)
  const [mode, setMode] = useState<Mode>('off')
  const [ia, setA] = useState(0)
  const [ib, setB] = useState(1)
  const [ratio, setRatio] = useState(0.5)
  const [counts, setCounts] = useState<{ added: number; removed: number; changed: number } | null>(null)
  const overlay = useRef<HTMLDivElement>(null)
  const auxA = useRef<HTMLDivElement>(null)
  const auxB = useRef<HTMLDivElement>(null)
  const heat = useRef<HTMLCanvasElement>(null)

  useEffect(() => { void loadTimeline(siteBase, site).then((x) => { setTl(x); setB(Math.min(1, x.epochs.length - 1)) }) }, [siteBase, site])

  const A = tl?.epochs[ia], B = tl?.epochs[ib]
  const vectorDiff = mode === 'diff' && A?.kind === 'vector' && B?.kind === 'vector'
  const rasterDiff = mode === 'diff' && A?.kind === 'raster' && B?.kind === 'raster'

  // swipe: A drawn into the main map (under LoD2), B in a clipped overlay map
  useEffect(() => {
    if (!map || !A || !B || mode !== 'swipe' || !auxB.current) return
    const s = epochStyle(A, 'tl-a')
    const before = map.getLayer('lod2') ? 'lod2' : undefined
    map.addSource(s.sourceId, s.source as maplibregl.SourceSpecification)
    for (const l of s.layers) map.addLayer(l as maplibregl.LayerSpecification, before)
    const aux = auxMap(auxB.current, map, [B], 'tl-b')
    return () => {
      aux.dispose()
      if (!map.getStyle()) return
      for (const l of s.layers) if (map.getLayer(l.id as string)) map.removeLayer(l.id as string)
      if (map.getSource(s.sourceId)) map.removeSource(s.sourceId)
    }
  }, [map, mode, A, B])

  // raster diff: two hidden maps rendered, uploaded to textures and differenced in a fragment shader
  useEffect(() => {
    if (!map || !A || !B || !rasterDiff || !auxA.current || !auxB.current || !heat.current) return
    const cv = heat.current
    const r = createDiffRenderer(cv)
    if (!r) return
    const a = auxMap(auxA.current, map, [A], 'tl-a', true)
    const b = auxMap(auxB.current, map, [B], 'tl-b', true)
    const frame = () => {
      const src = a.m.getCanvas()
      if (cv.width !== src.width || cv.height !== src.height) { cv.width = src.width; cv.height = src.height }
      r.upload(0, src)
      r.upload(1, b.m.getCanvas())
      r.draw(2)
    }
    a.m.on('render', frame)
    b.m.on('render', frame)
    return () => { a.dispose(); b.dispose(); r.dispose() }
  }, [map, rasterDiff, A, B])

  // vector diff: one geojson layer on the main map coloured by status
  useEffect(() => {
    setCounts(null)
    if (!map || !A || !B || !vectorDiff) return
    let gone = false
    const get = (e: Epoch) => fetch((e.source as { data: string }).data).then((r) => r.json() as Promise<FC>)
    void Promise.all([get(A), get(B)]).then(([fa, fb]) => {
      if (gone || !map.getStyle()) return
      const keyA = A.idKey ?? 'id', keyB = B.idKey ?? 'id'
      // different id namespaces (e.g. LINZ building_id vs pipeline id): fall back to centroid matching
      const d = diffVector(fa, fb, { idKeyA: keyA, idKeyB: keyB, centroidMatch: keyA === keyB ? 0 : 6 })
      setCounts(d)
      map.addSource('tl-diff', { type: 'geojson', data: d.features as FeatureCollection, attribution: [A.attribution, B.attribution].join(' · ') })
      const color = ['match', ['get', 'diff'], 'added', DIFF_COLORS.added, 'removed', DIFF_COLORS.removed, 'changed', DIFF_COLORS.changed, '#9aa3ab'] as maplibregl.ExpressionSpecification
      map.addLayer({ id: 'tl-diff-f', type: 'fill', source: 'tl-diff', paint: { 'fill-color': color, 'fill-opacity': ['case', ['==', ['get', 'diff'], 'same'], 0.15, 0.6] } } as maplibregl.LayerSpecification)
      map.addLayer({ id: 'tl-diff-l', type: 'line', source: 'tl-diff', paint: { 'line-color': color, 'line-width': 1.2 } } as maplibregl.LayerSpecification)
    })
    return () => {
      gone = true
      if (!map.getStyle()) return
      for (const id of ['tl-diff-f', 'tl-diff-l']) if (map.getLayer(id)) map.removeLayer(id)
      if (map.getSource('tl-diff')) map.removeSource('tl-diff')
    }
  }, [map, vectorDiff, A, B])

  const drag = (ev: React.PointerEvent) => {
    const el = overlay.current
    if (!el) return
    ;(ev.target as HTMLElement).setPointerCapture(ev.pointerId)
    const rect = el.getBoundingClientRect()
    const move = (e: PointerEvent) => setRatio(dividerFromPointer(e.clientX, rect.left, rect.width))
    const up = () => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up) }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', up)
  }

  const label = (e: Epoch) => `${e.date} · ${lang === 'ar' ? e.label.ar : e.label.en}`
  return (
    <>
      <div ref={overlay} className="pointer-events-none absolute inset-0" data-timeline-overlay={mode}>
        {mode === 'swipe' && (
          <>
            <div ref={auxB} className="absolute inset-0" style={{ clipPath: swipeClip(ratio) }} />
            <div className="pointer-events-auto absolute inset-y-0 w-1 -translate-x-1/2 cursor-ew-resize bg-white shadow" style={{ left: `${ratio * 100}%` }} onPointerDown={drag} data-swipe-divider />
          </>
        )}
        {rasterDiff && (
          <>
            {/* rendered but invisible sources of the heatmap */}
            <div ref={auxA} className="absolute inset-0" style={{ opacity: 0 }} />
            <div ref={auxB} className="absolute inset-0" style={{ opacity: 0 }} />
            <canvas ref={heat} className="absolute inset-0 h-full w-full" />
          </>
        )}
      </div>
      <div className="pointer-events-auto absolute bottom-8 left-2 w-60 rounded bg-white/90 p-2 text-[11px] text-stone-700 shadow" dir={lang === 'ar' ? 'rtl' : 'ltr'} data-timeline-panel>
        <div className="mb-1 flex items-center justify-between font-semibold">
          <span>{t.title}</span>
          <span className="flex gap-1">
            {(['off', 'swipe', 'diff'] as Mode[]).map((m) => (
              <button key={m} className={`rounded px-1.5 ${mode === m ? 'bg-stone-700 text-white' : 'bg-stone-200'}`} onClick={() => setMode(m)}>{t[m]}</button>
            ))}
          </span>
        </div>
        {!tl?.epochs.length ? (
          <div className="text-stone-500">{t.none}</div>
        ) : (
          <>
            {([[t.a, ia, setA], [t.b, ib, setB]] as const).map(([name, v, set]) => (
              <label key={name} className="mb-1 flex items-center gap-1">
                <span className="w-16 shrink-0">{name}</span>
                <select className="min-w-0 flex-1 rounded border px-1" value={v} onChange={(e) => set(Number(e.target.value))}>
                  {tl.epochs.map((e, i) => <option key={e.id} value={i}>{label(e)}</option>)}
                </select>
              </label>
            ))}
            {mode === 'diff' && !vectorDiff && !rasterDiff && <div className="text-amber-700">{t.mixed}</div>}
            {rasterDiff && <div className="h-2 rounded" style={{ background: 'linear-gradient(90deg,#2b83ba,#ffffbf,#d7191c)' }} title={t.heat} />}
            {counts && (
              <div className="flex gap-2">
                {(['added', 'removed', 'changed'] as const).map((k) => (
                  <span key={k}><i className="me-0.5 inline-block h-2 w-2 rounded-sm" style={{ background: DIFF_COLORS[k] }} />{counts[k]} {t[k]}</span>
                ))}
              </div>
            )}
            {mode !== 'off' && A && B && <div className="mt-1 text-[9px] text-stone-500">{A.attribution}{A.attribution !== B.attribution ? ` · ${B.attribution}` : ''}</div>}
            {tl.errors.length > 0 && <div className="mt-1 text-[9px] text-red-600">{tl.errors.join('; ')}</div>}
          </>
        )}
      </div>
    </>
  )
}
