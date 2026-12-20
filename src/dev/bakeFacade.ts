/**
 * Dev tool: bakes Poly Haven's "Modular Urban Apartments Facade" (CC0) into bay atlases for the
 * LiDAR facade shader (src/mpt/facade.ts). Every module of the kit is a 3 m x 3 m bay, the same
 * bay the converter fits onto each reconstructed wall, so one module maps onto one wall cell.
 *
 * Each module (wall panel + its window or door) is rendered head-on with an orthographic camera
 * into a 4 x 4 atlas of 256 px tiles, three times:
 *   facade_albedo.png  base colour (unlit; glass black, the shader draws a room there)
 *   facade_normal.png  tangent-space normal incl. the kit's normal maps (x right, y up, z out)
 *   facade_orm.png     R ambient occlusion, G roughness, B mask (0 plaster, 0.5 trim/frames, 1 glass)
 *
 * Run: put the kit's glTF folder in public/_bake/ (not committed), start a receiver that writes
 * `POST /save/<name>` bodies into public/textures/facade/ on 127.0.0.1:8799 (CORS for :5173),
 * then open http://localhost:5173/?bake=facade in `npm run dev` (dev builds only).
 */
import * as THREE from 'three'
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js'

const KIT = '/_bake/modular_urban_apartments_facade_1k.gltf'
const SAVE = 'http://127.0.0.1:8799/save/'
const TILE = 256
const GRID = 4

/** Atlas slots, row by row from the top. Each is a wall panel plus the insert at the same spot. */
export const MODULES: [string, string | null][] = [
  ['wall_standard_standard_01', null], // 0 plain
  ['wall_window_centered_large_01', 'window_centered_large_01'], // 1
  ['wall_window_centered_double_01', 'window_centered_double_01'], // 2
  ['wall_window_centered_small_01', 'window_centered_small_01'], // 3
  ['wall_window_offset_small_01', 'window_offset_small_01'], // 4
  ['wall_door_window_small_01', 'door_window_small_01'], // 5 french door
  ['wall_door_centered_small_01', 'door_centered_small_01'], // 6 entry door
  ['wall_door_centered_large_01', 'door_centered_large_01'], // 7 double / lobby door
  ['wall_window_centered_large_02', 'window_centered_large_02'], // 8
  ['wall_window_centered_double_02', 'window_centered_double_02'], // 9
  ['wall_window_centered_small_02', 'window_centered_small_02'], // 10
  ['wall_window_offset_small_03', 'window_offset_small_03'], // 11
  ['wall_window_centered_large_03', 'window_centered_large_03'], // 12
  ['wall_window_centered_double_03', 'window_centered_double_03'], // 13
  ['wall_window_centered_small_03', 'window_centered_small_03'], // 14
  ['wall_door_window_small_09', 'door_window_small_09'], // 15 balcony door
]

let logEl: HTMLElement
let row: HTMLElement
const log = (s: string) => (logEl.textContent += '\n' + s)

type Pass = 'albedo' | 'normal' | 'orm'

/** One override material per (original material, pass). */
function passMaterial(orig: THREE.MeshStandardMaterial, pass: Pass): THREE.Material {
  const glass = /glass/i.test(orig.name)
  const plaster = /plaster/i.test(orig.name)
  if (pass === 'albedo') return new THREE.MeshBasicMaterial({ map: glass ? null : orig.map, color: glass ? 0x000000 : orig.color })
  if (pass === 'normal') return new THREE.MeshNormalMaterial({ normalMap: glass ? null : orig.normalMap, normalScale: orig.normalScale })
  const arm = orig.aoMap ?? orig.roughnessMap
  return new THREE.ShaderMaterial({
    uniforms: { arm: { value: arm }, hasArm: { value: arm ? 1 : 0 }, mask: { value: glass ? 1 : plaster ? 0 : 0.5 }, rough: { value: glass ? 0.05 : orig.roughness } },
    vertexShader: 'varying vec2 vUv; void main() { vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
    fragmentShader: `uniform sampler2D arm; uniform float hasArm, mask, rough; varying vec2 vUv;
      void main() { vec3 a = hasArm > 0.5 ? texture2D(arm, vUv).rgb : vec3(1.0, rough, 0.0);
        if (mask > 0.9) a = vec3(1.0, 0.05, 0.0);
        gl_FragColor = vec4(a.r, a.g, mask, 1.0); }`,
  })
}

