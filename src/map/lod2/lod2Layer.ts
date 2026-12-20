/**
 * MapLibre GL JS custom layer that builds LoD2 roofs and walls from footprints and roof attributes
 * in MLT tiles, styled with MapLibre expressions (`roof-color`, `wall-color`, ...).
 *
 * Streaming: tiles are scheduled by screen-space error x distance, built in a worker pool batch by
 * batch (largest buildings first), uploaded under a per-frame time budget into one sub-allocated
 * vertex/index buffer pair (LRU eviction under a memory cap), and a tile that is not ready yet is
 * covered by its loaded parent or children, so the view never shows holes.
 */
import type { CustomLayerInterface, Map as MlMap } from 'maplibre-gl'

import type { WorkerReply, WorkerRequest } from '../../workers/lod2.worker'
import { Arena } from './gpuArena'
import { Scheduler, type Job } from './scheduler'
import { Lod2Style, type Feature, type Lod2Paint } from './style'
import { coverBox, mercator, parentOf, priority, tileKey, tileMatrix, type TileID } from './tileMath'

export interface Lod2LayerOptions {
  id?: string
  /** tile URL template (`.../{z}/{x}/{y}.mlt`) or a TileJSON `metadata.json` URL */
  url: string
  sourceLayer?: string
  minzoom?: number
  maxzoom?: number
  paint?: Lod2Paint
  filter?: unknown
  /** GPU memory cap in MB (vertices + indices) */
  memoryMB?: number
  workers?: number
  /** milliseconds of uploads per frame */
  uploadBudgetMs?: number
}

/** Buildings among tile features: a roof drawn as several parts (`part` 0, 1, ...) is one building. */
export function countBuildings(features: { properties: Record<string, unknown> }[]): number {
  return features.reduce((n, f) => n + (Number(f.properties.part ?? 0) === 0 ? 1 : 0), 0)
}

export interface Lod2Stats {
  tiles: number
  pending: number
  batches: number
  features: number
  triangles: number
  gpuBytes: number
  /** fresh roofs per skeleton level: none, direct, snapped 1-3, fallback */
  levels: number[]
  cacheHits: number
  built: number
  buildMs: number
  firstBatchMs: number | null
}

interface Batch {
  vOff: number
  vBytes: number
  iOff: number
  iCount: number
}

interface Tile {
  id: TileID
  key: string
  batches: Batch[]
  features: Feature[]
  /** features that are a building or its first part */
  buildings: number
  complete: boolean
  lastUsed: number
  tex: WebGLTexture | null
  texRev: number
  texZoom: number
  texRows: number
  texN: number
}

const STRIDE = 20
const TABLE_W = 256

const VS = `#version 300 es
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aNrm;
layout(location=2) in float aSurface;
layout(location=3) in uint aFeature;
uniform mat4 uMatrix;
uniform float uHeightScale;
uniform highp sampler2D uTable;
out vec4 vColor;
out vec3 vNrm;
flat out uint vFeature;
void main() {
  int f = int(aFeature);
  int s = int(aSurface + 0.5);
  vColor = texelFetch(uTable, ivec2(f % ${TABLE_W}, (f / ${TABLE_W}) * 2 + s), 0);
  vNrm = aNrm;
  vFeature = aFeature;
  gl_Position = uMatrix * vec4(aPos.xy, aPos.z * uHeightScale, 1.0);
}`

const FS = `#version 300 es
precision highp float;
in vec4 vColor;
in vec3 vNrm;
flat in uint vFeature;
uniform vec3 uSun;
uniform vec2 uLight; // ambient, direct
uniform vec3 uTint;
uniform int uPick;
uniform float uTileSlot;
out vec4 frag;
void main() {
  if (vColor.a < 0.004) discard;
  if (uPick == 1) {
    uint f = vFeature + 1u;
    frag = vec4(float(f & 255u) / 255.0, float((f >> 8u) & 255u) / 255.0, float((f >> 16u) & 255u) / 255.0, uTileSlot / 255.0);
    return;
  }
  vec3 n = normalize(vNrm);
  float lambert = max(dot(n, uSun), 0.0);
  float sky = 0.5 + 0.5 * n.z;
  vec3 c = vColor.rgb * uTint * (uLight.x * (0.38 + 0.22 * sky) + uLight.y * 0.55 * lambert);
  frag = vec4(c * vColor.a, vColor.a);
}`

