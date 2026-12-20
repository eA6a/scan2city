/**
 * LoD2 buildings inside the 3D tileset, built in the browser by the same Rust generator the map
 * uses (WASM) from each footprint's attributes. Drawn for the ids in `useBuildingVis.swapped`
 * (LoD2 mode, or hybrid: where the LiDAR mesh is thin); the LiDAR mesh of those buildings steps
 * aside. Lives in the tileset's local frame (metres, y up), so it inherits its placement, and it
 * carries `featureIds` / `features` like an MPT3D mesh: clicks, hide/isolate and the inspector
 * work on it unchanged.
 */
import { useThree } from '@react-three/fiber'
import { useEffect, useState } from 'react'
import * as THREE from 'three'

import { shapeCode } from '../map/lod2/decode'
import { applyBuildingVis, lod2Wanted, shownIn, useBuildingVis } from '../workspace/buildingVis'
import { applyBuildingEdits, useBuildingEdits } from '../workspace/buildingEdits'
import { loadBuildings, loadParts } from '../workspace/buildings'
import { enToFrame, lonLatToEN, type Anchor } from '../workspace/geo'
import type { Feature } from '../map/ValidationPanel'

type Builder = { build(c: Float64Array, r: Uint32Array, f: Uint32Array, a: Float32Array, i: Uint32Array): { vertices(): Uint8Array; indices(): Uint32Array; levels(): Uint32Array; free(): void } }

let builder: Promise<Builder> | null = null
const loadBuilder = () =>
  (builder ??= import('../wasm/pkg/master_plan_wasm.js').then(async (m) => {
    await m.default()
    return new m.Lod2Builder(4096) as unknown as Builder
  }))

const STRIDE = 20
const ROOF: Record<string, string> = { flat: '#9a9a96', skillion: '#7d8b97', gabled: '#b5553c', hipped: '#a0603e', pyramidal: '#8c5a3c', 'half-hipped': '#a8573f', mansard: '#6f5d52' }
const WALL = new THREE.Color('#e9e2d6')
const num = (v: unknown, d = Number.NaN) => (typeof v === 'number' && Number.isFinite(v) ? v : d)

/** Footprints (lon/lat) + attributes -> one mesh in the tileset frame (metres). A building with parts is drawn by them, and stays one feature. */
export async function buildLod2Mesh(features: Feature[], anchor: Anchor, parts: Map<string, Feature[]> = new Map()): Promise<THREE.Mesh | null> {
  const b = await loadBuilder()
  const coords: number[] = []
  const ringLens: number[] = []
  const featureRings: number[] = []
  const attrs: number[] = []
  const ids: number[] = []
  const rows: Feature[] = []
  for (const f of features) {
    const drawn = parts.get(String(f.properties.id)) ?? [f]
    const polys = drawn.flatMap(({ geometry: g, properties }) => ((g.type === 'Polygon' ? [g.coordinates] : g.coordinates) as number[][][][]).map((poly) => ({ poly, p: properties })))
    for (const { poly, p } of polys) {
      let rings = 0
      for (const ring of poly) {
        const closed = ring.length > 1 && ring[0][0] === ring[ring.length - 1][0] && ring[0][1] === ring[ring.length - 1][1]
        const n = closed ? ring.length - 1 : ring.length
        if (n < 3) continue
        for (let k = 0; k < n; k++) coords.push(...lonLatToEN(anchor, ring[k][0], ring[k][1]))
        ringLens.push(n)
        rings++
      }
      if (!rings) continue
      featureRings.push(rings)
      attrs.push(num(p.height, num(p.height_m, 6)), num(p.min_height, 0), num(p['roof:height'], 0), num(p['roof:direction']), num(p['roof:angle']), shapeCode(p['roof:shape']), p['roof:orientation'] === 'across' ? 1 : 0, 0)
      ids.push(rows.length)
    }
    rows.push(f)
  }
  if (!ids.length) return null
  const out = b.build(Float64Array.from(coords), Uint32Array.from(ringLens), Uint32Array.from(featureRings), Float32Array.from(attrs), Uint32Array.from(ids))
  const v = out.vertices().slice()
  const index = out.indices().slice()
  const levels = Array.from(out.levels())
  out.free()
  const n = v.byteLength / STRIDE
  const dv = new DataView(v.buffer)
  const pos = new Float32Array(n * 3)
  const nor = new Float32Array(n * 3)
  const col = new Float32Array(n * 3)
  const fid = new Uint32Array(n)
  const c = new THREE.Color()
  for (let i = 0; i < n; i++) {
    const o = i * STRIDE
    const [e, nn, h] = [dv.getFloat32(o, true), dv.getFloat32(o + 4, true), dv.getFloat32(o + 8, true)]
    const row = dv.getUint32(o + 16, true)
    const ground = num(rows[row]?.properties.ground_elev_m, 0)
    const [x, z] = enToFrame(anchor, e, nn)
    pos.set([x, ground + h, z], i * 3)
    const [ne, nn2, nh] = [dv.getInt8(o + 12) / 127, dv.getInt8(o + 13) / 127, dv.getInt8(o + 14) / 127]
    const [nx, nz] = enToFrame({ ...anchor }, ne, nn2)
    nor.set([nx, nh, nz], i * 3)
    if (dv.getUint8(o + 15) === 0) c.set(ROOF[String(rows[row]?.properties['roof:shape'])] ?? '#9a9a96')
    else c.copy(WALL)
    col.set([c.r, c.g, c.b], i * 3)
    fid[i] = row
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.BufferAttribute(pos, 3))
  g.setAttribute('normal', new THREE.BufferAttribute(nor, 3))
  g.setAttribute('color', new THREE.BufferAttribute(col, 3))
  g.setIndex(new THREE.BufferAttribute(index, 1))
  g.computeBoundingSphere()
  const mesh = new THREE.Mesh(g, new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.85, side: THREE.DoubleSide }))
  mesh.name = 'lod2'
  mesh.castShadow = mesh.receiveShadow = true
  // the MPT3D feature-table shape: picking, hide/isolate and the inspector treat it like the LiDAR mesh
  const keys = ['height', 'roof:height', 'roof:shape', 'roof:direction', 'roof:fit_rmse', 'footprint_m2', 'points']
  const columns: Record<string, unknown[]> = { building_id: rows.map((r) => r.properties.id), source: rows.map(() => 'lod2') }
  for (const k of keys) columns[k] = rows.map((r) => r.properties[k] ?? null)
  mesh.userData = { lod2: true, featureIds: fid, features: { columns }, levels }
  return mesh
}

