import { motion } from 'framer-motion'
import { Fragment, useState } from 'react'
import { ModelLibrary } from './ModelLibrary'
import { LayoutGrid, Warehouse, Presentation, BedDouble, DoorOpen, Hospital, Trophy, BriefcaseBusiness, Building, Building2, Castle, HousePlus, Store, CarFront, CircleDot, Construction, Eraser, Expand, GraduationCap, Hand, House, Moon, MoonStar, Route, Camera, Grid3x3, Move, RotateCcw, RotateCw, ShoppingBag, Spline, Sprout, Sun, Trash2, Trees, Undo2 } from 'lucide-react'
import { BUILDINGS, GRID, MAX_GRID_SIZE } from '../lib/buildings'
import type { Tool } from '../lib/types'
import { useT } from '../i18n'
import { useStore } from '../store/useStore'

const TOOLS: { tool: Tool; label: string; Icon: typeof Building; section?: string }[] = [
  { tool: 'tower', label: 'Tower', Icon: Building2, section: 'Homes' },
  { tool: 'midrise', label: 'Mid-Rise', Icon: Building },
  { tool: 'villa', label: 'Villa Block', Icon: House },
  { tool: 'najdi', label: 'Najdi Villa', Icon: Castle },
  { tool: 'townhouse', label: 'Townhouses', Icon: HousePlus },
  { tool: 'construction', label: 'Phase 2', Icon: Construction },
  { tool: 'amenity', label: 'Park', Icon: Trees, section: 'Community' },
  { tool: 'mosque', label: 'Mosque', Icon: MoonStar },
  { tool: 'mall', label: 'Mall', Icon: ShoppingBag },
  { tool: 'school', label: 'School', Icon: GraduationCap },
  { tool: 'souq', label: 'Souq', Icon: Store },
  { tool: 'office', label: 'Office Tower', Icon: BriefcaseBusiness },
  { tool: 'clubhouse', label: 'Clubhouse & Padel', Icon: Trophy },
  { tool: 'clinic', label: 'Family Clinic', Icon: Hospital },
  { tool: 'hotel', label: 'Heritage Hotel', Icon: BedDouble },
  { tool: 'sales', label: 'Sales Pavilion', Icon: Presentation },
  { tool: 'expo', label: 'Exhibition Centre', Icon: Warehouse },
  { tool: 'avenue', label: 'Avenue', Icon: Spline, section: 'Roads' },
  { tool: 'road', label: 'Grid road', Icon: Route },
  { tool: 'roundabout', label: 'Roundabout', Icon: CircleDot },
  { tool: 'parking', label: 'Parking', Icon: CarFront },
  { tool: 'gate', label: 'Compound Gate', Icon: DoorOpen },
  { tool: 'green', label: 'Green', Icon: Sprout },
  { tool: 'move', label: 'Move', Icon: Hand, section: 'Edit' },
  { tool: 'delete', label: 'Delete', Icon: Eraser },
]

