/** Layer list, legend and attributes of the clicked feature for the GIS overlay (scene/GisLayer). */
import { Layers, X } from 'lucide-react'
import { useState } from 'react'

import { LAYERS, useGis, type GisSummary, type LayerKey } from '../gis/gis'
import { useStore } from '../store/useStore'

export const GIS_STR = {
  en: {
    title: 'GIS layers',
    buildings: 'Buildings',
    roads: 'Road surface',
    paved: 'Paved areas',
    centerlines: 'Centre lines',
    trees: 'Trees',
    water: 'Water',
    bridges: 'Bridges',
    hint: 'Click a feature for its attributes',
    loading: 'Loading layers…',
    download: 'Download',
  },
  ar: {
    title: 'طبقات GIS',
    buildings: 'المباني',
    roads: 'أسطح الشوارع',
    paved: 'مساحات مرصوفة',
    centerlines: 'محاور الشوارع',
    trees: 'الأشجار',
    water: 'المياه',
    bridges: 'الجسور',
    hint: 'انقر على أي عنصر لعرض بياناته',
    loading: 'جارٍ تحميل الطبقات…',
    download: 'تنزيل',
  },
}

/** Attribute names and units (keys from extract.rs). */
export const FIELDS: Record<string, { en: string; ar: string; unit?: string }> = {
  id: { en: 'ID', ar: 'المعرّف' },
  scan_walls: { en: 'Measured walls', ar: 'الجدران المقيسة' },
  scan_openings: { en: 'Openings found', ar: 'الفتحات المكتشفة' },
  photo_walls: { en: 'Walls with photos', ar: 'جدران بالصور' },
  kind: { en: 'Kind', ar: 'النوع' },
  type: { en: 'Type', ar: 'النوع' },
  height_m: { en: 'Height', ar: 'الارتفاع', unit: 'm' },
  floors_est: { en: 'Floors (est.)', ar: 'الطوابق (تقديري)' },
  footprint_m2: { en: 'Footprint', ar: 'مساحة البصمة', unit: 'm²' },
  area_m2: { en: 'Area', ar: 'المساحة', unit: 'm²' },
  roof_type: { en: 'Roof', ar: 'نوع السقف' },
  roof_planes: { en: 'Roof planes', ar: 'مستويات السقف' },
  orientation_deg: { en: 'Orientation', ar: 'الاتجاه', unit: '°' },
  ground_elev_m: { en: 'Ground elevation', ar: 'منسوب الأرض', unit: 'm' },
  roof_top_elev_m: { en: 'Roof top elevation', ar: 'منسوب أعلى السقف', unit: 'm' },
  length_m: { en: 'Length', ar: 'الطول', unit: 'm' },
  width_m: { en: 'Width', ar: 'العرض', unit: 'm' },
  crown_diameter_m: { en: 'Crown diameter', ar: 'قطر التاج', unit: 'm' },
  crown_base_m: { en: 'Crown base', ar: 'قاعدة التاج', unit: 'm' },
  surface_elev_m: { en: 'Surface elevation', ar: 'منسوب السطح', unit: 'm' },
  deck_elev_m: { en: 'Deck elevation', ar: 'منسوب سطح الجسر', unit: 'm' },
  clearance_m: { en: 'Clearance', ar: 'الخلوص تحته', unit: 'm' },
  points: { en: 'LiDAR points', ar: 'نقاط الليدار' },
  surface: { en: 'Surface', ar: 'السطح' },
}

/** Feature count shown next to each layer, from summary.json. */
function count(s: GisSummary, k: LayerKey): number | null {
  const L = s.layers
  const n = (v: unknown) => (typeof v === 'number' ? v : null)
  switch (k) {
    case 'roads':
      return null
    case 'paved':
      return n(L.roads?.paved_areas)
    case 'centerlines':
      return n(L.road_centerlines?.segments)
    default:
      return n(L[k]?.count)
  }
}

const fmt = (v: unknown) => (typeof v === 'number' ? (Number.isInteger(v) ? v.toLocaleString('en') : v.toFixed(2)) : String(v))

export function GisPanel() {
  const lang = useStore((s) => s.lang)
  const t = GIS_STR[lang]
  const { visible, toggle, datasets, selected, select } = useGis()
  const [open, setOpen] = useState(true)
  const ds = datasets[0]
  return (
    <div className="pointer-events-auto absolute start-4 top-4 z-30 w-64 text-sm" data-gis-panel>
      <div className="overflow-hidden rounded-2xl bg-white/95 text-stone-800 shadow-xl backdrop-blur">
        <button onClick={() => setOpen((o) => !o)} className="flex w-full items-center gap-2 px-3.5 py-2.5 font-bold">
          <Layers size={16} className="text-emerald-700" /> {t.title}
          {ds && (
            <span className="ms-auto truncate font-mono text-[11px] font-normal text-stone-500" dir="ltr">
              {ds.summary.name}
            </span>
          )}
        </button>
        {open && (
          <div className="border-t border-stone-200 px-2 py-1.5">
            {!ds && <p className="px-1.5 py-1 text-xs text-stone-500">{t.loading}</p>}
            {ds &&
              LAYERS.map(({ key, color }) => (
                <label key={key} className="flex cursor-pointer items-center gap-2 rounded-lg px-1.5 py-1 hover:bg-stone-100" data-gis-layer={key}>
                  <input type="checkbox" checked={visible[key]} onChange={() => toggle(key)} className="accent-emerald-700" />
                  <span className="h-3 w-3 rounded-sm" style={{ background: color }} />
                  <span>{t[key]}</span>
                  <span className="ms-auto text-xs text-stone-500" dir="ltr">
                    {count(ds.summary, key) ?? ''}
                  </span>
                </label>
              ))}
            {ds && <p className="px-1.5 pb-1 pt-1.5 text-[11px] text-stone-400">{t.hint}</p>}
          </div>
        )}
      </div>

      {selected && (
        <div className="mt-2 overflow-hidden rounded-2xl bg-white/95 text-stone-800 shadow-xl backdrop-blur" data-gis-feature>
          <div className="flex items-center gap-2 border-b border-stone-200 px-3.5 py-2 font-semibold">
            <span className="h-3 w-3 rounded-sm" style={{ background: LAYERS.find((l) => l.key === selected.layer)?.color }} />
            {t[selected.layer]}
            <button onClick={() => select(null)} className="ms-auto rounded-full p-1 hover:bg-stone-100" aria-label="close">
              <X size={14} />
            </button>
          </div>
          <table className="w-full text-xs">
            <tbody>
              {Object.entries(selected.props).map(([k, v]) => (
                <tr key={k} className="border-t border-stone-100 first:border-0">
                  <td className="px-3.5 py-1 text-stone-500">{FIELDS[k]?.[lang] ?? k}</td>
                  <td className="px-3.5 py-1 text-end font-medium" dir="ltr">
                    {fmt(v)}
                    {FIELDS[k]?.unit ? ` ${FIELDS[k].unit}` : ''}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  )
}
