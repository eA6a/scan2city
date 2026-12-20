import * as THREE from 'three'
import { applyFacade, applyRoof } from './facade'

/**
 * MPT3D GPU buffer (made by the Rust decoder, `decode_mpt_tile`) -> three.js objects.
 *
 * Layout: [u32 header length][JSON header][padding to 8][typed-array payloads, 8-byte aligned].
 * Every payload maps 1:1 onto a WebGL attribute, so nothing is converted or copied here:
 * positions stay 16-bit and are placed by the layer transform (offset + scale).
 */

export type ViewType = 'u8' | 'u8n' | 'u16' | 'u16n' | 'i16n' | 'u32' | 'f32' | 'bytes'

export interface View {
  offset: number
  length: number
  type: ViewType
  itemSize: number
}

export interface MptMaterial {
  name: string
  baseColor: [number, number, number, number]
  metallic: number
  roughness: number
  emissive: [number, number, number]
  alphaMode: 'OPAQUE' | 'MASK' | 'BLEND'
  alphaCutoff: number
  doubleSided: boolean
  baseColorTexture: number | null
  normalTexture: number | null
  metalRoughTexture: number | null
  emissiveTexture: number | null
}

export interface MptTextureRef extends View {
  mime: string
  /** glTF sampler wrap modes (33071 clamp, 33648 mirrored, 10497 repeat). */
  wrap: [number, number]
}

export type FeatureValue = string | number | boolean | null

export interface MptFeatures {
  count: number
  columns: Record<string, FeatureValue[]>
}

interface LayerBase {
  name: string
  bounds: { min: [number, number, number]; max: [number, number, number] }
  offset: [number, number, number]
  scale: [number, number, number]
}

export interface MptMeshLayer extends LayerBase {
  kind: 'mesh'
  vertexCount: number
  indexCount: number
  attributes: { position: View; normal?: View; uv?: View; color?: View }
  index: View
  featureIds: View | null
  groups: { start: number; count: number; material: number }[]
  materials: MptMaterial[]
  textures: MptTextureRef[]
  features: MptFeatures
}

export interface MptPointLayer extends LayerBase {
  kind: 'points'
  pointCount: number
  attributes: { position: View; classification?: View; intensity?: View; color?: View }
}

export type MptLayer = MptMeshLayer | MptPointLayer

export interface MptGpuHeader {
  format: 'mpt-gpu'
  version: number
  layers: MptLayer[]
}

export interface ParsedTile {
  header: MptGpuHeader
  buffer: ArrayBuffer
  /** Byte offset of the payload area; every View.offset is relative to it. */
  start: number
}

export function parseGpuBuffer(buffer: ArrayBuffer, byteOffset = 0): ParsedTile {
  const dv = new DataView(buffer, byteOffset)
  const len = dv.getUint32(0, true)
  if (len + 4 > dv.byteLength) throw new Error('MPT3D: truncated GPU buffer')
  const header = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, byteOffset + 4, len))) as MptGpuHeader
  if (header.format !== 'mpt-gpu') throw new Error('MPT3D: not a GPU buffer')
  const start = byteOffset + Math.ceil((4 + len) / 8) * 8
  return { header, buffer, start }
}

export function typedView(t: ParsedTile, v: View) {
  const at = t.start + v.offset
  switch (v.type) {
    case 'u8':
    case 'u8n':
    case 'bytes':
      return new Uint8Array(t.buffer, at, v.length)
    case 'u16':
    case 'u16n':
      return new Uint16Array(t.buffer, at, v.length / 2)
    case 'i16n':
      return new Int16Array(t.buffer, at, v.length / 2)
    case 'u32':
      return new Uint32Array(t.buffer, at, v.length / 4)
    case 'f32':
      return new Float32Array(t.buffer, at, v.length / 4)
  }
}

const attr = (t: ParsedTile, v: View) => new THREE.BufferAttribute(typedView(t, v), v.itemSize, v.type.endsWith('n'))

/** sRGB byte -> linear (three.js shades vertex colours in linear space). */
const SRGB_TO_LINEAR = new Float32Array(256).map((_, i) => {
  const s = i / 255
  return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
})

function linearColors(bytes: Uint8Array, stride: number) {
  const n = bytes.length / stride
  const out = new Uint16Array(n * 3)
  for (let i = 0; i < n; i++) {
    for (let c = 0; c < 3; c++) out[i * 3 + c] = Math.round(SRGB_TO_LINEAR[bytes[i * stride + c]] * 65535)
  }
  return new THREE.BufferAttribute(out, 3, true)
}

