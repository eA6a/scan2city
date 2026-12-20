import { describe, expect, it } from 'vitest'
import { pushPoint } from './buildingEdits'
import { area3d, length3d, placeCorner, rise, sketchesToDxf, sketchesToGeoJson, type V3 } from './sketch'

describe('sketch geometry', () => {
  it('snaps to a drawn corner, else keeps level or plumb', () => {
    const prev: V3[] = [[0, 5, 0]]
    expect(placeCorner([10.1, 3, 0], prev, [[10, 3, 0]], 0.25, 'level')).toEqual([10, 3, 0])
    expect(placeCorner([4, 3, 2], prev, [], 0.25, 'level')).toEqual([4, 5, 2])
    expect(placeCorner([4, 9, 2], prev, [], 0.25, 'plumb')).toEqual([0, 9, 0])
    expect(placeCorner([4, 9, 2], [], [], 0.25, 'plumb')).toEqual([4, 9, 2])
  })
  it('measures a wall in 3D and on plan', () => {
    // a 4 x 3 m wall standing on the x axis
    const wall: V3[] = [[0, 0, 0], [4, 0, 0], [4, 3, 0], [0, 3, 0]]
    expect(area3d(wall).area).toBeCloseTo(12, 9)
    expect(area3d(wall).plan).toBeCloseTo(0, 9)
    expect(length3d(wall, true)).toBeCloseTo(14, 9)
    expect(rise(wall)).toBe(3)
    // a 4 x 5 m roof sloping 3 m up: 4 x 5 on plan, 4 x sqrt(34) on the slope
    const roof: V3[] = [[0, 0, 0], [4, 0, 0], [4, 3, -5], [0, 3, -5]]
    expect(area3d(roof).plan).toBeCloseTo(20, 9)
    expect(area3d(roof).area).toBeCloseTo(4 * Math.hypot(3, 5), 9)
  })
  it('writes DXF 3D polylines and GeoJSON', () => {
    const s = [{ id: 1, kind: 'polygon' as const, layer: 'Roof', points: [[0, 1, 0], [1, 1, 0], [1, 1, -1]] as V3[] }]
    const dxf = sketchesToDxf(s, (p) => [p[0], -p[2], p[1]])
    expect(dxf).toContain('POLYLINE')
    expect(dxf.match(/VERTEX/g)).toHaveLength(3)
    expect(dxf).toMatch(/70\n9\n/) // 3D polyline, closed
    const gj = JSON.parse(sketchesToGeoJson(s, (p) => p))
    expect(gj.features[0].geometry.type).toBe('Polygon')
    expect(gj.features[0].geometry.coordinates[0]).toHaveLength(4)
    expect(gj.features[0].properties.layer).toBe('Roof')
  })
})

describe('pushPoint', () => {
  it('moves only the points on the plane, along its normal', () => {
    const roof = [{ n: [0, 1, 0] as [number, number, number], d: 10, by: 2 }]
    expect(pushPoint([3, 10.02, 4], roof)).toEqual([3, 12.02, 4])
    expect(pushPoint([3, 9, 4], roof)).toEqual([3, 9, 4])
  })
})

describe('object snaps and editing', async () => {
  const { snapToSegments, useSketch } = await import('./sketch')
  const a: V3 = [0, 0, 0], b: V3 = [10, 0, 0]
  it('prefers a corner, then a midpoint, then an edge', () => {
    expect(snapToSegments([0.1, 0, 0.1], [a, b], [[a, b]], 0.25)).toEqual({ p: [0, 0, 0], kind: 'corner' })
    expect(snapToSegments([5.1, 0, 0.1], [a, b], [[a, b]], 0.25)).toEqual({ p: [5, 0, 0], kind: 'midpoint' })
    expect(snapToSegments([3, 0.1, 0.1], [a, b], [[a, b]], 0.25)).toEqual({ p: [3, 0, 0], kind: 'edge' })
    expect(snapToSegments([3, 1, 1], [a, b], [[a, b]], 0.25)).toBeNull()
  })
  it('snaps a new corner to the middle of a drawn edge', () => {
    useSketch.setState({ sketches: [{ id: 1, kind: 'line', layer: 'L', points: [a, b] }], draft: [], editing: null, vertex: null, constraint: 'none' })
    useSketch.getState().add([5.05, 0.05, 0], 'surface')
    expect(useSketch.getState().draft[0]).toEqual([5, 0, 0])
    expect(useSketch.getState().lastSnap).toBe('midpoint')
  })
  it('moves, inserts and deletes corners of a finished drawing', () => {
    useSketch.setState({ sketches: [{ id: 1, kind: 'polygon', layer: 'L', points: [[0, 0, 0], [10, 0, 0], [10, 0, 10], [0, 0, 10]] }], draft: [], editing: null, vertex: null })
    const s = () => useSketch.getState()
    s().edit(1)
    s().editClick([9, 0, 9]) // picks corner 2
    expect(s().vertex).toBe(2)
    s().editClick([14, 0, 12]) // moves it
    expect(s().sketches[0].points[2]).toEqual([14, 0, 12])
    s().editClick([0, 0, 0.5]) // picks corner 0
    s().insertVertex()
    expect(s().sketches[0].points).toHaveLength(5)
    expect(s().sketches[0].points[1]).toEqual([5, 0, 0])
    s().deleteVertex()
    expect(s().sketches[0].points).toHaveLength(4)
  })
})

