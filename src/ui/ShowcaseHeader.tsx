import { motion } from 'framer-motion'
import { MapPin, PencilRuler } from 'lucide-react'
import { useState } from 'react'
import { branding } from '../config/branding'
import { useCountUp } from '../hooks/useCountUp'
import { useLocal, useT } from '../i18n'
import { BUILDINGS } from '../lib/buildings'
import { totalUnits } from '../lib/grid'
import { useStore } from '../store/useStore'
import { Logo } from './Logo'
import { LangToggle } from './LangToggle'

// The residence counter rolls up from zero once, on the opening shot.
let introPlayed = false

export function ShowcaseHeader() {
  const buildings = useStore((s) => s.layout.buildings)
  const site = useStore((s) => s.site)
  const t = useT()
  const local = useLocal()
  // the building explorer panel takes this corner (it has its own language switch)
  const exploring = useStore((s) => s.explore !== null)
  const [fromZero] = useState(() => {
    const first = !introPlayed
    introPlayed = true
    return first
  })
  const residences = useCountUp(totalUnits(buildings), { duration: 1.8, fromZero })
  const homes = buildings.filter((b) => BUILDINGS[b.type].kind === 'home').length
  const parks = buildings.filter((b) => b.type === 'amenity').length

  return (
    <>
      <motion.div
        initial={{ y: -24, opacity: 0 }}
        animate={{ y: 0, opacity: 1 }}
        exit={{ y: -24, opacity: 0 }}
        transition={{ type: 'spring', stiffness: 300, damping: 30 }}
        className="card pointer-events-auto flex items-center gap-3.5 py-3 pe-6 ps-3"
      >
        <Logo size={52} />
        <div className="leading-tight">
          <p className="text-xl font-extrabold tracking-tight text-stone-900">{local(branding.projectName, branding.projectNameAr)}</p>
          <p className="text-sm font-medium text-stone-500">{local(branding.tagline, branding.taglineAr)}</p>
          {site && (
            <p className="mt-1 flex items-center gap-1 text-xs font-bold text-brand">
              <MapPin size={13} /> {site.area}
            </p>
          )}
        </div>
      </motion.div>
      <motion.div
        initial={{ y: -24, opacity: 0 }}
        animate={{ y: exploring ? -24 : 0, opacity: exploring ? 0 : 1 }}
        exit={{ y: -24, opacity: 0 }}
        transition={{ type: 'spring', stiffness: 300, damping: 30, delay: exploring ? 0 : 0.08 }}
        className={`ms-auto flex items-start gap-2 ${exploring ? 'pointer-events-none' : 'pointer-events-auto'}`}
      >
        <div className="card flex items-center divide-x divide-stone-900/10 py-2.5">
          <Stat value={residences.toLocaleString('en-US')} label={t('Residences')} />
          <Stat value={String(homes)} label={t('Buildings')} />
          {parks > 0 && <Stat value={String(parks)} label={t(parks === 1 ? 'Park' : 'Parks')} />}
        </div>
        <LangToggle className="card grid h-[60px] w-[60px] place-items-center text-base text-stone-700" />
        <button
          onClick={() => useStore.getState().setMode('editor')}
          className="card grid h-[60px] w-[52px] place-items-center text-stone-400 transition hover:text-stone-800 active:scale-95"
          title={t('Open editor')}
          aria-label="Open editor"
        >
          <PencilRuler size={20} />
        </button>
      </motion.div>
    </>
  )
}

function Stat({ value, label }: { value: string; label: string }) {
  return (
    <div className="px-5 text-center leading-tight">
      <p className="text-xl font-extrabold text-stone-900 tabular-nums">{value}</p>
      <p className="text-[11px] font-bold tracking-[0.12em] text-stone-400 uppercase">{label}</p>
    </div>
  )
}
