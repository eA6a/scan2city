/**
 * One camera for both views. The 3D view (city-builder camera over a streamed tileset) and the
 * map view (MapLibre) describe the same place differently:
 * - 3D: a pose in scene units (tileset metres / 10): target, distance, polar and azimuth angles
 *   (camera-controls), in the tileset's frame, whose -z axis points `rotation` degrees clockwise
 *   from north;
 * - map: lon/lat of the centre, zoom (512 px tiles), bearing and pitch in degrees.
 * The conversion is a local tangent plane at the tileset origin (exact enough over a few km).
 */
export interface Anchor {
  lat: number
  lon: number
  /** degrees clockwise from north of the frame's -z axis */
  rotation: number
}

export interface Pose {
  target: [number, number, number]
  dist: number
  polar: number
  azimuth: number
}

export interface GeoCamera {
  lon: number
  lat: number
  zoom: number
  bearing: number
  pitch: number
}

/** scene units per metre, as tilesetPlacement draws a tileset without a site frame */
export const SCENE_PER_METRE = 0.1
const EARTH = 40075016.686
const M_PER_DEG = 111320
/** viewport height at which the map's zoom and the 3D distance are compared (MapLibre: fov 36.87°) */
const ALTITUDE_PER_HEIGHT = 1.5
const DEG = Math.PI / 180

/** metres east / north of the anchor, from tileset-frame metres (x right, z back) */
export function frameToEN(a: Anchor, x: number, z: number): [number, number] {
  const t = a.rotation * DEG
  const fwd = -z
  return [fwd * Math.sin(t) + x * Math.cos(t), fwd * Math.cos(t) - x * Math.sin(t)]
}

export function enToFrame(a: Anchor, e: number, n: number): [number, number] {
  const t = a.rotation * DEG
  const fwd = e * Math.sin(t) + n * Math.cos(t)
  const x = e * Math.cos(t) - n * Math.sin(t)
  return [x, -fwd]
}

export function enToLonLat(a: Anchor, e: number, n: number): [number, number] {
  return [a.lon + e / (M_PER_DEG * Math.cos(a.lat * DEG)), a.lat + n / M_PER_DEG]
}

export function lonLatToEN(a: Anchor, lon: number, lat: number): [number, number] {
  return [(lon - a.lon) * M_PER_DEG * Math.cos(a.lat * DEG), (lat - a.lat) * M_PER_DEG]
}

const metresPerPixel = (lat: number, zoom: number) => (EARTH * Math.cos(lat * DEG)) / (512 * 2 ** zoom)

export function poseToGeo(a: Anchor, p: Pose, viewportHeight: number): GeoCamera {
  const [e, n] = frameToEN(a, p.target[0] / SCENE_PER_METRE, p.target[2] / SCENE_PER_METRE)
  const [lon, lat] = enToLonLat(a, e, n)
  const metres = p.dist / SCENE_PER_METRE
  const zoom = Math.log2((EARTH * Math.cos(lat * DEG) * ALTITUDE_PER_HEIGHT * viewportHeight) / (512 * metres))
  // camera-controls: azimuth 0 looks along -z; positive turns the view to the left (counter-clockwise from above)
  const bearing = (((a.rotation - p.azimuth / DEG) % 360) + 540) % 360 - 180
  return { lon, lat, zoom, bearing, pitch: Math.min(85, Math.max(0, p.polar / DEG)) }
}

export function geoToPose(a: Anchor, g: GeoCamera, viewportHeight: number, groundY = 0): Pose {
  const [e, n] = lonLatToEN(a, g.lon, g.lat)
  const [x, z] = enToFrame(a, e, n)
  const metres = metresPerPixel(g.lat, g.zoom) * ALTITUDE_PER_HEIGHT * viewportHeight
  return {
    target: [x * SCENE_PER_METRE, groundY, z * SCENE_PER_METRE],
    dist: metres * SCENE_PER_METRE,
    polar: g.pitch * DEG,
    azimuth: (a.rotation - g.bearing) * DEG,
  }
}
