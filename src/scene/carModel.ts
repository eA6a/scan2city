import * as THREE from 'three'
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js'

/**
 * A small but believable car, front = +z. Split into parts that share one transform,
 * so traffic can instance each part (paint, glass, tyres, head- and tail-lights).
 */
const box = (w: number, h: number, d: number, x: number, y: number, z: number) => new THREE.BoxGeometry(w, h, d).translate(x, y, z)

export const carGeometry = (() => {
  const body = mergeGeometries([
    box(0.2, 0.06, 0.4, 0, 0.055, 0), // chassis
    box(0.19, 0.03, 0.12, 0, 0.098, 0.13), // bonnet
    box(0.19, 0.03, 0.08, 0, 0.098, -0.15), // boot
    box(0.164, 0.012, 0.17, 0, 0.172, -0.025), // roof
  ])!
  const glass = box(0.172, 0.064, 0.19, 0, 0.134, -0.025)
  const wheel = (x: number, z: number) => new THREE.CylinderGeometry(0.036, 0.036, 0.032, 10).rotateZ(Math.PI / 2).translate(x, 0.036, z)
  const wheels = mergeGeometries([wheel(0.098, 0.13), wheel(-0.098, 0.13), wheel(0.098, -0.13), wheel(-0.098, -0.13)])!
  const head = mergeGeometries([box(0.045, 0.02, 0.012, 0.064, 0.068, 0.2), box(0.045, 0.02, 0.012, -0.064, 0.068, 0.2)])!
  const tail = mergeGeometries([box(0.045, 0.018, 0.012, 0.066, 0.07, -0.2), box(0.045, 0.018, 0.012, -0.066, 0.07, -0.2)])!
  // soft dark patch under the car: a contact shadow that moves with it at no shadow-pass cost
  const shadow = new THREE.PlaneGeometry(0.26, 0.46).rotateX(-Math.PI / 2).translate(0, -0.068, 0)
  return { body, glass, wheels, head, tail, shadow }
})()

export const carMaterials = {
  paint: new THREE.MeshStandardMaterial({ color: '#ffffff', metalness: 0.45, roughness: 0.32 }),
  glass: new THREE.MeshStandardMaterial({ color: '#1f2a33', metalness: 0.8, roughness: 0.08 }),
  tyre: new THREE.MeshStandardMaterial({ color: '#1c1c1d', roughness: 0.9 }),
  head: new THREE.MeshStandardMaterial({ color: '#fff6e0', emissive: '#fff1d0', emissiveIntensity: 2.2 }),
  tail: new THREE.MeshStandardMaterial({ color: '#ff3a24', emissive: '#ff2a14', emissiveIntensity: 1.6 }),
  shadow: new THREE.MeshBasicMaterial({ color: '#000000', transparent: true, opacity: 0.28, depthWrite: false, alphaMap: contactAlpha() }),
}

/** Radial falloff so the contact shadow has soft edges. */
function contactAlpha() {
  const c = document.createElement('canvas')
  c.width = c.height = 64
  const g = c.getContext('2d')!
  const grad = g.createRadialGradient(32, 32, 4, 32, 32, 32)
  grad.addColorStop(0, '#ffffff')
  grad.addColorStop(1, '#000000')
  g.fillStyle = grad
  g.fillRect(0, 0, 64, 64)
  return new THREE.CanvasTexture(c)
}

export const CAR_PAINTS = ['#f4f2ee', '#e9e9e9', '#1f2328', '#9aa3ad', '#b8352b', '#2f5f8a', '#d9cfba', '#3d4a3f', '#f4f2ee', '#6b7480', '#c9a227', '#ffffff']

type Part = { geometry: THREE.BufferGeometry; material: THREE.Material; tint?: boolean }

/**
 * A fleet of cars drawn with one InstancedMesh per model part. Each frame, `put` places car slot `slot` with a model
 * chosen by `pick` (a 0..1 hash): instances are packed per model, so hidden slots cost nothing.
 * With real models (street kit) each model is one part plus the shared contact shadow; the procedural car is the fallback.
 */
export class CarFleet {
  readonly group = new THREE.Group()
  private readonly models: THREE.InstancedMesh[][]
  private readonly used: number[]

  constructor(max: number, kit: { geometry: THREE.BufferGeometry; material: THREE.Material }[] | null) {
    const shadow: Part = { geometry: carGeometry.shadow, material: carMaterials.shadow }
    const models: Part[][] = kit?.length
      ? kit.map((p) => [{ ...p, tint: true }, shadow])
      : [
          [
            { geometry: carGeometry.body, material: carMaterials.paint, tint: true },
            { geometry: carGeometry.glass, material: carMaterials.glass },
            { geometry: carGeometry.wheels, material: carMaterials.tyre },
            { geometry: carGeometry.head, material: carMaterials.head },
            { geometry: carGeometry.tail, material: carMaterials.tail },
            shadow,
          ],
        ]
    this.models = models.map((parts) =>
      parts.map((p) => {
        const im = new THREE.InstancedMesh(p.geometry, p.material, max)
        // moving: no shadow-map casting (shadows are static); the contact shadow follows instead
        im.castShadow = false
        im.frustumCulled = false
        im.count = 0
        im.userData.tint = !!p.tint
        if (p.tint) im.setColorAt(0, new THREE.Color())
        this.group.add(im)
        return im
      }),
    )
    this.used = models.map(() => 0)
  }

  begin() {
    this.used.fill(0)
  }

  put(pick: number, matrix: THREE.Matrix4, paint: THREE.Color) {
    const m = Math.min(this.models.length - 1, Math.floor(pick * this.models.length))
    const i = this.used[m]++
    for (const im of this.models[m]) {
      if (i >= im.instanceMatrix.count) continue
      im.setMatrixAt(i, matrix)
      if (im.userData.tint) im.setColorAt(i, paint)
    }
  }

  end() {
    this.models.forEach((parts, m) => {
      for (const im of parts) {
        im.count = this.used[m]
        im.instanceMatrix.needsUpdate = true
        if (im.instanceColor) im.instanceColor.needsUpdate = true
      }
    })
  }

  dispose() {
    for (const parts of this.models) for (const im of parts) im.dispose()
  }
}
