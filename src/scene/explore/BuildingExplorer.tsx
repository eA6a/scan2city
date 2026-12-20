import { Html, useGLTF } from '@react-three/drei'
import { useFrame, type ThreeEvent } from '@react-three/fiber'
import { Suspense, useEffect, useMemo, useRef } from 'react'
import * as THREE from 'three'
import { branding } from '../../config/branding'
import { KIND_COLORS, STATUS_COLORS } from '../../config/inventory'
import { BUILDINGS } from '../../lib/buildings'
import { useT } from '../../i18n'
import { inventoryFor, KIND_SHORT, matchesFilter, planOf, type Inventory, type Unit } from '../../lib/inventory'
import type { Building } from '../../lib/types'
import { useStore, type ExploreState } from '../../store/useStore'
import { BoxSoup, floorSoup, merge, wallSoup } from '../planMesh'
import { modelFor } from '../Buildings'
import { DRACO_PATH } from '../../exhibitor/models'
import type { ModelRef } from '../../exhibitor/pack'
import { runtime } from '../../exhibitor/runtime'
import { ModelBoundary, PreparedExhibitorModelView } from '../ExhibitorModel'
import { prepareExhibitorModel } from '../modelTransform'
import { useLook } from '../look'
import { explorerFit, fitToLocal, unitMatrixFit, type Fit, type FloorFit } from './fit'

/**
 * The building explorer: the tapped building opens up into its floors and homes.
 * - overview: every home is a block, coloured by availability (or layout)
 * - a floor: floors above lift away as glass, the floor shows its real plans and unit numbers
 * - villas: the three houses, and the plan of the chosen level
 */

const DIM = '#e4dfd8'
const tmp = new THREE.Object3D()
const col = new THREE.Color()

export function unitColour(u: Unit, e: ExploreState, out = col) {
  if (!matchesFilter(u, e.beds, e.availableOnly)) return out.set(DIM)
  return out.set(e.colorBy === 'status' ? STATUS_COLORS[u.status] : KIND_COLORS[u.kind])
}

const pointer = (on: boolean) => {
  document.body.style.cursor = on ? 'pointer' : ''
}

const blockMaterial = new THREE.MeshStandardMaterial({ roughness: 0.55, metalness: 0.04 })
const slabMaterial = new THREE.MeshStandardMaterial({ color: '#efe9e1', roughness: 0.9 })
const wallMaterial = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.8 })
const floorMaterial = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.85 })
const tileMaterial = new THREE.MeshBasicMaterial({ transparent: true, opacity: 0.3, depthWrite: false, toneMapped: false })
const coreMaterial = new THREE.MeshStandardMaterial({ color: '#77716a', roughness: 0.8 })

function UnitLabel({ u, position, selected, dim }: { u: Unit; position: [number, number, number]; selected: boolean; dim: boolean }) {
  const t = useT()
  return (
    <Html position={position} center zIndexRange={[10, 0]}>
      <button
        onClick={(ev) => {
          ev.stopPropagation()
          useStore.getState().exploreUnit(u.id)
        }}
        className={`flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-extrabold whitespace-nowrap shadow-md ring-1 transition tabular-nums ${
          selected ? 'scale-125 bg-brand text-white ring-white' : dim ? 'bg-white/70 text-stone-400 ring-black/5' : 'bg-white/95 text-stone-800 ring-black/10'
        }`}
        dir="ltr"
      >
        <span className="h-2 w-2 rounded-full" style={{ background: selected ? '#fff' : STATUS_COLORS[u.status] }} />
        {u.code}
        <span className={selected ? 'text-white/80' : 'text-stone-400'}>{t(KIND_SHORT[u.kind])}</span>
      </button>
    </Html>
  )
}

