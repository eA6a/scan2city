/**
 * The workspace shell over a site: top bar (site, 3D / Map, tools, upload, language), the layer
 * panel, the inspector of the selected feature, and the active view (the 3D scene underneath, or
 * the MapLibre map over it). Both views share layers, selection and camera (useWorkspace).
 */
import { AnimatePresence, motion } from 'framer-motion'
import { ArrowUpFromLine, Box, ChevronDown, PencilRuler, Eye, EyeOff, Focus, Crosshair, Download, HelpCircle, Layers, Map as MapIcon, MousePointer2, PenLine, Ruler, Search as SearchIcon, Undo2, X } from 'lucide-react'
import { lazy, Suspense, useEffect, useState, type ReactNode } from 'react'

import { LAYERS, useGis } from '../gis/gis'
import { FACADE_CREDIT } from '../mpt/facade'
import { PREVIEW_CREDIT, PREVIEW_GIS, PREVIEW_LOD2, SITE } from '../scene/preview'
import { STREET_CREDIT } from '../scene/streetKit'
import { useStore } from '../store/useStore'
import { FIELDS, GIS_STR } from '../ui/GisPanel'
import { LangToggle } from '../ui/LangToggle'
import { EngineeringButton, EngineeringPanel } from '../ui/EngineeringPanel'
import { LidarUploadButton } from '../ui/LidarUpload'
import { loadBuildings } from './buildings'
import { TimePanel, TimeToggle } from './TimePanel'
import { focusBuilding } from './focus'
import { gpuBudget, useGpuBudget } from './gpuBudget'
import { useBuildingVis, type BuildingModel } from './buildingVis'
import { isIdentity, NO_EDIT, useBuildingEdits } from './buildingEdits'
import { DrawPanel, PushPanel } from './DrawTools'
import { geoToPose, poseToGeo } from './geo'
import { heightBetween, pathLength, planArea, useMeasure, type MeasureMode } from './measure'
import { cameraBridge, useWorkspace, type LayerId, type Lod2Theme, type View } from './useWorkspace'

const ValidationPanel = lazy(() => import('../map/ValidationPanel'))
const MapView = lazy(() => import('../map/MapView'))

