import { motion } from 'framer-motion'
import { useT } from '../i18n'
import { BUILDINGS } from '../lib/buildings'
import { useStore } from '../store/useStore'
import { EditorBar } from './EditorBar'
import { Toolbar } from './Toolbar'
import { UnitHUD } from './UnitHUD'

/** Everything the exhibitor sees in the editor. Loaded on demand, so the visitor screen starts faster. */
export default function EditorUI(props: { onOpenLeads: () => void; onOpenSite: () => void; onOpenOffer: () => void; onOpenStudio: () => void }) {
  return (
    <>
      <EditorBar {...props} />
      <div className="flex min-h-0 flex-1 items-start">
        <Toolbar />
      </div>
      <div className="flex items-end justify-between gap-3">
        <UnitHUD />
        <EditorHint />
        <div className="w-[1px]" />
      </div>
    </>
  )
}

function EditorHint() {
  const t = useT()
  const tool = useStore((s) => s.tool)
  const drafting = useStore((s) => s.draft.length > 0)
  const free = useStore((s) => s.placement === 'free')
  const moving = useStore((s) => s.moving !== null)
  const label = t(BUILDINGS[tool as keyof typeof BUILDINGS]?.label ?? '')
  const text =
    tool === 'move'
      ? moving
        ? t('Click to drop it · it lines up with nearby roads · R / E rotate · Esc puts it back')
        : t('Click a building to pick it up')
      : tool === 'avenue'
      ? drafting
        ? t('Click to add curve points · click the last point, double-click or Enter to finish · Esc cancels')
        : t('Click to start an avenue — it snaps to roads and other avenues')
      : tool === 'road'
      ? t('Click and drag to draw roads')
      : tool === 'green'
        ? t('Click and drag to paint green zones')
        : tool === 'delete'
          ? t('Click a building to remove it · drag to erase roads and greens')
          : free
            ? t('Place a {label} anywhere: it lines up with nearby roads · R / E rotate (Shift = 90°)', { label })
            : t('Click to place a {label}', { label })
  return (
    <motion.p
      key={tool}
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      className="rounded-full bg-stone-900/70 px-4 py-2 text-sm font-semibold text-white backdrop-blur"
    >
      {text}
      <span className="text-white/55"> · {t('Right-drag to orbit · Scroll to zoom')}</span>
    </motion.p>
  )
}

