import { useFrame, useThree } from '@react-three/fiber'
import { useEffect, useMemo, useRef } from 'react'
import * as THREE from 'three'
import { GRID } from '../lib/buildings'
import { buildingCenter } from '../lib/grid'
import { useStore } from '../store/useStore'

/**
 * Dev-only closing shot of the promo video (`?finale=1`): a giant Saudi flag at the
 * centre of the roundabout and a dark-green luxury SUV circling it, the driver leaning
 * out of the window with a hand flag. The SUV is generic (no maker's badge or name).
 *
 * Proportions follow the Jeddah Flagpole (pole ~171 m, flag 49.5 x 33 m, 3:2) scaled to
 * the island: 1 unit = 10 m. The flag's shahada must read correctly from both sides, so
 * the back face uses a mirrored texture.
 */

const RING_R = 0.98
const OMEGA = 0.16 // rad/s, counter-clockwise (decreasing angle, as in Traffic)
const POLE_H = 4.6
const POLE_OFFSET = new THREE.Vector2(-0.3, -0.22) // beside the island palm
const FLAG_W = 1.65
const FLAG_H = FLAG_W / 1.5
/** The face cutout is served by the local video helper (docs/video), never shipped in public/. */
const FACE_URL = 'http://127.0.0.1:8765/face.png'

/** Ring angle at t = 0; the video script moves it so the car is in place for the closing camera. */
let phase = 1.2
export function carAngle(t: number) {
  return phase - t * OMEGA
}

/** Rasterised once from the public-domain SVG; front and mirrored back textures. */
function flagTextures(): [THREE.CanvasTexture, THREE.CanvasTexture] {
  const c = document.createElement('canvas')
  c.width = 1200
  c.height = 800
  const g = c.getContext('2d')!
  g.fillStyle = '#005430'
  g.fillRect(0, 0, c.width, c.height)
  const front = new THREE.CanvasTexture(c)
  const back = new THREE.CanvasTexture(c)
  back.wrapS = THREE.RepeatWrapping
  back.repeat.x = -1
  for (const t of [front, back]) {
    t.colorSpace = THREE.SRGBColorSpace
    t.anisotropy = 8
  }
  const img = new Image()
  img.onload = () => {
    g.drawImage(img, 0, 0, c.width, c.height)
    front.needsUpdate = back.needsUpdate = true
  }
  img.src = `${import.meta.env.BASE_URL}textures/flag-sa.svg`
  return [front, back]
}

/** A waving cloth: the hoist edge (x = 0) is fixed to the pole. */
function Cloth({ w, h, seg = [36, 22], speed = 1, amp = 1, textures }: { w: number; h: number; seg?: [number, number]; speed?: number; amp?: number; textures: [THREE.Texture, THREE.Texture] }) {
  const geo = useMemo(() => {
    const g = new THREE.PlaneGeometry(w, h, seg[0], seg[1])
    g.translate(w / 2, -h / 2, 0)
    return g
  }, [w, h, seg])
  const base = useMemo(() => Float32Array.from(geo.attributes.position.array as Float32Array), [geo])
  useEffect(() => () => geo.dispose(), [geo])
  useFrame(({ clock }) => {
    const t = clock.elapsedTime * speed
    const p = geo.attributes.position as THREE.BufferAttribute
    for (let i = 0; i < p.count; i++) {
      const x = base[i * 3]
      const y = base[i * 3 + 1]
      const u = x / w
      const k = u * (0.35 + 0.65 * u) * amp
      const z = (Math.sin(u * 7.5 - t * 4.2 + y * 1.3 / h) * 0.09 + Math.sin(u * 13 - t * 6.1) * 0.03) * w * k
      // the fly end sags a little and pulls toward the hoist as the cloth folds
      p.setXYZ(i, x - Math.abs(z) * 0.25 * u, y - u * u * h * 0.06, z)
    }
    p.needsUpdate = true
    geo.computeVertexNormals()
  })
  return (
    <group>
      <mesh geometry={geo} castShadow>
        <meshStandardMaterial map={textures[0]} side={THREE.FrontSide} roughness={0.8} />
      </mesh>
      <mesh geometry={geo}>
        <meshStandardMaterial map={textures[1]} side={THREE.BackSide} roughness={0.8} />
      </mesh>
    </group>
  )
}

