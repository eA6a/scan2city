import * as THREE from 'three'
import { buildingCenter } from '../lib/grid'
import { findUnit, toPlate } from '../lib/inventory'
import { useStore } from '../store/useStore'
import { explorerFit, fitToLocal } from './explore/fit'
import type { Building } from '../lib/types'

/**
 * "The real view from your window": before a walk-through starts, the city is rendered once
 * into a cube map from the home's windows (floor height and orientation included). The tour
 * then uses it as the sky and reflections outside the windows.
 */

export interface CapturedView {
  size: number
  /** RGBA bytes for the six cube faces (+x, -x, +y, -y, +z, -z), linear colour. */
  faces: Uint8Array[]
  unitId: string
}

let last: CapturedView | null = null
export const capturedView = () => last
export const clearCapturedView = () => {
  last = null
}

export function captureView(gl: THREE.WebGLRenderer, scene: THREE.Scene, buildings: Building[], unitId: string, size = 512): CapturedView | null {
  last = null
  const hit = findUnit(buildings, unitId)
  if (!hit) return null
  const { inv, unit } = hit
  const b = inv.building
  const f = unit.frame
  const villa = inv.style === 'villa'
  // stand just outside the windows (on the balcony), at eye height
  // same placement as the explorer shows it, inside the building's real shape
  const st = useStore.getState()
  const shape = explorerFit(b, inv, st.look === 'realistic', st.exhibitorModels.some((m) => (m.target.kind === 'building' ? m.target.id === b.id || m.target.name === b.name : m.target.type === b.type)))
  let lx: number
  let lz: number
  let ly: number
  if (villa) {
    const h = shape.houses[unit.index]
    lx = h.cx
    lz = h.cz - h.d / 2 - 0.08
    ly = h.levels[0] + 1.6 * h.s
  } else {
    const ff = shape.floors[unit.floor - 1]
    ;[lx, lz] = fitToLocal(inv, ff, ...toPlate(f, f.W / 2, -0.9))
    ly = ff.y + 1.6 * ff.s
  }
  const [cx, cz] = buildingCenter(b, st.layout.gridSize)
  const r = b.rot ?? 0
  const wx = cx + lx * Math.cos(r) + lz * Math.sin(r)
  const wz = cz - lx * Math.sin(r) + lz * Math.cos(r)

  // the building itself must not block the view out of its own windows
  const self = scene.getObjectByName(`building:${b.id}`)
  const wasVisible = self?.visible ?? true
  if (self) self.visible = false
  const rt = new THREE.WebGLCubeRenderTarget(size, { generateMipmaps: false })
  const cam = new THREE.CubeCamera(0.01, 900, rt)
  cam.position.set(wx, ly, wz)
  try {
    cam.update(gl, scene)
    const faces: Uint8Array[] = []
    for (let i = 0; i < 6; i++) {
      const buf = new Uint8Array(size * size * 4)
      gl.readRenderTargetPixels(rt, 0, 0, size, size, buf, i)
      faces.push(buf)
    }
    last = { size, faces, unitId }
    return last
  } finally {
    rt.dispose()
    if (self) self.visible = wasVisible
  }
}

/** Rebuild the captured faces as a cube texture in another renderer (the tour has its own canvas). */
export function cubeFromCapture(v: CapturedView): THREE.CubeTexture {
  const images = v.faces.map((data) => {
    const t = new THREE.DataTexture(data, v.size, v.size, THREE.RGBAFormat, THREE.UnsignedByteType)
    return t
  })
  const cube = new THREE.CubeTexture(images as unknown as HTMLImageElement[])
  cube.format = THREE.RGBAFormat
  cube.type = THREE.UnsignedByteType
  cube.generateMipmaps = false
  cube.minFilter = THREE.LinearFilter
  cube.magFilter = THREE.LinearFilter
  cube.colorSpace = THREE.LinearSRGBColorSpace
  // same face orientation as the render target it was read from
  ;(cube as unknown as { isRenderTargetTexture: boolean }).isRenderTargetTexture = true
  cube.needsUpdate = true
  return cube
}
