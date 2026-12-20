import { useLayoutEffect, useMemo } from 'react'
import * as THREE from 'three'
import { GRID, MAX_GRID_SIZE } from '../lib/buildings'
import { cellToWorld, hash01, key, parseKey } from '../lib/grid'
import { useStore } from '../store/useStore'
import { PAL } from './palette'
import { useLook } from './look'
import { setMap, surfaceTextures, tiled } from './textures'

const CAP = MAX_GRID_SIZE * MAX_GRID_SIZE
const DIRS: [number, number][] = [
  [1, 0],
  [-1, 0],
  [0, 1],
  [0, -1],
]
const tmp = new THREE.Object3D()
const tmpColor = new THREE.Color()

function useInstanced(geo: THREE.BufferGeometry, color: string, cap: number, opts: { cast?: boolean } = {}) {
  return useMemo(() => {
    const mat = new THREE.MeshStandardMaterial({ color, roughness: 0.95, flatShading: true })
    const mesh = new THREE.InstancedMesh(geo, mat, cap)
    mesh.count = 0
    mesh.receiveShadow = true
    mesh.castShadow = !!opts.cast
    mesh.frustumCulled = false
    return mesh
  }, [geo, color, cap, opts.cast])
}

/** Roads with sidewalks, connected asphalt and dashed center lines. */
export function Roads() {
  const roads = useStore((s) => s.layout.roads)
  const size = useStore((s) => s.layout.gridSize ?? GRID)
  const geos = useMemo(
    () => ({
      walk: new THREE.BoxGeometry(1, 0.05, 1),
      core: new THREE.BoxGeometry(0.74, 0.03, 0.74),
      arm: new THREE.BoxGeometry(0.74, 0.03, 0.14),
      dash: new THREE.BoxGeometry(0.05, 0.005, 0.22),
    }),
    [],
  )
  const walk = useInstanced(geos.walk, PAL.sidewalk, CAP)
  const core = useInstanced(geos.core, PAL.asphalt, CAP)
  const arms = useInstanced(geos.arm, PAL.asphalt, CAP * 4)
  const dashes = useInstanced(geos.dash, PAL.marking, CAP * 4)
  const look = useLook()
  const tex = useMemo(() => {
    const t = surfaceTextures()
    return { asphalt: tiled(t.asphalt, 1), pavers: tiled(t.pavers, 1) }
  }, [])
  setMap(walk.material as THREE.MeshStandardMaterial, look.realistic ? tex.pavers : null, look.sidewalk)
  setMap(core.material as THREE.MeshStandardMaterial, look.realistic ? tex.asphalt : null, look.asphalt)
  setMap(arms.material as THREE.MeshStandardMaterial, look.realistic ? tex.asphalt : null, look.asphalt)

  useLayoutEffect(() => {
    const set = new Set(roads)
    let a = 0
    let d = 0
    roads.forEach((k, i) => {
      const [x, z] = parseKey(k)
      const [wx, wz] = cellToWorld(x, z, size)
      tmp.rotation.set(0, 0, 0)
      tmp.scale.set(1, 1, 1)
      tmp.position.set(wx, 0.025, wz)
      tmp.updateMatrix()
      walk.setMatrixAt(i, tmp.matrix)
      tmp.position.set(wx, 0.065, wz)
      tmp.updateMatrix()
      core.setMatrixAt(i, tmp.matrix)
      let links = 0
      for (const [dx, dz] of DIRS) {
        if (!set.has(key(x + dx, z + dz))) continue
        links++
        const horizontal = dx !== 0
        tmp.rotation.set(0, horizontal ? Math.PI / 2 : 0, 0)
        tmp.position.set(wx + dx * 0.435, 0.065, wz + dz * 0.435)
        tmp.updateMatrix()
        arms.setMatrixAt(a++, tmp.matrix)
        tmp.position.set(wx + dx * 0.3, 0.081, wz + dz * 0.3)
        tmp.updateMatrix()
        dashes.setMatrixAt(d++, tmp.matrix)
      }
      if (links === 0) {
        // lone tile: show a short dash so it still reads as road
        tmp.rotation.set(0, 0, 0)
        tmp.position.set(wx, 0.081, wz)
        tmp.updateMatrix()
        dashes.setMatrixAt(d++, tmp.matrix)
      }
    })
    walk.count = roads.length
    core.count = roads.length
    arms.count = a
    dashes.count = d
    for (const m of [walk, core, arms, dashes]) m.instanceMatrix.needsUpdate = true
  }, [roads, size, walk, core, arms, dashes])

  return (
    <group>
      <primitive object={walk} />
      <primitive object={core} />
      <primitive object={arms} />
      <primitive object={dashes} />
    </group>
  )
}

/** Grass tiles with subtle per-tile tint variation. */
export function Greens() {
  const greens = useStore((s) => s.layout.greens)
  const size = useStore((s) => s.layout.gridSize ?? GRID)
  const geo = useMemo(() => new THREE.BoxGeometry(1, 0.06, 1), [])
  const mesh = useInstanced(geo, '#ffffff', CAP)
  const look = useLook()
  const grassTex = useMemo(() => tiled(surfaceTextures().grass, 1), [])
  useLayoutEffect(() => {
    setMap(mesh.material as THREE.MeshStandardMaterial, look.realistic ? grassTex : null, '#ffffff')
    const base = new THREE.Color(look.grass)
    const deep = new THREE.Color(look.grassDeep)
    greens.forEach((k, i) => {
      const [x, z] = parseKey(k)
      const [wx, wz] = cellToWorld(x, z, size)
      tmp.rotation.set(0, 0, 0)
      tmp.scale.set(1, 1, 1)
      tmp.position.set(wx, 0.03, wz)
      tmp.updateMatrix()
      mesh.setMatrixAt(i, tmp.matrix)
      mesh.setColorAt(i, tmpColor.copy(base).lerp(deep, hash01(k) * 0.45))
    })
    mesh.count = greens.length
    mesh.instanceMatrix.needsUpdate = true
    if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true
  }, [greens, mesh, look, grassTex, size])
  return <primitive object={mesh} />
}