function shader(gl: WebGL2RenderingContext, type: number, src: string): WebGLShader {
  const s = gl.createShader(type)!
  gl.shaderSource(s, src)
  gl.compileShader(s)
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(`lod2 shader: ${gl.getShaderInfoLog(s)}`)
  return s
}

export class Lod2Layer implements CustomLayerInterface {
  readonly id: string
  readonly type = 'custom' as const
  readonly renderingMode = '3d' as const

  private map: MlMap | null = null
  private gl: WebGL2RenderingContext | null = null
  private program: WebGLProgram | null = null
  private uni: Record<string, WebGLUniformLocation | null> = {}
  private vao: WebGLVertexArrayObject | null = null
  private vbo: WebGLBuffer | null = null
  private ibo: WebGLBuffer | null = null
  private vArena: Arena
  private iArena: Arena
  private tiles = new Map<string, Tile>()
  private uploads: { job: Job; reply: Extract<WorkerReply, { type: 'batch' }> }[] = []
  private workers: Worker[] = []
  private jobWorker = new Map<number, Worker>()
  private nextWorker = 0
  private scheduler: Scheduler
  private wanted: TileID[] = []
  private template: Promise<string>
  private minzoom: number
  private maxzoom: number
  private sourceLayer: string
  private frame = 0
  private t0 = performance.now()
  private picks: { x: number; y: number; resolve: (f: (Feature & { tile: string }) | null) => void }[] = []
  private pickFbo: { fb: WebGLFramebuffer; color: WebGLRenderbuffer; depth: WebGLRenderbuffer; w: number; h: number } | null = null
  private onMove = () => this.update()
  readonly style: Lod2Style
  readonly stats: Lod2Stats = { tiles: 0, pending: 0, batches: 0, features: 0, triangles: 0, gpuBytes: 0, levels: [0, 0, 0, 0, 0, 0], cacheHits: 0, built: 0, buildMs: 0, firstBatchMs: null }

  constructor(private readonly opts: Lod2LayerOptions) {
    this.id = opts.id ?? 'lod2-buildings'
    this.style = new Lod2Style(opts.paint, opts.filter)
    this.sourceLayer = opts.sourceLayer ?? 'buildings'
    this.minzoom = opts.minzoom ?? 13
    this.maxzoom = opts.maxzoom ?? 16
    const mb = opts.memoryMB ?? 192
    this.vArena = new Arena(Math.floor(mb * 0.62) << 20)
    this.iArena = new Arena(Math.floor(mb * 0.38) << 20)
    this.scheduler = new Scheduler(Math.max(2, (opts.workers ?? 3) * 2), (j) => this.start(j), (j) => this.cancel(j))
    this.template = this.resolveTemplate(opts.url)
  }

  private async resolveTemplate(url: string): Promise<string> {
    // URL() percent-encodes the {z}/{x}/{y} braces: undo that so the template can be filled
    const resolve = (u: string, base: string) => new URL(u, base).href.replace(/%7B/gi, '{').replace(/%7D/gi, '}')
    if (url.includes('{z}')) return resolve(url, location.href)
    const meta = await (await fetch(url)).json()
    if (typeof meta.minzoom === 'number' && this.opts.minzoom === undefined) this.minzoom = meta.minzoom
    if (typeof meta.maxzoom === 'number' && this.opts.maxzoom === undefined) this.maxzoom = meta.maxzoom
    if (!this.opts.sourceLayer && Array.isArray(meta.vector_layers) && meta.vector_layers[0]?.id) this.sourceLayer = meta.vector_layers[0].id
    return resolve(meta.tiles[0], new URL(url, location.href).href)
  }

