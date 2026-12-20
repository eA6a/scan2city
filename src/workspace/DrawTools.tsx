/**
 * Panels of the two editing tools: Draw (polylines and polygons on the point cloud and the models,
 * with snapping, constraints, measurements and DXF / GeoJSON export) and Push/pull (move a roof or a
 * wall of a scanned building along its normal).
 */
import { ArrowDownToLine, ArrowUpFromLine, Download, PencilRuler, Trash2, Undo2, X } from 'lucide-react'
import { useEffect, useState } from 'react'

import { PREVIEW_TILESETS } from '../scene/preview'

import { useStore } from '../store/useStore'
import { usePushFace, useBuildingEdits, samePush } from './buildingEdits'
import { enToLonLat, frameToEN } from './geo'
import { area3d, length3d, rise, sketchesToDxf, sketchesToGeoJson, useSketch, type Constraint, type SketchKind, type V3 } from './sketch'
import { useWorkspace } from './useWorkspace'

const glass = 'pointer-events-auto rounded-2xl bg-white/95 text-stone-800 shadow-lg ring-1 ring-black/5 backdrop-blur'

const STR = {
  en: {
    draw: 'Draw',
    push: 'Push / pull',
    close: 'Close',
    line: 'Polyline',
    polygon: 'Polygon',
    free: 'Free',
    level: 'Level',
    plumb: 'Plumb',
    layer: 'Layer',
    hint: 'Click the points or the models: a click snaps to the nearest scanned point and to corners already drawn. Double-click or Enter finishes, Backspace removes the last corner, Esc cancels.',
    corners: 'corners',
    length: 'Length',
    area: 'Area (3D / plan)',
    rise: 'Rise',
    finish: 'Finish',
    undo: 'Undo',
    drawings: (n: number) => `${n} drawings`,
    clearAll: 'Delete all',
    pushHint: 'Click a roof or a wall of a scanned building, then push it out or pull it in.',
    face: { roof: 'Roof', wall: 'Wall', floor: 'Floor' },
    building: 'Building',
    faceArea: 'Face area',
    by: 'Step (m)',
    pushed: 'Moved so far',
    undoFace: 'Put this face back',
    snapped: 'Last snap',
    snap: { point: 'scanned point', corner: 'corner', intersection: 'intersection', midpoint: 'midpoint', perpendicular: 'perpendicular', edge: 'edge', surface: 'surface', free: 'free' },
    edit: 'Edit',
    editing: (id: number) => `Editing #${id}`,
    editHint: 'Drag a corner to move it, or click it and then click where it goes (snaps as when drawing).',
    deleteCorner: 'Delete corner',
    insertCorner: 'Add corner after',
    done: 'Done',
  },
  ar: {
    draw: 'رسم',
    push: 'دفع / سحب',
    close: 'إغلاق',
    line: 'خط متعدد',
    polygon: 'مضلع',
    free: 'حر',
    level: 'أفقي',
    plumb: 'رأسي',
    layer: 'الطبقة',
    hint: 'انقر على النقاط أو النماذج: تلتصق النقرة بأقرب نقطة ممسوحة وبالزوايا المرسومة. النقر المزدوج أو Enter للإنهاء، Backspace لحذف آخر زاوية، Esc للإلغاء.',
    corners: 'زوايا',
    length: 'الطول',
    area: 'المساحة (ثلاثية / مسقط)',
    rise: 'فرق الارتفاع',
    finish: 'إنهاء',
    undo: 'تراجع',
    drawings: (n: number) => `${n} رسومات`,
    clearAll: 'احذف الكل',
    pushHint: 'انقر على سقف أو جدار مبنى ممسوح، ثم ادفعه للخارج أو اسحبه للداخل.',
    face: { roof: 'سقف', wall: 'جدار', floor: 'أرضية' },
    building: 'المبنى',
    faceArea: 'مساحة الوجه',
    by: 'الخطوة (م)',
    pushed: 'الإزاحة حتى الآن',
    undoFace: 'أعد هذا الوجه',
    snapped: 'آخر التقاط',
    snap: { point: 'نقطة ممسوحة', corner: 'زاوية', intersection: 'تقاطع', midpoint: 'منتصف ضلع', perpendicular: 'عمودي', edge: 'ضلع', surface: 'سطح', free: 'حر' },
    edit: 'تعديل',
    editing: (id: number) => `تعديل #${id}`,
    editHint: 'اسحب الزاوية لنقلها، أو انقر عليها ثم انقر حيث تذهب (مع الالتقاط كما في الرسم).',
    deleteCorner: 'احذف الزاوية',
    insertCorner: 'أضف زاوية بعدها',
    done: 'تم',
  },
}