export function Toolbar() {
  const tr = useT()
  const tool = useStore((s) => s.tool)
  const setTool = useStore((s) => s.setTool)
  const canUndo = useStore((s) => s.past.length > 0)
  const undo = useStore((s) => s.undo)
  const clearAll = useStore((s) => s.clearAll)
  const look = useStore((s) => s.look)
  const placement = useStore((s) => s.placement)
  const freeRot = useStore((s) => s.freeRot)
  const gridSize = useStore((s) => s.layout.gridSize ?? GRID)
  const expandCity = useStore((s) => s.expandCity)
  const [library, setLibrary] = useState(false)

  return (
    <>
    <ModelLibrary open={library} onClose={() => setLibrary(false)} />
    <motion.aside
      initial={{ x: -40, opacity: 0 }}
      animate={{ x: 0, opacity: 1 }}
      exit={{ x: -40, opacity: 0 }}
      transition={{ type: 'spring', stiffness: 380, damping: 34 }}
      className="card pointer-events-auto flex max-h-full w-[11.5rem] flex-col gap-1 p-2"
    >
      <button onClick={() => setLibrary(true)} className="btn-brand w-full justify-center py-2 text-sm" data-testid="open-library">
        <LayoutGrid size={16} /> {tr('Model library')}
      </button>
      <div className="flex gap-1 rounded-xl bg-stone-900/5 p-0.5" role="group" aria-label="Placement">
        {(
          [
            ['grid', 'Grid', Grid3x3],
            ['free', 'Free', Move],
          ] as const
        ).map(([id, label, Icon]) => (
          <button
            key={id}
            onClick={() => useStore.getState().setPlacement(id)}
            title={tr(id === 'free' ? 'Place anywhere at any angle, snapping to roads (G)' : 'Snap to the grid (G)')}
            className={`flex flex-1 items-center justify-center gap-1 rounded-lg py-1.5 text-xs font-bold transition ${placement === id ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500 hover:text-stone-800'}`}
          >
            <Icon size={13} /> {tr(label)}
          </button>
        ))}
      </div>
      {placement === 'free' && (
        <div className="flex items-center gap-1 px-1">
          <button onClick={() => useStore.getState().rotateFree(-Math.PI / 12)} className="btn-ghost h-8 flex-1 text-xs" title={tr('Rotate left (E)')}>
            <RotateCcw size={14} />
          </button>
          <span className="w-10 text-center text-xs font-bold text-stone-500 tabular-nums">{Math.round((freeRot * 180) / Math.PI)}°</span>
          <button onClick={() => useStore.getState().rotateFree(Math.PI / 12)} className="btn-ghost h-8 flex-1 text-xs" title={tr('Rotate right (R)')}>
            <RotateCw size={14} />
          </button>
        </div>
      )}
      <div className="-mx-1 flex min-h-0 flex-col gap-0.5 overflow-y-auto px-1 [@media(max-height:960px)]:grid [@media(max-height:960px)]:grid-cols-3 [@media(max-height:960px)]:gap-1">
      {TOOLS.map(({ tool: t, label, Icon, section }) => {
        const active = tool === t
        const units = t in BUILDINGS ? BUILDINGS[t as keyof typeof BUILDINGS].units : null
        return (
          <Fragment key={t}>
            {section && <p className="px-2 pt-2 pb-0.5 text-[11px] font-bold tracking-[0.14em] text-stone-400 uppercase [@media(max-height:960px)]:col-span-3 [@media(max-height:960px)]:pt-1">{tr(section)}</p>}
            <button
              onClick={() => setTool(t)}
              title={tr(label)}
              className={`relative flex w-full items-center gap-2.5 rounded-xl px-2.5 py-1.5 text-start text-sm font-semibold transition-colors [@media(max-height:960px)]:justify-center [@media(max-height:960px)]:px-0 [@media(max-height:960px)]:py-2 ${
                active ? 'text-brand-ink' : t === 'delete' ? 'text-stone-700 hover:bg-red-50' : 'text-stone-700 hover:bg-stone-900/5'
              }`}
            >
              {active && (
                <motion.span
                  layoutId="tool-pill"
                  className={`absolute inset-0 -z-10 rounded-xl ${t === 'delete' ? 'bg-red-500' : 'bg-brand'}`}
                  transition={{ type: 'spring', stiffness: 520, damping: 40 }}
                />
              )}
              <Icon size={18} className={active ? '' : t === 'delete' ? 'text-red-500' : 'text-stone-500'} />
              <span className="flex-1 [@media(max-height:960px)]:hidden">{tr(label)}</span>
              {units !== null && units > 0 && (
                <span className={`text-[11px] font-bold tabular-nums [@media(max-height:960px)]:hidden ${active ? 'opacity-80' : 'text-stone-400'}`}>{units}</span>
              )}
            </button>
          </Fragment>
        )
      })}
      </div>
      <div className="mt-1.5 flex gap-1 rounded-xl bg-stone-900/5 p-0.5" role="group" aria-label="Look">
        {(
          [
            ['realistic', 'Real', Camera],
            ['golden', 'Golden', Moon],
            ['daylight', 'Day', Sun],
          ] as const
        ).map(([id, label, Icon]) => (
          <button
            key={id}
            onClick={() => useStore.getState().setLook(id)}
            className={`flex flex-1 items-center justify-center gap-1 rounded-lg py-1.5 text-xs font-bold transition ${look === id ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500 hover:text-stone-800'}`}
          >
            <Icon size={13} /> {tr(label)}
          </button>
        ))}
      </div>
      <button
        onClick={expandCity}
        disabled={gridSize >= MAX_GRID_SIZE}
        title={tr('Add five editable cells around the current area for city roads, parks and buildings')}
        className="btn-ghost mt-1.5 w-full justify-between px-2.5 py-2 text-sm disabled:cursor-not-allowed disabled:opacity-40"
        data-testid="expand-city"
      >
        <span className="flex items-center gap-2"><Expand size={16} /> {tr('Expand city')}</span>
        <span className="text-xs font-bold tabular-nums text-stone-400">{gridSize}×{gridSize}</span>
      </button>
      <div className="mt-1.5 flex gap-1 border-t border-stone-900/5 pt-2">
        <button onClick={undo} disabled={!canUndo} className="btn-ghost flex-1 py-2 text-sm" title={tr('Undo (Ctrl+Z)')}>
          <Undo2 size={16} /> {tr('Undo')}
        </button>
        <button onClick={clearAll} className="btn-ghost px-2.5 py-2 text-sm text-stone-400 hover:text-red-500" title={tr('Clear everything')}>
          <Trash2 size={16} />
        </button>
      </div>
    </motion.aside>
    </>
  )
}
