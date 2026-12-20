/**
 * Map timeline: a list of dated "epochs" (raster imagery or vector building sets) for a site, read from
 * an optional manifest `public/gis/<site>/timeline.json`, plus the pure pieces behind swipe and diff:
 * clip math for the swipe divider, a feature-level vector diff keyed by building id, and the GLSL used
 * for the GPU raster difference heatmap.
 *
 * Adding an older imagery epoch is data only — append to the manifest's `epochs`:
 *   { "id": "waikato-2012", "date": "2012-03-01", "label": {"en": "...", "ar": "..."}, "kind": "raster",
 *     "source": { "type": "raster", "tiles": ["https://basemaps.linz.govt.nz/v1/tiles/<layer>/WebMercatorQuad/{z}/{x}/{y}.webp?api=<key>"], "tileSize": 256 },
 *     "attribution": "Toitū Te Whenua LINZ, CC BY 4.0" }
 * or a local GeoTIFF exported to PNG: { "type": "image", "url": "imagery/2012.png", "coordinates": [[w,n],[e,n],[e,s],[w,s]] }.
 * Relative `url`/`data`/`tiles` are resolved against the manifest's folder.
 */

export type EpochKind = 'raster' | 'vector'
export type Label = { en: string; ar: string }

export type RasterSource =
  | { type: 'raster'; tiles: string[]; tileSize?: number; minzoom?: number; maxzoom?: number }
  | { type: 'image'; url: string; coordinates: [[number, number], [number, number], [number, number], [number, number]] }
export type VectorSource = { type: 'geojson'; data: string }

export interface Epoch {
  id: string
  date: string // ISO yyyy-mm-dd
  label: Label
  kind: EpochKind
  source: RasterSource | VectorSource
  attribution: string
  /** vector epochs: property holding the building id (defaults to `id`) */
  idKey?: string
}

export interface Timeline {
  site: string
  epochs: Epoch[]
  errors: string[]
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)
const isAbs = (u: string) => /^([a-z]+:)?\/\//i.test(u) || u.startsWith('/')
export const resolveUrl = (u: string, base: string) => (isAbs(u) || !base ? u : base.replace(/\/?$/, '/') + u)

/** Validates a manifest; bad epochs are dropped with a message, never thrown. `base` = manifest folder URL. */
export function parseManifest(json: unknown, site: string, base = ''): Timeline {
  const errors: string[] = []
  const epochs: Epoch[] = []
  if (!isObj(json) || !Array.isArray(json.epochs)) return { site, epochs, errors: ['manifest: missing "epochs" array'] }
  const seen = new Set<string>()
  json.epochs.forEach((e, i) => {
    const where = `epochs[${i}]`
    if (!isObj(e)) return void errors.push(`${where}: not an object`)
    const { id, date, kind, source, attribution } = e
    if (typeof id !== 'string' || !id) return void errors.push(`${where}: missing id`)
    if (seen.has(id)) return void errors.push(`${where}: duplicate id "${id}"`)
    if (typeof date !== 'string' || !/^\d{4}(-\d{2}(-\d{2})?)?$/.test(date)) return void errors.push(`${where}: bad date`)
    if (kind !== 'raster' && kind !== 'vector') return void errors.push(`${where}: kind must be raster|vector`)
    if (typeof attribution !== 'string' || !attribution) return void errors.push(`${where}: attribution is required`)
    if (!isObj(source)) return void errors.push(`${where}: missing source`)
    let src: RasterSource | VectorSource
    if (kind === 'raster' && source.type === 'raster' && Array.isArray(source.tiles) && source.tiles.every((t) => typeof t === 'string') && source.tiles.length) {
      src = { ...(source as RasterSource & { type: 'raster' }), tiles: (source.tiles as string[]).map((t) => resolveUrl(t, base)) }
    } else if (kind === 'raster' && source.type === 'image' && typeof source.url === 'string' && Array.isArray(source.coordinates) && source.coordinates.length === 4) {
      src = { ...(source as RasterSource & { type: 'image' }), url: resolveUrl(source.url, base) }
    } else if (kind === 'vector' && source.type === 'geojson' && typeof source.data === 'string') {
      src = { type: 'geojson', data: resolveUrl(source.data, base) }
    } else return void errors.push(`${where}: source does not match kind "${kind}"`)
    const lab = e.label
    const label: Label = typeof lab === 'string' ? { en: lab, ar: lab } : isObj(lab) && typeof lab.en === 'string' ? { en: lab.en, ar: typeof lab.ar === 'string' ? lab.ar : lab.en } : { en: id, ar: id }
    seen.add(id)
    epochs.push({ id, date, kind, label, source: src, attribution, ...(typeof e.idKey === 'string' ? { idKey: e.idKey } : {}) })
  })
  epochs.sort((a, b) => a.date.localeCompare(b.date) || a.id.localeCompare(b.id))
  return { site, epochs, errors }
}

