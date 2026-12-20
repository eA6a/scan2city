import { useFrame } from '@react-three/fiber'
import { SHOW_DEMO } from './preview'
import { useEffect, useMemo } from 'react'
import * as THREE from 'three'
import { GRID } from '../lib/buildings'
import { DEMO_SUN_DIR } from '../lib/sunDemo'
import { useStore } from '../store/useStore'
import { useLook, useSun } from './look'
import { useSkyDerived } from './skyDerived'
import { surfaceTextures, tiled } from './textures'
import { PAL } from './palette'
import { buildingMaterials, najdiOldTown } from './models'

/** Mud-brick old towns on the dunes: the compound reads as Saudi from every orbit angle. */
function OldTowns() {
  const geo = useMemo(() => najdiOldTown(), [])
  const gridSize = useStore((s) => s.layout.gridSize ?? GRID)
  const back = -Math.max(46, gridSize / 2 + 18)
  return (
    <group>
      <mesh geometry={geo} material={buildingMaterials} position={[-34, 0, back]} rotation-y={0.3} scale={1.6} castShadow receiveShadow />
      <mesh geometry={geo} material={buildingMaterials} position={[40, 0, back - 10]} rotation-y={-0.5} scale={1.2} receiveShadow />
    </group>
  )
}

const HALF = GRID / 2
const SHORE = HALF + 2.05

function Sky() {
  const mat = useMemo(
    () =>
      new THREE.ShaderMaterial({
        side: THREE.BackSide,
        depthWrite: false,
        fog: false,
        uniforms: {
          horizon: { value: new THREE.Color(PAL.horizon) },
          mid: { value: new THREE.Color('#f4c3a0') },
          zenith: { value: new THREE.Color('#a9bfdc') },
          sunColor: { value: new THREE.Color('#fff1d6') },
          sunDir: { value: new THREE.Vector3(...DEMO_SUN_DIR).normalize() },
          sunVis: { value: 1 },
        },
        vertexShader: /* glsl */ `
          varying vec3 vDir;
          void main() {
            vDir = normalize(position);
            vec4 p = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
            gl_Position = p.xyww;
          }`,
        fragmentShader: /* glsl */ `
          uniform vec3 horizon; uniform vec3 mid; uniform vec3 zenith; uniform vec3 sunColor; uniform vec3 sunDir; uniform float sunVis;
          varying vec3 vDir;
          void main() {
            float y = vDir.y;
            vec3 c = mix(horizon, mid, smoothstep(0.0, 0.12, y));
            c = mix(c, zenith, smoothstep(0.08, 0.65, y));
            float s = max(dot(normalize(vDir), sunDir), 0.0);
            c += sunColor * sunVis * step(-0.02, sunDir.y) * (pow(s, 600.0) * 1.2 + pow(s, 12.0) * 0.25);
            gl_FragColor = vec4(c, 1.0);
            #include <colorspace_fragment>
          }`,
      }),
    [],
  )
  const look = useLook()
  const sun = useSun()
  const sky = useSkyDerived()
  useEffect(() => {
    mat.uniforms.sunDir.value.set(...sun).normalize()
    mat.uniforms.horizon.value.set(look.horizon)
    mat.uniforms.mid.value.set(look.skyMid)
    mat.uniforms.zenith.value.set(look.zenith)
    mat.uniforms.sunColor.value.set(sky ? look.sun : '#fff1d6')
    mat.uniforms.sunVis.value = sky?.look.sunVisible ?? 1
  }, [mat, sun, look, sky])
  return (
    <mesh material={mat} frustumCulled={false} renderOrder={-1}>
      <sphereGeometry args={[400, 32, 16]} />
    </mesh>
  )
}

/** Faceted low-poly sea: waves displaced in the vertex shader, flat shading picks up the facets. */
function Water() {
  const { mat, uniforms } = useMemo(() => {
    const uniforms = { uTime: { value: 0 } }
    const mat = new THREE.MeshStandardMaterial({
      color: PAL.water,
      flatShading: true,
      roughness: 0.18,
      metalness: 0.08,
      transparent: true,
      opacity: 0.94,
    })
    mat.onBeforeCompile = (shader) => {
      shader.uniforms.uTime = uniforms.uTime
      shader.vertexShader = shader.vertexShader
        .replace('#include <common>', '#include <common>\nuniform float uTime;')
        .replace(
          '#include <begin_vertex>',
          `#include <begin_vertex>
          vec4 wp = modelMatrix * vec4(position, 1.0);
          transformed.z += sin(wp.x * 0.55 + uTime * 0.9) * 0.06 + cos(wp.z * 0.7 + uTime * 1.2) * 0.05 + sin((wp.x + wp.z) * 1.3 + uTime * 1.7) * 0.02;`,
        )
    }
    return { mat, uniforms }
  }, [])
  const look = useLook()
  mat.color.set(look.water)
  useFrame((_, dt) => {
    uniforms.uTime.value += dt
  })
  return (
    <mesh material={mat} rotation-x={-Math.PI / 2} position={[0, -0.26, SHORE + 45]} receiveShadow>
      <planeGeometry args={[300, 90, 120, 36]} />
    </mesh>
  )
}