  // ---- style API (MapLibre-like) ----
  /** sun from the north-west, high: matches MapLibre's default fill-extrusion light */
  private sun = { azimuth: 315, elevation: 50, ambient: 1, direct: 1, tint: [1, 1, 1] as [number, number, number] }
  /** Time of day / weather: sun direction (degrees), light strengths and a colour tint. */
  setSun(s: Partial<Lod2Layer['sun']>): void {
    this.sun = { ...this.sun, ...s }
    this.map?.triggerRepaint()
  }
  setPaintProperty(name: keyof Lod2Paint, value: unknown): void {
    this.style.setPaintProperty(name, value)
    this.map?.triggerRepaint()
  }
  getPaintProperty(name: keyof Lod2Paint): unknown {
    return this.style.getPaintProperty(name)
  }
  setFilter(filter: unknown): void {
    this.style.setFilter(filter)
    this.map?.triggerRepaint()
  }

  /** The building under a canvas pixel (CSS pixels), or null. */
  queryFeature(x: number, y: number): Promise<(Feature & { tile: string }) | null> {
    return new Promise((resolve) => {
      this.picks.push({ x, y, resolve })
      this.map?.triggerRepaint()
    })
  }

  // ---- lifecycle ----
  onAdd(map: MlMap, gl: WebGLRenderingContext | WebGL2RenderingContext): void {
    if (!('texelFetch' in gl) && !(gl instanceof WebGL2RenderingContext)) throw new Error('LoD2 layer needs WebGL2')
    const g = gl as WebGL2RenderingContext
    this.map = map
    this.gl = g
    const p = g.createProgram()!
    g.attachShader(p, shader(g, g.VERTEX_SHADER, VS))
    g.attachShader(p, shader(g, g.FRAGMENT_SHADER, FS))
    g.linkProgram(p)
    if (!g.getProgramParameter(p, g.LINK_STATUS)) throw new Error(`lod2 program: ${g.getProgramInfoLog(p)}`)
    this.program = p
    for (const u of ['uMatrix', 'uHeightScale', 'uTable', 'uSun', 'uLight', 'uTint', 'uPick', 'uTileSlot']) this.uni[u] = g.getUniformLocation(p, u)
    this.vao = g.createVertexArray()
    this.vbo = g.createBuffer()
    this.ibo = g.createBuffer()
    g.bindVertexArray(this.vao)
    g.bindBuffer(g.ARRAY_BUFFER, this.vbo)
    g.bufferData(g.ARRAY_BUFFER, this.vArena.capacity, g.DYNAMIC_DRAW)
    g.bindBuffer(g.ELEMENT_ARRAY_BUFFER, this.ibo)
    g.bufferData(g.ELEMENT_ARRAY_BUFFER, this.iArena.capacity, g.DYNAMIC_DRAW)
    for (let a = 0; a < 4; a++) g.enableVertexAttribArray(a)
    g.bindVertexArray(null)
    const n = this.opts.workers ?? Math.max(1, Math.min(3, (navigator.hardwareConcurrency || 4) - 1))
    for (let k = 0; k < n; k++) {
      const w = new Worker(new URL('../../workers/lod2.worker.ts', import.meta.url), { type: 'module' })
      w.onmessage = (e: MessageEvent<WorkerReply>) => this.onReply(e.data)
      this.workers.push(w)
    }
    map.on('move', this.onMove)
    void this.template.then(() => this.update())
  }

  onRemove(): void {
    this.map?.off('move', this.onMove)
    for (const w of this.workers) w.terminate()
    this.workers = []
    const g = this.gl
    if (g) {
      for (const t of this.tiles.values()) if (t.tex) g.deleteTexture(t.tex)
      g.deleteBuffer(this.vbo)
      g.deleteBuffer(this.ibo)
      g.deleteVertexArray(this.vao)
      g.deleteProgram(this.program)
      if (this.pickFbo) {
        g.deleteFramebuffer(this.pickFbo.fb)
        g.deleteRenderbuffer(this.pickFbo.color)
        g.deleteRenderbuffer(this.pickFbo.depth)
      }
    }
    this.tiles.clear()
    this.map = null
    this.gl = null
  }

