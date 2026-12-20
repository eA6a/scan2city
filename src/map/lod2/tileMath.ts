/** Web Mercator tile maths for the LoD2 layer: tile cover, priorities, per-tile matrices. */

export interface TileID {
  z: number
  x: number
  y: number
}

export const tileKey = (t: TileID) => `${t.z}/${t.x}/${t.y}`

const EARTH = 40_075_016.686

/** Mercator unit coordinates (0..1, y down) of a longitude/latitude. */
export function mercator(lon: number, lat: number): [number, number] {
  const l = (Math.max(-85.0511287798, Math.min(85.0511287798, lat)) * Math.PI) / 180
  return [(lon + 180) / 360, (1 - Math.log(Math.tan(l) + 1 / Math.cos(l)) / Math.PI) / 2]
}

export function latOfY(y: number): number {
  return (Math.atan(Math.sinh(Math.PI * (1 - 2 * y))) * 180) / Math.PI
}

/** Metres per Mercator unit at the latitude of `y`. */
export function metresPerUnit(y: number): number {
  return EARTH * Math.cos((latOfY(y) * Math.PI) / 180)
}

/** The tile's centre in Mercator units and the metres per unit there: the frame its LoD2 mesh is built in (x east, y north, z up, metres). */
export function tileFrame(t: TileID): { cx: number; cy: number; mpu: number } {
  const n = 2 ** t.z
  const cx = (t.x + 0.5) / n
  const cy = (t.y + 0.5) / n
  return { cx, cy, mpu: metresPerUnit(cy) }
}

/** Tile coordinates (0..extent) of a tile to its local metre frame. */
export function tileToLocal(t: TileID, extent: number): (gx: number, gy: number) => [number, number] {
  const n = 2 ** t.z
  const { cx, cy, mpu } = tileFrame(t)
  return (gx, gy) => [((t.x + gx / extent) / n - cx) * mpu, -((t.y + gy / extent) / n - cy) * mpu]
}

/** Column-major 4x4 multiply (a · b), float64. */
export function mul(a: ArrayLike<number>, b: ArrayLike<number>): Float64Array {
  const o = new Float64Array(16)
  for (let c = 0; c < 4; c++)
    for (let r = 0; r < 4; r++) {
      let s = 0
      for (let k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k]
      o[c * 4 + r] = s
    }
  return o
}

/**
 * Clip matrix of a tile's local metre frame: `world` maps Mercator units to clip space (MapLibre's
 * `defaultProjectionData.mainMatrix`); local (x east, y north, z up) metres become Mercator
 * (cx + x/mpu, cy - y/mpu, z/mpu). Composed in float64, so float32 vertices stay exact to the
 * millimetre at any zoom.
 */
export function tileMatrix(world: ArrayLike<number>, t: TileID): Float32Array {
  const { cx, cy, mpu } = tileFrame(t)
  const s = 1 / mpu
  // column-major: translate(cx, cy, 0) · scale(s, -s, s)
  const local = [s, 0, 0, 0, 0, -s, 0, 0, 0, 0, s, 0, cx, cy, 0, 1]
  return new Float32Array(mul(world, local))
}

/** Tiles at zoom z covering a Mercator box, nearest the centre first, at most `max`. */
export function coverBox(z: number, box: [number, number, number, number], centre: [number, number], max = 256): TileID[] {
  const n = 2 ** z
  const c = (v: number) => Math.max(0, Math.min(n - 1, Math.floor(v * n)))
  const [x0, x1, y0, y1] = [c(box[0]), c(box[2]), c(box[1]), c(box[3])]
  const out: (TileID & { d: number })[] = []
  for (let x = x0; x <= x1; x++)
    for (let y = y0; y <= y1; y++) {
      const d = Math.hypot((x + 0.5) / n - centre[0], (y + 0.5) / n - centre[1])
      out.push({ z, x, y, d })
    }
  out.sort((a, b) => a.d - b.d)
  return out.slice(0, max).map(({ z, x, y }) => ({ z, x, y }))
}

export function parentOf(t: TileID, z: number): TileID {
  const k = t.z - z
  return { z, x: t.x >> k, y: t.y >> k }
}

/**
 * Load priority (lower first): screen-space error grows as a tile is coarser than the view
 * needs, so it is weighted by distance to the view centre in tile widths.
 */
export function priority(t: TileID, viewZoom: number, centre: [number, number]): number {
  const n = 2 ** t.z
  const d = Math.hypot((t.x + 0.5) / n - centre[0], (t.y + 0.5) / n - centre[1]) * n
  const sse = 2 ** Math.max(0, viewZoom - t.z)
  return d / sse
}
