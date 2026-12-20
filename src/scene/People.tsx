import { useFrame } from '@react-three/fiber'
import { useEffect, useMemo, useRef } from 'react'
import * as THREE from 'three'
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js'
import { GRID } from '../lib/buildings'
import { AVENUE_HALF, sampleCurve } from '../lib/curves'
import { buildingCenter, hash01 } from '../lib/grid'
import { useStore } from '../store/useStore'
import { streetTime, useStreetKit } from './streetKit'

const MAX = 220
const SHIRTS = ['#f4f1ea', '#2f5f8a', '#c0563f', '#3d4a3f', '#e3c27a', '#ffffff', '#1f2328', '#8a5a9e', '#5b8f7a', '#d98c5f']

interface Walk {
  id: string
  pts: THREE.Vector3[]
  acc: number[]
  length: number
  people: number
}

const walk = (id: string, pts: THREE.Vector3[], perUnit: number, min = 1): Walk => {
  const acc = [0]
  for (let i = 1; i < pts.length; i++) acc.push(acc[i - 1] + pts[i].distanceTo(pts[i - 1]))
  const length = acc[acc.length - 1]
  return { id, pts, acc, length, people: Math.max(min, Math.round(length * perUnit)) }
}

/** Both pavements of a path as one loop: out on one side, back on the other. */
function pavementLoop(s: THREE.Vector3[], offset: number) {
  const n = new THREE.Vector3()
  const side = (list: THREE.Vector3[]) =>
    list.map((p, i) => {
      const a = list[Math.max(i - 1, 0)]
      const b = list[Math.min(i + 1, list.length - 1)]
      n.set(-(b.z - a.z), 0, b.x - a.x).normalize()
      return p.clone().addScaledVector(n, offset)
    })
  return [...side(s), ...side([...s].reverse())]
}

const tmp = new THREE.Object3D()
const color = new THREE.Color()

