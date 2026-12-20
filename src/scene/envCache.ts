/**
 * Reflected-sky environment maps, cached. The sky for glass/paint/terrain reflections is a tiny
 * scene of emissive shapes (zenith, horizon band, ground, sun disc) prefiltered with PMREM.
 * Rebuilding it on every sun step (time-of-day playback) costs a cube render + prefilter per
 * frame; here the sun is quantised (azimuth 10°, elevation 3°) and each (sun, colours) key is
 * built once and kept in a small LRU, so a played day settles into texture swaps. The next keys
 * along the day can be warmed in idle time.
 */
import * as THREE from 'three'

export interface EnvLook {
  zenith: string
  horizon: string
  ground: string
  sun: string
  skyMid: string
}

const AZ_STEP = 15
const EL_STEP = 4
/** below this elevation the sky no longer changes: one night key */
const NIGHT_EL = -8
const CAP = 96
/** cube face size: blurred sky reflections need little (64 → ~0.4 MB per map, CAP maps ≈ 40 MB) */
const SIZE = 64

/** PMREM cube-UV atlas of SIZE: 3·max(SIZE, 112) × 4·SIZE texels, RGBA half float. */
export const estimateMapBytes = () => 3 * Math.max(SIZE, 112) * 4 * SIZE * 8
export const ENV_MAX_MAPS = CAP

/** Quantised sun direction (y up) as [azimuth°, elevation°] buckets. */
export function quantiseSun(sun: readonly number[]): [number, number] {
  const az = (Math.atan2(sun[0], -sun[2]) * 180) / Math.PI
  const el = (Math.asin(Math.max(-1, Math.min(1, sun[1]))) * 180) / Math.PI
  return [(((Math.round(az / AZ_STEP) * AZ_STEP) % 360) + 360) % 360, Math.max(-90, Math.min(90, Math.round(el / EL_STEP) * EL_STEP))]
}

/** Colour snapped to 16 levels per channel: imperceptible in a blurred reflection, keeps keys few. */
export function snapColour(c: string): string {
  const v = new THREE.Color(c)
  const q = (x: number) => Math.round(x * 15) / 15
  return '#' + new THREE.Color(q(v.r), q(v.g), q(v.b)).getHexString()
}

function snapLook(l: EnvLook): EnvLook {
  return { zenith: snapColour(l.zenith), horizon: snapColour(l.horizon), ground: snapColour(l.ground), sun: snapColour(l.sun), skyMid: snapColour(l.skyMid) }
}

/**
 * Key of a reflected sky. With a `tag` (preset + weather: what the colours are a function of,
 * besides the sun) the key is the sun bucket and the tag only, so colour drift inside a bucket
 * never makes a new map. Without a tag the snapped colours are part of the key.
 */
export function envKey(sun: readonly number[], look: EnvLook, tag?: string): string {
  const [az, el] = quantiseSun(sun)
  const where = el < NIGHT_EL ? 'night' : `${az}|${el}`
  if (tag != null) return `${where}|${tag}`
  const l = snapLook(look)
  return `${where}|${l.zenith}|${l.horizon}|${l.ground}|${l.sun}|${l.skyMid}`
}

function quad(color: string, intensity: number, w: number, h: number, circle = false) {
  const g = circle ? new THREE.CircleGeometry(0.5, 32) : new THREE.PlaneGeometry(1, 1)
  const m = new THREE.MeshBasicMaterial({ color: new THREE.Color(color).multiplyScalar(intensity), side: THREE.DoubleSide, toneMapped: false })
  const mesh = new THREE.Mesh(g, m)
  mesh.scale.set(w, h, 1)
  return mesh
}

function skyScene(sun: readonly number[], look: EnvLook): THREE.Scene {
  const s = new THREE.Scene()
  s.background = new THREE.Color(look.skyMid)
  const zen = quad(look.zenith, 1.6, 80, 80)
  zen.position.set(0, 30, 0)
  zen.rotation.x = Math.PI / 2
  const ring = new THREE.Mesh(new THREE.RingGeometry(0.5, 1, 64), new THREE.MeshBasicMaterial({ color: new THREE.Color(look.horizon).multiplyScalar(1.2), side: THREE.DoubleSide, toneMapped: false }))
  ring.scale.setScalar(60)
  ring.position.set(0, 2, 0)
  ring.rotation.x = Math.PI / 2
  const ground = quad(look.ground, 0.4, 80, 80)
  ground.position.set(0, -10, 0)
  ground.rotation.x = -Math.PI / 2
  s.add(zen, ring, ground)
  if (sun[1] > -0.05) {
    // the bucket centre, so every sun in the bucket sees the same disc
    const [az, el] = quantiseSun(sun).map((d) => (d * Math.PI) / 180)
    const disc = quad(look.sun, 14, 6, 6, true)
    disc.position.set(Math.sin(az) * Math.cos(el) * 30, Math.sin(el) * 30, -Math.cos(az) * Math.cos(el) * 30)
    disc.lookAt(0, 0, 0)
    s.add(disc)
  }
  return s
}

function disposeScene(s: THREE.Scene) {
  s.traverse((o) => {
    const m = o as THREE.Mesh
    m.geometry?.dispose()
    ;(m.material as THREE.Material | undefined)?.dispose()
  })
}

export class EnvCache {
  private pmrem: THREE.PMREMGenerator
  private map = new Map<string, THREE.WebGLRenderTarget>()
  hits = 0
  misses = 0
  buildMs = 0
  /** most maps kept (the shared GPU budget lowers it, see `capBytes`) */
  cap = CAP
  /** bytes of one map (measured on the first build) */
  mapBytes = 0

  /** GPU bytes held now */
  get bytes() {
    return this.map.size * this.mapBytes
  }

  /** Fit the cache in `bytes`: fewer maps, oldest dropped first (the live one always stays). */
  capBytes(bytes: number) {
    const per = this.mapBytes || estimateMapBytes()
    this.cap = Math.max(2, Math.min(CAP, Math.floor(bytes / per)))
    this.trim()
  }

  private trim() {
    while (this.map.size > this.cap) {
      const [k, old] = this.map.entries().next().value as [string, THREE.WebGLRenderTarget]
      this.map.delete(k)
      old.dispose()
    }
  }

  constructor(gl: THREE.WebGLRenderer) {
    this.pmrem = new THREE.PMREMGenerator(gl)
  }

  get size() {
    return this.map.size
  }

  get(sun: readonly number[], look: EnvLook, tag?: string): THREE.Texture {
    const key = envKey(sun, look, tag)
    const hit = this.map.get(key)
    if (hit) {
      this.hits++
      // LRU: most recent last
      this.map.delete(key)
      this.map.set(key, hit)
      return hit.texture
    }
    this.misses++
    const t0 = performance.now()
    const scene = skyScene(sun, snapLook(look))
    const rt = this.pmrem.fromScene(scene, 0, 0.1, 200, { size: SIZE } as never)
    disposeScene(scene)
    this.buildMs += performance.now() - t0
    this.map.set(key, rt)
    if (!this.mapBytes) this.mapBytes = rt.width * rt.height * 8 // RGBA half float
    this.trim()
    return rt.texture
  }

  /** build a key ahead of time (idle), without touching LRU order of the live one */
  warm(sun: readonly number[], look: EnvLook, tag?: string) {
    if (!this.map.has(envKey(sun, look, tag))) this.get(sun, look, tag)
  }

  dispose() {
    for (const rt of this.map.values()) rt.dispose()
    this.map.clear()
    this.pmrem.dispose()
  }
}
