import { useEffect, useState } from 'react'
import * as THREE from 'three'
import { GLTFLoader, type GLTF } from 'three/examples/jsm/loaders/GLTFLoader.js'
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js'

/**
 * Street kit: real CC0 / CC BY models from public/models/street (see CREDITS.md) baked once into instancing-ready meshes.
 * Scene units are 10 m. Every prop becomes one geometry with per-vertex colour, so a whole fleet, crowd or grove is one draw call:
 * - flat material colours and small palette atlases are baked into vertex colours; only the date palm keeps its texture
 * - `aPaint` marks body paint (cars) or shirts (people): those vertices take the instance colour
 * - `aGlow` marks head-, tail- and lamp lights, which glow
 * People are skinned: the walk cycle is baked into a vertex animation texture and each instance plays it at its own phase.
 */

export interface Prop {
  geometry: THREE.BufferGeometry
  material: THREE.MeshStandardMaterial
}

export interface Walker extends Prop {
  /** walk cycles per unit of distance walked (scene units) */
  cyclesPerUnit: number
}

export interface StreetKit {
  cars: Prop[]
  palms: { date: Prop; fan: Prop }
  people: Walker[]
  lamp: Prop
  bench: Prop
}

const M = 0.1 // metres -> scene units
const VAT_W = 1024
/** CC BY 3.0 needs a visible credit wherever the date palm is drawn; everything else in the kit is CC0. */
export const STREET_CREDIT = 'Date palm: Poly by Google, CC BY 3.0'

export const streetTime = { value: 0 }

type Opts = { scale?: number; height?: number; paint?: RegExp; glow?: RegExp; keepMap?: boolean; frontByGlow?: RegExp }

/** Colour of a material at a vertex: factor x (small atlas texture sampled at the vertex uv). */
function sampler(mat: THREE.MeshStandardMaterial) {
  const img = mat.map?.image as (CanvasImageSource & { width: number; height: number }) | undefined
  if (!img || !img.width) return null
  const c = document.createElement('canvas')
  c.width = img.width
  c.height = img.height
  const g = c.getContext('2d', { willReadFrequently: true })!
  g.drawImage(img, 0, 0)
  const px = g.getImageData(0, 0, c.width, c.height).data
  const col = new THREE.Color()
  return (u: number, v: number, out: THREE.Color) => {
    const x = Math.min(c.width - 1, Math.floor((u - Math.floor(u)) * c.width))
    const y = Math.min(c.height - 1, Math.floor((v - Math.floor(v)) * c.height)) // glTF textures are not flipped
    const i = (y * c.width + x) * 4
    out.multiply(col.setRGB(px[i] / 255, px[i + 1] / 255, px[i + 2] / 255, THREE.SRGBColorSpace))
  }
}

/** One mesh (static or a skinned mesh's bind pose) to a geometry with colour, aPaint, aGlow in world space. */
function flatten(mesh: THREE.Mesh, o: Opts, keepUv: boolean) {
  const src = mesh.geometry
  const g = new THREE.BufferGeometry()
  const n = src.attributes.position.count
  g.setAttribute('position', src.attributes.position.clone())
  g.setAttribute('normal', src.attributes.normal ? src.attributes.normal.clone() : src.attributes.position.clone())
  if (!src.attributes.normal) g.computeVertexNormals()
  if (keepUv && src.attributes.uv) g.setAttribute('uv', src.attributes.uv.clone())
  if (src.index) g.setIndex(src.index.clone())
  else g.setIndex([...Array(n).keys()])
  const mats = (Array.isArray(mesh.material) ? mesh.material : [mesh.material]) as THREE.MeshStandardMaterial[]
  const matOf = new Uint8Array(n)
  const idx = g.index!
  for (const grp of src.groups) for (let i = grp.start; i < grp.start + grp.count; i++) matOf[idx.getX(i)] = grp.materialIndex ?? 0
  const color = new Float32Array(n * 3)
  const paint = new Float32Array(n)
  const glow = new Float32Array(n)
  const samplers = mats.map((m) => (o.keepMap ? null : sampler(m)))
  const uv = src.attributes.uv
  const c = new THREE.Color()
  for (let i = 0; i < n; i++) {
    const m = mats[matOf[i]] ?? mats[0]
    c.copy(o.keepMap ? new THREE.Color(1, 1, 1) : m.color)
    const s = samplers[matOf[i]]
    if (s && uv) s(uv.getX(i), uv.getY(i), c)
    c.toArray(color, i * 3)
    paint[i] = o.paint?.test(m.name) ? 1 : 0
    glow[i] = o.glow?.test(m.name) ? 1 : 0
  }
  g.setAttribute('color', new THREE.BufferAttribute(color, 3))
  g.setAttribute('aPaint', new THREE.BufferAttribute(paint, 1))
  g.setAttribute('aGlow', new THREE.BufferAttribute(glow, 1))
  return { g, mats }
}