function Flagpole({ textures }: { textures: [THREE.Texture, THREE.Texture] }) {
  return (
    <group position={[POLE_OFFSET.x, 0.18, POLE_OFFSET.y]}>
      {/* plinth */}
      <mesh position={[0, 0.03, 0]} castShadow receiveShadow>
        <cylinderGeometry args={[0.2, 0.24, 0.06, 32]} />
        <meshStandardMaterial color="#e9e2d2" roughness={0.7} />
      </mesh>
      <mesh position={[0, POLE_H / 2 + 0.06, 0]} castShadow>
        <cylinderGeometry args={[0.032, 0.07, POLE_H, 24]} />
        <meshStandardMaterial color="#d9dde2" metalness={0.85} roughness={0.28} />
      </mesh>
      <mesh position={[0, POLE_H + 0.1, 0]}>
        <sphereGeometry args={[0.055, 20, 14]} />
        <meshStandardMaterial color="#d4a63a" metalness={1} roughness={0.25} />
      </mesh>
      {/* turned to face the closing camera, outside the ring at about angle 0.45 */}
      <group position={[0.03, POLE_H - 0.02, 0]} rotation={[0, 0.8, 0]}>
        <Cloth w={FLAG_W} h={FLAG_H} textures={textures} speed={0.8} />
      </group>
    </group>
  )
}

const M = {
  paint: new THREE.MeshPhysicalMaterial({ color: '#173c2c', metalness: 0.6, roughness: 0.32, clearcoat: 1, clearcoatRoughness: 0.08 }),
  trim: new THREE.MeshStandardMaterial({ color: '#b9bec3', metalness: 0.9, roughness: 0.3 }),
  black: new THREE.MeshStandardMaterial({ color: '#0b0d0f', metalness: 0.4, roughness: 0.25 }),
  glass: new THREE.MeshPhysicalMaterial({ color: '#0d1418', metalness: 0.2, roughness: 0.05, clearcoat: 1 }),
  tyre: new THREE.MeshStandardMaterial({ color: '#141414', roughness: 0.9 }),
  rim: new THREE.MeshStandardMaterial({ color: '#8e959c', metalness: 0.9, roughness: 0.3 }),
  lamp: new THREE.MeshStandardMaterial({ color: '#ffffff', emissive: '#fff4e0', emissiveIntensity: 2 }),
  tail: new THREE.MeshStandardMaterial({ color: '#5a0d0d', emissive: '#ff2a1a', emissiveIntensity: 1.2 }),
  thobe: new THREE.MeshStandardMaterial({ color: '#f4f2ec', roughness: 0.85 }),
  skin: new THREE.MeshStandardMaterial({ color: '#b07a55', roughness: 0.7 }),
  stick: new THREE.MeshStandardMaterial({ color: '#e7e2d6', roughness: 0.6 }),
}

const box = (sx: number, sy: number, sz: number) => new THREE.BoxGeometry(sx, sy, sz)

