import { useFrame } from '@react-three/fiber'
import { useRef } from 'react'
import * as THREE from 'three'
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js'

const yellow = new THREE.MeshStandardMaterial({ color: '#e8b52f', roughness: 0.5, metalness: 0.2 })
const dark = new THREE.MeshStandardMaterial({ color: '#33383d', roughness: 0.6 })
const cable = new THREE.MeshBasicMaterial({ color: '#222' })

const H = 4.7
const box = (w: number, h: number, d: number, x: number, y: number, z: number, rz = 0) => {
  const g = new THREE.BoxGeometry(w, h, d)
  if (rz) g.rotateZ(rz)
  return g.translate(x, y, z)
}

/** Static parts merged once: the whole crane draws in six calls instead of thirty. */
const geo = (() => {
  const chords = [
    [-0.05, -0.05],
    [0.05, -0.05],
    [-0.05, 0.05],
    [0.05, 0.05],
  ].map(([x, z]) => box(0.018, H, 0.018, x, H / 2, z))
  const braces = Array.from({ length: 16 }, (_, i) => box(0.13, 0.012, 0.11, 0, 0.15 + i * 0.29, 0, i % 2 ? 0.95 : -0.95))
  const mast = mergeGeometries([...chords, ...braces])!
  const jibYellow = mergeGeometries([box(0.16, 0.12, 0.16, 0, 0.06, 0), box(2.3, 0.07, 0.09, 0.95, 0.14, 0), box(0.8, 0.06, 0.12, -0.45, 0.14, 0), box(0.03, 0.5, 0.03, 0, 0.4, 0)])!
  const jibDark = mergeGeometries([box(0.1, 0.09, 0.08, 0.08, 0.06, 0.1), box(0.24, 0.14, 0.16, -0.72, 0.06, 0)])!
  return { mast, jibYellow, jibDark, line: new THREE.BoxGeometry(0.006, 1, 0.006), hookBlock: new THREE.BoxGeometry(0.05, 0.05, 0.05), load: box(0.22, 0.04, 0.12, 0, -0.09, 0) }
})()

/** Tower crane for buildings under construction: the jib slews slowly and the hook goes up and down. */
export function Crane({ seed = 0 }: { seed?: number }) {
  const jib = useRef<THREE.Group>(null)
  const hook = useRef<THREE.Group>(null)
  const line = useRef<THREE.Mesh>(null)
  useFrame(({ clock }) => {
    const t = clock.elapsedTime * 0.25 + seed * 10
    if (jib.current) jib.current.rotation.y = Math.sin(t) * 1.3 + seed
    const drop = 1.6 + Math.sin(t * 1.7) * 1.2
    if (hook.current) hook.current.position.y = -drop
    if (line.current) {
      line.current.scale.y = drop
      line.current.position.y = -drop / 2
    }
  })
  return (
    <group position={[0.74, 0, -0.74]}>
      <mesh geometry={geo.mast} material={yellow} castShadow />
      <group ref={jib} position={[0, H, 0]}>
        <mesh geometry={geo.jibYellow} material={yellow} />
        <mesh geometry={geo.jibDark} material={dark} />
        <group position={[1.35, 0.1, 0]}>
          <mesh ref={line} geometry={geo.line} material={cable} />
          <group ref={hook}>
            <mesh geometry={geo.hookBlock} material={dark} />
            <mesh geometry={geo.load} material={yellow} />
          </group>
        </group>
      </group>
    </group>
  )
}
