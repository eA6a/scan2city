/**
 * One visibility state per building id, shared by every view: hidden buildings and an isolated
 * one. The 3D model drops their triangles; the LoD2 map gets a style filter.
 */
import type * as THREE from 'three'
import { create } from 'zustand'

/** what draws a building in 3D: the LiDAR mesh, LoD2 from attributes, or LoD2 only where LiDAR is thin */
export type BuildingModel = 'lidar' | 'hybrid' | 'lod2'

interface VisState {
  hidden: string[]
  isolated: string | null
  model: BuildingModel
  /** hybrid: LiDAR points per m² of footprint below which LoD2 replaces the mesh */
  minDensity: number
  /** ids drawn as LoD2 in 3D (derived from model, density and the footprints' attributes) */
  swapped: Set<string>
  setModel: (m: BuildingModel) => void
  setMinDensity: (d: number) => void
  hide: (id: string) => void
  show: (id: string) => void
  isolate: (id: string | null) => void
  reset: () => void
}

export const useBuildingVis = create<VisState>((set) => ({
  hidden: [],
  isolated: null,
  model: 'lidar',
  minDensity: 12,
  swapped: new Set(),
  setModel: (model) => set({ model }),
  setMinDensity: (minDensity) => set({ minDensity }),
  hide: (id) => set((s) => (s.hidden.includes(id) ? s : { hidden: [...s.hidden, id], isolated: s.isolated === id ? null : s.isolated })),
  show: (id) => set((s) => ({ hidden: s.hidden.filter((h) => h !== id) })),
  isolate: (isolated) => set({ isolated }),
  reset: () => set({ hidden: [], isolated: null }),
}))

/** Visibility of one representation: LiDAR meshes step aside for swapped buildings, LoD2 meshes only draw those. */
export function shownIn(id: string, mesh: THREE.Object3D, s: Pick<VisState, 'hidden' | 'isolated' | 'swapped'>): boolean {
  return isShown(id, s) && (mesh.userData.lod2 ? s.swapped.has(id) : !s.swapped.has(id))
}

export function isShown(id: string, s: Pick<VisState, 'hidden' | 'isolated'>): boolean {
  return s.isolated != null ? id === s.isolated : !s.hidden.includes(id)
}

/** Roof shapes the LoD2 generator builds (anything else would fall back to a flat roof). */
const BUILDABLE = new Set(['flat', 'skillion', 'gabled', 'hipped', 'pyramidal', 'half-hipped', 'mansard'])

/**
 * Should LoD2 draw this building instead of its LiDAR mesh? `lod2`: always. `hybrid`: only where
 * the mesh is weakly supported (few points per m²) and the LoD2 parameters are trustworthy
 * (a buildable roof shape that fits the points within 0.5 m).
 */
export function lod2Wanted(p: Record<string, unknown>, model: BuildingModel, minDensity: number): boolean {
  if (model === 'lidar') return false
  if (model === 'lod2') return true
  const pts = Number(p.points)
  const area = Number(p.footprint_m2)
  if (!(pts >= 0) || !(area > 0)) return false
  const rmse = Number(p['roof:fit_rmse'])
  return pts / area < minDensity && BUILDABLE.has(String(p['roof:shape'])) && (!Number.isFinite(rmse) || rmse <= 0.5)
}

/** MapLibre filter for the LoD2 layer (null: everything). */
export function lod2Filter(s: Pick<VisState, 'hidden' | 'isolated'>): unknown {
  const id = ['to-string', ['get', 'id']]
  if (s.isolated != null) return ['==', id, s.isolated]
  if (s.hidden.length) return ['!', ['in', id, ['literal', s.hidden]]]
  return null
}

/**
 * Hide buildings in MPT3D meshes without touching groups or materials: a hidden building's
 * triangles collapse to a point in the index buffer (zero area: not drawn, not hit by rays).
 * The original index is kept on the mesh, so showing it again restores it exactly.
 */
export function applyBuildingVis(root: THREE.Object3D, shown: (id: string, mesh: THREE.Mesh) => boolean): number {
  let hiddenTris = 0
  root.traverse((o) => {
    const m = o as THREE.Mesh
    const ids = m.userData.featureIds as ArrayLike<number> | undefined
    const col = (m.userData.features as { columns?: Record<string, ArrayLike<unknown>> } | undefined)?.columns?.building_id
    const index = m.geometry?.index
    if (!ids || !col || !index) return
    const orig = (m.userData.origIndex ??= (index.array as Uint32Array).slice()) as Uint32Array
    const idx = index.array as Uint32Array
    let changed = false
    for (let i = 0; i + 2 < orig.length; i += 3) {
      const b = col[ids[orig[i]]]
      const on = b == null || shown(String(b), m)
      if (!on) hiddenTris++
      for (let k = 0; k < 3; k++) {
        const want = on ? orig[i + k] : orig[i]
        if (idx[i + k] !== want) {
          idx[i + k] = want
          changed = true
        }
      }
    }
    if (changed) index.needsUpdate = true
  })
  return hiddenTris
}

if (import.meta.env.DEV && typeof window !== 'undefined') Object.assign(window, { __vis: useBuildingVis })
