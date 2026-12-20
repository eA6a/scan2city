/**
 * Edits to scanned buildings, one per building id: move east / north, turn about the vertical, and
 * change the height. They are applied to the MPT3D tile meshes by moving the building's own vertices
 * about a pivot (the centre of its footprint, at its base), so every tile and level of detail that
 * holds the building moves the same way. The original positions stay on the mesh: clearing an edit
 * puts the building back exactly.
 */
import * as THREE from 'three'
import { create } from 'zustand'

export interface BuildingEdit {
  /** metres east and north */
  east: number
  north: number
  /** degrees, anticlockwise seen from above */
  turn: number
  /** height factor above the base (1: unchanged) */
  height: number
  /** faces pushed or pulled: roofs, walls... (applied first, to the building as scanned) */
  pushes?: Push[]
}

/**
 * A face of a building moved along its normal, as in push/pull: every vertex of the building that lies
 * on the plane n·p = d (tileset frame, n of unit length) moves `by` metres along n. Walls that meet a
 * raised roof stretch with it, since they share its corners.
 */
export interface Push {
  n: [number, number, number]
  d: number
  by: number
  /** the picked face's bounds [min x, y, z, max x, y, z] (padded by ON_PLANE): only vertices inside move, so another
   * face of the building on the same plane stays. Pushes saved before it was added have none. */
  box?: [number, number, number, number, number, number]
}

const inBox = (p: readonly number[], b: Push['box']) => !b || (p[0] >= b[0] && p[1] >= b[1] && p[2] >= b[2] && p[0] <= b[3] && p[1] <= b[4] && p[2] <= b[5])
const sameBox = (a: Push['box'], b: Push['box']) => (!a && !b) || (!!a && !!b && a.every((v, i) => Math.abs(v - b[i]) < ON_PLANE))
/** The push of the same face (plane and bounds), if any. */
export const samePush = (p: Omit<Push, 'by'>, q: Omit<Push, 'by'>) =>
  Math.abs(p.d - q.d) < ON_PLANE && p.n.every((v, i) => Math.abs(v - q.n[i]) < 1e-3) && sameBox(p.box, q.box)

/** How far from a plane a vertex may be and still belong to the face, metres. */
export const ON_PLANE = 0.05

/** A point after the pushes of its building, before the building's own move. Exported for tests. */
export function pushPoint(p: [number, number, number], pushes: Push[] | undefined): [number, number, number] {
  if (!pushes?.length) return p
  const q: [number, number, number] = [...p]
  for (const s of pushes) {
    if (Math.abs(s.n[0] * p[0] + s.n[1] * p[1] + s.n[2] * p[2] - s.d) > ON_PLANE || !inBox(p, s.box)) continue
    q[0] += s.n[0] * s.by
    q[1] += s.n[1] * s.by
    q[2] += s.n[2] * s.by
  }
  return q
}

export const NO_EDIT: BuildingEdit = { east: 0, north: 0, turn: 0, height: 1 }

export const isIdentity = (e: BuildingEdit) => e.east === 0 && e.north === 0 && e.turn === 0 && e.height === 1 && !e.pushes?.some((p) => p.by !== 0)

interface EditState {
  edits: Record<string, BuildingEdit>
  /** Pivots in the tileset's local frame (x east, y up, z south), found the first time a building is edited. */
  pivots: Record<string, [number, number, number]>
  edit: (id: string, change: Partial<BuildingEdit>) => void
  clear: (id: string) => void
  clearAll: () => void
  /** Push or pull a face: adds to an earlier push of the same plane. */
  push: (id: string, face: Omit<Push, 'by'>, by: number) => void
}

export const useBuildingEdits = create<EditState>((set) => ({
  edits: {},
  pivots: {},
  edit: (id, change) =>
    set((s) => {
      const next = { ...(s.edits[id] ?? NO_EDIT), ...change }
      const edits = { ...s.edits }
      if (isIdentity(next)) delete edits[id]
      else edits[id] = next
      return { edits }
    }),
  clear: (id) =>
    set((s) => {
      const edits = { ...s.edits }
      delete edits[id]
      return { edits }
    }),
  clearAll: () => set({ edits: {} }),
  push: (id, face, by) =>
    set((s) => {
      const e = s.edits[id] ?? NO_EDIT
      const pushes = [...(e.pushes ?? [])]
      const k = pushes.findIndex((p) => samePush(p, face))
      if (k >= 0) pushes[k] = { ...pushes[k], by: +(pushes[k].by + by).toFixed(3) }
      // the plane and bounds only (a picked face also carries its triangles, which are not saved)
      else pushes.push({ n: face.n, d: face.d, ...(face.box ? { box: face.box } : {}), by })
      const next = { ...e, pushes: pushes.filter((p) => p.by !== 0) }
      const edits = { ...s.edits }
      if (isIdentity(next)) delete edits[id]
      else edits[id] = next
      return { edits }
    }),
}))

