import { CameraControls, CameraControlsImpl } from '@react-three/drei'
import { useFrame, useThree } from '@react-three/fiber'
import { useEffect, useRef } from 'react'
import { Vector3 } from 'three'
import { BUILDINGS, GRID } from '../lib/buildings'
import { buildingCenter } from '../lib/grid'
import { findUnit, inventoryFor } from '../lib/inventory'
import { explorerFit, unitCentreFit } from './explore/fit'
import { modelFor } from './Buildings'
import { useStore } from '../store/useStore'
import type { BuildingType } from '../lib/types'
import { compass, northOnScreen } from '../ui/compass'

const { ACTION } = CameraControlsImpl
const TAU = Math.PI * 2
export const OVERVIEW = { target: [0, 0.9, 1.2] as const, polar: 1.15, dist: 36 }
/** Low, wide drift so the golden sky and sea get into the frame. */
const ATTRACT = { polar: 1.3, dist: 30, ty: 1.2, lift: 2.6 }
/** Opening shot: high and far, so the first frames swoop down onto the compound. */
export const INTRO_POSITION: [number, number, number] = (() => {
  const az = -1.15
  const polar = 0.5
  const r = 80
  return [r * Math.sin(polar) * Math.sin(az), r * Math.cos(polar), r * Math.sin(polar) * Math.cos(az)]
})()
const CARD_LIFT = 0.075
const LEAD_LIFT = 0.13
const focusDistance = (h: number, size: number, fit: number) => (5 + h * 3.2 + size * 1.1) * Math.min(fit, 1.6)
const HEIGHT: Record<BuildingType, number> = { tower: 4.8, midrise: 2.4, villa: 0.9, amenity: 0.6, mosque: 1.6, mall: 1.0, school: 0.8, construction: 4.2, roundabout: 0.5, parking: 0.3, najdi: 1.2, townhouse: 1.0, souq: 1.0, office: 4.6, gate: 1.1, clubhouse: 0.9, clinic: 0.9, hotel: 1.3, sales: 0.9, expo: 1.0 }

/**
 * One camera brain for every mode:
 * - showcase: slow cinematic orbit, smooth flight to a tapped building
 * - attract: wide, slower drift with a gentle crane move
 * - editor: steady three-quarter view, right-drag to orbit
 */