/** Fetches `<base>/timeline.json`; a missing manifest yields an empty timeline. */
export async function loadTimeline(siteBase: string, site: string): Promise<Timeline> {
  try {
    const r = await fetch(resolveUrl('timeline.json', siteBase))
    if (!r.ok) return { site, epochs: [], errors: [] }
    return parseManifest(await r.json(), site, siteBase)
  } catch (err) {
    return { site, epochs: [], errors: [String(err)] }
  }
}

// ---------- swipe ----------

/** Divider position (0..1) from a pointer x inside an element, clamped to keep the handle reachable. */
export function dividerFromPointer(clientX: number, left: number, width: number, margin = 0.02): number {
  if (!(width > 0)) return 0.5
  return Math.min(1 - margin, Math.max(margin, (clientX - left) / width))
}

/** CSS `clip-path` showing the part of the compare map right of the divider (left side in RTL). */
export function swipeClip(ratio: number, rtl = false): string {
  const p = Math.round(Math.min(1, Math.max(0, ratio)) * 10000) / 100
  return rtl ? `inset(0 ${100 - p}% 0 0)` : `inset(0 0 0 ${p}%)`
}

/** Scissor rectangle in device pixels (GL origin bottom-left) for the same split. */
export function swipeScissor(ratio: number, width: number, height: number, dpr = 1): [number, number, number, number] {
  const r = Math.min(1, Math.max(0, ratio))
  const x = Math.round(r * width * dpr)
  return [x, 0, Math.round(width * dpr) - x, Math.round(height * dpr)]
}

// ---------- vector diff ----------

type Pos = number[]
interface Feat { type?: string; id?: string | number; properties?: Record<string, unknown> | null; geometry: { type: string; coordinates: unknown } | null }
export interface FC { type: 'FeatureCollection'; features: Feat[] }
export type DiffStatus = 'added' | 'removed' | 'changed' | 'same'
export interface VectorDiff { added: number; removed: number; changed: number; same: number; features: FC }

function rings(g: Feat['geometry']): Pos[][] {
  if (!g) return []
  if (g.type === 'Polygon') return g.coordinates as Pos[][]
  if (g.type === 'MultiPolygon') return (g.coordinates as Pos[][][]).flat()
  return []
}
/** Planar area (m², equirectangular) and centroid of a (Multi)Polygon's rings. */
export function areaCentroid(g: Feat['geometry']): { area: number; c: [number, number] } {
  let A = 0, cx = 0, cy = 0, n = 0, sx = 0, sy = 0
  const rs = rings(g)
  // work relative to the first vertex: lon·lat cross products lose precision at ~1e-4° sizes
  const [ox, oy] = rs[0]?.[0] ?? [0, 0]
  rs.forEach((r0) => {
    const r = r0.map((p) => [p[0] - ox, p[1] - oy])
    let a = 0, x = 0, y = 0
    for (let i = 0, j = r.length - 1; i < r.length; j = i++) {
      const f = r[j][0] * r[i][1] - r[i][0] * r[j][1]
      a += f; x += (r[j][0] + r[i][0]) * f; y += (r[j][1] + r[i][1]) * f
      sx += r[i][0]; sy += r[i][1]; n++
    }

    A += a / 2; cx += x; cy += y
  })
  if (!n) return { area: 0, c: [0, 0] }
  const lat = oy + sy / n
  const m2 = 111320 * 111320 * Math.cos((lat * Math.PI) / 180)
  const c: [number, number] = Math.abs(A) > 1e-20 ? [ox + cx / (6 * A), oy + cy / (6 * A)] : [ox + sx / n, oy + sy / n]
  return { area: Math.abs(A) * m2, c }
}
const fid = (f: Feat, key: string) => {
  const v = f.properties?.[key] ?? f.id
  return v == null ? null : String(v)
}
const metres = (a: [number, number], b: [number, number]) => {
  const k = 111320
  return Math.hypot((a[0] - b[0]) * k * Math.cos((a[1] * Math.PI) / 180), (a[1] - b[1]) * k)
}

