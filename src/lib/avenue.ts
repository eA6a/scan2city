import { curveCells } from './curves'
import { GRID } from './buildings'
import { occupancy } from './grid'
import type { Layout } from './types'

/** An avenue may not run through buildings (roads, greens, roundabouts and other avenues are fine). */
export function avenueFits(layout: Layout, pts: [number, number][]): boolean {
  if (pts.length < 2) return false
  // avenues may run into roundabouts, not through anything else
  const occ = occupancy(layout.buildings.filter((b) => b.type !== 'roundabout'), layout.gridSize ?? GRID)
  for (const k of curveCells(pts, layout.gridSize ?? GRID)) if (occ.has(k)) return false
  return true
}
