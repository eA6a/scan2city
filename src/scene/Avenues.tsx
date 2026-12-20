import type { ThreeEvent } from '@react-three/fiber'
import { useMemo } from 'react'
import * as THREE from 'three'
import { GRID } from '../lib/buildings'
import { avenueFits } from '../lib/avenue'
import { AVENUE_HALF, sampleCurve, snapPoint } from '../lib/curves'
import { useStore } from '../store/useStore'
import { deleteMaterial } from './Buildings'
import { PAL } from './palette'
import { useLook } from './look'
import { setMap, surfaceTextures } from './textures'

/** Triangle strip following the samples, offset sideways by [from, to] (negative = left). */
function strip(samples: THREE.Vector3[], from: number, to: number, y: number, out: number[], range?: [number, number]) {
  const [a, b] = range ?? [0, samples.length - 1]
  const n = new THREE.Vector3()
  const L: THREE.Vector3[] = []
  const R: THREE.Vector3[] = []
  for (let i = a; i <= b; i++) {
    const p0 = samples[Math.max(i - 1, 0)]
    const p1 = samples[Math.min(i + 1, samples.length - 1)]
    n.set(-(p1.z - p0.z), 0, p1.x - p0.x).normalize()
    L.push(samples[i].clone().addScaledVector(n, from).setY(y))
    R.push(samples[i].clone().addScaledVector(n, to).setY(y))
  }
  for (let i = 0; i < L.length - 1; i++) {
    out.push(L[i].x, y, L[i].z, R[i].x, y, R[i].z, R[i + 1].x, y, R[i + 1].z)
    out.push(L[i].x, y, L[i].z, R[i + 1].x, y, R[i + 1].z, L[i + 1].x, y, L[i + 1].z)
  }
}

const geom = (pos: number[]) => {
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3))
  // world-space UVs so textures tile evenly along any curve
  const uv: number[] = []
  for (let i = 0; i < pos.length; i += 3) uv.push(pos[i], pos[i + 2])
  g.setAttribute('uv', new THREE.Float32BufferAttribute(uv, 2))
  g.computeVertexNormals()
  return g
}

/** Disc to round off road ends and smooth joins between avenues. */
function cap(p: THREE.Vector3, r: number, y: number, out: number[]) {
  for (let k = 0; k < 16; k++) {
    const t0 = (k / 16) * Math.PI * 2
    const t1 = ((k + 1) / 16) * Math.PI * 2
    out.push(p.x, y, p.z, p.x + Math.cos(t1) * r, y, p.z + Math.sin(t1) * r, p.x + Math.cos(t0) * r, y, p.z + Math.sin(t0) * r)
  }
}

export function avenueGeometry(pts: [number, number][], size = GRID) {
  const s = sampleCurve(pts, 0.12, size)
  const walk: number[] = []
  const asphalt: number[] = []
  const lines: number[] = []
  const w = AVENUE_HALF
  strip(s, -w - 0.16, w + 0.16, 0.04, walk)
  strip(s, -w, w, 0.075, asphalt)
  for (const end of [s[0], s[s.length - 1]]) {
    cap(end, w + 0.16, 0.04, walk)
    cap(end, w, 0.075, asphalt)
  }
  // solid edge lines
  strip(s, -w + 0.05, -w + 0.09, 0.079, lines)
  strip(s, w - 0.09, w - 0.05, 0.079, lines)
  // dashed centre line: 0.24 on, 0.2 off
  let dist = 0
  let start = -1
  for (let i = 1; i < s.length; i++) {
    dist += s[i].distanceTo(s[i - 1])
    const on = dist % 0.44 < 0.24
    if (on && start < 0) start = i
    if ((!on || i === s.length - 1) && start >= 0) {
      if (i - start >= 1) strip(s, -0.022, 0.022, 0.079, lines, [start, i])
      start = -1
    }
  }
  return { walk: geom(walk), asphalt: geom(asphalt), lines: geom(lines) }
}

