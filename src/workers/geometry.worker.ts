import type { SceneMetrics } from '../engine/MasterPlanEngine'

self.onmessage = async (event: MessageEvent<{ id: number; layout: unknown }>) => {
  const { id, layout } = event.data
  try {
    const { masterPlanEngine } = await import('../engine/MasterPlanEngine')
    const metrics = await masterPlanEngine.analyzeLayout(layout) as SceneMetrics
    ;(self as unknown as Worker).postMessage({ id, ok: true, result: metrics })
  } catch (error) {
    ;(self as unknown as Worker).postMessage({
      id,
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    })
  }
}
