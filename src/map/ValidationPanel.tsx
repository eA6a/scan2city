/**
 * Manual LoD2 labels: pick a building in the map view, correct its roof shape, ridge direction and
 * heights, or flag it ("footprint wrong", "not a building"). Labels are saved through
 * `POST /api/gis/labels` to `public/gis/<site>/labels.geojson` and scored with
 * `mpt validate --labels`. The footprint comes from the site's buildings.geojson (by id).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { create } from 'zustand'

import { loadBuildings } from '../workspace/buildings'
import { corrected, features, fit, predict, rankQueue, type Candidate, type Reference } from '../workspace/activeLearning'
import { focusBuilding } from '../workspace/focus'
import { useStore } from '../store/useStore'

const AL = {
  en: { next: 'Suggested next', go: 'Next', auto: 'jump to the next after saving', model: (n: number, k: number) => `learned from ${n} labels · ${k} corrected`, pWrong: 'P(model wrong)', why: { fit: 'roof fit', sparse: 'few points', complex: 'complex roof', planes: 'planes ≠ shape', footprint: 'LINZ footprint', small: 'small', tall: 'tall' } as Record<string, string> },
  ar: { next: 'المقترح التالي', go: 'التالي', auto: 'انتقل للتالي بعد الحفظ', model: (n: number, k: number) => `تعلّم من ${n} وسم · ${k} مصحَّح`, pWrong: 'احتمال خطأ النموذج', why: { fit: 'خطأ ملاءمة السقف', sparse: 'نقاط قليلة', complex: 'سقف معقد', planes: 'الأسطح ≠ الشكل', footprint: 'مخطط LINZ', small: 'صغير', tall: 'مرتفع' } as Record<string, string> },
}

/** Panel strings (the active-learning queue strings are in `AL`). */
const T = {
  en: { title: 'Validation labels', labelled: 'labelled', click: 'click a building', building: 'building', shape: 'roof shape', ridge: 'ridge direction', eave: 'eave height (m)', roofH: 'roof height (m)', fpWrong: 'footprint wrong', notBuilding: 'not a building', note: 'note', save: 'Save label', remove: 'Remove', close: 'Close', score: 'Score', shapes: { flat: 'flat', skillion: 'skillion', gabled: 'gabled', hipped: 'hipped', 'half-hipped': 'half-hipped', mansard: 'mansard', pyramidal: 'pyramidal', complex: 'complex' } as Record<string, string>, noSite: 'no site in the tileset URL', labelsErr: 'labels', noBuildings: 'buildings.geojson not found next to the tiles', before: 'labelled before', noFootprint: 'footprint not found for this id', saving: 'saving…', notSaved: 'not saved', saved: (n: unknown) => `saved · ${n} labels` },
  ar: { title: 'وسوم التحقق', labelled: 'موسوم', click: 'انقر على مبنى', building: 'المبنى', shape: 'شكل السقف', ridge: 'اتجاه الذروة', eave: 'ارتفاع الحافة (م)', roofH: 'ارتفاع السقف (م)', fpWrong: 'المخطط خاطئ', notBuilding: 'ليس مبنى', note: 'ملاحظة', save: 'حفظ الوسم', remove: 'إزالة', close: 'إغلاق', score: 'التقييم', shapes: { flat: 'مسطح', skillion: 'مائل بسطح واحد', gabled: 'جملوني', hipped: 'منحدر رباعي', 'half-hipped': 'نصف منحدر', mansard: 'مانسارد', pyramidal: 'هرمي', complex: 'معقد' } as Record<string, string>, noSite: 'لا يوجد موقع في رابط البلاطات', labelsErr: 'الوسوم', noBuildings: 'لم يُعثر على buildings.geojson بجوار البلاطات', before: 'موسوم سابقاً', noFootprint: 'لم يُعثر على مخطط لهذا المعرّف', saving: 'جارٍ الحفظ…', notSaved: 'لم يُحفظ', saved: (n: unknown) => `تم الحفظ · ${n} وسم` },
}

/** LINZ comparison per tested building id (validation/validation_reference.geojson), if present */
function loadReference(metadataUrl: string): Promise<Reference> {
  return fetch(new URL('../validation/validation_reference.geojson', new URL(metadataUrl, location.href)).href)
    .then((r) => (r.ok ? r.json() : { features: [] }))
    .then((fc: FC) => {
      const m: Reference = new Map()
      for (const f of fc.features) {
        const p = f.properties
        if (p.tested != null) m.set(String(p.tested), { iou: typeof p.iou === 'number' ? p.iou : null, status: String(p.status) })
      }
      return m
    })
    .catch(() => new Map())
}