const MAT = {
  walk: new THREE.MeshStandardMaterial({ color: PAL.sidewalk, roughness: 1, side: THREE.DoubleSide }),
  asphalt: new THREE.MeshStandardMaterial({ color: PAL.asphalt, roughness: 0.95, side: THREE.DoubleSide }),
  lines: new THREE.MeshBasicMaterial({ color: PAL.marking, side: THREE.DoubleSide }),
  ghostOk: new THREE.MeshBasicMaterial({ color: '#3d9bff', transparent: true, opacity: 0.55, depthWrite: false, side: THREE.DoubleSide }),
  ghostBad: new THREE.MeshBasicMaterial({ color: '#ff5a4f', transparent: true, opacity: 0.55, depthWrite: false, side: THREE.DoubleSide }),
}

function Avenue({ id, pts, size }: { id: string; pts: [number, number][]; size: number }) {
  const g = useMemo(() => avenueGeometry(pts, size), [pts, size])
  const doomed = useStore((s) => s.mode === 'editor' && s.tool === 'delete' && s.hoverCurveId === id)
  const look = useLook()
  const tex = surfaceTextures()
  setMap(MAT.walk, look.realistic ? tex.pavers : null, look.sidewalk)
  setMap(MAT.asphalt, look.realistic ? tex.asphalt : null, look.asphalt)

  const down = (e: ThreeEvent<PointerEvent>) => {
    const s = useStore.getState()
    if (s.mode !== 'editor' || s.tool !== 'delete' || e.button !== 0) return
    e.stopPropagation()
    s.removeCurve(id)
  }
  const over = (e: ThreeEvent<PointerEvent>) => {
    const s = useStore.getState()
    if (s.mode === 'editor' && s.tool === 'delete') {
      e.stopPropagation()
      s.setHoverCurve(id)
    }
  }
  const out = () => {
    const s = useStore.getState()
    if (s.hoverCurveId === id) s.setHoverCurve(null)
  }
  return (
    <group>
      <mesh geometry={g.walk} material={MAT.walk} receiveShadow onPointerDown={down} onPointerOver={over} onPointerOut={out} />
      <mesh geometry={g.asphalt} material={MAT.asphalt} receiveShadow />
      <mesh geometry={g.lines} material={MAT.lines} />
      {doomed && <mesh geometry={g.walk} material={deleteMaterial} position-y={0.06} />}
    </group>
  )
}

/** Live preview of the avenue being drawn: placed points + the pointer, blue if it fits. */
function Draft() {
  const draft = useStore((s) => s.draft)
  const hover = useStore((s) => s.hover)
  const tool = useStore((s) => s.tool)
  const layout = useStore((s) => s.layout)
  const size = layout.gridSize ?? GRID
  const preview = useMemo(() => {
    if (tool !== 'avenue') return null
    const pts = [...draft]
    if (hover) pts.push(snapPoint(layout, hover.gx, hover.gz, draft))
    const dedup = pts.filter((p, i) => i === 0 || p[0] !== pts[i - 1][0] || p[1] !== pts[i - 1][1])
    return { pts: dedup, ok: dedup.length < 2 || avenueFits(layout, dedup), cursor: pts[pts.length - 1] }
  }, [draft, hover, tool, layout])
  const g = useMemo(() => (preview && preview.pts.length >= 2 ? avenueGeometry(preview.pts, size) : null), [preview, size])
  if (!preview) return null
  const mat = preview.ok ? MAT.ghostOk : MAT.ghostBad
  return (
    <group position-y={0.04}>
      {g && <mesh geometry={g.walk} material={mat} />}
      {preview.pts.map(([x, z], i) => (
        <mesh key={i} position={[x - size / 2, 0.1, z - size / 2]} rotation-x={-Math.PI / 2} material={mat}>
          <ringGeometry args={[i === preview.pts.length - 1 ? 0.16 : 0.1, i === preview.pts.length - 1 ? 0.24 : 0.17, 24]} />
        </mesh>
      ))}
    </group>
  )
}

export function Avenues() {
  const curves = useStore((s) => s.layout.curves)
  const size = useStore((s) => s.layout.gridSize ?? GRID)
  const editing = useStore((s) => s.mode === 'editor')
  return (
    <group>
      {curves.map((c) => (
        <Avenue key={c.id} id={c.id} pts={c.pts} size={size} />
      ))}
      {editing && <Draft />}
    </group>
  )
}