const STR = {
  en: {
    site: 'Site',
    view3d: '3D',
    viewMap: 'Map',
    inspect: 'Inspect',
    annotate: 'Annotate',
    measure: 'Measure',
    drawTool: 'Draw',
    pushTool: 'Push/pull',
    distance: 'Distance',
    area: 'Area',
    vertical: 'Height',
    measureHint: { distance: 'Click points along a path', area: 'Click the corners of an area', height: 'Click two points (in 3D: e.g. ground, then roof)' } as Record<string, string>,
    noHeight: 'needs the 3D view',
    horizontal: 'horizontal',
    points: 'points',
    undo: 'Undo',
    clear: 'Clear',
    search: 'Building #',
    notFound: 'not found',
    layers: 'Layers',
    scene: '3D scene',
    map: 'Map',
    model3d: '3D model (LiDAR)',
    gis: 'GIS layers',
    lod2: 'LoD2 buildings',
    linzCheck: 'LINZ check',
    basemap: 'Basemap (OSM)',
    onlyIn3d: 'Shown in the 3D view',
    onlyInMap: 'Shown in the map view',
    shape: 'Roof shape',
    height: 'Height',
    fit: 'Fit error',
    matched: 'matched',
    poor: 'poor IoU',
    missed: 'missed',
    false_positive: 'false positive',
    nothing: 'Click a building or feature to see its attributes',
    selected: 'Selection',
    annotateThis: 'Annotate this building',
    modelLidar: 'LiDAR',
    modelHybrid: 'Hybrid',
    modelLod2: 'LoD2',
    minDensity: 'LoD2 below',
    perM2: 'pts/m²',
    swappedN: (n: number) => `${n} buildings drawn as LoD2`,
    gpu: 'GPU memory',
    gpuNames: { env: 'Sky', tiles: '3D tiles', lod2: 'LoD2' } as Record<string, string>,
    hide: 'Hide',
    isolate: 'Isolate',
    unisolate: 'Show all',
    hiddenN: (n: number) => `${n} hidden · show`,
    editTitle: 'Edit building',
    east: 'East (m)',
    north: 'North (m)',
    turn: 'Turn (°)',
    heightPct: 'Height (%)',
    resetEdit: 'Undo edits',
    editedN: (n: number) => `${n} edited · undo all`,
    exportEdits: 'Save edits (JSON)',
    keys: 'Controls',
    close: 'Close',
    roofShapes: { flat: 'flat', gabled: 'gabled', hipped: 'hipped', skillion: 'skillion' } as Record<string, string>,
    from: { lod2: 'LoD2 map', 'linz-check': 'LINZ check', gis: 'GIS' } as Record<string, string>,
  },
  ar: {
    site: 'الموقع',
    view3d: 'ثلاثي الأبعاد',
    viewMap: 'خريطة',
    inspect: 'استعراض',
    annotate: 'تصنيف',
    measure: 'قياس',
    drawTool: 'رسم',
    pushTool: 'دفع/سحب',
    distance: 'مسافة',
    area: 'مساحة',
    vertical: 'ارتفاع',
    measureHint: { distance: 'انقر نقاطاً على طول المسار', area: 'انقر زوايا المساحة', height: 'انقر نقطتين (في ثلاثي الأبعاد: الأرض ثم السقف مثلاً)' } as Record<string, string>,
    noHeight: 'يتطلب العرض ثلاثي الأبعاد',
    horizontal: 'أفقياً',
    points: 'نقاط',
    undo: 'تراجع',
    clear: 'مسح',
    search: 'مبنى رقم',
    notFound: 'غير موجود',
    layers: 'الطبقات',
    scene: 'المشهد ثلاثي الأبعاد',
    map: 'الخريطة',
    model3d: 'النموذج ثلاثي الأبعاد (ليدار)',
    gis: 'طبقات GIS',
    lod2: 'مباني LoD2',
    linzCheck: 'مقارنة LINZ',
    basemap: 'خريطة الأساس (OSM)',
    onlyIn3d: 'تظهر في العرض ثلاثي الأبعاد',
    onlyInMap: 'تظهر في عرض الخريطة',
    shape: 'شكل السقف',
    height: 'الارتفاع',
    fit: 'خطأ المطابقة',
    matched: 'مطابق',
    poor: 'مطابقة ضعيفة',
    missed: 'مفقود',
    false_positive: 'زائد',
    nothing: 'انقر على مبنى أو عنصر لعرض بياناته',
    selected: 'العنصر المحدد',
    annotateThis: 'صنّف هذا المبنى',
    modelLidar: 'ليدار',
    modelHybrid: 'هجين',
    modelLod2: 'LoD2',
    minDensity: 'LoD2 تحت',
    perM2: 'نقطة/م²',
    swappedN: (n: number) => `${n} مبنى معروض بـ LoD2`,
    gpu: 'ذاكرة كرت الشاشة',
    gpuNames: { env: 'السماء', tiles: 'بلاطات 3D', lod2: 'LoD2' } as Record<string, string>,
    hide: 'إخفاء',
    isolate: 'عزل',
    unisolate: 'إظهار الكل',
    hiddenN: (n: number) => `${n} مخفي · إظهار`,
    editTitle: 'تعديل المبنى',
    east: 'شرقًا (م)',
    north: 'شمالًا (م)',
    turn: 'دوران (°)',
    heightPct: 'الارتفاع (%)',
    resetEdit: 'تراجع عن التعديل',
    editedN: (n: number) => `${n} معدّل · تراجع عن الكل`,
    exportEdits: 'حفظ التعديلات (JSON)',
    keys: 'التحكم',
    close: 'إغلاق',
    roofShapes: { flat: 'مسطح', gabled: 'جملوني', hipped: 'منحدر رباعي', skillion: 'مائل' } as Record<string, string>,
    from: { lod2: 'خريطة LoD2', 'linz-check': 'مقارنة LINZ', gis: 'GIS' } as Record<string, string>,
  },
}
type Str = (typeof STR)['en']

const glass = 'pointer-events-auto rounded-2xl bg-white/90 text-stone-800 shadow-lg ring-1 ring-black/5 backdrop-blur'

/** Switch views at the same place: the leaving view's camera becomes the shared one. */
export function switchView(to: View) {
  const ws = useWorkspace.getState()
  if (ws.view === to) return
  const h = typeof innerHeight === 'number' ? innerHeight : 800
  if (to === 'map') {
    const pose = cameraBridge.get?.()
    if (pose && ws.anchor) ws.setCamera(poseToGeo(ws.anchor, pose, h))
  } else {
    const pose = cameraBridge.get?.()
    if (ws.camera && ws.anchor && cameraBridge.set) cameraBridge.set(geoToPose(ws.anchor, ws.camera, h, pose?.target[1] ?? 0))
  }
  ws.setView(to)
}