/** A point of the tileset's local frame after an edit about `pivot`. Exported for tests. */
export function editPoint(p: [number, number, number], e: BuildingEdit, pivot: [number, number, number]): [number, number, number] {
  const a = (e.turn * Math.PI) / 180
  const [dx, dz] = [p[0] - pivot[0], p[2] - pivot[2]]
  // z points south: anticlockwise from above is (x, -z) turned by +a
  const [cos, sin] = [Math.cos(a), Math.sin(a)]
  return [pivot[0] + dx * cos + dz * sin + e.east, pivot[1] + (p[1] - pivot[1]) * e.height, pivot[2] - dx * sin + dz * cos - e.north]
}

const UP = new THREE.Vector3(0, 1, 0)
const seen = new WeakMap<ArrayLike<unknown>, Set<string>>()

/** Does a mesh hold any triangle of building `id`? */
function hasBuilding(ids: ArrayLike<number>, col: ArrayLike<unknown>, id: string): boolean {
  let set = seen.get(ids as ArrayLike<unknown>)
  if (!set) {
    set = new Set()
    for (let i = 0; i < ids.length; i++) if (col[ids[i]] != null) set.add(String(col[ids[i]]))
    seen.set(ids as ArrayLike<unknown>, set)
  }
  return set.has(id)
}

type Tagged = THREE.Mesh & { userData: { featureIds?: ArrayLike<number>; features?: { columns?: Record<string, ArrayLike<unknown>> }; origPosition?: Float32Array; origNormal?: Float32Array } }

function eachBuildingMesh(root: THREE.Object3D, f: (m: Tagged, ids: ArrayLike<number>, col: ArrayLike<unknown>) => void) {
  root.traverse((o) => {
    const m = o as Tagged
    const ids = m.userData?.featureIds
    const col = m.userData?.features?.columns?.building_id
    if (ids && col && m.geometry?.getAttribute('position')) f(m, ids, col)
  })
}

/** Footprint centre and base of the buildings in `ids` that have no pivot yet, in `root`'s frame. */
function findPivots(root: THREE.Object3D, want: Set<string>): Record<string, [number, number, number]> {
  const box: Record<string, number[]> = {}
  const v = new THREE.Vector3()
  root.updateMatrixWorld()
  const toRoot = new THREE.Matrix4()
  const inv = root.matrixWorld.clone().invert()
  eachBuildingMesh(root, (m, ids, col) => {
    toRoot.multiplyMatrices(inv, m.matrixWorld)
    const attr = m.geometry.getAttribute('position')
    const orig = m.userData.origPosition
    for (let i = 0; i < ids.length; i++) {
      const b = col[ids[i]]
      if (b == null || !want.has(String(b))) continue
      if (orig) v.set(orig[3 * i], orig[3 * i + 1], orig[3 * i + 2])
      else v.fromBufferAttribute(attr, i)
      v.applyMatrix4(toRoot)
      const k = (box[String(b)] ??= [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity])
      k[0] = Math.min(k[0], v.x), k[1] = Math.min(k[1], v.y), k[2] = Math.min(k[2], v.z)
      k[3] = Math.max(k[3], v.x), k[4] = Math.max(k[4], v.y), k[5] = Math.max(k[5], v.z)
    }
  })
  const out: Record<string, [number, number, number]> = {}
  for (const [id, k] of Object.entries(box)) out[id] = [(k[0] + k[3]) / 2, k[1], (k[2] + k[5]) / 2]
  return out
}

/**
 * Move the vertices of edited buildings in every tile mesh under `root` (the tileset's content
 * group), and put back those whose edit was cleared. Returns how many vertices are edited.
 */
