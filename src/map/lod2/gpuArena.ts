/**
 * First-fit sub-allocator over one big buffer (in bytes, 4-byte aligned). The LoD2 layer keeps
 * one vertex and one index buffer per layer and places every batch inside them: no buffer churn
 * while streaming, freed ranges coalesce, and `alloc` returns null when full so the caller can
 * evict least-recently-used tiles and retry.
 */
export class Arena {
  /** free ranges, sorted by offset, never adjacent */
  private free: { off: number; len: number }[]
  used = 0

  constructor(readonly capacity: number) {
    this.free = [{ off: 0, len: capacity }]
  }

  alloc(bytes: number): number | null {
    const len = (bytes + 3) & ~3
    for (let i = 0; i < this.free.length; i++) {
      const r = this.free[i]
      if (r.len < len) continue
      const off = r.off
      r.off += len
      r.len -= len
      if (r.len === 0) this.free.splice(i, 1)
      this.used += len
      return off
    }
    return null
  }

  release(off: number, bytes: number): void {
    const len = (bytes + 3) & ~3
    this.used -= len
    let i = 0
    while (i < this.free.length && this.free[i].off < off) i++
    this.free.splice(i, 0, { off, len })
    // coalesce with the next, then the previous
    if (i + 1 < this.free.length && off + len === this.free[i + 1].off) {
      this.free[i].len += this.free[i + 1].len
      this.free.splice(i + 1, 1)
    }
    if (i > 0 && this.free[i - 1].off + this.free[i - 1].len === off) {
      this.free[i - 1].len += this.free[i].len
      this.free.splice(i, 1)
    }
  }

  get largestFree(): number {
    let m = 0
    for (const r of this.free) m = Math.max(m, r.len)
    return m
  }
}
