/**
 * Streaming scheduler for the LoD2 layer: a priority queue of wanted tiles, a bounded number in
 * flight, and generations: when the view moves, tiles the new view no longer wants are cancelled
 * (queued ones dropped, in-flight ones told to stop between batches).
 */
import { tileKey, type TileID } from './tileMath'

export interface Job {
  id: number
  tile: TileID
  key: string
  priority: number
  generation: number
}

export class Scheduler {
  private queue: Job[] = []
  private inFlight = new Map<string, Job>()
  private nextId = 1
  generation = 0

  constructor(
    private readonly maxInFlight: number,
    private readonly start: (job: Job) => void,
    private readonly cancel: (job: Job) => void,
  ) {}

  /** The tiles the view wants now (with priorities, lower first); `have` reports tiles already loaded. */
  want(tiles: { tile: TileID; priority: number }[], have: (key: string) => boolean): void {
    this.generation++
    const wanted = new Map<string, { tile: TileID; priority: number }>()
    for (const t of tiles) wanted.set(tileKey(t.tile), t)
    // drop what the view no longer wants
    this.queue = this.queue.filter((j) => wanted.has(j.key))
    for (const [k, j] of this.inFlight)
      if (!wanted.has(k)) {
        this.inFlight.delete(k)
        this.cancel(j)
      }
    const queued = new Map(this.queue.map((j) => [j.key, j]))
    for (const [k, t] of wanted) {
      if (have(k)) continue
      const live = this.inFlight.get(k) ?? queued.get(k)
      if (live) {
        live.priority = t.priority
        live.generation = this.generation
        continue
      }
      this.queue.push({ id: this.nextId++, tile: t.tile, key: k, priority: t.priority, generation: this.generation })
    }
    this.queue.sort((a, b) => a.priority - b.priority)
    this.pump()
  }

  /** A job finished (loaded, empty or failed). */
  done(key: string): void {
    this.inFlight.delete(key)
    this.pump()
  }

  isLive(job: number): boolean {
    for (const j of this.inFlight.values()) if (j.id === job) return true
    return false
  }

  get pending(): number {
    return this.queue.length + this.inFlight.size
  }

  private pump(): void {
    while (this.inFlight.size < this.maxInFlight && this.queue.length > 0) {
      const j = this.queue.shift()!
      this.inFlight.set(j.key, j)
      this.start(j)
    }
  }
}
