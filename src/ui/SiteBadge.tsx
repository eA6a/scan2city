import { AnimatePresence, motion } from 'framer-motion'
import { LoaderCircle, Navigation } from 'lucide-react'
import { useStore } from '../store/useStore'
import { compass } from './compass'
import { useT } from '../i18n'

/**
 * Bottom-right: north arrow + required OpenStreetMap attribution on real sites,
 * and a small progress pill while a site downloads.
 */
export function SiteBadge() {
  const site = useStore((s) => s.site)
  const status = useStore((s) => s.siteStatus)
  const mode = useStore((s) => s.mode)
  const t = useT()
  return (
    <div className={`pointer-events-none absolute end-3 z-10 flex flex-col items-end gap-2 ${mode === 'editor' ? 'bottom-3' : 'bottom-3'}`}>
      <AnimatePresence>
        {status.state === 'loading' && (
          <motion.p
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 8 }}
            className="flex items-center gap-2 rounded-full bg-stone-900/80 px-3.5 py-2 text-sm font-semibold text-white backdrop-blur"
          >
            <LoaderCircle size={15} className="animate-spin" /> {status.message}
          </motion.p>
        )}
      </AnimatePresence>
      {site && (
        <div className="flex items-center gap-2">
          <Compass rotation={site.rotation} />
          <p className="rounded-md bg-white/75 px-2 py-0.5 text-[11px] font-medium text-stone-600 backdrop-blur">
            {t('Map data © OpenStreetMap contributors')}
          </p>
        </div>
      )}
    </div>
  )
}

/** Points to true north; the camera rig turns it as the view orbits. */
function Compass({ rotation }: { rotation: number }) {
  compass.gridRotation = rotation
  return (
    <div className="grid h-8 w-8 place-items-center rounded-full bg-white/85 text-brand shadow ring-1 ring-black/5 backdrop-blur" title="North">
      <span
        ref={(el) => {
          compass.el = el
        }}
        className="grid place-items-center"
      >
        <Navigation size={15} fill="currentColor" className="-rotate-45" />
      </span>
    </div>
  )
}
