import type { SceneMetrics } from './MasterPlanEngine'

export class GeometryWorkerClient {
  private worker: Worker
  private sequence = 0
  private pending = new Map<number, { resolve: (value: SceneMetrics) => void; reject: (error: Error) => void }>()

  constructor() {
    this.worker = new Worker(new URL('../workers/geometry.worker.ts', import.meta.url), { type: 'module' })
    this.worker.onmessage = (event: MessageEvent<{ id: number; ok: boolean; result?: SceneMetrics; error?: string }>) => {
      const pending = this.pending.get(event.data.id)
      if (!pending) return
      this.pending.delete(event.data.id)
      if (event.data.ok) pending.resolve(event.data.result!)
      else pending.reject(new Error(event.data.error ?? 'Geometry worker failed'))
    }
  }

  analyzeLayout(layout: unknown): Promise<SceneMetrics> {
    const id = ++this.sequence
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject })
      this.worker.postMessage({ id, layout })
    })
  }

  dispose() {
    this.worker.terminate()
  }
}
