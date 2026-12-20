/// <reference lib="webworker" />
/**
 * Engineering worker: ground points from an MPT3D tileset -> Rust/WASM terrain and QA/QC (TIN,
 * volumes, contours, checkpoint RMSE), cut and fill, file import and export, and traverse adjustment.
 * Heavy, so it never runs on the main thread.
 */
import { eachTile, groundHeight, growToPoints, loadGround, projectedToLocal, trianglesArea } from '../engineering/ground'
import type { EarthworkReport, EngineeringRequest, EngineeringResult, ImportGeometry, ImportReport } from '../engineering/types'
import type { MptTileset } from '../mpt/tileset'

type Exported = { bytes: Uint8Array<ArrayBuffer>; extension: string; notes: string[]; free(): void }
type ScanModel = { add_tile(bytes: Uint8Array): void; report_json(): string; export(options: string, format: string): Exported; free(): void }
type Wasm = {
  decode_mpt_tile(bytes: Uint8Array): Uint8Array
  terrain_report_json(json: string): string
  checkpoint_report_json(json: string): string
  export_formats_json(): string
  terrain_export(json: string): Exported
  convert_file(bytes: Uint8Array, name: string, format: string, cell?: number): Exported
  difference_export(json: string): Exported
  earthwork_json(json: string): string
  ScanModel: new (minX: number, minZ: number, maxX: number, maxZ: number) => ScanModel
  traverse_report_json(json: string): string
  site_report_json(json: string): string
  import_report_json(bytes: Uint8Array, json: string): string
}
let wasm: Promise<Wasm> | null = null
const loadWasm = () =>
  (wasm ??= import('../wasm/pkg/master_plan_wasm.js').then(async (m) => {
    await m.default()
    return m as unknown as Wasm
  }))

