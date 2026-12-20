/**
 * The engineering area, its contours and an imported file, drawn in a tileset's local frame (metres, y up): mount
 * it inside the tileset's placed group.
 */
import { useThree } from '@react-three/fiber'
import { useEffect, useMemo } from 'react'
import * as THREE from 'three'

import { areaOf, contourSegments, differenceMesh, ringSegments, useEngineering } from '../engineering/store'
import type { EarthworkReport, ImportGeometry } from '../engineering/types'

/** Metres above the analysed surface: the streamed terrain is coarser than the contours' TIN. */
const LIFT = 0.4

function Segments({ positions, color, opacity, onTop = false }: { positions: Float32Array; color: string; opacity: number; onTop?: boolean }) {
  const geometry = useMemo(() => new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(positions, 3)), [positions])
  useEffect(() => () => geometry.dispose(), [geometry])
  return (
    <lineSegments geometry={geometry} renderOrder={5}>
      <lineBasicMaterial color={color} transparent opacity={opacity} depthTest={!onTop} depthWrite={false} toneMapped={false} />
    </lineSegments>
  )
}

function Imported({ positions, indices, lines }: ImportGeometry) {
  const geometry = useMemo(() => new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(positions, 3)).setIndex(new THREE.BufferAttribute(indices, 1)), [positions, indices])
  useEffect(() => () => geometry.dispose(), [geometry])
  return (
    <group name="engineering-import">
      {indices.length > 0 && (
        <mesh geometry={geometry}>
          <meshStandardMaterial color="#38bdf8" side={THREE.DoubleSide} flatShading roughness={0.8} polygonOffset polygonOffsetFactor={-1} />
        </mesh>
      )}
      {/* plan lines have no height of their own, so the ground must not hide them */}
      {lines.length > 0 && <Segments positions={lines} color="#e11d48" opacity={1} onTop />}
    </group>
  )
}

function CutFillMap({ map, max_cut, max_fill }: EarthworkReport) {
  const geometry = useMemo(() => {
    const m = differenceMesh(map, Math.max(max_cut, max_fill), LIFT)
    return new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(m.positions, 3)).setAttribute('color', new THREE.BufferAttribute(m.colors, 3)).setIndex(new THREE.BufferAttribute(m.indices, 1))
  }, [map, max_cut, max_fill])
  useEffect(() => () => geometry.dispose(), [geometry])
  return (
    <mesh geometry={geometry} name="engineering-cut-fill">
      <meshBasicMaterial vertexColors side={THREE.DoubleSide} toneMapped={false} />
    </mesh>
  )
}

/** The envelope as a translucent prism from the ground to the height allowed. */
function Envelope({ ring, base, height }: { ring: [number, number][]; base: number; height: number }) {
  const geometry = useMemo(() => {
    const shape = new THREE.Shape(ring.map(([x, z]) => new THREE.Vector2(x, -z)))
    const g = new THREE.ExtrudeGeometry(shape, { depth: Math.max(0.1, height), bevelEnabled: false })
    // the shape is drawn in x, -z and extruded along +z: stand it up
    g.rotateX(-Math.PI / 2)
    g.translate(0, base, 0)
    return g
  }, [ring, base, height])
  useEffect(() => () => geometry.dispose(), [geometry])
  return (
    <mesh geometry={geometry} name="engineering-envelope" renderOrder={4}>
      <meshBasicMaterial color="#10b981" transparent opacity={0.22} depthWrite={false} side={THREE.DoubleSide} toneMapped={false} />
    </mesh>
  )
}

function boxEdges(x0: number, y0: number, z0: number, x1: number, y1: number, z1: number) {
  const box = new THREE.BoxGeometry(x1 - x0, y1 - y0, z1 - z0)
  box.translate((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2)
  const edges = new THREE.EdgesGeometry(box)
  const positions = edges.getAttribute('position').array as Float32Array
  box.dispose()
  edges.dispose()
  return positions
}

/** `heights`: the tileset's lowest and highest point, the box's extent until the area is analysed. */
export function EngineeringOverlay({ heights }: { heights: [number, number] }) {
  const { open, cx, cz, size, terrain, showContours, imported, showImported, earthwork, showEarthwork, parcel, envelope, maxHeight, reshaping, corner } = useEngineering()
  const invalidate = useThree((s) => s.invalidate)
  const [lo, hi] = terrain ? [terrain.z_min, terrain.z_max] : heights
  const box = useMemo(() => {
    const a = areaOf({ cx, cz, size })
    return boxEdges(a.minX, lo, a.minZ, a.maxX, hi, a.maxZ)
  }, [cx, cz, size, lo, hi])
  const lines = useMemo(() => terrain && { index: contourSegments(terrain.contours, true, LIFT), minor: contourSegments(terrain.contours, false, LIFT) }, [terrain])
  const plan = useMemo(() => parcel && ringSegments(parcel, lo + LIFT), [parcel, lo])
  const env = useMemo(() => envelope && envelope.length > 2 && ringSegments(envelope, lo + LIFT), [envelope, lo])
  useEffect(() => invalidate(), [invalidate, open, box, lines, showContours, imported, showImported, earthwork, showEarthwork, plan, env, maxHeight, reshaping, corner])
  if (!open) return null
  return (
    <group name="engineering">
      <Segments positions={box} color="#f97316" opacity={0.9} />
      {earthwork && showEarthwork && <CutFillMap {...earthwork} />}
      {imported && showImported && <Imported {...imported.geometry} />}
      {plan && <Segments positions={plan} color="#2563eb" opacity={1} onTop />}
      {parcel && reshaping &&
        parcel.map(([x, z], i) => (
          <mesh key={i} position={[x, lo + LIFT, z]} renderOrder={6} name="engineering-corner">
            <sphereGeometry args={[i === corner ? 2.2 : 1.4, 12, 8]} />
            <meshBasicMaterial color={i === corner ? '#f97316' : '#2563eb'} depthTest={false} toneMapped={false} />
          </mesh>
        ))}
      {env && <Segments positions={env} color="#059669" opacity={1} onTop />}
      {envelope && envelope.length > 2 && <Envelope ring={envelope.slice(0, -1)} base={lo} height={maxHeight} />}
      {lines && showContours && (
        <>
          <Segments positions={lines.minor} color="#fde68a" opacity={0.75} />
          <Segments positions={lines.index} color="#f59e0b" opacity={1} />
        </>
      )}
    </group>
  )
}