/** Pulsing outline around the chosen home. */
function Highlight({ size, position }: { size: [number, number, number]; position: [number, number, number] }) {
  const ref = useRef<THREE.LineSegments>(null)
  const geo = useMemo(() => new THREE.EdgesGeometry(new THREE.BoxGeometry(...size).translate(0, size[1] / 2, 0)), [size])
  const mat = useMemo(() => new THREE.LineBasicMaterial({ color: branding.brandColor, transparent: true, toneMapped: false }), [])
  useFrame(({ clock }) => {
    mat.opacity = 0.55 + Math.sin(clock.elapsedTime * 4) * 0.35
  })
  useEffect(() => () => geo.dispose(), [geo])
  return <lineSegments ref={ref} geometry={geo} material={mat} position={position} />
}

// --- apartments ---------------------------------------------------------------------------------

function FloorDetail({ inv, fit, floor, e, modelBacked = false }: { inv: Inventory; fit: Fit; floor: number; e: ExploreState; modelBacked?: boolean }) {
  const units = useMemo(() => inv.units.filter((u) => u.floor === floor), [inv, floor])
  const ff = fit.floors[floor - 1]
  const { y, s } = ff

  const geo = useMemo(() => {
    const walls: (THREE.BufferGeometry | null)[] = []
    const floors: (THREE.BufferGeometry | null)[] = []
    for (const u of units) {
      if (modelBacked) continue
      const plan = planOf(u)
      const m = unitMatrixFit(inv, fit, u)
      const w = wallSoup(plan, 0, { height: 1.5, exteriorThickness: 0.34, interiorThickness: 0.2, face: '#fbfaf7', cap: '#4a443e' }).geometry()
      w?.applyMatrix4(m)
      walls.push(w)
      const f = floorSoup(plan, 0, 0.03).geometry()
      f?.applyMatrix4(m)
      floors.push(f)
    }
    const pm = plateMatrixFit(inv, ff)
    const shared = new BoxSoup()
    if (!modelBacked) {
      for (const c of inv.plate.corridor) shared.plane(c.x, c.z, c.x + c.w, c.z + c.d, 0.02, '#d9d4cc')
      if (inv.plate.courtyard) {
        const c = inv.plate.courtyard
        shared.plane(c.x, c.z, c.x + c.w, c.z + c.d, 0.01, '#9cbb7c')
      }
    }
    const sg = shared.geometry()
    sg?.applyMatrix4(pm)
    const core = new BoxSoup()
    if (!modelBacked) for (const c of inv.plate.core) core.box(c.x, 0, c.z, c.x + c.w, 1.5, c.z + c.d, '#8a837b', '#5d5750')
    const cg = core.geometry()
    cg?.applyMatrix4(pm)
    return { walls: merge(walls), floors: merge([...floors, sg]), core: cg }
  }, [inv, fit, ff, units, modelBacked])
  useEffect(() => () => [geo.walls, geo.floors, geo.core].forEach((g) => g?.dispose()), [geo])

  // availability tint over each home (also the tap target)
  const tiles = useMemo(() => {
    const im = new THREE.InstancedMesh(new THREE.PlaneGeometry(1, 1).rotateX(-Math.PI / 2), tileMaterial, units.length)
    im.renderOrder = 2
    return im
  }, [units])
  useEffect(() => {
    units.forEach((u, i) => {
      const r = u.slot.rect
      const [x, z] = fitToLocal(inv, ff, r.x + r.w / 2, r.z + r.d / 2)
      tmp.position.set(x, y + 0.06 * s, z)
      tmp.rotation.set(0, 0, 0)
      tmp.scale.set(r.w * s * 0.97, 1, r.d * s * 0.97)
      tmp.updateMatrix()
      tiles.setMatrixAt(i, tmp.matrix)
      tiles.setColorAt(i, u.id === e.unitId ? col.set(branding.brandColor) : unitColour(u, e))
    })
    tiles.instanceMatrix.needsUpdate = true
    if (tiles.instanceColor) tiles.instanceColor.needsUpdate = true
  }, [tiles, units, inv, ff, y, s, e])
  useEffect(() => () => tiles.dispose(), [tiles])

  const onClick = (ev: ThreeEvent<MouseEvent>) => {
    if (ev.delta > 8 || ev.instanceId === undefined) return
    ev.stopPropagation()
    useStore.getState().exploreUnit(units[ev.instanceId].id)
  }

  const sel = units.find((u) => u.id === e.unitId)
  const at = (u: Unit) => fitToLocal(inv, ff, u.slot.rect.x + u.slot.rect.w / 2, u.slot.rect.z + u.slot.rect.d / 2)
  return (
    <group>
      {!modelBacked && geo.floors && <mesh geometry={geo.floors} material={floorMaterial} receiveShadow />}
      {!modelBacked && geo.walls && <mesh geometry={geo.walls} material={wallMaterial} castShadow receiveShadow />}
      {!modelBacked && geo.core && <mesh geometry={geo.core} material={coreMaterial} castShadow />}
      <primitive object={tiles} onClick={onClick} onPointerOver={() => pointer(true)} onPointerOut={() => pointer(false)} />
      {sel && <Highlight size={[sel.slot.rect.w * s, ff.h * 0.55, sel.slot.rect.d * s]} position={[at(sel)[0], y, at(sel)[1]]} />}
      {units.map((u) => {
        const [x, z] = at(u)
        return <UnitLabel key={u.id} u={u} position={[x, y + ff.h * 0.6, z]} selected={u.id === e.unitId} dim={!matchesFilter(u, e.beds, e.availableOnly)} />
      })}
    </group>
  )
}

