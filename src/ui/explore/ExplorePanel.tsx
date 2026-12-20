import { AnimatePresence, motion } from 'framer-motion'
import { ArrowLeft, Bath, BedDouble, Box, Compass, Eye, Footprints, Layers, Maximize2, Sparkles, Sun, X } from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'
import { inventory as cfg, KIND_COLORS, STATUS_COLORS } from '../../config/inventory'
import { buildingName, useT } from '../../i18n'
import { BUILDINGS } from '../../lib/buildings'
import { bearingOf, compassName, inventoryFor, KIND_LABEL, KIND_SHORT, matchesFilter, planOf, unitsByKind, viewOf, type Inventory, type Unit } from '../../lib/inventory'
import type { Building } from '../../lib/types'
import { useStore, type ExploreState } from '../../store/useStore'
import { compass } from '../compass'
import { LangToggle } from '../LangToggle'
import { layoutKey } from '../../exhibitor/pack'
import { runtime } from '../../exhibitor/runtime'
import { LeadForm, Success } from '../ShowcaseSheet'
import { PlanSvg } from './PlanSvg'

const spring = { type: 'spring', stiffness: 380, damping: 36 } as const
const fade = { initial: { opacity: 0, y: 10 }, animate: { opacity: 1, y: 0 }, exit: { opacity: 0, y: -10 }, transition: { duration: 0.2 } }
const LEVELS = ['Ground floor', 'First floor', 'Roof']
/** Facade orientation as an adjective in Arabic ("واجهة شمالية"). */
const FACING_AR: Record<string, string> = {
  North: 'شمالية',
  'North-east': 'شمالية شرقية',
  East: 'شرقية',
  'South-east': 'جنوبية شرقية',
  South: 'جنوبية',
  'South-west': 'جنوبية غربية',
  West: 'غربية',
  'North-west': 'شمالية غربية',
}

export function useSar() {
  const t = useT()
  return (n: number) => t('SAR {n}', { n: n.toLocaleString('en-US') })
}

/** Side panel of the building explorer: availability, unit mix, floors, then one home in detail. */
export default function ExplorePanel() {
  const mode = useStore((s) => s.mode)
  const e = useStore((s) => s.explore)
  const building = useStore((s) => s.layout.buildings.find((b) => b.id === s.explore?.buildingId))
  const lead = useStore((s) => s.lead)
  const touring = useStore((s) => s.tour !== null)
  const rtl = useStore((s) => s.lang === 'ar')
  const models = useStore((s) => s.exhibitorModels)
  const inv = useMemo(() => (building ? inventoryFor(building) : null), [building])
  const model = building && models.find((m) =>
    m.target.kind === 'building'
      ? m.target.id === building.id || m.target.name === building.name
      : m.target.type === building.type,
  )
  const hasModel = !!model && runtime.assetUrls.has(model.asset)
  const open = mode === 'showcase' && !!e && !!building && !!inv && !touring

  return (
    <AnimatePresence>
      {open && (
        <motion.aside
          key="explore"
          initial={{ opacity: 0, x: rtl ? -40 : 40 }}
          animate={{ opacity: 1, x: 0 }}
          exit={{ opacity: 0, x: rtl ? -40 : 40 }}
          transition={spring}
          className="card pointer-events-auto absolute end-4 top-4 bottom-4 z-20 flex w-[26rem] flex-col overflow-hidden rounded-[28px] bg-white/95 max-md:inset-x-3 max-md:top-auto max-md:bottom-3 max-md:max-h-[62vh] max-md:w-auto"
          data-testid="explore-panel"
        >
          <AnimatePresence mode="popLayout" initial={false}>
            {lead === 'form' ? (
              <motion.div key="lead" {...fade} className="overflow-y-auto">
                <LeadForm b={building!} label={leadLabel(building!, inv!, e!)} />
              </motion.div>
            ) : lead === 'success' ? (
              <motion.div key="ok" {...fade} className="overflow-y-auto">
                <Success />
              </motion.div>
            ) : e!.unitId ? (
              <UnitDetail key={e!.unitId} inv={inv!} e={e!} />
            ) : (
              <Overview key="overview" inv={inv!} e={e!} hasModel={hasModel} />
            )}
          </AnimatePresence>
        </motion.aside>
      )}
    </AnimatePresence>
  )
}