/** Centre on x/z, stand on y = 0, scale to scene units; turn the front (by its lights) toward +z. */
function normalise(g: THREE.BufferGeometry, o: Opts, frontZ?: number) {
  if (frontZ !== undefined && frontZ < 0) g.rotateY(Math.PI)
  g.computeBoundingBox()
  const b = g.boundingBox!
  g.translate(-(b.min.x + b.max.x) / 2, -b.min.y, -(b.min.z + b.max.z) / 2)
  const s = o.height ? o.height / (b.max.y - b.min.y) : (o.scale ?? M)
  g.scale(s, s, s)
  g.computeBoundingSphere()
  return s
}

function bakeProp(gltf: GLTF, o: Opts): Prop {
  gltf.scene.updateMatrixWorld(true)
  const parts: THREE.BufferGeometry[] = []
  let map: THREE.Texture | null = null
  gltf.scene.traverse((ob) => {
    const mesh = ob as THREE.Mesh
    if (!mesh.isMesh) return
    const { g, mats } = flatten(mesh, o, !!o.keepMap)
    g.applyMatrix4(mesh.matrixWorld)
    if (o.keepMap) map = mats[0].map
    parts.push(g)
  })
  const g = mergeGeometries(parts)!
  let frontZ: number | undefined
  if (o.frontByGlow) {
    // headlights are the glowing vertices of a material matching frontByGlow; their mean z says which way the car faces
    let sum = 0
    let k = 0
    gltf.scene.traverse((ob) => {
      const mesh = ob as THREE.Mesh
      if (!mesh.isMesh) return
      const mats = (Array.isArray(mesh.material) ? mesh.material : [mesh.material]) as THREE.Material[]
      const p = mesh.geometry.attributes.position
      const v = new THREE.Vector3()
      const grps = mesh.geometry.groups.length ? mesh.geometry.groups : [{ start: 0, count: mesh.geometry.index?.count ?? p.count, materialIndex: 0 }]
      for (const grp of grps) {
        if (!o.frontByGlow!.test(mats[grp.materialIndex ?? 0]?.name ?? '')) continue
        for (let i = grp.start; i < grp.start + grp.count; i++) {
          v.fromBufferAttribute(p, mesh.geometry.index ? mesh.geometry.index.getX(i) : i).applyMatrix4(mesh.matrixWorld)
          sum += v.z
          k++
        }
      }
    })
    g.computeBoundingBox()
    if (k) frontZ = sum / k - (g.boundingBox!.min.z + g.boundingBox!.max.z) / 2
  }
  normalise(g, o, frontZ)
  return { geometry: g, material: propMaterial(map) }
}

/** Shared shader edits: instance colour only on painted vertices; lights glow. */
function patch(shader: THREE.WebGLProgramParametersWithUniforms) {
  shader.vertexShader = shader.vertexShader
    .replace('#include <common>', '#include <common>\nattribute float aPaint;\nattribute float aGlow;\nvarying float vGlow;')
    .replace(
      '#include <color_vertex>',
      `vColor = vec4(1.0); // vec4 in three r18x
      #ifdef USE_COLOR
        vColor.rgb *= color.rgb;
      #endif
      #ifdef USE_INSTANCING_COLOR
        vColor.rgb = mix(vColor.rgb, instanceColor.rgb, aPaint);
      #endif
      vGlow = aGlow;`,
    )
  shader.fragmentShader = shader.fragmentShader
    .replace('#include <common>', '#include <common>\nvarying float vGlow;')
    .replace('#include <emissivemap_fragment>', '#include <emissivemap_fragment>\ntotalEmissiveRadiance += diffuseColor.rgb * vGlow * 2.5;')
}

