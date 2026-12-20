import { AnimatePresence, motion } from 'framer-motion'
import { Hand } from 'lucide-react'
import { branding } from '../config/branding'
import { useStore } from '../store/useStore'
import { Logo } from './Logo'
import { useLocal, useT } from '../i18n'

/** Idle screen: cinematic drift behind a pulsing "Touch to explore". Any touch dismisses it. */
export function AttractOverlay() {
  const attract = useStore((s) => s.attract && s.mode === 'showcase')
  const t = useT()
  const local = useLocal()
  return (
    <AnimatePresence>
      {attract && (
        <motion.div
          key="attract"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0, pointerEvents: 'none' }}
          transition={{ duration: 0.8 }}
          onPointerDown={(e) => {
            e.preventDefault()
            useStore.getState().setAttract(false)
          }}
          className="absolute inset-0 z-50 flex cursor-pointer flex-col items-center justify-end bg-gradient-to-t from-stone-900/55 via-stone-900/5 to-transparent pb-[9vh]"
        >
          <motion.div
            initial={{ y: 30, opacity: 0 }}
            animate={{ y: 0, opacity: 1 }}
            transition={{ delay: 0.3, duration: 0.8, ease: [0.16, 1, 0.3, 1] }}
            className="flex flex-col items-center text-center text-white"
          >
            <Logo size={72} />
            <h1 className="mt-5 text-5xl font-extrabold tracking-tight drop-shadow-[0_4px_24px_rgba(0,0,0,0.35)] sm:text-6xl">
              {local(branding.projectName, branding.projectNameAr)}
            </h1>
            <p className="mt-2 text-lg font-medium text-white/85 sm:text-xl">{local(branding.tagline, branding.taglineAr)}</p>
            <div className="relative mt-10">
              <span className="absolute inset-0 animate-ping rounded-full bg-white/30 [animation-duration:2s]" />
              <motion.div
                animate={{ scale: [1, 1.05, 1] }}
                transition={{ duration: 2, repeat: Infinity, ease: 'easeInOut' }}
                className="relative flex items-center gap-3 rounded-full bg-white px-8 py-4 text-lg font-extrabold tracking-[0.2em] text-stone-900 shadow-2xl"
              >
                <Hand size={22} className="text-brand" />
                {t('TOUCH TO EXPLORE')}
              </motion.div>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}
