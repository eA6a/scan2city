/**
 * Map view of the workspace: MapLibre GL JS with the LoD2 custom layer over an OSM basemap.
 * Layers, LoD2 theme, tool and selection come from the workspace store (src/workspace), so the
 * shell's layer panel and inspector drive this view as they drive the 3D scene. Roofs and walls are
 * styled with MapLibre expressions and restyled live (`setPaintProperty`).
 */
import 'maplibre-gl/dist/maplibre-gl.css'

import * as maplibregl from 'maplibre-gl'
import { useEffect, useRef, useState } from 'react'

import { loadBuildings } from '../workspace/buildings'
import { useMeasure } from '../workspace/measure'
import { useWorkspace, type Lod2Theme } from '../workspace/useWorkspace'
import { useSkyDerived } from '../scene/skyDerived'
import { useSky, type Weather } from '../workspace/sky'
import { claims } from '../workspace/intent'
import { lod2Filter, useBuildingVis } from '../workspace/buildingVis'
import { frameClock } from '../workspace/frameClock'
import { gpuBudget } from '../workspace/gpuBudget'
import { createLod2Layer, type Lod2Layer, type Lod2Stats } from './lod2/lod2Layer'
import { DEFAULT_PAINT } from './lod2/style'
import { useAnnotation } from './ValidationPanel'
import TimelinePanel from './TimelinePanel'

maplibregl.setWorkerUrl(new URL('maplibre-gl/dist/maplibre-gl-worker.mjs', import.meta.url).href)

export const LOD2_THEMES: Record<Lod2Theme, { roof: unknown; wall: unknown; legend: [string, string][] }> = {
  shape: {
    roof: DEFAULT_PAINT['roof-color'],
    wall: DEFAULT_PAINT['wall-color'],
    legend: [
      ['flat', '#9aa3ab'],
      ['gabled', '#b5553c'],
      ['hipped', '#a0603f'],
      ['skillion', '#7b8794'],
      ['other', '#8a8a8a'],
    ],
  },
  height: {
    roof: ['interpolate', ['linear'], ['get', 'height'], 3, '#2b83ba', 8, '#abdda4', 14, '#fdae61', 25, '#d7191c'],
    wall: ['interpolate', ['linear'], ['get', 'height'], 3, '#d6e6f2', 25, '#f6d2c4'],
    legend: [
      ['3 m', '#2b83ba'],
      ['8 m', '#abdda4'],
      ['14 m', '#fdae61'],
      ['25 m', '#d7191c'],
    ],
  },
  fit: {
    roof: ['step', ['coalesce', ['get', 'roof:fit_rmse'], 0], '#1a9850', 0.15, '#fee08b', 0.3, '#fc8d59', 0.5, '#d73027'],
    wall: '#e8e4dc',
    legend: [
      ['< 0.15 m', '#1a9850'],
      ['0.3 m', '#fee08b'],
      ['0.5 m', '#fc8d59'],
      ['> 0.5 m', '#d73027'],
    ],
  },
}

export const CHECK_COLORS: [string, string][] = [
  ['matched', '#1a9850'],
  ['poor', '#fdae61'],
  ['missed', '#d73027'],
  ['false_positive', '#7b3294'],
]

/** Night darkening, haze and falling rain/snow over the map (visual only). */
function WeatherVeil({ night, weather }: { night: number; weather: Weather }) {
  const haze = { clear: 0, cloudy: 0.18, fog: 0.55, rain: 0.25, snow: 0.3 }[weather]
  const fall = weather === 'rain' || weather === 'snow'
  return (
    <div className="pointer-events-none absolute inset-0" data-weather-veil={weather}>
      <div className="absolute inset-0" style={{ background: '#0b1430', opacity: 0.55 * night, mixBlendMode: 'multiply' }} />
      <div className="absolute inset-0" style={{ background: weather === 'snow' ? '#eef2f6' : '#c9d0d6', opacity: haze * (1 - 0.6 * night) }} />
      {fall && (
        <div
          className="absolute inset-0"
          style={{
            opacity: weather === 'snow' ? 0.8 : 0.35,
            backgroundImage:
              weather === 'snow'
                ? 'radial-gradient(circle, #fff 1.2px, transparent 1.6px), radial-gradient(circle, #fff 0.8px, transparent 1.2px)'
                : 'repeating-linear-gradient(100deg, transparent 0 9px, #b8c7d6 9px 10px, transparent 10px 23px)',
            backgroundSize: weather === 'snow' ? '60px 60px, 37px 37px' : '40px 90px',
            animation: `${weather === 'snow' ? 'veil-snow 6s' : 'veil-rain 0.5s'} linear infinite`,
          }}
        />
      )}
      <style>{'@keyframes veil-rain{to{background-position:-16px 90px}}@keyframes veil-snow{to{background-position:12px 60px,-8px 37px}}'}</style>
    </div>
  )
}

