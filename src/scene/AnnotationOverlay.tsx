/**
 * Workspace overlays in the 3D view, drawn on top of the model:
 * - the selected building's footprint (cyan);
 * - annotation: the pick's footprint (yellow), ridge line (pink), labelled footprints (dashed blue);
 * - measure: points and the measured line or polygon (orange).
 * Lon/lat go through the tileset anchor into the tileset frame (x east, z south, 1 unit = 10 m);
 * a footprint's height is read by casting a ray down onto the model.
 */
import { Line } from '@react-three/drei'
import { useThree } from '@react-three/fiber'
import { useEffect, useMemo, useState } from 'react'
import * as THREE from 'three'

import { outerRing, useAnnotation, type Geometry } from '../map/ValidationPanel'
import { loadBuildings } from '../workspace/buildings'
import { enToFrame, lonLatToEN, SCENE_PER_METRE, type Anchor } from '../workspace/geo'
import { useMeasure } from '../workspace/measure'
import { useWorkspace } from '../workspace/useWorkspace'

const ray = new THREE.Raycaster()

function toScene(a: Anchor, lon: number, lat: number): [number, number] {
  const [x, z] = enToFrame(a, ...lonLatToEN(a, lon, lat))
  return [x * SCENE_PER_METRE, z * SCENE_PER_METRE]
}

/** the selected building's footprint, from the shared index */
function useSelectedFootprint(): Geometry | null {
  const sel = useWorkspace((s) => s.selection)
  const [g, setG] = useState<Geometry | null>(null)
  useEffect(() => {
    let alive = true
    if (!sel?.id || sel.source === 'linz-check') return setG(null)
    void loadBuildings().then((m) => alive && setG(m.get(sel.id!)?.geometry ?? null))
    return () => {
      alive = false
    }
  }, [sel])
  return g
}

export function AnnotationOverlay() {
  const anchor = useWorkspace((s) => s.anchor)
  const tool = useWorkspace((s) => s.tool)
  const { footprint, ridge, labels } = useAnnotation()
  const measure = useMeasure()
  const selected = useSelectedFootprint()
  const scene = useThree((s) => s.scene)
  const invalidate = useThree((s) => s.invalidate)

  const lines = useMemo(() => {
    if (!anchor) return null
    const models: THREE.Object3D[] = []
    scene.traverse((o) => o.name.startsWith('tileset:') && models.push(o))
    // top of the model under a point (roof), else the ground plane
    const topAt = (x: number, z: number) => {
      ray.set(new THREE.Vector3(x, 1e4, z), new THREE.Vector3(0, -1, 0))
      return ray.intersectObjects(models, true)[0]?.point.y ?? 0
    }
    const ring = (coords: number[][]) => coords.map(([lon, lat]) => toScene(anchor, lon, lat))
    const onRoof = (g: Geometry) => {
      const r = ring(outerRing(g))
      const y = Math.max(...r.map(([x, z]) => topAt(x, z))) + 0.05
      return { y, pts: r.map(([x, z]) => new THREE.Vector3(x, y, z)) }
    }
    const out: { sel?: THREE.Vector3[]; pick?: THREE.Vector3[]; rid?: THREE.Vector3[]; lab: THREE.Vector3[]; meas: THREE.Vector3[] } = { lab: [], meas: [] }
    if (tool === 'annotate') {
      if (footprint) {
        const { y, pts } = onRoof(footprint)
        out.pick = pts
        if (ridge) out.rid = ring(ridge).map(([x, z]) => new THREE.Vector3(x, y + 0.02, z))
      }
      out.lab = labels.features.flatMap((f) => {
        const r = ring(outerRing(f.geometry))
        const y = topAt(r[0][0], r[0][1]) + 0.05
        const pts = r.map(([x, z]) => new THREE.Vector3(x, y, z))
        return pts.slice(1).flatMap((p, i) => [pts[i], p])
      })
    } else if (selected) out.sel = onRoof(selected).pts
    if (tool === 'measure') {
      out.meas = measure.points.map((p) => {
        const [x, z] = toScene(anchor, p.lon, p.lat)
        return new THREE.Vector3(x, p.h != null ? p.h * SCENE_PER_METRE : topAt(x, z), z)
      })
      if (measure.mode === 'area' && out.meas.length > 2) out.meas.push(out.meas[0])
    }
    return out
  }, [anchor, tool, footprint, ridge, labels, scene, measure, selected])
  useEffect(() => invalidate(), [lines, invalidate])

  if (!lines) return null
  const off = { depthTest: false, raycast: () => null }
  return (
    <group>
      {lines.sel && <Line points={lines.sel} color="#22d3ee" lineWidth={3} renderOrder={30} {...off} />}
      {lines.lab.length > 0 && <Line points={lines.lab} segments color="#2166ac" lineWidth={2} dashed dashSize={0.3} gapSize={0.15} renderOrder={30} {...off} />}
      {lines.pick && <Line points={lines.pick} color="#ffd400" lineWidth={3} renderOrder={31} {...off} />}
      {lines.rid && <Line points={lines.rid} color="#e7298a" lineWidth={4} renderOrder={32} {...off} />}
      {lines.meas.length > 1 && <Line points={lines.meas} color="#f97316" lineWidth={3} renderOrder={33} {...off} />}
      {lines.meas.map((p, i) => (
        <mesh key={i} position={p} renderOrder={34} raycast={() => null}>
          <sphereGeometry args={[0.08, 12, 8]} />
          <meshBasicMaterial color="#f97316" depthTest={false} />
        </mesh>
      ))}
    </group>
  )
}
