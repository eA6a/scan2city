/**
 * Drawings on the scan and the face picked for push/pull, drawn in the tileset's local frame (mount
 * inside its content group), and the snapping of a click to the scan.
 */
import type { ThreeEvent } from '@react-three/fiber'
import { useThree } from '@react-three/fiber'
import { useEffect, useMemo, useRef } from 'react'
import * as THREE from 'three'

import { editPoint, pushPoint, useBuildingEdits, usePushFace } from '../workspace/buildingEdits'
import { snapToSegments, useSketch, type SnapKind, type V3 } from '../workspace/sketch'
import { useWorkspace } from '../workspace/useWorkspace'

/**
 * Where a click lands, in `frame`'s metres: on the point cloud, the scanned point nearest the ray
 * among those near the first hit; on a mesh, the nearest corner of the triangle when it is within
 * `snap` metres, else the hit itself.
 */
export function snapHit(e: ThreeEvent<MouseEvent>, frame: THREE.Object3D, snap: number): { p: V3; kind: SnapKind } {
  const local = (v: THREE.Vector3): V3 => {
    const p = frame.worldToLocal(v.clone())
    return [p.x, p.y, p.z]
  }
  const hits = e.intersections
  const first = hits[0]
  if (first && (first.object as THREE.Points).isPoints) {
    // points within a short depth of the nearest one: the one closest to the ray wins
    const near = hits.filter((h) => (h.object as THREE.Points).isPoints && h.index != null && h.distance < first.distance * 1.02 + 0.01)
    const best = near.reduce((a, b) => ((b.distanceToRay ?? Infinity) < (a.distanceToRay ?? Infinity) ? b : a), first)
    if (best.index != null) {
      const g = (best.object as THREE.Points).geometry
      const v = new THREE.Vector3().fromBufferAttribute(g.getAttribute('position'), best.index)
      return { p: local(best.object.localToWorld(v)), kind: 'point' }
    }
  }
  const p = local(e.point)
  const m = first?.object as THREE.Mesh | undefined
  if (m?.isMesh && first.face) {
    const pos = m.geometry.getAttribute('position')
    const [a, b, c] = [first.face.a, first.face.b, first.face.c].map((i) => local(m.localToWorld(new THREE.Vector3().fromBufferAttribute(pos, i))))
    // the triangle's corners, middles of its edges, then its edges
    return snapToSegments(p, [a, b, c], [[a, b], [b, c], [c, a]], snap) ?? { p, kind: 'surface' }
  }
  return { p, kind: 'free' }
}

function lines(pts: V3[], closed: boolean): Float32Array {
  const out: number[] = []
  for (let i = 1; i < pts.length + (closed && pts.length > 2 ? 1 : 0); i++) out.push(...pts[i - 1], ...pts[i % pts.length])
  return new Float32Array(out)
}

function Lines({ positions, color }: { positions: Float32Array; color: string }) {
  const g = useMemo(() => new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(positions, 3)), [positions])
  useEffect(() => () => g.dispose(), [g])
  return (
    <lineSegments geometry={g} renderOrder={40} raycast={() => null}>
      <lineBasicMaterial color={color} depthTest={false} transparent toneMapped={false} />
    </lineSegments>
  )
}

function Corners({ pts, color, big = false }: { pts: V3[]; color: string; big?: boolean }) {
  const g = useMemo(() => new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(new Float32Array(pts.flat()), 3)), [pts])
  useEffect(() => () => g.dispose(), [g])
  return (
    <points geometry={g} renderOrder={41} raycast={() => null}>
      <pointsMaterial color={color} size={big ? 13 : 7} sizeAttenuation={false} depthTest={false} transparent toneMapped={false} />
    </points>
  )
}

