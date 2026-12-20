/** Select a building and bring it into view, in whichever view is active (search, annotation queue). */
import type { Feature } from '../map/ValidationPanel'
import { useGis } from '../gis/gis'
import { centreOf } from './buildings'
import { enToFrame, lonLatToEN, SCENE_PER_METRE } from './geo'
import { cameraBridge, useWorkspace } from './useWorkspace'

export function focusBuilding(id: string, f: Feature) {
  const ws = useWorkspace.getState()
  const [lon, lat] = centreOf(f.geometry)
  useGis.getState().select(null)
  ws.select({ source: 'lod2', id, props: f.properties })
  const pose = cameraBridge.get?.()
  if (ws.view === '3d' && ws.anchor && pose && cameraBridge.set) {
    const [x, z] = enToFrame(ws.anchor, ...lonLatToEN(ws.anchor, lon, lat))
    cameraBridge.set({ ...pose, target: [x * SCENE_PER_METRE, pose.target[1], z * SCENE_PER_METRE], dist: Math.min(pose.dist, 9) })
  } else ws.flyTo(lon, lat)
}
