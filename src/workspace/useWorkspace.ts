/**
 * The workspace: one shell over every layer of a site, in two views (3D scene, MapLibre map).
 * Holds the view, the site, layer visibility, the shared camera, the selection and the active tool.
 * URL: `/?site=port-waikato&view=map` (old `tileset` / `gis` / `lod2` links keep working).
 */
import { create } from 'zustand'

import type { Anchor, GeoCamera, Pose } from './geo'

export type View = '3d' | 'map'
export type Tool = 'inspect' | 'annotate' | 'measure' | 'draw' | 'push'
export type LayerId = 'model3d' | 'gis' | 'lod2' | 'linzCheck' | 'basemap'
export type Lod2Theme = 'shape' | 'height' | 'fit'

export interface Selection {
  /** where it was picked: a GIS layer in 3D, the LoD2 map, a validation layer... */
  source: string
  /** building id when the feature is a building */
  id: string | null
  props: Record<string, unknown>
}

const params = new URLSearchParams(typeof location === 'undefined' ? '' : location.search)

/** Where a 3D view's camera can be read and set (registered by CityControls). */
export const cameraBridge: { get: (() => Pose | null) | null; set: ((p: Pose) => void) | null } = { get: null, set: null }

interface WorkspaceState {
  view: View
  layers: Record<LayerId, boolean>
  lod2Theme: Lod2Theme
  tool: Tool
  selection: Selection | null
  /** tileset origin of the 3D view: links the 3D pose to map coordinates */
  anchor: Anchor | null
  /** the camera both views agree on (written when leaving a view) */
  camera: GeoCamera | null
  layersOpen: boolean
  /** a place the active view should fly to (search); `n` makes repeats distinct */
  focus: { lon: number; lat: number; n: number } | null
  setView: (v: View) => void
  toggleLayer: (id: LayerId) => void
  setLod2Theme: (t: Lod2Theme) => void
  setTool: (t: Tool) => void
  select: (s: Selection | null) => void
  setAnchor: (a: Anchor) => void
  setCamera: (c: GeoCamera) => void
  setLayersOpen: (o: boolean) => void
  flyTo: (lon: number, lat: number) => void
}

function writeUrl(view: View) {
  if (typeof history === 'undefined') return
  const u = new URL(location.href)
  if (view === '3d') u.searchParams.delete('view')
  else u.searchParams.set('view', view)
  history.replaceState(history.state, '', u)
}

export const useWorkspace = create<WorkspaceState>((set) => ({
  view: params.get('view') === 'map' || params.has('lod2') ? 'map' : '3d',
  layers: { model3d: true, gis: params.has('gis'), lod2: true, linzCheck: false, basemap: true },
  lod2Theme: 'shape',
  tool: 'inspect',
  selection: null,
  anchor: null,
  camera: null,
  layersOpen: true,
  focus: null,
  setView: (view) =>
    set((s) => {
      if (s.view === view) return s
      writeUrl(view)
      return { view }
    }),
  toggleLayer: (id) => set((s) => ({ layers: { ...s.layers, [id]: !s.layers[id] } })),
  setLod2Theme: (lod2Theme) => set({ lod2Theme }),
  setTool: (tool) => set({ tool }),
  select: (selection) => set({ selection }),
  setAnchor: (anchor) => set({ anchor }),
  setCamera: (camera) => set({ camera }),
  setLayersOpen: (layersOpen) => set({ layersOpen }),
  flyTo: (lon, lat) => set((s) => ({ focus: { lon, lat, n: (s.focus?.n ?? 0) + 1 } })),
}))

if (import.meta.env.DEV && typeof window !== 'undefined') Object.assign(window, { __ws: useWorkspace, __camBridge: cameraBridge })