/** Car local frame: +X forward, +Y up, -Z is the driver's (left) side. Length ~4.9 m. */
function Suv({ textures, face }: { textures: [THREE.Texture, THREE.Texture]; face: THREE.Texture }) {
  const head = useRef<THREE.Mesh>(null)
  const { camera } = useThree()
  const wheels = useRef<THREE.Group>(null)
  useFrame(({ clock }) => {
    // billboard the face toward the camera, around the vertical axis only
    if (head.current) {
      const p = head.current.getWorldPosition(new THREE.Vector3())
      const parentQ = head.current.parent!.getWorldQuaternion(new THREE.Quaternion())
      const yaw = Math.atan2(camera.position.x - p.x, camera.position.z - p.z)
      head.current.quaternion.copy(parentQ.invert()).multiply(new THREE.Quaternion().setFromEuler(new THREE.Euler(0, yaw, 0)))
    }
    wheels.current?.children.forEach((w) => (w.rotation.z = -clock.elapsedTime * OMEGA * RING_R / 0.037))
  })
  const L = 0.49
  const W = 0.2
  return (
    <group>
      {/* lower body with silver sill */}
      <mesh geometry={box(L, 0.075, W)} material={M.paint} position={[0, 0.07, 0]} castShadow />
      <mesh geometry={box(L * 0.98, 0.016, W + 0.004)} material={M.trim} position={[0, 0.036, 0]} />
      {/* clamshell bonnet and waist */}
      <mesh geometry={box(L * 0.97, 0.03, W * 0.98)} material={M.paint} position={[0.003, 0.12, 0]} castShadow />
      {/* glasshouse, black pillars and floating roof */}
      <mesh geometry={box(L * 0.56, 0.055, W * 0.9)} material={M.glass} position={[-0.035, 0.162, 0]} />
      <mesh geometry={box(L * 0.6, 0.012, W * 0.92)} material={M.black} position={[-0.035, 0.195, 0]} castShadow />
      <mesh geometry={box(0.012, 0.056, W * 0.91)} material={M.paint} position={[-0.17, 0.162, 0]} />
      {/* lamps */}
      <mesh geometry={box(0.004, 0.012, 0.05)} material={M.lamp} position={[L / 2 + 0.001, 0.115, 0.065]} />
      <mesh geometry={box(0.004, 0.012, 0.05)} material={M.lamp} position={[L / 2 + 0.001, 0.115, -0.065]} />
      <mesh geometry={box(0.004, 0.014, 0.05)} material={M.tail} position={[-L / 2 - 0.001, 0.115, 0.07]} />
      <mesh geometry={box(0.004, 0.014, 0.05)} material={M.tail} position={[-L / 2 - 0.001, 0.115, -0.07]} />
      <group ref={wheels}>
        {[[0.15, 1], [0.15, -1], [-0.15, 1], [-0.15, -1]].map(([x, s], i) => (
          <group key={i} position={[x, 0.037, (s * W) / 2]}>
            <mesh rotation={[Math.PI / 2, 0, 0]} material={M.tyre}>
              <cylinderGeometry args={[0.037, 0.037, 0.026, 20]} />
            </mesh>
            <mesh rotation={[Math.PI / 2, 0, 0]} position={[0, 0, s * 0.014]} material={M.rim}>
              <cylinderGeometry args={[0.025, 0.025, 0.004, 10]} />
            </mesh>
          </group>
        ))}
      </group>
      {/* driver leaning out of the left window */}
      <group position={[0.02, 0.17, -W / 2 + 0.01]} scale={1.45}>
        <mesh material={M.thobe} position={[0, 0.012, -0.012]} rotation={[0.35, 0, 0]}>
          <capsuleGeometry args={[0.022, 0.03, 4, 10]} />
        </mesh>
        <mesh ref={head} position={[0, 0.062, -0.028]}>
          <planeGeometry args={[0.066, 0.082]} />
          <meshBasicMaterial map={face} transparent alphaTest={0.05} toneMapped={false} side={THREE.DoubleSide} />
        </mesh>
        {/* raised arm holding a small flag on a stick */}
        <group position={[0.022, 0.03, -0.03]} rotation={[-0.5, 0, 0.25]}>
          <mesh material={M.thobe} position={[0, 0.035, 0]}>
            <capsuleGeometry args={[0.008, 0.06, 4, 8]} />
          </mesh>
          <mesh material={M.skin} position={[0, 0.075, 0]}>
            <sphereGeometry args={[0.009, 10, 8]} />
          </mesh>
          <mesh material={M.stick} position={[0, 0.11, 0]}>
            <cylinderGeometry args={[0.0018, 0.0018, 0.1, 6]} />
          </mesh>
          <group position={[0, 0.16, 0]} rotation={[0, Math.PI, 0]}>
            <Cloth w={0.09} h={0.06} seg={[14, 8]} speed={2.2} amp={1.4} textures={textures} />
          </group>
        </group>
      </group>
    </group>
  )
}

export function Finale() {
  const buildings = useStore((s) => s.layout.buildings)
  const gridSize = useStore((s) => s.layout.gridSize ?? GRID)
  const ring = buildings.find((b) => b.type === 'roundabout')
  const center = ring ? buildingCenter(ring, gridSize) : null
  const textures = useMemo(flagTextures, [])
  const face = useMemo(() => {
    const t = new THREE.TextureLoader().load(FACE_URL)
    t.colorSpace = THREE.SRGBColorSpace
    return t
  }, [])
  const car = useRef<THREE.Group>(null)

  useEffect(() => {
    if (!center) return
    Object.assign(window, {
      __finale: {
        center,
        setPhase(p: number) {
          phase = p
        },
        carAt(t: number) {
          const a = carAngle(t)
          return { x: center[0] + Math.cos(a) * RING_R, z: center[1] + Math.sin(a) * RING_R, heading: Math.PI / 2 - a, angle: a }
        },
        pole: [center[0] + POLE_OFFSET.x, center[1] + POLE_OFFSET.y, POLE_H],
      },
    })
  }, [center])

  useFrame(({ clock }) => {
    if (!car.current || !center) return
    const a = carAngle(clock.elapsedTime)
    car.current.position.set(center[0] + Math.cos(a) * RING_R, 0.085, center[1] + Math.sin(a) * RING_R)
    // local +X along the direction of travel (sin a, -cos a)
    car.current.rotation.y = Math.PI / 2 - a
  })

  if (!center) return null
  return (
    <>
      <group position={[center[0], 0, center[1]]}>
        <Flagpole textures={textures} />
      </group>
      <group ref={car}>
        <Suv textures={textures} face={face} />
      </group>
    </>
  )
}
