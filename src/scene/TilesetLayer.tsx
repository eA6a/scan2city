import { useFrame, useThree } from '@react-three/fiber'
import { useEffect, useMemo, useRef, useState } from 'react'
import * as THREE from 'three'
import { useGis } from '../gis/gis'
import { enToLonLat, frameToEN } from '../workspace/geo'
import { useMeasure } from '../workspace/measure'
import { useWorkspace } from '../workspace/useWorkspace'
import { disposeObject, featureAt, setMetresPerUnit, type PointColorMode } from '../mpt/gpu'
import { claims } from '../workspace/intent'
import { gpuBudget } from '../workspace/gpuBudget'
import { frameClock } from '../workspace/frameClock'
import { reshapeClick, useEngineering } from '../engineering/store'
import { EngineeringOverlay } from './EngineeringOverlay'
import { Lod2Buildings3D } from './Lod2Buildings3D'
import { PREVIEW_TILESETS } from './preview'
import { applyBuildingVis, shownIn, useBuildingVis } from '../workspace/buildingVis'
import { applyBuildingEdits, pickFace, useBuildingEdits, usePushFace } from '../workspace/buildingEdits'
import { useSketch } from '../workspace/sketch'
import { SketchOverlay, snapHit } from './SketchOverlay'
import { loadTile, loadTileset, resolveUrl } from '../mpt/loader'
import { createRuntime, unpackUpdate, type MptRuntime } from '../mpt/runtime'
import { tilesetPlacement, type MptTileset, type SceneFrame } from '../mpt/tileset'

/**
 * Streams an MPT3D tileset (LiDAR, city context or a large model) into the scene. Which tiles to
 * draw, load and free is decided by the shared Rust runtime (WASM here, the C ABI in the
 * MapLibre Native layers on iOS and Android): screen-space-error LOD, frustum culling,
 * prioritised loading and an LRU memory budget. This component only loads tiles on worker
 * threads and adds or removes their three.js objects.
 */

export interface TilesetLayerProps {
  url: string
  /** Site the scene is laid out on; null = place the tileset at the scene origin. */
  frame: SceneFrame | null
  /** Pixels of geometric error allowed on screen before refining (lower = sharper, heavier). */
  maxScreenError?: number
  /** Memory budget for decoded tiles, in MB. */
  budgetMB?: number
  pointColor?: PointColorMode
  pointSize?: number
  yOffsetMetres?: number
  castShadow?: boolean
  /** hidden layers keep their tiles (no re-download when shown again) */
  visible?: boolean
  onLoad?: (ts: MptTileset) => void
  onError?: (e: Error) => void
}

const MAX_CONCURRENT = 4

interface Loaded {
  object: THREE.Group
  bytes: number
}