export default function MapView({ url }: { url: string }) {
  const host = useRef<HTMLDivElement>(null)
  const layer = useRef<Lod2Layer | null>(null)
  const [map, setMap] = useState<maplibregl.Map | null>(null)
  const [stats, setStats] = useState<Lod2Stats | null>(null)
  const layers = useWorkspace((s) => s.layers)
  const theme = useWorkspace((s) => s.lod2Theme)
  const ann = useAnnotation()
  const measure = useMeasure()
  const tool = useWorkspace((s) => s.tool)
  const selection = useWorkspace((s) => s.selection)
  const focus = useWorkspace((s) => s.focus)
  const sky = useSkyDerived()
  const weather = useSky((s) => s.weather)

  // time of day: the LoD2 shader's sun follows the computed sun
  useEffect(() => {
    if (!map) return
    const l = layer.current
    if (!sky) return void l?.setSun({ azimuth: 315, elevation: 50, ambient: 1, direct: 1, tint: [1, 1, 1] })
    const day = 1 - sky.look.night
    const n = sky.look.night
    l?.setSun({ azimuth: sky.azimuth, elevation: sky.elevation, ambient: 0.35 + 0.65 * day, direct: sky.look.sunIntensity / 3.3, tint: [1 - 0.45 * n, 1 - 0.35 * n, 1 - 0.1 * n] })
  }, [map, sky])

  useEffect(() => {
    if (!host.current) return
    let m: maplibregl.Map | null = null
    let timer = 0
    let cancelled = false
    void fetch(url)
      .then((r) => r.json())
      .then((meta: { center?: number[] }) => {
        if (cancelled || !host.current) return
        const cam = useWorkspace.getState().camera
        m = new maplibregl.Map({
          container: host.current,
          style: {
            version: 8,
            sources: {
              osm: { type: 'raster', tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'], tileSize: 256, maxzoom: 19, attribution: '© OpenStreetMap contributors' },
            },
            layers: [
              { id: 'bg', type: 'background', paint: { 'background-color': '#eef0ec' } },
              { id: 'osm', type: 'raster', source: 'osm', paint: { 'raster-saturation': -0.6, 'raster-opacity': 0.85 } },
            ],
          },
          center: cam ? [cam.lon, cam.lat] : meta.center ? [meta.center[0], meta.center[1]] : [0, 0],
          zoom: cam ? Math.min(20, Math.max(12, cam.zoom)) : 16.5,
          pitch: cam ? cam.pitch : 55,
          bearing: cam ? cam.bearing : -20,
          maxPitch: 75,
          attributionControl: { compact: true },
          canvasContextAttributes: { antialias: true },
        } as maplibregl.MapOptions)
        m.addControl(new maplibregl.NavigationControl({ visualizePitch: true }), 'bottom-right')
        const report = () => {
          const c = m!.getCenter()
          useWorkspace.getState().setCamera({ lon: c.lng, lat: c.lat, zoom: m!.getZoom(), bearing: m!.getBearing(), pitch: m!.getPitch() })
        }
        frameClock.map = m
        m.on('moveend', report)
        m.on('load', () => {
          // the GPU buffers are sized from the shared budget; later changes move a soft cap inside them
          const spec = { id: 'lod2', view: 'map' as const, weight: 2, min: 16 * gpuBudget.MB, max: 256 * gpuBudget.MB }
          const l = createLod2Layer({ url, memoryMB: Math.max(32, Math.floor(gpuBudget.shareOf(spec) / gpuBudget.MB)) })
          layer.current = l
          m!.addLayer(l)
          const unBudget = gpuBudget.register({ ...spec, label: 'LoD2', max: Math.min(spec.max, l.capacity), used: () => l.gpuBytes, apply: (b) => l.setMemoryLimit(b) })
          m!.once('remove', unBudget)
          const busy = () => l.stats.pending > 0 || (useWorkspace.getState().layers.lod2 && l.stats.tiles === 0)
          frameClock.busy.add(busy)
          m!.once('remove', () => frameClock.busy.delete(busy))
          const f = lod2Filter(useBuildingVis.getState())
          if (f) l.setFilter(f)
          report()
          setMap(m)
          if (import.meta.env.DEV) Object.assign(window, { lod2: l, lod2map: m })
        })
        m.on('click', (e) => {
          if (claims('surface')) return useMeasure.getState().add({ lon: e.lngLat.lng, lat: e.lngLat.lat, h: null })
          // validation layers answer their own clicks (when the tool lets them)
          if (claims('validation') && m!.getLayer('linz-check') && m!.getLayoutProperty('linz-check', 'visibility') !== 'none' && m!.queryRenderedFeatures(e.point, { layers: ['linz-check'] }).length) return
          if (!claims('building')) return
          void layer.current?.queryFeature(e.point.x, e.point.y).then(async (f) => {
            const ws = useWorkspace.getState()
            if (!f) return ws.select(null)
            const id = f.properties.id ?? f.id
            // a roof part answers for its whole building
            const whole = f.properties.part == null ? undefined : (await loadBuildings()).get(String(id))
            const props = { ...(whole?.properties ?? f.properties) }
            ws.select({ source: 'lod2', id: id == null ? null : String(id), props: { id, tile: f.tile, ...props } })
          })
        })
        timer = window.setInterval(() => layer.current && setStats({ ...layer.current.stats }), 500)
      })
    return () => {
      cancelled = true
      clearInterval(timer)
      layer.current = null
      setMap(null)
      if (frameClock.map === m) frameClock.map = null
      m?.remove()
    }
  }, [url])

  // hidden / isolated buildings (shared with the 3D view)
  useEffect(() => {
    if (!map) return
    const apply = (v: Parameters<typeof lod2Filter>[0]) => layer.current?.setFilter(lod2Filter(v))
    return useBuildingVis.subscribe(apply)
  }, [map])

  // layer visibility
  useEffect(() => {
    if (!map) return
    const vis = (id: string, on: boolean) => map.getLayer(id) && map.setLayoutProperty(id, 'visibility', on ? 'visible' : 'none')
    vis('osm', layers.basemap)
    if (layer.current) vis(layer.current.id, layers.lod2)
    vis('linz-check', layers.linzCheck)
    vis('linz-check-line', layers.linzCheck)
  }, [map, layers])

  // LoD2 theme
  useEffect(() => {
    if (!map || !layer.current) return
    layer.current.setPaintProperty('roof-color', LOD2_THEMES[theme].roof)
    layer.current.setPaintProperty('wall-color', LOD2_THEMES[theme].wall)
  }, [map, theme])

  // `mpt validate --reference` output next to the tiles, loaded the first time it is shown
  useEffect(() => {
    if (!map || !layers.linzCheck || map.getSource('linz-check')) return
    const errUrl = new URL('../validation/validation_reference.geojson', new URL(url, location.href)).href
    void fetch(errUrl).then(async (r) => {
      if (!r.ok || r.headers.get('content-type')?.includes('text/html') || map.getSource('linz-check')) return
      map.addSource('linz-check', { type: 'geojson', data: await r.json() })
      const color = ['match', ['get', 'status'], ...CHECK_COLORS.flat(), '#888888']
      const below = layer.current?.id
      map.addLayer({ id: 'linz-check', type: 'fill', source: 'linz-check', paint: { 'fill-color': color as never, 'fill-opacity': 0.35 } }, below)
      map.addLayer({ id: 'linz-check-line', type: 'line', source: 'linz-check', paint: { 'line-color': color as never, 'line-width': 1.5 } }, below)
      map.on('click', 'linz-check', (e) => {
        const f = e.features?.[0]
        if (f && claims('validation')) useWorkspace.getState().select({ source: 'linz-check', id: f.properties.id == null ? null : String(f.properties.id), props: { ...f.properties } })
      })
    })
  }, [map, layers.linzCheck, url])

  // annotation overlay: labelled footprints, the pick and its ridge line (the panel lives in the shell)
  useEffect(() => {
    if (!map) return
    const sel = { type: 'FeatureCollection', features: [
      ...(ann.footprint ? [{ type: 'Feature', geometry: ann.footprint, properties: { kind: 'footprint' } }] : []),
      ...(ann.ridge ? [{ type: 'Feature', geometry: { type: 'LineString', coordinates: ann.ridge }, properties: { kind: 'ridge' } }] : []),
    ] }
    for (const [id, data] of [['labels', ann.labels], ['label-sel', sel]] as const) {
      const src = map.getSource(id) as maplibregl.GeoJSONSource | undefined
      if (src) src.setData(data as never)
      else map.addSource(id, { type: 'geojson', data: data as never })
    }
    if (!map.getLayer('labels-line')) {
      map.addLayer({ id: 'labels-line', type: 'line', source: 'labels', paint: { 'line-color': ['case', ['coalesce', ['get', 'not_building'], false], '#555555', '#2166ac'], 'line-width': 2, 'line-dasharray': [2, 1] } })
      map.addLayer({ id: 'label-sel-line', type: 'line', source: 'label-sel', paint: { 'line-color': ['match', ['get', 'kind'], 'ridge', '#e7298a', '#ffd400'], 'line-width': ['match', ['get', 'kind'], 'ridge', 4, 3] } })
    }
  }, [map, ann])

  // workspace overlays: the selected building and the measure tool
  const setGeo = (id: string, data: unknown) => {
    if (!map) return
    const src = map.getSource(id) as maplibregl.GeoJSONSource | undefined
    if (src) src.setData(data as never)
    else map.addSource(id, { type: 'geojson', data: data as never })
  }
  useEffect(() => {
    if (!map) return
    let alive = true
    const id = selection?.id
    void (id && selection.source !== 'linz-check' ? loadBuildings() : Promise.resolve(new Map())).then((idx) => {
      if (!alive) return
      const f = id ? idx.get(id) : undefined
      setGeo('ws-sel', { type: 'FeatureCollection', features: f && tool !== 'annotate' ? [{ type: 'Feature', geometry: f.geometry, properties: {} }] : [] })
      if (!map.getLayer('ws-sel-line')) map.addLayer({ id: 'ws-sel-line', type: 'line', source: 'ws-sel', paint: { 'line-color': '#22d3ee', 'line-width': 3 } })
    })
    return () => {
      alive = false
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, selection, tool])

  useEffect(() => {
    if (!map) return
    const pts = tool === 'measure' ? measure.points.map((p) => [p.lon, p.lat]) : []
    const ring = measure.mode === 'area' && pts.length > 2 ? [...pts, pts[0]] : pts
    setGeo('ws-measure', {
      type: 'FeatureCollection',
      features: [
        ...(measure.mode === 'area' && pts.length > 2 ? [{ type: 'Feature', geometry: { type: 'Polygon', coordinates: [ring] }, properties: {} }] : []),
        ...(ring.length > 1 ? [{ type: 'Feature', geometry: { type: 'LineString', coordinates: ring }, properties: {} }] : []),
        ...pts.map((c) => ({ type: 'Feature', geometry: { type: 'Point', coordinates: c }, properties: {} })),
      ],
    })
    if (!map.getLayer('ws-measure-line')) {
      map.addLayer({ id: 'ws-measure-fill', type: 'fill', source: 'ws-measure', filter: ['==', ['geometry-type'], 'Polygon'], paint: { 'fill-color': '#f97316', 'fill-opacity': 0.2 } })
      map.addLayer({ id: 'ws-measure-line', type: 'line', source: 'ws-measure', filter: ['==', ['geometry-type'], 'LineString'], paint: { 'line-color': '#f97316', 'line-width': 3 } })
      map.addLayer({ id: 'ws-measure-pt', type: 'circle', source: 'ws-measure', filter: ['==', ['geometry-type'], 'Point'], paint: { 'circle-color': '#f97316', 'circle-radius': 4, 'circle-stroke-color': '#fff', 'circle-stroke-width': 1.5 } })
    }
    map.getCanvas().style.cursor = tool === 'measure' ? 'crosshair' : ''
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, measure, tool])

  // search: fly to the found building
  useEffect(() => {
    if (map && focus) map.flyTo({ center: [focus.lon, focus.lat], zoom: Math.max(map.getZoom(), 18.5), duration: 1200 })
  }, [map, focus])

  return (
    <div className="absolute inset-0 bg-stone-100" dir="ltr" data-map-view>
      <div ref={host} style={{ position: 'absolute', inset: 0 }} />
      {sky && <WeatherVeil night={sky.look.night} weather={weather} />}
      <TimelinePanel map={map} siteBase={url.replace(/[^/]*\/[^/]*$/, '')} site={url.match(/gis\/([^/]+)\//)?.[1] ?? ''} />
      {stats && (
        <div className="pointer-events-none absolute bottom-2 start-2 rounded bg-white/70 px-1.5 py-0.5 font-mono text-[10px] text-stone-600" data-lod2-stats>
          {stats.tiles} tiles · {stats.features} bldg · {(stats.triangles / 1000).toFixed(0)}k tri · {(stats.gpuBytes / 1048576).toFixed(1)} MB
          {stats.pending ? ` · loading ${stats.pending}` : ''}
        </div>
      )}
    </div>
  )
}
