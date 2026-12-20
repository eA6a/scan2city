import type { Checkpoint, EngineeringRequest, EngineeringResult, TraverseLeg } from './types'

/** Promise front for the engineering worker (one worker, requests queued by id). */
class EngineeringClient {
  private worker: Worker | null = null
  private seq = 0
  private pending = new Map<number, { resolve: (r: EngineeringResult) => void; reject: (e: Error) => void }>()

  private get w() {
    if (!this.worker) {
      this.worker = new Worker(new URL('../workers/engineering.worker.ts', import.meta.url), { type: 'module' })
      this.worker.onmessage = (e: MessageEvent<{ id: number; ok: boolean; result?: EngineeringResult; error?: string }>) => {
        const p = this.pending.get(e.data.id)
        if (!p) return
        this.pending.delete(e.data.id)
        if (e.data.ok) p.resolve(e.data.result!)
        else p.reject(new Error(e.data.error ?? 'engineering worker failed'))
      }
    }
    return this.worker
  }

  run(req: EngineeringRequest): Promise<EngineeringResult> {
    const id = ++this.seq
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject })
      this.w.postMessage({ id, req })
    })
  }
}

export const engineering = new EngineeringClient()

/**
 * Rows of "id, value, value..." text (comma, semicolon or tab). Blank lines and a header are
 * skipped; any other line that doesn't parse is an error, so no measurement is dropped unseen.
 */
function parseRows<T>(text: string, parse: (fields: string[]) => T | null): T[] {
  const out: T[] = []
  let first = true
  text.split(/\r?\n/).forEach((line, i) => {
    if (!line.trim()) return
    const row = parse(line.split(/[,;\t]/).map((s) => s.trim()))
    if (row) out.push(row)
    else if (!first) throw new Error(`line ${i + 1}: "${line.trim()}"`)
    first = false
  })
  return out
}

const number = (s: string | undefined) => (s ? Number(s) : NaN)

/** "id, x, z, height", or "id, easting, northing, height" for projected checkpoints. */
export function parseCheckpoints(text: string): Checkpoint[] {
  return parseRows(text, (f) => {
    const [x, y, z] = [number(f[1]), number(f[2]), number(f[3])]
    return [x, y, z].every(Number.isFinite) ? { id: f[0], x, y, z } : null
  })
}

/** Decimal degrees ("90.25") or degrees-minutes-seconds ("90-15-00", "90°15'00\""). */
export function parseAngle(s: string | undefined): number {
  const m = s?.match(/^(\d+)\s*[-°\s]\s*(\d+)\s*[-'′\s]\s*(\d+(?:\.\d+)?)\s*["″]?$/)
  if (!m) return number(s)
  const [d, min, sec] = m.slice(1).map(Number)
  return min < 60 && sec < 60 ? d + min / 60 + sec / 3600 : NaN
}

/** "id, angle right, distance[, zenith]" per station of a closed loop. */
export function parseTraverse(text: string): TraverseLeg[] {
  return parseRows(text, (f) => {
    const [angle, distance, zenith] = [parseAngle(f[1]), number(f[2]), f[3] ? parseAngle(f[3]) : undefined]
    return Number.isFinite(angle) && Number.isFinite(distance) && (zenith === undefined || Number.isFinite(zenith)) ? { id: f[0], angle, distance, zenith } : null
  })
}
