import { useFrame } from '@react-three/fiber'
import { useEffect, useMemo, useRef } from 'react'
import * as THREE from 'three'
import { GRID } from '../lib/buildings'
import { cellToWorld, key, parseKey } from '../lib/grid'
import { useStore } from '../store/useStore'
import { CAR_PAINTS, CarFleet } from './carModel'
import { useStreetKit } from './streetKit'

const COLORS = CAR_PAINTS
const SPEED = 1.25 // cells per second
const LANE = 0.17
const DIRS: [number, number][] = [
  [1, 0],
  [0, 1],
  [-1, 0],
  [0, -1],
]

interface CarState {
  x: number
  z: number
  /** direction we entered the current cell with */
  dir: number
  /** direction we leave with */
  out: number
  t: number
}

const neighbors = (roads: Set<string>, x: number, z: number) =>
  DIRS.map(([dx, dz], i) => (roads.has(key(x + dx, z + dz)) ? i : -1)).filter((i) => i >= 0)

function chooseOut(roads: Set<string>, c: CarState): number {
  const opts = neighbors(roads, c.x, c.z).filter((i) => i !== (c.dir + 2) % 4)
  if (!opts.length) return (c.dir + 2) % 4 // dead end: U-turn
  if (opts.includes(c.dir) && Math.random() < 0.6) return c.dir
  return opts[Math.floor(Math.random() * opts.length)]
}

function spawn(roads: Set<string>, list: string[], i: number): CarState | null {
  if (!list.length) return null
  for (let tries = 0; tries < 30; tries++) {
    const k = list[Math.floor(((i * 7919 + tries * 104729) % list.length + Math.random() * list.length) % list.length)]
    const [x, z] = parseKey(k)
    const n = neighbors(roads, x, z)
    if (!n.length) continue
    const dir = n[Math.floor(Math.random() * n.length)]
    const c: CarState = { x, z, dir, out: dir, t: Math.random() }
    c.out = chooseOut(roads, c)
    return c
  }
  return null
}

const v0 = new THREE.Vector3()
const v1 = new THREE.Vector3()
const v2 = new THREE.Vector3()
const d0 = new THREE.Vector3()
const d1 = new THREE.Vector3()

/**
 * Position on the cell path: a quadratic curve from the entry edge to the exit edge,
 * kept in the right-hand lane. right(dx,dz) = (-dz, dx).
 */
function samplePath(c: CarState, t: number, pos: THREE.Vector3, tangent: THREE.Vector3, size: number) {
  const [cx, cz] = cellToWorld(c.x, c.z, size)
  const [ix, iz] = DIRS[c.dir]
  const [ox, oz] = DIRS[c.out]
  v0.set(cx - ix * 0.5 - iz * LANE, 0, cz - iz * 0.5 + ix * LANE)
  v2.set(cx + ox * 0.5 - oz * LANE, 0, cz + oz * 0.5 + ox * LANE)
  if (c.dir === c.out) v1.addVectors(v0, v2).multiplyScalar(0.5)
  else if ((c.dir + 2) % 4 === c.out) v1.set(cx + ix * 0.3, 0, cz + iz * 0.3)
  else v1.set(cx - iz * LANE - oz * LANE, 0, cz + ix * LANE + ox * LANE) // where the two lanes cross
  const u = 1 - t
  pos.set(0, 0, 0).addScaledVector(v0, u * u).addScaledVector(v1, 2 * u * t).addScaledVector(v2, t * t)
  d0.subVectors(v1, v0)
  d1.subVectors(v2, v1)
  tangent.set(0, 0, 0).addScaledVector(d0, 2 * u).addScaledVector(d1, 2 * t)
}

const tmp = new THREE.Object3D()
const paint = new THREE.Color()

/** Cars wandering the grid road network. Instanced: one draw call per car model for the whole fleet. */
export function Cars() {
  const cars = useRef<(CarState | null)[]>(COLORS.map(() => null))
  const roadsRef = useRef<{ list: string[]; set: Set<string> }>({ list: [], set: new Set() })
  const pos = useMemo(() => new THREE.Vector3(), [])
  const tan = useMemo(() => new THREE.Vector3(), [])

  const kit = useStreetKit()
  const fleet = useMemo(() => new CarFleet(COLORS.length, kit?.cars ?? null), [kit])
  useEffect(() => () => fleet.dispose(), [fleet])

  useFrame((_, dtRaw) => {
    const dt = Math.min(dtRaw, 0.05)
    const list = useStore.getState().layout.roads
    if (roadsRef.current.list !== list) roadsRef.current = { list, set: new Set(list) }
    const { set } = roadsRef.current
    fleet.begin()

    cars.current.forEach((c, i) => {
      // respawn if our road was erased
      if (!c || !set.has(key(c.x, c.z))) c = cars.current[i] = spawn(set, list, i)
      if (!c) return
      c.t += dt * SPEED * (c.dir === c.out ? 1 : 0.8)
      while (c.t >= 1) {
        c.t -= 1
        const [dx, dz] = DIRS[c.out]
        const nx = c.x + dx
        const nz = c.z + dz
        if (!set.has(key(nx, nz))) {
          // road ahead vanished: turn around in place
          c.dir = c.out
          c.out = chooseOut(set, c)
          continue
        }
        c.x = nx
        c.z = nz
        c.dir = c.out
        c.out = chooseOut(set, c)
      }
      samplePath(c, c.t, pos, tan, useStore.getState().layout.gridSize ?? GRID)
      tmp.position.set(pos.x, 0.08, pos.z)
      tmp.rotation.set(0, Math.atan2(tan.x, tan.z), 0)
      tmp.updateMatrix()
      fleet.put((i * 0.618034) % 1, tmp.matrix, paint.set(COLORS[i]))
    })
    fleet.end()
  })

  return <primitive object={fleet.group} />
}