/** ASPRS LAS classes, coloured like a survey viewer. */
export const CLASS_COLORS: Record<number, string> = {
  0: '#9aa0a6', // never classified
  1: '#b8b8b8', // unclassified
  2: '#b08d5b', // ground
  3: '#a5d6a7', // low vegetation
  4: '#66bb6a', // medium vegetation
  5: '#2e7d32', // high vegetation
  6: '#e57373', // building
  7: '#ff00ff', // low point (noise)
  9: '#4fc3f7', // water
  10: '#8d6e63', // rail
  11: '#616161', // road surface
  13: '#fdd835', // wire guard
  14: '#ffb300', // wire conductor
  15: '#ff7043', // transmission tower
  17: '#90a4ae', // bridge deck
  18: '#ff00ff', // high noise
}
const CLASS_LUT = (() => {
  const lut = new Uint8Array(256 * 3)
  const fallback = new THREE.Color(CLASS_COLORS[1])
  for (let c = 0; c < 256; c++) {
    const col = CLASS_COLORS[c] ? new THREE.Color(CLASS_COLORS[c]) : fallback
    // stored as sRGB bytes -> converted with the shared LUT below
    const s = col.clone().convertLinearToSRGB()
    lut.set([Math.round(s.r * 255), Math.round(s.g * 255), Math.round(s.b * 255)], c * 3)
  }
  return lut
})()

export type PointColorMode = 'rgb' | 'classification' | 'intensity' | 'height'

export interface BuildOptions {
  /** Decoded textures (index-aligned with each mesh layer's `textures`), e.g. ImageBitmaps from the worker. */
  images?: (ImageBitmap | HTMLImageElement | null)[][]
  pointColor?: PointColorMode
  /** Point size in CSS pixels. */
  pointSize?: number
  castShadow?: boolean
}

function pointColors(t: ParsedTile, l: MptPointLayer, mode: PointColorMode): THREE.BufferAttribute | null {
  const a = l.attributes
  if (mode === 'rgb' && a.color) return linearColors(typedView(t, a.color) as Uint8Array, 3)
  if ((mode === 'classification' || (mode === 'rgb' && !a.color)) && a.classification) {
    const cls = typedView(t, a.classification) as Uint8Array
    const bytes = new Uint8Array(cls.length * 3)
    for (let i = 0; i < cls.length; i++) bytes.set(CLASS_LUT.subarray(cls[i] * 3, cls[i] * 3 + 3), i * 3)
    return linearColors(bytes, 3)
  }
  if (mode === 'intensity' && a.intensity) {
    const v = typedView(t, a.intensity) as Uint16Array
    const out = new Uint16Array(v.length * 3)
    for (let i = 0; i < v.length; i++) out.fill(Math.round(Math.sqrt(v[i] / 65535) * 65535), i * 3, i * 3 + 3)
    return new THREE.BufferAttribute(out, 3, true)
  }
  if (mode === 'height' || mode === 'intensity' || mode === 'classification') {
    const p = typedView(t, a.position) as Uint16Array
    const out = new Uint16Array(l.pointCount * 3)
    const lo = new THREE.Color('#2b5c8a')
    const hi = new THREE.Color('#f2e3c6')
    const c = new THREE.Color()
    for (let i = 0; i < l.pointCount; i++) {
      c.lerpColors(lo, hi, p[i * 3 + 1] / 65535)
      out.set([c.r * 65535, c.g * 65535, c.b * 65535], i * 3)
    }
    return new THREE.BufferAttribute(out, 3, true)
  }
  return null
}

const WRAP: Record<number, THREE.Wrapping> = { 33071: THREE.ClampToEdgeWrapping, 33648: THREE.MirroredRepeatWrapping, 10497: THREE.RepeatWrapping }

function makeTexture(img: ImageBitmap | HTMLImageElement, ref: MptTextureRef, srgb: boolean) {
  const tex = new THREE.Texture(img as HTMLImageElement)
  tex.flipY = false // glTF UV origin is top-left
  tex.wrapS = WRAP[ref.wrap[0]] ?? THREE.RepeatWrapping
  tex.wrapT = WRAP[ref.wrap[1]] ?? THREE.RepeatWrapping
  tex.colorSpace = srgb ? THREE.SRGBColorSpace : THREE.NoColorSpace
  tex.anisotropy = 16 // clamped to the GPU's maximum; keeps ground textures sharp at grazing angles
  tex.needsUpdate = true
  return tex
}

