/**
 * Engineering panel, docked beside the 3D view: terrain analysis and export, vertical-accuracy QA
 * and traverse adjustment. Everything is computed by the Rust engineering crates through WASM in a
 * worker (src/workers/engineering.worker.ts); the `mpt qa` / `mpt export` CLI runs the same code.
 * The area is in the tileset's local metres: x east, z south, height up.
 */
import { Calculator, Crosshair, Download, Loader2, X } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'

import { engineering, parseCheckpoints, parseTraverse } from '../engineering/client'
import { areaOf, CUT_FILL_COLORS, fromEN, toEN, useEngineering } from '../engineering/store'
import { editsForExport } from '../workspace/buildingEdits'
import type { BuildingsReport, CheckpointReport, EngineeringRequest, ExportFormat, ImportReport, Sampled, SiteReport, TraverseReport } from '../engineering/types'
import { PREVIEW_TILESETS } from '../scene/preview'
import { useStore } from '../store/useStore'
import { SCENE_PER_METRE } from '../workspace/geo'
import { cameraBridge, useWorkspace } from '../workspace/useWorkspace'

const EN = {
  open: 'Engineering',
  title: 'Engineering',
  close: 'Close',
  tabs: { terrain: 'Terrain', qa: 'Accuracy', survey: 'Traverse', site: 'Site', import: 'Import', bim: 'BIM', export: 'Export' },
  area: 'Area (local metres)',
  cx: 'Centre X',
  cz: 'Centre Z',
  size: 'Size',
  pick: 'Pick on the terrain',
  picking: 'Click the terrain…',
  interval: 'Contour interval (m)',
  datum: 'Datum (m)',
  lowest: 'lowest point',
  runTerrain: 'Analyse terrain',
  showContours: 'Show contours in 3D',
  exported: (f: string) => `${f} saved`,
  source: 'What to export',
  sources: { ground: 'Ground of the area', file: 'Imported file', map: 'Cut/fill map' },
  needFile: 'Read a file in the Import tab first.',
  needMap: 'Calculate cut and fill in the Import tab first.',
  format: 'Format',
  cell: 'Grid cell (m)',
  exportInterval: 'Contours every (m)',
  noFormat: 'No format can hold this.',
  bimHelp: 'The buildings that were modelled from the laser scan, as BIM, city or 3D models.',
  runBim: 'Measure the buildings',
  buildings: 'Buildings (closed solids)',
  footprint: 'Footprint',
  solidVolume: 'Volume',
  against: 'Models against the scan',
  noScan: 'This data has no point cloud, so the models cannot be compared with the scan here.',
  scanPoints: 'Points compared',
  medianFit: 'Half of the points within',
  fitP95: '95 % within',
  within10: 'Within 10 cm',
  unmodelled: 'Over 1 m from any model',
  farNote: 'The far points include walls and whatever was scanned under roofs.',
  thickness: 'Thickness (m)',
  withGround: 'Add the ground',
  thicknessNote: 'Walls, roofs and floors get this thickness in IFC. It is assumed: the scan sees outer faces only, and no doors, windows or storeys.',
  worst: 'Least accurate first',
  largest: 'Largest first',
  number: 'No.',
  heightShort: 'Height',
  parts: 'Roofs / walls',
  fitRmse: 'RMSE',
  cpHint: { local: 'One per line: id, x, z, height', projected: 'One per line: id, easting, northing, height' },
  coords: 'Checkpoint coordinates',
  coordLocal: 'Local',
  coordProjected: 'Projected (E, N)',
  tol: 'RMSEz tolerance (m)',
  runQa: 'Run accuracy report',
  running: 'Running…',
  sampled: (s: Sampled) => `${s.used.toLocaleString()} of ${s.groundPoints.toLocaleString()} ${s.source === 'terrain mesh' ? 'terrain-mesh vertices (no point cloud in this tileset)' : 'ground points'} from ${s.tiles} tiles`,
  tin: 'TIN vertices / triangles',
  plan: 'Plan area',
  surface: 'Surface area',
  range: 'Height range',
  above: 'Volume above datum',
  below: 'Voids below datum',
  contours: 'Contours (index)',
  used: 'Checkpoints used / outside',
  rmse: 'RMSEz',
  mean: 'Mean Δz (bias)',
  std: 'σ Δz',
  max: 'Max |Δz|',
  p95: '95th pct |Δz|',
  nssda: 'NSSDA 95 % (1.96 × RMSEz)',
  voids: 'Areas without checkpoints / largest',
  pass: 'PASS',
  fail: 'FAIL',
  none: 'No valid lines found',
  start: 'Start point',
  easting: 'Easting',
  northing: 'Northing',
  elev: 'Height',
  azimuth: 'First-leg azimuth (°)',
  legs: 'Closed loop, one station per line: id, angle right, distance, zenith (optional). Angles in degrees or d-m-s.',
  transit: 'Adjustment',
  methods: { compass: 'Compass (Bowditch)', transit: 'Transit', crandall: 'Crandall', least_squares: 'Least squares' },
  runSurvey: 'Adjust traverse',
  siteHint: 'The area is the parcel; its south side is on the street.',
  setFront: 'Front setback (m)',
  setRear: 'Rear setback (m)',
  setSide: 'Side setbacks (m)',
  runoffC: 'Runoff coefficient C',
  intensity: 'Rainfall (mm/h)',
  slopeIn: 'Slope (m/m)',
  fromTerrain: 'from terrain',
  runSite: 'Analyse site',
  parcelArea: 'Parcel area',
  frontage: 'Frontage / depth',
  buildable: 'Buildable area',
  coverage: 'Buildable share',
  shape: 'Shape index',
  tc: 'Time of concentration',
  peak: 'Peak runoff',
  drawParcel: 'Draw parcel',
  finishParcel: 'Finish',
  clearParcel: 'Clear',
  undoCorner: 'Remove last corner',
  moveCorners: 'Move corners',
  pickCorner: 'Click near a corner… (click here to finish)',
  placeCorner: (n: number) => `Click where corner ${n} goes`,
  drawingHint: (n: number) => `Click the terrain to add corners (${n}). Side 1 runs from the first corner to the second.`,
  parcelOf: (n: number) => `Drawn parcel, ${n} corners`,
  frontSide: 'Street side (1 = first)',
  maxHeight: 'Height allowed (m)',
  volume: 'Envelope volume',
  angular: 'Angular misclosure',
  linear: 'Linear misclosure',
  precision: 'Precision',
  exact: 'exact',
  length: 'Length',
  enclosed: 'Enclosed area',
  station: 'Station',
  corr: 'Corr.',
  file: 'LandXML, CityGML 2.0 or IFC file',
  runImport: 'Read file',
  placed: {
    crs: 'Placed by its coordinates (same CRS).',
    coordinates: 'Placed by its coordinates. The file names no CRS: check the position.',
    other_crs: 'The file uses another CRS, so it is shown at the area centre, not in its real place.',
    elsewhere: 'Its coordinates are not on this terrain, so it is shown at the area centre, not in its real place.',
  },
  crs: 'CRS',
  noCrs: 'not stated',
  extent: 'Extent E × N × height',
  noHeight: 'Without height, drawn at ground level',
  notRead: 'Not read, or read in part',
  kind: 'Type',
  name: 'Name',
  measure: 'Size',
  more: (n: number) => `and ${n.toLocaleString()} more`,
  showImported: 'Show in 3D',
  goto: 'Go to model',
  remove: 'Remove',
  earthwork: 'Cut and fill',
  design: 'Design surface',
  runEarthwork: 'Calculate cut and fill',
  cut: 'Cut',
  fill: 'Fill',
  net: 'Fill − cut',
  cutFillArea: 'Cut / fill area',
  depth: 'Deepest cut / highest fill',
  compared: 'Design over measured ground',
  noSwell: 'Soil swell and shrinkage are not included.',
  showMap: 'Show the map in 3D',
  needPlace: 'Cut and fill need a design with an open surface, placed by its own coordinates.',
}
const AR: typeof EN = {
  open: 'التحليل الهندسي',
  title: 'التحليل الهندسي',
  close: 'إغلاق',
  tabs: { terrain: 'التضاريس', qa: 'الدقة', survey: 'المضلع', site: 'الموقع', import: 'استيراد', bim: 'BIM', export: 'تصدير' },
  area: 'المنطقة (أمتار محلية)',
  cx: 'المركز X',
  cz: 'المركز Z',
  size: 'الحجم',
  pick: 'تحديد على التضاريس',
  picking: 'انقر على التضاريس…',
  interval: 'فاصل الكنتور (م)',
  datum: 'منسوب المرجع (م)',
  lowest: 'أدنى نقطة',
  runTerrain: 'تحليل التضاريس',
  showContours: 'إظهار خطوط الكنتور في المشهد',
  exported: (f) => `تم حفظ ${f}`,
  source: 'ما الذي تريد تصديره',
  sources: { ground: 'أرض المنطقة', file: 'الملف المستورد', map: 'خريطة الحفر والردم' },
  needFile: 'اقرأ ملفًا من تبويب الاستيراد أولًا.',
  needMap: 'احسب الحفر والردم من تبويب الاستيراد أولًا.',
  format: 'الصيغة',
  cell: 'خلية الشبكة (م)',
  exportInterval: 'كنتور كل (م)',
  noFormat: 'لا توجد صيغة تناسب هذا المحتوى.',
  bimHelp: 'المباني المنمذجة من المسح الليزري، كنماذج BIM أو نماذج مدن أو نماذج ثلاثية الأبعاد.',
  runBim: 'قياس المباني',
  buildings: 'المباني (مجسمات مغلقة)',
  footprint: 'مساحة البصمة',
  solidVolume: 'الحجم',
  against: 'النماذج مقابل المسح',
  noScan: 'لا توجد سحابة نقاط في هذه البيانات، فلا يمكن مقارنة النماذج بالمسح هنا.',
  scanPoints: 'النقاط المقارنة',
  medianFit: 'نصف النقاط ضمن',
  fitP95: '95٪ ضمن',
  within10: 'ضمن 10 سم',
  unmodelled: 'أبعد من 1 م عن أي نموذج',
  farNote: 'تشمل النقاط البعيدة الجدران وما مُسح تحت الأسقف.',
  thickness: 'السماكة (م)',
  withGround: 'إضافة الأرض',
  thicknessNote: 'تأخذ الجدران والأسقف والأرضيات هذه السماكة في IFC. وهي مفترضة: المسح يرى الأوجه الخارجية فقط، ولا يرى الأبواب والنوافذ والطوابق.',
  worst: 'الأقل دقة أولًا',
  largest: 'الأكبر أولًا',
  number: 'رقم',
  heightShort: 'الارتفاع',
  parts: 'أسقف / جدران',
  fitRmse: 'RMSE',
  cpHint: { local: 'نقطة في كل سطر: المعرّف، x، z، الارتفاع', projected: 'نقطة في كل سطر: المعرّف، شرقيات، شماليات، الارتفاع' },
  coords: 'إحداثيات نقاط التحقق',
  coordLocal: 'محلية',
  coordProjected: 'مسقطة (E, N)',
  tol: 'حد RMSEz المسموح (م)',
  runQa: 'تقرير الدقة',
  running: 'جارٍ التشغيل…',
  sampled: (s) => `${s.used.toLocaleString()} من ${s.groundPoints.toLocaleString()} ${s.source === 'terrain mesh' ? 'رأس من شبكة التضاريس (لا توجد سحابة نقاط في هذه البيانات)' : 'نقطة أرضية'} من ${s.tiles} بلاطة`,
  tin: 'رؤوس / مثلثات الشبكة',
  plan: 'المساحة الأفقية',
  surface: 'المساحة السطحية',
  range: 'مدى الارتفاع',
  above: 'الحجم فوق المرجع',
  below: 'الفراغات تحت المرجع',
  contours: 'خطوط الكنتور (الرئيسية)',
  used: 'نقاط التحقق المستخدمة / خارج السطح',
  rmse: 'RMSEz',
  mean: 'متوسط Δz (الانحياز)',
  std: 'الانحراف المعياري Δz',
  max: 'أقصى |Δz|',
  p95: 'المئين 95 لـ |Δz|',
  nssda: 'NSSDA عند 95٪ (1.96 × RMSEz)',
  voids: 'مناطق بلا نقاط تحقق / أكبرها',
  pass: 'ناجح',
  fail: 'راسب',
  none: 'لم يُعثر على أسطر صالحة',
  start: 'نقطة البداية',
  easting: 'شرقيات',
  northing: 'شماليات',
  elev: 'الارتفاع',
  azimuth: 'سمت الضلع الأول (°)',
  legs: 'مضلع مغلق، محطة في كل سطر: المعرّف، الزاوية اليمنى، المسافة، الزاوية السمتية (اختياري). الزوايا بالدرجات أو د-ق-ث.',
  transit: 'طريقة الضبط',
  methods: { compass: 'البوصلة (بوديتش)', transit: 'العبور', crandall: 'كراندال', least_squares: 'المربعات الصغرى' },
  runSurvey: 'ضبط المضلع',
  siteHint: 'المنطقة هي قطعة الأرض، وضلعها الجنوبي على الشارع.',
  setFront: 'الارتداد الأمامي (م)',
  setRear: 'الارتداد الخلفي (م)',
  setSide: 'الارتدادات الجانبية (م)',
  runoffC: 'معامل الجريان C',
  intensity: 'شدة المطر (مم/س)',
  slopeIn: 'الميل (م/م)',
  fromTerrain: 'من التضاريس',
  runSite: 'حلّل الموقع',
  parcelArea: 'مساحة القطعة',
  frontage: 'الواجهة / العمق',
  buildable: 'مساحة البناء',
  coverage: 'نسبة البناء',
  shape: 'معامل الشكل',
  tc: 'زمن التركيز',
  peak: 'ذروة الجريان',
  drawParcel: 'ارسم القطعة',
  finishParcel: 'إنهاء',
  clearParcel: 'مسح',
  undoCorner: 'احذف آخر زاوية',
  moveCorners: 'حرّك الزوايا',
  pickCorner: 'انقر قرب زاوية… (انقر هنا للإنهاء)',
  placeCorner: (n: number) => `انقر حيث تذهب الزاوية ${n}`,
  drawingHint: (n: number) => `انقر على التضاريس لإضافة الزوايا (${n}). الضلع 1 من الزاوية الأولى إلى الثانية.`,
  parcelOf: (n: number) => `قطعة مرسومة، ${n} زوايا`,
  frontSide: 'ضلع الشارع (1 = الأول)',
  maxHeight: 'الارتفاع المسموح (م)',
  volume: 'حجم الغلاف',
  angular: 'خطأ الإقفال الزاوي',
  linear: 'خطأ الإقفال الخطي',
  precision: 'الدقة النسبية',
  exact: 'تام',
  length: 'الطول',
  enclosed: 'المساحة المحصورة',
  station: 'المحطة',
  corr: 'التصحيح',
  file: 'ملف LandXML أو CityGML 2.0 أو IFC',
  runImport: 'قراءة الملف',
  placed: {
    crs: 'وُضع حسب إحداثياته (نظام الإحداثيات نفسه).',
    coordinates: 'وُضع حسب إحداثياته. لا يذكر الملف نظام إحداثيات: تحقق من الموقع.',
    other_crs: 'يستخدم الملف نظام إحداثيات آخر، لذلك يُعرض في مركز المنطقة لا في موقعه الحقيقي.',
    elsewhere: 'إحداثياته خارج هذه التضاريس، لذلك يُعرض في مركز المنطقة لا في موقعه الحقيقي.',
  },
  crs: 'نظام الإحداثيات',
  noCrs: 'غير مذكور',
  extent: 'الامتداد شرق × شمال × ارتفاع',
  noHeight: 'بلا ارتفاع، مرسومة على منسوب الأرض',
  notRead: 'لم يُقرأ أو قُرئ جزئيًا',
  kind: 'النوع',
  name: 'الاسم',
  measure: 'المقدار',
  more: (n) => `و${n.toLocaleString()} أخرى`,
  showImported: 'إظهار في المشهد',
  goto: 'الانتقال إلى النموذج',
  remove: 'إزالة',
  earthwork: 'الحفر والردم',
  design: 'سطح التصميم',
  runEarthwork: 'حساب الحفر والردم',
  cut: 'الحفر',
  fill: 'الردم',
  net: 'الردم − الحفر',
  cutFillArea: 'مساحة الحفر / الردم',
  depth: 'أعمق حفر / أعلى ردم',
  compared: 'نسبة التصميم فوق أرض مقيسة',
  noSwell: 'لا يشمل انتفاخ التربة أو انكماشها.',
  showMap: 'إظهار الخريطة في المشهد',
  needPlace: 'يحتاج الحفر والردم إلى تصميم فيه سطح مفتوح وموضوع حسب إحداثياته.',
}
const STR = { en: EN, ar: AR }

