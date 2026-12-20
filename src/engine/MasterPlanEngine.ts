import { BUILDINGS } from '../lib/buildings'
import type { BuildingType } from '../lib/types'

export type SceneMetrics = {
  building_count: number
  residential_units: number
  mesh_vertex_budget: number
  draw_call_budget: number
}

type WasmApi = {
  engine_version(): string
  analyze_layout_json(json: string): string
  building_mesh_json(kind: string, height: number): string
  default(): Promise<unknown>
}

let wasm: WasmApi | null = null
let wasmPromise: Promise<WasmApi> | null = null

async function loadWasm(): Promise<WasmApi> {
  if (wasm) return wasm
  if (!wasmPromise) {
    wasmPromise = import('../wasm/pkg/master_plan_wasm.js').then(async (module) => {
      await module.default()
      wasm = module as unknown as WasmApi
      return wasm
    })
  }
  return wasmPromise
}

export class MasterPlanEngine {
  async initialize(): Promise<string> {
    const api = await loadWasm()
    return api.engine_version()
  }

  async analyzeLayout(layout: unknown): Promise<SceneMetrics> {
    const compact = {
      buildings: ((layout as { buildings?: Array<{ id?: string; type?: string; kind?: string; x?: number; z?: number; fx?: number; fz?: number; rot?: number }> }).buildings ?? [])
        .map((building) => ({
          id: building.id ?? crypto.randomUUID(),
          kind: building.kind ?? building.type ?? 'unknown',
          x: building.fx ?? building.x ?? 0,
          z: building.fz ?? building.z ?? 0,
          rotation: building.rot ?? 0,
        })),
      width: 200,
      depth: 200,
    }
    try {
      const api = await loadWasm()
      return JSON.parse(api.analyze_layout_json(JSON.stringify(compact))) as SceneMetrics
    } catch {
      // TypeScript fallback: the same residence counts the HUD uses
      const buildings = compact.buildings
      const unitsOf = (kind: string) => (kind in BUILDINGS ? BUILDINGS[kind as BuildingType].units : kind === 'phase2' ? BUILDINGS.construction.units : 0)
      return {
        building_count: buildings.length,
        residential_units: buildings.reduce((sum, building) => sum + unitsOf(building.kind), 0),
        mesh_vertex_budget: buildings.length * 1024,
        draw_call_budget: buildings.length,
      }
    }
  }

  async generateBuildingMesh(kind: string, height: number) {
    const api = await loadWasm()
    return JSON.parse(api.building_mesh_json(kind, height))
  }

  dispose() {
    wasm = null
    wasmPromise = null
  }
}

export const masterPlanEngine = new MasterPlanEngine()