function leadLabel(b: Building, inv: Inventory, e: ExploreState) {
  const u = inv.units.find((x) => x.id === e.unitId)
  return u ? `${b.name} · ${u.code}` : undefined
}

function Header({ inv, children }: { inv: Inventory; children?: ReactNode }) {
  const t = useT()
  const lang = useStore((s) => s.lang)
  const b = inv.building
  return (
    <div className="flex items-start gap-3 px-6 pt-5">
      <div className="min-w-0 flex-1">
        <p className="text-xs font-extrabold tracking-[0.16em] text-brand uppercase">
          {t(BUILDINGS[b.type].label)}
          {inv.offPlan && ` · ${t('Off-plan')}`}
        </p>
        <h2 className="mt-0.5 truncate text-2xl font-extrabold tracking-tight text-stone-900">{buildingName(b, lang)}</h2>
        {children}
      </div>
      <LangToggle className="btn-ghost h-11 w-11 shrink-0 rounded-full text-sm" />
      <button onClick={() => useStore.getState().closeExplore()} className="btn-ghost -me-2 h-11 w-11 shrink-0 rounded-full" aria-label={t('Close')}>
        <X size={22} />
      </button>
    </div>
  )
}

function Legend({ e }: { e: ExploreState }) {
  const t = useT()
  const items =
    e.colorBy === 'status'
      ? (['available', 'reserved', 'sold'] as const).map((k) => [t(k === 'available' ? 'Available' : k === 'reserved' ? 'Reserved' : 'Sold'), STATUS_COLORS[k]] as const)
      : (Object.keys(KIND_COLORS) as (keyof typeof KIND_COLORS)[]).map((k) => [t(KIND_SHORT[k]), KIND_COLORS[k]] as const)
  return (
    <div className="flex flex-wrap gap-x-3 gap-y-1">
      {items.map(([label, c]) => (
        <span key={label} className="flex items-center gap-1.5 text-xs font-bold text-stone-500">
          <span className="h-2.5 w-2.5 rounded-sm" style={{ background: c }} />
          {label}
        </span>
      ))}
    </div>
  )
}