type Source = keyof typeof EN.sources

/** The formats that can hold a source; `write` in export/mod.rs has the last word. */
function formatsFor(all: ExportFormat[], source: Source, r: ImportReport | undefined) {
  if (source === 'ground') return all
  if (source === 'map') return all.filter((f) => f.raster)
  if (!r) return []
  const open = r.items.filter((i) => i.faces).length
  return all.filter((f) => (f.surfaces === 'any' && r.surface_count > 0) || ((f.surfaces === 'terrain' || f.raster) && r.surface_count === 1 && open === 1) || (f.lines && r.has_lines) || (f.points && r.has_points))
}

const fmt = (v: number, d = 2) => v.toLocaleString('en-US', { maximumFractionDigits: d, minimumFractionDigits: d })
/** A blank field is undefined, not zero. */
const num = (s: string) => (s.trim() === '' || !Number.isFinite(Number(s)) ? undefined : Number(s))

function save(text: BlobPart, file: string) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([text], { type: 'application/octet-stream' }))
  a.download = file
  a.click()
  setTimeout(() => URL.revokeObjectURL(a.href), 10_000)
}

/** Point the 3D camera at a box in local metres. */
function goTo({ local_min: a, local_max: b }: Pick<ImportReport, 'local_min' | 'local_max'>) {
  const pose = cameraBridge.get?.()
  if (!pose || !cameraBridge.set) return
  const target = [0, 1, 2].map((k) => ((a[k] + b[k]) / 2) * SCENE_PER_METRE)
  const size = Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2])
  cameraBridge.set({ ...pose, target: [target[0], target[1], target[2]], dist: Math.max(1, size * 1.5 * SCENE_PER_METRE) })
}

