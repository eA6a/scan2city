import * as THREE from 'three'
import { projector, rotateToGrid } from '../lib/osm'

/** tileset.json, as written by the `mpt` converter (rust/crates/mpt-format/src/tileset.rs). */
export interface MptTileNode {
  bounds: { min: [number, number, number]; max: [number, number, number] }
  /** Metres of error if drawn without its children (0 = full detail). */
  error: number
  refine?: 'add' | 'replace'
  content?: string
  children?: MptTileNode[]
}

export interface MptTileset {
  format: 'mpt-tileset'
  version: number
  name: string
  kind: 'model' | 'city' | 'lidar' | 'buildings' | 'mixed'
  crs: {
    origin?: { lat: number; lon: number; h: number }
    projected?: { epsg: number; origin: [number, number, number] }
    /** Degrees clockwise from north that the frame's -z axis points to. */
    rotation?: number
  }
  root: MptTileNode
  stats?: { tiles: number; bytes: number; triangles: number; points: number; features: number; sourceBytes: number }
}

export interface SceneFrame {
  lat: number
  lon: number
  /** Grid rotation, degrees clockwise from north (SiteMeta.rotation). */
  rotation: number
  cellMeters: number
}

/**
 * Where a tileset's local frame (metres, x east / y up / z south, rotated by crs.rotation) sits
 * in the scene (grid cells, rotated to the site's streets). Both frames rotate the same way as
 * three's rotation.y, so the whole transform is one yaw, one offset and one uniform scale.
 */
export function tilesetPlacement(ts: Pick<MptTileset, 'crs'>, frame: SceneFrame | null, yOffsetMetres = 0) {
  const cm = frame?.cellMeters ?? 10
  const tsRot = ts.crs.rotation ?? 0
  if (!frame || !ts.crs.origin) {
    return { position: new THREE.Vector3(0, yOffsetMetres / cm, 0), rotationY: 0, scale: 1 / cm }
  }
  const [dx, dz] = projector(frame.lat, frame.lon)(ts.crs.origin.lat, ts.crs.origin.lon)
  const [gx, gz] = rotateToGrid([dx, dz], frame.rotation)
  return {
    position: new THREE.Vector3(gx / cm, yOffsetMetres / cm, gz / cm),
    rotationY: THREE.MathUtils.degToRad(frame.rotation - tsRot),
    scale: 1 / cm,
  }
}
