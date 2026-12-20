import { useFrame } from '@react-three/fiber'
import { useEffect, useLayoutEffect, useMemo } from 'react'
import * as THREE from 'three'
import { GRID } from '../lib/buildings'
import { cellToWorld, hash01, key, parseKey } from '../lib/grid'
import { useStore } from '../store/useStore'
import { PAL } from './palette'
import { streetTime, useStreetKit } from './streetKit'

const FRONDS = 7
const MAX_PALMS = 700
const MAX_SHRUBS = 600
const MAX_LAMPS = 400
const MAX_BENCHES = 200

interface Palm {
  x: number
  z: number
  h: number
  lean: number
  leanDir: number
  seed: number
}

const wind = { value: 0 }
const tmp = new THREE.Object3D()
const q = new THREE.Quaternion()
const color = new THREE.Color()

/**
 * Palms lining roads and dotting green zones, plus round shrubs. Fully instanced.
 * With the street kit loaded the palms are real models (mostly date palms, some fan palms), street lights stand on the
 * road edges between the palms and benches sit in the parks; until then procedural palms stand in.
 */
export function Palms() {
  const layout = useStore((s) => s.layout)
  const gridSize = layout.gridSize ?? GRID
  const real = useStore((s) => s.site !== null)

  const { trunk, fronds, shrubs } = useMemo(() => {
    const trunkGeo = new THREE.CylinderGeometry(0.035, 0.06, 1, 5, 3)
    trunkGeo.translate(0, 0.5, 0)
    // slight curve so trunks don't look like poles
    const p = trunkGeo.attributes.position
    for (let i = 0; i < p.count; i++) {
      const y = p.getY(i)
      p.setX(i, p.getX(i) + y * y * 0.12)
    }
    trunkGeo.computeVertexNormals()

    const frondGeo = new THREE.ConeGeometry(0.09, 0.5, 4, 1)
    frondGeo.rotateZ(-Math.PI / 2) // point along +x
    frondGeo.translate(0.25, 0, 0)
    frondGeo.scale(1, 0.22, 1)

    const shrubGeo = new THREE.IcosahedronGeometry(0.16, 0)
    shrubGeo.scale(1, 0.8, 1)

    const mat = (c: string) => new THREE.MeshStandardMaterial({ color: c, flatShading: true, roughness: 0.9 })
    const trunk = new THREE.InstancedMesh(trunkGeo, mat(PAL.trunk), MAX_PALMS)
    // fronds sway in the breeze: tips move more than the base, each palm out of phase
    const frondMat = mat('#ffffff')
    frondMat.onBeforeCompile = (shader) => {
      shader.uniforms.uTime = wind
      shader.vertexShader = shader.vertexShader
        .replace('#include <common>', '#include <common>\nuniform float uTime;')
        .replace(
          '#include <begin_vertex>',
          `#include <begin_vertex>
          float phase = instanceMatrix[3].x * 1.7 + instanceMatrix[3].z * 2.3;
          float tip = clamp(position.x / 0.5, 0.0, 1.0);
          transformed.y += sin(uTime * 2.2 + phase) * 0.035 * tip * tip;
          transformed.z += sin(uTime * 1.6 + phase * 1.3) * 0.02 * tip;`,
        )
    }
    const fronds = new THREE.InstancedMesh(frondGeo, frondMat, MAX_PALMS * FRONDS)
    const shrubs = new THREE.InstancedMesh(shrubGeo, mat('#ffffff'), MAX_SHRUBS)
    for (const m of [trunk, fronds, shrubs]) {
      m.castShadow = true
      m.receiveShadow = true
      m.frustumCulled = false
      m.count = 0
    }
    return { trunk, fronds, shrubs }
  }, [])

  const kit = useStreetKit()
  const real3d = useMemo(() => {
    if (!kit) return null
    const mk = (p: { geometry: THREE.BufferGeometry; material: THREE.Material }, max: number, shadow: boolean) => {
      const m = new THREE.InstancedMesh(p.geometry, p.material, max)
      m.castShadow = shadow
      m.receiveShadow = true
      m.frustumCulled = false
      m.count = 0
      return m
    }
    return {
      date: mk(kit.palms.date, MAX_PALMS, true),
      fan: mk(kit.palms.fan, MAX_PALMS, true),
      lamp: mk(kit.lamp, MAX_LAMPS, true),
      bench: mk(kit.bench, MAX_BENCHES, false),
    }
  }, [kit])
  useEffect(() => () => Object.values(real3d ?? {}).forEach((m) => m.dispose()), [real3d])

  useFrame(({ clock }, dt) => {
    wind.value += Math.min(dt, 0.05)
    streetTime.value = clock.elapsedTime
  })

  useLayoutEffect(() => {
    const roads = new Set(layout.roads)
    const palms: Palm[] = []
    const bushes: [number, number, number, number][] = []
    const lamps: [number, number, number][] = []
    const benches: [number, number, number][] = []
    const add = (x: number, z: number, seed: string, scale = 1) => {
      const r = hash01(seed + 'h')
      palms.push({
        x,
        z,
        h: (0.62 + r * 0.38) * scale,
        lean: 0.05 + hash01(seed + 'l') * 0.16,
        leanDir: hash01(seed + 'd') * Math.PI * 2,
        seed: hash01(seed + 's'),
      })
    }

    // Boulevard palms: along road edges that face open land.
    for (const k of layout.roads) {
      const [x, z] = parseKey(k)
      const [wx, wz] = cellToWorld(x, z, gridSize)
      const sides: [number, number][] = [
        [1, 0],
        [-1, 0],
        [0, 1],
        [0, -1],
      ]
      for (const [dx, dz] of sides) {
        const nk = key(x + dx, z + dz)
        if (roads.has(nk)) continue
        const along = dx !== 0 ? z : x
        if ((along + (dx + dz > 0 ? 0 : 1)) % 2 !== 0) {
          // between the palms: a street light every other gap, its arm over the road
          if ((along >> 1) % 2 === 0) lamps.push([wx + dx * 0.4, wz + dz * 0.4, Math.atan2(-dx, -dz)])
          continue
        }
        if (hash01(k + nk) > 0.6) continue
        add(wx + dx * 0.43, wz + dz * 0.43, k + nk)
      }
    }

    // Green zones: a mix of palms and shrubs, avoiding road-edge doubles.
    for (const k of layout.greens) {
      const [x, z] = parseKey(k)
      const [wx, wz] = cellToWorld(x, z, gridSize)
      const r = hash01(k)
      const ox = (hash01(k + 'x') - 0.5) * 0.5
      const oz = (hash01(k + 'z') - 0.5) * 0.5
      if (r < 0.14) add(wx + ox, wz + oz, k, 1.05)
      if (r > 0.9) benches.push([wx - ox, wz - oz, hash01(k + 'r') * Math.PI * 2])
      const nb = Math.floor(hash01(k + 'n') * 3)
      for (let i = 0; i < nb; i++) {
        const sx = (hash01(k + 'bx' + i) - 0.5) * 0.8
        const sz = (hash01(k + 'bz' + i) - 0.5) * 0.8
        bushes.push([wx + sx, wz + sz, 0.6 + hash01(k + 'bs' + i) * 0.7, hash01(k + 'bc' + i)])
      }
    }

    // Waterfront promenade palms (fictional demo site only).
    for (let i = -14; i <= 14 && !real; i++) {
      const s = `promenade${i}`
      add(i * 1.5 + (hash01(s) - 0.5) * 0.4, GRID / 2 + 1.25, s, 1.15)
    }

    // A few desert palms around the plot so it doesn't float in sand.
    for (let i = 0; i < 14 && !real; i++) {
      const s = `desert${i}`
      const ang = hash01(s) * Math.PI * 2
      const rad = gridSize / 2 + 2.5 + hash01(s + 'r') * 9
      const x = Math.cos(ang) * rad
      const z = Math.sin(ang) * rad
      if (z > gridSize / 2 + 0.5) continue
      add(x, z, s, 1 + hash01(s + 'k') * 0.3)
    }

    const frondA = new THREE.Color(PAL.leaf)
    const frondB = new THREE.Color(PAL.leafDeep)
    const n = Math.min(palms.length, MAX_PALMS)
    let f = 0
    for (let i = 0; i < n; i++) {
      const p = palms[i]
      tmp.position.set(p.x, 0.04, p.z)
      tmp.rotation.set(0, p.leanDir, p.lean)
      tmp.scale.set(1, p.h, 1)
      tmp.updateMatrix()
      trunk.setMatrixAt(i, tmp.matrix)
      // top of the (curved, leaning) trunk
      const top = new THREE.Vector3(0.12, p.h, 0).applyEuler(new THREE.Euler(0, p.leanDir, p.lean))
      top.x += p.x
      top.y += 0.04
      top.z += p.z
      for (let j = 0; j < FRONDS; j++) {
        const yaw = (j / FRONDS) * Math.PI * 2 + p.seed * 6
        const droop = -0.25 - ((j + Math.floor(p.seed * 10)) % 3) * 0.17
        tmp.position.copy(top)
        q.setFromEuler(new THREE.Euler(0, yaw, droop, 'YXZ'))
        tmp.quaternion.copy(q)
        const s = 0.85 + ((j * 37 + p.seed * 100) % 10) * 0.03
        tmp.scale.set(s * Math.min(p.h, 1.2), 1, s)
        tmp.updateMatrix()
        fronds.setMatrixAt(f, tmp.matrix)
        fronds.setColorAt(f, color.copy(frondA).lerp(frondB, ((j + p.seed * 7) % 3) / 3))
        f++
      }
    }
    trunk.count = n
    fronds.count = f
    tmp.quaternion.identity()

    if (real3d) {
      // real models replace the procedural palms
      trunk.count = 0
      fronds.count = 0
      let nd = 0
      let nf = 0
      for (let i = 0; i < n; i++) {
        const p = palms[i]
        tmp.position.set(p.x, 0.04, p.z)
        tmp.rotation.set(0, p.seed * Math.PI * 2, p.lean * 0.4)
        const fan = hash01(p.seed + 'fan') < 0.3
        const s = p.h * (fan ? 1.05 : 0.95)
        tmp.scale.set(s, s, s)
        tmp.updateMatrix()
        if (fan) real3d.fan.setMatrixAt(nf++, tmp.matrix)
        else real3d.date.setMatrixAt(nd++, tmp.matrix)
      }
      real3d.date.count = nd
      real3d.fan.count = nf
      const place = (m: THREE.InstancedMesh, list: [number, number, number][], y: number) => {
        const c = Math.min(list.length, m.instanceMatrix.count)
        for (let i = 0; i < c; i++) {
          tmp.position.set(list[i][0], y, list[i][1])
          tmp.rotation.set(0, list[i][2], 0)
          tmp.scale.setScalar(1)
          tmp.updateMatrix()
          m.setMatrixAt(i, tmp.matrix)
        }
        m.count = c
      }
      place(real3d.lamp, lamps, 0.04)
      place(real3d.bench, benches, 0.06)
      for (const m of Object.values(real3d)) m.instanceMatrix.needsUpdate = true
      tmp.rotation.set(0, 0, 0)
    }

    const shrubA = new THREE.Color(PAL.leaf)
    const shrubB = new THREE.Color(PAL.grassDeep)
    const nb = Math.min(bushes.length, MAX_SHRUBS)
    for (let i = 0; i < nb; i++) {
      const [x, z, s, c] = bushes[i]
      tmp.position.set(x, 0.08 + 0.1 * s, z)
      tmp.rotation.set(0, c * 6, 0)
      tmp.scale.setScalar(s)
      tmp.updateMatrix()
      shrubs.setMatrixAt(i, tmp.matrix)
      shrubs.setColorAt(i, color.copy(shrubA).lerp(shrubB, c))
    }
    shrubs.count = nb
    for (const m of [trunk, fronds, shrubs]) {
      m.instanceMatrix.needsUpdate = true
      if (m.instanceColor) m.instanceColor.needsUpdate = true
    }
  }, [layout, real, trunk, fronds, shrubs, real3d])

  return (
    <group>
      <primitive object={trunk} />
      <primitive object={fronds} />
      <primitive object={shrubs} />
      {real3d && Object.values(real3d).map((m) => <primitive key={m.uuid} object={m} />)}
    </group>
  )
}
