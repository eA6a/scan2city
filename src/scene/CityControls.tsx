import { CameraControls, CameraControlsImpl } from '@react-three/drei'
import { useSkyDerived } from './skyDerived'
import { useFrame, useThree } from '@react-three/fiber'
import { useEffect, useRef } from 'react'
import { Fog, Vector3 } from 'three'
import { cameraBridge } from '../workspace/useWorkspace'
import { compass, northOnScreen } from '../ui/compass'

const { ACTION } = CameraControlsImpl
const STEP = Math.PI / 4

/**
 * City-builder camera for streamed tilesets: the view stays over the ground at a steady tilt.
 * - left drag: grab and pan the ground; right (or middle) drag: rotate and tilt
 * - wheel: zoom toward the cursor
 * - W A S D / arrows: pan relative to the view; screen edges pan too
 * - Q / E: turn 45 degrees; R / F: tilt; + / -: zoom; Home: back to the start
 */
type Pose = { target: [number, number, number]; dist: number; polar: number; azimuth: number }
/** Whole town in view, three-quarter tilt (scene units: 10 m at the preview scale). */
const START: Pose = { target: [0, 0, 0], dist: 90, polar: 0.85, azimuth: -0.6 }

export function CityControls({ start = START }: { start?: Pose }) {
  const ref = useRef<CameraControlsImpl>(null)
  const keys = useRef(new Set<string>())
  const edge = useRef({ x: 0, y: 0 })
  const camera = useThree((s) => s.camera)
  const gl = useThree((s) => s.gl)

  useEffect(() => {
    const c = ref.current
    if (!c) return
    if ('fov' in camera) {
      camera.fov = 40
      camera.near = 0.05 // half a metre at the tileset scale: street-level views are not clipped
      camera.updateProjectionMatrix()
    }
    c.minDistance = 1.5
    c.maxDistance = 260
    c.minPolarAngle = 0.25
    c.maxPolarAngle = 1.38
    c.smoothTime = 0.2
    c.draggingSmoothTime = 0.08
    c.dollyToCursor = true
    c.dollySpeed = 0.6
    c.verticalDragToForward = true // dragging moves over the ground, not up into the sky
    c.mouseButtons.left = ACTION.TRUCK
    c.mouseButtons.right = ACTION.ROTATE
    c.mouseButtons.middle = ACTION.ROTATE
    c.mouseButtons.wheel = ACTION.DOLLY
    c.touches.one = ACTION.TOUCH_TRUCK
    c.touches.two = ACTION.TOUCH_DOLLY_ROTATE
    c.touches.three = ACTION.TOUCH_ROTATE
    c.setLookAt(0, 0, 0, ...start.target, false)
    c.rotateTo(start.azimuth, start.polar, false)
    c.dollyTo(start.dist, false)
    if (import.meta.env.DEV) (window as unknown as Record<string, unknown>).__rig = c
    // the workspace reads and sets this view's camera when switching to and from the map
    cameraBridge.get = () => {
      const t = c.getTarget(new Vector3())
      return { target: [t.x, t.y, t.z], dist: c.distance, polar: c.polarAngle, azimuth: c.azimuthAngle }
    }
    cameraBridge.set = (p) => {
      c.setTarget(...p.target, false)
      c.rotateTo(p.azimuth, Math.min(c.maxPolarAngle, Math.max(c.minPolarAngle, p.polar)), false)
      c.dollyTo(Math.min(c.maxDistance, Math.max(c.minDistance, p.dist)), false)
    }
    return () => {
      cameraBridge.get = null
      cameraBridge.set = null
    }
  }, [camera, start])

  useEffect(() => {
    const el = gl.domElement
    const typing = (e: KeyboardEvent) => e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement
    const down = (e: KeyboardEvent) => {
      if (typing(e)) return
      const c = ref.current
      const k = e.key.toLowerCase()
      keys.current.add(k)
      if (!c) return
      if (k === 'q') c.rotate(STEP, 0, true)
      else if (k === 'e') c.rotate(-STEP, 0, true)
      else if (k === 'home') {
        c.moveTo(...start.target, true)
        c.rotateTo(start.azimuth, start.polar, true)
        c.dollyTo(start.dist, true)
      }
    }
    const up = (e: KeyboardEvent) => keys.current.delete(e.key.toLowerCase())
    const blur = () => keys.current.clear()
    // edge scrolling: within 12 px of the canvas border, while no button is held
    const move = (e: PointerEvent) => {
      const r = el.getBoundingClientRect()
      const m = 12
      edge.current.x = e.buttons ? 0 : e.clientX < r.left + m ? -1 : e.clientX > r.right - m ? 1 : 0
      edge.current.y = e.buttons ? 0 : e.clientY < r.top + m ? -1 : e.clientY > r.bottom - m ? 1 : 0
    }
    const leave = () => (edge.current = { x: 0, y: 0 })
    const menu = (e: Event) => e.preventDefault()
    window.addEventListener('keydown', down)
    window.addEventListener('keyup', up)
    window.addEventListener('blur', blur)
    el.addEventListener('pointermove', move)
    el.addEventListener('pointerleave', leave)
    el.addEventListener('contextmenu', menu)
    return () => {
      window.removeEventListener('keydown', down)
      window.removeEventListener('keyup', up)
      window.removeEventListener('blur', blur)
      el.removeEventListener('pointermove', move)
      el.removeEventListener('pointerleave', leave)
      el.removeEventListener('contextmenu', menu)
    }
  }, [gl, start])

  const fwd = useRef(new Vector3())
  useFrame(({ scene }, dt) => {
    const c = ref.current
    if (!c) return
    // haze follows the zoom: the whole town stays clear from above, the horizon still fades
    if (scene.fog instanceof Fog) {
      // weather shortens it (fog, rain): scaled from the clear-day range
      const w = useSkyDerived.getState()?.look.fog
      const [kn, kf] = w ? [w[0] / 55, w[1] / 170] : [1, 1]
      scene.fog.near = (c.distance * 1.5 + 40) * kn
      scene.fog.far = (c.distance * 4 + 320) * kf
    }
    if (compass.el) compass.el.style.transform = `rotate(${northOnScreen(c.azimuthAngle, compass.gridRotation)}deg)`
    const k = keys.current
    const t = Math.min(dt, 0.05)
    let x = edge.current.x
    let y = -edge.current.y
    if (k.has('a') || k.has('arrowleft')) x -= 1
    if (k.has('d') || k.has('arrowright')) x += 1
    if (k.has('w') || k.has('arrowup')) y += 1
    if (k.has('s') || k.has('arrowdown')) y -= 1
    if (x || y) {
      // pan over the ground plane, faster when zoomed out
      const speed = c.distance * 0.9 * t
      c.getTarget(fwd.current)
      const az = c.azimuthAngle
      const dx = (x * Math.cos(az) - y * Math.sin(az)) * speed
      const dz = (-x * Math.sin(az) - y * Math.cos(az)) * speed
      c.moveTo(fwd.current.x + dx, fwd.current.y, fwd.current.z + dz, true)
    }
    if (k.has('r')) c.rotate(0, -0.9 * t, true)
    if (k.has('f')) c.rotate(0, 0.9 * t, true)
    if (k.has('+') || k.has('=')) c.dolly(c.distance * 1.5 * t, true)
    if (k.has('-') || k.has('_')) c.dolly(-c.distance * 1.5 * t, true)
  })

  return <CameraControls ref={ref} makeDefault />
}