function plateMatrixFit(inv: Inventory, f: FloorFit) {
  const s = f.s
  return new THREE.Matrix4().set(s, 0, 0, f.cx - (inv.plate.w / 2) * s, 0, s, 0, f.y, 0, 0, s, f.cz - (inv.plate.d / 2) * s, 0, 0, 0, 1)
}

/** Floors and homes stacked inside the building's own glass shell. */
function StackExplorer({ inv, fit, e }: { inv: Inventory; fit: Fit; e: ExploreState }) {
  const blocks = useMemo(() => {
    const list: { unit: Unit | null; x: number; z: number; w: number; d: number; floor: number }[] = []
    for (const u of inv.units) {
      const ff = fit.floors[u.floor - 1]
      const r = u.slot.rect
      const [x, z] = fitToLocal(inv, ff, r.x + r.w / 2, r.z + r.d / 2)
      const gap = 0.45 * ff.s
      list.push({ unit: u, x, z, w: r.w * ff.s - gap, d: r.d * ff.s - gap, floor: u.floor })
    }
    for (let f = 1; f <= inv.floors; f++)
      for (const c of inv.plate.core) {
        const ff = fit.floors[f - 1]
        const [x, z] = fitToLocal(inv, ff, c.x + c.w / 2, c.z + c.d / 2)
        list.push({ unit: null, x, z, w: c.w * ff.s, d: c.d * ff.s, floor: f })
      }
    return list
  }, [inv, fit])

  const mesh = useMemo(() => {
    const im = new THREE.InstancedMesh(new THREE.BoxGeometry(1, 1, 1).translate(0, 0.5, 0), blockMaterial, blocks.length)
    im.castShadow = true
    im.receiveShadow = true
    im.setColorAt(0, col.set('#ffffff'))
    return im
  }, [blocks])
  const slabs = useMemo(() => {
    const im = new THREE.InstancedMesh(new THREE.BoxGeometry(1, 1, 1).translate(0, -0.5, 0), slabMaterial, inv.floors)
    im.castShadow = true
    im.receiveShadow = true
    return im
  }, [inv])
  useEffect(
    () => () => {
      mesh.geometry.dispose()
      mesh.dispose()
      slabs.geometry.dispose()
      slabs.dispose()
    },
    [mesh, slabs],
  )

  // floors grow from the ground up when the explorer opens
  const reveal = useRef(0)
  const lastKey = useRef('')
  useFrame((_, dt) => {
    const growing = reveal.current < 1
    if (growing) reveal.current = Math.min(1, reveal.current + dt * 1.1)
    const key = `${e.floor}|${e.unitId}|${e.beds}|${e.availableOnly}|${e.colorBy}`
    if (!growing && key === lastKey.current) return
    lastKey.current = key
    const n = inv.floors
    const grow = (f: number) => {
      const k = Math.min(1, Math.max(0, reveal.current * (n + 6) - f))
      return 1 - Math.pow(1 - k, 3)
    }
    blocks.forEach((b, i) => {
      const ff = fit.floors[b.floor - 1]
      const visible = e.floor === null || b.floor < e.floor
      const k = visible ? grow(b.floor) : 0
      const slabT = Math.min(0.35 * ff.s, ff.h * 0.12)
      tmp.position.set(b.x, ff.y, b.z)
      tmp.rotation.set(0, 0, 0)
      tmp.scale.set(Math.max(b.w, 1e-4) * (k ? 1 : 1e-4), Math.max((ff.h - slabT * 2) * k, 1e-4), Math.max(b.d, 1e-4) * (k ? 1 : 1e-4))
      tmp.updateMatrix()
      mesh.setMatrixAt(i, tmp.matrix)
      if (b.unit) mesh.setColorAt(i, unitColour(b.unit, e))
      else mesh.setColorAt(i, col.set('#8c857d'))
    })
    mesh.instanceMatrix.needsUpdate = true
    if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true
    for (let f = 1; f <= n; f++) {
      const ff = fit.floors[f - 1]
      const visible = e.floor === null ? true : f <= e.floor
      const k = visible ? grow(f) : 0
      const slabT = Math.min(0.35 * ff.s, ff.h * 0.12)
      tmp.position.set(ff.cx, ff.y, ff.cz)
      tmp.scale.set(inv.plate.w * ff.s * (k ? 1 : 1e-4), slabT, inv.plate.d * ff.s * (k ? 1 : 1e-4))
      tmp.updateMatrix()
      slabs.setMatrixAt(f - 1, tmp.matrix)
    }
    slabs.instanceMatrix.needsUpdate = true
  })

  const onClick = (ev: ThreeEvent<MouseEvent>) => {
    if (ev.delta > 8 || ev.instanceId === undefined) return
    const u = blocks[ev.instanceId]?.unit
    if (!u) return
    ev.stopPropagation()
    useStore.getState().exploreUnit(u.id)
  }

  return (
    <group>
      <primitive object={slabs} />
      <primitive object={mesh} onClick={onClick} onPointerOver={() => pointer(true)} onPointerOut={() => pointer(false)} />
      {e.floor !== null && <FloorDetail inv={inv} fit={fit} floor={e.floor} e={e} />}
    </group>
  )
}

