import * as THREE from 'three'
import { DRACOLoader } from 'three/examples/jsm/loaders/DRACOLoader.js'
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js'
import { MeshoptDecoder } from 'three/examples/jsm/libs/meshopt_decoder.module.js'

/** Draco decoder ships with the app (public/draco), so compressed models load offline. */
export const DRACO_PATH = `${import.meta.env.BASE_URL}draco/`

let loader: GLTFLoader | null = null
export function gltfLoader() {
  if (loader) return loader
  const draco = new DRACOLoader()
  draco.setDecoderPath(DRACO_PATH)
  loader = new GLTFLoader()
  loader.setDRACOLoader(draco)
  loader.setMeshoptDecoder(MeshoptDecoder)
  return loader
}

export interface ModelStats {
  triangles: number
  meshes: number
  /** Bounding box size in model units (usually metres). */
  size: [number, number, number]
}

export function modelStats(root: THREE.Object3D): ModelStats {
  let triangles = 0
  let meshes = 0
  root.updateMatrixWorld(true)
  root.traverse((o) => {
    const m = o as THREE.Mesh
    if (!m.isMesh || !m.geometry) return
    meshes++
    const g = m.geometry
    triangles += (g.index ? g.index.count : g.attributes.position.count) / 3
  })
  const s = new THREE.Box3().setFromObject(root).getSize(new THREE.Vector3())
  return { triangles: Math.round(triangles), meshes, size: [s.x, s.y, s.z] }
}

/** Parse a model file the booth team picked, to check it before it goes in the pack. */
export async function inspectModel(file: Blob): Promise<ModelStats> {
  const buf = await file.arrayBuffer()
  const gltf = await gltfLoader().parseAsync(buf, '')
  return modelStats(gltf.scene)
}

/** Warnings worth showing before a model goes on a booth PC. */
export function modelWarnings(stats: ModelStats, bytes: number): string[] {
  const out: string[] = []
  if (stats.triangles > 600_000) out.push('Very heavy model ({n} triangles): simplify or compress it so the booth stays smooth')
  else if (stats.triangles > 250_000) out.push('Heavy model ({n} triangles): fine on a gaming PC, may stutter on weaker ones')
  if (bytes > 60 * 1024 * 1024) out.push('Large file: compress textures (KTX2/WebP) and meshes (Draco/Meshopt)')
  const [x, y, z] = stats.size
  if (Math.max(x, y, z) > 2000) out.push('The model is huge: it was probably exported in millimetres or centimetres')
  if (Math.max(x, y, z) < 1) out.push('The model is tiny: it was probably exported in kilometres or with a wrong unit')
  return out
}
