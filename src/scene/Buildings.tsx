import { useFrame, type ThreeEvent } from '@react-three/fiber'
import { lazy, Suspense, useMemo, useRef } from 'react'
import * as THREE from 'three'
import { branding } from '../config/branding'
import { BUILDINGS, GRID } from '../lib/buildings'
import { buildingCenter, hash01 } from '../lib/grid'
import type { Building as B } from '../lib/types'
import { useStore } from '../store/useStore'
import { buildingGeometry, buildingMaterials, VARIANTS } from './models'
import { DETAILED_VARIANTS, detailedModel } from './detailed'
import { useLook } from './look'
import { Crane } from './Crane'
import { ExhibitorModel, ModelBoundary } from './ExhibitorModel'
import { runtime } from '../exhibitor/runtime'
import type { ModelRef } from '../exhibitor/pack'
import { useMptModel } from '../mpt/loader'

/** The exhibitor's model for this building: one placed on it, else one for its whole type. */
export function modelFor(models: ModelRef[], b: B): ModelRef | undefined {
  return models.find((m) => m.target.kind === 'building' && (m.target.id === b.id || m.target.name === b.name)) ?? models.find((m) => m.target.kind === 'type' && m.target.type === b.type)
}

/**
 * Hand-modelled hero buildings shipped with the app (authored in Blender, see assets-src/).
 * Shown in place of the procedural model; the procedural one stays as the loading/error fallback.
 * Served as MPT3D (public/models/mpt, made by `npm run models:mpt`); the Draco GLB is the fallback.
 */
const builtinModel = (type: B['type'], file: string) => ({
  url: `${import.meta.env.BASE_URL}models/mpt/${file.replace(/\.glb$/, '.mpt')}`,
  glb: `${import.meta.env.BASE_URL}models/${file}`,
  ref: { asset: `builtin:${file}`, target: { kind: 'type', type }, fit: 'plot', scale: 1, rot: 0, y: 0 } satisfies ModelRef,
})
const BUILTIN_MODELS: Partial<Record<B['type'], { url: string; glb: string; ref: ModelRef }>> = {
  najdi: builtinModel('najdi', 'najdi-villa.glb'),
  villa: builtinModel('villa', 'salmani-villas.glb'),
  townhouse: builtinModel('townhouse', 'townhouses.glb'),
  souq: builtinModel('souq', 'souq.glb'),
  office: builtinModel('office', 'office-tower.glb'),
  gate: builtinModel('gate', 'compound-gate.glb'),
  clubhouse: builtinModel('clubhouse', 'clubhouse.glb'),
  clinic: builtinModel('clinic', 'clinic.glb'),
  hotel: builtinModel('hotel', 'heritage-hotel.glb'),
  sales: builtinModel('sales', 'sales-pavilion.glb'),
  expo: builtinModel('expo', 'exhibition-centre.glb'),
}
for (const m of Object.values(BUILTIN_MODELS)) useMptModel.preload(m.url)

// The building explorer (floors, homes, plans) loads the first time someone opens a building.
const BuildingExplorer = lazy(() => import('./explore/BuildingExplorer'))

const POP = 0.7
const easeOutBack = (t: number, s = 1.9) => 1 + (s + 1) * Math.pow(t - 1, 3) + s * Math.pow(t - 1, 2)

export const variantOf = (b: Pick<B, 'id' | 'type'>) => Math.floor(hash01(b.id) * VARIANTS[b.type])

export const deleteMaterial = new THREE.MeshStandardMaterial({
  color: '#ff5a4f',
  transparent: true,
  opacity: 0.55,
  depthWrite: false,
  emissive: '#ff3b30',
  emissiveIntensity: 0.35,
})

/** Glass shell of a building while its floors and homes are shown inside it. */
export const ghostMaterial = new THREE.MeshStandardMaterial({ color: '#e4eef3', transparent: true, opacity: 0.24, depthWrite: false, roughness: 0.15, metalness: 0.1 })

export const moveMaterial = new THREE.MeshStandardMaterial({
  color: '#3d9bff',
  transparent: true,
  opacity: 0.6,
  depthWrite: false,
  emissive: '#3d9bff',
  emissiveIntensity: 0.4,
})

function SelectionRing({ w, d }: { w: number; d: number }) {
  const ref = useRef<THREE.Mesh>(null)
  const r = Math.max(w, d) * 0.78
  const mat = useMemo(
    () => new THREE.MeshBasicMaterial({ color: branding.brandColor, transparent: true, depthWrite: false, toneMapped: false }),
    [],
  )
  useFrame(({ clock }) => {
    const m = ref.current
    if (!m) return
    const t = (clock.elapsedTime * 0.6) % 1
    m.scale.setScalar(0.85 + t * 0.5)
    mat.opacity = 0.75 * (1 - t)
  })
  return (
    <group position={[0, 0.1, 0]} rotation-x={-Math.PI / 2}>
      <mesh ref={ref} material={mat}>
        <ringGeometry args={[r * 0.88, r, 48]} />
      </mesh>
      <mesh>
        <ringGeometry args={[r * 0.8, r * 0.88, 48]} />
        <meshBasicMaterial color={branding.brandColor} transparent opacity={0.9} toneMapped={false} />
      </mesh>
    </group>
  )
}