export interface DiffOptions {
  idKeyA?: string
  idKeyB?: string
  /** relative footprint area change counted as "changed" (default 0.1) */
  areaTol?: number
  /** centroid shift in metres counted as "changed" (default 1) */
  moveTol?: number
  /** match features without a shared id by nearest centroid within this many metres (0 = ids only) */
  centroidMatch?: number
}

/**
 * Feature-level diff of two building sets keyed by id: B features missing in A are "added", A features
 * missing in B "removed", matched pairs "changed" when footprint area or position moved beyond tolerance
 * (or `height` changed > 0.5 m). Output features carry `diff` and are B's geometry (A's for removed).
 */
export function diffVector(a: FC, b: FC, o: DiffOptions = {}): VectorDiff {
  const ka = o.idKeyA ?? 'id', kb = o.idKeyB ?? 'id'
  const areaTol = o.areaTol ?? 0.1, moveTol = o.moveTol ?? 1
  const A = new Map<string, Feat>()
  for (const f of a.features) { const k = fid(f, ka); if (k != null) A.set(k, f) }
  const out: Feat[] = []
  const counts = { added: 0, removed: 0, changed: 0, same: 0 }
  const push = (f: Feat, diff: DiffStatus, extra: Record<string, unknown> = {}) => {
    counts[diff]++
    out.push({ type: 'Feature', geometry: f.geometry, properties: { ...(f.properties ?? {}), ...extra, diff } })
  }
  const compare = (fa: Feat, fb: Feat, key: string) => {
    const pa = areaCentroid(fa.geometry), pb = areaCentroid(fb.geometry)
    const dA = pa.area > 0 ? Math.abs(pb.area - pa.area) / pa.area : pb.area > 0 ? 1 : 0
    const dM = metres(pa.c, pb.c)
    const ha = Number(fa.properties?.height), hb = Number(fb.properties?.height)
    const dH = Number.isFinite(ha) && Number.isFinite(hb) ? Math.abs(ha - hb) : 0
    const changed = dA > areaTol || dM > moveTol || dH > 0.5
    push(fb, changed ? 'changed' : 'same', { diff_key: key, diff_area: Math.round(dA * 1000) / 1000, diff_move_m: Math.round(dM * 100) / 100 })
  }
  const unmatchedB: Feat[] = []
  for (const f of b.features) {
    const k = fid(f, kb)
    const fa = k != null ? A.get(k) : undefined
    if (fa && k != null) { A.delete(k); compare(fa, f, k) } else unmatchedB.push(f)
  }
  if (o.centroidMatch && o.centroidMatch > 0 && A.size && unmatchedB.length) {
    const left = [...A.entries()].map(([k, f]) => ({ k, f, c: areaCentroid(f.geometry).c }))
    const rest: Feat[] = []
    for (const fb of unmatchedB) {
      const cb = areaCentroid(fb.geometry).c
      let best = -1, bd = o.centroidMatch
      left.forEach((l, i) => { const d = metres(l.c, cb); if (d <= bd) { bd = d; best = i } })
      if (best < 0) { rest.push(fb); continue }
      const [l] = left.splice(best, 1)
      A.delete(l.k)
      compare(l.f, fb, `${l.k}~${fid(fb, kb) ?? ''}`)
    }
    unmatchedB.length = 0
    unmatchedB.push(...rest)
  }
  for (const f of unmatchedB) push(f, 'added')
  for (const f of A.values()) push(f, 'removed')
  return { ...counts, features: { type: 'FeatureCollection', features: out } }
}

export const DIFF_COLORS: Record<Exclude<DiffStatus, 'same'>, string> = { added: '#1a9850', removed: '#d73027', changed: '#fdae61' }

// ---------- raster diff (GPU) ----------