/** Soft low-poly dunes on the landward horizon for depth. */
function Dunes() {
  const geo = useMemo(() => {
    const g = new THREE.IcosahedronGeometry(1, 1)
    const p = g.attributes.position
    for (let i = 0; i < p.count; i++) if (p.getY(i) < 0) p.setY(i, 0)
    g.computeVertexNormals()
    return g
  }, [])
  const dunes: [number, number, number, number, number, number][] = [
    // x, z, sx, sy, sz, rotY
    [-60, -55, 30, 2.6, 12, 0.4],
    [-5, -85, 40, 3.6, 14, -0.2],
    [55, -62, 32, 3, 12, 0.3],
    [88, -10, 26, 2.4, 14, -0.6],
    [-90, -12, 28, 2.8, 14, 0.9],
    [-40, -120, 50, 6, 18, 0.1],
    [60, -125, 46, 5, 16, -0.3],
  ]
  return (
    <group>
      {dunes.map(([x, z, sx, sy, sz, r], i) => (
        <mesh key={i} geometry={geo} position={[x, -0.05, z]} scale={[sx, sy, sz]} rotation-y={r} receiveShadow>
          <meshStandardMaterial color={i % 2 ? '#e8d3ad' : '#e3caa0'} flatShading roughness={1} />
        </mesh>
      ))}
    </group>
  )
}

export function Environment() {
  const real = useStore((s) => s.site !== null)
  const look = useLook()
  const tex = useMemo(() => {
    const t = surfaceTextures()
    return { ground: tiled(t.concrete, 40), groundReal: tiled(t.concrete, 50), plot: tiled(t.concrete, 10) }
  }, [])
  const R = look.realistic
  // a streamed tileset brings its own terrain: the flat desert, plot and sea at y = 0 would cut
  // through it (hills poke out, hollows and the buildings in them sink under the sand)
  if (!SHOW_DEMO)
    return (
      <group>
        <Sky />
      </group>
    )
  return (
    <group>
      <Sky />
      {real ? (
        // real site: plain desert ground all around, the OSM context sits on top
        <mesh rotation-x={-Math.PI / 2} position={[0, -0.02, 0]} receiveShadow>
          <planeGeometry args={[400, 400]} />
          <meshStandardMaterial key={String(R)} color={look.ground} map={R ? tex.groundReal : null} roughness={1} />
        </mesh>
      ) : (
        // desert ground: stops at the quay so the sea can sit below it
        <mesh rotation-x={-Math.PI / 2} position={[0, -0.02, SHORE - 90]} receiveShadow>
          <planeGeometry args={[300, 180]} />
          <meshStandardMaterial key={String(R)} color={look.ground} map={R ? tex.ground : null} roughness={1} />
        </mesh>
      )}
      {/* graded plot */}
      <mesh position={[0, -0.01, 0]} receiveShadow>
        <boxGeometry args={[GRID + 0.4, 0.04, GRID + 0.4]} />
        <meshStandardMaterial key={String(R)} color={R ? '#ffffff' : look.plot} map={R ? tex.plot : null} roughness={1} />
      </mesh>
      {!real && (
        <>
          {/* promenade + quay along the waterfront */}
          <mesh position={[0, -0.005, HALF + 1.05]} receiveShadow>
            <boxGeometry args={[300, 0.05, 1.9]} />
            <meshStandardMaterial color={PAL.paving} roughness={0.95} />
          </mesh>
          <mesh position={[0, -0.2, SHORE]} receiveShadow castShadow>
            <boxGeometry args={[300, 0.44, 0.2]} />
            <meshStandardMaterial color={PAL.cream} roughness={0.9} />
          </mesh>
          <Water />
          <Dunes />
          <OldTowns />
        </>
      )}
    </group>
  )
}