export async function bakeFacade() {
  document.body.innerHTML = '<pre id="log" style="color:#ddd;font:13px monospace;margin:8px">facade baker</pre><div id="row" style="display:flex;flex-wrap:wrap"></div>'
  document.body.style.background = '#222'
  logEl = document.getElementById('log')!
  row = document.getElementById('row')!
  try {
    await bake()
  } catch (e) {
    log('ERROR ' + (e as Error).message)
  }
}

async function bake() {
  const gltf = await new GLTFLoader().loadAsync(KIT)
  const root = gltf.scene
  root.updateMatrixWorld(true)
  const byName = new Map<string, THREE.Object3D>()
  root.traverse((o) => byName.set(o.name, o))
  const missing = MODULES.flat().filter((n) => n && !byName.has(n))
  if (missing.length) throw new Error('missing nodes: ' + missing.join(', '))

  const size = TILE * GRID
  const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true })
  renderer.setPixelRatio(1)
  renderer.setSize(size, size)
  renderer.outputColorSpace = THREE.SRGBColorSpace
  row.appendChild(renderer.domElement)
  const scene = new THREE.Scene()

  for (const pass of ['albedo', 'normal', 'orm'] as Pass[]) {
    // colour data passes are linear (no sRGB encode on output)
    renderer.outputColorSpace = pass === 'albedo' ? THREE.SRGBColorSpace : THREE.LinearSRGBColorSpace
    renderer.setScissorTest(false)
    renderer.setClearColor(pass === 'normal' ? new THREE.Color(0.5, 0.5, 1) : 0x000000, 1)
    renderer.clear()
    renderer.setScissorTest(true)
    MODULES.forEach(([wallName, insertName], slot) => {
      const parts = [byName.get(wallName)!, ...(insertName ? [byName.get(insertName)!] : [])]
      // a node with several material primitives loads as a group of meshes
      const clones: THREE.Mesh[] = []
      for (const p of parts)
        p.traverse((o) => {
          const m = o as THREE.Mesh
          if (!m.isMesh) return
          const c = new THREE.Mesh(m.geometry, passMaterial(m.material as THREE.MeshStandardMaterial, pass))
          c.matrixAutoUpdate = false
          c.matrix.copy(m.matrixWorld)
          c.matrixWorld.copy(m.matrixWorld)
          clones.push(c)
        })
      // frame the 3 m x 3 m wall panel exactly, looking at its front (+z)
      const box = new THREE.Box3().setFromObject(byName.get(wallName)!)
      const cx = (box.min.x + box.max.x) / 2
      const cam = new THREE.OrthographicCamera(-1.5, 1.5, 1.5, -1.5, 0.01, 20)
      cam.position.set(cx, box.min.y + 1.5, box.max.z + 5)
      cam.lookAt(cx, box.min.y + 1.5, box.max.z)
      scene.add(...clones)
      const x = (slot % GRID) * TILE
      const yTop = Math.floor(slot / GRID) * TILE
      renderer.setViewport(x, size - yTop - TILE, TILE, TILE)
      renderer.setScissor(x, size - yTop - TILE, TILE, TILE)
      renderer.render(scene, cam)
      scene.remove(...clones)
    })
    const blob = await new Promise<Blob>((r) => renderer.domElement.toBlob((b) => r(b!), 'image/png'))
    const name = `facade_${pass}.png`
    await fetch(SAVE + name, { method: 'POST', body: blob })
    const img = new Image()
    img.src = URL.createObjectURL(blob)
    img.style.cssText = 'width:45vw;margin:8px'
    row.appendChild(img)
    log(`${name}: ${(blob.size / 1024).toFixed(0)} KB`)
  }
  log('done')
  ;(window as unknown as { __bakeDone: boolean }).__bakeDone = true
}