  // ---- streaming ----
  private viewZoom(): number {
    return this.map ? this.map.getZoom() : 0
  }

  private update(): void {
    const map = this.map
    if (!map) return
    const vz = this.viewZoom()
    if (vz < this.minzoom - 0.5) {
      this.wanted = []
      this.scheduler.want([], () => true)
      return
    }
    const z = Math.max(this.minzoom, Math.min(this.maxzoom, Math.floor(vz)))
    const b = map.getBounds()
    const [x0, y0] = mercator(b.getWest(), b.getNorth())
    const [x1, y1] = mercator(b.getEast(), b.getSouth())
    const c = map.getCenter()
    const centre = mercator(c.lng, c.lat)
    // pitched views reach far: cap the cover, nearest the centre first
    this.wanted = coverBox(z, [x0, y0, x1, y1], centre, 96)
    this.scheduler.want(
      this.wanted.map((t) => ({ tile: t, priority: priority(t, vz, centre) })),
      (k) => this.tiles.get(k)?.complete === true,
    )
    this.stats.pending = this.scheduler.pending
  }

  private start(job: Job): void {
    void this.template.then((tpl) => {
      if (!this.scheduler.isLive(job.id)) return
      const w = this.workers[this.nextWorker++ % this.workers.length]
      this.jobWorker.set(job.id, w)
      const url = tpl.replace('{z}', String(job.tile.z)).replace('{x}', String(job.tile.x)).replace('{y}', String(job.tile.y))
      const msg: WorkerRequest = { type: 'load', job: job.id, url, tile: job.tile, sourceLayer: this.sourceLayer, batchSize: 192 }
      w.postMessage(msg)
      this.jobs.set(job.id, job)
    })
  }

  private jobs = new Map<number, Job>()

  private cancel(job: Job): void {
    const w = this.jobWorker.get(job.id)
    w?.postMessage({ type: 'cancel', job: job.id } satisfies WorkerRequest)
    this.jobWorker.delete(job.id)
    this.jobs.delete(job.id)
    // a partly built tile is dropped: its batches would be stale
    const t = this.tiles.get(job.key)
    if (t && !t.complete) this.dropTile(t)
    this.uploads = this.uploads.filter((u) => u.job.id !== job.id)
  }

  private onReply(r: WorkerReply): void {
    const job = this.jobs.get(r.job)
    if (!job) return
    if (r.type === 'batch') {
      if (this.stats.firstBatchMs === null) this.stats.firstBatchMs = performance.now() - this.t0
      this.stats.cacheHits += r.stats.cacheHits
      this.stats.built += r.stats.built
      this.stats.buildMs += r.stats.ms
      r.stats.levels?.forEach((n, i) => (this.stats.levels[i] += n))
      this.uploads.push({ job, reply: r })
      this.map?.triggerRepaint()
      return
    }
    if (r.type === 'error') console.warn(`lod2 ${job.key}: ${r.message}`)
    // empty or failed: remember the tile as complete with nothing in it
    const t = this.tileFor(job)
    t.complete = true
    this.finish(job)
  }

  private finish(job: Job): void {
    this.jobs.delete(job.id)
    this.jobWorker.delete(job.id)
    this.scheduler.done(job.key)
    this.stats.pending = this.scheduler.pending
    this.map?.triggerRepaint()
  }

  private tileFor(job: Job): Tile {
    let t = this.tiles.get(job.key)
    if (!t) {
      t = { id: job.tile, key: job.key, batches: [], features: [], buildings: 0, complete: false, lastUsed: this.frame, tex: null, texRev: -1, texZoom: -1, texRows: 0, texN: -1 }
      this.tiles.set(job.key, t)
    }
    return t
  }

  private dropTile(t: Tile): void {
    for (const b of t.batches) {
      this.vArena.release(b.vOff, b.vBytes)
      this.iArena.release(b.iOff, b.iCount * 4)
    }
    if (t.tex) this.gl?.deleteTexture(t.tex)
    this.tiles.delete(t.key)
  }

