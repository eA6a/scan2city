import { Canvas } from '@react-three/fiber'
import { CameraControls } from '@react-three/drei'
import { motion } from 'framer-motion'
import { AlertTriangle, Box, CheckCircle2, Eraser, Sparkles, Trash2, X } from 'lucide-react'
import { useEffect, useMemo, useRef, useState, type PointerEvent as RPointerEvent } from 'react'
import { useT } from '../i18n'
import { planOf, type Unit } from '../lib/inventory'
import { planFromTrace, traceFromPlan, traceLabels, TRACE_KINDS, validateTrace, type RoomKind, type TraceInput, type TraceRoom, type UnitKind } from '../lib/plans'
import { buildInterior } from '../tour/buildInterior'
import type { TracedPlan } from './pack'

const KIND_NAME: Partial<Record<RoomKind, string>> = {
  living: 'Living & dining',
  master: 'Master bedroom',
  bedroom: 'Bedroom',
  kitchen: 'Kitchen',
  bath: 'Bathroom',
  entry: 'Entrance',
  hall: 'Hall',
  majlis: 'Majlis',
  dining: 'Dining',
  maid: 'Maid’s room',
  laundry: 'Laundry',
  store: 'Storage',
  guestwc: 'Guest WC',
  balcony: 'Balcony',
}

const KIND_FILL: Partial<Record<RoomKind, string>> = {
  living: '#f0c98f',
  master: '#e7b98c',
  bedroom: '#edd3a8',
  kitchen: '#cfd6d9',
  bath: '#a9cbe0',
  guestwc: '#a9cbe0',
  entry: '#d9cfc3',
  hall: '#e6e0d6',
  majlis: '#e8b7a8',
  dining: '#f2d6a4',
  maid: '#d5d0e6',
  laundry: '#c7d8cf',
  store: '#d9d4cc',
  balcony: '#c9dbb5',
}

const SNAP = 0.05
const EDGE = 0.25
const round = (n: number) => Math.round(n / SNAP) * SNAP

type Drag = { mode: 'new'; x0: number; y0: number } | { mode: 'move'; i: number; dx: number; dy: number } | { mode: 'edge'; i: number; edge: 'l' | 'r' | 't' | 'b' }

/** 3D check of the traced home (dollhouse). */
function Preview({ trace, kind }: { trace: TraceInput; kind: UnitKind }) {
  const interior = useMemo(() => {
    try {
      return buildInterior(planFromTrace(kind, trace, trace.w, trace.d), { cutHeight: 1.3 })
    } catch {
      return null
    }
  }, [trace, kind])
  useEffect(() => () => interior?.dispose(), [interior])
  if (!interior) return null
  const span = Math.max(trace.w, trace.d)
  return (
    <Canvas shadows="percentage" camera={{ position: [trace.w / 2 - span * 0.5, span * 1.2, -span * 0.9], fov: 45, near: 0.1, far: 300 }} data-transient-gl>
      <color attach="background" args={['#ebe2d5']} />
      <hemisphereLight args={['#eef4fb', '#e6d6c0', 1.2]} />
      <directionalLight position={[trace.w / 2 + 8, 14, -10]} intensity={2.4} castShadow />
      <group>
        {interior.levels.map((L) => (
          <primitive key={L.level} object={L.group}>
            {L.floors.map((m) => (
              <primitive key={m.uuid} object={m} />
            ))}
          </primitive>
        ))}
      </group>
      <CameraControls
        makeDefault
        ref={(c) => {
          void c?.setTarget(trace.w / 2, 0, trace.d / 2, false)
        }}
      />
      <PreviewWalls interior={interior} />
    </Canvas>
  )
}

function PreviewWalls({ interior }: { interior: ReturnType<typeof buildInterior> }) {
  useEffect(() => {
    for (const L of interior.levels) {
      L.full.visible = false
      L.cut.visible = true
      L.ceiling.visible = false
    }
  }, [interior])
  return null
}

export interface PlanTracerProps {
  title: string
  kind: UnitKind
  sample: Unit
  image?: string
  initial?: TracedPlan
  onClose: () => void
  onSave: (trace: TracedPlan) => void
}

