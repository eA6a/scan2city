import { motion } from 'framer-motion'
import { PencilRuler, Presentation } from 'lucide-react'
import { useStore } from '../store/useStore'
import type { Mode } from '../lib/types'
import { useT } from '../i18n'

const OPTIONS: { mode: Mode; label: string; Icon: typeof Presentation }[] = [
  { mode: 'editor', label: 'Editor', Icon: PencilRuler },
  { mode: 'showcase', label: 'Showcase', Icon: Presentation },
]

export function ModeToggle() {
  const mode = useStore((s) => s.mode)
  const setMode = useStore((s) => s.setMode)
  const t = useT()
  return (
    <div className="relative flex rounded-xl bg-stone-900/5 p-1" role="tablist" aria-label="Mode">
      {OPTIONS.map(({ mode: m, label, Icon }) => (
        <button
          key={m}
          role="tab"
          aria-selected={mode === m}
          onClick={() => setMode(m)}
          className={`relative z-10 flex items-center gap-2 rounded-lg px-3.5 py-2 text-sm font-semibold transition-colors ${
            mode === m ? 'text-stone-900' : 'text-stone-500 hover:text-stone-800'
          }`}
        >
          {mode === m && (
            <motion.span
              layoutId="mode-pill"
              className="absolute inset-0 -z-10 rounded-lg bg-white shadow-sm ring-1 ring-black/5"
              transition={{ type: 'spring', stiffness: 500, damping: 38 }}
            />
          )}
          <Icon size={16} />
          {t(label)}
        </button>
      ))}
    </div>
  )
}
