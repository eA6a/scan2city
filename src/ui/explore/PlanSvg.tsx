import { forwardRef, useMemo } from 'react'
import type { Plan, Room } from '../../lib/plans'
import { useT } from '../../i18n'

const FILL: Partial<Record<Room['kind'], string>> = {
  living: '#f3e6d3',
  dining: '#f3e6d3',
  family: '#f3e6d3',
  majlis: '#f6eadb',
  bedroom: '#efe2cc',
  master: '#ecdcc2',
  kitchen: '#eceae6',
  bath: '#dfe8ec',
  guestwc: '#dfe8ec',
  laundry: '#e6e9eb',
  balcony: '#e3ddd2',
  terrace: '#e6dfd2',
  garden: '#dcebcf',
}

export interface PlanSvgProps {
  plan: Plan
  level?: number
  /** Highlight one room (tour: where you are). */
  activeRoom?: string | null
  onRoom?: (room: Room) => void
  className?: string
  /** Show areas under the room names. */
  areas?: boolean
}

/**
 * Architect-style floor plan of one level: rooms with names and areas, walls, door swings
 * and windows. In the tour a marker (child <g> exposed by ref) shows where you stand.
 */
export const PlanSvg = forwardRef<SVGGElement, PlanSvgProps>(function PlanSvg({ plan, level = 0, activeRoom, onRoom, className, areas = true }, markerRef) {
  const t = useT()
  const rooms = plan.rooms.filter((r) => r.level === level && !(r.kind === 'garden' && r.label === 'Front yard'))
  const box = useMemo(() => {
    const xs = rooms.flatMap((r) => [r.u, r.u + r.w])
    const zs = rooms.flatMap((r) => [r.v, r.v + r.d])
    const pad = 0.6
    const x0 = Math.min(0, ...xs) - pad
    const z0 = Math.min(0, ...zs) - pad
    return { x0, z0, w: Math.max(plan.w, ...xs) + pad - x0, h: Math.max(plan.d, ...zs) + pad - z0 }
  }, [rooms, plan])
  const walls = plan.walls.filter((w) => w.level === level)
  const openings = plan.openings.filter((o) => o.level === level)
  const unitFont = Math.max(box.w, box.h) / 24

  return (
    <svg viewBox={`${box.x0} ${box.z0} ${box.w} ${box.h}`} className={className} role="img" aria-label={t('Floor plan')}>
      {rooms.map((r) => (
        <g key={r.id} onClick={onRoom ? () => onRoom(r) : undefined} className={onRoom ? 'cursor-pointer' : undefined}>
          <rect x={r.u} y={r.v} width={r.w} height={r.d} fill={r.id === activeRoom ? 'var(--brand)' : (FILL[r.kind] ?? '#f1eee9')} fillOpacity={r.id === activeRoom ? 0.28 : 1} />
          {r.kind === 'stairs' &&
            Array.from({ length: 9 }, (_, i) => <line key={i} x1={r.u + 0.15} x2={r.u + r.w - 0.15} y1={r.v + 0.6 + i * 0.5} y2={r.v + 0.6 + i * 0.5} stroke="#b9b2a8" strokeWidth={0.04} />)}
        </g>
      ))}
      {plan.pool && level === 0 && <rect x={plan.pool.u} y={plan.pool.v} width={plan.pool.w} height={plan.pool.d} rx={0.3} fill="#9fd6e2" stroke="#6bb8c9" strokeWidth={0.06} />}
      {walls.map((w, i) => {
        const th = w.exterior ? 0.24 : 0.12
        return w.axis === 'u' ? (
          <rect key={i} x={w.from - th / 2} y={w.at - th / 2} width={w.to - w.from + th} height={th} fill="#3a3631" />
        ) : (
          <rect key={i} x={w.at - th / 2} y={w.from - th / 2} width={th} height={w.to - w.from + th} fill="#3a3631" />
        )
      })}
      {openings.map((o, i) => {
        const len = o.to - o.from
        const th = 0.3
        const gap =
          o.axis === 'u' ? <rect x={o.from} y={o.at - th / 2} width={len} height={th} fill="#fbfaf8" /> : <rect x={o.at - th / 2} y={o.from} width={th} height={len} fill="#fbfaf8" />
        if (o.type === 'window' || o.type === 'glassdoor') {
          const glass =
            o.axis === 'u' ? (
              <line x1={o.from} x2={o.to} y1={o.at} y2={o.at} stroke="#5aa9c4" strokeWidth={o.type === 'glassdoor' ? 0.1 : 0.07} />
            ) : (
              <line y1={o.from} y2={o.to} x1={o.at} x2={o.at} stroke="#5aa9c4" strokeWidth={o.type === 'glassdoor' ? 0.1 : 0.07} />
            )
          return (
            <g key={i}>
              {gap}
              {glass}
            </g>
          )
        }
        // door leaf and swing, opening into the first room
        const r = plan.rooms.find((x) => x.id === o.rooms[0])
        const into = r ? (o.axis === 'u' ? Math.sign(r.v + r.d / 2 - o.at) || 1 : Math.sign(r.u + r.w / 2 - o.at) || 1) : 1
        const hx = o.axis === 'u' ? o.from : o.at
        const hz = o.axis === 'u' ? o.at : o.from
        const ex = o.axis === 'u' ? o.from : o.at + into * len
        const ez = o.axis === 'u' ? o.at + into * len : o.from
        const sx = o.axis === 'u' ? o.to : o.at
        const sz = o.axis === 'u' ? o.at : o.to
        const sweep = (o.axis === 'u' ? into < 0 : into > 0) ? 1 : 0
        return (
          <g key={i}>
            {gap}
            <line x1={hx} y1={hz} x2={ex} y2={ez} stroke="#6b645c" strokeWidth={0.05} />
            <path d={`M ${ex} ${ez} A ${len} ${len} 0 0 ${sweep} ${sx} ${sz}`} fill="none" stroke="#a8a097" strokeWidth={0.03} strokeDasharray="0.12 0.08" />
          </g>
        )
      })}
      {rooms.map((r) => {
        const small = Math.min(r.w, r.d) < 2.2
        if (r.kind === 'hall' || (small && r.w * r.d < 3.2)) return null
        const label = t(r.label)
        const fs = Math.min(unitFont, r.w / (Math.max(6, label.length) * 0.56), r.d / 2.6)
        return (
          <g key={r.id + 't'} pointerEvents="none">
            <text x={r.u + r.w / 2} y={r.v + r.d / 2} textAnchor="middle" fontSize={fs} fontWeight={700} fill="#44403c">
              {label}
            </text>
            {areas && !r.outdoor && (
              <text x={r.u + r.w / 2} y={r.v + r.d / 2 + fs * 1.25} textAnchor="middle" fontSize={fs * 0.82} fill="#8a837b">
                {(r.w * r.d).toFixed(1)} {t('m²')}
              </text>
            )}
          </g>
        )
      })}
      <g ref={markerRef} style={{ display: 'none' }}>
        <path d="M 0 0 L 1.6 -0.75 A 1.75 1.75 0 0 1 1.6 0.75 Z" fill="var(--brand)" fillOpacity={0.35} />
        <circle r={0.32} fill="var(--brand)" stroke="#fff" strokeWidth={0.1} />
      </g>
    </svg>
  )
})