export function applyBuildingEdits(root: THREE.Object3D, s: Pick<EditState, 'edits' | 'pivots'>, frame: THREE.Object3D = root): number {
  const missing = new Set(Object.keys(s.edits).filter((id) => !s.pivots[id]))
  if (missing.size) {
    const found = findPivots(frame, missing)
    if (Object.keys(found).length) useBuildingEdits.setState((st) => ({ pivots: { ...st.pivots, ...found } }))
    Object.assign(s.pivots, found)
  }
  let moved = 0
  frame.updateMatrixWorld()
  const inv = frame.matrixWorld.clone().invert()
  const toRoot = new THREE.Matrix4()
  const fromRoot = new THREE.Matrix4()
  const v = new THREE.Vector3()
  const n = new THREE.Vector3()
  eachBuildingMesh(root, (m, ids, col) => {
    if (!m.userData.origPosition && !Object.keys(s.edits).some((id) => hasBuilding(ids, col, id))) return
    let attr = m.geometry.getAttribute('position') as THREE.BufferAttribute
    const normals = m.geometry.getAttribute('normal') as THREE.BufferAttribute | undefined
    if (!m.userData.origPosition) {
      // tiles quantize positions to their box (normalized 16-bit): a moved building may leave it, so decode to floats once
      const f = new Float32Array(attr.count * 3)
      for (let i = 0; i < attr.count; i++) f.set([attr.getX(i), attr.getY(i), attr.getZ(i)], 3 * i)
      m.userData.origPosition = f.slice()
      attr = new THREE.BufferAttribute(f, 3)
      m.geometry.setAttribute('position', attr)
      if (normals) {
        const g = new Float32Array(normals.count * 3)
        for (let i = 0; i < normals.count; i++) g.set([normals.getX(i), normals.getY(i), normals.getZ(i)], 3 * i)
        m.userData.origNormal = g
      }
    }
    const orig = m.userData.origPosition
    const origN = m.userData.origNormal
    const pos = attr.array as Float32Array
    toRoot.multiplyMatrices(inv, m.matrixWorld)
    fromRoot.copy(toRoot).invert()
    let changed = false
    for (let i = 0; i < ids.length; i++) {
      const b = col[ids[i]]
      const e = b == null ? undefined : s.edits[String(b)]
      const pivot = b == null ? undefined : s.pivots[String(b)]
      let [x, y, z] = [orig[3 * i], orig[3 * i + 1], orig[3 * i + 2]]
      if (e && pivot) {
        v.set(x, y, z).applyMatrix4(toRoot)
        const p = editPoint(pushPoint([v.x, v.y, v.z], e.pushes), e, pivot)
        v.set(p[0], p[1], p[2]).applyMatrix4(fromRoot)
        ;[x, y, z] = [v.x, v.y, v.z]
        moved++
      }
      if (pos[3 * i] !== x || pos[3 * i + 1] !== y || pos[3 * i + 2] !== z) {
        pos[3 * i] = x
        pos[3 * i + 1] = y
        pos[3 * i + 2] = z
        changed = true
        if (normals && origN) {
          // turn the normal with the building (a height change bends it slightly; left as is)
          const a = e ? (e.turn * Math.PI) / 180 : 0
          // normals live in the mesh's scaled frame: turn them in the tileset's frame
          n.set(origN[3 * i], origN[3 * i + 1], origN[3 * i + 2]).divide(m.scale)
          if (a) n.applyAxisAngle(UP, a)
          n.multiply(m.scale).normalize()
          normals.setXYZ(i, n.x, n.y, n.z)
        }
      }
    }
    if (changed) {
      attr.needsUpdate = true
      if (normals) normals.needsUpdate = true
      m.geometry.computeBoundingBox()
      m.geometry.computeBoundingSphere()
    }
  })
  return moved
}

/** A face picked for push/pull: its building, plane and triangles (tileset frame, as scanned). */
export interface PickedFace {
  building: string
  n: [number, number, number]
  d: number
  /** the face's triangles, for the highlight: 9 numbers per triangle */
  triangles: Float32Array
  /** roof, wall or floor, by the slope of the normal */
  kind: 'roof' | 'wall' | 'floor'
  area: number
  box: [number, number, number, number, number, number]
}

