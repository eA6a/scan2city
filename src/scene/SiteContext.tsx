import { Html } from '@react-three/drei'
import { GraduationCap, Hospital, MoonStar, ShoppingBag, ShoppingCart, TrainFront, Trees } from 'lucide-react'
import { useCallback, useMemo, useState } from 'react'
import * as THREE from 'three'
import type { PoiKind, SiteData, XZ } from '../lib/osm'
import { useStore } from '../store/useStore'
import { translate } from '../i18n'
import { PAL } from './palette'
import { TilesetLayer } from './TilesetLayer'
import type { MptTileset } from '../mpt/tileset'

/**
 * Real neighbourhood around the plot from OpenStreetMap, drawn like an architect's
 * white massing model so the coloured compound stays the hero.
 */

const WALL = new THREE.Color('#efe6d8')
const ROOF = new THREE.Color('#f8f3ea')
const TALL = new THREE.Color('#e6dccb')

const area2 = (pts: XZ[]) => {
  let a = 0
  for (let i = 0; i < pts.length; i++) {
    const [x0, z0] = pts[i]
    const [x1, z1] = pts[(i + 1) % pts.length]
    a += x0 * z1 - x1 * z0
  }
  return a
}

/** One merged, flat-shaded geometry for every building: extruded walls + triangulated roofs. */
function buildingsGeometry(site: SiteData, scale: number) {
  const pos: number[] = []
  const col: number[] = []
  const push = (x: number, y: number, z: number, c: THREE.Color) => {
    pos.push(x, y, z)
    col.push(c.r, c.g, c.b)
  }
  for (const b of site.buildings) {
    let pts = b.pts.map(([x, z]) => [x * scale, z * scale] as XZ)
    if (pts.length < 3) continue
    // walls face outwards when the ring winds clockwise in x/z (y up)
    if (area2(pts) > 0) pts = pts.reverse()
    const h = b.h * scale
    const wall = h > 3 ? TALL : WALL
    for (let i = 0; i < pts.length; i++) {
      const [x0, z0] = pts[i]
      const [x1, z1] = pts[(i + 1) % pts.length]
      push(x0, 0, z0, wall)
      push(x1, 0, z1, wall)
      push(x1, h, z1, wall)
      push(x0, 0, z0, wall)
      push(x1, h, z1, wall)
      push(x0, h, z0, wall)
    }
    const tris = THREE.ShapeUtils.triangulateShape(
      pts.map(([x, z]) => new THREE.Vector2(x, z)),
      [],
    )
    for (const [a, b2, c] of tris) {
      // roof faces up: wind so the normal points +y
      push(pts[a][0], h, pts[a][1], ROOF)
      push(pts[c][0], h, pts[c][1], ROOF)
      push(pts[b2][0], h, pts[b2][1], ROOF)
    }
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3))
  g.setAttribute('color', new THREE.Float32BufferAttribute(col, 3))
  g.computeVertexNormals()
  return g
}

/** Flat ribbons for road polylines, with round-ish joints so corners don't gap. */
function ribbonGeometry(lines: { pts: XZ[]; w: number }[], scale: number, y: number, extra = 0) {
  const pos: number[] = []
  const tri = (a: XZ, b: XZ, c: XZ) => pos.push(a[0], y, a[1], c[0], y, c[1], b[0], y, b[1])
  for (const { pts, w } of lines) {
    const half = ((w + extra) * scale) / 2
    const p = pts.map(([x, z]) => [x * scale, z * scale] as XZ)
    for (let i = 0; i < p.length - 1; i++) {
      const [x0, z0] = p[i]
      const [x1, z1] = p[i + 1]
      const len = Math.hypot(x1 - x0, z1 - z0) || 1
      const nx = (-(z1 - z0) / len) * half
      const nz = ((x1 - x0) / len) * half
      const a: XZ = [x0 + nx, z0 + nz]
      const b: XZ = [x1 + nx, z1 + nz]
      const c: XZ = [x1 - nx, z1 - nz]
      const d: XZ = [x0 - nx, z0 - nz]
      tri(a, b, c)
      tri(a, c, d)
    }
    for (const [x, z] of p) {
      for (let k = 0; k < 8; k++) {
        const t0 = (k / 8) * Math.PI * 2
        const t1 = ((k + 1) / 8) * Math.PI * 2
        tri([x, z], [x + Math.cos(t0) * half, z + Math.sin(t0) * half], [x + Math.cos(t1) * half, z + Math.sin(t1) * half])
      }
    }
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3))
  g.computeVertexNormals()
  return g
}

function polygonsGeometry(polys: XZ[][], scale: number, y: number) {
  const pos: number[] = []
  for (const poly of polys) {
    const pts = poly.map(([x, z]) => new THREE.Vector2(x * scale, z * scale))
    if (pts.length < 3) continue
    for (const [a, b, c] of THREE.ShapeUtils.triangulateShape(pts, [])) {
      const winding = THREE.ShapeUtils.isClockWise(pts) ? [a, b, c] : [a, c, b]
      for (const i of winding) pos.push(pts[i].x, y, pts[i].y)
    }
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3))
  g.computeVertexNormals()
  return g
}

