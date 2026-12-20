import * as THREE from 'three'
import type { ModelRef } from '../exhibitor/pack'

export interface PreparedExhibitorModel {
  object: THREE.Object3D
  centre: THREE.Vector3
  minY: number
  scale: number
  height: number
  fitGeometry?: THREE.BufferGeometry
}

/** Apply the same plot fit used for rendering and prepare lightweight geometry for floor fitting. */
export function prepareExhibitorModel(scene: THREE.Object3D, model: ModelRef, footprint: [number, number], includeFitGeometry = true): PreparedExhibitorModel {
  const object = scene.clone(true)
  object.traverse((node) => {
    const mesh = node as THREE.Mesh
    if (!mesh.isMesh) return
    mesh.castShadow = true
    mesh.receiveShadow = true
    mesh.material = Array.isArray(mesh.material) ? mesh.material.map((material) => material.clone()) : mesh.material.clone()
  })
  object.updateMatrixWorld(true)

  const box = new THREE.Box3().setFromObject(object)
  if (box.isEmpty()) throw new Error('The model contains no visible geometry')
  const size = box.getSize(new THREE.Vector3())
  const centre = box.getCenter(new THREE.Vector3())
  const c = Math.abs(Math.cos(model.rot))
  const s = Math.abs(Math.sin(model.rot))
  const rw = size.x * c + size.z * s || 1
  const rd = size.x * s + size.z * c || 1
  const fit = model.fit === 'plot' ? Math.min((footprint[0] * 0.92) / rw, (footprint[1] * 0.92) / rd) : 0.1
  const scale = fit * model.scale
  const fitGeometry = includeFitGeometry ? createFitGeometry(object, centre, box.min.y, scale, model.rot) : undefined

  return { object, centre, minY: box.min.y, scale, height: size.y * scale, fitGeometry }
}

function createFitGeometry(object: THREE.Object3D, centre: THREE.Vector3, minY: number, scale: number, rotation: number) {
  const positions: number[] = []
  const cos = Math.cos(rotation)
  const sin = Math.sin(rotation)
  const vertex = new THREE.Vector3()

  object.traverse((node) => {
    const mesh = node as THREE.Mesh
    if (!mesh.isMesh || !mesh.geometry) return
    const source = mesh.geometry
    const attribute = source.getAttribute('position')
    if (!attribute) return
    const index = source.index
    const count = index ? index.count : attribute.count
    for (let i = 0; i < count; i++) {
      vertex.fromBufferAttribute(attribute, index ? index.getX(i) : i).applyMatrix4(mesh.matrixWorld)
      const x = (vertex.x - centre.x) * scale
      const z = (vertex.z - centre.z) * scale
      positions.push(x * cos + z * sin, (vertex.y - minY) * scale, -x * sin + z * cos)
    }
  })

  if (!positions.length) throw new Error('The model contains no renderable triangles')
  const geometry = new THREE.BufferGeometry()
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3))
  geometry.computeBoundingBox()
  return geometry
}