/** The plane through the clicked triangle and every triangle of the same building in that mesh lying on it. */
export function pickFace(mesh: THREE.Mesh, faceIndex: number, frame: THREE.Object3D): PickedFace | null {
  const ids = mesh.userData.featureIds as ArrayLike<number> | undefined
  const col = (mesh.userData.features as { columns?: Record<string, ArrayLike<unknown>> } | undefined)?.columns?.building_id
  const index = mesh.geometry.index
  if (!ids || !col || !index) return null
  const idx = (mesh.userData.origIndex ?? index.array) as ArrayLike<number>
  const orig = mesh.userData.origPosition as Float32Array | undefined
  const attr = mesh.geometry.getAttribute('position')
  frame.updateMatrixWorld()
  const toFrame = new THREE.Matrix4().multiplyMatrices(frame.matrixWorld.clone().invert(), mesh.matrixWorld)
  const at = (i: number) => (orig ? new THREE.Vector3(orig[3 * i], orig[3 * i + 1], orig[3 * i + 2]) : new THREE.Vector3().fromBufferAttribute(attr, i)).applyMatrix4(toFrame)
  const b = col[ids[idx[3 * faceIndex]]]
  if (b == null) return null
  const [a0, a1, a2] = [0, 1, 2].map((k) => at(idx[3 * faceIndex + k]))
  const n = new THREE.Vector3().crossVectors(a1.clone().sub(a0), a2.clone().sub(a0))
  if (n.lengthSq() === 0) return null
  n.normalize()
  const d = n.dot(a0)
  const tris: number[] = []
  let area = 0
  for (let t = 0; 3 * t + 2 < idx.length; t++) {
    if (String(col[ids[idx[3 * t]]]) !== String(b)) continue
    const v = [0, 1, 2].map((k) => at(idx[3 * t + k]))
    if (v.some((p) => Math.abs(n.dot(p) - d) > ON_PLANE)) continue
    const m = new THREE.Vector3().crossVectors(v[1].clone().sub(v[0]), v[2].clone().sub(v[0]))
    // the same plane facing the other way is the other side of a thin part
    if (m.dot(n) <= 0) continue
    area += m.length() / 2
    for (const p of v) tris.push(p.x, p.y, p.z)
  }
  const kind = n.y > 0.3 ? 'roof' : n.y < -0.3 ? 'floor' : 'wall'
  const box: PickedFace['box'] = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity]
  for (let i = 0; i < tris.length; i++) {
    box[i % 3] = Math.min(box[i % 3], tris[i] - ON_PLANE)
    box[3 + (i % 3)] = Math.max(box[3 + (i % 3)], tris[i] + ON_PLANE)
  }
  return { building: String(b), n: [n.x, n.y, n.z], d, triangles: new Float32Array(tris), kind, area, box }
}

/** The face the push/pull tool is working on, and its step. */
export const usePushFace = create<{ face: PickedFace | null; step: number; set: (s: Partial<{ face: PickedFace | null; step: number }>) => void }>((set) => ({
  face: null,
  step: 0.5,
  set,
}))

/** Edits whose pivot is known, in the form the buildings export takes. */
export function editsForExport(s: Pick<EditState, 'edits' | 'pivots'> = useBuildingEdits.getState()) {
  return Object.entries(s.edits)
    .filter(([id]) => s.pivots[id])
    .map(([building_id, e]) => ({ building_id, pivot: s.pivots[building_id], ...e }))
}

/** Edits outlive a reload: kept in localStorage per tileset (the page's `tileset` parameter). */
const KEY = () => `mpt-building-edits:${typeof location === 'undefined' ? '' : new URLSearchParams(location.search).get('tileset') ?? 'default'}`

export function loadEdits(storage: Pick<Storage, 'getItem'> | undefined = globalThis.localStorage) {
  try {
    const raw = storage?.getItem(KEY())
    if (!raw) return
    const saved = JSON.parse(raw) as { edits?: Record<string, BuildingEdit>; pivots?: Record<string, [number, number, number]> }
    if (saved.edits && typeof saved.edits === 'object') useBuildingEdits.setState({ edits: saved.edits, pivots: saved.pivots ?? {} })
  } catch {
    // a broken entry is ignored, not fatal
  }
}

if (typeof window !== 'undefined' && globalThis.localStorage) {
  loadEdits()
  useBuildingEdits.subscribe((s, prev) => {
    if (s.edits === prev.edits && s.pivots === prev.pivots) return
    try {
      if (Object.keys(s.edits).length) localStorage.setItem(KEY(), JSON.stringify({ edits: s.edits, pivots: s.pivots }))
      else localStorage.removeItem(KEY())
    } catch {
      // storage full or blocked: edits stay for this session only
    }
  })
}

if (import.meta.env.DEV && typeof window !== 'undefined') Object.assign(window, { __edits: useBuildingEdits })
