/**
 * GIS layers from `mpt extract` drawn over a streamed tileset: building footprints (roof caps and
 * outlines), road surfaces, paved areas and centre lines draped on the extract's ground model,
 * trees as crown discs, water and bridge decks. Click a feature to see its attributes (GisPanel).
 * `?gis=/gis/<slug>/` (repeatable) next to `?tileset=...`.
 */
import { Line } from '@react-three/drei'
import type { ThreeEvent } from '@react-three/fiber'
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import * as THREE from 'three'

import { gisPlacement, LAYERS, loadGis, useGis, type Crs, type Fill, type GisGeometry, type GisSummary, type LayerKey } from '../gis/gis'
import { useWorkspace } from '../workspace/useWorkspace'
import { claims } from '../workspace/intent'
import { tilesetPlacement } from '../mpt/tileset'
import { AnchorNode, applyAnchor } from './anchors'

const color = Object.fromEntries(LAYERS.map((l) => [l.key, l.color])) as Record<LayerKey, string>
const OPACITY: Partial<Record<LayerKey, number>> = { buildings: 0.35, roads: 0.5, paved: 0.45, water: 0.35, bridges: 0.55 }

/** A click, not the end of a drag. */
const isClick = (e: ThreeEvent<MouseEvent>) => e.delta < 6

function FillLayer({ k, fill, dir }: { k: LayerKey; fill: Fill; dir: string }) {
  const select = useGis((s) => s.select)
  const geometry = useMemo(() => {
    const g = new THREE.BufferGeometry()
    g.setAttribute('position', new THREE.BufferAttribute(fill.positions, 3))
    g.computeBoundingSphere()
    return g
  }, [fill])
  useEffect(() => () => geometry.dispose(), [geometry])
  return (
    <group>
      <mesh
        geometry={geometry}
        renderOrder={10}
        onClick={(e) => {
          if (!isClick(e) || !e.face || !claims('gis')) return
          e.stopPropagation()
          const index = fill.fid[e.face.a]
          select({ layer: k, index, props: fill.props[index], dir })
        }}
        onPointerOver={() => (document.body.style.cursor = 'pointer')}
        onPointerOut={() => (document.body.style.cursor = '')}
      >
        <meshBasicMaterial color={color[k]} transparent opacity={OPACITY[k] ?? 0.4} depthWrite={false} side={THREE.DoubleSide} polygonOffset polygonOffsetFactor={-2} polygonOffsetUnits={-2} />
      </mesh>
      {fill.outline.length > 0 && <Line points={fill.outline} segments color={color[k]} lineWidth={k === 'buildings' ? 1.6 : 1.2} transparent opacity={0.9} renderOrder={11} raycast={() => null} />}
    </group>
  )
}

function Centerlines({ geometry, dir }: { geometry: NonNullable<GisGeometry['centerlines']>; dir: string }) {
  const select = useGis((s) => s.select)
  if (!geometry.positions.length) return null
  return (
    <Line
      points={geometry.positions}
      segments
      color={color.centerlines}
      lineWidth={2.4}
      renderOrder={12}
      onClick={(e) => {
        if (!isClick(e) || e.faceIndex == null || !claims('gis')) return
        e.stopPropagation()
        const index = geometry.segFid[e.faceIndex]
        if (index != null) select({ layer: 'centerlines', index, props: geometry.props[index], dir })
      }}
    />
  )
}

function TreeDiscs({ trees, dir }: { trees: NonNullable<GisGeometry['trees']>; dir: string }) {
  const select = useGis((s) => s.select)
  const ref = useRef<THREE.InstancedMesh>(null)
  const count = trees.props.length
  const disc = useMemo(() => new THREE.CircleGeometry(1, 20).rotateX(-Math.PI / 2), [])
  useLayoutEffect(() => {
    const m = ref.current
    if (!m) return
    const o = new THREE.Object3D()
    for (let i = 0; i < count; i++) {
      const [x, y, z, r] = trees.items.subarray(i * 4, i * 4 + 4)
      o.position.set(x, y, z)
      o.scale.set(r, 1, r)
      o.updateMatrix()
      m.setMatrixAt(i, o.matrix)
    }
    m.instanceMatrix.needsUpdate = true
    m.computeBoundingSphere()
  }, [trees, count])
  return (
    <instancedMesh
      ref={ref}
      args={[disc, undefined, count]}
      renderOrder={13}
      onClick={(e) => {
        if (!isClick(e) || e.instanceId == null || !claims('gis')) return
        e.stopPropagation()
        select({ layer: 'trees', index: e.instanceId, props: trees.props[e.instanceId], dir })
      }}
    >
      <meshBasicMaterial color={color.trees} transparent opacity={0.55} depthWrite={false} side={THREE.DoubleSide} />
    </instancedMesh>
  )
}