/** Map-pin marker bobbing above the selected building, visible from any angle. */
function Pin({ y }: { y: number }) {
  const ref = useRef<THREE.Group>(null)
  const mat = useMemo(
    () =>
      new THREE.MeshStandardMaterial({
        color: branding.brandColor,
        emissive: branding.brandColor,
        emissiveIntensity: 0.45,
        roughness: 0.35,
        flatShading: true,
      }),
    [],
  )
  useFrame(({ clock }) => {
    const g = ref.current
    if (!g) return
    const t = clock.elapsedTime
    g.position.y = y + 0.25 + Math.sin(t * 2.6) * 0.1
    g.rotation.y = t * 1.4
  })
  return (
    <group ref={ref} position-y={y + 0.25}>
      <mesh material={mat} position-y={0.62}>
        <sphereGeometry args={[0.26, 10, 8]} />
      </mesh>
      <mesh material={mat} position-y={0.28} rotation-x={Math.PI}>
        <coneGeometry args={[0.2, 0.5, 8]} />
      </mesh>
      <mesh position-y={0.64} position-z={0.2}>
        <sphereGeometry args={[0.09, 8, 6]} />
        <meshBasicMaterial color="#ffffff" />
      </mesh>
    </group>
  )
}

function Building({ b, delay }: { b: B; delay: number }) {
  const geo = buildingGeometry(b.type, variantOf(b))
  const look = useLook()
  const detailedCount = DETAILED_VARIANTS[b.type]
  const detailed = look.realistic && detailedCount ? detailedModel(b.type, Math.floor(hash01(b.id + 'd') * detailedCount)) : null
  const topY = detailed ? detailed.height : geo.boundingBox!.max.y
  const gridSize = useStore((s) => s.layout.gridSize ?? GRID)
  const [cx, cz] = buildingCenter(b, gridSize)
  const { w, d } = BUILDINGS[b.type]
  const group = useRef<THREE.Group>(null)
  const born = useRef<number | null>(null)
  const popped = useRef(false)
  const selected = useStore((s) => s.selectedId === b.id)
  const doomed = useStore((s) => s.mode === 'editor' && s.tool === 'delete' && s.hoverBuildingId === b.id)
  const liftable = useStore((s) => s.mode === 'editor' && s.tool === 'move' && !s.moving && s.hoverBuildingId === b.id)
  const exploring = useStore((s) => s.explore?.buildingId === b.id)
  const model = useStore((s) => modelFor(s.exhibitorModels, b))
  const opened = useRef(0)

  useFrame(({ clock }, dt) => {
    const g = group.current
    if (!g) return
    const now = clock.elapsedTime
    if (born.current === null) born.current = now + delay
    if (!popped.current) {
      const t = (now - born.current) / POP
      if (t <= 0) g.scale.setScalar(0.0001)
      else if (t >= 1) {
        g.scale.setScalar(1)
        popped.current = true
      } else {
        const xz = easeOutBack(t, 1.4)
        g.scale.set(xz, easeOutBack(t, 2.6), xz)
      }
    }
    const lift = selected && !exploring ? 0.15 : 0
    g.position.y += (lift - g.position.y) * Math.min(1, dt * 6)
    // the explorer keeps the building's exact shape as a glass shell; only an exhibitor's own
    // model (shape unknown to the explorer) folds away
    if (popped.current) {
      opened.current += ((exploring && model ? 1 : 0) - opened.current) * Math.min(1, dt * 7)
      const k = 1 - opened.current
      g.scale.set(1, Math.max(k, 0.0001), 1)
      g.visible = k > 0.01
    }
    ghostMaterial.opacity = useStore.getState().explore?.floor != null ? 0.16 : 0.24
  })

  const onPointerDown = (e: ThreeEvent<PointerEvent>) => {
    const s = useStore.getState()
    if (s.mode === 'editor' && s.tool === 'move' && !s.moving && e.button === 0) {
      e.stopPropagation()
      s.startMove(b.id)
      return
    }
    if (s.mode !== 'editor' || s.tool !== 'delete' || e.button !== 0) return
    e.stopPropagation()
    s.remove(b.id)
  }
  const onClick = (e: ThreeEvent<MouseEvent>) => {
    const s = useStore.getState()
    if (s.mode !== 'showcase' || e.delta > 8 || BUILDINGS[b.type].kind === 'infra' || s.explore?.buildingId === b.id) return
    e.stopPropagation()
    s.select(b.id)
  }
  const onOver = (e: ThreeEvent<PointerEvent>) => {
    const s = useStore.getState()
    if (s.mode === 'editor' && (s.tool === 'delete' || (s.tool === 'move' && !s.moving))) {
      e.stopPropagation()
      s.setHoverBuilding(b.id)
    }
    if (s.mode === 'showcase' && BUILDINGS[b.type].kind !== 'infra') document.body.style.cursor = 'pointer'
  }
  const onOut = () => {
    const s = useStore.getState()
    if (s.hoverBuildingId === b.id) s.setHoverBuilding(null)
    document.body.style.cursor = ''
  }

  const body = detailed ? (
    <mesh
      geometry={detailed.geometry}
      material={exploring ? ghostMaterial : doomed ? deleteMaterial : liftable ? moveMaterial : detailed.material}
      castShadow={!exploring}
      receiveShadow
      onPointerDown={onPointerDown}
      onClick={onClick}
      onPointerOver={onOver}
      onPointerOut={onOut}
    />
  ) : (
    <mesh geometry={geo} material={exploring ? ghostMaterial : buildingMaterials} castShadow={!exploring} receiveShadow onPointerDown={onPointerDown} onClick={onClick} onPointerOver={onOver} onPointerOut={onOut} />
  )
  const modelUrl = model ? runtime.assetUrls.get(model.asset) : undefined
  const builtin = !model && !exploring ? BUILTIN_MODELS[b.type] : undefined

  return (
    <group name={`building:${b.id}`} position={[cx, 0, cz]} rotation-y={b.rot ?? 0}>
      <group ref={group} scale={0.0001}>
        {model && modelUrl ? (
          // the exhibitor's own model of this building (falls back to ours while loading or if it breaks)
          <ModelBoundary fallback={body}>
            <Suspense fallback={body}>
              <group onPointerDown={onPointerDown} onClick={onClick} onPointerOver={onOver} onPointerOut={onOut}>
                <ExhibitorModel url={modelUrl} model={model} footprint={[w, d]} />
              </group>
            </Suspense>
          </ModelBoundary>
        ) : builtin && !doomed && !liftable ? (
          <ModelBoundary
            fallback={
              <ModelBoundary fallback={body}>
                <Suspense fallback={body}>
                  <group onPointerDown={onPointerDown} onClick={onClick} onPointerOver={onOver} onPointerOut={onOut}>
                    <ExhibitorModel url={builtin.glb} model={builtin.ref} footprint={[w, d]} />
                  </group>
                </Suspense>
              </ModelBoundary>
            }
          >
            <Suspense fallback={body}>
              <group onPointerDown={onPointerDown} onClick={onClick} onPointerOver={onOver} onPointerOut={onOut}>
                <ExhibitorModel url={builtin.url} model={builtin.ref} footprint={[w, d]} />
              </group>
            </Suspense>
          </ModelBoundary>
        ) : (
          body
        )}
        {doomed && (!detailed || model) && <mesh geometry={geo} material={deleteMaterial} scale={[1.04, 1.02, 1.04]} />}
        {liftable && (!detailed || model) && <mesh geometry={geo} material={moveMaterial} scale={[1.04, 1.02, 1.04]} />}
        {b.type === 'construction' && <Crane seed={hash01(b.id)} />}
      </group>
      {selected && !exploring && <SelectionRing w={w} d={d} />}
      {selected && !exploring && <Pin y={topY + 0.15} />}
      {exploring && (
        <Suspense fallback={null}>
          <BuildingExplorer b={b} />
        </Suspense>
      )}
    </group>
  )
}

export function Buildings() {
  const buildings = useStore((s) => s.layout.buildings)
  const gridSize = useStore((s) => s.layout.gridSize ?? GRID)
  const version = useStore((s) => s.layoutVersion)
  const moving = useStore((s) => s.moving)

  // On a whole-layout load, buildings ripple in from the center outwards.
  // Anything placed afterwards pops immediately.
  const delays = useMemo(() => {
    const m = new Map<string, number>()
    for (const b of useStore.getState().layout.buildings) {
      const [x, z] = buildingCenter(b, gridSize)
      m.set(b.id, 0.25 + Math.hypot(x, z) * 0.06)
    }
    return m
  }, [version, gridSize])

  return (
    <group>
      {buildings
        .filter((b) => b.id !== moving)
        .map((b) => (
          <Building key={`${version}:${b.id}:${b.fx ?? ''}:${b.fz ?? ''}`} b={b} delay={delays.get(b.id) ?? 0} />
        ))}
    </group>
  )
}