function Overview({ inv, e, hasModel }: { inv: Inventory; e: ExploreState; hasModel: boolean }) {
  const t = useT()
  const sar = useSar()
  const s = useStore.getState()
  const available = inv.units.filter((u) => u.status === 'available').length
  const reserved = inv.units.filter((u) => u.status === 'reserved').length
  const total = inv.units.length
  const mix = unitsByKind(inv)
  const beds = [...new Set(inv.units.map((u) => u.bedrooms))].sort()
  const villa = inv.style === 'villa'

  return (
    <motion.div {...fade} className="flex min-h-0 flex-1 flex-col">
      <Header inv={inv}>
        <p className="mt-1 text-sm font-semibold text-stone-500">
          {villa ? t('{n} private villas', { n: total }) : t('{floors} floors · {n} residences', { floors: inv.floors, n: total })}
        </p>
      </Header>
      {hasModel && (
        <div className="px-6 pt-3">
          <div className="flex rounded-xl bg-stone-900/[0.05] p-1" role="group" aria-label={t('3D view')}>
            {(['model', 'layout'] as const).map((view) => (
              <button
                key={view}
                onClick={() => s.setExploreView(view)}
                className={`flex flex-1 items-center justify-center gap-1.5 rounded-lg px-2 py-2 text-xs font-extrabold transition ${
                  e.view === view ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500 hover:text-stone-800'
                }`}
                data-testid={`explore-view-${view}`}
                aria-pressed={e.view === view}
              >
                {view === 'model' ? <Box size={14} /> : <Layers size={14} />}
                {t(view === 'model' ? 'Uploaded 3D model' : 'Unit layout')}
              </button>
            ))}
          </div>
          <p className="mt-2 text-xs font-semibold leading-relaxed text-stone-500">
            {e.view === 'model'
              ? t('Choose a floor to reveal its indoor and outdoor geometry from the uploaded model.')
              : t('This schematic shows the generated unit layout; the uploaded model remains available in the other view.')}
          </p>
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pt-4 pb-6">
        {/* availability */}
        <div className="rounded-2xl bg-stone-900/[0.04] p-4">
          <div className="flex items-baseline gap-2">
            <span className="text-3xl font-extrabold text-emerald-600 tabular-nums">{available}</span>
            <span className="text-sm font-bold text-stone-500">{t('of {n} available now', { n: total })}</span>
          </div>
          <div className="mt-2.5 flex h-2.5 overflow-hidden rounded-full bg-stone-200">
            <div style={{ width: `${(available / total) * 100}%`, background: STATUS_COLORS.available }} />
            <div style={{ width: `${(reserved / total) * 100}%`, background: STATUS_COLORS.reserved }} />
          </div>
          <div className="mt-3 flex items-center justify-between gap-2">
            <Legend e={e} />
            <div className="flex shrink-0 rounded-lg bg-white p-0.5 shadow-sm ring-1 ring-black/5">
              {(['status', 'kind'] as const).map((k) => (
                <button key={k} onClick={() => s.setExploreFilter({ colorBy: k })} className={`rounded-md px-2.5 py-1 text-xs font-bold ${e.colorBy === k ? 'bg-stone-900 text-white' : 'text-stone-500'}`}>
                  {t(k === 'status' ? 'Status' : 'Layout')}
                </button>
              ))}
            </div>
          </div>
        </div>

        {/* unit mix = filters */}
        <p className="mt-5 mb-2 text-xs font-extrabold tracking-[0.14em] text-stone-400 uppercase">{t('Residence mix')}</p>
        <div className="grid gap-1.5">
          {mix.map(([kind, m]) => {
            const b = inv.units.find((u) => u.kind === kind)!.bedrooms
            const active = e.beds === b
            return (
              <button
                key={kind}
                onClick={() => s.setExploreFilter({ beds: active ? null : b })}
                className={`flex items-center gap-3 rounded-xl px-3 py-2.5 text-start ring-1 transition ${active ? 'bg-brand/10 ring-brand' : 'ring-black/5 hover:bg-stone-900/[0.03]'}`}
              >
                <span className="h-8 w-1.5 rounded-full" style={{ background: KIND_COLORS[kind] }} />
                <span className="min-w-0 flex-1">
                  <span className="block font-extrabold text-stone-800">{t(KIND_LABEL[kind])}</span>
                  <span className="block text-xs font-semibold text-stone-500">
                    {t('{a} of {n} available', { a: m.available, n: m.total })}
                    {cfg.showPrices && m.available > 0 && ` · ${t('from {price}', { price: sar(m.from) })}`}
                  </span>
                </span>
                <span className="text-lg font-extrabold text-stone-900 tabular-nums">{m.total}</span>
              </button>
            )
          })}
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Chip active={e.beds === null} onClick={() => s.setExploreFilter({ beds: null })}>
            {t('Any size')}
          </Chip>
          {beds.map((b) => (
            <Chip key={b} active={e.beds === b} onClick={() => s.setExploreFilter({ beds: e.beds === b ? null : b })}>
              <BedDouble size={14} /> {b}
            </Chip>
          ))}
          <label className="ms-auto flex cursor-pointer items-center gap-2 text-sm font-bold text-stone-600">
            <input type="checkbox" checked={e.availableOnly} onChange={(ev) => s.setExploreFilter({ availableOnly: ev.target.checked })} className="h-4 w-4 accent-[var(--brand)]" />
            {t('Available only')}
          </label>
        </div>

        {villa ? <VillaList inv={inv} e={e} /> : <FloorList inv={inv} e={e} />}
      </div>
    </motion.div>
  )
}

function Chip({ active, onClick, children }: { active: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button onClick={onClick} className={`flex h-9 items-center gap-1 rounded-full px-3 text-sm font-bold ring-1 transition ${active ? 'bg-stone-900 text-white ring-stone-900' : 'text-stone-600 ring-black/10 hover:bg-stone-900/5'}`}>
      {children}
    </button>
  )
}

function UnitDot({ u, e }: { u: Unit; e: ExploreState }) {
  const ok = matchesFilter(u, e.beds, e.availableOnly)
  const c = e.colorBy === 'status' ? STATUS_COLORS[u.status] : KIND_COLORS[u.kind]
  return <span className="h-3.5 flex-1 rounded-[3px]" style={{ background: ok ? c : '#e7e2db', minWidth: 8 }} />
}

function FloorList({ inv, e }: { inv: Inventory; e: ExploreState }) {
  const t = useT()
  const sar = useSar()
  const s = useStore.getState()
  const floors = Array.from({ length: inv.floors }, (_, i) => inv.floors - i)
  const onFloor = e.floor !== null ? inv.units.filter((u) => u.floor === e.floor) : []

  return (
    <>
      {e.floor !== null && (
        <div className="mt-5">
          <div className="mb-2 flex items-center justify-between">
            <p className="text-xs font-extrabold tracking-[0.14em] text-stone-400 uppercase">{t('Floor {n}', { n: e.floor })}</p>
            <button onClick={() => s.exploreFloor(null)} className="text-xs font-bold text-brand">
              {t('Whole building')}
            </button>
          </div>
          <div className="grid grid-cols-2 gap-2">
            {onFloor.map((u) => {
              const ok = matchesFilter(u, e.beds, e.availableOnly)
              return (
                <button
                  key={u.id}
                  onClick={() => s.exploreUnit(u.id)}
                  className={`rounded-xl p-3 text-start ring-1 transition hover:ring-brand ${ok ? 'bg-white ring-black/10' : 'bg-stone-50 opacity-50 ring-black/5'}`}
                  data-testid="unit-button"
                >
                  <span className="flex items-center gap-1.5 text-base font-extrabold text-stone-900 tabular-nums">
                    <span className="h-2.5 w-2.5 rounded-full" style={{ background: STATUS_COLORS[u.status] }} />
                    {u.code}
                  </span>
                  <span className="block text-xs font-semibold text-stone-500">
                    {t(KIND_SHORT[u.kind])} · {u.area} {t('m²')}
                  </span>
                  <span className="block text-xs font-bold text-stone-700">{u.status === 'available' ? (cfg.showPrices ? sar(u.price) : t('Available')) : t(u.status === 'sold' ? 'Sold' : 'Reserved')}</span>
                </button>
              )
            })}
          </div>
        </div>
      )}
      <p className="mt-5 mb-2 text-xs font-extrabold tracking-[0.14em] text-stone-400 uppercase">{t('Choose a floor')}</p>
      <div className="grid gap-1" data-testid="floor-list">
        {floors.map((f) => {
          const units = inv.units.filter((u) => u.floor === f)
          const free = units.filter((u) => u.status === 'available' && matchesFilter(u, e.beds, e.availableOnly)).length
          const active = e.floor === f
          return (
            <button
              key={f}
              onClick={() => s.exploreFloor(active ? null : f)}
              className={`flex items-center gap-3 rounded-lg px-2.5 py-1.5 text-start transition ${active ? 'bg-brand/10 ring-1 ring-brand' : 'hover:bg-stone-900/[0.04]'}`}
            >
              <span className={`w-9 text-sm font-extrabold tabular-nums ${active ? 'text-brand' : 'text-stone-700'}`}>{f}</span>
              <span className="flex flex-1 gap-1">
                {units.map((u) => (
                  <UnitDot key={u.id} u={u} e={e} />
                ))}
              </span>
              <span className="w-20 text-end text-xs font-bold text-stone-500 tabular-nums">{t('{n} free', { n: free })}</span>
            </button>
          )
        })}
        <div className="flex items-center gap-3 px-2.5 py-1.5 text-stone-400">
          <span className="w-9 text-sm font-extrabold">G</span>
          <span className="text-xs font-bold">{t('Lobby, shops and amenities')}</span>
        </div>
      </div>
    </>
  )
}

function VillaList({ inv, e }: { inv: Inventory; e: ExploreState }) {
  const t = useT()
  const sar = useSar()
  return (
    <>
      <p className="mt-5 mb-2 text-xs font-extrabold tracking-[0.14em] text-stone-400 uppercase">{t('Choose a villa')}</p>
      <div className="grid gap-2">
        {inv.units.map((u) => (
          <button
            key={u.id}
            onClick={() => useStore.getState().exploreUnit(u.id)}
            className={`flex items-center gap-3 rounded-2xl p-3 text-start ring-1 ring-black/10 transition hover:ring-brand ${matchesFilter(u, e.beds, e.availableOnly) ? '' : 'opacity-50'}`}
            data-testid="unit-button"
          >
            <span className="grid h-12 w-12 place-items-center rounded-xl text-lg font-extrabold text-white" style={{ background: STATUS_COLORS[u.status] }}>
              {u.code}
            </span>
            <span className="min-w-0 flex-1">
              <span className="block font-extrabold text-stone-900">{t(KIND_LABEL[u.kind])}</span>
              <span className="block text-xs font-semibold text-stone-500">
                {u.area} {t('m²')} · {t('Plot {n} m²', { n: u.plot })}
              </span>
            </span>
            <span className="text-end text-sm font-extrabold text-stone-800">{u.status === 'available' ? (cfg.showPrices ? sar(u.price) : t('Available')) : t(u.status === 'sold' ? 'Sold' : 'Reserved')}</span>
          </button>
        ))}
      </div>
    </>
  )
}

function Fact({ icon, value, label }: { icon: ReactNode; value: ReactNode; label: string }) {
  return (
    <div className="rounded-2xl bg-stone-900/[0.04] px-3 py-2.5">
      <p className="flex items-center gap-1.5 text-base font-extrabold text-stone-900 tabular-nums">
        <span className="text-brand">{icon}</span>
        {value}
      </p>
      <p className="text-[11px] font-bold tracking-[0.1em] text-stone-400 uppercase">{label}</p>
    </div>
  )
}

function UnitDetail({ inv, e }: { inv: Inventory; e: ExploreState }) {
  const t = useT()
  const sar = useSar()
  const buildings = useStore((s) => s.layout.buildings)
  const lang = useStore((s) => s.lang)
  const u = inv.units.find((x) => x.id === e.unitId)!
  const plan = planOf(u)
  const villa = inv.style === 'villa'
  const [level, setLevel] = useState(0)
  const [showArchitect, setShowArchitect] = useState(true)
  const architect = runtime.planImages.get(villa ? layoutKey('villa', u.kind, level) : layoutKey(u.style, u.kind))
  const facing = compassName(bearingOf(inv.building, u.slot, compass.gridRotation))
  const view = viewOf(inv, u, buildings)
  const s = useStore.getState()
  const statusLabel = t(u.status === 'available' ? 'Available' : u.status === 'sold' ? 'Sold' : 'Reserved')
  const showLevel = (l: number) => {
    setLevel(l)
    s.exploreLevel(l)
  }

  return (
    <motion.div {...fade} className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 px-5 pt-4">
        <button onClick={() => s.exploreUnit(null)} className="btn-ghost h-10 w-10 rounded-full" aria-label={t('Back')}>
          <ArrowLeft size={20} className="rtl:rotate-180" />
        </button>
        <p className="min-w-0 flex-1 truncate text-xs font-extrabold tracking-[0.16em] text-brand uppercase">
          {buildingName(inv.building, lang)} {villa ? '' : `· ${t('Floor {n}', { n: u.floor })}`}
        </p>
        <button onClick={() => s.closeExplore()} className="btn-ghost h-10 w-10 rounded-full" aria-label={t('Close')}>
          <X size={20} />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-5">
        <div className="flex items-end justify-between gap-3">
          <div>
            <h2 className="text-3xl font-extrabold tracking-tight text-stone-900 tabular-nums" data-testid="unit-title">
              {t(villa ? 'Villa {code}' : 'Residence {code}', { code: u.code })}
            </h2>
            <p className="text-[15px] font-semibold text-stone-500">{t(KIND_LABEL[u.kind])}</p>
          </div>
          <span className="mb-1 rounded-full px-3 py-1 text-sm font-extrabold text-white" style={{ background: STATUS_COLORS[u.status] }}>
            {statusLabel}
          </span>
        </div>
        {u.status !== 'sold' && (
          <p className="mt-2 text-xl font-extrabold text-stone-900">
            {cfg.showPrices ? sar(u.price) : t('Price on request')}
            {u.status === 'reserved' && <span className="ms-2 text-sm font-bold text-amber-600">{t('Reserved — join the waitlist')}</span>}
          </p>
        )}
        <div className="mt-4 grid grid-cols-3 gap-2">
          <Fact icon={<BedDouble size={16} />} value={u.bedrooms} label={t('Bedrooms')} />
          <Fact icon={<Bath size={16} />} value={u.bathrooms} label={t('Bathrooms')} />
          <Fact icon={<Maximize2 size={15} />} value={`${u.area}`} label={t('m² inside')} />
          <Fact icon={<Sun size={16} />} value={`${u.outdoor}`} label={t(villa ? 'm² outdoor' : 'm² balcony')} />
          <Fact icon={<Compass size={16} />} value={lang === 'ar' ? FACING_AR[facing] : facing} label={t('Facing')} />
          {villa ? <Fact icon={<Layers size={16} />} value={u.plot} label={t('m² plot')} /> : <Fact icon={<Layers size={16} />} value={u.floor} label={t('Floor')} />}
        </div>
        <p className="mt-2.5 flex items-center gap-2 text-sm font-semibold text-stone-600">
          <Eye size={16} className="text-brand" /> {t(view)}
          {u.maid && (
            <>
              <span className="text-stone-300">•</span> {t('Maid’s room')}
            </>
          )}
        </p>

        <div className="mt-4 rounded-2xl bg-[#fbfaf8] p-3 ring-1 ring-black/5">
          <div className="mb-2 flex items-center justify-between">
            <p className="text-xs font-extrabold tracking-[0.14em] text-stone-400 uppercase">{t('Floor plan')}</p>
            {villa && (
              <div className="flex rounded-lg bg-stone-900/5 p-0.5">
                {LEVELS.map((l, i) => (
                  <button key={l} onClick={() => showLevel(i)} className={`rounded-md px-2 py-0.5 text-xs font-bold ${level === i ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500'}`}>
                    {t(l)}
                  </button>
                ))}
              </div>
            )}
          </div>
          {architect && showArchitect ? (
            <img src={architect} alt={t('Architect’s plan')} className="max-h-[19rem] w-full rounded-lg bg-white object-contain" data-testid="architect-plan" />
          ) : (
            <PlanSvg plan={plan} level={villa ? level : 0} className="h-auto max-h-[19rem] w-full" />
          )}
          {architect && (
            <div className="mt-2 flex rounded-lg bg-stone-900/5 p-0.5 text-xs font-bold">
              {[true, false].map((a) => (
                <button key={String(a)} onClick={() => setShowArchitect(a)} className={`flex-1 rounded-md px-2 py-1 ${showArchitect === a ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500'}`}>
                  {t(a ? 'Architect’s plan' : 'Interactive plan')}
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
      <div className="grid gap-2 border-t border-stone-900/5 px-6 pt-3 pb-5">
        <button onClick={() => s.requestTour(u.id)} className="btn-brand h-14 text-lg" data-testid="start-tour">
          <Footprints size={20} /> {t('Take the 3D tour')}
        </button>
        <button onClick={() => s.openLead()} className="btn h-12 bg-stone-900 text-base text-white">
          <Sparkles size={18} /> {u.status === 'available' ? t('Register interest in {code}', { code: u.code }) : t('Join the waitlist')}
        </button>
      </div>
    </motion.div>
  )
}