  /** soft GPU cap in bytes (shared budget), at most the arenas' capacity */
  private limit = Infinity
  private keepNow = new Set<string>()
  get capacity(): number {
    return this.vArena.capacity + this.iArena.capacity
  }
  get gpuBytes(): number {
    return this.vArena.used + this.iArena.used
  }
  /** Lower (or raise) the cap: least-recently-drawn tiles go until it fits; tiles on screen stay. */
  setMemoryLimit(bytes: number): void {
    this.limit = bytes
    this.evictTo(bytes, this.keepNow)
  }

  private evictTo(bytes: number, keep: Set<string>): boolean {
    while (this.gpuBytes > bytes) {
      let victim: Tile | null = null
      for (const t of this.tiles.values()) if (!keep.has(t.key) && t.complete && (!victim || t.lastUsed < victim.lastUsed)) victim = t
      if (!victim) return false
      this.dropTile(victim)
    }
    return true
  }

  /** Allocate, evicting least-recently-drawn tiles until it fits. */
  private place(vBytes: number, iBytes: number, keep: Set<string>): [number, number] | null {
    if (!this.evictTo(this.limit - vBytes - iBytes, keep)) return null
    for (;;) {
      const v = this.vArena.alloc(vBytes)
      const i = v === null ? null : this.iArena.alloc(iBytes)
      if (v !== null && i !== null) return [v, i]
      if (v !== null) this.vArena.release(v, vBytes)
      let victim: Tile | null = null
      for (const t of this.tiles.values()) if (!keep.has(t.key) && t.complete && (!victim || t.lastUsed < victim.lastUsed)) victim = t
      if (!victim) return null
      this.dropTile(victim)
    }
  }

  private uploadPending(g: WebGL2RenderingContext, keep: Set<string>): void {
    const budget = this.opts.uploadBudgetMs ?? 2
    const t0 = performance.now()
    while (this.uploads.length > 0 && performance.now() - t0 < budget) {
      const { job, reply } = this.uploads.shift()!
      if (!this.jobs.has(job.id)) continue
      const t = this.tileFor(job)
      const vBytes = reply.vertices.byteLength
      const iCount = reply.indices.byteLength / 4
      if (iCount > 0) {
        const at = this.place(vBytes, iCount * 4, keep)
        if (!at) {
          console.warn('lod2: GPU arena full')
        } else {
          g.bindBuffer(g.ARRAY_BUFFER, this.vbo)
          g.bufferSubData(g.ARRAY_BUFFER, at[0], new Uint8Array(reply.vertices))
          g.bindBuffer(g.ELEMENT_ARRAY_BUFFER, null)
          g.bindVertexArray(this.vao)
          g.bufferSubData(g.ELEMENT_ARRAY_BUFFER, at[1], new Uint8Array(reply.indices))
          g.bindVertexArray(null)
          t.batches.push({ vOff: at[0], vBytes, iOff: at[1], iCount })
        }
      }
      t.features.push(...reply.features)
      t.buildings += countBuildings(reply.features)
      if (reply.last) {
        t.complete = true
        this.finish(job)
      }
    }
    if (this.uploads.length > 0) this.map?.triggerRepaint()
  }

  /** Tiles to draw: wanted tiles when ready, else their loaded ancestor, else their loaded children. */
  private drawSet(): Tile[] {
    const out = new Map<string, Tile>()
    for (const w of this.wanted) {
      const t = this.tiles.get(tileKey(w))
      if (t && (t.complete || t.batches.length > 0)) {
        out.set(t.key, t)
        if (t.complete) continue
      }
      let covered = false
      for (let z = w.z - 1; z >= Math.max(0, this.minzoom - 3); z--) {
        const p = this.tiles.get(tileKey(parentOf(w, z)))
        if (p?.complete) {
          out.set(p.key, p)
          covered = true
          break
        }
      }
      if (covered) continue
      for (const c of this.tiles.values()) if (c.id.z > w.z && c.complete && tileKey(parentOf(c.id, w.z)) === tileKey(w)) out.set(c.key, c)
    }
    // a parent and its loaded child would draw the same building twice: keep the finer one only when the parent is not needed
    const list = [...out.values()]
    return list.filter((t) => !list.some((o) => o !== t && o.id.z < t.id.z && o.complete && tileKey(parentOf(t.id, o.id.z)) === o.key && !t.complete))
  }

