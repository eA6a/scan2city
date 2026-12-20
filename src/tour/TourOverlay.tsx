import { Canvas } from '@react-three/fiber'
import { EffectComposer, N8AO, SMAA } from '@react-three/postprocessing'
import { AnimatePresence, motion } from 'framer-motion'
import { ArrowLeft, Bath, BedDouble, Box, ChefHat, Coffee, DoorOpen, Footprints, Pause, Play, Sofa, Sparkles, Sun, Trees, Utensils, Waves } from 'lucide-react'
import { Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { buildingName, useT } from '../i18n'
import { facadeWorld, findUnit, KIND_LABEL, planOf, type Inventory, type Unit } from '../lib/inventory'
import { tourRooms, type Room, type RoomKind } from '../lib/plans'
import { useStore } from '../store/useStore'
import { LangToggle } from '../ui/LangToggle'
import { PlanSvg } from '../ui/explore/PlanSvg'
import { capturedView, cubeFromCapture } from '../scene/viewCapture'
import { TourScene } from './TourScene'
import { pose, useTourUi } from './tourState'

const ROOM_ICON: Partial<Record<RoomKind, ReactNode>> = {
  living: <Sofa size={16} />,
  family: <Sofa size={16} />,
  majlis: <Coffee size={16} />,
  dining: <Utensils size={16} />,
  kitchen: <ChefHat size={16} />,
  master: <BedDouble size={16} />,
  bedroom: <BedDouble size={16} />,
  bath: <Bath size={16} />,
  entry: <DoorOpen size={16} />,
  balcony: <Sun size={16} />,
  terrace: <Sun size={16} />,
  garden: <Trees size={16} />,
  maid: <BedDouble size={16} />,
}

const LEVELS = ['Ground floor', 'First floor', 'Roof']

/** Full-screen walk-through of one home: dollhouse, room-to-room walking and an auto tour. */
export default function TourOverlay() {
  const tour = useStore((s) => s.tour)
  const buildings = useStore((s) => s.layout.buildings)
  const hit = useMemo(() => findUnit(buildings, tour?.unitId), [buildings, tour?.unitId])
  return <AnimatePresence>{tour && hit && <TourView key={hit.unit.id} inv={hit.inv} unit={hit.unit} />}</AnimatePresence>
}

function TourFx() {
  return (
    <EffectComposer multisampling={0} enableNormalPass={false}>
      <N8AO halfRes quality="medium" aoRadius={0.9} distanceFalloff={0.5} intensity={2.4} color="#2a2018" />
      <SMAA />
    </EffectComposer>
  )
}

function TourView({ inv, unit }: { inv: Inventory; unit: Unit }) {
  const t = useT()
  const lang = useStore((s) => s.lang)
  const postFx = useStore((s) => s.postFx)
  const plan = useMemo(() => planOf(unit), [unit])
  const cube = useMemo(() => {
    const v = capturedView()
    return v && v.unitId === unit.id ? cubeFromCapture(v) : null
  }, [unit.id])
  useEffect(() => () => cube?.dispose(), [cube])
  // fresh tour state before the 3D side reads it (it mounts in its own renderer)
  useState(() => useTourUi.getState().reset(0))

  // line the plan up with the city so the window view matches
  const { yaw, facade, height } = useMemo(() => {
    const b = inv.building
    const r = b.rot ?? 0
    const f = unit.frame
    const ax = f.ux * Math.cos(r) + f.uz * Math.sin(r)
    const az = -f.ux * Math.sin(r) + f.uz * Math.cos(r)
    const [fx, fz] = facadeWorld(b, unit.slot)
    const villa = inv.style === 'villa'
    return {
      yaw: Math.atan2(-az, ax),
      facade: (villa ? [-fx, -fz] : [fx, fz]) as [number, number],
      height: villa ? 0 : inv.groundHeight + (unit.floor - 1) * inv.floorHeight,
    }
  }, [inv, unit])

  return (
    <motion.div
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
      transition={{ duration: 0.35 }}
      className="fixed inset-0 z-40 bg-[#1c1917]"
      data-transient-gl
      data-testid="tour"
    >
      <Canvas shadows="percentage" dpr={[1, 1.5]} gl={{ antialias: true, powerPreference: 'high-performance' }}
        onCreated={({ gl }) => {
          gl.toneMappingExposure = 1.05
          if (import.meta.env.DEV) Object.assign(window, { __tourGl: gl })
        }} camera={{ fov: 62, near: 0.05, far: 1200, position: [0, 20, 20] }} style={{ touchAction: 'none' }}>
        <TourScene plan={plan} yaw={yaw} height={height} cube={cube} facade={facade} />
        {postFx && (
          <Suspense fallback={null}>
            <TourFx />
          </Suspense>
        )}
      </Canvas>
      <TourUi inv={inv} unit={unit} title={`${buildingName(inv.building, lang)} · ${t(inv.style === 'villa' ? 'Villa {code}' : 'Residence {code}', { code: unit.code })}`} />
    </motion.div>
  )
}

function TourUi({ inv, unit, title }: { inv: Inventory; unit: Unit; title: string }) {
  const t = useT()
  const plan = useMemo(() => planOf(unit), [unit])
  const mode = useTourUi((s) => s.mode)
  const level = useTourUi((s) => s.level)
  const room = useTourUi((s) => s.room)
  const auto = useTourUi((s) => s.auto)
  const furnished = useTourUi((s) => s.furnished)
  const ui = useTourUi.getState()
  const rooms = tourRooms(plan)
  const villa = inv.style === 'villa'
  const levelRooms = villa ? rooms.filter((r) => r.level === level) : rooms
  const [hint, setHint] = useState(false)
  useEffect(() => {
    if (mode !== 'walk') return
    setHint(true)
    const id = window.setTimeout(() => setHint(false), 4500)
    return () => window.clearTimeout(id)
  }, [mode])

  const startWalk = () => {
    const first = levelRooms.find((r) => r.kind === 'living' || r.kind === 'majlis') ?? levelRooms[0]
    if (first) ui.goTo(first.id)
  }
  const goRoom = (r: Room) => ui.goTo(r.id)

  return (
    <div className="pointer-events-none absolute inset-0 flex flex-col p-4 sm:p-5">
      {/* top bar */}
      <div className="flex items-start gap-3">
        <div className="card pointer-events-auto flex min-w-0 items-center gap-2 py-2 ps-2 pe-5">
          <button onClick={() => useStore.getState().closeTour()} className="btn-ghost h-11 w-11 shrink-0 rounded-xl" aria-label={t('Back')} data-testid="tour-back">
            <ArrowLeft size={22} className="rtl:rotate-180" />
          </button>
          <div className="min-w-0 leading-tight">
            <p className="truncate text-lg font-extrabold text-stone-900">{title}</p>
            <p className="truncate text-sm font-semibold text-stone-500">
              {t(KIND_LABEL[unit.kind])} · {unit.area} {t('m²')}
              {!villa && ` · ${t('Floor {n}', { n: unit.floor })}`}
            </p>
          </div>
        </div>
        <div className="pointer-events-auto ms-auto flex items-center gap-2">
          <div className="card flex p-1">
            <button
              onClick={() => ui.showOverview()}
              className={`flex h-10 items-center gap-1.5 rounded-xl px-3.5 text-sm font-bold ${mode === 'dollhouse' ? 'bg-stone-900 text-white' : 'text-stone-600'}`}
              data-testid="tour-dollhouse"
            >
              <Box size={16} /> {t('3D floor plan')}
            </button>
            <button onClick={startWalk} className={`flex h-10 items-center gap-1.5 rounded-xl px-3.5 text-sm font-bold ${mode === 'walk' ? 'bg-stone-900 text-white' : 'text-stone-600'}`} data-testid="tour-walk">
              <Footprints size={16} /> {t('Walk inside')}
            </button>
          </div>
          <button onClick={() => ui.toggleFurnished()} className={`card grid h-12 w-12 place-items-center ${furnished ? 'text-brand' : 'text-stone-400'}`} title={t(furnished ? 'Hide furniture' : 'Show furniture')} aria-label={t(furnished ? 'Hide furniture' : 'Show furniture')}>
            <Sofa size={20} />
          </button>
          <LangToggle className="card grid h-12 w-12 place-items-center text-sm text-stone-700" />
        </div>
      </div>

      <div className="flex-1" />

      <AnimatePresence>
        {hint && (
          <motion.p initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} className="mx-auto mb-3 rounded-full bg-black/55 px-4 py-2 text-sm font-semibold text-white backdrop-blur">
            {t('Drag to look around · tap the floor to walk')}
          </motion.p>
        )}
      </AnimatePresence>

      {/* bottom: rooms, levels, minimap, call to action */}
      <div className="flex items-end gap-3">
        <div className="pointer-events-auto min-w-0 flex-1">
          {villa && (
            <div className="mb-2 flex gap-1.5">
              {LEVELS.map((l, i) => (
                <button
                  key={l}
                  onClick={() => {
                    if (mode === 'dollhouse') ui.setLevel(i)
                    else {
                      const r = rooms.find((x) => x.level === i)
                      if (r) ui.goTo(r.id)
                    }
                  }}
                  className={`card h-10 px-4 text-sm font-bold ${level === i ? 'bg-stone-900 text-white' : 'text-stone-600'}`}
                >
                  {t(l)}
                </button>
              ))}
            </div>
          )}
          <div className="card flex items-center gap-1.5 overflow-x-auto p-1.5" data-testid="room-chips">
            <button onClick={() => ui.setAuto(!auto)} className={`flex h-11 shrink-0 items-center gap-1.5 rounded-xl px-4 text-sm font-extrabold ${auto ? 'bg-brand text-white' : 'bg-stone-900 text-white'}`} data-testid="tour-auto">
              {auto ? <Pause size={16} /> : <Play size={16} />} {t(auto ? 'Pause tour' : 'Auto tour')}
            </button>
            {levelRooms.map((r) => (
              <button
                key={r.id}
                onClick={() => goRoom(r)}
                className={`flex h-11 shrink-0 items-center gap-1.5 rounded-xl px-3.5 text-sm font-bold whitespace-nowrap transition ${room === r.id && mode === 'walk' ? 'bg-brand/15 text-brand ring-1 ring-brand' : 'text-stone-700 hover:bg-stone-900/5'}`}
              >
                {ROOM_ICON[r.kind] ?? <Waves size={16} />}
                {t(r.label)}
              </button>
            ))}
          </div>
        </div>
        <MiniMap plan={plan} level={villa ? level : 0} />
      </div>
      <button
        onClick={() => {
          const s = useStore.getState()
          s.closeTour()
          s.openLead()
        }}
        className="btn-brand pointer-events-auto absolute end-5 top-24 h-12 px-5 text-base max-sm:hidden"
      >
        <Sparkles size={18} /> {t('Register interest in {code}', { code: unit.code })}
      </button>
    </div>
  )
}

