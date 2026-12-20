import * as THREE from 'three'
import { describe, expect, it } from 'vitest'

import { AnchorNode, anchorMatrix, applyAnchor, cameraRelativeMatrix, rebase, type Vec3 } from './anchors'

const f32 = Math.fround

describe('anchors', () => {
  it('composes like nested three.js groups', () => {
    const root = new AnchorNode(null, { offset: [3, 0.5, -2], rotationY: 0.3, scale: 0.1 })
    const inner = root.child({ offset: [1200, 4, -800], rotationY: -0.7 })
    const outer = new THREE.Group()
    outer.position.set(3, 0.5, -2)
    outer.rotation.y = 0.3
    outer.scale.setScalar(0.1)
    const g = new THREE.Group()
    g.position.set(1200, 4, -800)
    g.rotation.y = -0.7
    outer.add(g)
    outer.updateMatrixWorld(true)
    const a = anchorMatrix(inner).elements
    g.matrixWorld.elements.forEach((v, i) => expect(a[i]).toBeCloseTo(v, 9))
    const p: Vec3 = [5, 6, 7]
    const q = new THREE.Vector3(...p).applyMatrix4(g.matrixWorld)
    const r = inner.toRoot(p)
    expect(r[0]).toBeCloseTo(q.x, 9)
    expect(r[2]).toBeCloseTo(q.z, 9)
    const back = inner.fromRoot(r)
    back.forEach((v, i) => expect(v).toBeCloseTo(p[i], 9))

    const obj = new THREE.Object3D()
    applyAnchor(obj, inner)
    obj.updateMatrixWorld(true)
    obj.matrixWorld.elements.forEach((v, i) => expect(v).toBeCloseTo(g.matrixWorld.elements[i], 9))
  })

  it('keeps sub-millimetre accuracy 50 km from the origin, where naive float32 does not', () => {
    const root = new AnchorNode(null)
    // a 1 m building with 0.3 mm detail, 50 km east / 30 km south of the tileset origin (metres)
    const base: Vec3 = [50_000.1234, 12.3456, 30_000.9876]
    const verts: number[] = []
    for (let i = 0; i < 20; i++) verts.push(base[0] + i * 0.0003, base[1] + i * 0.05, base[2] - i * 0.0007)
    const eye: Vec3 = [base[0] + 2, base[1] + 1.5, base[2] + 3] // camera a few metres away

    const { anchor, local } = rebase(root, verts, 'chunk')
    const mv = cameraRelativeMatrix(anchor, eye)
    // GPU side: matrix and vertices both float32
    const m = mv.elements.map(f32)
    let rtcErr = 0
    let naiveErr = 0
    for (let i = 0; i < 20; i++) {
      const truth = [verts[i * 3] - eye[0], verts[i * 3 + 1] - eye[1], verts[i * 3 + 2] - eye[2]]
      const [lx, ly, lz] = [local[i * 3], local[i * 3 + 1], local[i * 3 + 2]]
      const rtc = [f32(m[0] * lx + m[4] * ly + m[8] * lz + m[12]), f32(m[1] * lx + m[5] * ly + m[9] * lz + m[13]), f32(m[2] * lx + m[6] * ly + m[10] * lz + m[14])]
      // naive: absolute float32 vertex, float32 camera translation, subtraction on the GPU
      const naive = [0, 1, 2].map((k) => f32(f32(verts[i * 3 + k]) - f32(eye[k])))
      for (let k = 0; k < 3; k++) {
        rtcErr = Math.max(rtcErr, Math.abs(rtc[k] - truth[k]))
        naiveErr = Math.max(naiveErr, Math.abs(naive[k] - truth[k]))
      }
    }
    expect(rtcErr).toBeLessThan(1e-4) // < 0.1 mm
    expect(naiveErr).toBeGreaterThan(1e-3) // > 1 mm: float32 spacing at 50 km is ~3.9 mm
  })

  it('rebases around the chunk centre so local values are small', () => {
    const root = new AnchorNode(null)
    const { anchor, local } = rebase(root, [1e6, 0, 1e6, 1e6 + 10, 2, 1e6 - 10])
    expect(anchor.offset).toEqual([1e6 + 5, 1, 1e6 - 5])
    expect(Math.max(...Array.from(local, Math.abs))).toBeLessThanOrEqual(5)
  })
})
