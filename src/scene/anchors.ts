/**
 * Nested anchors and relative-to-centre (RTC) placement.
 *
 * GPUs store vertex positions as float32 (24-bit mantissa): a vertex 50 km from the origin only
 * resolves to ~4 mm, and composing large offsets on the GPU makes geometry jitter as the camera
 * moves. Instead:
 * - a tree of anchors (root geodetic anchor -> tileset / dataset frame -> per-chunk anchors) holds
 *   every offset in float64 on the CPU (plain JS numbers);
 * - geometry stores positions relative to its own (nearby) anchor, so its float32 values stay small;
 * - the object's matrix is composed from the anchor chain in float64. three.js multiplies
 *   `camera.matrixWorldInverse * object.matrixWorld` in float64 on the CPU before upload, so the
 *   GPU only ever sees the camera-relative modelView with small numbers. `cameraRelativeMatrix`
 *   gives that product explicitly for custom shaders / a camera kept at the origin.
 *
 * Transforms are what the scene uses: translation, rotation about +y, uniform scale (three's
 * position / rotation-y / scale order: parent = offset + R(rotY) * scale * local).
 */
import * as THREE from 'three'

export type Vec3 = [number, number, number]

export interface AnchorTransform {
  offset: Vec3
  /** radians about +y, three.js convention */
  rotationY: number
  scale: number
}

export class AnchorNode {
  readonly parent: AnchorNode | null
  offset: Vec3
  rotationY: number
  scale: number
  readonly name: string

  constructor(parent: AnchorNode | null, t: Partial<AnchorTransform> = {}, name = '') {
    this.parent = parent
    this.offset = t.offset ? [...t.offset] : [0, 0, 0]
    this.rotationY = t.rotationY ?? 0
    this.scale = t.scale ?? 1
    this.name = name
  }

  child(t: Partial<AnchorTransform> = {}, name = ''): AnchorNode {
    return new AnchorNode(this, t, name)
  }

  /** this anchor's frame expressed in the root frame (float64) */
  world(): AnchorTransform {
    if (!this.parent) return { offset: [...this.offset], rotationY: this.rotationY, scale: this.scale }
    const p = this.parent.world()
    return { offset: applyTransform(p, this.offset), rotationY: p.rotationY + this.rotationY, scale: p.scale * this.scale }
  }

  /** a point given relative to this anchor, in the root frame (float64) */
  toRoot(local: Vec3): Vec3 {
    return applyTransform(this.world(), local)
  }

  /** a root-frame point relative to this anchor (float64) */
  fromRoot(p: Vec3): Vec3 {
    const w = this.world()
    const dx = (p[0] - w.offset[0]) / w.scale
    const dy = (p[1] - w.offset[1]) / w.scale
    const dz = (p[2] - w.offset[2]) / w.scale
    const c = Math.cos(w.rotationY)
    const s = Math.sin(w.rotationY)
    return [c * dx - s * dz, dy, s * dx + c * dz]
  }
}

export function applyTransform(t: AnchorTransform, p: Vec3): Vec3 {
  const c = Math.cos(t.rotationY)
  const s = Math.sin(t.rotationY)
  const x = p[0] * t.scale
  const y = p[1] * t.scale
  const z = p[2] * t.scale
  return [t.offset[0] + c * x + s * z, t.offset[1] + y, t.offset[2] - s * x + c * z]
}

/** Matrix4 (elements are float64) placing an anchor's local frame in the root frame. */
export function anchorMatrix(node: AnchorNode, out = new THREE.Matrix4()): THREE.Matrix4 {
  const w = node.world()
  return composeMatrix(w, [0, 0, 0], out)
}

/**
 * The anchor's frame relative to an eye position given in the root frame: translation is
 * (anchor - eye) computed in float64, so the result has small numbers near the camera.
 */
export function cameraRelativeMatrix(node: AnchorNode, eye: Vec3, out = new THREE.Matrix4()): THREE.Matrix4 {
  return composeMatrix(node.world(), eye, out)
}

function composeMatrix(w: AnchorTransform, eye: Vec3, out: THREE.Matrix4): THREE.Matrix4 {
  const c = Math.cos(w.rotationY) * w.scale
  const s = Math.sin(w.rotationY) * w.scale
  // prettier-ignore
  return out.set(
    c, 0, s, w.offset[0] - eye[0],
    0, w.scale, 0, w.offset[1] - eye[1],
    -s, 0, c, w.offset[2] - eye[2],
    0, 0, 0, 1,
  )
}

/**
 * Give an Object3D the anchor's placement, composed in float64. The object must sit directly
 * under the root frame's Object3D (e.g. the scene). Visible result equals nested position /
 * rotation-y / scale groups, without float32 vertex data carrying the large offsets.
 */
export function applyAnchor(obj: THREE.Object3D, node: AnchorNode): void {
  obj.matrixAutoUpdate = false
  anchorMatrix(node, obj.matrix)
  obj.matrix.decompose(obj.position, obj.quaternion, obj.scale)
  obj.matrixWorldNeedsUpdate = true
}

/**
 * Split root-relative (or parent-relative) float64 positions into a local anchor at their centre
 * plus small float32 offsets: the RTC encoding for one tile / chunk.
 */
export function rebase(parent: AnchorNode, positions: ArrayLike<number>, name = ''): { anchor: AnchorNode; local: Float32Array } {
  const n = Math.floor(positions.length / 3)
  const min: Vec3 = [Infinity, Infinity, Infinity]
  const max: Vec3 = [-Infinity, -Infinity, -Infinity]
  for (let i = 0; i < n; i++) {
    for (let k = 0; k < 3; k++) {
      const v = positions[i * 3 + k]
      if (v < min[k]) min[k] = v
      if (v > max[k]) max[k] = v
    }
  }
  const centre: Vec3 = n ? [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2] : [0, 0, 0]
  const local = new Float32Array(n * 3)
  for (let i = 0; i < n * 3; i++) local[i] = positions[i] - centre[i % 3]
  return { anchor: parent.child({ offset: centre }, name), local }
}
