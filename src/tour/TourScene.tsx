import { CameraControls, CameraControlsImpl } from '@react-three/drei'
import { useFrame, useThree, type ThreeEvent } from '@react-three/fiber'
import { useEffect, useMemo, useRef } from 'react'
import * as THREE from 'three'
import { roomLinks, route, tourRooms, viewpointOf, type Plan, type Room } from '../lib/plans'
import { useStore } from '../store/useStore'
import { buildInterior, stairPath } from './buildInterior'
import { pose, useTourUi } from './tourState'

const { ACTION } = CameraControlsImpl
const EYE = 1.6
const WALK_SPEED = 1.7 // m/s
const LOOK = 0.1 // walk mode: target sits this far in front of the eye

interface Anim {
  t: number
  dur: number
  at: (k: number, pos: THREE.Vector3, target: THREE.Vector3) => void
  done?: () => void
}

const ease = (k: number) => (k < 0.5 ? 4 * k * k * k : 1 - Math.pow(-2 * k + 2, 3) / 2)

/** Painted evening-gold sky for when no real view was captured. */
function SkyDome() {
  const geo = useMemo(() => {
    const g = new THREE.SphereGeometry(400, 32, 16)
    const col: number[] = []
    const top = new THREE.Color('#8fb3d9')
    const mid = new THREE.Color('#f3d6b0')
    const low = new THREE.Color('#d9c2a0')
    const c = new THREE.Color()
    const p = g.attributes.position
    for (let i = 0; i < p.count; i++) {
      const y = p.getY(i) / 400
      if (y > 0) c.copy(mid).lerp(top, Math.pow(y, 0.6))
      else c.copy(mid).lerp(low, Math.min(1, -y * 4))
      col.push(c.r, c.g, c.b)
    }
    g.setAttribute('color', new THREE.Float32BufferAttribute(col, 3))
    return g
  }, [])
  return (
    <mesh geometry={geo}>
      <meshBasicMaterial vertexColors side={THREE.BackSide} depthWrite={false} toneMapped={false} />
    </mesh>
  )
}

/** Warm ceiling light in the main rooms (no shadows): interiors read lived-in, not cave-dark. */
function RoomLights({ plan, yaw }: { plan: Plan; yaw: number }) {
  const lights = useMemo(() => {
    const main = plan.rooms
      .filter((r) => !r.outdoor && ['living', 'family', 'majlis', 'master', 'bedroom', 'kitchen', 'dining'].includes(r.kind))
      .sort((a, b) => b.w * b.d - a.w * a.d)
      .slice(0, plan.villa ? 6 : 4)
    const m = new THREE.Matrix4().makeRotationY(yaw)
    return main.map((r) => ({ id: r.id, p: new THREE.Vector3(r.u + r.w / 2, r.level * plan.levelHeight + plan.ceiling - 0.35, r.v + r.d / 2).applyMatrix4(m) }))
  }, [plan, yaw])
  return (
    <>
      {lights.map((l) => (
        <pointLight key={l.id} position={l.p} intensity={9} distance={9} decay={1.6} color="#ffe6c8" />
      ))}
    </>
  )
}

export interface TourSceneProps {
  plan: Plan
  /** World rotation of the plan (radians, about y) so it lines up with the captured view. */
  yaw: number
  /** Floor height above the street (m): the painted sky drops the horizon for high floors. */
  height: number
  cube: THREE.CubeTexture | null
  /** World direction the main windows face, for the sunlight. */
  facade: [number, number]
}