export function propMaterial(map: THREE.Texture | null, sway = 0) {
  const m = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.62, metalness: 0.08, map })
  m.onBeforeCompile = (shader) => {
    patch(shader)
    if (!sway) return
    // trees bend in the breeze: displacement grows with the square of the height, each instance out of phase
    shader.uniforms.uTime = streetTime
    shader.vertexShader = shader.vertexShader.replace('#include <common>', '#include <common>\nuniform float uTime;').replace(
      '#include <begin_vertex>',
      `#include <begin_vertex>
      float ph = instanceMatrix[3].x * 1.7 + instanceMatrix[3].z * 2.3;
      float hy = clamp(position.y, 0.0, 1.0);
      transformed.x += sin(uTime * 1.3 + ph) * ${sway.toFixed(3)} * hy * hy;
      transformed.z += sin(uTime * 1.1 + ph * 1.3) * ${(sway * 0.6).toFixed(3)} * hy * hy;`,
    )
  }
  m.customProgramCacheKey = () => `street-prop-${sway}`
  return m
}

/** Bake the first clip of a skinned character into a vertex animation texture (positions and normals per frame). */
function bakeWalker(gltf: GLTF, height: number, frames = 16): Walker {
  const root = gltf.scene
  const skinned: THREE.SkinnedMesh[] = []
  root.traverse((o) => (o as THREE.SkinnedMesh).isSkinnedMesh && skinned.push(o as THREE.SkinnedMesh))
  const o: Opts = { paint: /^Shirt$/ }
  const parts = skinned.map((sm) => flatten(sm, o, false).g)
  const g = mergeGeometries(parts)!
  const verts = g.attributes.position.count
  const rows = Math.ceil(verts / VAT_W)
  const pos = new Float32Array(VAT_W * rows * frames * 4)
  const nor = new Float32Array(VAT_W * rows * frames * 4)
  const clip = gltf.animations[0]
  const mixer = new THREE.AnimationMixer(root)
  mixer.clipAction(clip).play()
  const v = new THREE.Vector3()
  const tmp = g.clone()
  const tp = tmp.attributes.position as THREE.BufferAttribute
  let s = 1
  const off = new THREE.Vector3()
  for (let f = 0; f < frames; f++) {
    mixer.setTime((clip.duration * f) / frames)
    root.updateMatrixWorld(true)
    let k = 0
    for (const sm of skinned) {
      const n = sm.geometry.attributes.position.count
      for (let i = 0; i < n; i++, k++) {
        sm.getVertexPosition(i, v).applyMatrix4(sm.matrixWorld)
        tp.setXYZ(k, v.x, v.y, v.z)
      }
    }
    if (f === 0) {
      // first frame fixes the scale and the footing; later frames share it so the feet stay planted
      tmp.computeBoundingBox()
      const b = tmp.boundingBox!
      s = height / (b.max.y - b.min.y)
      off.set(-(b.min.x + b.max.x) / 2, -b.min.y, -(b.min.z + b.max.z) / 2)
    }
    for (let i = 0; i < verts; i++) tp.setXYZ(i, (tp.getX(i) + off.x) * s, (tp.getY(i) + off.y) * s, (tp.getZ(i) + off.z) * s)
    tmp.computeVertexNormals()
    const tn = tmp.attributes.normal
    for (let i = 0; i < verts; i++) {
      const t = ((f * rows + Math.floor(i / VAT_W)) * VAT_W + (i % VAT_W)) * 4
      pos[t] = tp.getX(i)
      pos[t + 1] = tp.getY(i)
      pos[t + 2] = tp.getZ(i)
      nor[t] = tn.getX(i)
      nor[t + 1] = tn.getY(i)
      nor[t + 2] = tn.getZ(i)
      if (f === 0) g.attributes.position.setXYZ(i, tp.getX(i), tp.getY(i), tp.getZ(i))
    }
  }
  mixer.stopAllAction()
  g.computeVertexNormals()
  g.computeBoundingSphere()
  g.setAttribute('aVid', new THREE.BufferAttribute(Float32Array.from({ length: verts }, (_, i) => i), 1))
  const tex = (d: Float32Array) => {
    const t = new THREE.DataTexture(d, VAT_W, rows * frames, THREE.RGBAFormat, THREE.FloatType)
    t.needsUpdate = true
    return t
  }
  const uP = { value: tex(pos) }
  const uN = { value: tex(nor) }
  const m = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.8, metalness: 0 })
  m.onBeforeCompile = (shader) => {
    patch(shader)
    Object.assign(shader.uniforms, { uVatP: uP, uVatN: uN, uTime: streetTime })
    shader.vertexShader = shader.vertexShader
      .replace(
        '#include <common>',
        `#include <common>
        uniform sampler2D uVatP;
        uniform sampler2D uVatN;
        uniform float uTime;
        attribute float aVid;
        attribute vec2 aWalk; // per instance: phase, cycles per second
        ivec2 vatAt(float f) { int i = int(aVid + 0.5); return ivec2(i % ${VAT_W}, int(f) * ${rows} + i / ${VAT_W}); }`,
      )
      .replace(
        '#include <beginnormal_vertex>',
        `float vf = fract(uTime * aWalk.y + aWalk.x) * ${frames}.0;
        float vf0 = floor(vf);
        float vf1 = mod(vf0 + 1.0, ${frames}.0);
        float vk = vf - vf0;
        vec3 objectNormal = normalize(mix(texelFetch(uVatN, vatAt(vf0), 0).xyz, texelFetch(uVatN, vatAt(vf1), 0).xyz, vk));`,
      )
      .replace('#include <begin_vertex>', 'vec3 transformed = mix(texelFetch(uVatP, vatAt(vf0), 0).xyz, texelFetch(uVatP, vatAt(vf1), 0).xyz, vk);')
  }
  m.customProgramCacheKey = () => `street-walker-${verts}`
  // a walk cycle (two steps) covers about 1.4 m
  return { geometry: g, material: m, cyclesPerUnit: 1 / (1.4 * M) }
}