function MiniMap({ plan, level }: { plan: ReturnType<typeof planOf>; level: number }) {
  const t = useT()
  const marker = useRef<SVGGElement>(null)
  const room = useTourUi((s) => s.room)
  const mode = useTourUi((s) => s.mode)
  useEffect(() => {
    let raf = 0
    const tick = () => {
      const m = marker.current
      if (m) {
        const show = pose.walking && pose.level === level
        m.style.display = show ? '' : 'none'
        if (show) m.setAttribute('transform', `translate(${pose.u.toFixed(2)} ${pose.v.toFixed(2)}) rotate(${((pose.yaw * 180) / Math.PI).toFixed(1)})`)
      }
      raf = requestAnimationFrame(tick)
    }
    raf = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(raf)
  }, [level])
  return (
    <div className="card pointer-events-auto w-[15rem] shrink-0 p-2.5 max-md:hidden">
      <p className="mb-1 px-1 text-[11px] font-extrabold tracking-[0.14em] text-stone-400 uppercase">{t('Floor plan')}</p>
      <PlanSvg ref={marker} plan={plan} level={level} activeRoom={mode === 'walk' ? room : null} areas={false} onRoom={(r) => r.kind !== 'hall' && useTourUi.getState().goTo(r.id)} className="h-auto max-h-[13rem] w-full" />
    </div>
  )
}
