import { useFrame, type ThreeEvent } from '@react-three/fiber'
import { useMemo, useRef } from 'react'
import * as THREE from 'three'
import { BUILDINGS, GRID } from '../lib/buildings'
import { snapPoint } from '../lib/curves'
import { solveFree } from '../lib/free'
import { anchorFor, buildingCenter, canPlace, cellPath, cellToWorld, gridSizeOf, inBounds, worldToGrid } from '../lib/grid'
import type { BuildingType, Tool } from '../lib/types'
import { useStore } from '../store/useStore'
import { buildingGeometry } from './models'

const isBuildingTool = (t: Tool): t is BuildingType => t in BUILDINGS

const ghostMat = (color: string, opacity: number) =>
  new THREE.MeshStandardMaterial({
    color,
    transparent: true,
    opacity,
    depthWrite: false,
    emissive: color,
    emissiveIntensity: 0.35,
    roughness: 0.6,
  })

const MATS = {
  ok: ghostMat('#3d9bff', 0.5),
  bad: ghostMat('#ff5a4f', 0.5),
  okTile: ghostMat('#3d9bff', 0.35),
  badTile: ghostMat('#ff5a4f', 0.4),
  road: ghostMat('#6b6560', 0.55),
  green: ghostMat('#7fc35a', 0.55),
}

/** Live placement preview that glides between cells. Green = valid, red = blocked. */
function Ghost() {
  const tool = useStore((s) => s.tool)
  const hover = useStore((s) => s.hover)
  const layout = useStore((s) => s.layout)
  const size = gridSizeOf(layout)
  const suppressed = useStore((s) => s.ghostSuppressed)
  const placement = useStore((s) => s.placement)
  const freeRot = useStore((s) => s.freeRot)
  const moving = useStore((s) => s.moving)
  const group = useRef<THREE.Group>(null)

  const info = useMemo(() => {
    if (!hover) return null
    const carried = moving ? layout.buildings.find((b) => b.id === moving) : undefined
    if (carried) {
      const f = solveFree(layout, carried.type, hover.gx, hover.gz, freeRot, carried.id)
      return { kind: 'building' as const, type: carried.type, cx: f.cx - size / 2, cz: f.cz - size / 2, ok: f.ok, rot: f.rot, anchor: `move:${f.cx.toFixed(1)},${f.cz.toFixed(1)}` }
    }
    if (tool === 'move') return null
    if (isBuildingTool(tool) && placement === 'free') {
      const f = solveFree(layout, tool, hover.gx, hover.gz, freeRot)
      return { kind: 'building' as const, type: tool, cx: f.cx - size / 2, cz: f.cz - size / 2, ok: f.ok, rot: f.rot, anchor: `${tool}:${f.cx.toFixed(1)},${f.cz.toFixed(1)}` }
    }
    if (isBuildingTool(tool)) {
      const [x, z] = anchorFor(tool, hover.gx, hover.gz, size)
      const [cx, cz] = buildingCenter({ type: tool, x, z }, size)
      return { kind: 'building' as const, type: tool, cx, cz, ok: canPlace(layout, tool, x, z), rot: 0, anchor: `${tool}:${x},${z}` }
    }
    if (tool === 'avenue') return null
    const x = Math.floor(hover.gx)
    const z = Math.floor(hover.gz)
    if (!inBounds(x, z, size)) return null
    const [cx, cz] = cellToWorld(x, z, size)
    return { kind: 'cell' as const, cx, cz, anchor: `${tool}:${x},${z}` }
  }, [hover, tool, layout, size, placement, freeRot, moving])

  // A fresh placement hides the (now red) ghost until the pointer moves on.
  const anchor = info?.anchor
  const placedAt = useRef<string | undefined>(undefined)
  if (suppressed && placedAt.current === undefined) placedAt.current = anchor
  if (suppressed && anchor !== placedAt.current) {
    placedAt.current = undefined
    queueMicrotask(() => useStore.setState({ ghostSuppressed: false }))
  }
  if (!suppressed) placedAt.current = undefined

  const target = useRef(new THREE.Vector3())
  const snapped = useRef(false)
  useFrame((_, dt) => {
    const g = group.current
    if (!g || !info) return
    target.current.set(info.cx, 0, info.cz)
    const rot = info.kind === 'building' ? info.rot : 0
    if (!snapped.current) {
      g.position.copy(target.current)
      g.rotation.y = rot
      snapped.current = true
    } else {
      g.position.lerp(target.current, Math.min(1, dt * 22))
      // shortest way round
      const d = Math.atan2(Math.sin(rot - g.rotation.y), Math.cos(rot - g.rotation.y))
      g.rotation.y += d * Math.min(1, dt * 18)
    }
  })

  if (!info || suppressed) {
    snapped.current = false
    return null
  }
  if (info.kind === 'building') {
    const { w, d } = BUILDINGS[info.type]
    return (
      <group ref={group}>
        <mesh geometry={buildingGeometry(info.type, 0)} material={info.ok ? MATS.ok : MATS.bad} />
        <mesh position={[0, 0.09, 0]} rotation-x={-Math.PI / 2} material={info.ok ? MATS.okTile : MATS.badTile}>
          <planeGeometry args={[w - 0.04, d - 0.04]} />
        </mesh>
      </group>
    )
  }
  const mat = tool === 'road' ? MATS.road : tool === 'green' ? MATS.green : MATS.badTile
  return (
    <group ref={group}>
      <mesh position={[0, 0.06, 0]} material={mat}>
        <boxGeometry args={[0.98, 0.1, 0.98]} />
      </mesh>
    </group>
  )
}