  private table(g: WebGL2RenderingContext, t: Tile, zoom: number): void {
    const zKey = this.style.zoomDependent ? Math.round(zoom * 10) / 10 : 0
    const rows = Math.max(1, Math.ceil(t.features.length / TABLE_W)) * 2
    if (t.tex && t.texRev === this.style.revision && t.texZoom === zKey && t.texN === t.features.length) return
    const data = this.style.evaluate(t.features, zoom, TABLE_W)
    if (!t.tex) t.tex = g.createTexture()
    g.bindTexture(g.TEXTURE_2D, t.tex)
    g.texParameteri(g.TEXTURE_2D, g.TEXTURE_MIN_FILTER, g.NEAREST)
    g.texParameteri(g.TEXTURE_2D, g.TEXTURE_MAG_FILTER, g.NEAREST)
    g.pixelStorei(g.UNPACK_ALIGNMENT, 4)
    g.texImage2D(g.TEXTURE_2D, 0, g.RGBA8, TABLE_W, rows, 0, g.RGBA, g.UNSIGNED_BYTE, data)
    t.texRev = this.style.revision
    t.texZoom = zKey
    t.texRows = rows
    t.texN = t.features.length
  }

  // ---- drawing ----
  render(gl: WebGLRenderingContext | WebGL2RenderingContext, options: unknown): void {
    const g = gl as WebGL2RenderingContext
    if (!this.program) return
    this.frame++
    const o = options as { defaultProjectionData?: { mainMatrix: ArrayLike<number> }; modelViewProjectionMatrix?: ArrayLike<number> }
    const world = o.defaultProjectionData?.mainMatrix ?? o.modelViewProjectionMatrix ?? (options as ArrayLike<number>)
    const set = this.drawSet()
    const keep = new Set(set.map((t) => t.key))
    for (const w of this.wanted) keep.add(tileKey(w))
    this.keepNow = keep
    this.uploadPending(g, keep)
    const zoom = this.viewZoom()

    g.useProgram(this.program)
    g.bindVertexArray(this.vao)
    g.enable(g.DEPTH_TEST)
    g.depthFunc(g.LEQUAL)
    g.depthMask(true)
    // the local frame's y flip changes winding per projection: draw both faces
    g.disable(g.CULL_FACE)
    g.enable(g.BLEND)
    g.blendFunc(g.ONE, g.ONE_MINUS_SRC_ALPHA)
    const az = (this.sun.azimuth * Math.PI) / 180
    const el = (Math.max(this.sun.elevation, 2) * Math.PI) / 180
    g.uniform2f(this.uni.uLight, this.sun.ambient, this.sun.direct)
    g.uniform3f(this.uni.uTint, ...this.sun.tint)
    g.uniform3f(this.uni.uSun, Math.sin(az) * Math.cos(el), Math.cos(az) * Math.cos(el), Math.sin(el))
    g.uniform1f(this.uni.uHeightScale, this.style.heightScale(zoom))
    g.uniform1i(this.uni.uPick, 0)
    g.uniform1i(this.uni.uTable, 0)
    g.activeTexture(g.TEXTURE0)

    let tris = 0
    let feats = 0
    const draw = (slotted: boolean) => {
      set.forEach((t, slot) => {
        t.lastUsed = this.frame
        if (t.batches.length === 0) return
        this.table(g, t, zoom)
        g.bindTexture(g.TEXTURE_2D, t.tex)
        g.uniformMatrix4fv(this.uni.uMatrix, false, tileMatrix(world, t.id))
        if (slotted) g.uniform1f(this.uni.uTileSlot, slot + 1)
        for (const b of t.batches) {
          g.bindBuffer(g.ARRAY_BUFFER, this.vbo)
          g.vertexAttribPointer(0, 3, g.FLOAT, false, STRIDE, b.vOff)
          g.vertexAttribPointer(1, 3, g.BYTE, true, STRIDE, b.vOff + 12)
          g.vertexAttribPointer(2, 1, g.UNSIGNED_BYTE, false, STRIDE, b.vOff + 15)
          g.vertexAttribIPointer(3, 1, g.UNSIGNED_INT, STRIDE, b.vOff + 16)
          g.drawElements(g.TRIANGLES, b.iCount, g.UNSIGNED_INT, b.iOff)
          if (!slotted) tris += b.iCount / 3
        }
        if (!slotted) feats += t.buildings
      })
    }
    draw(false)
    if (this.picks.length > 0) this.pick(g, set, () => draw(true))

    g.bindVertexArray(null)
    this.stats.tiles = set.length
    this.stats.triangles = tris
    this.stats.features = feats
    this.stats.batches = set.reduce((s, t) => s + t.batches.length, 0)
    this.stats.gpuBytes = this.vArena.used + this.iArena.used
  }

