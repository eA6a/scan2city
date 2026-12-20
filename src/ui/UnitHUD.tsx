import { AnimatePresence, motion } from 'framer-motion'
import { useMemo, useRef } from 'react'
import { useCountUp } from '../hooks/useCountUp'
import { BUILDING_ORDER, BUILDINGS } from '../lib/buildings'
import { totalUnits } from '../lib/grid'
import { useStore } from '../store/useStore'
import { useT } from '../i18n'

/** Live residence count with count-up and a floating "+120" when it changes. */
export function UnitHUD() {
  const buildings = useStore((s) => s.layout.buildings)
  const pulse = useStore((s) => s.unitPulse)
  const t = useT()
  const total = useCountUp(totalUnits(buildings))
  // Only celebrate changes made while the HUD is on screen.
  const mountedAt = useRef(pulse.n)
  const fresh = pulse.n !== mountedAt.current
  const counts = useMemo(() => {
    const c: Record<string, number> = {}
    for (const b of buildings) c[b.type] = (c[b.type] ?? 0) + 1
    return c
  }, [buildings])

  return (
    <motion.div
      initial={{ y: 30, opacity: 0 }}
      animate={{ y: 0, opacity: 1 }}
      exit={{ y: 30, opacity: 0 }}
      className="card pointer-events-auto relative flex items-center gap-5 px-5 py-3.5"
    >
      <div>
        <p className="text-[11px] font-bold tracking-[0.14em] text-stone-400 uppercase">{t('Total residences')}</p>
        <motion.p
          key={pulse.n}
          initial={{ scale: fresh ? 1.12 : 1 }}
          animate={{ scale: 1 }}
          transition={{ type: 'spring', stiffness: 400, damping: 15 }}
          className="origin-[inline-start] text-4xl leading-tight font-extrabold tracking-tight text-stone-900 tabular-nums"
        >
          {total.toLocaleString('en-US')}
        </motion.p>
      </div>
      <div className="grid grid-cols-2 gap-x-4 gap-y-1 border-s border-stone-900/10 ps-5 text-sm">
        {BUILDING_ORDER.map((ty) => (
          <div key={ty} className="flex items-center justify-between gap-3">
            <span className="text-stone-500">{t(BUILDINGS[ty].label)}</span>
            <span className="font-bold text-stone-800 tabular-nums">{counts[ty] ?? 0}</span>
          </div>
        ))}
      </div>
      <AnimatePresence>
        {fresh && (
          <motion.span
            key={pulse.n}
            initial={{ y: 0, opacity: 0, scale: 0.8 }}
            animate={{ y: -34, opacity: [0, 1, 1, 0], scale: 1 }}
            transition={{ duration: 1.4, ease: 'easeOut' }}
            className={`pointer-events-none absolute top-0 start-6 rounded-full px-2.5 py-1 text-sm font-extrabold shadow-lg ${
              pulse.delta > 0 ? 'bg-emerald-500 text-white' : 'bg-stone-800 text-white'
            }`}
          >
            {pulse.delta > 0 ? '+' : '−'}
            {t('{n} units', { n: Math.abs(pulse.delta) })}
          </motion.span>
        )}
      </AnimatePresence>
    </motion.div>
  )
}