let kitPromise: Promise<StreetKit> | null = null
let kitValue: StreetKit | null = null

export function loadStreetKit(): Promise<StreetKit> {
  if (kitPromise) return kitPromise
  const loader = new GLTFLoader()
  const base = `${import.meta.env.BASE_URL}models/street/`
  const get = (f: string) => loader.loadAsync(base + f)
  const car: Opts = { paint: /^(White|LightBlue)$/, glow: /Headlights|TailLights|BrakeLight/, frontByGlow: /Headlights/ }
  kitPromise = Promise.all(
    ['car-sedan', 'car-suv', 'car-taxi', 'car-sports', 'car-pickup', 'date-palm', 'palm', 'person-man', 'person-woman', 'street-light', 'bench'].map(
      (f) => get(`${f}.glb`),
    ),
  ).then(([sedan, suv, taxi, sports, pickup, date, fan, man, woman, lamp, bench]) => {
    const datePalm = bakeProp(date, { height: 1, keepMap: true })
    const fanPalm = bakeProp(fan, { height: 1 })
    datePalm.material = propMaterial(datePalm.material.map, 0.03)
    fanPalm.material = propMaterial(null, 0.035)
    kitValue = {
      cars: [sedan, suv, taxi, sports, pickup].map((g) => bakeProp(g, car)),
      palms: { date: datePalm, fan: fanPalm },
      people: [bakeWalker(man, 0.175), bakeWalker(woman, 0.165)],
      lamp: bakeProp(lamp, { height: 0.8, glow: /^Light$/ }),
      bench: bakeProp(bench, { height: 0.085 }),
    }
    return kitValue
  })
  kitPromise.catch((e) => console.warn('street kit failed to load; procedural stand-ins stay', e))
  return kitPromise
}

/** The baked kit once it has loaded (null until then: layers keep their procedural stand-ins meanwhile). */
export function useStreetKit() {
  const [kit, setKit] = useState(kitValue)
  useEffect(() => {
    if (kitValue) return
    let live = true
    loadStreetKit().then((k) => live && setKit(k), () => {})
    return () => {
      live = false
    }
  }, [])
  return kit
}