export const DIFF_VERT = `attribute vec2 p; varying vec2 uv; void main(){ uv = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }`
/** |A−B| in perceptual luminance plus colour distance, mapped through a blue→yellow→red ramp. */
export const DIFF_FRAG = `precision mediump float;
varying vec2 uv; uniform sampler2D a; uniform sampler2D b; uniform float gain;
vec3 ramp(float t){ t = clamp(t, 0.0, 1.0);
  return t < 0.5 ? mix(vec3(0.17,0.51,0.73), vec3(1.0,1.0,0.75), t * 2.0) : mix(vec3(1.0,1.0,0.75), vec3(0.84,0.1,0.11), t * 2.0 - 1.0); }
void main(){ vec3 ca = texture2D(a, uv).rgb; vec3 cb = texture2D(b, uv).rgb;
  float d = clamp(length(ca - cb) / 1.732 * gain, 0.0, 1.0);
  gl_FragColor = vec4(ramp(d), smoothstep(0.02, 0.15, d) * 0.85); }`

/** CPU reference of the shader's difference metric (used by tests; same formula as DIFF_FRAG). */
export function pixelDiff(a: [number, number, number], b: [number, number, number], gain = 1): number {
  const d = Math.hypot((a[0] - b[0]) / 255, (a[1] - b[1]) / 255, (a[2] - b[2]) / 255) / Math.sqrt(3)
  return Math.min(1, Math.max(0, d * gain))
}

/** A tiny WebGL program drawing the heatmap of two image sources into `canvas`. */
export function createDiffRenderer(canvas: HTMLCanvasElement) {
  const gl = canvas.getContext('webgl', { premultipliedAlpha: false, alpha: true })
  if (!gl) return null
  const sh = (type: number, src: string) => { const s = gl.createShader(type)!; gl.shaderSource(s, src); gl.compileShader(s); return s }
  const prog = gl.createProgram()!
  gl.attachShader(prog, sh(gl.VERTEX_SHADER, DIFF_VERT))
  gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, DIFF_FRAG))
  gl.linkProgram(prog)
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return null
  const buf = gl.createBuffer()
  gl.bindBuffer(gl.ARRAY_BUFFER, buf)
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW)
  const tex = [0, 1].map((i) => {
    const t = gl.createTexture()!
    gl.activeTexture(gl.TEXTURE0 + i)
    gl.bindTexture(gl.TEXTURE_2D, t)
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v)
    return t
  })
  return {
    /** call while the source canvases still hold their frame (e.g. inside a map 'render' event) */
    upload(i: 0 | 1, src: TexImageSource) {
      gl.activeTexture(gl.TEXTURE0 + i)
      gl.bindTexture(gl.TEXTURE_2D, tex[i])
      gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, src)
    },
    draw(gain = 2) {
      gl.viewport(0, 0, canvas.width, canvas.height)
      gl.clearColor(0, 0, 0, 0)
      gl.clear(gl.COLOR_BUFFER_BIT)
      gl.useProgram(prog)
      gl.bindBuffer(gl.ARRAY_BUFFER, buf)
      const loc = gl.getAttribLocation(prog, 'p')
      gl.enableVertexAttribArray(loc)
      gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0)
      gl.uniform1i(gl.getUniformLocation(prog, 'a'), 0)
      gl.uniform1i(gl.getUniformLocation(prog, 'b'), 1)
      gl.uniform1f(gl.getUniformLocation(prog, 'gain'), gain)
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    },
    dispose() { gl.getExtension('WEBGL_lose_context')?.loseContext() },
  }
}

/** MapLibre style fragment (source + layer) for an epoch. */
export function epochStyle(e: Epoch, prefix: string): { sourceId: string; source: Record<string, unknown>; layers: Record<string, unknown>[] } {
  const sourceId = `${prefix}-${e.id}`
  const source = { ...e.source, attribution: e.attribution } as Record<string, unknown>
  if (e.kind === 'raster') return { sourceId, source, layers: [{ id: `${sourceId}-r`, type: 'raster', source: sourceId }] }
  return {
    sourceId,
    source,
    layers: [
      { id: `${sourceId}-f`, type: 'fill', source: sourceId, paint: { 'fill-color': '#4a6fa5', 'fill-opacity': 0.45 } },
      { id: `${sourceId}-l`, type: 'line', source: sourceId, paint: { 'line-color': '#1f3b63', 'line-width': 1 } },
    ],
  }
}
