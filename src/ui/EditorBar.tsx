import { motion } from 'framer-motion'
import { Download, FolderOpen, Globe, Handshake, Maximize, PackageOpen, Sparkles, Users } from 'lucide-react'
import { toggleFullscreen } from '../hooks/useKiosk'
import { useRef, useState } from 'react'
import { branding } from '../config/branding'
import { SITE_PRESETS } from '../config/sites'
import { downloadFile, fromProjectFile, slug, toProjectFile } from '../lib/project'
import { totalUnits } from '../lib/grid'
import { masterPlanEngine } from '../engine/MasterPlanEngine'
import { useStore } from '../store/useStore'
import { Logo } from './Logo'
import { ModeToggle } from './ModeToggle'
import { LangToggle } from './LangToggle'
import { useLocal, useT } from '../i18n'

export function EditorBar({ onOpenLeads, onOpenSite, onOpenOffer, onOpenStudio }: { onOpenLeads: () => void; onOpenSite: () => void; onOpenOffer: () => void; onOpenStudio: () => void }) {
  const fileRef = useRef<HTMLInputElement>(null)
  const leads = useStore((s) => s.leads.length + s.offers.length)
  const site = useStore((s) => s.site)
  const t = useT()
  const local = useLocal()
  const [toast, setToast] = useState<string | null>(null)

  const flash = (msg: string) => {
    setToast(msg)
    window.setTimeout(() => setToast(null), 2600)
  }

  const save = () => {
    const { layout, site: current } = useStore.getState()
    const file = toProjectFile(layout, branding.projectName, current)
    downloadFile(`${slug(branding.projectName)}.json`, JSON.stringify(file, null, 2), 'application/json')
    flash(t('Project saved'))
  }

  const load = async (f: File | undefined) => {
    if (!f) return
    try {
      const data = JSON.parse(await f.text())
      const layout = fromProjectFile(data)
      const s = useStore.getState()
      s.loadLayout(layout)
      // the Rust/WASM engine validates the plan and counts its residences (TypeScript fallback)
      const metrics = await masterPlanEngine.analyzeLayout(layout)
      if (metrics.residential_units !== totalUnits(layout.buildings)) console.warn('Rust engine and HUD disagree on residences', metrics)
      flash(t('Loaded {n} buildings · {u} residences', { n: layout.buildings.length, u: metrics.residential_units.toLocaleString('en-US') }))
      // Put the plan back on its site: baked preset if we have it, otherwise fetch live.
      const meta = data?.site
      if (meta && typeof meta.lat === 'number' && typeof meta.lon === 'number') {
        if (SITE_PRESETS.some((p) => p.id === meta.id)) await s.showPresetSite(meta.id)
        else await s.showLiveSite(meta)
      } else s.showDemoSite()
    } catch (err) {
      flash(err instanceof Error ? t('Couldn’t open file: {msg}', { msg: err.message }) : t('Couldn’t open file'))
    } finally {
      if (fileRef.current) fileRef.current.value = ''
    }
  }

  return (
    <motion.header
      initial={{ y: -30, opacity: 0 }}
      animate={{ y: 0, opacity: 1 }}
      exit={{ y: -30, opacity: 0 }}
      transition={{ type: 'spring', stiffness: 380, damping: 34 }}
      className="card pointer-events-auto relative flex items-center gap-4 py-2 pe-2 ps-2.5"
    >
      <div className="flex min-w-0 items-center gap-3 pe-2">
        <Logo size={40} />
        <div className="min-w-0 leading-tight">
          <p className="truncate font-extrabold text-stone-900">{local(branding.projectName, branding.projectNameAr)}</p>
          <p className="text-xs font-semibold text-stone-500">{t('Master Plan Editor')}</p>
        </div>
      </div>
      <ModeToggle />
      <div className="ms-auto flex items-center gap-1">
        <button onClick={onOpenSite} className="btn-ghost max-w-[14rem] px-3 py-2 text-sm" title={t('Choose the site location')}>
          <Globe size={16} className="shrink-0" /> <span className="truncate">{site ? site.area : t('Site')}</span>
        </button>
        <LangToggle className="btn-ghost h-9 w-11 rounded-xl text-sm" />
        <button onClick={toggleFullscreen} className="btn-ghost h-9 w-9" title={t('Full screen (F)')} aria-label={t('Full screen (F)')}>
          <Maximize size={16} />
        </button>
        <span className="mx-1 h-6 w-px bg-stone-900/10" />
        <button onClick={() => useStore.getState().newProject()} className="btn-ghost px-3 py-2 text-sm" title={t('Reset to the example compound')}>
          <Sparkles size={16} /> {t('New Project')}
        </button>
        <button onClick={() => fileRef.current?.click()} className="btn-ghost px-3 py-2 text-sm">
          <FolderOpen size={16} /> {t('Open')}
        </button>
        <button onClick={save} className="btn-ghost px-3 py-2 text-sm">
          <Download size={16} /> {t('Save')}
        </button>
        <button onClick={onOpenStudio} className="btn-ghost px-3 py-2 text-sm" title={t('Brand, price list, floor plans and 3D models of an exhibitor')} data-testid="open-studio">
          <PackageOpen size={16} /> {t('Exhibitor data')}
        </button>
        <button onClick={onOpenOffer} className="btn ms-1 px-3.5 py-2 text-sm text-brand ring-2 ring-brand/70 hover:bg-brand/8" title={t('Generate a proposal for an exhibitor')}>
          <Handshake size={16} /> {t('Get proposal')}
        </button>
        <button onClick={onOpenLeads} className="btn-brand ms-1 px-3.5 py-2 text-sm">
          <Users size={16} /> {t('Leads')}
          <span className="rounded-md bg-black/15 px-1.5 text-xs tabular-nums">{leads}</span>
        </button>
      </div>
      <input ref={fileRef} type="file" accept="application/json,.json" hidden onChange={(e) => load(e.target.files?.[0])} />
      {toast && (
        <motion.div
          initial={{ opacity: 0, y: -6 }}
          animate={{ opacity: 1, y: 0 }}
          className="absolute top-full end-2 mt-2 rounded-xl bg-stone-900 px-3.5 py-2 text-sm font-semibold text-white shadow-lg"
        >
          {toast}
        </motion.div>
      )}
    </motion.header>
  )
}