/** The selected feature, outlined in white. */
function Highlight({ geometry, dir }: { geometry: GisGeometry; dir: string }) {
  const sel = useGis((s) => s.selected)
  const points = useMemo(() => {
    if (!sel || sel.dir !== dir) return null
    if (sel.layer === 'trees') {
      const t = geometry.trees
      if (!t) return null
      const [x, y, z, r] = t.items.subarray(sel.index * 4, sel.index * 4 + 4)
      const pts: number[] = []
      for (let k = 0; k <= 32; k++) pts.push(x + Math.cos((k / 32) * Math.PI * 2) * r, y + 0.05, z + Math.sin((k / 32) * Math.PI * 2) * r)
      return { pts, segments: false }
    }
    const src = sel.layer === 'centerlines' ? geometry.centerlines?.outlines : geometry.fills[sel.layer as keyof GisGeometry['fills']]?.outlines
    const own = src?.[sel.index]
    return own?.length ? { pts: own, segments: true } : null
  }, [sel, geometry, dir])
  if (!points) return null
  return <Line points={points.pts} segments={points.segments} color="#ffffff" lineWidth={3.5} renderOrder={20} depthTest={false} raycast={() => null} />
}

export function GisLayer({ dir, anchorUrl }: { dir: string; anchorUrl?: string }) {
  const [data, setData] = useState<{ summary: GisSummary; geometry: GisGeometry; anchor: Crs | null } | null>(null)
  const visible = useGis((s) => s.visible)
  const shown = useWorkspace((s) => s.layers.gis)
  const addDataset = useGis((s) => s.addDataset)

  useEffect(() => {
    let live = true
    Promise.all([
      loadGis(dir),
      anchorUrl
        ? fetch(anchorUrl)
            .then((r) => (r.ok ? r.json() : null))
            .then((t) => (t?.crs as Crs) ?? null)
            .catch(() => null)
        : Promise.resolve(null),
    ])
      .then(([g, anchor]) => {
        if (!live) return
        setData({ ...g, anchor })
        addDataset(dir, g.summary)
      })
      .catch((e) => console.warn(`GIS layers ${dir}:`, e))
    return () => {
      live = false
    }
  }, [dir, anchorUrl, addDataset])

  if (!data) return null
  // the tileset's own placement (preview: at the scene origin, 10 m per unit), then the extract's
  // frame within the tileset's
  const outer = tilesetPlacement({ crs: data.anchor ?? {} }, null)
  const inner = gisPlacement(data.summary.frame, data.anchor)
  const anchor = new AnchorNode(null, { offset: [outer.position.x, outer.position.y, outer.position.z], rotationY: outer.rotationY, scale: outer.scale }, 'tileset').child(
    { offset: inner.offset, rotationY: inner.rotationY },
    `gis:${dir}`,
  )
  const g = data.geometry
  return (
    // one group placed by the anchor chain (tileset -> extract frame), composed in float64
    <group visible={shown} ref={(o) => o && applyAnchor(o, anchor)}>
      <group>
        {LAYERS.map(({ key }) => {
          if (!visible[key]) return null
          if (key === 'centerlines') return g.centerlines ? <Centerlines key={key} geometry={g.centerlines} dir={dir} /> : null
          if (key === 'trees') return g.trees ? <TreeDiscs key={key} trees={g.trees} dir={dir} /> : null
          const fill = g.fills[key]
          return fill ? <FillLayer key={key} k={key} fill={fill} dir={dir} /> : null
        })}
        <Highlight geometry={g} dir={dir} />
      </group>
    </group>
  )
}
