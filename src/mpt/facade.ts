/**
 * Facades for LiDAR-reconstructed buildings (the converter's "walls" and "roofs" materials).
 *
 * The converter fits a whole number of 3 m bays onto every reconstructed wall face (u in bays from
 * an integer per face, v = height above the base / 3 m) and stores a per-building code in the wall
 * vertex colour's alpha: `kind << 6 | style << 4 | floors` (see appearance.rs `facade_code`).
 * The kit behind it is Poly Haven's "Modular Urban Apartments Facade" (CC0), whose modules are
 * exactly 3 m x 3 m, baked into three atlases by src/dev/bakeFacade.ts:
 *   facade_albedo.jpg  base colour, glass black
 *   facade_normal.jpg  tangent-space normal (x right, y up, z out)
 *   facade_orm.jpg     R ambient occlusion, G roughness, B mask (0 plaster, 0.5 trim, 1 glass)
 *
 * Per cell (one bay x one storey) the shader picks a module from the building's window family,
 * by column so windows line up storey over storey, with doors on the ground floor and balconies
 * on apartments. Storeys above `floors` (gables, parapets) and plain faces get the bare wall.
 * The wall surface follows the building kind: weatherboard (ambientCG WoodSiding008) on houses,
 * painted plaster on apartments and towers, tinted with the building's wall colour.
 * Behind the glass a box-projected room (ambientCG IndoorEnvironmentHDRI001) gives the windows
 * depth and parallax ("interior mapping"); the glass itself is a smooth dielectric, so it reflects
 * the sky at grazing angles and lets the room show through head-on.
 * Roofs get corrugated-iron relief (ambientCG CorrugatedSteel005) along the converter's sheeting.
 */
import * as THREE from 'three'

const BASE = `${import.meta.env.BASE_URL}textures/`

let shared: Record<string, THREE.Texture> | null = null
/** Textures shared by every tile; held in uniforms only, so disposing a tile leaves them alone. */
function textures() {
  if (shared) return shared
  const loader = new THREE.TextureLoader()
  const load = (file: string, srgb: boolean, repeat = false) => {
    const t = loader.load(BASE + file)
    t.colorSpace = srgb ? THREE.SRGBColorSpace : THREE.NoColorSpace
    t.anisotropy = 8
    if (repeat) t.wrapS = t.wrapT = THREE.RepeatWrapping
    return t
  }
  shared = {
    albedo: load('facade/facade_albedo.jpg', true),
    normal: load('facade/facade_normal.jpg', false),
    orm: load('facade/facade_orm.jpg', false),
    siding: load('facade/siding_normal.jpg', false, true),
    sidingRough: load('facade/siding_rough.jpg', false, true),
    roof: load('facade/roof_normal.jpg', false, true),
    roofRough: load('facade/roof_rough.jpg', false, true),
    room: load('room.jpg', true, true),
  }
  return shared
}

/** How bright the rooms behind the glass are (raise at dusk / night). */
export const interiorLight = { value: 0.55 }

const COMMON = /* glsl */ `
float fHash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
// cotangent frame from screen derivatives: T along +u, B along +v, both unit length
void fFrame(vec3 N, vec3 p, vec2 uv, out vec3 T, out vec3 B) {
  vec3 dp1 = dFdx(p), dp2 = dFdy(p);
  vec2 duv1 = dFdx(uv), duv2 = dFdy(uv);
  vec3 dp2perp = cross(dp2, N), dp1perp = cross(N, dp1);
  T = dp2perp * duv1.x + dp1perp * duv2.x;
  B = dp2perp * duv1.y + dp1perp * duv2.y;
  T = normalize(T + 1e-9);
  B = normalize(B + 1e-9);
}
`