describe('intersection and perpendicular snaps, dragging', async () => {
  const { snapToSegments, segmentIntersection, useSketch } = await import('./sketch')
  const h: [V3, V3] = [[0, 0, 0], [10, 0, 0]], v: [V3, V3] = [[4, 0, -5], [4, 0, 5]]
  it('finds where two edges cross, also in 3D within a tolerance', () => {
    expect(segmentIntersection(h, v, 0.05)).toEqual([4, 0, 0])
    expect(segmentIntersection(h, [[4, 1, -5], [4, 1, 5]], 0.05)).toBeNull()
    expect(snapToSegments([4.1, 0, 0.1], [...h, ...v], [h, v], 0.25)?.kind).toBe('intersection')
  })
  it('drops a perpendicular from the previous corner', () => {
    expect(snapToSegments([6.1, 0, 0.1], [], [h], 0.25, [6, 0, 8])).toEqual({ p: [6, 0, 0], kind: 'perpendicular' })
  })
  it('drags a grabbed corner and snaps it', () => {
    useSketch.setState({ sketches: [{ id: 1, kind: 'line', layer: 'L', points: [[0, 0, 0], [10, 0, 0]] }, { id: 2, kind: 'line', layer: 'L', points: [[20, 0, 0], [20, 0, 10]] }], draft: [], editing: 1, vertex: null })
    expect(useSketch.getState().grab([9.8, 0, 0.1], 0.5)).toBe(true)
    useSketch.getState().dragTo([15, 0, 3])
    expect(useSketch.getState().sketches[0].points[1]).toEqual([15, 0, 3])
    useSketch.getState().dragTo([20.1, 0, 5.05])
    expect(useSketch.getState().sketches[0].points[1]).toEqual([20, 0, 5])
    expect(useSketch.getState().grab([5, 0, 5], 0.5)).toBe(false)
  })
})

describe('push bounds and merging', async () => {
  const { useBuildingEdits } = await import('./buildingEdits')
  it('moves only the vertices of the picked face, not another face on its plane', () => {
    const roof = [{ n: [0, 1, 0] as [number, number, number], d: 10, by: 2, box: [0, 9.95, 0, 5, 10.05, 5] as [number, number, number, number, number, number] }]
    expect(pushPoint([3, 10, 4], roof)).toEqual([3, 12, 4])
    expect(pushPoint([8, 10, 4], roof)).toEqual([8, 10, 4])
  })
  it('adds to the push of the same face and saves no triangles', () => {
    useBuildingEdits.setState({ edits: {} })
    const face = { n: [0, 1, 0] as [number, number, number], d: 10, box: [0, 9.95, 0, 5, 10.05, 5] as [number, number, number, number, number, number], triangles: new Float32Array(9) }
    useBuildingEdits.getState().push('b', face, 0.5)
    useBuildingEdits.getState().push('b', face, 0.5)
    useBuildingEdits.getState().push('b', { ...face, box: [6, 9.95, 0, 9, 10.05, 5] }, 1)
    const p = useBuildingEdits.getState().edits.b.pushes!
    expect(p.map((q) => q.by)).toEqual([1, 1])
    expect(Object.keys(p[0]).sort()).toEqual(['box', 'by', 'd', 'n'])
    useBuildingEdits.setState({ edits: {} })
  })
})
