/**
 * LiDAR upload & processing panel. Talks to the local service in scripts/lidar-service.mjs
 * (mounted on the dev / preview server): uploads LAS / LAZ (+ optional orthophoto) in resumable
 * chunks, starts `mpt lidar --profile web|mobile` and / or `mpt extract`, follows its log live and
 * offers the results: open in the browser, a zip + layer settings for the Android / iPhone MapLibre
 * layers, or GIS layers (GeoJSON buildings, roads, trees, water, bridges) with a preview and summary.
 */
import { AnimatePresence, motion } from 'framer-motion'
import { CheckCircle2, Download, Eye, FileUp, Globe, Layers, Loader2, Smartphone, Trash2, X } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'

import { useStore } from '../store/useStore'

const API = '/api/lidar'
const CHUNK = 8 << 20

type Target = 'web' | 'mobile' | 'gis'
type Result = { tileset: string; view?: string; zip?: string; bytes?: number; manifest?: string }
type Stat = Record<string, number | string | Record<string, number> | undefined>
type GisSummary = { georeferenced?: boolean; crs?: string; points?: number; extent_m?: [number, number]; notes?: string; layers?: Record<string, Stat> }
type GisResult = { slug: string; dir: string; tileset?: string | null; preview: string | null; files: string[]; summary: GisSummary | null; zip: string | null; bytes: number | null }
type Job = {
  id: string
  name: string
  slug: string
  targets: Target[]
  state: string
  progress: number
  stage: string
  error?: string
  results: { web?: Result; mobile?: Result; gis?: GisResult }
  created: number
}
type Dataset = { slug: string; target: Target; tileset?: string | null; dir?: string; zip: string | null; bytes: number | null; modified: number }
type MobileManifest = { origin?: { lat: number; lon: number } | null; georeferenced?: boolean; bytes?: number; tiles?: number; layer?: Record<string, number> }