function makeMaterial(m: MptMaterial, layer: MptMeshLayer, images: (ImageBitmap | HTMLImageElement | null)[], vertexColors: boolean, facade = false) {
  const textures = new Map<string, THREE.Texture>()
  const tex = (i: number | null, srgb: boolean) => {
    if (i === null || !images[i]) return null
    const key = `${i}:${srgb}`
    if (!textures.has(key)) textures.set(key, makeTexture(images[i]!, layer.textures[i], srgb))
    return textures.get(key)!
  }
  const mat = new THREE.MeshStandardMaterial({
    name: m.name,
    color: new THREE.Color().setRGB(m.baseColor[0], m.baseColor[1], m.baseColor[2], THREE.LinearSRGBColorSpace),
    opacity: m.baseColor[3],
    metalness: m.metallic,
    roughness: m.roughness,
    emissive: new THREE.Color().setRGB(m.emissive[0], m.emissive[1], m.emissive[2], THREE.LinearSRGBColorSpace),
    side: m.doubleSided ? THREE.DoubleSide : THREE.FrontSide,
    transparent: m.alphaMode === 'BLEND',
    depthWrite: m.alphaMode !== 'BLEND',
    alphaTest: m.alphaMode === 'MASK' ? m.alphaCutoff : 0,
    vertexColors,
  })
  mat.map = tex(m.baseColorTexture, true)
  mat.normalMap = tex(m.normalTexture, false)
  // glTF metallicRoughness: roughness in G, metalness in B, exactly three's convention
  mat.roughnessMap = mat.metalnessMap = tex(m.metalRoughTexture, false)
  mat.emissiveMap = tex(m.emissiveTexture, true)
  if (mat.emissiveMap && m.emissive.every((e) => e === 0)) mat.emissive.set(1, 1, 1)
  if (m.name === 'terrain' && mat.map) addGroundDetail(mat)
  // facade photos have the daylight of their day in them: the scene's light only tints them
  if (m.name === 'photo' && mat.map) {
    mat.color.setScalar(0.25)
    mat.emissiveMap = mat.map
    mat.emissive.setScalar(0.75)
  }
  // walls whose relief is drawn instead: still there for picking and measuring
  if (m.name === 'hidden') mat.visible = false
  // LiDAR buildings carry a facade code per vertex (see facade.ts)
  if (facade && m.name === 'walls') applyFacade(mat)
  if (facade && m.name === 'roofs') applyRoof(mat)
  return mat
}

/**
 * Fine procedural detail on a terrain orthophoto: two octaves of value noise in metres (0.35 m
 * and 1.6 m) modulate the brightness by about +-20%, so a 0.5 m/pixel texture does not look
 * smeared up close. It fades out where a noise cell gets smaller than a pixel (no shimmer).
 * `userData.detail.metresPerUnit` converts world units to metres (set when the tile is placed).
 */
function addGroundDetail(mat: THREE.MeshStandardMaterial) {
  const metresPerUnit = { value: 1 }
  mat.userData.detail = { metresPerUnit }
  mat.customProgramCacheKey = () => 'mpt-ground-detail'
  mat.onBeforeCompile = (shader) => {
    shader.uniforms.uMetresPerUnit = metresPerUnit
    shader.vertexShader = shader.vertexShader
      .replace('#include <common>', `#include <common>
varying vec3 vDetailWorld;`)
      .replace('#include <worldpos_vertex>', `#include <worldpos_vertex>
vDetailWorld = (modelMatrix * vec4(transformed, 1.0)).xyz;`)
    shader.fragmentShader = shader.fragmentShader
      .replace(
        '#include <common>',
        `#include <common>
varying vec3 vDetailWorld;
uniform float uMetresPerUnit;
float dHash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float dNoise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(dHash(i), dHash(i + vec2(1, 0)), u.x), mix(dHash(i + vec2(0, 1)), dHash(i + vec2(1, 1)), u.x), u.y);
}
float dOctave(vec2 p) {
  float px = length(fwidth(p));
  return (dNoise(p) - 0.5) * (1.0 - smoothstep(0.35, 0.9, px));
}`,
      )
      .replace(
        '#include <map_fragment>',
        `#include <map_fragment>
{
  vec2 m = vDetailWorld.xz * uMetresPerUnit;
  float d = 0.3 * dOctave(m / 0.3) + 0.2 * dOctave(m / 1.4);
  diffuseColor.rgb *= 1.0 + d;
}`,
      )
  }
}

