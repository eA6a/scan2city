import type { MptRuntime } from '../wasm/pkg/master_plan_wasm.js'

/**
 * The shared MPT3D streaming runtime (rust/crates/mpt-runtime): LOD selection, load scheduling
 * and the memory budget. The MapLibre Native layers on iOS and Android run the same Rust code
 * through the C ABI (rust/crates/mpt-ffi), so a tileset streams the same way everywhere.
 */

type Module = typeof import('../wasm/pkg/master_plan_wasm.js')
let mod: Promise<Module> | null = null

function loadModule(): Promise<Module> {
  mod ??= import('../wasm/pkg/master_plan_wasm.js').then(async (m) => {
    await m.default()
    return m
  })
  return mod
}

export interface RuntimeOptions {
  maxScreenError: number
  budgetMB: number
  maxConcurrent: number
}

export async function createRuntime(tilesetJson: string, o: RuntimeOptions): Promise<MptRuntime> {
  const m = await loadModule()
  return new m.MptRuntime(tilesetJson, o.maxScreenError, o.budgetMB, o.maxConcurrent)
}

export interface RuntimeUpdate {
  visible: Uint32Array
  load: Uint32Array
  evict: Uint32Array
}

/** Split the runtime's packed `[n, ...visible, n, ...load, n, ...evict]` result. */
export function unpackUpdate(packed: Uint32Array): RuntimeUpdate {
  let i = 0
  const take = () => {
    const n = packed[i++]
    const v = packed.subarray(i, i + n)
    i += n
    return v
  }
  const visible = take()
  const load = take()
  return { visible, load, evict: take() }
}

export type { MptRuntime }