const STR = {
  en: {
    title: 'Upload LiDAR data',
    drop: 'Drop LAS / LAZ point clouds here (and an optional GeoTIFF orthophoto), or click to choose',
    name: 'Project name',
    target: 'Process for',
    web: 'Web',
    webHint: 'Full detail in the browser: point cloud, 0.15 m terrain, 1024 px textures',
    mobile: 'Android & iPhone',
    mobileHint: 'Lighter tiles for MapLibre Native: no point cloud, 0.35 m terrain, 512 px textures, zip + mobile.json',
    gis: 'GIS data',
    gisHint: 'GeoJSON (WGS84) for QGIS / ArcGIS: building footprints, roads + centre lines, trees, water, bridges',
    gisZip: 'Download GIS layers',
    gisMap: 'View on the map',
    layer: 'Layer',
    count: 'Features',
    measure: 'Measure',
    lBuildings: 'Buildings',
    lRoads: 'Road surface',
    lPaved: 'Paved areas',
    lCenter: 'Centre lines',
    lTrees: 'Trees',
    lWater: 'Water',
    lBridges: 'Bridges',
    notGeo: 'Not georeferenced: set the EPSG code or origin under Advanced',
    advanced: 'Advanced',
    epsg: 'EPSG code (if the file has none)',
    origin: 'Origin lat,lon (if the CRS is not UTM)',
    buildings: 'Reconstruct buildings',
    trees: 'Tree models',
    points: 'Point cloud (web)',
    mobilePoints: 'Point cloud on mobile too (much larger)',
    start: 'Upload & process',
    uploading: 'Uploading',
    queued: 'Waiting in queue',
    running: 'Processing',
    done: 'Done',
    failed: 'Failed',
    cancelled: 'Cancelled',
    cancel: 'Cancel',
    view: 'Open in the browser',
    zip: 'Download for mobile',
    android: 'Android (Kotlin)',
    ios: 'iPhone (Swift)',
    history: 'Processed datasets',
    none: 'Nothing processed yet',
    newJob: 'New upload',
    offline: 'The processing service is not running. Start the app with npm run dev (or npm run preview) on this computer.',
    noBin: 'The converter is not built yet: run npm run mpt:build',
    guide: 'User guide: docs/USER_GUIDE.md',
    needCloud: 'Add at least one .las or .laz file',
  },
  ar: {
    title: 'رفع بيانات LiDAR',
    drop: 'اسحب ملفات LAS / LAZ هنا (ومعها صورة جوية GeoTIFF اختيارياً) أو انقر للاختيار',
    name: 'اسم المشروع',
    target: 'المعالجة من أجل',
    web: 'الويب',
    webHint: 'تفاصيل كاملة في المتصفح: سحابة النقاط، تضاريس بدقة 0.15 م، خامات 1024 بكسل',
    mobile: 'أندرويد وآيفون',
    mobileHint: 'بلاطات أخف لـ MapLibre Native: بدون سحابة نقاط، تضاريس 0.35 م، خامات 512 بكسل، ملف zip و mobile.json',
    gis: 'بيانات GIS',
    gisHint: 'ملفات GeoJSON (WGS84) لـ QGIS و ArcGIS: حدود المباني، الشوارع ومحاورها، الأشجار، المياه، الجسور',
    gisZip: 'تنزيل طبقات GIS',
    gisMap: 'عرض على الخريطة',
    layer: 'الطبقة',
    count: 'العدد',
    measure: 'القياس',
    lBuildings: 'المباني',
    lRoads: 'أسطح الشوارع',
    lPaved: 'مساحات مرصوفة',
    lCenter: 'محاور الشوارع',
    lTrees: 'الأشجار',
    lWater: 'المياه',
    lBridges: 'الجسور',
    notGeo: 'البيانات غير مرجعة جغرافياً: أدخل رمز EPSG أو الأصل في الإعدادات المتقدمة',
    advanced: 'إعدادات متقدمة',
    epsg: 'رمز EPSG (إن لم يكن في الملف)',
    origin: 'الأصل lat,lon (إن لم يكن الإسقاط UTM)',
    buildings: 'إعادة بناء المباني',
    trees: 'نماذج الأشجار',
    points: 'سحابة النقاط (الويب)',
    mobilePoints: 'سحابة النقاط في الجوال أيضاً (حجم أكبر بكثير)',
    start: 'رفع ومعالجة',
    uploading: 'جارٍ الرفع',
    queued: 'في قائمة الانتظار',
    running: 'جارٍ المعالجة',
    done: 'اكتمل',
    failed: 'فشل',
    cancelled: 'أُلغي',
    cancel: 'إلغاء',
    view: 'عرض في المتصفح',
    zip: 'تنزيل حزمة الجوال',
    android: 'أندرويد (Kotlin)',
    ios: 'آيفون (Swift)',
    history: 'البيانات المعالجة',
    none: 'لا توجد بيانات معالجة بعد',
    newJob: 'رفع جديد',
    offline: 'خدمة المعالجة لا تعمل. شغّل التطبيق بالأمر npm run dev (أو npm run preview) على هذا الجهاز.',
    noBin: 'المحوّل غير مبني بعد: شغّل npm run mpt:build',
    guide: 'دليل المستخدم: docs/USER_GUIDE.md',
    needCloud: 'أضف ملف .las أو .laz واحداً على الأقل',
  },
}

const mb = (n: number) => (n >= 1e9 ? `${(n / 1e9).toFixed(2)} GB` : `${(n / 1e6).toFixed(1)} MB`)

async function json<T>(r: Response): Promise<T> {
  const body = await r.json().catch(() => ({}))
  if (!r.ok) throw new Error(body.error ?? `HTTP ${r.status}`)
  return body as T
}

/** Upload one file in chunks, resuming from what the server already has. */
async function uploadFile(jobId: string, file: File, onBytes: (n: number) => void, signal: AbortSignal) {
  let offset = 0
  while (offset < file.size || (offset === 0 && file.size === 0)) {
    const chunk = file.slice(offset, offset + CHUNK)
    const r = await fetch(`${API}/jobs/${jobId}/files/${encodeURIComponent(file.name)}?offset=${offset}`, { method: 'PUT', body: chunk, signal })
    if (r.status === 409) {
      const b = await r.json()
      if (typeof b.have !== 'number') throw new Error(b.error)
      offset = b.have
    } else offset = (await json<{ size: number }>(r)).size
    onBytes(offset)
    if (file.size === 0) break
  }
}