/** Residents strolling the avenue pavements, the waterfront promenade and around park fountains. */
export function People() {
  const curves = useStore((s) => s.layout.curves)
  const buildings = useStore((s) => s.layout.buildings)
  const gridSize = useStore((s) => s.layout.gridSize ?? GRID)
  const real = useStore((s) => s.site !== null)

  const walks = useMemo(() => {
    const list: Walk[] = []
    for (const c of curves) list.push(walk(c.id, pavementLoop(sampleCurve(c.pts, 0.1, gridSize), AVENUE_HALF + 0.08), 0.9))
    for (const b of buildings) {
      if (b.type !== 'amenity') continue
      const [cx, cz] = buildingCenter(b, gridSize)
      const ring: THREE.Vector3[] = []
      for (let i = 0; i <= 40; i++) {
        const a = (i / 40) * Math.PI * 2
        ring.push(new THREE.Vector3(cx + Math.cos(a) * 0.74, 0, cz + Math.sin(a) * 0.74))
      }
      list.push(walk(b.id, ring, 1.2, 3))
    }
    if (!real) {
      const z = GRID / 2 + 1.05
      list.push(walk('promenade', pavementLoop([new THREE.Vector3(-16, 0, z), new THREE.Vector3(16, 0, z)], 0.45), 0.7))
    }
    return list
  }, [curves, buildings, real, gridSize])

  const kit = useStreetKit()
  // real walkers (baked walk cycles) once the street kit is in; capsules until then
  const meshes = useMemo(() => {
    const list = kit
      ? kit.people.map((w) => {
          const m = new THREE.InstancedMesh(w.geometry, w.material, MAX)
          m.geometry = w.geometry.clone() // own copy: the per-instance walk attribute lives on it
          m.geometry.setAttribute('aWalk', new THREE.InstancedBufferAttribute(new Float32Array(MAX * 2), 2))
          m.userData.cycles = w.cyclesPerUnit
          return m
        })
      : [
          new THREE.InstancedMesh(
            mergeGeometries([
              new THREE.CapsuleGeometry(0.026, 0.07, 3, 6).translate(0, 0.072, 0),
              new THREE.SphereGeometry(0.022, 8, 6).translate(0, 0.142, 0),
            ])!,
            new THREE.MeshStandardMaterial({ color: '#ffffff', roughness: 0.8 }),
            MAX,
          ),
        ]
    for (const m of list) {
      // figures this small cast no visible shadow; skip them in the shadow pass
      m.castShadow = false
      m.frustumCulled = false
      m.count = 0
      m.setColorAt(0, color)
    }
    return list
  }, [kit])
  useEffect(
    () => () => {
      for (const m of meshes) {
        if (kit) m.geometry.dispose()
        m.dispose()
      }
    },
    [meshes, kit],
  )

  const state = useRef(new Map<string, { s: number; speed: number; dir: 1 | -1 }>())

  useFrame(({ clock }, dtRaw) => {
    const dt = Math.min(dtRaw, 0.05)
    const t = clock.elapsedTime
    streetTime.value = t
    let i = 0
    const used = meshes.map(() => 0)
    for (const w of walks) {
      if (w.length < 0.3) continue
      for (let k = 0; k < w.people && i < MAX; k++) {
        const key = `${w.id}:${k}`
        let st = state.current.get(key)
        const r = hash01(key)
        if (!st) {
          st = { s: r * w.length, speed: 0.12 + hash01(key + 'v') * 0.1, dir: hash01(key + 'd') > 0.5 ? 1 : -1 }
          state.current.set(key, st)
        }
        st.s = (st.s + st.speed * st.dir * dt + w.length) % w.length
        let lo = 0
        let hi = w.acc.length - 1
        while (hi - lo > 1) {
          const mid = (lo + hi) >> 1
          if (w.acc[mid] <= st.s) lo = mid
          else hi = mid
        }
        const a = w.pts[lo]
        const b = w.pts[Math.min(lo + 1, w.pts.length - 1)]
        const f = (st.s - w.acc[lo]) / (w.acc[hi] - w.acc[lo] || 1)
        // a little sideways drift so people don't walk in single file
        const drift = (hash01(key + 'x') - 0.5) * 0.12
        const dx = b.x - a.x
        const dz = b.z - a.z
        const len = Math.hypot(dx, dz) || 1
        const baked = meshes[0].userData.cycles !== undefined
        const type = Math.min(meshes.length - 1, Math.floor(hash01(key + 't') * meshes.length))
        const mesh = meshes[type]
        const j = used[type]++
        // capsules bob and sway; real walkers carry their own gait
        const bob = baked ? 0 : Math.abs(Math.sin(t * 9 * st.speed * 6 + r * 10)) * 0.008
        tmp.position.set(a.x + dx * f + (-dz / len) * drift, 0.05 + bob, a.z + dz * f + (dx / len) * drift)
        tmp.rotation.set(0, Math.atan2(dx * st.dir, dz * st.dir), baked ? 0 : Math.sin(t * 6 + r * 10) * 0.05)
        tmp.scale.setScalar(baked ? 0.92 + r * 0.16 : 0.9 + r * 0.25)
        tmp.updateMatrix()
        mesh.setMatrixAt(j, tmp.matrix)
        mesh.setColorAt(j, color.set(SHIRTS[Math.floor(r * SHIRTS.length)]))
        const walkAttr = mesh.geometry.getAttribute('aWalk') as THREE.InstancedBufferAttribute | undefined
        if (walkAttr) walkAttr.setXY(j, r, st.speed * mesh.userData.cycles)
        i++
      }
    }
    meshes.forEach((m, k) => {
      m.count = used[k]
      m.instanceMatrix.needsUpdate = true
      if (m.instanceColor) m.instanceColor.needsUpdate = true
      const walkAttr = m.geometry.getAttribute('aWalk')
      if (walkAttr) walkAttr.needsUpdate = true
    })
  })

  return (
    <group>
      {meshes.map((m) => (
        <primitive key={m.uuid} object={m} />
      ))}
    </group>
  )
}