export function TourScene({ plan, yaw, height, cube, facade }: TourSceneProps) {
  const interior = useMemo(() => buildInterior(plan, { cutHeight: plan.villa ? 1.45 : 1.3 }), [plan])
  useEffect(() => () => interior.dispose(), [interior])
  const links = useMemo(() => roomLinks(plan), [plan])
  const group = useRef<THREE.Group>(null)
  const controls = useRef<CameraControlsImpl>(null)
  const scene = useThree((s) => s.scene)
  const camera = useThree((s) => s.camera) as THREE.PerspectiveCamera
  const anim = useRef<Anim | null>(null)
  const cursor = useRef<THREE.Mesh>(null)
  const autoToken = useRef(0)
  const LH = plan.levelHeight

  // real view outside the windows (or the painted sky)
  const studio = useMemo(() => new THREE.Color('#ebe2d5'), [])
  useEffect(() => {
    scene.environment = cube
    scene.environmentIntensity = cube ? 0.85 : 0
    return () => {
      scene.background = null
      scene.environment = null
    }
  }, [scene, cube])
  const sky = useRef<THREE.Group>(null)
  const studioFloor = useRef<THREE.Mesh>(null)

  // plan <-> world helpers (the plan group only rotates)
  const rot = useMemo(() => new THREE.Matrix4().makeRotationY(yaw), [yaw])
  const inv = useMemo(() => new THREE.Matrix4().makeRotationY(-yaw), [yaw])
  const W = (u: number, y: number, v: number) => new THREE.Vector3(u, y, v).applyMatrix4(rot)
  const toPlan = (p: THREE.Vector3) => p.clone().applyMatrix4(inv)

  const roomAt = (u: number, v: number, level: number): Room | null =>
    plan.rooms.find((r) => r.level === level && u > r.u - 0.05 && u < r.u + r.w + 0.05 && v > r.v - 0.05 && v < r.v + r.d + 0.05 && r.kind !== 'garden') ??
    plan.rooms.find((r) => r.level === level && u > r.u && u < r.u + r.w && v > r.v && v < r.v + r.d) ??
    null

  const setWalkControls = (walk: boolean) => {
    const c = controls.current
    if (!c) return
    if (walk) {
      c.minDistance = c.maxDistance = LOOK
      c.azimuthRotateSpeed = -0.32
      c.polarRotateSpeed = -0.32
      c.minPolarAngle = 0.45
      c.maxPolarAngle = 2.5
      c.mouseButtons.left = ACTION.ROTATE
      c.mouseButtons.right = ACTION.NONE
      c.mouseButtons.wheel = ACTION.NONE
      c.touches.one = ACTION.TOUCH_ROTATE
      c.touches.two = ACTION.NONE
      c.touches.three = ACTION.NONE
      c.draggingSmoothTime = 0.08
    } else {
      c.minDistance = 4
      c.maxDistance = 48
      c.azimuthRotateSpeed = 1
      c.polarRotateSpeed = 1
      c.minPolarAngle = 0.12
      c.maxPolarAngle = 1.3
      c.mouseButtons.left = ACTION.ROTATE
      c.mouseButtons.right = ACTION.TRUCK
      c.mouseButtons.wheel = ACTION.DOLLY
      c.touches.one = ACTION.TOUCH_ROTATE
      c.touches.two = ACTION.TOUCH_DOLLY_TRUCK
      c.touches.three = ACTION.NONE
      c.draggingSmoothTime = 0.12
    }
  }

  const start = (a: Anim) => {
    const c = controls.current
    if (!c) return
    c.minDistance = 0.01
    c.maxDistance = 1000
    c.minPolarAngle = 0
    c.maxPolarAngle = Math.PI
    c.enabled = false
    anim.current = a
  }

  /** Bird's-eye "dollhouse" of a level, from the facade side. */
  const overview = (level: number, instant = false) => {
    autoToken.current++
    useTourUi.setState({ mode: 'dollhouse', auto: false })
    const span = Math.max(plan.w, plan.d + (plan.villa ? 4 : 1.6))
    const target = W(plan.w / 2, level * LH + 0.4, plan.d / 2 - (plan.villa ? 0 : 0.5))
    const dist = span * 1.45 + 4
    const pos = W(plan.w / 2 - dist * 0.32, level * LH + dist * 0.72, plan.d / 2 - dist * 0.62)
    const c = controls.current
    if (!c) return
    if (instant) {
      setWalkControls(false)
      void c.setLookAt(pos.x, pos.y, pos.z, target.x, target.y, target.z, false)
      return
    }
    const p0 = c.getPosition(new THREE.Vector3())
    const t0 = c.getTarget(new THREE.Vector3())
    start({
      t: 0,
      dur: 1.3,
      at: (k, p, t) => {
        const e = ease(k)
        p.lerpVectors(p0, pos, e)
        t.lerpVectors(t0, target, e)
      },
      done: () => setWalkControls(false),
    })
  }

  /** Walk (through doorways, and up or down the stairs) to a room's viewpoint. */
  const walkTo = (roomId: string, at?: { u: number; v: number }): Promise<void> =>
    new Promise((resolve) => {
      const c = controls.current
      const room = plan.rooms.find((r) => r.id === roomId)
      if (!c || !room) return resolve()
      const vp = viewpointOf(plan, links, room)
      const dest = at ?? { u: vp.u, v: vp.v }
      const eye = c.getPosition(new THREE.Vector3())
      const here = toPlan(eye)
      const fromDollhouse = useTourUi.getState().mode === 'dollhouse'
      const curLevel = useTourUi.getState().level
      const pts: THREE.Vector3[] = []
      let lookEnd = W(vp.lu, 0, vp.lv)
      if (at) {
        const d = W(at.u - here.x, 0, at.v - here.z)
        if (d.lengthSq() > 0.01) lookEnd = d.normalize()
      }
      if (fromDollhouse) {
        // swoop down from the dollhouse straight into the room
        const p0 = eye.clone()
        const t0 = c.getTarget(new THREE.Vector3())
        const p1 = W(dest.u, room.level * LH + EYE, dest.v)
        const t1 = p1.clone().add(lookEnd.clone().multiplyScalar(LOOK))
        useTourUi.setState({ mode: 'walk', level: room.level })
        start({
          t: 0,
          dur: 1.6,
          at: (k, p, t) => {
            const e = ease(k)
            p.lerpVectors(p0, p1, e)
            t.lerpVectors(t0, t1, e)
          },
          done: () => {
            setWalkControls(true)
            resolve()
          },
        })
        return
      }
      // route on the level we're on, taking the stairs between levels
      const startRoom = roomAt(here.x, here.z, curLevel)
      pts.push(W(here.x, curLevel * LH + EYE, here.z))
      const leg = (from: Room | null, toId: string, level: number) => {
        if (!from) return
        for (const l of route(links, from.id, toId)) {
          pts.push(W(l.u - l.nu * 0.55, level * LH + EYE, l.v - l.nv * 0.55))
          pts.push(W(l.u + l.nu * 0.55, level * LH + EYE, l.v + l.nv * 0.55))
        }
      }
      if (room.level === curLevel) leg(startRoom, room.id, curLevel)
      else {
        const dir = room.level > curLevel ? 1 : -1
        let lvl = curLevel
        let from = startRoom
        while (lvl !== room.level) {
          const stairsHere = plan.rooms.find((r) => r.level === lvl && r.kind === 'stairs')!
          leg(from, stairsHere.id, lvl)
          const flight = plan.stairs.find((s) => s.level === (dir > 0 ? lvl : lvl - 1))!
          const path = stairPath(flight, (dir > 0 ? lvl : lvl - 1) * LH, LH)
          const steps = dir > 0 ? path : [...path].reverse()
          for (const [u, v, y] of steps) pts.push(W(u, y + EYE, v))
          lvl += dir
          from = plan.rooms.find((r) => r.level === lvl && r.kind === 'stairs') ?? null
        }
        leg(from, room.id, lvl)
      }
      pts.push(W(dest.u, room.level * LH + EYE, dest.v))
      // drop points that double back on themselves
      const clean = pts.filter((p, i) => i === 0 || p.distanceTo(pts[i - 1]) > 0.15)
      if (clean.length < 2) clean.push(clean[0].clone().add(lookEnd.clone().multiplyScalar(0.01)))
      const curve = new THREE.CatmullRomCurve3(clean, false, 'centripetal', 0.3)
      const len = curve.getLength()
      const dir0 = c.getTarget(new THREE.Vector3()).sub(eye).normalize()
      useTourUi.setState({ level: room.level })
      const tangent = new THREE.Vector3()
      start({
        t: 0,
        dur: Math.max(0.7, len / WALK_SPEED),
        at: (k, p, t) => {
          const e = k < 1 ? 0.5 - Math.cos(k * Math.PI) / 2 : 1
          curve.getPointAt(Math.min(1, e), p)
          curve.getTangentAt(Math.min(0.999, Math.max(0.001, e)), tangent)
          tangent.y *= 0.3
          tangent.normalize()
          const look = new THREE.Vector3().copy(dir0).lerp(tangent, Math.min(1, k * 4)).lerp(lookEnd, THREE.MathUtils.smoothstep(k, 0.75, 1)).normalize()
          t.copy(p).add(look.multiplyScalar(LOOK))
        },
        done: () => {
          setWalkControls(true)
          resolve()
        },
      })
    })

  /** Slow look-around in place (auto tour). */
  const pan = (seconds: number, degrees: number): Promise<void> =>
    new Promise((resolve) => {
      const c = controls.current
      if (!c) return resolve()
      const p0 = c.getPosition(new THREE.Vector3())
      const d0 = c.getTarget(new THREE.Vector3()).sub(p0)
      const axis = new THREE.Vector3(0, 1, 0)
      start({
        t: 0,
        dur: seconds,
        at: (k, p, t) => {
          p.copy(p0)
          const a = THREE.MathUtils.degToRad(degrees) * Math.sin(k * Math.PI * 2) * 0.5
          t.copy(p0).add(d0.clone().applyAxisAngle(axis, a))
        },
        done: () => {
          setWalkControls(true)
          resolve()
        },
      })
    })

  // first frame: dollhouse overview
  useEffect(() => {
    camera.near = 0.05
    camera.far = 1200
    camera.fov = 62
    camera.updateProjectionMatrix()
    overview(useTourUi.getState().level, true)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [interior])

  // requests from the overlay
  const go = useTourUi((s) => s.go)
  const ov = useTourUi((s) => s.overview)
  const auto = useTourUi((s) => s.auto)
  useEffect(() => {
    if (go) {
      autoToken.current++
      useTourUi.setState({ auto: false })
      void walkTo(go.room)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [go])
  useEffect(() => {
    if (ov) overview(useTourUi.getState().level)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ov])
  useEffect(() => {
    useStore.getState().setTourAuto(auto)
    if (!auto) return
    const token = ++autoToken.current
    const stops = tourRooms(plan).filter((r) => !['bath', 'maid', 'laundry'].includes(r.kind))
    void (async () => {
      for (;;) {
        for (const r of stops) {
          if (autoToken.current !== token) return
          await walkTo(r.id)
          if (autoToken.current !== token) return
          await pan(4.5, 50)
        }
      }
    })()
    return () => {
      autoToken.current++
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auto])

  // per frame: run the camera animation, swap dollhouse/full walls, report where we are
  const camPos = new THREE.Vector3()
  const camTarget = new THREE.Vector3()
  useFrame((_, dt) => {
    const c = controls.current
    const a = anim.current
    if (c && a) {
      a.t += Math.min(dt, 0.1)
      const k = Math.min(1, a.t / a.dur)
      a.at(k, camPos, camTarget)
      void c.setLookAt(camPos.x, camPos.y, camPos.z, camTarget.x, camTarget.y, camTarget.z, false)
      if (k >= 1) {
        anim.current = null
        c.enabled = true
        a.done?.()
      }
    }
    const ui = useTourUi.getState()
    const eye = camera.position
    const local = toPlan(eye)
    const above = eye.y - ui.level * LH > plan.ceiling + 0.4
    // dollhouse: clean studio backdrop; walking: the real view (or painted sky) outside
    scene.background = above ? studio : cube
    if (sky.current) sky.current.visible = !above && !cube
    if (studioFloor.current) studioFloor.current.visible = above
    for (const L of interior.levels) {
      const show = above ? L.level <= ui.level : L.level <= ui.level + 1
      L.group.visible = show
      const top = above && L.level === ui.level
      L.full.visible = !top
      L.cut.visible = top
      L.ceiling.visible = !above || L.level < ui.level
      L.furniture.visible = ui.furnished
    }
    // where are we (minimap, room chips)
    const dir = new THREE.Vector3()
    camera.getWorldDirection(dir)
    const ld = dir.applyMatrix4(inv)
    pose.u = local.x
    pose.v = local.z
    pose.yaw = Math.atan2(ld.z, ld.x)
    pose.level = ui.level
    pose.walking = !above
    if (!above && !anim.current) {
      const r = roomAt(local.x, local.z, ui.level)
      if (r && r.id !== ui.room) useTourUi.setState({ room: r.id })
    }
  })

  // tap the floor to walk there (walk mode) or into that room (dollhouse)
  const onFloorClick = (e: ThreeEvent<MouseEvent>) => {
    if (e.delta > 6 || anim.current) return
    e.stopPropagation()
    const p = toPlan(e.point)
    const level = Math.round(p.y / LH)
    const r = roomAt(p.x, p.z, level)
    if (!r) return
    autoToken.current++
    useTourUi.setState({ auto: false })
    const ui = useTourUi.getState()
    if (ui.mode === 'dollhouse' && level !== ui.level) return
    const inset = (x: number, a: number, b: number) => Math.min(Math.max(x, a + 0.45), b - 0.45)
    void walkTo(r.id, { u: inset(p.x, r.u, r.u + r.w), v: inset(p.z, r.v, r.v + r.d) })
  }
  const onFloorMove = (e: ThreeEvent<PointerEvent>) => {
    const m = cursor.current
    if (!m) return
    m.visible = useTourUi.getState().mode === 'walk'
    m.position.copy(e.point).add(new THREE.Vector3(0, 0.02, 0))
  }

  // sunlight streaming in through the main windows (late afternoon)
  const sun = useMemo(() => {
    const [fx, fz] = facade
    const side = new THREE.Vector3(-fz, 0, fx)
    const centre = W(plan.w / 2, 0, plan.d / 2)
    const pos = centre
      .clone()
      .add(new THREE.Vector3(fx, 0, fz).multiplyScalar(14))
      .add(side.multiplyScalar(7))
      .add(new THREE.Vector3(0, 9 + (plan.villa ? 6 : 0), 0))
    return { pos, centre }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [facade, plan, yaw])
  const sunRef = useRef<THREE.DirectionalLight>(null)
  useEffect(() => {
    const l = sunRef.current
    if (!l) return
    l.target.position.copy(sun.centre)
    l.target.updateMatrixWorld()
    const s = Math.max(plan.w, plan.d) / 2 + (plan.villa ? 10 : 4)
    const cam = l.shadow.camera
    cam.left = -s
    cam.right = s
    cam.top = s
    cam.bottom = -s
    cam.near = 1
    cam.far = 80
    cam.updateProjectionMatrix()
  }, [sun, plan])

  return (
    <>
      <group ref={sky}>
        <SkyDome />
        <mesh rotation-x={-Math.PI / 2} position-y={-Math.max(height, 0.3)}>
          <circleGeometry args={[390, 48]} />
          <meshBasicMaterial color="#cdb894" toneMapped={false} />
        </mesh>
      </group>
      <mesh ref={studioFloor} rotation-x={-Math.PI / 2} position={[0, -0.32, 0]} receiveShadow>
        <circleGeometry args={[60, 48]} />
        <meshStandardMaterial color="#e3d8c8" roughness={1} />
      </mesh>
      <hemisphereLight args={['#eef4fb', '#e6d6c0', cube ? 0.9 : 1.25]} />
      <ambientLight intensity={0.22} />
      <RoomLights plan={plan} yaw={yaw} />
      <directionalLight ref={sunRef} position={sun.pos} intensity={3.2} color="#ffe2bf" castShadow shadow-mapSize={[2048, 2048]} shadow-bias={-0.0004} shadow-normalBias={0.03} />
      <group ref={group} rotation-y={yaw}>
        {interior.levels.map((L) => (
          <primitive key={L.level} object={L.group}>
            {L.floors.map((m) => (
              <primitive key={m.uuid} object={m} onClick={onFloorClick} onPointerMove={onFloorMove} onPointerOut={() => cursor.current && (cursor.current.visible = false)} />
            ))}
          </primitive>
        ))}
      </group>
      <mesh ref={cursor} rotation-x={-Math.PI / 2} visible={false} renderOrder={5}>
        <ringGeometry args={[0.22, 0.3, 32]} />
        <meshBasicMaterial color="#ffffff" transparent opacity={0.85} depthWrite={false} toneMapped={false} />
      </mesh>
      <CameraControls ref={controls} makeDefault smoothTime={0.25} />
    </>
  )
}