/**
 * Turn the architect's plan into the walkable 3D home: the image sits under a metre grid,
 * the booth team draws (or adjusts) one rectangle per room and picks what each room is.
 * Walls, doors and windows are worked out from the rooms, like the built-in layouts.
 */
export default function PlanTracer({ title, kind, sample, image, initial, onClose, onSave }: PlanTracerProps) {
  const t = useT()
  const [w, setW] = useState(initial?.w ?? sample.frame.W)
  const [d, setD] = useState(initial?.d ?? sample.frame.D)
  const [rooms, setRooms] = useState<TraceRoom[]>(initial?.rooms ?? [])
  const [sel, setSel] = useState<number | null>(null)
  const [brush, setBrush] = useState<RoomKind>('bedroom')
  const [opacity, setOpacity] = useState(0.7)
  const [preview, setPreview] = useState(false)
  const [draft, setDraft] = useState<TraceRoom | null>(null)
  const svg = useRef<SVGSVGElement>(null)
  const drag = useRef<Drag | null>(null)
  const trace: TraceInput = useMemo(() => ({ w, d, rooms }), [w, d, rooms])
  const issues = useMemo(() => validateTrace(trace), [trace])
  const blocking = issues.filter((i) => i.blocking)
  const labels = traceLabels(rooms)
  const pad = 0.8

  const toPlan = (e: { clientX: number; clientY: number }) => {
    const s = svg.current!
    const p = s.createSVGPoint()
    p.x = e.clientX
    p.y = e.clientY
    const q = p.matrixTransform(s.getScreenCTM()!.inverse())
    return { x: q.x, y: q.y }
  }

  /** Snap a coordinate to the outline and to other rooms' edges, else to the 5 cm grid. */
  const snap = (v: number, axis: 'x' | 'y', skip?: number) => {
    const lines = [0, axis === 'x' ? w : d]
    rooms.forEach((r, i) => {
      if (i === skip) return
      if (axis === 'x') lines.push(r.u, r.u + r.w)
      else lines.push(r.v, r.v + r.d)
    })
    let best = round(v)
    let dist = 0.2
    for (const l of lines)
      if (Math.abs(l - v) < dist) {
        dist = Math.abs(l - v)
        best = l
      }
    return Math.min(Math.max(best, 0), axis === 'x' ? w : d)
  }

  const hitEdge = (r: TraceRoom, x: number, y: number): 'l' | 'r' | 't' | 'b' | null => {
    const inV = y > r.v - EDGE && y < r.v + r.d + EDGE
    const inU = x > r.u - EDGE && x < r.u + r.w + EDGE
    if (inV && Math.abs(x - r.u) < EDGE) return 'l'
    if (inV && Math.abs(x - (r.u + r.w)) < EDGE) return 'r'
    if (inU && Math.abs(y - r.v) < EDGE) return 't'
    if (inU && Math.abs(y - (r.v + r.d)) < EDGE) return 'b'
    return null
  }

  const onDown = (e: RPointerEvent<SVGSVGElement>) => {
    const { x, y } = toPlan(e)
    svg.current?.setPointerCapture?.(e.pointerId)
    if (sel !== null && rooms[sel]) {
      const edge = hitEdge(rooms[sel], x, y)
      if (edge) {
        drag.current = { mode: 'edge', i: sel, edge }
        return
      }
    }
    const i = rooms.findIndex((r) => x > r.u && x < r.u + r.w && y > r.v && y < r.v + r.d)
    if (i >= 0) {
      setSel(i)
      drag.current = { mode: 'move', i, dx: x - rooms[i].u, dy: y - rooms[i].v }
      return
    }
    setSel(null)
    drag.current = { mode: 'new', x0: snap(x, 'x'), y0: snap(y, 'y') }
  }

  const onMove = (e: RPointerEvent<SVGSVGElement>) => {
    const g = drag.current
    if (!g) return
    const { x, y } = toPlan(e)
    if (g.mode === 'new') {
      const x1 = snap(x, 'x')
      const y1 = snap(y, 'y')
      setDraft({ kind: brush, u: Math.min(g.x0, x1), v: Math.min(g.y0, y1), w: Math.abs(x1 - g.x0), d: Math.abs(y1 - g.y0) })
      return
    }
    setRooms((rs) =>
      rs.map((r, i) => {
        if (i !== g.i) return r
        if (g.mode === 'move') {
          const u = Math.min(Math.max(snap(x - g.dx, 'x', i), 0), w - r.w)
          const v = Math.min(Math.max(snap(y - g.dy, 'y', i), 0), d - r.d)
          // also snap the far edges
          const u2 = snap(u + r.w, 'x', i) - r.w
          const v2 = snap(v + r.d, 'y', i) - r.d
          return { ...r, u: Math.abs(u2 - u) < 0.2 ? Math.max(0, u2) : u, v: Math.abs(v2 - v) < 0.2 ? Math.max(0, v2) : v }
        }
        const sx = snap(x, 'x', i)
        const sy = snap(y, 'y', i)
        if (g.edge === 'l') return { ...r, u: Math.min(sx, r.u + r.w - 0.6), w: r.u + r.w - Math.min(sx, r.u + r.w - 0.6) }
        if (g.edge === 'r') return { ...r, w: Math.max(sx - r.u, 0.6) }
        if (g.edge === 't') return { ...r, v: Math.min(sy, r.v + r.d - 0.6), d: r.v + r.d - Math.min(sy, r.v + r.d - 0.6) }
        return { ...r, d: Math.max(sy - r.v, 0.6) }
      }),
    )
  }

  const onUp = () => {
    const g = drag.current
    drag.current = null
    if (g?.mode === 'new' && draft) {
      if (draft.w >= 0.6 && draft.d >= 0.6) {
        setRooms((rs) => [...rs, draft])
        setSel(rooms.length)
      }
      setDraft(null)
    }
  }

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).tagName === 'INPUT') return
      if (sel === null) return
      if (e.key === 'Delete' || e.key === 'Backspace') {
        setRooms((rs) => rs.filter((_, i) => i !== sel))
        setSel(null)
        e.preventDefault()
      }
      const step = e.shiftKey ? 0.5 : SNAP
      const mv: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }
      const m = mv[e.key]
      if (m) {
        e.preventDefault()
        setRooms((rs) => rs.map((r, i) => (i === sel ? { ...r, u: Math.min(Math.max(r.u + m[0], 0), w - r.w), v: Math.min(Math.max(r.v + m[1], 0), d - r.d) } : r)))
      }
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [sel, w, d])

  const setKind = (k: RoomKind) => {
    setBrush(k)
    if (sel !== null) setRooms((rs) => rs.map((r, i) => (i === sel ? { ...r, kind: k, label: undefined } : r)))
  }
  const editSel = (patch: Partial<TraceRoom>) => sel !== null && setRooms((rs) => rs.map((r, i) => (i === sel ? { ...r, ...patch } : r)))

  const startFromStandard = () => {
    const tr = traceFromPlan(planOf(sample))
    setW(tr.w)
    setD(tr.d)
    setRooms(tr.rooms.map((r) => ({ ...r, label: undefined })))
    setSel(null)
  }

  const num = (v: number) => Math.round(v * 100) / 100
  const selRoom = sel !== null ? rooms[sel] : null

  return (
    <motion.div initial={{ opacity: 0 }} animate={{ opacity: 1 }} className="fixed inset-0 z-50 flex flex-col bg-[#f4efe8]" data-testid="plan-tracer">
      <header className="flex items-center gap-3 border-b border-stone-900/10 bg-white px-5 py-3">
        <div className="min-w-0 flex-1">
          <p className="text-xs font-extrabold tracking-[0.14em] text-brand uppercase">{t('Trace the plan')}</p>
          <h2 className="truncate text-lg font-extrabold text-stone-900">{title}</h2>
        </div>
        <button onClick={startFromStandard} className="btn-ghost h-10 px-3 text-sm ring-1 ring-black/10" data-testid="trace-start-standard">
          <Sparkles size={16} /> {t('Start from the standard layout')}
        </button>
        <button onClick={() => (setRooms([]), setSel(null))} className="btn-ghost h-10 px-3 text-sm">
          <Eraser size={16} /> {t('Clear')}
        </button>
        <button onClick={() => setPreview((p) => !p)} className={`btn h-10 px-3 text-sm ring-1 ring-black/10 ${preview ? 'bg-stone-900 text-white' : 'text-stone-700'}`} disabled={blocking.length > 0}>
          <Box size={16} /> {t('3D preview')}
        </button>
        <button onClick={() => onSave({ w, d, rooms })} disabled={blocking.length > 0} className="btn-brand h-10 px-4 text-sm" data-testid="trace-save">
          {t('Save trace')}
        </button>
        <button onClick={onClose} className="btn-ghost h-10 w-10" aria-label={t('Close')}>
          <X size={20} />
        </button>
      </header>
      <div className="flex min-h-0 flex-1">
        <div className="relative min-w-0 flex-1 p-4">
          {preview && blocking.length === 0 ? (
            <div className="h-full overflow-hidden rounded-2xl ring-1 ring-black/10">
              <Preview trace={trace} kind={kind} />
            </div>
          ) : (
            <svg
              ref={svg}
              viewBox={`${-pad} ${-pad} ${w + pad * 2} ${d + pad * 2}`}
              className="h-full w-full touch-none select-none"
              onPointerDown={onDown}
              onPointerMove={onMove}
              onPointerUp={onUp}
              onPointerCancel={onUp}
              data-testid="trace-canvas"
            >
              <rect x={-pad} y={-pad} width={w + pad * 2} height={d + pad * 2} fill="#f4efe8" />
              {image && <image href={image} x={0} y={0} width={w} height={d} preserveAspectRatio="none" opacity={opacity} />}
              {Array.from({ length: Math.floor(w) + 1 }, (_, i) => (
                <line key={`x${i}`} x1={i} x2={i} y1={0} y2={d} stroke="#78716c" strokeOpacity={0.18} strokeWidth={0.02} />
              ))}
              {Array.from({ length: Math.floor(d) + 1 }, (_, i) => (
                <line key={`y${i}`} y1={i} y2={i} x1={0} x2={w} stroke="#78716c" strokeOpacity={0.18} strokeWidth={0.02} />
              ))}
              <rect x={0} y={0} width={w} height={d} fill="none" stroke="#1c1917" strokeWidth={0.06} strokeDasharray="0.25 0.15" />
              <text x={w / 2} y={-0.3} textAnchor="middle" fontSize={0.32} fill="#5a8fb0" fontWeight={700}>
                {t('Windows (facade)')}
              </text>
              <text x={w / 2} y={d + 0.55} textAnchor="middle" fontSize={0.32} fill="#78716c" fontWeight={700}>
                {t('Corridor (front door)')}
              </text>
              {rooms.map((r, i) => (
                <g key={i}>
                  <rect x={r.u} y={r.v} width={r.w} height={r.d} fill={KIND_FILL[r.kind] ?? '#ddd'} fillOpacity={0.55} stroke={i === sel ? 'var(--brand)' : '#44403c'} strokeWidth={i === sel ? 0.09 : 0.04} />
                  <text x={r.u + r.w / 2} y={r.v + r.d / 2} textAnchor="middle" fontSize={Math.min(0.42, r.w / 6)} fontWeight={800} fill="#292524" pointerEvents="none">
                    {t(labels[i])}
                  </text>
                  <text x={r.u + r.w / 2} y={r.v + r.d / 2 + 0.45} textAnchor="middle" fontSize={Math.min(0.3, r.w / 8)} fill="#57534e" pointerEvents="none">
                    {num(r.w)} × {num(r.d)} m
                  </text>
                </g>
              ))}
              {draft && <rect x={draft.u} y={draft.v} width={draft.w} height={draft.d} fill={KIND_FILL[draft.kind]} fillOpacity={0.45} stroke="var(--brand)" strokeWidth={0.06} strokeDasharray="0.2 0.1" />}
            </svg>
          )}
        </div>
        <aside className="flex w-[22rem] shrink-0 flex-col gap-3 overflow-y-auto border-s border-stone-900/10 bg-white p-4">
          <div className="grid grid-cols-2 gap-2">
            <label className="text-xs font-bold text-stone-500">
              {t('Width (m)')}
              <input type="number" step={0.05} min={4} max={40} value={num(w)} onChange={(e) => setW(Math.max(4, Number(e.target.value) || w))} className="mt-1 h-10 w-full rounded-lg bg-stone-900/5 px-2 text-sm font-bold text-stone-900" />
            </label>
            <label className="text-xs font-bold text-stone-500">
              {t('Depth (m)')}
              <input type="number" step={0.05} min={4} max={40} value={num(d)} onChange={(e) => setD(Math.max(4, Number(e.target.value) || d))} className="mt-1 h-10 w-full rounded-lg bg-stone-900/5 px-2 text-sm font-bold text-stone-900" />
            </label>
          </div>
          {image && (
            <label className="text-xs font-bold text-stone-500">
              {t('Plan image')}
              <input type="range" min={0.1} max={1} step={0.05} value={opacity} onChange={(e) => setOpacity(Number(e.target.value))} className="mt-1 w-full accent-[var(--brand)]" />
            </label>
          )}
          <div>
            <p className="mb-1.5 text-xs font-bold text-stone-500">{selRoom ? t('This room is a…') : t('Draw a room as a…')}</p>
            <div className="flex flex-wrap gap-1.5" data-testid="trace-kinds">
              {TRACE_KINDS.map((k) => (
                <button
                  key={k}
                  onClick={() => setKind(k)}
                  className={`flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-xs font-bold ring-1 ${(selRoom ? selRoom.kind : brush) === k ? 'bg-stone-900 text-white ring-stone-900' : 'text-stone-700 ring-black/10'}`}
                >
                  <span className="h-2.5 w-2.5 rounded-sm" style={{ background: KIND_FILL[k] }} />
                  {t(KIND_NAME[k] ?? k)}
                </button>
              ))}
            </div>
          </div>
          {selRoom && (
            <div className="rounded-xl bg-stone-900/[0.04] p-3">
              <div className="mb-2 flex items-center justify-between">
                <p className="text-sm font-extrabold text-stone-900">{t(labels[sel!])}</p>
                <button onClick={() => (setRooms((rs) => rs.filter((_, i) => i !== sel)), setSel(null))} className="btn-ghost h-8 w-8 text-stone-400 hover:text-red-500" aria-label={t('Remove')}>
                  <Trash2 size={15} />
                </button>
              </div>
              <div className="grid grid-cols-4 gap-1.5">
                {(['u', 'v', 'w', 'd'] as const).map((k) => (
                  <label key={k} className="text-[11px] font-bold text-stone-500">
                    {k === 'u' ? 'x' : k === 'v' ? 'y' : k === 'w' ? t('W') : t('D')}
                    <input type="number" step={0.05} value={num(selRoom[k])} onChange={(e) => editSel({ [k]: Number(e.target.value) })} className="mt-0.5 h-9 w-full rounded-md bg-white px-1.5 text-sm font-bold" />
                  </label>
                ))}
              </div>
              <input placeholder={t('Name (optional)')} value={selRoom.label ?? ''} onChange={(e) => editSel({ label: e.target.value || undefined })} className="mt-2 h-9 w-full rounded-md bg-white px-2 text-sm" />
            </div>
          )}
          <div className="mt-auto">
            {issues.length === 0 ? (
              <p className="flex items-center gap-2 rounded-xl bg-emerald-50 p-3 text-sm font-bold text-emerald-700">
                <CheckCircle2 size={16} /> {t('Ready: walls, doors and windows will follow these rooms.')}
              </p>
            ) : (
              <ul className="grid gap-1.5" data-testid="trace-issues">
                {issues.map((i, k) => (
                  <li key={k} className={`flex items-start gap-2 rounded-xl p-2.5 text-sm font-semibold ${i.blocking ? 'bg-red-50 text-red-700' : 'bg-amber-50 text-amber-800'}`}>
                    <AlertTriangle size={15} className="mt-0.5 shrink-0" />
                    {t(i.message, Object.fromEntries(Object.entries(i.vars ?? {}).map(([k2, v]) => [k2, t(v)])))}
                  </li>
                ))}
              </ul>
            )}
            <p className="mt-3 text-xs leading-relaxed text-stone-400">{t('Drag on the plan to draw a room · drag a room to move it · drag its edge to resize · Delete removes · arrows nudge (Shift = 50 cm).')}</p>
          </div>
        </aside>
      </div>
    </motion.div>
  )
}