async function get(url: string) {
  const res = await fetch(url)
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`)
  return res
}

function file(name: string, e: Exported): EngineeringResult {
  const r = { kind: 'file' as const, name, extension: e.extension, bytes: e.bytes, notes: e.notes }
  e.free()
  return r
}

/** The last buildings read: an export after a report does not read the tiles again. */
let scanned: { key: string; model: ScanModel; report: string } | null = null

async function run(req: EngineeringRequest): Promise<EngineeringResult> {
  const api = await loadWasm()
  if (req.kind === 'site') return { kind: 'site', report: JSON.parse(api.site_report_json(JSON.stringify(req.site))) }
  if (req.kind === 'traverse') return { kind: 'traverse', report: JSON.parse(api.traverse_report_json(JSON.stringify(req.traverse))) }

  if (req.kind === 'formats') return { kind: 'formats', formats: JSON.parse(api.export_formats_json()) }
  if (req.kind === 'convert') {
    const name = req.file.name.replace(/\.[^.]+$/, '')
    return file(name, api.convert_file(new Uint8Array(await req.file.arrayBuffer()), name, req.format, req.cell))
  }

  const ts = (await (await get(req.tilesetUrl)).json()) as MptTileset
  const projected = ts.crs.projected
  const fetchTile = async (c: string) => new Uint8Array(await (await get(new URL(c, req.tilesetUrl).href)).arrayBuffer())
  if (req.kind === 'exportMap') return file(req.name, api.difference_export(JSON.stringify({ map: { ...req.map, design: [] }, format: req.format, name: req.name, projected })))
  if (req.kind === 'import') {
    const { min, max } = ts.root.bounds
    const centre = [(req.area.minX + req.area.maxX) / 2, (req.area.minZ + req.area.maxZ) / 2]
    const ground = (await groundHeight(ts, centre[0], centre[1], fetchTile, (b) => api.decode_mpt_tile(b))) ?? min[1]
    const bytes = new Uint8Array(await req.file.arrayBuffer())
    const { positions, indices, lines, ...report } = JSON.parse(api.import_report_json(bytes, JSON.stringify({ projected, bounds: [min[0], min[2], max[0], max[2]], centre, ground }))) as ImportReport & Record<keyof ImportGeometry, number[]>
    return { kind: 'import', report, geometry: { positions: new Float32Array(positions), indices: new Uint32Array(indices), lines: new Float32Array(lines) } }
  }
  if (req.kind === 'earthwork') {
    // ground points may be far apart: widen the margin until the ground covers the design's edge
    let best: Extract<EngineeringResult, { kind: 'earthwork' }> | undefined
    let failure: unknown = new Error('no ground points under the design')
    for (const margin of [5, 25, 100]) {
      const g = await loadGround(ts, trianglesArea(req.positions, req.indices, margin), fetchTile, (b) => api.decode_mpt_tile(b))
      if (g.points.length < 3) continue
      const sampled = { tiles: g.tiles, source: g.source, groundPoints: g.groundPoints, used: g.points.length }
      let report: EarthworkReport
      try {
        report = JSON.parse(api.earthwork_json(JSON.stringify({ ground: g.points, positions: [...req.positions], indices: [...req.indices] })))
      } catch (e) {
        failure = e
        continue
      }
      if (!best || report.compared_area > best.report.compared_area * 1.0001) best = { kind: 'earthwork', sampled, report }
      if (report.compared_area > report.design_area * 0.9999) break
    }
    if (!best) throw failure
    return best
  }
  if (req.kind === 'buildings' || req.kind === 'exportBuildings') {
    const key = JSON.stringify([req.tilesetUrl, req.area])
    if (scanned?.key !== key) {
      scanned?.model.free()
      scanned = null
      const { minX, minZ, maxX, maxZ } = req.area
      const model = new api.ScanModel(minX, minZ, maxX, maxZ)
      try {
        await eachTile(ts, req.area, fetchTile, (b) => model.add_tile(b))
        scanned = { key, model, report: model.report_json() }
      } catch (e) {
        model.free()
        throw e
      }
    }
    if (req.kind === 'buildings') return { kind: 'buildings', report: JSON.parse(scanned.report) }
    const ground = req.ground ? (await loadGround(ts, req.area, fetchTile, (b) => api.decode_mpt_tile(b), req.maxPoints ?? 50_000)).points : []
    return file(`${ts.name}-buildings`, scanned.model.export(JSON.stringify({ name: ts.name, projected, ground, thickness: req.thickness, edits: req.edits ?? [] }), req.format))
  }
  let area = req.area
  let checkpoints = req.kind === 'checkpoints' ? req.checkpoints : []
  if (req.kind === 'checkpoints') {
    if (req.projected) {
      if (!projected) throw new Error('this tileset has no projected CRS; use local coordinates')
      checkpoints = checkpoints.map((c) => projectedToLocal(projected.origin, c))
    }
    area = growToPoints(area, checkpoints, ts.root.bounds)
  }
  const g = await loadGround(ts, area, fetchTile, (b) => api.decode_mpt_tile(b), req.maxPoints)
  if (g.points.length < 3) throw new Error(`only ${g.points.length} ground points in the area (${g.tiles} tiles); pick another area`)
  const sampled = { tiles: g.tiles, source: g.source, groundPoints: g.groundPoints, used: g.points.length }
  switch (req.kind) {
    case 'terrain':
      return { kind: 'terrain', sampled, report: JSON.parse(api.terrain_report_json(JSON.stringify({ points: g.points, datum: req.datum, contour_interval: req.contourInterval }))) }
    case 'checkpoints':
      return { kind: 'checkpoints', sampled, report: JSON.parse(api.checkpoint_report_json(JSON.stringify({ surface: g.points, checkpoints, tolerance: req.tolerance }))) }
    case 'export':
      return file(ts.name, api.terrain_export(JSON.stringify({ points: g.points, format: req.format, name: ts.name, projected, contour_interval: req.contourInterval, cell: req.cell })))
  }
}

self.onmessage = async (event: MessageEvent<{ id: number; req: EngineeringRequest }>) => {
  const { id, req } = event.data
  const post = (msg: unknown) => (self as unknown as DedicatedWorkerGlobalScope).postMessage(msg)
  try {
    post({ id, ok: true, result: await run(req) })
  } catch (error) {
    post({ id, ok: false, error: error instanceof Error ? error.message : String(error) })
  }
}