// --- villas -----------------------------------------------------------------------------------

function VillaPlanCut({ inv, fit, u, level }: { inv: Inventory; fit: Fit; u: Unit; level: number }) {
  const geo = useMemo(() => {
    const plan = planOf(u)
    const m = unitMatrixFit(inv, fit, u, level)
    const w = wallSoup(plan, level, { height: 1.5, exteriorThickness: 0.34, interiorThickness: 0.2, face: '#fbfaf7', cap: '#4a443e' }).geometry()
    w?.applyMatrix4(m)
    const f = floorSoup(plan, level, 0.03).geometry()
    f?.applyMatrix4(m)
    return { walls: w, floors: f }
  }, [inv, fit, u, level])
  useEffect(() => () => [geo.walls, geo.floors].forEach((g) => g?.dispose()), [geo])
  return (
    <group>
      {geo.floors && <mesh geometry={geo.floors} material={floorMaterial} receiveShadow />}
      {geo.walls && <mesh geometry={geo.walls} material={wallMaterial} castShadow receiveShadow />}
    </group>
  )
}

/** One villa, coloured by availability, exactly where the villa row draws its house. */
function Villa({ inv, fit, u, e }: { inv: Inventory; fit: Fit; u: Unit; e: ExploreState }) {
  const h = fit.houses[u.index]
  const selected = e.unitId === u.id
  const level = selected && e.floor !== null ? e.floor : null
  const colour = selected ? branding.brandColor : '#' + unitColour(u, e).getHexString()
  const [y0, y1, y2] = h.levels
  const onClick = (ev: ThreeEvent<MouseEvent>) => {
    if (ev.delta > 8) return
    ev.stopPropagation()
    useStore.getState().exploreUnit(u.id)
  }
  const ground = level === null || level >= 1
  const upper = level === null || level >= 2
  const mat = <meshStandardMaterial color={colour} roughness={0.6} transparent opacity={0.92} />
  return (
    <group>
      {ground && (
        <mesh position={[h.cx, (y0 + y1) / 2, h.cz]} onClick={onClick} onPointerOver={() => pointer(true)} onPointerOut={() => pointer(false)} castShadow receiveShadow>
          <boxGeometry args={[h.w + 0.02, y1 - y0, h.d + 0.02]} />
          {mat}
        </mesh>
      )}
      {upper && (
        <mesh position={[h.ux, (y1 + y2) / 2, h.uz]} onClick={onClick} castShadow>
          <boxGeometry args={[h.uw + 0.02, y2 - y1, h.ud + 0.02]} />
          {mat}
        </mesh>
      )}
      {level !== null && <VillaPlanCut inv={inv} fit={fit} u={u} level={level} />}
      {selected && level === null && <Highlight size={[h.w + 0.06, y2 - y0 + 0.04, h.d + 0.06]} position={[h.cx, y0, h.cz]} />}
      <UnitLabel u={u} position={[h.cx, (level === null ? y2 : h.levels[level]) + 0.22, h.cz]} selected={selected} dim={!matchesFilter(u, e.beds, e.availableOnly)} />
    </group>
  )
}