/** Build one three.js object per layer. Geometry is local (quantized); the layer transform places it. */
export function buildTileObject(t: ParsedTile, opts: BuildOptions = {}): THREE.Group {
  const group = new THREE.Group()
  group.name = 'mpt-tile'
  t.header.layers.forEach((l, li) => {
    const g = new THREE.BufferGeometry()
    g.setAttribute('position', attr(t, l.attributes.position))
    // quantized [0,1] box; the bounding volumes below are in that local space
    g.boundingBox = new THREE.Box3(new THREE.Vector3(0, 0, 0), new THREE.Vector3(1, 1, 1))
    g.boundingSphere = new THREE.Sphere(new THREE.Vector3(0.5, 0.5, 0.5), Math.sqrt(3) / 2)
    let obj: THREE.Mesh | THREE.Points
    if (l.kind === 'mesh') {
      const a = l.attributes
      if (a.normal) g.setAttribute('normal', attr(t, a.normal))
      if (a.uv) g.setAttribute('uv', attr(t, a.uv))
      if (a.color) g.setAttribute('color', linearColors(typedView(t, a.color) as Uint8Array, a.color.itemSize))
      // RGBA vertex colours on building layers: alpha is the facade code (kind, style, floors)
      const facade = a.color?.itemSize === 4 && l.materials.some((m) => m.name === 'walls')
      if (facade) {
        const rgba = typedView(t, a.color!) as Uint8Array
        const code = new Uint8Array(rgba.length / 4)
        for (let i = 0; i < code.length; i++) code[i] = rgba[i * 4 + 3]
        g.setAttribute('aBay', new THREE.BufferAttribute(code, 1))
      }
      g.setIndex(attr(t, l.index))
      for (const gr of l.groups) g.addGroup(gr.start, gr.count, gr.material)
      const images = opts.images?.[li] ?? []
      const materials = l.materials.map((m) => makeMaterial(m, l, images, !!a.color, facade))
      if (!a.normal) for (const m of materials) m.flatShading = true
      obj = new THREE.Mesh(g, materials)
      obj.castShadow = opts.castShadow ?? true
      obj.receiveShadow = true
      obj.userData.features = l.features
      if (l.featureIds) obj.userData.featureIds = typedView(t, l.featureIds)
    } else {
      const col = pointColors(t, l, opts.pointColor ?? 'rgb')
      if (col) g.setAttribute('color', col)
      const mat = new THREE.PointsMaterial({ size: opts.pointSize ?? 2, sizeAttenuation: false, vertexColors: !!col, color: col ? 0xffffff : 0xd9d2c5 })
      obj = new THREE.Points(g, mat)
    }
    obj.name = l.name
    obj.position.fromArray(l.offset)
    obj.scale.fromArray(l.scale)
    obj.userData.mptLayer = l.kind
    // a click goes through to the building behind it, which has the properties
    if (l.name === 'relief') {
      obj.raycast = () => {}
      // its shadows are in the photo
      obj.receiveShadow = false
    }
    group.add(obj)
  })
  return group
}

/** Properties of the feature hit by a raycast on an MPT3D mesh (e.g. a city-context building). */
export function featureAt(hit: THREE.Intersection): Record<string, FeatureValue> | null {
  const mesh = hit.object as THREE.Mesh
  const ids = mesh.userData.featureIds as Uint32Array | undefined
  const table = mesh.userData.features as MptFeatures | undefined
  if (!ids || !table || !hit.face) return null
  const id = ids[hit.face.a]
  const out: Record<string, FeatureValue> = { id }
  for (const [name, values] of Object.entries(table.columns)) out[name] = values[id] ?? null
  return out
}

/** Tell the terrain detail shader how many metres one world unit is (the tileset's placement scale). */
export function setMetresPerUnit(root: THREE.Object3D, metresPerUnit: number) {
  root.traverse((o) => {
    const mats = (o as THREE.Mesh).material
    for (const m of Array.isArray(mats) ? mats : mats ? [mats] : []) {
      const d = m.userData.detail as { metresPerUnit: { value: number } } | undefined
      if (d) d.metresPerUnit.value = metresPerUnit
    }
  })
}

export function disposeObject(root: THREE.Object3D) {
  root.traverse((o) => {
    const m = o as THREE.Mesh
    if (!m.geometry) return
    m.geometry.dispose()
    for (const mat of Array.isArray(m.material) ? m.material : [m.material]) {
      const sm = mat as THREE.MeshStandardMaterial
      for (const t of [sm.map, sm.normalMap, sm.roughnessMap, sm.emissiveMap]) {
        if (!t) continue
        ;(t.image as ImageBitmap | undefined)?.close?.()
        t.dispose()
      }
      mat.dispose()
    }
  })
}

/** Approximate GPU bytes held by a tile (for the cache budget). */
export const tileBytes = (t: ParsedTile) => t.buffer.byteLength - t.start
