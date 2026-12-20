import { readFileSync } from 'node:fs'
import * as THREE from 'three'
import { describe, expect, it } from 'vitest'
import { initSync, decode_mpt_tile, MptRuntime } from '../wasm/pkg/master_plan_wasm.js'
import { buildTileObject, featureAt, parseGpuBuffer, typedView, type MptMeshLayer } from './gpu'
import { isMptUrl } from './loader'
import { unpackUpdate } from './runtime'
import { tilesetPlacement } from './tileset'

initSync({ module: readFileSync('src/wasm/pkg/master_plan_wasm_bg.wasm') })

const decode = (path: string) => {
  const out = decode_mpt_tile(readFileSync(path))
  return parseGpuBuffer(out.buffer as ArrayBuffer, out.byteOffset)
}

describe('MPT3D decoding (Rust/WASM) -> three.js', () => {
  it('decodes a shipped model with materials and textures', () => {
    const t = decode('public/models/mpt/heritage-hotel.mpt')
    const l = t.header.layers[0] as MptMeshLayer
    expect(l.kind).toBe('mesh')
    expect(l.indexCount / 3).toBe(40420)
    expect(l.materials.length).toBeGreaterThan(1)
    expect(l.textures.length).toBeGreaterThan(0)
    // texture payloads are real images (PNG / JPEG / WebP signatures)
    const head = typedView(t, l.textures[0]) as Uint8Array
    expect([0x89, 0xff, 0x52]).toContain(head[0])
    const group = buildTileObject(t)
    const mesh = group.children[0] as THREE.Mesh
    expect(mesh.geometry.getAttribute('position').count).toBe(l.vertexCount)
    expect((mesh.geometry.index as THREE.BufferAttribute).count).toBe(l.indexCount)
    // the layer transform puts quantized positions back to metres
    group.updateMatrixWorld(true)
    const box = new THREE.Box3().setFromObject(group)
    for (let k = 0; k < 3; k++) {
      expect(box.min.getComponent(k)).toBeCloseTo(l.bounds.min[k], 2)
      expect(box.max.getComponent(k)).toBeCloseTo(l.bounds.max[k], 2)
    }
  })

  it('decodes every builtin model', () => {
    for (const f of ['clinic', 'clubhouse', 'compound-gate', 'exhibition-centre', 'najdi-villa', 'office-tower', 'sales-pavilion', 'salmani-villas', 'souq', 'townhouses']) {
      const t = decode(`public/models/mpt/${f}.mpt`)
      const mesh = buildTileObject(t).children[0] as THREE.Mesh
      const n = mesh.geometry.getAttribute('normal')
      expect(n, f).toBeDefined()
      // unit normals after the inverse layer scale, like the renderer's normal matrix
      const v = new THREE.Vector3(n.getX(0), n.getY(0), n.getZ(0)).divide(mesh.scale).normalize()
      expect(v.length()).toBeCloseTo(1, 3)
    }
  })

  it('picks features and rejects garbage', () => {
    const t = decode('public/models/mpt/souq.mpt')
    const mesh = buildTileObject(t).children[0] as THREE.Mesh
    const hit = { object: mesh, face: { a: 0, b: 1, c: 2 } } as unknown as THREE.Intersection
    expect(featureAt(hit)).toMatchObject({ id: 0 })
    expect(() => decode_mpt_tile(new Uint8Array([1, 2, 3]))).toThrow()
  })
})

