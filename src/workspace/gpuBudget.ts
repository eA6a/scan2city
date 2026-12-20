/**
 * One GPU memory budget for the whole workspace. Every big GPU consumer (3D tiles, the map's LoD2
 * buffers, the sky reflection cache...) registers here instead of keeping its own fixed cap.
 * The budget is split by water-filling: consumers of the active view share it by weight, each
 * capped at its own maximum; the surplus of a capped one flows to the others. Consumers of the
 * hidden view are trimmed to their floor (what keeps the switch back instant, not a full cache).
 * A consumer applies its share itself (set a cap, evict down to it).
 */
import { create } from 'zustand'

import { useWorkspace, type View } from './useWorkspace'

const MB = 1 << 20

export interface GpuConsumer {
  id: string
  label: string
  /** which view draws it ('both' = always active) */
  view: View | 'both'
  /** relative claim on the budget while active */
  weight: number
  /** bytes it keeps even when its view is hidden */
  min: number
  /** bytes it can use at most (more is useless to it) */
  max: number
  /** bytes it holds now */
  used: () => number
  /** its new cap, in bytes */
  apply: (bytes: number) => void
}

export interface Share {
  id: string
  label: string
  share: number
  used: number
  active: boolean
}

/** Default total: about 1/10 of device RAM, 384..1024 MB, overridable with `?gpuMB=`. */
export function defaultTotal(): number {
  const q = typeof location === 'undefined' ? null : new URLSearchParams(location.search).get('gpuMB')
  if (q && Number(q) > 0) return Number(q) * MB
  const ram = (typeof navigator !== 'undefined' && (navigator as { deviceMemory?: number }).deviceMemory) || 8
  return Math.min(1024, Math.max(384, ram * 96)) * MB
}

/** Water-filling split of `total` (pure: tested on its own). */
export function split(consumers: readonly Pick<GpuConsumer, 'id' | 'view' | 'weight' | 'min' | 'max'>[], view: View, total: number): Map<string, number> {
  const out = new Map<string, number>()
  const active = consumers.filter((c) => c.view === 'both' || c.view === view)
  // floors first; if they alone overflow the total, they shrink in proportion
  const floors = consumers.reduce((a, c) => a + c.min, 0)
  const k = floors > total ? total / floors : 1
  let left = total
  for (const c of consumers) {
    out.set(c.id, c.min * k)
    left -= c.min * k
  }
  let open = active.filter((c) => c.max > c.min)
  while (left > 1 && open.length > 0) {
    const w = open.reduce((s, c) => s + c.weight, 0) || 1
    let spent = 0
    const next: typeof open = []
    for (const c of open) {
      const cur = out.get(c.id)!
      const give = Math.min((left * c.weight) / w, c.max - cur)
      out.set(c.id, cur + give)
      spent += give
      if (cur + give < c.max - 1) next.push(c)
    }
    left -= spent
    if (spent < 1) break
    open = next
  }
  return out
}

interface BudgetState {
  total: number
  view: View
  shares: Share[]
}

export const useGpuBudget = create<BudgetState>(() => ({ total: defaultTotal(), view: '3d', shares: [] }))

const consumers = new Map<string, GpuConsumer>()

function rebalance() {
  const { total, view } = useGpuBudget.getState()
  const list = [...consumers.values()]
  const s = split(list, view, total)
  for (const c of list) c.apply(Math.floor(s.get(c.id)!))
  report(s)
}

function report(s?: Map<string, number>) {
  const prev = new Map(useGpuBudget.getState().shares.map((x) => [x.id, x.share]))
  const view = useGpuBudget.getState().view
  useGpuBudget.setState({
    shares: [...consumers.values()].map((c) => ({ id: c.id, label: c.label, share: Math.floor(s?.get(c.id) ?? prev.get(c.id) ?? 0), used: c.used(), active: c.view === 'both' || c.view === view })),
  })
}

export const gpuBudget = {
  /** returns its first share and an unregister function */
  register(c: GpuConsumer): () => void {
    consumers.set(c.id, c)
    rebalance()
    return () => {
      consumers.delete(c.id)
      rebalance()
    }
  },
  /** what a consumer would get now (to size a buffer before registering) */
  shareOf(c: Pick<GpuConsumer, 'id' | 'view' | 'weight' | 'min' | 'max'>): number {
    const { total, view } = useGpuBudget.getState()
    return Math.floor(split([...[...consumers.values()].filter((x) => x.id !== c.id), c], view, total).get(c.id)!)
  },
  setView(view: View) {
    if (useGpuBudget.getState().view === view) return
    useGpuBudget.setState({ view })
    rebalance()
  },
  setTotal(bytes: number) {
    useGpuBudget.setState({ total: bytes })
    rebalance()
  },
  /** refresh the `used` readouts (cheap; the panel calls it on a timer) */
  refresh: () => report(),
  MB,
}

// follow the active view
useGpuBudget.setState({ view: useWorkspace.getState().view })
useWorkspace.subscribe((s) => gpuBudget.setView(s.view))

if (import.meta.env.DEV && typeof window !== 'undefined') Object.assign(window, { __gpu: { ...gpuBudget, state: useGpuBudget } })