const MAX_ITEMS = 100

export function EngineeringButton() {
  const lang = useStore((s) => s.lang)
  const { open, set } = useEngineering()
  if (!PREVIEW_TILESETS[0]) return null
  return (
    <button
      onClick={() => set({ open: !open, picking: false })}
      aria-pressed={open}
      className={`flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-semibold text-stone-700 transition hover:bg-stone-900/5 ${open ? 'bg-stone-900/10' : ''}`}
      data-engineering-open
    >
      <Calculator size={15} /> {STR[lang].open}
    </button>
  )
}

function Row({ k, v }: { k: string; v: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-3 border-b border-stone-100 py-1 text-xs">
      <span className="text-stone-500">{k}</span>
      <span className="text-end font-mono tabular-nums" dir="ltr">
        {v}
      </span>
    </div>
  )
}

const field = 'w-full rounded-lg border border-stone-200 bg-white px-2 py-1.5 text-sm text-stone-800'

function Num({ label, value, onChange, step = 1, placeholder }: { label: string; value: string; onChange: (v: string) => void; step?: number | 'any'; placeholder?: string }) {
  return (
    <label className="flex min-w-0 flex-col gap-1 text-[11px] text-stone-500">
      {label}
      <input type="number" step={step} value={value} placeholder={placeholder} onChange={(e) => onChange(e.target.value)} className={field} dir="ltr" />
    </label>
  )
}