const fmt = (v: number, d = 2) => v.toLocaleString('en', { minimumFractionDigits: d, maximumFractionDigits: d })

function save(name: string, body: string, type: string) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([body], { type }))
  a.download = name
  a.click()
  URL.revokeObjectURL(a.href)
}

function Header({ title, icon, close }: { title: string; icon: React.ReactNode; close: string }) {
  return (
    <div className="flex items-center gap-2">
      {icon}
      <span className="text-sm font-bold">{title}</span>
      <button onClick={() => useWorkspace.getState().setTool('inspect')} className="ms-auto rounded-full p-1 hover:bg-stone-100" aria-label={close} title={close}>
        <X size={14} />
      </button>
    </div>
  )
}

function Choice<T extends string>({ value, options, onChange }: { value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <div className="flex rounded-lg bg-stone-900/5 p-0.5">
      {options.map(([v, label]) => (
        <button key={v} onClick={() => onChange(v)} aria-pressed={value === v} className={`flex-1 rounded-md px-1.5 py-1 text-[11px] font-semibold ${value === v ? 'bg-white shadow-sm' : 'text-stone-500'}`}>
          {label}
        </button>
      ))}
    </div>
  )
}

export function DrawPanel() {
  const t = STR[useStore((s) => s.lang)]
  const tool = useWorkspace((s) => s.tool)
  const anchor = useWorkspace((s) => s.anchor)
  const { kind, layer, constraint, draft, sketches, set, undo, finish, cancel, remove, clear, lastSnap, editing, vertex, edit, deleteVertex, insertVertex } = useSketch()
  const editingSketch = sketches.find((s) => s.id === editing)
  // the tileset's projected CRS (EPSG code and the source coordinates of the local origin), for CAD
  const [projected, setProjected] = useState<{ epsg: number; origin: [number, number, number] } | null>(null)
  useEffect(() => {
    if (tool !== 'draw' || projected || !PREVIEW_TILESETS[0]) return
    fetch(PREVIEW_TILESETS[0])
      .then((r) => r.json())
      .then((ts) => ts?.crs?.projected && setProjected(ts.crs.projected))
      .catch(() => {})
  }, [tool, projected])
  useEffect(() => {
    if (tool !== 'draw') return
    const key = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement)?.tagName === 'INPUT') return
      if (useSketch.getState().editing != null) {
        if (e.key === 'Delete' || e.key === 'Backspace') deleteVertex()
        else if (e.key === 'Escape' || e.key === 'Enter') edit(null)
        return
      }
      if (e.key === 'Enter') finish()
      else if (e.key === 'Escape') cancel()
      else if (e.key === 'Backspace') undo()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [tool, finish, cancel, undo, deleteVertex, edit])
  if (tool !== 'draw') return null
  const closed = kind === 'polygon'
  const a = closed && draft.length > 2 ? area3d(draft) : null
  // easting, northing, height in the tileset's projected CRS (x east, -z grid north); else local metres
  const toEN = (p: V3): V3 => (projected ? [projected.origin[0] + p[0], projected.origin[1] - p[2], projected.origin[2] + p[1]] : [p[0], -p[2], p[1]])
  const toLonLat = (p: V3): V3 => (anchor ? [...enToLonLat(anchor, ...frameToEN(anchor, p[0], p[2])), p[1]] : [p[0], -p[2], p[1]])
  return (
    <div className={`${glass} flex w-72 flex-col gap-2.5 p-3`} data-draw>
      <Header title={t.draw} icon={<PencilRuler size={15} className="text-blue-600" />} close={t.close} />
      <Choice<SketchKind> value={kind} onChange={(v) => set({ kind: v })} options={[['line', t.line], ['polygon', t.polygon]]} />
      <Choice<Constraint> value={constraint} onChange={(v) => set({ constraint: v })} options={[['none', t.free], ['level', t.level], ['plumb', t.plumb]]} />
      <label className="flex items-center gap-2 text-[11px] text-stone-500">
        {t.layer}
        <input value={layer} onChange={(e) => set({ layer: e.target.value })} className="flex-1 rounded-md border border-stone-200 px-2 py-1 text-xs text-stone-800" dir="ltr" data-draw-layer />
      </label>
      <p className="text-[11px] leading-snug text-stone-500">{t.hint}</p>
      <div className="grid grid-cols-2 gap-x-3 text-xs" dir="ltr" data-draw-values>
        <span className="text-stone-500">{t.length}</span>
        <span className="text-end font-semibold tabular-nums">{draft.length > 1 ? `${fmt(length3d(draft, closed))} m` : '—'}</span>
        {closed && <span className="text-stone-500">{t.area}</span>}
        {closed && <span className="text-end font-semibold tabular-nums">{a ? `${fmt(a.area, 1)} / ${fmt(a.plan, 1)} m²` : '—'}</span>}
        <span className="text-stone-500">{t.rise}</span>
        <span className="text-end font-semibold tabular-nums">{draft.length > 1 ? `${fmt(rise(draft))} m` : '—'}</span>
        <span className="text-stone-500">{t.snapped}</span>
        <span className="text-end font-semibold" data-draw-snap>{t.snap[lastSnap]}</span>
      </div>
      {editingSketch && (
        <div className="flex flex-col gap-2 rounded-lg bg-amber-50 p-2 ring-1 ring-amber-200" data-draw-editing>
          <div className="text-xs font-semibold">{t.editing(editingSketch.id)}</div>
          <p className="text-[11px] text-stone-600">{t.editHint}</p>
          <label className="flex items-center gap-2 text-[11px] text-stone-500">
            {t.layer}
            <input
              value={editingSketch.layer}
              onChange={(e) => useSketch.setState((s) => ({ sketches: s.sketches.map((k) => (k.id === editingSketch.id ? { ...k, layer: e.target.value } : k)) }))}
              className="flex-1 rounded-md border border-stone-200 px-2 py-1 text-xs text-stone-800"
              dir="ltr"
            />
          </label>
          <div className="grid grid-cols-2 gap-2 text-xs">
            <button onClick={deleteVertex} disabled={vertex == null} className="rounded-lg bg-white px-2 py-1 font-semibold ring-1 ring-stone-200 disabled:opacity-40" data-delete-corner>
              {t.deleteCorner}
            </button>
            <button onClick={insertVertex} disabled={vertex == null} className="rounded-lg bg-white px-2 py-1 font-semibold ring-1 ring-stone-200 disabled:opacity-40" data-insert-corner>
              {t.insertCorner}
            </button>
          </div>
          <button onClick={() => edit(null)} className="rounded-lg bg-stone-900 py-1 text-xs font-semibold text-white" data-edit-done>
            {t.done}
          </button>
        </div>
      )}
      <div className="flex items-center gap-2 text-xs">
        <span className="text-stone-500">
          {draft.length} {t.corners}
        </span>
        <button onClick={undo} disabled={!draft.length} className="ms-auto flex items-center gap-1 rounded-lg px-2 py-1 hover:bg-stone-100 disabled:opacity-40">
          <Undo2 size={12} /> {t.undo}
        </button>
        <button onClick={finish} disabled={draft.length < (closed ? 3 : 2)} className="rounded-lg bg-stone-900 px-2.5 py-1 font-semibold text-white disabled:opacity-40" data-draw-finish>
          {t.finish}
        </button>
      </div>
      {sketches.length > 0 && (
        <div className="border-t border-stone-100 pt-2" data-drawings>
          <div className="mb-1 flex items-center text-[11px] font-semibold text-stone-600">
            {t.drawings(sketches.length)}
            <button onClick={clear} className="ms-auto text-stone-400 hover:text-red-600" title={t.clearAll}>
              <Trash2 size={12} />
            </button>
          </div>
          <div className="max-h-32 overflow-auto text-[11px]" dir="ltr">
            {sketches.map((s) => (
              <div key={s.id} className="flex items-center gap-2 py-0.5">
                <span className="text-stone-400">#{s.id}</span>
                <span className="truncate">{s.layer}</span>
                <span className="ms-auto tabular-nums">{s.kind === 'polygon' ? `${fmt(area3d(s.points).area, 1)} m²` : `${fmt(length3d(s.points, false))} m`}</span>
                <button onClick={() => edit(editing === s.id ? null : s.id)} className={`rounded px-1 ${editing === s.id ? 'bg-amber-400 text-white' : 'text-blue-600 hover:bg-blue-50'}`} data-edit-sketch={s.id}>
                  {t.edit}
                </button>
                <button onClick={() => remove(s.id)} className="text-stone-400 hover:text-red-600" aria-label="delete">
                  <X size={11} />
                </button>
              </div>
            ))}
          </div>
          <div className="mt-2 grid grid-cols-2 gap-2">
            <button onClick={() => save('drawings.dxf', sketchesToDxf(sketches, toEN), 'application/dxf')} className="flex items-center justify-center gap-1 rounded-lg bg-stone-900/5 py-1.5 text-xs font-semibold hover:bg-stone-900/10" data-draw-dxf>
              <Download size={12} /> DXF{projected ? ` · EPSG:${projected.epsg}` : ''}
            </button>
            <button onClick={() => save('drawings.geojson', sketchesToGeoJson(sketches, toLonLat), 'application/geo+json')} className="flex items-center justify-center gap-1 rounded-lg bg-stone-900/5 py-1.5 text-xs font-semibold hover:bg-stone-900/10" data-draw-geojson>
              <Download size={12} /> GeoJSON
            </button>
          </div>
        </div>
      )}
    </div>
  )
}