export function TilesetLayer({ url, frame, maxScreenError = 16, budgetMB = 384, pointColor = 'rgb', pointSize, yOffsetMetres = 0, castShadow, visible = true, onLoad, onError }: TilesetLayerProps) {
  const [state, setState] = useState<{ tileset: MptTileset; runtime: MptRuntime } | null>(null)
  const group = useRef<THREE.Group>(null)
  const content = useRef<THREE.Group>(null)
  const invalidate = useThree((s) => s.invalidate)
  const callbacks = useRef({ onLoad, onError })
  callbacks.current = { onLoad, onError }
  const options = useRef({ maxScreenError, budgetMB })
  options.current = { maxScreenError, budgetMB }

  // tileset.json + a runtime over it; tiles loaded for this runtime live in `tiles`
  const tiles = useMemo(() => new Map<number, Loaded>(), [state])
  useEffect(() => {
    let alive = true
    let runtime: MptRuntime | null = null
    loadTileset(url)
      .then(async (ts) => {
        if (!alive) return
        runtime = await createRuntime(JSON.stringify(ts), { ...options.current, maxConcurrent: MAX_CONCURRENT })
        if (!alive) return runtime.free()
        setState({ tileset: ts, runtime })
        callbacks.current.onLoad?.(ts)
      })
      .catch((e: Error) => {
        console.warn('Tileset failed to load', url, e)
        callbacks.current.onError?.(e)
      })
    return () => {
      alive = false
      setState(null)
      if (runtime) {
        runtime.free()
        runtime = null
      }
    }
  }, [url])

  // free GPU memory when the runtime goes away
  useEffect(
    () => () => {
      for (const t of tiles.values()) disposeObject(t.object)
      tiles.clear()
    },
    [tiles],
  )

  // the cap comes from the shared GPU budget (`budgetMB` is its most); while the map view is in
  // front it drops to a floor, and one frame lets the runtime free what is off screen
  const [cap, setCap] = useState(budgetMB)
  useEffect(() => {
    if (!state) return
    const rt = state.runtime
    return gpuBudget.register({
      id: `tiles:${url}`,
      label: '3D tiles',
      view: '3d',
      weight: 6,
      min: 48 * gpuBudget.MB,
      max: budgetMB * gpuBudget.MB,
      used: () => {
        try {
          return rt.bytes()
        } catch {
          return 0
        }
      },
      apply: (b) => setCap(b / gpuBudget.MB),
    })
  }, [state, url, budgetMB])
  useEffect(() => {
    if (!state) return
    state.runtime.set_options(maxScreenError, cap, MAX_CONCURRENT)
    if (useWorkspace.getState().view !== '3d') frameClock.r3f?.advance(performance.now())
  }, [state, maxScreenError, cap])

  const tileset = state?.tileset ?? null
  const placement = useMemo(() => (tileset ? tilesetPlacement(tileset, frame, yOffsetMetres) : null), [tileset, frame, yOffsetMetres])

  const tmp = useMemo(() => ({ viewProj: new THREE.Matrix4(), inv: new THREE.Matrix4(), cam: new THREE.Vector3(), urls: new Map<number, string>() }), [state])

  useFrame(({ camera, size }) => {
    const g = group.current
    const c = content.current
    if (!g || !c || !state) return
    const rt = state.runtime
    g.updateWorldMatrix(true, false)

    // the camera in the tileset's local frame (metres)
    tmp.viewProj.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse).multiply(g.matrixWorld)
    camera.getWorldPosition(tmp.cam).applyMatrix4(tmp.inv.copy(g.matrixWorld).invert())
    const persp = camera as THREE.PerspectiveCamera
    const sseFactor = persp.isPerspectiveCamera
      ? size.height / (2 * Math.tan(THREE.MathUtils.degToRad(persp.fov) / 2))
      : (size.height / Math.max(1e-6, (camera as THREE.OrthographicCamera).top * 2)) * g.matrixWorld.getMaxScaleOnAxis()

    let packed: Uint32Array
    try {
      packed = new Uint32Array(rt.update(new Float64Array(tmp.viewProj.elements), new Float64Array(tmp.cam.toArray()), sseFactor, !!persp.isPerspectiveCamera))
    } catch {
      return // runtime freed under us (unmount race)
    }
    const { visible, load, evict } = unpackUpdate(packed)

    // free what the runtime evicted
    for (const id of evict) {
      const t = tiles.get(id)
      if (!t) continue
      if (t.object.parent) t.object.parent.remove(t.object)
      disposeObject(t.object)
      tiles.delete(id)
    }

    // show exactly the selected tiles
    const show = new Set(visible)
    for (const [id, t] of tiles) {
      const on = show.has(id)
      if (on && t.object.parent !== c) {
        c.add(t.object)
        applyBuildingVis(t.object, (b, m) => shownIn(b, m, useBuildingVis.getState()))
        if (Object.keys(useBuildingEdits.getState().edits).length) applyBuildingEdits(t.object, useBuildingEdits.getState(), c)
        setMetresPerUnit(t.object, 1 / g.matrixWorld.getMaxScaleOnAxis())
      }
      else if (!on && t.object.parent === c) c.remove(t.object)
    }

    // start the loads the runtime asked for (already ordered by priority, bounded in flight)
    for (const id of load) {
      let tileUrl = tmp.urls.get(id)
      if (!tileUrl) {
        tileUrl = resolveUrl(url, rt.content(id) ?? '')
        tmp.urls.set(id, tileUrl)
      }
      loadTile(tileUrl, { pointColor, pointSize, castShadow }).then(
        ({ object, bytes }) => {
          let wanted = false
          try {
            wanted = content.current === c && rt.tile_loaded(id, bytes)
          } catch {
            // runtime freed
          }
          if (!wanted) return disposeObject(object)
          tiles.set(id, { object, bytes })
          invalidate()
        },
        (e: Error) => {
          try {
            rt.tile_failed(id)
          } catch {
            // runtime freed
          }
          console.warn('MPT3D tile failed', tileUrl, e)
        },
      )
    }

    if (import.meta.env.DEV) {
      const states: string[] = []
      for (let id = 0; id < rt.tile_count(); id++) {
        const loaded = tiles.has(id)
        states.push(`${rt.content(id) ?? '-'}:${loaded ? 'loaded' : 'idle'}${show.has(id) ? ':shown' : ''}`)
      }
      // what this layer alone costs the GPU this frame (comparable with a map engine's layer stats)
      let drawCalls = 0
      let triangles = 0
      let points = 0
      let gpuBytes = 0
      c.traverse((o) => {
        const m = o as THREE.Mesh | THREE.Points
        if (!m.geometry || !((m as THREE.Mesh).isMesh || (m as THREE.Points).isPoints)) return
        const geo = m.geometry
        drawCalls += Math.max(1, geo.groups.length)
        const n = geo.index ? geo.index.count : (geo.attributes.position?.count ?? 0)
        if ((m as THREE.Points).isPoints) points += n
        else triangles += n / 3
        for (const a of Object.values(geo.attributes)) gpuBytes += (a as THREE.BufferAttribute).array.byteLength
        if (geo.index) gpuBytes += geo.index.array.byteLength
      })
      g.userData.mptStats = { visible: visible.length, wanted: load.length, inFlight: rt.in_flight(), mb: rt.bytes() / 1e6, drawCalls, triangles, points, gpuMB: gpuBytes / 1e6, states }
      ;((window as unknown as { __mpt?: Record<string, unknown> }).__mpt ??= {})[url] = g.userData.mptStats
    }
  })

  // hide / isolate buildings (shared with the map view)
  useEffect(
    () =>
      useBuildingVis.subscribe((v) => {
        const c = content.current
        if (!c) return
        applyBuildingVis(c, (b, m) => shownIn(b, m, v))
        invalidate()
      }),
    [invalidate],
  )

  // move, turn and raise edited buildings
  useEffect(
    () =>
      useBuildingEdits.subscribe((s, prev) => {
        const c = content.current
        if (!c || s.edits === prev.edits) return
        applyBuildingEdits(c, s)
        invalidate()
      }),
    [invalidate],
  )

  const anchor = useWorkspace((s) => s.anchor)
  if (!placement) return null
  return (
    <group ref={group} visible={visible} name={`tileset:${tileset?.name ?? url}`} position={placement.position} rotation-y={placement.rotationY} scale={placement.scale}>
      <group
        ref={content}
        onPointerMove={(e) => {
          // a corner grabbed on the screen (SketchOverlay) follows the pointer over the scan and models
          if (!useSketch.getState().dragging || !group.current) return
          e.stopPropagation()
          useSketch.getState().dragTo(snapHit(e, group.current, useSketch.getState().snap).p)
        }}
        onDoubleClick={(e) => {
          if (useWorkspace.getState().tool !== 'draw' || useSketch.getState().editing != null) return
          e.stopPropagation()
          useSketch.getState().finish()
        }}
        onClick={(e) => {
          if (e.delta > 5) return
          const ws = useWorkspace.getState()
          if (useEngineering.getState().reshaping && useEngineering.getState().parcel) {
            if (url !== PREVIEW_TILESETS[0] || !group.current) return
            e.stopPropagation()
            const p = group.current.worldToLocal(e.point.clone())
            const s = useEngineering.getState()
            const r = reshapeClick(s.parcel!, s.corner, [+p.x.toFixed(2), +p.z.toFixed(2)])
            return s.set({ ...r, envelope: r.parcel === s.parcel ? s.envelope : null })
          }
          if (useEngineering.getState().drawing) {
            if (url !== PREVIEW_TILESETS[0] || !group.current) return
            e.stopPropagation()
            const p = group.current.worldToLocal(e.point.clone())
            const s = useEngineering.getState()
            return s.set({ parcel: [...(s.parcel ?? []), [+p.x.toFixed(2), +p.z.toFixed(2)]], envelope: null })
          }
          if (useEngineering.getState().picking) {
            // the engineering panel analyses the first tileset only
            if (url !== PREVIEW_TILESETS[0] || !group.current) return
            e.stopPropagation()
            const p = group.current.worldToLocal(e.point.clone())
            return useEngineering.getState().set({ cx: p.x.toFixed(1), cz: p.z.toFixed(1), picking: false, terrain: null })
          }
          if (ws.tool === 'draw') {
            const g = group.current
            if (!g) return
            e.stopPropagation()
            const sk = useSketch.getState()
            const hit = snapHit(e, g, sk.snap)
            if (sk.justDragged) return // the click that ends a drag
            return sk.editing != null ? sk.editClick(hit.p) : sk.add(hit.p, hit.kind)
          }
          if (ws.tool === 'push') {
            const hit = e.intersections.find((i) => (i.object as THREE.Mesh).isMesh && i.object.userData.featureIds && i.faceIndex != null)
            if (!hit || !content.current) return
            e.stopPropagation()
            return usePushFace.getState().set({ face: pickFace(hit.object as THREE.Mesh, hit.faceIndex!, content.current) })
          }
          if (claims('surface')) {
            // the hit in tileset metres -> lon/lat + height
            const g = group.current
            if (!g || !ws.anchor) return
            e.stopPropagation()
            const p = g.worldToLocal(e.point.clone())
            const [lon, lat] = enToLonLat(ws.anchor, ...frameToEN(ws.anchor, p.x, p.z))
            return useMeasure.getState().add({ lon, lat, h: p.y })
          }
          if (!claims('building')) return
          const f = featureAt(e)
          if (!f || f.building_id == null) return
          e.stopPropagation()
          useGis.getState().select(null)
          const { id: _row, ...props } = f
          useWorkspace.getState().select({ source: f.source === 'lod2' ? 'lod2' : 'model3d', id: String(f.building_id), props })
        }}
      >
        <Lod2Buildings3D anchor={anchor} />
        {url === PREVIEW_TILESETS[0] && <SketchOverlay />}
      </group>
      {tileset && url === PREVIEW_TILESETS[0] && <EngineeringOverlay heights={[tileset.root.bounds.min[1], tileset.root.bounds.max[1]]} />}
    </group>
  )
}