const POI_ICON: Record<PoiKind, typeof Trees> = {
  school: GraduationCap,
  university: GraduationCap,
  hospital: Hospital,
  mosque: MoonStar,
  mall: ShoppingBag,
  supermarket: ShoppingCart,
  park: Trees,
  station: TrainFront,
}

export const formatDistance = (m: number, lang: 'en' | 'ar' = 'en') =>
  m < 950 ? `${Math.round(m / 10) * 10} ${translate(lang, 'm')}` : `${(m / 1000).toFixed(1)} ${translate(lang, 'km')}`

function PoiLabels({ site, scale }: { site: SiteData; scale: number }) {
  const lang = useStore((s) => s.lang)
  return (
    <group>
      {site.pois.map((p) => {
        const Icon = POI_ICON[p.kind]
        return (
          <Html key={`${p.kind}:${p.name}`} position={[p.x * scale, 2.2, p.z * scale]} center zIndexRange={[5, 0]} style={{ pointerEvents: 'none' }}>
            <div className="flex items-center gap-1.5 whitespace-nowrap rounded-full bg-white/92 py-1 pr-2.5 pl-1 text-xs font-bold text-stone-800 shadow-lg ring-1 ring-black/5">
              <span className="grid h-5 w-5 place-items-center rounded-full bg-brand text-brand-ink">
                <Icon size={12} />
              </span>
              <span className="max-w-[11rem] truncate">{lang === 'ar' && p.nameAr ? p.nameAr : p.name}</span>
              <span className="font-semibold text-stone-400">{formatDistance(p.d, lang)}</span>
            </div>
            <div className="mx-auto h-3 w-px bg-stone-900/30" />
          </Html>
        )
      })}
    </group>
  )
}

export function SiteContext() {
  const site = useStore((s) => s.site)
  const showLabels = useStore((s) => s.mode === 'showcase' && !s.selectedId && !s.attract)

  // a city-context tileset baked from this site replaces the geometry built here
  const [cityTileset, setCityTileset] = useState<string | null>(null)
  const onTileset = useCallback((url: string, ts: MptTileset) => {
    if (ts.kind === 'city') setCityTileset(url)
  }, [])
  const frame = useMemo(() => (site ? { lat: site.lat, lon: site.lon, rotation: site.rotation, cellMeters: site.cellMeters } : null), [site])

  const geo = useMemo(() => {
    if (!site || (cityTileset && site.tilesets?.includes(cityTileset))) return null
    const scale = 1 / site.cellMeters
    return {
      scale,
      buildings: buildingsGeometry(site, scale),
      casing: ribbonGeometry(site.roads, scale, 0.004, 5),
      roads: ribbonGeometry(site.roads.filter((r) => !r.major), scale, 0.012),
      major: ribbonGeometry(site.roads.filter((r) => r.major), scale, 0.016),
      greens: polygonsGeometry(site.greens, scale, 0.008),
      water: polygonsGeometry(site.water, scale, 0.01),
    }
  }, [site, cityTileset])

  if (!site) return null
  const scale = 1 / site.cellMeters
  return (
    <group>
      {site.tilesets?.map((url) => (
        <TilesetLayer key={url} url={url} frame={frame} onLoad={(ts) => onTileset(url, ts)} />
      ))}
      {geo && <SiteGeometry geo={geo} />}
      {showLabels && <PoiLabels site={site} scale={scale} />}
    </group>
  )
}

function SiteGeometry({ geo }: { geo: Record<'buildings' | 'casing' | 'roads' | 'major' | 'greens' | 'water', THREE.BufferGeometry> }) {
  return (
    <group>
      <mesh geometry={geo.buildings} castShadow receiveShadow>
        <meshStandardMaterial vertexColors flatShading roughness={0.9} side={THREE.DoubleSide} />
      </mesh>
      <mesh geometry={geo.casing} receiveShadow>
        <meshStandardMaterial color={PAL.sidewalk} roughness={1} side={THREE.DoubleSide} />
      </mesh>
      <mesh geometry={geo.roads} receiveShadow>
        <meshStandardMaterial color="#a39b92" roughness={1} side={THREE.DoubleSide} />
      </mesh>
      <mesh geometry={geo.major} receiveShadow>
        <meshStandardMaterial color={PAL.asphalt} roughness={1} side={THREE.DoubleSide} />
      </mesh>
      <mesh geometry={geo.greens} receiveShadow>
        <meshStandardMaterial color={PAL.grass} roughness={1} side={THREE.DoubleSide} />
      </mesh>
      <mesh geometry={geo.water}>
        <meshStandardMaterial color={PAL.pool} roughness={0.2} side={THREE.DoubleSide} />
      </mesh>
    </group>
  )
}