export function PushPanel() {
  const t = STR[useStore((s) => s.lang)]
  const tool = useWorkspace((s) => s.tool)
  const { face, step, set } = usePushFace()
  const edit = useBuildingEdits((s) => (face ? s.edits[face.building] : undefined))
  const push = useBuildingEdits((s) => s.push)
  if (tool !== 'push') return null
  const done = face ? (edit?.pushes ?? []).find((p) => samePush(p, face))?.by ?? 0 : 0
  return (
    <div className={`${glass} flex w-72 flex-col gap-2.5 p-3`} data-push>
      <Header title={t.push} icon={<ArrowUpFromLine size={15} className="text-violet-600" />} close={t.close} />
      <p className="text-[11px] leading-snug text-stone-500">{t.pushHint}</p>
      {face && (
        <>
          <div className="grid grid-cols-2 gap-x-3 text-xs" data-push-face>
            <span className="text-stone-500">{t.building}</span>
            <span className="text-end font-semibold" dir="ltr">
              {face.building} · {t.face[face.kind]}
            </span>
            <span className="text-stone-500">{t.faceArea}</span>
            <span className="text-end font-semibold tabular-nums" dir="ltr">{fmt(face.area, 1)} m²</span>
            <span className="text-stone-500">{t.pushed}</span>
            <span className="text-end font-semibold tabular-nums" dir="ltr" data-push-done>{fmt(done)} m</span>
          </div>
          <label className="flex items-center gap-2 text-[11px] text-stone-500">
            {t.by}
            <input type="number" step={0.1} value={step} onChange={(e) => Number.isFinite(e.target.valueAsNumber) && set({ step: e.target.valueAsNumber })} className="flex-1 rounded-md border border-stone-200 px-2 py-1 text-xs text-stone-800" dir="ltr" />
          </label>
          <div className="grid grid-cols-2 gap-2">
            <button onClick={() => push(face.building, face, -step)} className="flex items-center justify-center gap-1 rounded-lg bg-stone-900/5 py-1.5 text-xs font-semibold hover:bg-stone-900/10" data-push-in>
              <ArrowDownToLine size={13} /> −{step} m
            </button>
            <button onClick={() => push(face.building, face, step)} className="flex items-center justify-center gap-1 rounded-lg bg-stone-900 py-1.5 text-xs font-semibold text-white hover:bg-stone-700" data-push-out>
              <ArrowUpFromLine size={13} /> +{step} m
            </button>
          </div>
          {done !== 0 && (
            <button onClick={() => push(face.building, face, -done)} className="flex items-center justify-center gap-1 rounded-lg bg-stone-100 py-1.5 text-xs font-semibold hover:bg-stone-200">
              <Undo2 size={12} /> {t.undoFace}
            </button>
          )}
        </>
      )}
    </div>
  )
}