function Verdict({ ok, t }: { ok: boolean; t: typeof EN }) {
  return <span className={ok ? 'font-bold text-emerald-700' : 'font-bold text-red-700'}>{ok ? t.pass : t.fail}</span>
}

type Tab = keyof typeof EN.tabs

export function EngineeringPanel() {
  const open = useEngineering((s) => s.open)
  return open && PREVIEW_TILESETS[0] ? <Panel url={new URL(PREVIEW_TILESETS[0], location.href).href} /> : null
}

function Panel({ url }: { url: string }) {
  const t = STR[useStore((s) => s.lang)]
  const { cx, cz, size, picking, terrain, showContours, imported, showImported, earthwork, showEarthwork, parcel, drawing, reshaping, corner, maxHeight, set } = useEngineering()
  const in3d = useWorkspace((s) => s.view === '3d')
  const [formats, setFormats] = useState<ExportFormat[]>([])
  const [source, setSource] = useState<Source>('ground')
  const [cell, setCell] = useState('1')
  const [exportInterval, setExportInterval] = useState('1')
  const [design, setDesign] = useState(0)
  const [bim, setBim] = useState<BuildingsReport | null>(null)
  const [thickness, setThickness] = useState('0.2')
  const [withGround, setWithGround] = useState(false)
  const [notes, setNotes] = useState<string[]>([])
  const [file, setFile] = useState<File | null>(null)
  const [tab, setTab] = useState<Tab>('terrain')
  const [busy, setBusy] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [note, setNote] = useState<string | null>(null)
  const [sampled, setSampled] = useState<Sampled | null>(null)
  const [interval, setContourInterval] = useState('1')
  const [datum, setDatum] = useState('')
  const [csv, setCsv] = useState('')
  const [projected, setProjected] = useState(false)
  const [tol, setTol] = useState('0.10')
  const [qa, setQa] = useState<{ sampled: Sampled; report: CheckpointReport } | null>(null)
  const [start, setStart] = useState({ e: '1000', n: '1000', h: '', az: '90' })
  const [legs, setLegs] = useState('')
  const [method, setMethod] = useState<'compass' | 'transit' | 'crandall' | 'least_squares'>('compass')
  const [traverse, setTraverse] = useState<TraverseReport | null>(null)
  const [setbacks, setSetbacks] = useState({ front: '6', rear: '6', side: '3', c: '0.7', i: '100', slope: '', edge: '1' })
  const [site, setSite] = useState<SiteReport | null>(null)
  useEffect(() => {
    engineering.run({ kind: 'formats' }).then((r) => r.kind === 'formats' && setFormats(r.formats), () => {})
  }, [])
  useEffect(() => () => useEngineering.getState().set({ picking: false }), [])

  const run = async (what: string, request: () => EngineeringRequest) => {
    setBusy(what)
    setError(null)
    setNote(null)
    setNotes([])
    try {
      const r = await engineering.run(request())
      if (r.kind === 'terrain') {
        setSampled(r.sampled)
        set({ terrain: r.report })
      } else if (r.kind === 'checkpoints') setQa(r)
      else if (r.kind === 'traverse') setTraverse(r.report)
      else if (r.kind === 'site') {
        setSite(r.report)
        set({ envelope: r.report.envelope.length > 2 ? fromEN(r.report.envelope) : null })
      }
      else if (r.kind === 'import') {
        set({ imported: { file: file!, report: r.report, geometry: r.geometry }, showImported: true, earthwork: null })
        setDesign(0)
        goTo(r.report)
      } else if (r.kind === 'earthwork') {
        setSampled(r.sampled)
        set({ earthwork: r.report, showEarthwork: true })
      } else if (r.kind === 'buildings') setBim(r.report)
      else if (r.kind === 'file') {
        const name = `${r.name.replace(/[^\p{L}\p{N}_-]+/gu, '_') || 'export'}.${r.extension}`
        save(r.bytes, name)
        setNote(t.exported(name))
        setNotes(r.notes)
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(null)
    }
  }
  const area = () => areaOf({ cx, cz, size })
  const designs = imported && ['crs', 'coordinates'].includes(imported.report.placement) ? imported.report.items.filter((i) => i.faces) : []
  const exportRequest = (format: string): EngineeringRequest => {
    const size = num(cell)
    if (source === 'file') return { kind: 'convert', file: imported!.file, format, cell: size }
    if (source === 'map') return { kind: 'exportMap', tilesetUrl: url, map: earthwork!.map, format, name: 'cut-fill' }
    return { kind: 'export', tilesetUrl: url, area: area(), format, contourInterval: Math.max(0, num(exportInterval) ?? 0), cell: size, maxPoints: 50_000 }
  }
  const missing = source === 'file' && !imported ? t.needFile : source === 'map' && !earthwork ? t.needMap : null
  const available = missing ? [] : formatsFor(formats, source, imported?.report)
  const formatButtons = (list: ExportFormat[], request: (format: string) => EngineeringRequest) => (
    <div className="grid grid-cols-2 gap-2">
      {list.map((f) => (
        <button key={f.id} disabled={!!busy} onClick={() => run(f.id, () => request(f.id))} className="flex items-center justify-center gap-1 rounded-lg bg-stone-900/5 px-1 py-1.5 text-xs font-semibold hover:bg-stone-900/10 disabled:opacity-50" data-export={f.id}>
          {busy === f.id ? <Loader2 size={13} className="animate-spin" /> : <Download size={13} />} <bdi>{f.label}</bdi>
        </button>
      ))}
    </div>
  )
  const contourInterval = () => Math.max(0, num(interval) ?? 0)

  const action = (what: string, label: string, request: () => EngineeringRequest) => (
    <button
      className="flex items-center justify-center gap-2 rounded-lg bg-stone-900 px-3 py-2 text-sm font-semibold text-white transition hover:bg-stone-700 disabled:opacity-50"
      disabled={!!busy}
      onClick={() => run(what, request)}
      data-run={what}
    >
      {busy === what && <Loader2 size={15} className="animate-spin" />} {busy === what ? t.running : label}
    </button>
  )

  return (
    <div className="pointer-events-auto flex max-h-full w-80 flex-col overflow-hidden rounded-2xl bg-white/95 text-stone-800 shadow-lg ring-1 ring-black/5 backdrop-blur" data-engineering-panel>
      <div className="flex items-center gap-2 px-3 pt-3">
        <Calculator size={15} className="text-orange-500" />
        <h2 className="text-sm font-bold">{t.title}</h2>
        <button onClick={() => set({ open: false, picking: false })} className="ms-auto rounded-full p-1 hover:bg-stone-100" aria-label={t.close} title={t.close}>
          <X size={14} />
        </button>
      </div>
      <div className="mx-3 mt-2 flex rounded-xl bg-stone-900/5 p-0.5" role="tablist">
        {(Object.keys(t.tabs) as Tab[]).map((k) => (
          <button
            key={k}
            role="tab"
            aria-selected={tab === k}
            onClick={() => {
              setTab(k)
              setError(null)
              setNote(null)
              setNotes([])
            }}
            className={`flex-1 rounded-[10px] px-1 py-1.5 text-[11px] font-semibold transition ${tab === k ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500 hover:text-stone-800'}`}
            data-tab={k}
          >
            {t.tabs[k]}
          </button>
        ))}
      </div>
      <div className="flex min-h-0 flex-col gap-3 overflow-y-auto p-3">
        {tab !== 'survey' && !(tab === 'export' && source !== 'ground') && (
          <section className="flex flex-col gap-2">
            <h3 className="text-[11px] font-semibold text-stone-500">{t.area}</h3>
            <div className="grid grid-cols-3 gap-2">
              <Num label={t.cx} value={cx} onChange={(v) => set({ cx: v, terrain: null })} step="any" />
              <Num label={t.cz} value={cz} onChange={(v) => set({ cz: v, terrain: null })} step="any" />
              <Num label={t.size} value={size} onChange={(v) => set({ size: v, terrain: null })} step={50} />
            </div>
            {in3d && (
              <button onClick={() => set({ picking: !picking })} aria-pressed={picking} className={`flex items-center justify-center gap-1.5 rounded-lg px-2 py-1.5 text-xs font-semibold ${picking ? 'bg-orange-500 text-white' : 'bg-stone-900/5 hover:bg-stone-900/10'}`} data-pick-area>
                <Crosshair size={13} /> {picking ? t.picking : t.pick}
              </button>
            )}
          </section>
        )}

        {tab === 'terrain' && (
          <>
            <div className="grid grid-cols-2 gap-2">
              <Num label={t.interval} value={interval} onChange={setContourInterval} step={0.5} />
              <Num label={t.datum} value={datum} onChange={setDatum} step="any" placeholder={t.lowest} />
            </div>
            {action('terrain', t.runTerrain, () => ({ kind: 'terrain', tilesetUrl: url, area: area(), contourInterval: contourInterval(), datum: num(datum) }))}
            {terrain && (
              <div data-terrain-result>
                {sampled && <p className="mb-1 text-[11px] text-stone-500">{t.sampled(sampled)}</p>}
                <Row k={t.tin} v={`${fmt(terrain.vertices, 0)} / ${fmt(terrain.triangles, 0)}`} />
                <Row k={t.plan} v={`${fmt(terrain.area_2d, 0)} m²`} />
                <Row k={t.surface} v={`${fmt(terrain.area_3d, 0)} m²`} />
                <Row k={t.range} v={`${fmt(terrain.z_min)} – ${fmt(terrain.z_max)} m`} />
                <Row k={t.datum} v={fmt(terrain.datum)} />
                <Row k={t.above} v={`${fmt(terrain.volume_above_datum, 0)} m³`} />
                <Row k={t.below} v={`${fmt(terrain.volume_below_datum, 0)} m³`} />
                <Row k={t.contours} v={`${terrain.contours.length} (${terrain.contours.filter((c) => c.index).length})`} />
                <label className="mt-2 flex items-center gap-2 text-xs">
                  <input type="checkbox" checked={showContours} onChange={(e) => set({ showContours: e.target.checked })} data-show-contours /> {t.showContours}
                </label>
              </div>
            )}
          </>
        )}

        {tab === 'qa' && (
          <>
            <label className="flex flex-col gap-1 text-[11px] text-stone-500">
              {t.coords}
              <select value={projected ? 'p' : 'l'} onChange={(e) => setProjected(e.target.value === 'p')} className={field} data-cp-crs>
                <option value="l">{t.coordLocal}</option>
                <option value="p">{t.coordProjected}</option>
              </select>
            </label>
            <label className="flex flex-col gap-1 text-[11px] text-stone-500">
              {projected ? t.cpHint.projected : t.cpHint.local}
              <textarea value={csv} onChange={(e) => setCsv(e.target.value)} rows={5} placeholder="A, 10, 10, 19.9" className={`${field} font-mono text-xs`} dir="ltr" data-checkpoints />
            </label>
            <Num label={t.tol} value={tol} onChange={setTol} step={0.01} />
            {action('qa', t.runQa, () => {
              const checkpoints = parseCheckpoints(csv)
              if (!checkpoints.length) throw new Error(t.none)
              return { kind: 'checkpoints', tilesetUrl: url, area: area(), checkpoints, projected, tolerance: num(tol) ?? 0.1 }
            })}
            {qa && (
              <div data-qa-result>
                <p className="mb-1 text-[11px] text-stone-500">{t.sampled(qa.sampled)}</p>
                <Row k={t.used} v={`${qa.report.used} / ${qa.report.outside}`} />
                <Row k={t.rmse} v={<>{fmt(qa.report.rmse_z, 3)} m <Verdict ok={qa.report.passes} t={t} /></>} />
                <Row k={t.mean} v={`${fmt(qa.report.mean_dz, 3)} m`} />
                <Row k={t.std} v={`${fmt(qa.report.std_dz, 3)} m`} />
                <Row k={t.max} v={`${fmt(qa.report.max_abs_dz, 3)} m`} />
                <Row k={t.p95} v={`${fmt(qa.report.p95_abs_dz, 3)} m`} />
                <Row k={t.nssda} v={`${fmt(qa.report.nssda_95, 3)} m`} />
                <Row k={t.voids} v={qa.report.voids.length ? `${qa.report.voids.length} / ${fmt(qa.report.voids[0].area, 0)} m²` : '0'} />
              </div>
            )}
          </>
        )}

        {tab === 'import' && (
          <>
            <label className="flex flex-col gap-1 text-[11px] text-stone-500">
              {t.file}
              <input type="file" accept=".xml,.landxml,.gml,.citygml,.ifc" onChange={(e) => setFile(e.target.files?.[0] ?? null)} className={`${field} text-xs`} data-import-file />
            </label>
            {file && action('import', t.runImport, () => ({ kind: 'import', tilesetUrl: url, area: area(), file }))}
            {imported && (
              <div data-import-result={imported.report.placement}>
                <p className="mb-1 break-all text-xs font-semibold" dir="auto">{imported.file.name}</p>
                <p className={`mb-1 rounded-lg px-2 py-1.5 text-[11px] ${imported.report.placement === 'crs' ? 'bg-emerald-50 text-emerald-800' : 'bg-amber-50 text-amber-900'}`}>{t.placed[imported.report.placement]}</p>
                <Row k={t.crs} v={imported.report.crs ?? t.noCrs} />
                <Row k={t.extent} v={`${imported.report.max.map((v, i) => fmt(v - imported.report.min[i], 1)).join(' × ')} m`} />
                {imported.report.groups.map((g) => (
                  <Row key={g.kind} k={g.kind} v={fmt(g.count, 0)} />
                ))}
                {imported.report.without_height > 0 && <Row k={t.noHeight} v={fmt(imported.report.without_height, 0)} />}
                {imported.report.warnings.length > 0 && (
                  <div className="mt-2 rounded-lg bg-amber-50 px-2 py-1.5 text-[11px] text-amber-900">
                    <p className="font-semibold">{t.notRead}</p>
                    <ul dir="ltr">
                      {imported.report.warnings.slice(0, 20).map((w) => (
                        <li key={w}>{w}</li>
                      ))}
                    </ul>
                    {imported.report.warnings.length > 20 && <p>{t.more(imported.report.warnings.length - 20)}</p>}
                  </div>
                )}
                {in3d && (
                  <div className="mt-2 flex items-center gap-2 text-xs">
                    <label className="flex items-center gap-2">
                      <input type="checkbox" checked={showImported} onChange={(e) => set({ showImported: e.target.checked })} data-show-imported /> {t.showImported}
                    </label>
                    <button onClick={() => goTo(imported.report)} className="ms-auto rounded-lg bg-stone-900/5 px-2 py-1 font-semibold hover:bg-stone-900/10">{t.goto}</button>
                  </div>
                )}
                <button onClick={() => set({ imported: null, earthwork: null })} className="mt-2 rounded-lg bg-stone-900/5 px-2 py-1 text-xs font-semibold hover:bg-stone-900/10" data-import-remove>{t.remove}</button>
                <section className="mt-3 flex flex-col gap-2 border-t border-stone-100 pt-3" data-earthwork>
                  <h3 className="text-[11px] font-semibold text-stone-500">{t.earthwork}</h3>
                  {designs.length === 0 && <p className="text-[11px] text-stone-500">{t.needPlace}</p>}
                  {designs.length > 1 && (
                    <label className="flex flex-col gap-1 text-[11px] text-stone-500">
                      {t.design}
                      <select value={design} onChange={(e) => { setDesign(Number(e.target.value)); set({ earthwork: null }) }} className={field} data-design>
                        {designs.map((d, i) => (
                          <option key={i} value={i}>{d.name || d.kind}</option>
                        ))}
                      </select>
                    </label>
                  )}
                  {designs[design]?.faces &&
                    action('earthwork', t.runEarthwork, () => {
                      const [from, to] = designs[design].faces!
                      return { kind: 'earthwork', tilesetUrl: url, positions: imported.geometry.positions, indices: imported.geometry.indices.slice(from * 3, to * 3) }
                    })}
                  {earthwork && (
                    <div data-earthwork-result>
                      {sampled && <p className="mb-1 text-[11px] text-stone-500">{t.sampled(sampled)}</p>}
                      <Row k={t.cut} v={`${fmt(earthwork.cut, 1)} m³`} />
                      <Row k={t.fill} v={`${fmt(earthwork.fill, 1)} m³`} />
                      <Row k={t.net} v={`${fmt(earthwork.net, 1)} m³`} />
                      <Row k={t.cutFillArea} v={`${fmt(earthwork.cut_area, 0)} / ${fmt(earthwork.fill_area, 0)} m²`} />
                      <Row k={t.depth} v={`${fmt(earthwork.max_cut)} / ${fmt(earthwork.max_fill)} m`} />
                      <Row k={t.compared} v={`${fmt((100 * earthwork.compared_area) / earthwork.design_area, 1)} %`} />
                      <p className="mt-1 text-[11px] text-stone-500">{t.noSwell}</p>
                      <div className="mt-2 flex items-center gap-2 text-[11px]">
                        {t.cut}
                        <span className="h-2 flex-1 rounded" style={{ background: `linear-gradient(to ${document.dir === 'rtl' || document.documentElement.dir === 'rtl' ? 'left' : 'right'}, ${CUT_FILL_COLORS.join(',')})` }} />
                        {t.fill}
                      </div>
                      {in3d && (
                        <label className="mt-2 flex items-center gap-2 text-xs">
                          <input type="checkbox" checked={showEarthwork} onChange={(e) => set({ showEarthwork: e.target.checked })} data-show-earthwork /> {t.showMap}
                        </label>
                      )}
                    </div>
                  )}
                </section>
                {imported.report.items.length > 0 && (
                  <table className="mt-2 w-full table-fixed text-[11px]">
                    <thead className="text-stone-500">
                      <tr>
                        <th className="w-[30%] text-start font-normal">{t.kind}</th>
                        <th className="text-start font-normal">{t.name}</th>
                        <th className="w-[38%] text-end font-normal">{t.measure}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {imported.report.items.slice(0, MAX_ITEMS).map((x, i) => (
                        <tr key={i} className="align-top">
                          <td className="truncate pe-1" title={x.kind}>{x.kind}</td>
                          <td className="truncate pe-1" title={x.name} dir="auto">{x.name}</td>
                          <td className="whitespace-nowrap text-end font-mono tabular-nums">
                            <bdi dir="ltr">{fmt(x.value, x.value < 1e5 ? 2 : 0)} {x.unit}</bdi>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
                {imported.report.items.length > MAX_ITEMS && <p className="mt-1 text-[11px] text-stone-500">{t.more(imported.report.items.length - MAX_ITEMS)}</p>}
              </div>
            )}
          </>
        )}

        {tab === 'bim' && (
          <>
            <p className="text-[11px] text-stone-500">{t.bimHelp}</p>
            {action('buildings', t.runBim, () => ({ kind: 'buildings', tilesetUrl: url, area: area() }))}
            {bim && (
              <div className="flex flex-col gap-3" data-buildings-result>
                <div>
                  <Row k={t.buildings} v={`${bim.buildings.length} (${bim.closed})`} />
                  <Row k={t.footprint} v={`${fmt(bim.footprint, 0)} m²`} />
                  <Row k={t.solidVolume} v={`${fmt(bim.volume, 0)} m³`} />
                </div>
                <section>
                  <h3 className="text-[11px] font-semibold text-stone-500">{t.against}</h3>
                  {bim.scan ? (
                    <>
                      <Row k={t.scanPoints} v={fmt(bim.scan.points, 0)} />
                      <Row k={t.medianFit} v={`${fmt(bim.scan.median, 3)} m`} />
                      <Row k={t.fitP95} v={`${fmt(bim.scan.p95, 3)} m`} />
                      <Row k={t.within10} v={`${fmt(100 * bim.scan.within_10cm, 1)} %`} />
                      <Row k={t.unmodelled} v={`${fmt(100 * bim.unmodelled, 1)} %`} />
                      <p className="mt-1 text-[11px] text-stone-500">{t.farNote}</p>
                    </>
                  ) : (
                    <p className="text-[11px] text-stone-500">{t.noScan}</p>
                  )}
                </section>
                <section className="flex flex-col gap-2 border-t border-stone-100 pt-3">
                  <h3 className="text-[11px] font-semibold text-stone-500">{t.format}</h3>
                  <div className="grid grid-cols-2 items-end gap-2">
                    <Num label={t.thickness} value={thickness} onChange={setThickness} step={0.05} />
                    <label className="flex items-center gap-2 pb-2 text-xs">
                      <input type="checkbox" checked={withGround} onChange={(e) => setWithGround(e.target.checked)} data-with-ground /> {t.withGround}
                    </label>
                  </div>
                  <p className="text-[11px] text-stone-500">{t.thicknessNote}</p>
                  {formatButtons(
                    formats.filter((f) => f.buildings || f.surfaces === 'any'),
                    (format) => ({ kind: 'exportBuildings', tilesetUrl: url, area: area(), format, thickness: num(thickness) ?? 0.2, ground: withGround, edits: editsForExport() }),
                  )}
                </section>
                <section>
                  <h3 className="text-[11px] font-semibold text-stone-500">{bim.scan ? t.worst : t.largest}</h3>
                  <table className="w-full text-[11px]" data-buildings-table>
                    <thead>
                      <tr className="text-stone-500">
                        {[t.number, t.heightShort, t.parts, t.fitRmse].map((h) => (
                          <th key={h} className="py-1 text-start font-normal">{h}</th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      {[...bim.buildings]
                        .sort((a, b) => (b.scan?.rmse ?? -1) - (a.scan?.rmse ?? -1) || b.footprint - a.footprint)
                        .slice(0, MAX_ITEMS)
                        .map((b) => {
                          const r = Math.sqrt(b.footprint)
                          return (
                            <tr key={b.name} className="border-t border-stone-100 font-mono tabular-nums">
                              <td>
                                <button
                                  className="font-semibold underline disabled:no-underline"
                                  disabled={!in3d}
                                  onClick={() => goTo({ local_min: [b.x - r, b.base, b.z - r], local_max: [b.x + r, b.base + b.height, b.z + r] })}
                                >
                                  {b.name}
                                </button>
                              </td>
                              <td dir="ltr" className="text-start">{fmt(b.height, 1)} m</td>
                              <td>{b.roofs} / {b.walls}</td>
                              <td dir="ltr" className="text-start">{b.scan ? `${fmt(b.scan.rmse)} m` : '–'}</td>
                            </tr>
                          )
                        })}
                    </tbody>
                  </table>
                </section>
              </div>
            )}
          </>
        )}

        {tab === 'export' && (
          <>
            <label className="flex flex-col gap-1 text-[11px] text-stone-500">
              {t.source}
              <select value={source} onChange={(e) => setSource(e.target.value as Source)} className={field} data-export-source>
                {(Object.keys(t.sources) as Source[]).map((s) => (
                  <option key={s} value={s}>{t.sources[s]}</option>
                ))}
              </select>
            </label>
            {missing ? (
              <p className="text-xs text-stone-500">{missing}</p>
            ) : (
              <>
                {source !== 'map' && (
                  <div className="grid grid-cols-2 gap-2">
                    {source === 'ground' && <Num label={t.exportInterval} value={exportInterval} onChange={setExportInterval} step={0.5} />}
                    {available.some((f) => f.raster) && <Num label={t.cell} value={cell} onChange={setCell} step={0.5} />}
                  </div>
                )}
                <h3 className="text-[11px] font-semibold text-stone-500">{t.format}</h3>
                {available.length === 0 && <p className="text-xs text-stone-500">{t.noFormat}</p>}
                {formatButtons(available, exportRequest)}
              </>
            )}
          </>
        )}

        {tab === 'site' && (
          <>
            <p className="text-[11px] text-stone-500" data-parcel-state>{drawing ? t.drawingHint(parcel?.length ?? 0) : parcel ? t.parcelOf(parcel.length) : t.siteHint}</p>
            <div className="grid grid-cols-2 gap-2">
              <button onClick={() => (drawing ? set({ drawing: false }) : set({ drawing: true, picking: false, reshaping: false, corner: null, parcel: [], envelope: null }))} aria-pressed={drawing} className={`rounded-lg px-2 py-1.5 text-xs font-semibold ${drawing ? 'bg-blue-600 text-white' : 'bg-stone-900/5 hover:bg-stone-900/10'}`} data-draw-parcel>
                {drawing ? t.finishParcel : t.drawParcel}
              </button>
              {drawing && (parcel?.length ?? 0) > 0 && (
                <button onClick={() => set({ parcel: parcel!.slice(0, -1), envelope: null })} className="col-span-2 rounded-lg bg-stone-900/5 px-2 py-1.5 text-xs font-semibold hover:bg-stone-900/10" data-undo-corner>
                  {t.undoCorner}
                </button>
              )}
              {!drawing && parcel && parcel.length >= 3 && (
                <button onClick={() => set({ reshaping: !reshaping, corner: null })} aria-pressed={reshaping} className={`col-span-2 rounded-lg px-2 py-1.5 text-xs font-semibold ${reshaping ? 'bg-orange-500 text-white' : 'bg-stone-900/5 hover:bg-stone-900/10'}`} data-reshape>
                  {reshaping ? (corner == null ? t.pickCorner : t.placeCorner(corner + 1)) : t.moveCorners}
                </button>
              )}
              <button onClick={() => set({ drawing: false, reshaping: false, corner: null, parcel: null, envelope: null })} disabled={!parcel} className="rounded-lg bg-stone-900/5 px-2 py-1.5 text-xs font-semibold hover:bg-stone-900/10 disabled:opacity-40" data-clear-parcel>
                {t.clearParcel}
              </button>
            </div>
            <div className="grid grid-cols-2 gap-2">
              <Num label={t.setFront} value={setbacks.front} onChange={(v) => setSetbacks({ ...setbacks, front: v })} step={0.5} />
              <Num label={t.setRear} value={setbacks.rear} onChange={(v) => setSetbacks({ ...setbacks, rear: v })} step={0.5} />
              <Num label={t.setSide} value={setbacks.side} onChange={(v) => setSetbacks({ ...setbacks, side: v })} step={0.5} />
              <Num label={t.runoffC} value={setbacks.c} onChange={(v) => setSetbacks({ ...setbacks, c: v })} step={0.05} />
              <Num label={t.intensity} value={setbacks.i} onChange={(v) => setSetbacks({ ...setbacks, i: v })} step={5} />
              <Num label={t.frontSide} value={setbacks.edge} onChange={(v) => setSetbacks({ ...setbacks, edge: v })} step={1} />
              <Num label={t.maxHeight} value={String(maxHeight)} onChange={(v) => set({ maxHeight: Math.max(0, num(v) ?? 0) })} step={1} />
              <Num label={t.slopeIn} value={setbacks.slope} onChange={(v) => setSetbacks({ ...setbacks, slope: v })} step="any" placeholder={terrain ? t.fromTerrain : '0.02'} />
            </div>
            {action('site', t.runSite, () => {
              const a = area()
              // local x east, z south: northing is -z; the first side (south) faces the street
              const square: [number, number][] = [[a.minX, a.maxZ], [a.maxX, a.maxZ], [a.maxX, a.minZ], [a.minX, a.minZ]]
              const local = parcel && parcel.length >= 3 ? parcel : square
              const ring = toEN(local)
              const xs = local.map((p) => p[0]), zs = local.map((p) => p[1])
              const diagonal = Math.hypot(Math.max(...xs) - Math.min(...xs), Math.max(...zs) - Math.min(...zs))
              const front = parcel && parcel.length >= 3 ? Math.min(local.length - 1, Math.max(0, Math.round(num(setbacks.edge) ?? 1) - 1)) : 0
              const slope = num(setbacks.slope) ?? (terrain ? Math.max(1e-4, (terrain.z_max - terrain.z_min) / diagonal) : 0.02)
              return { kind: 'site', site: { ring, front_edge: front, front: num(setbacks.front) ?? 0, rear: num(setbacks.rear) ?? 0, side: num(setbacks.side) ?? 0, runoff_coefficient: num(setbacks.c) ?? 0.7, intensity: num(setbacks.i) ?? 100, slope } }
            })}
            {site && (
              <div data-site-result>
                <Row k={t.parcelArea} v={`${fmt(site.area, 0)} m²`} />
                <Row k={t.frontage} v={`${fmt(site.frontage, 1)} / ${fmt(site.depth, 1)} m`} />
                <Row k={t.buildable} v={`${fmt(site.buildable_area, 0)} m²`} />
                <Row k={t.coverage} v={`${fmt((100 * site.buildable_area) / site.area, 1)} %`} />
                <Row k={t.shape} v={fmt(site.shape_index, 2)} />
                <Row k={t.volume} v={`${fmt(site.buildable_area * maxHeight, 0)} m³`} />
                <Row k={t.tc} v={`${fmt(site.time_of_concentration, 1)} min`} />
                <Row k={t.peak} v={`${fmt(site.peak_flow * 1000, 1)} L/s`} />
              </div>
            )}
          </>
        )}

        {tab === 'survey' && (
          <>
            <h3 className="text-[11px] font-semibold text-stone-500">{t.start}</h3>
            <div className="grid grid-cols-2 gap-2">
              <Num label={t.easting} value={start.e} onChange={(e) => setStart({ ...start, e })} step="any" />
              <Num label={t.northing} value={start.n} onChange={(n) => setStart({ ...start, n })} step="any" />
              <Num label={t.elev} value={start.h} onChange={(h) => setStart({ ...start, h })} step="any" />
              <Num label={t.azimuth} value={start.az} onChange={(az) => setStart({ ...start, az })} step="any" />
            </div>
            <label className="flex flex-col gap-1 text-[11px] text-stone-500">
              {t.legs}
              <textarea value={legs} onChange={(e) => setLegs(e.target.value)} rows={5} placeholder="A, 90-00-05, 100.02" className={`${field} font-mono text-xs`} dir="ltr" data-legs />
            </label>
            <label className="flex items-center gap-2 text-xs">
              {t.transit}
              <select value={method} onChange={(e) => setMethod(e.target.value as typeof method)} className={`${field} flex-1 text-xs`} data-adjust-method>
                {(['compass', 'transit', 'crandall', 'least_squares'] as const).map((m) => (
                  <option key={m} value={m}>
                    {t.methods[m]}
                  </option>
                ))}
              </select>
            </label>
            {action('survey', t.runSurvey, () => {
              const stations = parseTraverse(legs)
              if (!stations.length) throw new Error(t.none)
              return { kind: 'traverse', traverse: { easting: num(start.e) ?? 0, northing: num(start.n) ?? 0, height: num(start.h), azimuth: num(start.az) ?? 0, stations, transit: method === 'transit', method } }
            })}
            {traverse && (
              <div data-survey-result>
                <Row k={t.angular} v={`${fmt(traverse.angular_misclosure, 1)}″`} />
                <Row k={t.linear} v={`${fmt(traverse.linear_misclosure, 3)} m`} />
                <Row k={t.precision} v={<>{traverse.precision ? `1:${fmt(traverse.precision, 0)}` : t.exact} <Verdict ok={traverse.passes} t={t} /></>} />
                <Row k={t.length} v={`${fmt(traverse.length, 3)} m`} />
                <Row k={t.enclosed} v={`${fmt(traverse.area, 1)} m²`} />
                <table className="mt-2 w-full font-mono text-[11px] tabular-nums" dir="ltr">
                  <thead className="text-stone-500">
                    <tr className="text-end">
                      <th className="text-start font-normal">{t.station}</th>
                      <th className="font-normal">E</th>
                      <th className="font-normal">N</th>
                      {traverse.points[0].height != null && <th className="font-normal">H</th>}
                      <th className="font-normal">{t.corr}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {traverse.points.map((p, i) => (
                      <tr key={i} className="text-end">
                        <td className="text-start">{p.id}</td>
                        <td>{p.easting.toFixed(3)}</td>
                        <td>{p.northing.toFixed(3)}</td>
                        {p.height != null && <td>{p.height.toFixed(3)}</td>}
                        <td>{p.correction.toFixed(3)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </>
        )}
        {note && (
          <p className="rounded-lg bg-emerald-50 px-3 py-2 text-xs text-emerald-800" data-engineering-note>
            {note}
            {notes.map((n) => (
              <bdi key={n} className="mt-1 block text-[11px] text-stone-600" dir="ltr">{n}</bdi>
            ))}
          </p>
        )}
        {error && (
          <p className="rounded-lg bg-red-50 px-3 py-2 text-xs text-red-700" role="alert">
            {error}
          </p>
        )}
      </div>
    </div>
  )
}