/** Floating launcher, shown only when the local processing service answers. */
export function LidarUploadButton({ below = false, inline = false }: { below?: boolean; inline?: boolean }) {
  const lang = useStore((s) => s.lang)
  const [ok, setOk] = useState(false)
  const [open, setOpen] = useState(false)
  useEffect(() => {
    fetch(`${API}/status`)
      .then((r) => r.ok && setOk(true))
      .catch(() => {})
  }, [])
  if (!ok) return null
  return (
    <>
      <button
        onClick={() => setOpen(true)}
        className={
          inline
            ? 'flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-semibold text-stone-700 transition hover:bg-stone-900/5'
            : `pointer-events-auto absolute end-4 z-30 ${below ? 'top-24' : 'top-4'} flex items-center gap-2 rounded-full bg-stone-900/80 px-4 py-2.5 text-sm font-semibold text-white shadow-lg backdrop-blur transition hover:bg-stone-900`
        }
        data-lidar-open
      >
        <FileUp size={inline ? 15 : 17} /> {STR[lang].title}
      </button>
      <AnimatePresence>{open && <LidarUploadPanel onClose={() => setOpen(false)} />}</AnimatePresence>
    </>
  )
}

function LidarUploadPanel({ onClose }: { onClose: () => void }) {
  const lang = useStore((s) => s.lang)
  const t = STR[lang]
  const [files, setFiles] = useState<File[]>([])
  const [name, setName] = useState('')
  const [targets, setTargets] = useState<Target[]>(['web'])
  const [adv, setAdv] = useState({ epsg: '', origin: '', buildings: true, trees: true, points: true, mobilePoints: false })
  const [showAdv, setShowAdv] = useState(false)
  const [job, setJob] = useState<Job | null>(null)
  const [log, setLog] = useState<string[]>([])
  const [sent, setSent] = useState(0)
  const [error, setError] = useState('')
  const [status, setStatus] = useState<{ converter: boolean } | null>(null)
  const [datasets, setDatasets] = useState<Dataset[]>([])
  const [drag, setDrag] = useState(false)
  const input = useRef<HTMLInputElement>(null)
  const abort = useRef<AbortController | null>(null)
  const logEl = useRef<HTMLPreElement>(null)

  const total = useMemo(() => files.reduce((s, f) => s + f.size, 0), [files])
  const refresh = () =>
    fetch(`${API}/datasets`)
      .then((r) => json<Dataset[]>(r))
      .then(setDatasets)
      .catch(() => {})

  useEffect(() => {
    fetch(`${API}/status`)
      .then((r) => json<{ converter: boolean }>(r))
      .then(setStatus)
      .catch(() => setStatus(null))
    refresh()
  }, [])

  useEffect(() => {
    if (logEl.current) logEl.current.scrollTop = logEl.current.scrollHeight
  }, [log])

  // follow a started job
  useEffect(() => {
    if (!job || job.state === 'uploading') return
    const es = new EventSource(`${API}/jobs/${job.id}/events`)
    es.onmessage = (e) => {
      const d = JSON.parse(e.data)
      if (d.history) setLog(d.history)
      else if (d.log) setLog((l) => [...l.slice(-399), d.log])
      setJob((j) => (j ? { ...j, state: d.state, progress: d.progress, stage: d.stage, results: d.results ?? {}, error: d.error } : j))
      if (d.state === 'done' || d.state === 'failed' || d.state === 'cancelled') {
        es.close()
        refresh()
      }
    }
    return () => es.close()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [job?.id, job?.state === 'uploading'])

  const addFiles = (list: FileList | null) => {
    if (!list) return
    const ok = [...list].filter((f) => /\.(las|laz|tiff?)$/i.test(f.name))
    setFiles((cur) => [...cur.filter((c) => !ok.some((o) => o.name === c.name)), ...ok])
    if (!name && ok[0]) setName(ok[0].name.replace(/\.(copc\.)?(las|laz|tiff?)$/i, ''))
  }

  const toggle = (x: Target) => setTargets((cur) => (cur.includes(x) ? cur.filter((c) => c !== x) : [...cur, x]))

  const start = async () => {
    setError('')
    if (!files.some((f) => /\.(las|laz)$/i.test(f.name))) return setError(t.needCloud)
    try {
      const [lat, lon] = adv.origin.split(',').map((s) => Number(s.trim()))
      const created = await json<Job>(
        await fetch(`${API}/jobs`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            name: name || 'lidar',
            targets,
            epsg: adv.epsg || null,
            origin: adv.origin && Number.isFinite(lat) && Number.isFinite(lon) ? { lat, lon } : null,
            buildings: adv.buildings,
            trees: adv.trees,
            points: adv.points,
            mobilePoints: adv.mobilePoints,
          }),
        }),
      )
      setJob(created)
      setLog([])
      abort.current = new AbortController()
      let done = 0
      for (const f of files) {
        await uploadFile(created.id, f, (n) => setSent(done + n), abort.current.signal)
        done += f.size
      }
      const started = await json<Job>(await fetch(`${API}/jobs/${created.id}/start`, { method: 'POST' }))
      setJob(started)
    } catch (e) {
      setError((e as Error).message)
    }
  }

  const cancel = async () => {
    abort.current?.abort()
    if (job) await fetch(`${API}/jobs/${job.id}`, { method: 'DELETE' }).catch(() => {})
    setJob((j) => (j ? { ...j, state: 'cancelled' } : j))
  }

  const reset = () => {
    setJob(null)
    setFiles([])
    setName('')
    setSent(0)
    setLog([])
    setError('')
  }

  const busy = job && (job.state === 'uploading' || job.state === 'queued' || job.state === 'running')
  const pct = job ? (job.state === 'uploading' ? (total ? sent / total : 0) : job.progress) : 0

  return (
    <motion.div className="pointer-events-auto fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
      <motion.div
        initial={{ y: 20, scale: 0.98 }}
        animate={{ y: 0, scale: 1 }}
        exit={{ y: 20, scale: 0.98 }}
        className="flex max-h-[92vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl bg-white text-stone-800 shadow-2xl"
        data-lidar-panel
      >
        <div className="flex items-center justify-between border-b border-stone-200 px-5 py-3.5">
          <h2 className="flex items-center gap-2 text-lg font-bold">
            <FileUp size={20} className="text-brand" /> {t.title}
          </h2>
          <button onClick={onClose} className="rounded-full p-1.5 hover:bg-stone-100" aria-label="close">
            <X size={18} />
          </button>
        </div>

        <div className="flex-1 space-y-4 overflow-y-auto px-5 py-4 text-sm">
          {!status && <p className="rounded-lg bg-amber-50 px-3 py-2 text-amber-900">{t.offline}</p>}
          {status && !status.converter && <p className="rounded-lg bg-amber-50 px-3 py-2 text-amber-900">{t.noBin}</p>}

          {!job && (
            <>
              <div
                onClick={() => input.current?.click()}
                onDragOver={(e) => (e.preventDefault(), setDrag(true))}
                onDragLeave={() => setDrag(false)}
                onDrop={(e) => (e.preventDefault(), setDrag(false), addFiles(e.dataTransfer.files))}
                className={`cursor-pointer rounded-xl border-2 border-dashed px-4 py-6 text-center transition ${drag ? 'border-brand bg-brand/5' : 'border-stone-300 hover:border-stone-400'}`}
              >
                <FileUp className="mx-auto mb-2 text-stone-400" size={28} />
                <p className="text-stone-600">{t.drop}</p>
                <input ref={input} type="file" multiple accept=".las,.laz,.tif,.tiff" className="hidden" onChange={(e) => addFiles(e.target.files)} data-lidar-files />
              </div>
              {files.length > 0 && (
                <ul className="space-y-1" dir="ltr">
                  {files.map((f) => (
                    <li key={f.name} className="flex items-center justify-between rounded-lg bg-stone-50 px-3 py-1.5">
                      <span className="truncate font-mono text-xs">{f.name}</span>
                      <span className="flex items-center gap-2 text-xs text-stone-500">
                        {mb(f.size)}
                        <button onClick={() => setFiles((c) => c.filter((x) => x !== f))} className="hover:text-red-600">
                          <Trash2 size={14} />
                        </button>
                      </span>
                    </li>
                  ))}
                </ul>
              )}

              <label className="block">
                <span className="mb-1 block font-semibold">{t.name}</span>
                <input value={name} onChange={(e) => setName(e.target.value)} className="w-full rounded-lg border border-stone-300 px-3 py-2" dir="auto" data-lidar-name />
              </label>

              <div>
                <span className="mb-1.5 block font-semibold">{t.target}</span>
                <div className="grid gap-2 sm:grid-cols-3">
                  {(
                    [
                      ['web', Globe, t.web, t.webHint],
                      ['mobile', Smartphone, t.mobile, t.mobileHint],
                      ['gis', Layers, t.gis, t.gisHint],
                    ] as const
                  ).map(([key, Icon, label, hint]) => (
                    <button
                      key={key}
                      onClick={() => toggle(key)}
                      className={`rounded-xl border-2 px-3 py-2.5 text-start transition ${targets.includes(key) ? 'border-brand bg-brand/5' : 'border-stone-200 hover:border-stone-300'}`}
                      data-lidar-target={key}
                    >
                      <span className="flex items-center gap-2 font-semibold">
                        <Icon size={16} /> {label}
                        {targets.includes(key) && <CheckCircle2 size={15} className="ms-auto text-brand" />}
                      </span>
                      <span className="mt-1 block text-xs text-stone-500">{hint}</span>
                    </button>
                  ))}
                </div>
              </div>

              <div>
                <button onClick={() => setShowAdv((s) => !s)} className="text-xs font-semibold text-stone-500 underline">
                  {t.advanced}
                </button>
                {showAdv && (
                  <div className="mt-2 grid gap-2 sm:grid-cols-2">
                    <input placeholder={t.epsg} value={adv.epsg} onChange={(e) => setAdv({ ...adv, epsg: e.target.value.replace(/\D/g, '') })} className="rounded-lg border border-stone-300 px-3 py-1.5" />
                    <input placeholder={t.origin} value={adv.origin} onChange={(e) => setAdv({ ...adv, origin: e.target.value })} className="rounded-lg border border-stone-300 px-3 py-1.5" dir="ltr" />
                    {(['buildings', 'trees', 'points', 'mobilePoints'] as const).map((k) => (
                      <label key={k} className="flex items-center gap-2">
                        <input type="checkbox" checked={adv[k]} onChange={(e) => setAdv({ ...adv, [k]: e.target.checked })} /> {t[k]}
                      </label>
                    ))}
                  </div>
                )}
              </div>
            </>
          )}

          {job && (
            <div className="space-y-3">
              <div className="flex items-center justify-between font-semibold">
                <span className="flex items-center gap-2">
                  {busy && <Loader2 size={16} className="animate-spin" />}
                  {job.state === 'done' && <CheckCircle2 size={16} className="text-emerald-600" />}
                  {t[job.state as 'done'] ?? job.state} · {job.name}
                </span>
                <span dir="ltr">{Math.round(pct * 100)}%</span>
              </div>
              <div className="h-2 overflow-hidden rounded-full bg-stone-200">
                <div className={`h-full transition-all ${job.state === 'failed' ? 'bg-red-500' : 'bg-brand'}`} style={{ width: `${pct * 100}%` }} />
              </div>
              {job.state === 'uploading' && (
                <p className="text-xs text-stone-500" dir="ltr">
                  {mb(sent)} / {mb(total)}
                </p>
              )}
              {log.length > 0 && (
                <pre ref={logEl} className="max-h-48 overflow-auto rounded-lg bg-stone-900 p-3 font-mono text-[11px] leading-relaxed text-stone-100" dir="ltr" data-lidar-log>
                  {log.join('\n')}
                </pre>
              )}
              {job.error && job.state !== 'cancelled' && <p className="text-red-600">{job.error}</p>}
              {job.results.web?.view && (
                <a href={job.results.web.view} className="flex items-center justify-center gap-2 rounded-xl bg-brand px-4 py-2.5 font-semibold text-white" data-lidar-view>
                  <Eye size={17} /> {t.view}
                </a>
              )}
              {job.results.mobile && <MobileResult result={job.results.mobile} t={t} />}
              {job.results.gis && <GisResultView result={job.results.gis} t={t} />}
            </div>
          )}

          {error && <p className="text-red-600">{error}</p>}

          <div className="border-t border-stone-200 pt-3">
            <h3 className="mb-1.5 font-semibold">{t.history}</h3>
            {datasets.length === 0 ? (
              <p className="text-xs text-stone-500">{t.none}</p>
            ) : (
              <ul className="space-y-1" dir="ltr">
                {datasets.map((d) => (
                  <li key={`${d.target}:${d.slug}`} className="flex items-center justify-between rounded-lg bg-stone-50 px-3 py-1.5 text-xs">
                    <span className="flex items-center gap-2 font-mono">
                      {d.target === 'mobile' ? <Smartphone size={13} /> : d.target === 'gis' ? <Layers size={13} /> : <Globe size={13} />} {d.slug}
                      {d.target === 'gis' && <span className="text-stone-400">GIS</span>}
                    </span>
                    {d.target === 'gis' && d.dir ? (
                      <span className="flex items-center gap-3">
                        <a href={gisMapUrl(d)} className="font-semibold text-brand">
                          {t.gisMap}
                        </a>
                        {d.zip && (
                          <a href={d.zip} className="text-stone-500" download>
                            zip · {mb(d.bytes ?? 0)}
                          </a>
                        )}
                      </span>
                    ) : d.target === 'web' && d.tileset ? (
                      <a href={`/?tileset=${encodeURIComponent(d.tileset)}`} className="font-semibold text-brand">
                        {t.view}
                      </a>
                    ) : d.zip ? (
                      <a href={d.zip} className="font-semibold text-brand" download>
                        zip · {mb(d.bytes ?? 0)}
                      </a>
                    ) : null}
                  </li>
                ))}
              </ul>
            )}
            <p className="mt-2 text-[11px] text-stone-400">{t.guide}</p>
          </div>
        </div>

        <div className="flex justify-end gap-2 border-t border-stone-200 px-5 py-3">
          {busy && (
            <button onClick={cancel} className="rounded-lg px-4 py-2 font-semibold text-stone-600 hover:bg-stone-100">
              {t.cancel}
            </button>
          )}
          {job && !busy && (
            <button onClick={reset} className="rounded-lg px-4 py-2 font-semibold text-stone-600 hover:bg-stone-100">
              {t.newJob}
            </button>
          )}
          {!job && (
            <button
              onClick={start}
              disabled={!files.length || !targets.length || !status?.converter}
              className="rounded-lg bg-brand px-5 py-2 font-semibold text-white disabled:opacity-40"
              data-lidar-start
            >
              {t.start}
            </button>
          )}
        </div>
      </motion.div>
    </motion.div>
  )
}