function Segmented<T extends string>({ value, options, onChange }: { value: T; options: { value: T; label: ReactNode; icon?: ReactNode }[]; onChange: (v: T) => void }) {
  return (
    <div className="flex rounded-xl bg-stone-900/5 p-0.5">
      {options.map((o) => (
        <button
          key={o.value}
          onClick={() => onChange(o.value)}
          className={`flex items-center gap-1.5 rounded-[10px] px-3 py-1.5 text-xs font-semibold transition ${value === o.value ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500 hover:text-stone-800'}`}
          data-option={o.value}
        >
          {o.icon}
          {o.label}
        </button>
      ))}
    </div>
  )
}

function TopBar({ t }: { t: Str }) {
  const view = useWorkspace((s) => s.view)
  const tool = useWorkspace((s) => s.tool)
  const setTool = useWorkspace((s) => s.setTool)
  return (
    <div className={`${glass} flex items-center gap-3 px-3 py-2`} data-topbar>
      <div className="flex items-center gap-2 pe-1">
        <span className="grid h-7 w-7 place-items-center rounded-lg bg-emerald-700 text-white">
          <Crosshair size={15} />
        </span>
        <div className="leading-tight">
          <div className="text-[10px] text-stone-500">{t.site}</div>
          <div className="text-sm font-bold" dir="ltr">
            {SITE ?? '—'}
          </div>
        </div>
      </div>
      <div className="h-7 w-px bg-stone-200" />
      <Segmented
        value={view}
        onChange={switchView}
        options={[
          { value: '3d', label: t.view3d, icon: <Box size={14} /> },
          ...(PREVIEW_LOD2 ? [{ value: 'map' as const, label: t.viewMap, icon: <MapIcon size={14} /> }] : []),
        ]}
      />
      <Segmented
        value={tool}
        onChange={setTool}
        options={[
          { value: 'inspect', label: t.inspect, icon: <MousePointer2 size={14} /> },
          { value: 'annotate', label: t.annotate, icon: <PenLine size={14} /> },
          { value: 'measure', label: t.measure, icon: <Ruler size={14} /> },
          { value: 'draw', label: t.drawTool, icon: <PencilRuler size={14} /> },
          { value: 'push', label: t.pushTool, icon: <ArrowUpFromLine size={14} /> },
        ]}
      />
      <div className="flex-1" />
      {PREVIEW_LOD2 && <Search t={t} />}
      <TimeToggle />
      <EngineeringButton />
      <LidarUploadButton inline />
      <LangToggle className="rounded-lg px-2.5 py-1.5 text-xs text-stone-700 hover:bg-stone-900/5" />
    </div>
  )
}