describe('tileset placement', () => {
  const frame = { lat: 24.834, lon: 46.68, rotation: 30, cellMeters: 10 }

  it('puts a tileset baked from the site exactly on it', () => {
    const p = tilesetPlacement({ crs: { origin: { lat: 24.834, lon: 46.68, h: 0 }, rotation: 30 } }, frame)
    expect(p.position.length()).toBeCloseTo(0, 9)
    expect(p.rotationY).toBeCloseTo(0, 9)
    expect(p.scale).toBe(0.1)
  })

  it('rotates true-north LiDAR into the street grid', () => {
    // origin 100 m east of the site, frame -z = true north
    const east = 100 / (111320 * Math.cos((24.834 * Math.PI) / 180))
    const p = tilesetPlacement({ crs: { origin: { lat: 24.834, lon: 46.68 + east, h: 612 }, rotation: 0 } }, frame)
    const o = new THREE.Object3D()
    o.position.copy(p.position)
    o.rotation.y = p.rotationY
    o.scale.setScalar(p.scale)
    o.updateMatrixWorld()
    // a point 50 m north of the LiDAR origin, in scene cells
    const q = new THREE.Vector3(0, 0, -50).applyMatrix4(o.matrixWorld)
    const a = (30 * Math.PI) / 180
    // expected: site-relative ENU (100 east, 50 north) = (x 100, z -50), then rotateToGrid(30 deg)
    expect(q.x).toBeCloseTo((100 * Math.cos(a) + -50 * Math.sin(a)) / 10, 3)
    expect(q.z).toBeCloseTo((-100 * Math.sin(a) + -50 * Math.cos(a)) / 10, 3)
  })

  it('recognises MPT3D urls', () => {
    expect(isMptUrl('/models/mpt/souq.mpt')).toBe(true)
    expect(isMptUrl('/tiles/narjis/tileset.json?v=2')).toBe(true)
    expect(isMptUrl('blob:http://x/abc')).toBe(false)
    expect(isMptUrl('/models/souq.glb')).toBe(false)
  })
})

describe('shared streaming runtime (Rust, same code as iOS / Android)', () => {
  const box = { min: [-10, 0, -10], max: [10, 20, 10] }
  const tileset = JSON.stringify({
    format: 'mpt-tileset',
    version: 1,
    name: 'chain',
    kind: 'model',
    crs: {},
    root: { bounds: box, error: 0.8, refine: 'replace', content: 'lod2.mpt', children: [{ bounds: box, error: 0.2, refine: 'replace', content: 'lod1.mpt', children: [{ bounds: box, error: 0, refine: 'replace', content: 'full.mpt' }] }] },
  })

  const step = (rt: MptRuntime, camera: THREE.PerspectiveCamera) => {
    camera.updateMatrixWorld()
    const vp = new THREE.Matrix4().multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse)
    const k = 1000 / (2 * Math.tan(THREE.MathUtils.degToRad(camera.fov) / 2))
    return unpackUpdate(new Uint32Array(rt.update(new Float64Array(vp.elements), new Float64Array(camera.position.toArray()), k, true)))
  }

  it('refines a three.js view from coarse to full detail, never leaving a hole', () => {
    const rt = new MptRuntime(tileset, 16, 384, 4)
    const camera = new THREE.PerspectiveCamera(60, 1, 0.1, 10000)
    camera.position.set(0, 10, 12)
    let u = step(rt, camera)
    expect([...u.visible]).toEqual([])
    expect([...u.load].map((id) => rt.content(id))).toEqual(['lod2.mpt', 'lod1.mpt'])
    for (const id of u.load) expect(rt.tile_loaded(id, 1000)).toBe(true)
    u = step(rt, camera)
    expect([...u.visible].map((id) => rt.content(id))).toEqual(['lod1.mpt'])
    for (const id of u.load) rt.tile_loaded(id, 1000)
    u = step(rt, camera)
    expect([...u.visible].map((id) => rt.content(id))).toEqual(['full.mpt'])
    // far away, the coarsest tile is enough
    camera.position.set(0, 10, 5000)
    expect([...step(rt, camera).visible].map((id) => rt.content(id))).toEqual(['lod2.mpt'])
    rt.free()
  })

  it('rejects files that are not MPT3D tilesets', () => {
    expect(() => new MptRuntime('{"format":"3d-tiles"}', 16, 384, 4)).toThrow()
  })
})