function GridLines() {
  const size = useStore((s) => s.layout.gridSize ?? GRID)
  const geos = useMemo(() => {
    const pts: number[] = []
    const h = size / 2
    for (let i = 0; i <= size; i++) {
      const v = i - h
      pts.push(v, 0, -h, v, 0, h, -h, 0, v, h, 0, v)
    }
    const grid = new THREE.BufferGeometry()
    grid.setAttribute('position', new THREE.Float32BufferAttribute(pts, 3))
    const edge = GRID / 2
    const border = new THREE.BufferGeometry()
    border.setAttribute('position', new THREE.Float32BufferAttribute([
      -edge, 0, -edge, edge, 0, -edge,
      edge, 0, -edge, edge, 0, edge,
      edge, 0, edge, -edge, 0, edge,
      -edge, 0, edge, -edge, 0, -edge,
    ], 3))
    return { grid, border }
  }, [size])
  return (
    <>
      <lineSegments geometry={geos.grid} position={[0, 0.095, 0]}>
        <lineBasicMaterial color="#7a5c3c" transparent opacity={0.28} depthWrite={false} />
      </lineSegments>
      {size > GRID && (
        <lineSegments geometry={geos.border} position={[0, 0.098, 0]}>
          <lineBasicMaterial color="#a45b28" transparent opacity={0.75} depthWrite={false} />
        </lineSegments>
      )}
    </>
  )
}

/** Invisible plane that turns pointer input into place / paint / erase actions. */
function InputPlane() {
  const painting = useRef<{ last: [number, number]; id: number } | null>(null)
  const size = useStore((s) => s.layout.gridSize ?? GRID)

  const toGrid = (e: ThreeEvent<PointerEvent>) => worldToGrid(e.point.x, e.point.z, size)
  const cellOf = (gx: number, gz: number): [number, number] => [Math.floor(gx), Math.floor(gz)]

  const onDown = (e: ThreeEvent<PointerEvent>) => {
    if (e.button !== 0) return
    const s = useStore.getState()
    const [gx, gz] = toGrid(e)
    s.setHover({ gx, gz })
    if (s.tool === 'move') {
      const carried = s.layout.buildings.find((b) => b.id === s.moving)
      if (carried) {
        const f = solveFree(s.layout, carried.type, gx, gz, s.freeRot, carried.id)
        if (f.ok) s.dropMove(f.cx, f.cz, f.rot)
      }
      return
    }
    if (isBuildingTool(s.tool) && s.placement === 'free') {
      const f = solveFree(s.layout, s.tool, gx, gz, s.freeRot)
      if (f.ok) s.placeFree(s.tool, f.cx, f.cz, f.rot)
      return
    }
    if (isBuildingTool(s.tool)) {
      const [x, z] = anchorFor(s.tool, gx, gz, s.layout.gridSize ?? GRID)
      s.place(s.tool, x, z)
      return
    }
    if (s.tool === 'avenue') {
      s.addDraftPoint(snapPoint(s.layout, gx, gz, s.draft))
      return
    }
    const cell = cellOf(gx, gz)
    ;(e.target as Element).setPointerCapture?.(e.pointerId)
    painting.current = { last: cell, id: e.pointerId }
    s.beginStroke()
    s.paintCells([cell])
  }
  const onMove = (e: ThreeEvent<PointerEvent>) => {
    const s = useStore.getState()
    const [gx, gz] = toGrid(e)
    s.setHover({ gx, gz })
    const p = painting.current
    if (!p || p.id !== e.pointerId) return
    const cell = cellOf(gx, gz)
    if (cell[0] === p.last[0] && cell[1] === p.last[1]) return
    s.paintCells(cellPath(p.last, cell))
    p.last = cell
  }
  const end = (e: ThreeEvent<PointerEvent>) => {
    if (painting.current?.id === e.pointerId) {
      painting.current = null
      useStore.getState().endStroke()
    }
  }

  return (
    <mesh
      rotation-x={-Math.PI / 2}
      position={[0, 0.1, 0]}
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={end}
      onPointerCancel={end}
      onPointerLeave={() => useStore.getState().setHover(null)}
      onDoubleClick={() => useStore.getState().finishDraft()}
      onContextMenu={(e) => {
        const s = useStore.getState()
        if (s.draft.length) {
          e.nativeEvent.preventDefault()
          s.finishDraft() || s.cancelDraft()
        }
      }}
    >
      <planeGeometry args={[size + 2, size + 2]} />
      <meshBasicMaterial transparent opacity={0} depthWrite={false} />
    </mesh>
  )
}

export function EditorLayer() {
  return (
    <group>
      <GridLines />
      <Ghost />
      <InputPlane />
    </group>
  )
}