export type Geometry = { type: 'Polygon' | 'MultiPolygon'; coordinates: number[][][] | number[][][][] }
export type Feature = { type: 'Feature'; geometry: Geometry; properties: Record<string, unknown> }
export type FC = { type: 'FeatureCollection'; features: Feature[] }

/** What the open panel shows, for each view to draw: labelled footprints, the pick and its ridge (lon/lat). */
export const useAnnotation = create<{ labels: FC; footprint: Geometry | null; ridge: number[][] | null }>(() => ({ labels: { type: 'FeatureCollection', features: [] }, footprint: null, ridge: null }))

export const ROOF_SHAPES = ['flat', 'skillion', 'gabled', 'hipped', 'half-hipped', 'mansard', 'pyramidal', 'complex']
const FIELDS = ['roof:shape', 'roof:direction', 'roof:height', 'height', 'footprint_wrong', 'not_building', 'note'] as const
const EMPTY: FC = { type: 'FeatureCollection', features: [] }

/** `/gis/<site>/mlt/metadata.json` -> `<site>` */
export function siteOf(metadataUrl: string): string | null {
  return /\/gis\/([^/?#]+)\//.exec(new URL(metadataUrl, location.href).pathname)?.[1] ?? null
}

export function outerRing(g: Geometry): number[][] {
  return (g.type === 'Polygon' ? g.coordinates[0] : (g.coordinates as number[][][][])[0][0]) as number[][]
}

/** A line through the footprint centre along `deg` (compass azimuth), as long as the footprint. */
export function ridgeLine(g: Geometry, deg: number): number[][] {
  const ring = outerRing(g)
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity]
  for (const [x, y] of ring) [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)]
  const [cx, cy] = [(x0 + x1) / 2, (y0 + y1) / 2]
  const k = Math.cos((cy * Math.PI) / 180)
  const half = 0.4 * Math.hypot((x1 - x0) * k, y1 - y0)
  const a = (deg * Math.PI) / 180
  const [dx, dy] = [(Math.sin(a) * half) / k, Math.cos(a) * half]
  return [
    [cx - dx, cy - dy],
    [cx + dx, cy + dy],
  ]
}