  /** Offscreen id pass: RGB = feature index + 1, A = tile slot. */
  private pick(g: WebGL2RenderingContext, set: Tile[], draw: () => void): void {
    const w = g.drawingBufferWidth
    const h = g.drawingBufferHeight
    if (!this.pickFbo || this.pickFbo.w !== w || this.pickFbo.h !== h) {
      if (this.pickFbo) {
        g.deleteFramebuffer(this.pickFbo.fb)
        g.deleteRenderbuffer(this.pickFbo.color)
        g.deleteRenderbuffer(this.pickFbo.depth)
      }
      const fb = g.createFramebuffer()!
      const color = g.createRenderbuffer()!
      const depth = g.createRenderbuffer()!
      g.bindRenderbuffer(g.RENDERBUFFER, color)
      g.renderbufferStorage(g.RENDERBUFFER, g.RGBA8, w, h)
      g.bindRenderbuffer(g.RENDERBUFFER, depth)
      g.renderbufferStorage(g.RENDERBUFFER, g.DEPTH_COMPONENT24, w, h)
      g.bindFramebuffer(g.FRAMEBUFFER, fb)
      g.framebufferRenderbuffer(g.FRAMEBUFFER, g.COLOR_ATTACHMENT0, g.RENDERBUFFER, color)
      g.framebufferRenderbuffer(g.FRAMEBUFFER, g.DEPTH_ATTACHMENT, g.RENDERBUFFER, depth)
      this.pickFbo = { fb, color, depth, w, h }
    }
    const prevFb = g.getParameter(g.FRAMEBUFFER_BINDING) as WebGLFramebuffer | null
    const prevViewport = g.getParameter(g.VIEWPORT) as Int32Array
    g.bindFramebuffer(g.FRAMEBUFFER, this.pickFbo.fb)
    g.viewport(0, 0, w, h)
    g.clearColor(0, 0, 0, 0)
    g.clear(g.COLOR_BUFFER_BIT | g.DEPTH_BUFFER_BIT)
    g.disable(g.BLEND)
    g.uniform1i(this.uni.uPick, 1)
    draw()
    const ratio = w / ((this.map?.getCanvas().clientWidth || w) as number)
    const px = new Uint8Array(4)
    for (const p of this.picks.splice(0)) {
      g.readPixels(Math.floor(p.x * ratio), Math.floor(h - 1 - p.y * ratio), 1, 1, g.RGBA, g.UNSIGNED_BYTE, px)
      const f = px[0] | (px[1] << 8) | (px[2] << 16)
      const t = px[3] > 0 ? set[px[3] - 1] : undefined
      const feat = t && f > 0 ? t.features[f - 1] : undefined
      p.resolve(feat && t ? { ...feat, tile: t.key } : null)
    }
    g.uniform1i(this.uni.uPick, 0)
    g.enable(g.BLEND)
    g.bindFramebuffer(g.FRAMEBUFFER, prevFb)
    g.viewport(prevViewport[0], prevViewport[1], prevViewport[2], prevViewport[3])
  }
}

export function createLod2Layer(opts: Lod2LayerOptions): Lod2Layer {
  return new Lod2Layer(opts)
}