function Face() {
  const face = usePushFace((s) => s.face)
  const edit = useBuildingEdits((s) => (face ? s.edits[face.building] : undefined))
  const pivot = useBuildingEdits((s) => (face ? s.pivots[face.building] : undefined))
  // the face where it is now: its pushes, then the building's move, turn and height; lifted 3 cm off it
  const g = useMemo(() => {
    if (!face) return null
    const t = face.triangles
    const out = new Float32Array(t.length)
    const lift = 0.03
    for (let i = 0; i < t.length; i += 3) {
      let p: [number, number, number] = [t[i] + face.n[0] * lift, t[i + 1] + face.n[1] * lift, t[i + 2] + face.n[2] * lift]
      if (edit) {
        // pushed by the original position's test, then moved with the building
        const moved = pushPoint([t[i], t[i + 1], t[i + 2]], edit.pushes)
        p = [moved[0] + face.n[0] * lift, moved[1] + face.n[1] * lift, moved[2] + face.n[2] * lift]
        if (pivot) p = editPoint(p, edit, pivot)
      }
      out.set(p, i)
    }
    return new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(out, 3))
  }, [face, edit, pivot])
  useEffect(() => () => g?.dispose(), [g])
  if (!face || !g) return null
  return (
    <mesh geometry={g} renderOrder={39} raycast={() => null} name="push-face">
      <meshBasicMaterial color="#8b5cf6" transparent opacity={0.45} side={THREE.DoubleSide} depthWrite={false} toneMapped={false} />
    </mesh>
  )
}

/**
 * Dragging a corner of the drawing being edited: a press within 12 px of a corner on the screen grabs it before the
 * camera controls see the press (capture phase); the tileset's pointer-move then moves it over the scan and models.
 */
function useCornerDrag(group: React.RefObject<THREE.Group | null>) {
  const { gl, camera, get } = useThree()
  useEffect(() => {
    const el = gl.domElement
    const v = new THREE.Vector3()
    const down = (ev: PointerEvent) => {
      const sk = useSketch.getState()
      const k = sk.sketches.find((x) => x.id === sk.editing)
      if (ev.button !== 0 || useWorkspace.getState().tool !== 'draw' || !k || !group.current) return
      const r = el.getBoundingClientRect()
      let best = -1
      let d0 = 12
      k.points.forEach((p, i) => {
        v.set(...p)
        group.current!.localToWorld(v).project(camera)
        if (v.z > 1) return // behind the camera
        const d = Math.hypot(((v.x + 1) / 2) * r.width + r.left - ev.clientX, ((1 - v.y) / 2) * r.height + r.top - ev.clientY)
        if (d < d0) [d0, best] = [d, i]
      })
      if (best < 0) return
      ev.stopImmediatePropagation()
      const controls = get().controls as { enabled: boolean } | null
      if (controls) controls.enabled = false
      useSketch.setState({ vertex: best, dragging: true })
      const up = (e: PointerEvent) => {
        window.removeEventListener('pointerup', up, true)
        if (controls) controls.enabled = true
        // a press that did not move picks the corner (for delete / add), a drag lets go of it
        const still = Math.hypot(e.clientX - ev.clientX, e.clientY - ev.clientY) < 4
        useSketch.setState({ dragging: false, vertex: still ? best : null, justDragged: true })
        setTimeout(() => useSketch.setState({ justDragged: false }), 0)
      }
      window.addEventListener('pointerup', up, true)
    }
    el.addEventListener('pointerdown', down, true)
    return () => el.removeEventListener('pointerdown', down, true)
  }, [gl, camera, get, group])
}

export function SketchOverlay() {
  const { draft, sketches, kind, selected, editing, vertex, dragging } = useSketch()
  const tool = useWorkspace((s) => s.tool)
  const invalidate = useThree((s) => s.invalidate)
  const face = usePushFace((s) => s.face)
  const edits = useBuildingEdits((s) => s.edits)
  useEffect(() => invalidate(), [invalidate, draft, sketches, tool, face, edits, editing, vertex])
  const group = useRef<THREE.Group>(null)
  useCornerDrag(group)
  return (
    <group name="sketches" ref={group}>
      {sketches.map((s) => (
        <group key={s.id}>
          <Lines positions={lines(s.points, s.kind === 'polygon')} color={s.id === selected ? '#f59e0b' : '#0ea5e9'} />
          {tool === 'draw' && <Corners pts={s.points} color={s.id === editing ? '#f59e0b' : '#0369a1'} />}
          {tool === 'draw' && s.id === editing && vertex != null && s.points[vertex] && <Corners pts={[s.points[vertex]]} color="#dc2626" big />}
        </group>
      ))}
      {draft.length > 0 && (
        <>
          <Lines positions={lines(draft, kind === 'polygon')} color="#f43f5e" />
          <Corners pts={draft} color="#e11d48" />
        </>
      )}
      {tool === 'push' && <Face />}
    </group>
  )
}