/** Walls: modular facade, siding / plaster, glass with rooms behind. */
export function applyFacade(mat: THREE.MeshStandardMaterial) {
  const t = textures()
  // the converter's generic weatherboard bay is replaced entirely
  ;(mat.map?.image as ImageBitmap | undefined)?.close?.()
  mat.map?.dispose()
  mat.map = null
  mat.customProgramCacheKey = () => 'mpt-facade'
  mat.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, {
      fAlbedo: { value: t.albedo },
      fNormal: { value: t.normal },
      fOrm: { value: t.orm },
      fSiding: { value: t.siding },
      fSidingRough: { value: t.sidingRough },
      fRoom: { value: t.room },
      fInterior: interiorLight,
    })
    shader.vertexShader = shader.vertexShader
      .replace('#include <common>', `#include <common>
attribute float aBay;
varying float vBay;
varying vec2 vFUv;`)
      .replace('#include <uv_vertex>', `#include <uv_vertex>
vBay = aBay;
vFUv = uv;`)
    shader.fragmentShader = shader.fragmentShader
      .replace('#include <common>', `#include <common>
uniform sampler2D fAlbedo, fNormal, fOrm, fSiding, fSidingRough, fRoom;
uniform float fInterior;
varying float vBay;
varying vec2 vFUv;
${COMMON}
float fLum(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }
// module for one cell: window family per style, doors on the ground floor, balconies on flats
float fModule(float kind, float style, float col, float fy, float floors) {
  if (floors < 0.5 || fy >= floors || fy < 0.0) return 0.0;
  float h = fHash(vec2(col, style * 7.0 + kind * 3.0));
  float h2 = fHash(vec2(col * 1.7 + 3.1, style + 11.0));
  float m;
  if (style < 0.5) m = h < 0.6 ? 1.0 : 3.0;
  else if (style < 1.5) m = h < 0.55 ? 2.0 : 4.0;
  else if (style < 2.5) m = h < 0.4 ? 8.0 : (h < 0.75 ? 9.0 : 10.0);
  else m = h < 0.4 ? 12.0 : (h < 0.75 ? 13.0 : 14.0);
  if (kind > 1.5) m = style < 1.5 ? 2.0 : (style < 2.5 ? 9.0 : 13.0); // towers: wide glazing
  if (fy < 0.5) {
    if (kind < 0.5 && h2 < 0.22) m = 6.0; // house: front door
    else if (kind > 0.5 && h2 < 0.35) m = 7.0; // lobby / shopfront doors
    else if (kind > 0.5 && h2 < 0.6) m = 5.0;
  } else if (kind > 0.5 && kind < 1.5 && h2 > 0.78) m = fHash(vec2(col, 5.0)) < 0.5 ? 5.0 : 15.0; // balcony doors
  return m;
}
vec3 fRoomColor(vec2 cell, vec2 m, vec3 d) {
  // box room one bay wide, one storey high and one bay deep behind the window plane
  float depth = 1.0;
  vec3 p = vec3(m, 0.0);
  vec3 tt = vec3((step(0.0, d.x) - p.x) / d.x, (step(0.0, d.y) - p.y) / d.y, (-depth - p.z) / d.z);
  float k = min(tt.x, min(tt.y, tt.z));
  vec3 q = normalize(p + d * k - vec3(0.5, 0.5, -depth * 0.5));
  float r = fHash(cell + 0.37);
  float yaw = floor(r * 4.0) * 1.5708 + r;
  float lon = atan(q.x, -q.z) + yaw;
  float lat = asin(clamp(q.y, -1.0, 1.0));
  vec3 c = texture2D(fRoom, vec2(lon / 6.2832 + 0.5, 0.5 + lat / 3.1416)).rgb;
  float lit = 0.35 + 0.65 * fHash(cell + 1.91);
  float blind = fHash(cell + 4.2) < 0.3 ? smoothstep(0.55, 0.6, m.y + fHash(cell + 7.7) * 0.35) : 0.0;
  return mix(c * lit, vec3(0.62, 0.6, 0.55) * 0.5, blind);
}
float fGlass = 0.0;
float fRough = 0.85;
float fAo = 1.0;
vec3 fN = vec3(0.0, 0.0, 1.0);
vec2 fCell = vec2(0.0);
vec2 fMod = vec2(0.0);
float fSidingW = 0.0;`)
      .replace('#include <color_fragment>', `#include <color_fragment>
float fCode = floor(vBay + 0.5);
float fKind = floor(fCode / 64.0);
bool fOn = fKind < 2.5;
if (fOn) {
  float fStyle = mod(floor(fCode / 16.0), 4.0);
  float fFloors = mod(fCode, 16.0);
  vec2 uv = vFUv;
  if (fFloors < 0.5) uv.y = (uv.y - 0.05) * 5.0; // plain faces store a squeezed band
  fCell = floor(uv);
  float slot = fModule(fKind, fStyle, fCell.x, fCell.y, fFloors);
  fMod = vec2(1.0 - fract(uv.x), fract(uv.y)); // u runs leftward seen from outside
  vec2 m = clamp(fMod, 0.003, 0.997);
  vec2 tile = vec2(mod(slot, 4.0), 3.0 - floor(slot / 4.0));
  vec2 auv = (tile + m) * 0.25;
  vec2 gx = dFdx(vec2(-uv.x, uv.y)) * 0.25, gy = dFdy(vec2(-uv.x, uv.y)) * 0.25;
  vec3 alb = textureGrad(fAlbedo, auv, gx, gy).rgb;
  vec3 orm = textureGrad(fOrm, auv, gx, gy).rgb;
  fN = textureGrad(fNormal, auv, gx, gy).xyz * 2.0 - 1.0;
  fGlass = smoothstep(0.75, 0.95, orm.b);
  float plaster = 1.0 - smoothstep(0.15, 0.35, orm.b);
  float trim = (1.0 - plaster) * (1.0 - fGlass);
  fAo = mix(1.0, orm.r, 0.8);
  fRough = orm.g;
  vec3 wall = vColor.rgb;
  vec3 c;
  if (fKind < 0.5) {
    // house: painted weatherboard, white joinery
    fSidingW = plaster;
    vec2 s = uv * 0.75;
    float board = textureGrad(fSidingRough, s, dFdx(s), dFdy(s)).r;
    fRough = mix(fRough, 0.55 + 0.35 * board, plaster);
    c = mix(wall, vec3(0.86, 0.86, 0.84) * clamp(fLum(alb) / 0.05, 0.6, 1.3), trim);
  } else {
    // plaster tinted with the building colour (the kit's render is a warm ochre, lum ~0.17)
    float detail = clamp(fLum(alb) / 0.174, 0.6, 1.4);
    vec3 trimC = fStyle < 1.5 ? alb : vec3(0.8, 0.79, 0.76) * clamp(fLum(alb) / 0.05, 0.6, 1.3);
    if (fKind > 1.5) trimC = vec3(0.09, 0.1, 0.11);
    c = mix(wall * detail, trimC, trim);
  }
  diffuseColor.rgb = mix(c, vec3(0.0), fGlass) * fAo;
}`)
      .replace('#include <roughnessmap_fragment>', `#include <roughnessmap_fragment>
if (fOn) roughnessFactor = mix(fRough, 0.04, fGlass);`)
      .replace('#include <normal_fragment_maps>', `#include <normal_fragment_maps>
vec3 fT, fB;
if (fOn) {
  fFrame(normal, -vViewPosition, vFUv, fT, fB);
  vec3 n = fN;
  if (fSidingW > 0.5) {
    vec2 s = vFUv * 0.75;
    vec3 sn = textureGrad(fSiding, s, dFdx(s), dFdy(s)).xyz * 2.0 - 1.0;
    n = normalize(vec3(n.xy + sn.xy, n.z));
  }
  normal = normalize(-fT * n.x + fB * n.y + normal * n.z);
}`)
      .replace('#include <emissivemap_fragment>', `#include <emissivemap_fragment>
if (fOn && fGlass > 0.01) {
  vec3 V = normalize(vViewPosition);
  vec3 r = -V; // into the wall
  vec3 d = normalize(vec3(dot(r, -fT), dot(r, fB), min(dot(r, normal), -0.05)));
  float cosv = clamp(dot(V, normal), 0.0, 1.0);
  float fres = 0.04 + 0.96 * pow(1.0 - cosv, 5.0);
  totalEmissiveRadiance += fRoomColor(fCell, fMod, d) * fInterior * fGlass * (1.0 - fres);
}`)
  }
}