export function CameraRig() {
  const ref = useRef<CameraControlsImpl>(null)
  const mode = useStore((s) => s.mode)
  const selectedId = useStore((s) => s.selectedId)
  const gridSize = useStore((s) => s.layout.gridSize ?? GRID)
  const attract = useStore((s) => s.attract)
  const lead = useStore((s) => s.lead)
  const real = useStore((s) => s.site !== null)
  const explore = useStore((s) => s.explore)
  const rtl = useStore((s) => s.lang === 'ar')
  const { width, height } = useThree((s) => s.size)
  const camera = useThree((s) => s.camera)
  const aspect = width / Math.max(height, 1)
  // Portrait kiosks get a wider lens and stand a little further back.
  const portrait = aspect < 1
  const fit = portrait ? Math.min(Math.max(0.78 / aspect, 1), 1.6) : Math.min(Math.max(1.45 / aspect, 1), 1.6)

  useEffect(() => {
    if (!('fov' in camera)) return
    camera.fov = portrait ? 52 : 35
    camera.updateProjectionMatrix()
  }, [camera, portrait])
  const userHoldUntil = useRef(0)
  const dragging = useRef(false)

  useEffect(() => {
    if (!import.meta.env.DEV) return
    const w = window as unknown as Record<string, unknown>
    w.__rig = ref.current
    // Test helper: screen position of a world point.
    w.__screenOf = (x: number, y: number, z: number) => {
      const c = ref.current?.camera
      if (!c) return null
      const v = new Vector3(x, y, z).project(c)
      return { x: ((v.x + 1) / 2) * window.innerWidth, y: ((1 - v.y) / 2) * window.innerHeight }
    }
  }, [])

  // Input mapping per mode.
  useEffect(() => {
    const c = ref.current
    if (!c) return
    c.minDistance = 5
    c.maxDistance = 100
    c.minPolarAngle = 0.2
    c.maxPolarAngle = 1.32
    c.draggingSmoothTime = 0.12
    c.dollyToCursor = false
    if (mode === 'editor') {
      c.mouseButtons.left = ACTION.NONE
      c.mouseButtons.right = ACTION.ROTATE
      c.mouseButtons.middle = ACTION.TRUCK
      c.mouseButtons.wheel = ACTION.DOLLY
      c.touches.one = ACTION.NONE
      c.touches.two = ACTION.TOUCH_DOLLY_ROTATE
      c.touches.three = ACTION.TOUCH_TRUCK
    } else {
      c.mouseButtons.left = ACTION.ROTATE
      c.mouseButtons.right = ACTION.NONE
      c.mouseButtons.middle = ACTION.NONE
      c.mouseButtons.wheel = ACTION.DOLLY
      c.touches.one = ACTION.TOUCH_ROTATE
      c.touches.two = ACTION.TOUCH_DOLLY
      c.touches.three = ACTION.NONE
    }
  }, [mode])

  // Fly to the pose for the current state.
  useEffect(() => {
    const c = ref.current
    if (!c) return
    c.normalizeRotations()
    const s = useStore.getState()
    const b = s.layout.buildings.find((x) => x.id === selectedId)
    if (mode === 'editor') {
      c.smoothTime = 0.5
      const az = Math.round(c.azimuthAngle / TAU) * TAU
      c.rotateTo(az, 0.72, true)
      c.dollyTo(Math.max(27, gridSize * 1.15) * fit, true)
      c.moveTo(0, 0, 0.8, true)
      c.setFocalOffset(0, 0, 0, true)
    } else if (attract) {
      c.smoothTime = 1.6
      c.rotatePolarTo(ATTRACT.polar, true)
      c.dollyTo(ATTRACT.dist * fit, true)
      c.moveTo(0, ATTRACT.ty, 1, true)
      // Raise the compound above the "Touch to explore" title.
      c.setFocalOffset(0, ATTRACT.lift * fit, 0, true)
    } else if (b && explore?.buildingId === b.id && inventoryFor(b)) {
      // Building explorer: frame the stack, a floor, or one home; keep clear of the side panel.
      const inv = inventoryFor(b)!
      const st = useStore.getState()
      const shape = explorerFit(b, inv, st.look === 'realistic', !!modelFor(st.exhibitorModels, b))
      c.smoothTime = 0.8
      const H = shape.top
      const size = Math.max(shape.span, 1.2)
      let local: [number, number, number] = [0, H * 0.48, 0]
      let dist = (H * 1.55 + size * 1.5 + 2.2) * fit
      let polar = 1.0
      const hit = findUnit([b], explore.unitId)
      if (inv.style === 'villa') {
        local = [0, 0.25, 0]
        dist = (size * 1.45 + 2.2) * fit
        polar = 0.86
        if (hit) {
          const [ux, , uz] = unitCentreFit(inv, shape, hit.unit)
          const lv = shape.houses[hit.unit.index]?.levels[explore.floor ?? 0] ?? 0
          local = [ux, lv + 0.1, uz]
          dist = (size * 0.45 + 1.6) * fit
          polar = 0.78
        }
      } else if (explore.floor !== null) {
        const ff = shape.floors[explore.floor - 1]
        local = [ff.cx, ff.y + 0.05, ff.cz]
        const plate = Math.max(inv.plate.w, inv.plate.d) * ff.s
        dist = (plate * 2.4 + 1.4) * fit
        polar = 0.74
        if (hit) {
          const [ux, uy, uz] = unitCentreFit(inv, shape, hit.unit)
          local = [ff.cx + (ux - ff.cx) * 0.55, uy + 0.05, ff.cz + (uz - ff.cz) * 0.55]
          dist = (plate * 1.9 + 1.1) * fit
          polar = 0.7
        }
      }
      const [cx, cz] = buildingCenter(b, gridSize)
      const r = b.rot ?? 0
      const wx = cx + local[0] * Math.cos(r) + local[2] * Math.sin(r)
      const wz = cz - local[0] * Math.sin(r) + local[2] * Math.cos(r)
      c.moveTo(wx, local[1], wz, true)
      c.dollyTo(dist, true)
      c.rotatePolarTo(polar, true)
      // Side panel on wide screens (end side), bottom sheet on narrow ones.
      if (aspect > 1.05) c.setFocalOffset((rtl ? -1 : 1) * dist * 0.15, 0, 0, true)
      else c.setFocalOffset(0, -dist * 0.12, 0, true)
    } else if (b) {
      c.smoothTime = 0.7
      const [x, z] = buildingCenter(b, gridSize)
      const h = HEIGHT[b.type]
      const { w, d } = BUILDINGS[b.type]
      const dist = focusDistance(h, Math.max(w, d), fit)
      c.moveTo(x, h * 0.5, z, true)
      c.dollyTo(dist, true)
      c.rotatePolarTo(b.type === 'tower' ? 0.98 : 1.0, true)
      // Nudge the building up the screen so the unit card never covers it.
      c.setFocalOffset(0, dist * CARD_LIFT, 0, true)
    } else {
      c.smoothTime = 1.0
      c.moveTo(OVERVIEW.target[0], OVERVIEW.target[1], OVERVIEW.target[2], true)
      c.dollyTo((real ? OVERVIEW.dist * 1.15 : OVERVIEW.dist) * fit, true)
      // Portrait has vertical room to spare: look further down so the plan fills it.
      c.rotatePolarTo(portrait ? 0.92 : OVERVIEW.polar, true)
      c.setFocalOffset(0, 0, 0, true)
    }
  }, [mode, selectedId, attract, fit, portrait, real, explore?.buildingId, explore?.floor, explore?.unitId, aspect, rtl, gridSize])

  // The lead sheet is taller than the card: lift the building a bit more.
  useEffect(() => {
    const c = ref.current
    const s = useStore.getState()
    if (!c || mode !== 'showcase' || !s.selectedId || s.explore) return
    const b = s.layout.buildings.find((x) => x.id === s.selectedId)
    if (!b) return
    const dist = focusDistance(HEIGHT[b.type], Math.max(BUILDINGS[b.type].w, BUILDINGS[b.type].d), fit)
    c.setFocalOffset(0, dist * (lead === 'form' ? LEAD_LIFT : CARD_LIFT), 0, true)
  }, [lead, mode, fit])

  // Slow cinematic orbit; pauses while someone is dragging and for a moment after.
  useFrame(({ clock }, dt) => {
    const c = ref.current
    if (c && compass.el) compass.el.style.transform = `rotate(${northOnScreen(c.azimuthAngle, compass.gridRotation)}deg)`
    if (!c || mode !== 'showcase' || dragging.current || useStore.getState().explore) return
    if (performance.now() < userHoldUntil.current) return
    const speed = attract ? 0.045 : selectedId ? 0.06 : 0.05
    c.rotate(speed * Math.min(dt, 0.05), 0, true)
    if (attract) {
      const t = clock.elapsedTime
      c.rotatePolarTo(ATTRACT.polar - Math.abs(Math.sin(t * 0.13)) * 0.12, true)
      c.dollyTo((ATTRACT.dist + Math.sin(t * 0.09) * 3) * fit, true)
    }
  })

  return (
    <CameraControls
      ref={ref}
      makeDefault
      onStart={() => {
        dragging.current = true
      }}
      onEnd={() => {
        dragging.current = false
        userHoldUntil.current = performance.now() + 3500
      }}
    />
  )
}
