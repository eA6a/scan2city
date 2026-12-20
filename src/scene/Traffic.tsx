import { useFrame } from '@react-three/fiber'
import { useEffect, useMemo, useRef } from 'react'
import * as THREE from 'three'
import { GRID } from '../lib/buildings'
import { sampleCurve } from '../lib/curves'
import { buildingCenter, hash01 } from '../lib/grid'
import { useStore } from '../store/useStore'
import { CAR_PAINTS, CarFleet } from './carModel'
import { useStreetKit } from './streetKit'
import { FINALE } from './preview'

const MAX = 120
const LANE = 0.24
const COLORS = CAR_PAINTS

interface Path {
  id: string
  pts: THREE.Vector3[]
  /** cumulative length at each point */
  acc: number[]
  length: number
  cars: number
}

function makePath(id: string, pts: THREE.Vector3[], cars: number): Path {
  const acc = [0]
  for (let i = 1; i < pts.length; i++) acc.push(acc[i - 1] + pts[i].distanceTo(pts[i - 1]))
  return { id, pts, acc, length: acc[acc.length - 1], cars }
}

/** Right-hand traffic: outbound lane, then the return lane, as one closed loop. */
function avenueLoop(samples: THREE.Vector3[]): THREE.Vector3[] {
  const n = new THREE.Vector3()
  const lane = (s: THREE.Vector3[]) =>
    s.map((p, i) => {
      const a = s[Math.max(i - 1, 0)]
      const b = s[Math.min(i + 1, s.length - 1)]
      // right of travel direction (dx, dz) is (-dz, dx)
      n.set(-(b.z - a.z), 0, b.x - a.x).normalize()
      return p.clone().addScaledVector(n, LANE)
    })
  return [...lane(samples), ...lane([...samples].reverse())]
}

function ringLoop(cx: number, cz: number, r: number): THREE.Vector3[] {
  const pts: THREE.Vector3[] = []
  // counter-clockwise seen from above with north up = decreasing angle here
  for (let i = 0; i <= 48; i++) {
    const a = -(i / 48) * Math.PI * 2
    pts.push(new THREE.Vector3(cx + Math.cos(a) * r, 0, cz + Math.sin(a) * r))
  }
  return pts
}

const tmp = new THREE.Object3D()
const color = new THREE.Color()

/** Cars on every avenue (both directions) and circling every roundabout. */
export function Traffic() {
  const curves = useStore((s) => s.layout.curves)
  const buildings = useStore((s) => s.layout.buildings)
  const gridSize = useStore((s) => s.layout.gridSize ?? GRID)

  const paths = useMemo(() => {
    const list: Path[] = []
    for (const c of curves) {
      const s = sampleCurve(c.pts, 0.1, gridSize)
      if (s.length < 2) continue
      const loop = avenueLoop(s)
      const p = makePath(c.id, loop, 0)
      p.cars = Math.min(10, Math.max(2, Math.round(p.length / 3.2)))
      list.push(p)
    }
    for (const b of buildings) {
      if (b.type !== 'roundabout' || FINALE) continue
      const [cx, cz] = buildingCenter(b, gridSize)
      list.push(makePath(b.id, ringLoop(cx, cz, 0.98), 3))
    }
    return list
  }, [curves, buildings, gridSize])

  const kit = useStreetKit()
  const fleet = useMemo(() => new CarFleet(MAX, kit?.cars ?? null), [kit])
  useEffect(() => () => fleet.dispose(), [fleet])

  // Car state survives layout edits: keyed by path id + slot.
  const state = useRef(new Map<string, { s: number; speed: number }>())

  useFrame((_, dtRaw) => {
    const dt = Math.min(dtRaw, 0.05)
    let i = 0
    fleet.begin()
    for (const p of paths) {
      if (p.length < 0.5) continue
      for (let k = 0; k < p.cars && i < MAX; k++) {
        const key = `${p.id}:${k}`
        let st = state.current.get(key)
        if (!st) {
          const r = hash01(key)
          st = { s: (k / p.cars) * p.length + r * 0.6, speed: 1.3 + r * 0.6 }
          state.current.set(key, st)
        }
        st.s = (st.s + st.speed * dt) % p.length
        // locate segment
        let lo = 0
        let hi = p.acc.length - 1
        while (hi - lo > 1) {
          const mid = (lo + hi) >> 1
          if (p.acc[mid] <= st.s) lo = mid
          else hi = mid
        }
        const a = p.pts[lo]
        const b = p.pts[Math.min(lo + 1, p.pts.length - 1)]
        const seg = p.acc[hi] - p.acc[lo] || 1
        const t = (st.s - p.acc[lo]) / seg
        tmp.position.set(a.x + (b.x - a.x) * t, 0.075, a.z + (b.z - a.z) * t)
        tmp.rotation.set(0, Math.atan2(b.x - a.x, b.z - a.z), 0)
        tmp.updateMatrix()
        // model and colour follow the car (its key), not the instance slot
        const r = hash01(key)
        fleet.put(hash01(key + 'm'), tmp.matrix, color.set(COLORS[Math.floor(r * COLORS.length)]))
        i++
      }
    }
    fleet.end()
  })

  return <primitive object={fleet.group} />
}