/** Roofs: corrugated iron relief along the converter's sheeting (u across the ribs, v down the slope). */
export function applyRoof(mat: THREE.MeshStandardMaterial) {
  const t = textures()
  mat.customProgramCacheKey = () => 'mpt-roof'
  mat.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, { fRoof: { value: t.roof }, fRoofRough: { value: t.roofRough } })
    shader.vertexShader = shader.vertexShader
      .replace('#include <common>', `#include <common>
varying vec2 vFUv;`)
      .replace('#include <uv_vertex>', `#include <uv_vertex>
vFUv = uv;`)
    shader.fragmentShader = shader.fragmentShader
      .replace('#include <common>', `#include <common>
uniform sampler2D fRoof, fRoofRough;
varying vec2 vFUv;
${COMMON}`)
      .replace('#include <roughnessmap_fragment>', `#include <roughnessmap_fragment>
// 1 u = one 1.2 m sheet with 4 ribs; the texture holds 10 ribs
vec2 fS = vFUv * 0.4;
bool fPitched = fwidth(vFUv.x) > 1e-5;
if (fPitched) roughnessFactor = clamp(roughnessFactor * (0.7 + 0.6 * texture2D(fRoofRough, fS).r), 0.2, 1.0);`)
      .replace('#include <normal_fragment_maps>', `#include <normal_fragment_maps>
if (fPitched) {
  vec3 fT, fB;
  fFrame(normal, -vViewPosition, vFUv, fT, fB);
  vec3 n = texture2D(fRoof, fS).xyz * 2.0 - 1.0;
  normal = normalize(fT * n.x * 0.8 + fB * n.y * 0.8 + normal * n.z);
}`)
  }
}

export const FACADE_CREDIT = 'Facades: Poly Haven, ambientCG (CC0)'