export default function ValidationPanel({ metadataUrl, pickedId, onClose }: { metadataUrl: string; pickedId: string | null; onClose: () => void }) {
  const site = siteOf(metadataUrl)
  const [labels, setLabels] = useState<FC>(EMPTY)
  const [draft, setDraft] = useState<Record<string, unknown> | null>(null)
  const [status, setStatus] = useState('')
  const buildings = useRef<Map<string, Feature> | null>(null)
  const [footprint, setFootprint] = useState<Feature | null>(null)
  const [loaded, setLoaded] = useState(false)
  const [ref, setRef] = useState<Reference>(new Map())
  const [auto, setAuto] = useState(true)
  const lang = useStore((st) => st.lang)
  const a = AL[lang === 'ar' ? 'ar' : 'en']
  const t = T[lang === 'ar' ? 'ar' : 'en']
  const tRef = useRef(t)
  tRef.current = t
  useEffect(() => void loadReference(metadataUrl).then(setRef), [metadataUrl])

  // active learning: refit on the labels, rank what to label next
  const learn = useMemo(() => {
    const b = buildings.current
    if (!loaded || !b) return null
    const samples = labels.features.flatMap((l) => {
      const m = b.get(String(l.properties.id))
      return m ? [{ x: features(m.properties, ref), y: corrected(m.properties, l.properties) ? 1 : 0 }] : []
    })
    const w = fit(samples)
    const done = new Set(labels.features.map((l) => String(l.properties.id)))
    return { w, n: samples.length, k: samples.filter((x) => x.y).length, queue: rankQueue(b, done, w, ref, 6) }
  }, [labels, loaded, ref])
  const goTo = (c: Candidate | undefined) => {
    const f = c && buildings.current?.get(c.id)
    if (c && f) focusBuilding(c.id, f)
  }
  const learnRef = useRef(learn)
  learnRef.current = learn
  const pWrong = learn && footprint ? predict(learn.w, features(footprint.properties, ref)) : null

  // existing labels + footprints
  useEffect(() => {
    if (!site) return setStatus(tRef.current.noSite)
    void fetch(`/api/gis/labels?site=${encodeURIComponent(site)}`)
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
      .then((fc: FC) => setLabels(fc))
      .catch((e) => setStatus(`${tRef.current.labelsErr}: ${e}`))
    void loadBuildings().then((m) => {
      buildings.current = m
      setLoaded(true)
      setStatus(m.size ? '' : tRef.current.noBuildings)
    })
  }, [site, metadataUrl])

  useEffect(() => useAnnotation.setState({ labels }), [labels])
  useEffect(() => () => useAnnotation.setState({ labels: EMPTY, footprint: null, ridge: null }), [])

  // new pick: start from its label, else from the extracted attributes
  useEffect(() => {
    if (pickedId == null) return
    const f = buildings.current?.get(pickedId) ?? null
    setFootprint(f)
    const old = labels.features.find((l) => String(l.properties.id) === pickedId)
    const base = old?.properties ?? f?.properties ?? {}
    setDraft(Object.fromEntries([['id', pickedId], ...FIELDS.map((k) => [k, base[k]])]))
    setStatus(f ? (old ? tRef.current.before : '') : tRef.current.noFootprint)
    // labels only re-read on a new pick
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pickedId, loaded])

  useEffect(() => {
    const raw = draft?.['roof:direction']
    const d = raw == null || raw === '' ? NaN : Number(raw)
    const ridge = footprint && Number.isFinite(d) && draft?.['roof:shape'] !== 'flat' ? ridgeLine(footprint.geometry, d) : null
    useAnnotation.setState({ footprint: footprint?.geometry ?? null, ridge })
  }, [footprint, draft])

  const save = useCallback(
    async (next: FC) => {
      if (!site) return false
      setStatus(tRef.current.saving)
      const r = await fetch(`/api/gis/labels?site=${encodeURIComponent(site)}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(next) })
      const body = (await r.json()) as { saved?: number; error?: string }
      if (!r.ok) {
        setStatus(`${tRef.current.notSaved}: ${body.error}`)
        return false
      }
      setLabels(next)
      setStatus(tRef.current.saved(body.saved))
      return true
    },
    [site],
  )

  const commit = () => {
    if (!draft || !footprint) return
    const props: Record<string, unknown> = { id: draft.id, labelled_at: new Date().toISOString() }
    for (const k of FIELDS) {
      const v = draft[k]
      if (v === undefined || v === null || v === '' || v === false) continue
      props[k] = ['roof:direction', 'roof:height', 'height'].includes(k) ? Number(v) : v
    }
    const rest = labels.features.filter((l) => String(l.properties.id) !== String(draft.id))
    const id = String(draft.id)
    void save({ type: 'FeatureCollection', features: [...rest, { type: 'Feature', geometry: footprint.geometry, properties: props }] }).then((ok) => {
      // the queue is re-ranked on the new labels; skip the one just saved
      if (ok && auto) setTimeout(() => goTo(learnRef.current?.queue.find((c) => c.id !== id)), 0)
    })
  }

  const remove = () => {
    if (!draft) return
    void save({ type: 'FeatureCollection', features: labels.features.filter((l) => String(l.properties.id) !== String(draft.id)) })
  }

  const set = (k: string, v: unknown) => setDraft((d) => (d ? { ...d, [k]: v } : d))
  const num = (k: string) => (draft?.[k] === undefined || draft?.[k] === null ? '' : String(draft[k]))
  const labelled = draft && labels.features.some((l) => String(l.properties.id) === String(draft.id))

  return (
    <div className="pointer-events-auto flex w-72 flex-col gap-2 rounded-2xl bg-white/90 p-3 text-xs text-stone-800 shadow-lg ring-1 ring-black/5 backdrop-blur" data-testid="validation-panel">
      <div className="flex items-center justify-between">
        <span className="font-semibold">{t.title}</span>
        <button className="rounded px-2 py-0.5 hover:bg-stone-200" onClick={onClose} aria-label={t.close} title={t.close}>
          ✕
        </button>
      </div>
      <div className="text-[10px] text-stone-500">
        <span dir="ltr">{site ?? '?'}</span> · <span dir="ltr">{labels.features.length}</span> {t.labelled} · {t.click}
      </div>
      {draft && (
        <>
          <div className="text-[11px]">
            {t.building} <span className="font-mono" dir="ltr">{String(draft.id)}</span>
          </div>
          <label className="flex items-center justify-between gap-2">
            {t.shape}
            <select className="rounded border px-1 py-0.5" value={String(draft['roof:shape'] ?? '')} onChange={(e) => set('roof:shape', e.target.value)}>
              <option value="">–</option>
              {ROOF_SHAPES.map((s) => (
                <option key={s} value={s}>
                  {t.shapes[s] ?? s}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col gap-1">
            <span className="flex justify-between">
              {t.ridge}{' '}
              <span className="font-mono" dir="ltr">{num('roof:direction') === '' ? '–' : `${Number(draft['roof:direction']).toFixed(0)}°`}</span>
            </span>
            <input type="range" min={0} max={179} step={1} value={Number(draft['roof:direction'] ?? 0) % 180} onChange={(e) => set('roof:direction', Number(e.target.value))} />
          </label>
          {(
            [
              ['height', t.eave],
              ['roof:height', t.roofH],
            ] as const
          ).map(([k, l]) => (
            <label key={k} className="flex items-center justify-between gap-2">
              {l}
              <input className="w-20 rounded border px-1 py-0.5 text-end" dir="ltr" type="number" step={0.1} min={0} value={num(k)} onChange={(e) => set(k, e.target.value)} />
            </label>
          ))}
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={!!draft.footprint_wrong} onChange={(e) => set('footprint_wrong', e.target.checked)} /> {t.fpWrong}
          </label>
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={!!draft.not_building} onChange={(e) => set('not_building', e.target.checked)} /> {t.notBuilding}
          </label>
          <input className="rounded border px-1 py-0.5" placeholder={t.note} value={String(draft.note ?? '')} onChange={(e) => set('note', e.target.value)} />
          <div className="flex gap-2">
            <button className="flex-1 rounded bg-stone-800 px-2 py-1 text-white disabled:opacity-40" disabled={!footprint} onClick={commit}>
              {t.save}
            </button>
            {labelled && (
              <button className="rounded bg-stone-200 px-2 py-1" onClick={remove}>
                {t.remove}
              </button>
            )}
          </div>
        </>
      )}
      {status && <div className="text-[10px] text-stone-600">{status}</div>}
      {pWrong != null && (
        <div className="text-[10px] text-stone-600">
          {a.pWrong}: <span className="font-mono" dir="ltr">{Math.round(pWrong * 100)}%</span>
        </div>
      )}
      {learn && (
        <div className="flex flex-col gap-1 border-t border-stone-200 pt-2" data-al-queue>
          <div className="flex items-center justify-between">
            <span className="font-semibold">{a.next}</span>
            <button className="rounded bg-emerald-700 px-2 py-0.5 text-white disabled:opacity-40" disabled={!learn.queue.length} onClick={() => goTo(learn.queue.find((c) => c.id !== pickedId))} data-al-next>
              {a.go}
            </button>
          </div>
          {learn.queue.map((c) => (
            <button key={c.id} onClick={() => goTo(c)} className={`flex items-center gap-2 rounded px-1 py-0.5 text-start hover:bg-stone-900/5 ${c.id === pickedId ? 'bg-emerald-50' : ''}`} data-al-item={c.id}>
              <span className="w-10 font-mono" dir="ltr">
                #{c.id}
              </span>
              <span className="w-8 font-mono text-stone-500" dir="ltr">{Math.round(c.p * 100)}%</span>
              <span className="truncate text-[10px] text-stone-500">{[c.shape ? (t.shapes[c.shape] ?? c.shape) : c.shape, ...c.why.map((k) => a.why[k] ?? k)].join(' · ')}</span>
            </button>
          ))}
          <label className="flex items-center gap-2 text-[10px] text-stone-600">
            <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} /> {a.auto}
          </label>
          <div className="text-[10px] text-stone-500">{a.model(learn.n, learn.k)}</div>
        </div>
      )}
      <div className="text-[10px] text-stone-500">
        {t.score}:{' '}
        <span className="font-mono" dir="ltr">
          mpt validate --labels labels.geojson</span>
      </div>
    </div>
  )
}