export function Lod2Buildings3D({ anchor }: { anchor: Anchor | null }) {
  const model = useBuildingVis((s) => s.model)
  const minDensity = useBuildingVis((s) => s.minDensity)
  const invalidate = useThree((s) => s.invalidate)
  const [mesh, setMesh] = useState<THREE.Mesh | null>(null)

  // which buildings LoD2 draws; the mesh holds all of them once, visibility does the rest
  useEffect(() => {
    let live = true
    void loadBuildings().then((all) => {
      if (!live) return
      const swapped = new Set<string>()
      for (const [id, f] of all) if (lod2Wanted(f.properties, model, minDensity)) swapped.add(id)
      useBuildingVis.setState({ swapped })
    })
    return () => {
      live = false
    }
  }, [model, minDensity])

  const any = model !== 'lidar'
  useEffect(() => {
    if (!any || !anchor || mesh) return
    let live = true
    void Promise.all([loadBuildings(), loadParts()])
      .then(([all, parts]) => buildLod2Mesh([...all.values()], anchor, parts))
      .then((m) => {
        if (!live || !m) return
        applyBuildingVis(m, (b, o) => shownIn(b, o, useBuildingVis.getState()))
        setMesh(m)
        invalidate()
      })
      .catch((e) => console.warn('LoD2 3D build failed', e))
    return () => {
      live = false
    }
  }, [any, anchor, mesh, invalidate])

  // edits made to the scanned buildings move their LoD2 models too (same ids, same frame)
  useEffect(() => {
    if (!mesh || !any) return
    const run = () => {
      const frame = mesh.parent
      if (!frame) return
      applyBuildingEdits(mesh, useBuildingEdits.getState(), frame)
      invalidate()
    }
    const t = setTimeout(run, 0)
    const off = useBuildingEdits.subscribe((s, prev) => s.edits !== prev.edits && run())
    return () => {
      clearTimeout(t)
      off()
    }
  }, [mesh, any, invalidate])

  useEffect(() => () => {
    mesh?.geometry.dispose()
    ;(mesh?.material as THREE.Material | undefined)?.dispose()
  }, [mesh])

  return mesh && any ? <primitive object={mesh} /> : null
}
