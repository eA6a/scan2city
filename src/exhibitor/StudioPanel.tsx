import { AnimatePresence, motion } from 'framer-motion'
import { Building2, Check, FileSpreadsheet, LayoutTemplate, Loader2, Package, Palette, X } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { branding } from '../config/branding'
import { useT } from '../i18n'
import { setActivePackId } from './db'
import { flushStudio, useStudio } from './studioState'
import { BrandTab } from './tabs/BrandTab'
import { ModelsTab } from './tabs/ModelsTab'
import { PacksTab } from './tabs/PacksTab'
import { PlansTab } from './tabs/PlansTab'
import { PriceTab } from './tabs/PriceTab'

type Tab = 'brand' | 'prices' | 'plans' | 'models' | 'packs'

const TABS: [Tab, string, ReactNode][] = [
  ['brand', 'Brand', <Palette key="b" size={16} />],
  ['prices', 'Price list', <FileSpreadsheet key="p" size={16} />],
  ['plans', 'Floor plans', <LayoutTemplate key="f" size={16} />],
  ['models', '3D models', <Building2 key="m" size={16} />],
  ['packs', 'Packs', <Package key="k" size={16} />],
]

/**
 * Exhibitor studio: the booth team enters an exhibitor's material without touching code:
 * brand, price list, floor plans (traced into 3D), architect's models, and the pack file that
 * carries it all from the office laptop to the booth kiosk.
 */
export default function StudioPanel({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT()
  const pack = useStudio((s) => s.pack)
  const saving = useStudio((s) => s.saving)
  const [tab, setTab] = useState<Tab>('brand')
  const [unlocked, setUnlocked] = useState(!branding.staffPin)
  const [pin, setPin] = useState('')
  const [applying, setApplying] = useState(false)

  useEffect(() => {
    if (open && !useStudio.getState().pack) void useStudio.getState().load()
  }, [open])

  const apply = async () => {
    if (!pack) return
    setApplying(true)
    await flushStudio()
    setActivePackId(pack.id)
    location.reload()
  }

  return (
    <AnimatePresence>
      {open && (
        <motion.aside
          initial={{ opacity: 0, x: 60 }}
          animate={{ opacity: 1, x: 0 }}
          exit={{ opacity: 0, x: 60 }}
          transition={{ type: 'spring', stiffness: 380, damping: 36 }}
          className="card pointer-events-auto absolute end-4 top-4 bottom-4 z-40 flex w-[36rem] max-w-[calc(100vw-2rem)] flex-col overflow-hidden rounded-3xl bg-[#f6f2ec]"
          data-testid="studio"
        >
          <header className="flex items-center gap-3 border-b border-stone-900/5 bg-white px-5 py-4">
            <div className="grid h-11 w-11 place-items-center rounded-xl bg-brand/12 text-brand">
              <Package size={22} />
            </div>
            <div className="min-w-0 flex-1">
              <h2 className="text-xl font-extrabold text-stone-900">{t('Exhibitor studio')}</h2>
              <p className="flex items-center gap-1.5 truncate text-sm font-semibold text-stone-500">
                {pack?.name}
                {pack && (saving ? <Loader2 size={13} className="animate-spin" /> : <Check size={13} className="text-emerald-600" />)}
                <span className="text-xs font-medium text-stone-400">{saving ? t('Saving…') : t('Saved on this device')}</span>
              </p>
            </div>
            <button onClick={onClose} className="btn-ghost h-10 w-10 rounded-full" aria-label={t('Close')}>
              <X size={20} />
            </button>
          </header>

          {!unlocked ? (
            <form
              className="m-auto grid w-64 gap-3 text-center"
              onSubmit={(e) => {
                e.preventDefault()
                if (pin === branding.staffPin) setUnlocked(true)
                else setPin('')
              }}
            >
              <p className="font-bold text-stone-700">{t('Staff PIN')}</p>
              <input autoFocus type="password" inputMode="numeric" value={pin} onChange={(e) => setPin(e.target.value)} className="h-12 rounded-xl bg-white text-center text-2xl tracking-[0.4em] ring-2 ring-black/5 outline-none focus:ring-brand" />
              <button className="btn-brand h-11">{t('Open')}</button>
            </form>
          ) : (
            <>
              <nav className="flex gap-1 overflow-x-auto border-b border-stone-900/5 bg-white px-3 py-2">
                {TABS.map(([id, label, icon]) => (
                  <button
                    key={id}
                    onClick={() => setTab(id)}
                    className={`flex h-9 shrink-0 items-center gap-1.5 rounded-xl px-3 text-sm font-bold transition ${tab === id ? 'bg-stone-900 text-white' : 'text-stone-600 hover:bg-stone-900/5'}`}
                    data-testid={`studio-tab-${id}`}
                  >
                    {icon} {t(label)}
                  </button>
                ))}
              </nav>
              <div className="min-h-0 flex-1 overflow-y-auto p-4">
                {pack ? (
                  <>
                    {tab === 'brand' && <BrandTab />}
                    {tab === 'prices' && <PriceTab />}
                    {tab === 'plans' && <PlansTab />}
                    {tab === 'models' && <ModelsTab />}
                    {tab === 'packs' && <PacksTab onApply={apply} />}
                  </>
                ) : (
                  <Loader2 className="m-auto mt-10 animate-spin text-stone-400" />
                )}
              </div>
              <footer className="flex items-center gap-3 border-t border-stone-900/5 bg-white px-5 py-3">
                <p className="flex-1 text-xs leading-snug text-stone-500">{t('Applying saves the pack and restarts the app with it (about 3 seconds).')}</p>
                <button onClick={apply} disabled={!pack || applying} className="btn-brand h-11 px-5" data-testid="studio-apply">
                  {applying ? <Loader2 size={18} className="animate-spin" /> : <Check size={18} />} {t('Apply on this screen')}
                </button>
              </footer>
            </>
          )}
        </motion.aside>
      )}
    </AnimatePresence>
  )
}
