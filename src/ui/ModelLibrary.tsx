import { AnimatePresence, motion } from 'framer-motion'
import { X } from 'lucide-react'
import { useState } from 'react'
import { BUILDINGS } from '../lib/buildings'
import type { BuildingType } from '../lib/types'
import { useT } from '../i18n'
import { useStore } from '../store/useStore'

/**
 * The model stock: every hand-modelled building made for the platform (Blender, see assets-src/),
 * with a studio thumbnail, its footprint and residences. Picking one selects it as the build tool.
 */
type Category = 'Homes' | 'Community' | 'Business'

export const LIBRARY: { type: BuildingType; category: Category }[] = [
  { type: 'najdi', category: 'Homes' },
  { type: 'villa', category: 'Homes' },
  { type: 'townhouse', category: 'Homes' },
  { type: 'gate', category: 'Community' },
  { type: 'clubhouse', category: 'Community' },
  { type: 'clinic', category: 'Community' },
  { type: 'hotel', category: 'Community' },
  { type: 'souq', category: 'Community' },
  { type: 'office', category: 'Business' },
  { type: 'sales', category: 'Business' },
  { type: 'expo', category: 'Business' },
]

const CATEGORIES: (Category | 'All')[] = ['All', 'Homes', 'Community', 'Business']

export function ModelLibrary({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT()
  const tool = useStore((s) => s.tool)
  const [cat, setCat] = useState<Category | 'All'>('All')
  const items = LIBRARY.filter((m) => cat === 'All' || m.category === cat)
  const pick = (type: BuildingType) => {
    useStore.getState().setTool(type)
    onClose()
  }
  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="pointer-events-auto fixed inset-0 z-50 flex items-center justify-center bg-stone-900/40 p-6 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          onClick={onClose}
          data-testid="model-library"
        >
          <motion.div
            className="card flex max-h-full w-full max-w-5xl flex-col overflow-hidden p-6"
            initial={{ y: 24, scale: 0.98 }}
            animate={{ y: 0, scale: 1 }}
            exit={{ y: 24, scale: 0.98 }}
            transition={{ type: 'spring', stiffness: 380, damping: 32 }}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-start gap-4">
              <div className="flex-1">
                <h2 className="text-2xl font-extrabold tracking-tight text-stone-900">{t('Model library')}</h2>
                <p className="mt-1 text-sm text-stone-500">{t('Every model built for the platform. Tap one to start placing it.')}</p>
              </div>
              <button onClick={onClose} className="btn-ghost h-10 w-10 rounded-full" aria-label={t('Close')}>
                <X size={20} />
              </button>
            </div>
            <div className="mt-4 flex gap-1 rounded-xl bg-stone-900/5 p-1" role="tablist">
              {CATEGORIES.map((c) => (
                <button
                  key={c}
                  role="tab"
                  aria-selected={cat === c}
                  onClick={() => setCat(c)}
                  className={`flex-1 rounded-lg py-2 text-sm font-bold transition ${cat === c ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500 hover:text-stone-800'}`}
                >
                  {t(c)}
                </button>
              ))}
            </div>
            <div className="mt-4 grid min-h-0 grid-cols-2 gap-3 overflow-y-auto pb-1 sm:grid-cols-3 lg:grid-cols-4">
              {items.map(({ type }) => {
                const def = BUILDINGS[type]
                const active = tool === type
                return (
                  <button
                    key={type}
                    onClick={() => pick(type)}
                    data-testid={`library-${type}`}
                    className={`group flex flex-col overflow-hidden rounded-2xl border text-start transition ${active ? 'border-brand ring-2 ring-brand' : 'border-stone-900/10 hover:border-stone-900/25 hover:shadow-md'}`}
                  >
                    <div className="aspect-[3/2] w-full overflow-hidden bg-[#ede0cc]">
                      <img src={`${import.meta.env.BASE_URL}thumbs/${type}.jpg`} alt={t(def.label)} loading="lazy" className="h-full w-full object-cover transition duration-300 group-hover:scale-105" />
                    </div>
                    <div className="flex flex-1 flex-col gap-1 p-3">
                      <p className="text-sm font-extrabold text-stone-900">{t(def.label)}</p>
                      <p className="line-clamp-2 text-xs text-stone-500">{t(def.blurb)}</p>
                      <div className="mt-auto flex items-center gap-2 pt-1 text-[11px] font-bold text-stone-400">
                        <span>{t('{w} × {d} cells', { w: def.w, d: def.d })}</span>
                        {def.units > 0 && <span>· {t('{n} homes', { n: def.units })}</span>}
                      </div>
                    </div>
                  </button>
                )
              })}
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}