function VillaExplorer({ inv, fit, e }: { inv: Inventory; fit: Fit; e: ExploreState }) {
  return (
    <group>
      {inv.units.map((u) => (
        <Villa key={u.id} inv={inv} fit={fit} u={u} e={e} />
      ))}
    </group>
  )
}

export default function BuildingExplorer({ b }: { b: Building }) {
  const inv = useMemo(() => inventoryFor(b), [b])
  const e = useStore((s) => s.explore)
  const realistic = useLook().realistic
  const model = useStore((s) => modelFor(s.exhibitorModels, b))
  const modelUrl = model ? runtime.assetUrls.get(model.asset) : undefined
  const ownModel = !!model
  const fit = useMemo(() => (inv ? explorerFit(b, inv, realistic, ownModel) : null), [b, inv, realistic, ownModel])
  useEffect(() => () => pointer(false), [])
  if (!inv || !fit || !e || e.buildingId !== b.id) return null
  const layoutView = inv.style === 'villa' ? <VillaExplorer inv={inv} fit={fit} e={e} /> : <StackExplorer inv={inv} fit={fit} e={e} />
  if (!model || !modelUrl || e.view !== 'model') return layoutView
  return (
    <ModelBoundary fallback={layoutView}>
      <Suspense fallback={layoutView}>
        <UploadedModelExplorer b={b} inv={inv} e={e} model={model} url={modelUrl} realistic={realistic} />
      </Suspense>
    </ModelBoundary>
  )
}

function UploadedModelExplorer({
  b,
  inv,
  e,
  model,
  url,
  realistic,
}: {
  b: Building
  inv: Inventory
  e: ExploreState
  model: ModelRef
  url: string
  realistic: boolean
}) {
  const gltf = useGLTF(url, DRACO_PATH, true)
  const footprint = useMemo<[number, number]>(() => [BUILDINGS[b.type].w, BUILDINGS[b.type].d], [b.type])
  const prepared = useMemo(() => prepareExhibitorModel(gltf.scene, model, footprint), [gltf.scene, model, footprint])
  const fit = useMemo(() => explorerFit(b, inv, realistic, true, prepared.fitGeometry), [b, inv, realistic, prepared])
  const activeFloor = e.floor !== null && inv.style !== 'villa' ? fit.floors[e.floor - 1] : undefined
  const section = useMemo(() => (activeFloor ? ([activeFloor.y, activeFloor.y + activeFloor.h] as const) : undefined), [activeFloor])

  return (
    <group>
      <PreparedExhibitorModelView prepared={prepared} model={model} section={section} />
      {activeFloor && <FloorDetail inv={inv} fit={fit} floor={e.floor!} e={e} modelBacked />}
    </group>
  )
}
