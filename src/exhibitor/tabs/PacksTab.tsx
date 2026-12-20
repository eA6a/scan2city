import { CheckCircle2, ClipboardList, Download, FolderInput, Map as MapIcon, Plus, RotateCcw, Trash2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { branding } from '../../config/branding'
import { useT } from '../../i18n'
import { downloadFile, slug, toProjectFile } from '../../lib/project'
import { useStore } from '../../store/useStore'
import { activePackId, deletePack, listPacks, setActivePackId } from '../db'
import { emptyPack, type ExhibitorPack } from '../pack'
import { exportPack, importPack } from '../packFile'
import { flushStudio, useStudio } from '../studioState'
import { Field, FilePick, inputCls, kb, Section } from '../ui'

const ASK = [
  'Logo (transparent PNG or SVG) and the brand colour',
  'Project name, tagline and developer name in Arabic and English',
  'Price list in Excel: unit number, floor, layout, bedrooms, area, price, status',
  'Floor plan of each home layout (PDF or image)',
  'The 3D model of each building (GLB, or Revit / SketchUp / IFC for our team to convert)',
  'The plot location (a Google Maps pin) and a brochure link for the QR code',
]

/** Packs on this device: name, the plan inside, export / import, switching exhibitors. */
export function PacksTab({ onApply }: { onApply: () => void }) {
  const t = useT()
  const pack = useStudio((s) => s.pack)!
  const update = useStudio((s) => s.update)
  const [list, setList] = useState<ExhibitorPack[]>([])
  const [note, setNote] = useState<string | null>(null)
  const active = activePackId()
  const refresh = () => void listPacks().then(setList, () => setList([]))
  useEffect(refresh, [pack.id])

  const savePlan = () => {
    const { layout, site } = useStore.getState()
    update((p) => ({ ...p, layout: toProjectFile(layout, p.name, site) }))
    setNote(t('The master plan on screen is in the pack.'))
  }
  const doExport = async () => {
    await flushStudio()
    downloadFile(`${slug(pack.name)}.mpb`, await exportPack(useStudio.getState().pack!), 'application/zip')
  }
  const doImport = async (f: File) => {
    try {
      await flushStudio()
      const p = await importPack(f)
      useStudio.getState().replace(p)
      setNote(t('Imported “{name}”. Apply it to use it on this screen.', { name: p.name }))
      refresh()
    } catch (e) {
      setNote(e instanceof Error ? t(e.message) : t('Couldn’t open file'))
    }
  }
  const fresh = async () => {
    await flushStudio()
    const p = emptyPack(t('New exhibitor'))
    const { logo: _logo, ...brand } = branding
    p.brand = { ...brand }
    useStudio.getState().replace(p)
    setNote(null)
  }
  const size = (p: ExhibitorPack) => Object.values(p.assets).reduce((n, a) => n + a.size, 0)

  return (
    <div className="grid gap-3">
      <Section title={t('This pack')}>
        <Field label={t('Pack name')}>
          <input className={inputCls} value={pack.name} onChange={(e) => update((p) => ({ ...p, name: e.target.value }))} />
        </Field>
        <div className="mt-3 flex items-center gap-2 rounded-xl bg-stone-900/[0.04] p-3 text-sm">
          <MapIcon size={16} className="text-brand" />
          <span className="flex-1 font-semibold text-stone-700">
            {pack.layout
              ? t('Master plan: {n} buildings{site}', { n: pack.layout.buildings.length, site: pack.layout.site ? ` · ${pack.layout.site.area}` : '' })
              : t('No master plan in the pack yet (the plan on screen stays as it is).')}
          </span>
          <button onClick={savePlan} className="btn-ghost h-9 px-3 text-xs ring-1 ring-black/10" data-testid="pack-save-plan">
            {pack.layout ? t('Update from screen') : t('Save plan on screen')}
          </button>
        </div>
        {note && (
          <p className="mt-2 flex items-center gap-2 text-sm font-semibold text-emerald-700">
            <CheckCircle2 size={16} /> {note}
          </p>
        )}
      </Section>

      <Section title={t('Move between computers')} hint={t('Prepare the pack in the office, export it, then import it on the booth kiosk. One file holds everything.')}>
        <div className="flex flex-wrap gap-2">
          <button onClick={doExport} className="btn-ghost h-11 px-4 ring-1 ring-black/10" data-testid="pack-export">
            <Download size={18} /> {t('Export pack (.mpb)')}
          </button>
          <FilePick accept=".mpb,.zip,application/zip" onFile={doImport} className="btn-ghost h-11 px-4 ring-1 ring-black/10" testId="pack-import">
            <FolderInput size={18} /> {t('Import pack')}
          </FilePick>
          <button onClick={fresh} className="btn-ghost h-11 px-4 ring-1 ring-black/10">
            <Plus size={18} /> {t('New pack')}
          </button>
        </div>
      </Section>

      <Section title={t('Packs on this device')}>
        <ul className="grid gap-1.5">
          {list.length === 0 && <li className="text-sm text-stone-400">{t('None saved yet.')}</li>}
          {list.map((p) => (
            <li key={p.id} className="flex items-center gap-2 rounded-xl px-3 py-2 ring-1 ring-black/5">
              <div className="min-w-0 flex-1">
                <p className="truncate font-bold text-stone-800">
                  {p.name} {p.id === active && <span className="ms-1 rounded-full bg-brand/12 px-2 py-0.5 text-xs text-brand">{t('On screen')}</span>}
                </p>
                <p className="text-xs text-stone-400">
                  {new Date(p.updatedAt).toLocaleString()} · {kb(size(p))}
                </p>
              </div>
              {p.id !== active && (
                <button
                  onClick={async () => {
                    await flushStudio()
                    setActivePackId(p.id)
                    location.reload()
                  }}
                  className="btn-ghost h-9 px-3 text-xs ring-1 ring-black/10"
                >
                  {t('Use')}
                </button>
              )}
              <button
                onClick={async () => {
                  if (!window.confirm(t('Delete the pack “{name}” from this device?', { name: p.name }))) return
                  await deletePack(p)
                  if (p.id === pack.id) await fresh()
                  refresh()
                }}
                className="btn-ghost h-9 w-9 text-stone-400 hover:text-red-500"
                aria-label={t('Remove')}
              >
                <Trash2 size={15} />
              </button>
            </li>
          ))}
        </ul>
        {active && (
          <button
            onClick={() => {
              setActivePackId(null)
              location.reload()
            }}
            className="btn-ghost mt-3 h-9 px-3 text-xs text-stone-500"
          >
            <RotateCcw size={14} /> {t('Back to the demo project')}
          </button>
        )}
      </Section>

      <Section title={t('What to ask the exhibitor for')} right={<ClipboardList size={18} className="text-brand" />}>
        <ul className="grid gap-1.5 text-sm text-stone-600">
          {ASK.map((a) => (
            <li key={a} className="flex gap-2">
              <span className="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-brand" /> {t(a)}
            </li>
          ))}
        </ul>
        <button onClick={onApply} className="btn-brand mt-4 h-11 w-full">
          {t('Apply this pack on this screen')}
        </button>
      </Section>
    </div>
  )
}
