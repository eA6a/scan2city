import { AlertTriangle, CheckCircle2, FileDown, FileUp, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { useT } from '../../i18n'
import { inventoryFor, type Inventory } from '../../lib/inventory'
import { downloadFile, slug } from '../../lib/project'
import { useStore } from '../../store/useStore'
import { readPriceList, priceTemplate, type PriceListResult } from '../priceList'
import { useStudio } from '../studioState'
import { FilePick, Section } from '../ui'

/** Prices, availability and areas from the exhibitor's spreadsheet. */
export function PriceTab() {
  const t = useT()
  const pack = useStudio((s) => s.pack)!
  const update = useStudio((s) => s.update)
  const buildings = useStore((s) => s.layout.buildings)
  const [result, setResult] = useState<PriceListResult | null>(null)
  const invs = buildings.map((b) => inventoryFor(b)).filter((x): x is Inventory => !!x)
  const homes = invs.reduce((n, i) => n + i.units.length, 0)

  const template = () => downloadFile(`${slug(pack.name)}-price-list.csv`, priceTemplate(invs), 'text/csv;charset=utf-8')

  const upload = async (f: File) => {
    const text = await f.text()
    const normalize = (value: string) => value.trim().toLowerCase()
    const unitInfo = new Map<string, { floor: number; layout: string }>()
    for (const inv of invs)
      for (const unit of inv.units) {
        const info = { floor: unit.floor, layout: unit.kind }
        unitInfo.set(`${normalize(inv.building.name)}|${normalize(unit.code)}`, info)
        unitInfo.set(`${normalize(inv.building.id)}|${normalize(unit.code)}`, info)
      }
    const known = (building: string, unit: string) => unitInfo.get(`${normalize(building)}|${normalize(unit)}`) ?? false
    const res = readPriceList(text, known)
    setResult(res)
    if (res.rows.length) update((p) => ({ ...p, units: res.rows }))
  }

  return (
    <div className="grid gap-3">
      <Section title={t('Price list')} hint={t('Upload unit data using the CSV template. indoor_m2 is the internal area; outdoor_m2 is the balcony, terrace or garden area. Floor and layout are checked against each unit.')}>
        <ol className="mb-4 grid gap-1.5 text-sm text-stone-600">
          <li>1. {t('Download the template ({n} homes in this plan).', { n: homes })}</li>
          <li>2. {t('Fill in indoor_m2, outdoor_m2, price, status (available / reserved / sold) and view in Excel or Google Sheets.')}</li>
          <li>3. {t('Save as CSV (UTF-8) and upload it here.')}</li>
        </ol>
        <div className="flex flex-wrap gap-2">
          <button onClick={template} className="btn-ghost h-11 px-4 ring-1 ring-black/10">
            <FileDown size={18} /> {t('Download template (CSV)')}
          </button>
          <FilePick accept=".csv,text/csv,text/plain" onFile={upload} className="btn-brand h-11 px-4" testId="price-input">
            <FileUp size={18} /> {t('Upload price list')}
          </FilePick>
          {pack.units.length > 0 && (
            <button
              onClick={() => {
                update((p) => ({ ...p, units: [] }))
                setResult(null)
              }}
              className="btn-ghost h-11 px-3 text-stone-400 hover:text-red-500"
              aria-label={t('Clear the price list')}
            >
              <Trash2 size={18} />
            </button>
          )}
        </div>
      </Section>

      {result && (
        <Section title={t('Import result')}>
          <p className="flex items-center gap-2 font-bold text-emerald-700" data-testid="price-result">
            <CheckCircle2 size={18} /> {t('{n} homes updated', { n: result.rows.length })}
          </p>
          {result.unknown > 0 && <p className="mt-1 text-sm text-stone-500">{t('{n} rows are not in this plan and were skipped.', { n: result.unknown })}</p>}
          {result.errors.length > 0 && (
            <div className="mt-3 rounded-xl bg-amber-50 p-3">
              <p className="flex items-center gap-2 text-sm font-bold text-amber-800">
                <AlertTriangle size={16} /> {t('{n} rows need fixing', { n: result.errors.length })}
              </p>
              <ul className="mt-1.5 max-h-40 overflow-y-auto text-sm text-amber-900">
                {result.errors.slice(0, 50).map((e, i) => (
                  <li key={i} dir="ltr" className="text-start">
                    {t('Line {n}', { n: e.line })}: {e.message}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </Section>
      )}

      {pack.units.length > 0 && (
        <Section title={t('In this pack')} hint={t('{n} homes take their price and status from the exhibitor’s list.', { n: pack.units.length })}>
          <div className="max-h-64 overflow-auto rounded-xl ring-1 ring-black/5">
            <table className="w-full text-sm tabular-nums" dir="ltr">
              <thead className="sticky top-0 bg-stone-50 text-xs text-stone-500">
                <tr>
                  {['Building', 'Unit', 'Beds', 'Indoor m²', 'Price', 'Status'].map((h) => (
                    <th key={h} className="px-2.5 py-2 text-start font-bold">
                      {t(h)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {pack.units.slice(0, 200).map((r) => (
                  <tr key={`${r.building}|${r.unit}`} className="border-t border-stone-900/5">
                    <td className="px-2.5 py-1.5 text-stone-600">{r.building}</td>
                    <td className="px-2.5 py-1.5 font-bold">{r.unit}</td>
                    <td className="px-2.5 py-1.5">{r.bedrooms ?? '·'}</td>
                    <td className="px-2.5 py-1.5">{r.area ?? '·'}</td>
                    <td className="px-2.5 py-1.5">{r.price?.toLocaleString('en-US') ?? '·'}</td>
                    <td className="px-2.5 py-1.5">{r.status ? t(r.status === 'available' ? 'Available' : r.status === 'sold' ? 'Sold' : 'Reserved') : '·'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Section>
      )}
    </div>
  )
}