function MobileResult({ result, t }: { result: Result; t: (typeof STR)['en'] }) {
  const [m, setM] = useState<MobileManifest | null>(null)
  const [tab, setTab] = useState<'android' | 'ios'>('android')
  useEffect(() => {
    if (result.manifest)
      fetch(result.manifest)
        .then((r) => r.json())
        .then(setM)
        .catch(() => {})
  }, [result.manifest])
  const l = m?.layer ?? { maxScreenError: 24, budgetMB: 150, pointSize: 2 }
  const dir = result.tileset.split('/').slice(-2, -1)[0]
  const code =
    tab === 'android'
      ? `// unzip ${dir}.zip into filesDir/${dir}/ (or host the folder on https)
val opts = MptLayer.Options(maxScreenError = ${l.maxScreenError}.0, budgetMB = ${l.budgetMB}.0, pointSize = ${l.pointSize}.0)
map.getStyle { style ->
    MptLayer.load("file://" + File(filesDir, "${dir}/tileset.json").path, opts) { layer -> layer.addTo(style) }
}`
      : `// add the ${dir}/ folder to the app bundle (or host it on https)
var opts = MPTLayer.Options(); opts.maxScreenError = ${l.maxScreenError}; opts.budgetMB = ${l.budgetMB}; opts.pointSize = ${l.pointSize}
let url = Bundle.main.url(forResource: "tileset", withExtension: "json", subdirectory: "${dir}")!
MPTLayer.load(url: url, options: opts) { result in
    if case .success(let layer) = result { mapView.style?.addLayer(layer) }
}`
  return (
    <div className="space-y-2 rounded-xl border border-stone-200 p-3">
      <a href={result.zip} download className="flex items-center justify-center gap-2 rounded-xl bg-stone-900 px-4 py-2.5 font-semibold text-white" data-lidar-zip>
        <Download size={17} /> {t.zip} {result.bytes ? `· ${mb(result.bytes)}` : ''}
      </a>
      {m && (
        <p className="text-xs text-stone-500" dir="ltr">
          {m.tiles} tiles · {mb(m.bytes ?? 0)} · {m.origin ? `${m.origin.lat.toFixed(5)}, ${m.origin.lon.toFixed(5)}` : 'not georeferenced'} · maxScreenError {l.maxScreenError} · budget {l.budgetMB} MB
        </p>
      )}
      <div className="flex gap-1 text-xs">
        {(['android', 'ios'] as const).map((k) => (
          <button key={k} onClick={() => setTab(k)} className={`rounded-md px-2.5 py-1 font-semibold ${tab === k ? 'bg-stone-800 text-white' : 'bg-stone-100'}`}>
            {t[k]}
          </button>
        ))}
      </div>
      <pre className="overflow-auto rounded-lg bg-stone-900 p-3 font-mono text-[11px] text-stone-100" dir="ltr">
        {code}
      </pre>
    </div>
  )
}