/** Find a building by id: select it and fly the active view to it. */
function Search({ t }: { t: Str }) {
  const [q, setQ] = useState('')
  const [miss, setMiss] = useState(false)
  const go = async () => {
    const id = q.trim().replace(/^#/, '')
    if (!id) return
    const f = (await loadBuildings()).get(id)
    setMiss(!f)
    if (!f) return
    focusBuilding(id, f)
  }
  return (
    <form
      className={`flex items-center gap-1.5 rounded-lg px-2 py-1 ring-1 ${miss ? 'ring-red-300' : 'ring-stone-200'}`}
      onSubmit={(e) => {
        e.preventDefault()
        void go()
      }}
      data-search
    >
      <SearchIcon size={13} className="text-stone-400" />
      <input
        value={q}
        onChange={(e) => {
          setQ(e.target.value)
          setMiss(false)
        }}
        placeholder={t.search}
        inputMode="numeric"
        className="w-24 bg-transparent text-xs outline-none"
        dir="ltr"
      />
      {miss && <span className="text-[10px] text-red-500">{t.notFound}</span>}
    </form>
  )
}

const fmtLen = (m: number) => (m >= 1000 ? `${(m / 1000).toFixed(2)} km` : `${m.toFixed(m < 10 ? 2 : 1)} m`)

/** Distance, area and height in either view; points come from clicks on the model or the map. */
function MeasurePanel({ t }: { t: Str }) {
  const tool = useWorkspace((s) => s.tool)
  const { mode, points, setMode, undo, clear } = useMeasure()
  if (tool !== 'measure') return null
  const h = heightBetween(points)
  const value =
    mode === 'distance' ? (points.length > 1 ? fmtLen(pathLength(points)) : '—') : mode === 'area' ? (points.length > 2 ? `${planArea(points).toFixed(1)} m²` : '—') : h ? (h.dz == null ? t.noHeight : fmtLen(h.dz)) : '—'
  return (
    <div className={`${glass} flex w-72 flex-col gap-2.5 p-3`} data-measure>
      <div className="flex items-center gap-2">
        <Ruler size={15} className="text-orange-500" />
        <span className="text-sm font-bold">{t.measure}</span>
        <button onClick={() => useWorkspace.getState().setTool('inspect')} className="ms-auto rounded-full p-1 hover:bg-stone-100" aria-label={t.close} title={t.close}>
          <X size={14} />
        </button>
      </div>
      <Segmented<MeasureMode>
        value={mode}
        onChange={setMode}
        options={[
          { value: 'distance', label: t.distance },
          { value: 'area', label: t.area },
          { value: 'height', label: t.vertical },
        ]}
      />
      <div className="text-[11px] text-stone-500">{t.measureHint[mode]}</div>
      <div className="text-2xl font-bold tabular-nums" dir="ltr" data-measure-value>
        {value}
      </div>
      {mode === 'height' && h && (
        <div className="text-[11px] text-stone-500">
          {t.horizontal}: <span dir="ltr">{fmtLen(h.horizontal)}</span>
        </div>
      )}
      <div className="flex items-center gap-2 text-xs">
        <span className="text-stone-500">
          {points.length} {t.points}
        </span>
        <button onClick={undo} disabled={!points.length} className="ms-auto flex items-center gap-1 rounded-lg px-2 py-1 hover:bg-stone-100 disabled:opacity-40">
          <Undo2 size={12} /> {t.undo}
        </button>
        <button onClick={clear} disabled={!points.length} className="rounded-lg bg-stone-900 px-2.5 py-1 font-semibold text-white disabled:opacity-40">
          {t.clear}
        </button>
      </div>
    </div>
  )
}

/** How 3D draws buildings: LiDAR mesh, LoD2 from attributes, or LoD2 only where LiDAR is thin. */
function ModelMode({ t }: { t: Str }) {
  const { model, minDensity, swapped, setModel, setMinDensity } = useBuildingVis()
  return (
    <div className="flex flex-col gap-1.5 py-1" data-model-mode>
      <Segmented<BuildingModel>
        value={model}
        onChange={setModel}
        options={[
          { value: 'lidar', label: t.modelLidar },
          { value: 'hybrid', label: t.modelHybrid },
          { value: 'lod2', label: t.modelLod2 },
        ]}
      />
      {model === 'hybrid' && (
        <label className="flex items-center gap-2 text-[11px] text-stone-600">
          {t.minDensity}
          <input type="range" min={4} max={40} step={1} value={minDensity} onChange={(e) => setMinDensity(Number(e.target.value))} className="flex-1 accent-emerald-700" data-min-density />
          <span className="w-16 font-mono" dir="ltr">
            {minDensity} {t.perM2}
          </span>
        </label>
      )}
      {model !== 'lidar' && (
        <div className="text-[10px] text-stone-500" data-swapped>
          {t.swappedN(swapped.size)}
        </div>
      )}
    </div>
  )
}

function Row({ id, label, note, children }: { id: LayerId; label: string; note?: string; children?: ReactNode }) {
  const on = useWorkspace((s) => s.layers[id])
  const toggle = useWorkspace((s) => s.toggleLayer)
  return (
    <div data-layer={id}>
      <label className="flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-stone-900/5">
        <input type="checkbox" checked={on} onChange={() => toggle(id)} className="accent-emerald-700" />
        <span className="text-[13px] font-medium">{label}</span>
        {note && <span className="ms-auto text-[10px] text-stone-400">{note}</span>}
      </label>
      {on && children && <div className="ms-7 pb-1.5">{children}</div>}
    </div>
  )
}

function Legend({ items }: { items: [string, string][] }) {
  return (
    <div className="flex flex-wrap gap-x-2.5 gap-y-1 px-1 pt-1 text-[10px] text-stone-600">
      {items.map(([l, c]) => (
        <span key={l} className="flex items-center gap-1">
          <span className="h-2.5 w-2.5 rounded-sm" style={{ background: c }} />
          {l}
        </span>
      ))}
    </div>
  )
}

const THEME_LEGEND: Record<Lod2Theme, [string, string][]> = {
  shape: [
    ['flat', '#9aa3ab'],
    ['gabled', '#b5553c'],
    ['hipped', '#a0603f'],
    ['skillion', '#7b8794'],
    ['…', '#8a8a8a'],
  ],
  height: [
    ['3 m', '#2b83ba'],
    ['8 m', '#abdda4'],
    ['14 m', '#fdae61'],
    ['25 m', '#d7191c'],
  ],
  fit: [
    ['<0.15 m', '#1a9850'],
    ['0.3', '#fee08b'],
    ['0.5', '#fc8d59'],
    ['>0.5', '#d73027'],
  ],
}

/** The shared GPU budget: each consumer's use against its share (bar = share, fill = used). */
function GpuMeter({ t }: { t: Str }) {
  const { total, shares } = useGpuBudget()
  useEffect(() => {
    const id = window.setInterval(gpuBudget.refresh, 1000)
    return () => clearInterval(id)
  }, [])
  const mb = (b: number) => Math.round(b / gpuBudget.MB)
  const used = shares.reduce((s, x) => s + x.used, 0)
  return (
    <div className="px-3.5 py-2.5 text-xs" data-gpu-meter>
      <div className="mb-1.5 flex justify-between font-semibold">
        {t.gpu}
        <span className="font-mono text-stone-500" dir="ltr">
          {mb(used)} / {mb(total)} MB
        </span>
      </div>
      {shares.map((x) => (
        <div key={x.id} className={`mb-1 flex items-center gap-2 ${x.active ? '' : 'opacity-50'}`} data-gpu={x.id}>
          <span className="w-16 truncate">
            {t.gpuNames[x.id.split(':')[0]] ?? x.label}
          </span>
          <div className="relative h-1.5 flex-1 overflow-hidden rounded bg-stone-200">
            <div className="absolute inset-y-0 start-0 bg-stone-300" style={{ width: `${(100 * x.share) / total}%` }} />
            <div className="absolute inset-y-0 start-0 bg-emerald-600" style={{ width: `${(100 * Math.min(x.used, x.share)) / total}%` }} />
          </div>
          <span className="w-16 text-end font-mono text-[10px] text-stone-500" dir="ltr">
            {mb(x.used)}/{mb(x.share)}
          </span>
        </div>
      ))}
    </div>
  )
}

function LayersPanel({ t }: { t: Str }) {
  const lang = useStore((s) => s.lang)
  const view = useWorkspace((s) => s.view)
  const open = useWorkspace((s) => s.layersOpen)
  const setOpen = useWorkspace((s) => s.setLayersOpen)
  const theme = useWorkspace((s) => s.lod2Theme)
  const setTheme = useWorkspace((s) => s.setLod2Theme)
  const gis = useGis()
  const g = GIS_STR[lang]
  const section = (title: string, active: boolean, hint: string, body: ReactNode) => (
    <div className={`px-1.5 py-1.5 ${active ? '' : 'opacity-55'}`}>
      <div className="flex items-center px-2 pb-0.5 text-[10px] font-bold uppercase tracking-wide text-stone-400">
        {title}
        {!active && <span className="ms-auto font-normal normal-case tracking-normal">{hint}</span>}
      </div>
      {body}
    </div>
  )
  return (
    <div className={`${glass} w-72 overflow-hidden`} data-layers-panel>
      <button onClick={() => setOpen(!open)} className="flex w-full items-center gap-2 px-3.5 py-2.5 text-sm font-bold">
        <Layers size={16} className="text-emerald-700" /> {t.layers}
        <ChevronDown size={15} className={`ms-auto text-stone-400 transition ${open ? '' : '-rotate-90 rtl:rotate-90'}`} />
      </button>
      {open && (
        <div className="max-h-[calc(100vh-11rem)] divide-y divide-stone-100 overflow-auto border-t border-stone-100">
          {section(
            t.scene,
            view === '3d',
            t.onlyIn3d,
            <>
              <Row id="model3d" label={t.model3d}>
                <ModelMode t={t} />
              </Row>
              {PREVIEW_GIS.length > 0 && (
                <Row id="gis" label={t.gis}>
                  {LAYERS.map(({ key, color }) => (
                    <label key={key} className="flex cursor-pointer items-center gap-2 rounded-md px-1 py-0.5 text-xs hover:bg-stone-900/5" data-gis-layer={key}>
                      <input type="checkbox" checked={gis.visible[key]} onChange={() => gis.toggle(key)} className="accent-emerald-700" />
                      <span className="h-2.5 w-2.5 rounded-sm" style={{ background: color }} />
                      {g[key]}
                    </label>
                  ))}
                </Row>
              )}
            </>,
          )}
          {PREVIEW_LOD2 &&
            section(
              t.map,
              view === 'map',
              t.onlyInMap,
              <>
                <Row id="lod2" label={t.lod2}>
                  <Segmented value={theme} onChange={setTheme} options={(['shape', 'height', 'fit'] as const).map((k) => ({ value: k, label: t[k] }))} />
                  <Legend items={THEME_LEGEND[theme].map(([l, c]) => [t.roofShapes[l] ?? l, c] as [string, string])} />
                </Row>
                <Row id="linzCheck" label={t.linzCheck}>
                  <Legend
                    items={[
                      [t.matched, '#1a9850'],
                      [t.poor, '#fdae61'],
                      [t.missed, '#d73027'],
                      [t.false_positive, '#7b3294'],
                    ]}
                  />
                </Row>
                <Row id="basemap" label={t.basemap} />
              </>,
            )}
          <GpuMeter t={t} />
        </div>
      )}
    </div>
  )
}

const fmt = (v: unknown) => (typeof v === 'number' ? (Number.isInteger(v) ? v.toLocaleString('en') : v.toFixed(2)) : String(v))

/** The annotation panel, in either view: picks come from the shared selection (3D model or map). */
function Annotate() {
  const tool = useWorkspace((s) => s.tool)
  const sel = useWorkspace((s) => s.selection)
  if (tool !== 'annotate' || !PREVIEW_LOD2) return null
  const id = sel && (sel.source === 'lod2' || sel.source === 'model3d') ? sel.id : null
  return (
    <Suspense fallback={null}>
      <ValidationPanel metadataUrl={PREVIEW_LOD2} pickedId={id} onClose={() => useWorkspace.getState().setTool('inspect')} />
    </Suspense>
  )
}

/** Hide or isolate the building in every view. */
function VisButtons({ t, id }: { t: Str; id: string }) {
  const { isolated, hide, isolate } = useBuildingVis()
  const btn = 'flex flex-1 items-center justify-center gap-1.5 rounded-lg bg-stone-100 px-2 py-1.5 text-xs font-semibold hover:bg-stone-200'
  return (
    <div className="flex gap-2 border-t border-stone-100 p-2" data-vis-buttons>
      <button className={btn} onClick={() => hide(id)} data-vis-hide>
        <EyeOff size={13} /> {t.hide}
      </button>
      <button className={btn} onClick={() => isolate(isolated === id ? null : id)} data-vis-isolate>
        <Focus size={13} /> {isolated === id ? t.unisolate : t.isolate}
      </button>
    </div>
  )
}

/** Move, turn and resize the selected scanned building; the tiles move with it. */
function EditButtons({ t, id }: { t: Str; id: string }) {
  const e = useBuildingEdits((s) => s.edits[id]) ?? NO_EDIT
  const { edit, clear } = useBuildingEdits()
  const field = 'w-full rounded-md border border-stone-200 bg-white px-2 py-1 text-xs'
  const step = (label: string, value: number, change: (v: number) => void, by: number, attr: string) => (
    <label className="flex flex-col gap-0.5 text-[10px] text-stone-500">
      {label}
      <div className="flex items-center gap-1" dir="ltr">
        <button className="rounded bg-stone-100 px-1.5 text-xs hover:bg-stone-200" onClick={() => change(+(value - by).toFixed(3))} aria-label={`${label} -`}>−</button>
        <input className={field} type="number" step={by} value={value} onChange={(ev) => Number.isFinite(ev.target.valueAsNumber) && change(ev.target.valueAsNumber)} data-edit={attr} />
        <button className="rounded bg-stone-100 px-1.5 text-xs hover:bg-stone-200" onClick={() => change(+(value + by).toFixed(3))} aria-label={`${label} +`}>+</button>
      </div>
    </label>
  )
  return (
    <div className="border-t border-stone-100 p-2" data-edit-building>
      <h4 className="mb-1 text-[11px] font-semibold text-stone-600">{t.editTitle}</h4>
      <div className="grid grid-cols-2 gap-2">
        {step(t.east, e.east, (v) => edit(id, { east: v }), 1, 'east')}
        {step(t.north, e.north, (v) => edit(id, { north: v }), 1, 'north')}
        {step(t.turn, e.turn, (v) => edit(id, { turn: v }), 5, 'turn')}
        {step(t.heightPct, Math.round(e.height * 100), (v) => edit(id, { height: Math.max(0.05, v / 100) }), 10, 'height')}
      </div>
      {!isIdentity(e) && (
        <button onClick={() => clear(id)} className="mt-2 flex w-full items-center justify-center gap-1.5 rounded-lg bg-stone-100 px-2 py-1.5 text-xs font-semibold hover:bg-stone-200" data-edit-reset>
          <Undo2 size={13} /> {t.resetEdit}
        </button>
      )}
    </div>
  )
}

/** While buildings are edited: a chip to save the edits as JSON or undo them all. */
function EditChip({ t }: { t: Str }) {
  const { edits, pivots, clearAll } = useBuildingEdits()
  const n = Object.keys(edits).length
  if (!n) return null
  const save = () => {
    const body = JSON.stringify({ frame: 'tileset local metres: x east, y up, z south', edits: Object.entries(edits).map(([id, e]) => ({ building_id: id, pivot: pivots[id] ?? null, ...e })) }, null, 2)
    const a = document.createElement('a')
    a.href = URL.createObjectURL(new Blob([body], { type: 'application/json' }))
    a.download = 'building-edits.json'
    a.click()
    URL.revokeObjectURL(a.href)
  }
  return (
    <div className="flex gap-1.5 self-end">
      <button onClick={save} className={`${glass} flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold`} data-edits-save>
        <Download size={13} /> {t.exportEdits}
      </button>
      <button onClick={clearAll} className={`${glass} flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold`} data-edits-chip>
        <Undo2 size={13} /> {t.editedN(n)}
      </button>
    </div>
  )
}

/** While buildings are hidden or one is isolated: a chip that brings them all back. */
function VisChip({ t }: { t: Str }) {
  const { hidden, isolated, reset } = useBuildingVis()
  if (!hidden.length && isolated == null) return null
  return (
    <button onClick={reset} className={`${glass} flex items-center gap-1.5 self-end px-3 py-1.5 text-xs font-semibold`} data-vis-chip>
      <Eye size={13} /> {isolated != null ? t.unisolate : t.hiddenN(hidden.length)}
    </button>
  )
}

function Inspector({ t }: { t: Str }) {
  const lang = useStore((s) => s.lang)
  const view = useWorkspace((s) => s.view)
  const tool = useWorkspace((s) => s.tool)
  const ws = useWorkspace((s) => s.selection)
  const gisSel = useGis((s) => s.selected)
  // the view's own selection: GIS features in 3D, map features on the map
  const sel = view === '3d' && gisSel ? (gisSel ? { source: 'gis', id: gisSel.props.id == null ? null : String(gisSel.props.id), props: gisSel.props, layer: gisSel.layer } : null) : ws ? { ...ws, layer: null } : null
  if (tool === 'annotate') return null
  const close = () => (view === '3d' ? useGis.getState().select(null) : useWorkspace.getState().select(null))
  const building = sel && sel.id != null && (sel.source !== 'gis' || sel.layer === 'buildings')
  const annotate = () => {
    if (!sel?.id) return
    useWorkspace.getState().select({ source: sel.source === 'gis' ? 'lod2' : sel.source, id: sel.id, props: sel.props })
    useWorkspace.getState().setTool('annotate')
  }
  return (
    <AnimatePresence>
      {sel && (
        <motion.div initial={{ opacity: 0, y: -6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -6 }} className={`${glass} w-72 overflow-hidden`} data-inspector>
          <div className="flex items-center gap-2 border-b border-stone-100 px-3.5 py-2.5">
            {sel.layer && <span className="h-3 w-3 rounded-sm" style={{ background: LAYERS.find((l) => l.key === sel.layer)?.color }} />}
            <span className="text-sm font-bold">{sel.layer ? GIS_STR[lang][sel.layer] : (t.from[sel.source] ?? t.selected)}</span>
            {sel.id != null && (
              <span className="font-mono text-[11px] text-stone-500" dir="ltr">
                #{sel.id}
              </span>
            )}
            <button onClick={close} className="ms-auto rounded-full p-1 hover:bg-stone-100" aria-label={t.close} title={t.close}>
              <X size={14} />
            </button>
          </div>
          <div className="max-h-[50vh] overflow-auto">
            <table className="w-full text-xs">
              <tbody>
                {Object.entries(sel.props)
                  .filter(([k]) => k !== 'tile')
                  .map(([k, v]) => (
                    <tr key={k} className="border-t border-stone-50 first:border-0">
                      <td className="px-3.5 py-1 text-stone-500">{FIELDS[k]?.[lang] ?? k}</td>
                      <td className="px-3.5 py-1 text-end font-medium" dir="ltr">
                        {fmt(listed(v))}
                        {FIELDS[k]?.unit ? ` ${FIELDS[k].unit}` : ''}
                      </td>
                    </tr>
                  ))}
              </tbody>
            </table>
          </div>
          {building && sel.id != null && <VisButtons t={t} id={sel.id} />}
          {building && sel.id != null && (sel.source === 'model3d' || sel.source === 'lod2') && <EditButtons t={t} id={sel.id} />}
          {building && PREVIEW_LOD2 && (
            <div className="border-t border-stone-100 p-2">
              <button onClick={annotate} className="flex w-full items-center justify-center gap-1.5 rounded-lg bg-stone-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-stone-800">
                <PenLine size={13} /> {t.annotateThis}
              </button>
            </div>
          )}
        </motion.div>
      )}
    </AnimatePresence>
  )
}

const KEYS = {
  ar: [
    ['سحب يسار', 'تحريك'],
    ['سحب يمين', 'تدوير وإمالة'],
    ['العجلة', 'تقريب'],
    ['W A S D', 'تنقّل'],
    ['Q / E', 'استدارة 45°'],
    ['R / F', 'إمالة'],
    ['Home', 'البداية'],
  ],
  en: [
    ['Left drag', 'Pan'],
    ['Right drag', 'Rotate & tilt'],
    ['Wheel', 'Zoom'],
    ['W A S D', 'Move'],
    ['Q / E', 'Turn 45°'],
    ['R / F', 'Tilt'],
    ['Home', 'Reset'],
  ],
}

function Footer({ t }: { t: Str }) {
  const lang = useStore((s) => s.lang)
  const view = useWorkspace((s) => s.view)
  const [keys, setKeys] = useState(false)
  return (
    <div className="flex items-end justify-between gap-3 text-xs">
      <div className="flex flex-col items-start gap-2">
        {view === '3d' && keys && (
          <div className="pointer-events-auto grid grid-cols-[auto_auto] gap-x-3 gap-y-1 rounded-xl bg-stone-900/75 px-3.5 py-3 text-white shadow-lg backdrop-blur">
            {KEYS[lang].map(([k, v]) => (
              <div key={k} className="contents">
                <kbd className="rounded bg-white/15 px-1.5 py-0.5 font-mono text-[11px]">{k}</kbd>
                <span className="self-center opacity-90">{v}</span>
              </div>
            ))}
          </div>
        )}
        {view === '3d' && (
          <button onClick={() => setKeys((k) => !k)} className={`${glass} flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold`} data-keys-toggle>
            <HelpCircle size={14} /> {t.keys}
          </button>
        )}
      </div>
      {view === '3d' && (
        <div className="rounded-md bg-white/75 px-2 py-1 text-[10px] text-stone-600 backdrop-blur" dir="ltr">
          {PREVIEW_CREDIT} · {FACADE_CREDIT} · {STREET_CREDIT}
        </div>
      )}
    </div>
  )
}

export function Workspace() {
  const lang = useStore((s) => s.lang)
  const t = STR[lang]
  const view = useWorkspace((s) => s.view)
  return (
    <>
      <Suspense fallback={null}>{view === 'map' && PREVIEW_LOD2 && <MapView url={PREVIEW_LOD2} />}</Suspense>
      <div className="pointer-events-none absolute inset-0 z-30 flex flex-col gap-3 p-3" data-workspace>
        <TopBar t={t} />
        <div className="flex min-h-0 flex-1 items-start justify-between gap-3">
          <LayersPanel t={t} />
          <div className="flex h-full min-h-0 items-start gap-3">
            <div id="workspace-side" className="flex flex-col gap-3">
              <VisChip t={t} />
              <EditChip t={t} />
              <Inspector t={t} />
              <Annotate />
              <MeasurePanel t={t} />
              <DrawPanel />
              <PushPanel />
              <TimePanel />
            </div>
            <EngineeringPanel />
          </div>
        </div>
        <Footer t={t} />
      </div>
    </>
  )
}

/** A list the converter stores as JSON text (walls, openings, photos of a building) shows as its count. */
export function listed(v: unknown): unknown {
  if (typeof v !== 'string' || !v.startsWith('[')) return v
  try {
    const list = JSON.parse(v)
    return Array.isArray(list) ? list.length : v
  } catch {
    return v
  }
}