const n0 = (v: unknown) => (typeof v === 'number' ? Math.round(v).toLocaleString('en') : '–')

/** The 3D map with the extract's layers over its own web tileset (or the default scene). */
function gisMapUrl(r: { dir?: string; tileset?: string | null }): string {
  const q = new URLSearchParams()
  if (r.tileset) q.set('tileset', r.tileset)
  if (r.dir) q.set('gis', r.dir)
  return `/?${q.toString()}`
}

function GisResultView({ result, t }: { result: GisResult; t: (typeof STR)['en'] }) {
  const L = result.summary?.layers ?? {}
  const rows: [string, unknown, string][] = [
    [t.lBuildings, L.buildings?.count, `${n0(L.buildings?.footprint_m2)} m²`],
    [t.lRoads, L.roads ? '' : undefined, `${n0(L.roads?.road_m2)} m²`],
    [t.lPaved, L.roads?.paved_areas, `${n0(L.roads?.paved_m2)} m²`],
    [t.lCenter, L.road_centerlines?.segments, `${L.road_centerlines?.length_km ?? '–'} km`],
    [t.lTrees, L.trees?.count, ''],
    [t.lWater, L.water?.count, `${n0(L.water?.area_m2)} m²`],
    [t.lBridges, L.bridges?.count, ''],
  ]
  return (
    <div className="space-y-2 rounded-xl border border-stone-200 p-3" data-lidar-gis>
      <a href={gisMapUrl(result)} className="flex items-center justify-center gap-2 rounded-xl bg-brand px-4 py-2.5 font-semibold text-white" data-lidar-gis-map>
        <Eye size={17} /> {t.gisMap}
      </a>
      {result.zip && (
        <a href={result.zip} download className="flex items-center justify-center gap-2 rounded-xl bg-emerald-700 px-4 py-2.5 font-semibold text-white" data-lidar-gis-zip>
          <Download size={17} /> {t.gisZip} {result.bytes ? `· ${mb(result.bytes)}` : ''}
        </a>
      )}
      {result.summary && !result.summary.georeferenced && <p className="rounded-lg bg-amber-50 px-3 py-2 text-xs text-amber-900">{t.notGeo}</p>}
      {result.preview && (
        <a href={result.preview} target="_blank" rel="noreferrer">
          <img src={result.preview} alt="preview" className="max-h-72 w-full rounded-lg bg-stone-900 object-contain" />
        </a>
      )}
      <table className="w-full text-xs">
        <thead className="text-stone-500">
          <tr>
            <th className="py-1 text-start font-semibold">{t.layer}</th>
            <th className="py-1 text-end font-semibold">{t.count}</th>
            <th className="py-1 text-end font-semibold">{t.measure}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(([label, count, measure]) => (
            <tr key={label} className="border-t border-stone-100">
              <td className="py-1">{label}</td>
              <td className="py-1 text-end" dir="ltr">
                {count === '' ? '' : n0(count)}
              </td>
              <td className="py-1 text-end" dir="ltr">
                {measure}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="flex flex-wrap gap-1.5" dir="ltr">
        {result.files.map((f) => (
          <a key={f} href={f} download className="rounded-md bg-stone-100 px-2 py-0.5 font-mono text-[11px] text-stone-700 hover:bg-stone-200">
            {f.split('/').pop()}
          </a>
        ))}
      </div>
      {result.summary?.crs && (
        <p className="text-[11px] text-stone-400" dir="ltr">
          {result.summary.crs}
          {result.summary.extent_m ? ` · ${result.summary.extent_m[0]} × ${result.summary.extent_m[1]} m` : ''}
        </p>
      )}
    </div>
  )
}

export default LidarUploadPanel
