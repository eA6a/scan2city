import { advance, Canvas, events, useThree } from '@react-three/fiber'
import type * as THREE from 'three'
import { lazy, Suspense, useEffect, useState } from 'react'

// Loaded on demand: editor tools, post-processing (big library) and real-site context.
const EditorLayer = lazy(() => import('./EditorLayer').then((m) => ({ default: m.EditorLayer })))
const PostFx = lazy(() => import('./PostFx'))
const SiteContext = lazy(() => import('./SiteContext').then((m) => ({ default: m.SiteContext })))
const GisLayer = lazy(() => import('./GisLayer').then((m) => ({ default: m.GisLayer })))
const AnnotationOverlay = lazy(() => import('./AnnotationOverlay').then((m) => ({ default: m.AnnotationOverlay })))
const TilesetLayer = lazy(() => import('./TilesetLayer').then((m) => ({ default: m.TilesetLayer })))

/** `?tileset=/tiles/x/tileset.json` previews any MPT3D tileset at the scene origin (repeatable). */
import { CITY_CAMERA, FINALE, PREVIEW_GIS, PREVIEW_SSE, PREVIEW_TILESETS, SHOW_DEMO } from './preview'
import { Finale } from './Finale'
import { useStore } from '../store/useStore'
import { useWorkspace } from '../workspace/useWorkspace'
import { Buildings } from './Buildings'
import { CameraRig, INTRO_POSITION } from './CameraRig'
import { CityControls } from './CityControls'
import { Cars } from './Cars'
import { ShowcaseGround } from './ShowcaseGround'
import { Environment } from './Environment'
import { Greens, Roads } from './Ground'
import { Lighting } from './Lighting'
import { Precipitation } from './Precipitation'
import { frameClock } from '../workspace/frameClock'
import { Palms } from './Palms'
import { Avenues } from './Avenues'
import { Traffic } from './Traffic'
import { People } from './People'
import { SkyReflections } from './Atmosphere'
import { AdaptiveQuality } from './AdaptiveQuality'
import { ShadowManager } from './ShadowManager'
import { CaptureBridge } from './CaptureBridge'
import { captureView } from './viewCapture'

/** Starting a walk-through: grab the real view from the home's windows, then hand over to the tour. */
function ViewCapture() {
  const gl = useThree((s) => s.gl)
  const scene = useThree((s) => s.scene)
  useEffect(
    () =>
      // runs as soon as the request is made (no waiting for the next animation frame)
      useStore.subscribe((st, prev) => {
        const req = st.tourRequest
        if (!req || req === prev.tourRequest) return
        try {
          captureView(gl, scene, st.layout.buildings, req)
        } catch (e) {
          console.warn('View capture failed; the tour uses a painted sky instead.', e)
        }
        st.startTour(req)
      }),
    [gl, scene],
  )
  return null
}

/** three.js raycasts hidden objects too: a hidden layer must not take clicks */
function shown(o: THREE.Object3D | null): boolean {
  for (; o; o = o.parent) if (!o.visible) return false
  return true
}

export function Scene() {
  const [pageVisible, setPageVisible] = useState(() => document.visibilityState === 'visible')
  const mode = useStore((s) => s.mode)
  const hasSite = useStore((s) => s.site !== null)
  const wantFx = useStore((s) => s.postFx && s.look === 'realistic')
  const tool = useStore((s) => s.tool)
  // the walk-through has its own canvas: the city pauses underneath it
  const touring = useStore((s) => s.tour !== null)
  // the map view covers the scene: stop drawing it (tiles and camera stay as they were)
  const mapView = useWorkspace((s) => s.view === 'map') && !SHOW_DEMO
  const show3d = useWorkspace((s) => s.layers.model3d)
  const setAnchor = useWorkspace((s) => s.setAnchor)
  useEffect(() => {
    const updateVisibility = () => setPageVisible(document.visibilityState === 'visible')
    document.addEventListener('visibilitychange', updateVisibility)
    return () => document.removeEventListener('visibilitychange', updateVisibility)
  }, [])
  return (
    <Canvas
      frameloop={touring || !pageVisible || mapView ? 'never' : 'always'}
      shadows="percentage"
      dpr={[1, 1.75]}
      camera={{ fov: 35, near: 0.5, far: 900, position: INTRO_POSITION }}
      gl={{ antialias: true, powerPreference: 'high-performance' }}
      events={(store) => ({ ...events(store), filter: (hits) => hits.filter((h) => shown(h.object)) })}
      style={{ touchAction: 'none', cursor: mode === 'editor' ? (tool === 'delete' ? 'pointer' : 'crosshair') : undefined }}
      onCreated={({ gl, scene, get }) => {
        gl.localClippingEnabled = true
        // dev only: `advance` drives the scene clock frame by frame for offline video renders (frameloop 'never')
        frameClock.r3f = { get: get as never, advance }
        if (import.meta.env.DEV) Object.assign(window, { __gl: gl, __scene: scene, __r3f: { get, advance } })
      }}
    >
      <Lighting />
      <Precipitation />
      <SkyReflections />
      <Environment />
      {hasSite && (
        <Suspense fallback={null}>
          <SiteContext />
        </Suspense>
      )}
      {PREVIEW_TILESETS.length > 0 && (
        <Suspense fallback={null}>
          {PREVIEW_TILESETS.map((url, i) => (
            <TilesetLayer
              key={url}
              url={url}
              frame={null}
              maxScreenError={PREVIEW_SSE}
              visible={show3d}
              onLoad={i === 0 ? (ts) => ts.crs.origin && setAnchor({ lat: ts.crs.origin.lat, lon: ts.crs.origin.lon, rotation: ts.crs.rotation ?? 0 }) : undefined}
            />
          ))}
        </Suspense>
      )}
      {PREVIEW_GIS.length > 0 && (
        <Suspense fallback={null}>
          {PREVIEW_GIS.map((dir) => (
            <GisLayer key={dir} dir={dir} anchorUrl={PREVIEW_TILESETS[0]} />
          ))}
        </Suspense>
      )}
      {!SHOW_DEMO && PREVIEW_TILESETS.length > 0 && (
        <Suspense fallback={null}>
          <AnnotationOverlay />
        </Suspense>
      )}
      {SHOW_DEMO && (
        <>
          <Roads />
          <Greens />
          <Palms />
          <Cars />
          <Avenues />
          <Traffic />
          <People />
          {FINALE && <Finale />}
          <Buildings />
          {mode === 'editor' ? (
            <Suspense fallback={null}>
              <EditorLayer />
            </Suspense>
          ) : (
            <ShowcaseGround />
          )}
        </>
      )}
      {/* streamed tilesets get the city-builder camera (pan / turn / zoom over the ground) */}
      {CITY_CAMERA ? <CityControls /> : <CameraRig />}
      <CaptureBridge />
      <ViewCapture />
      {wantFx && (
        <Suspense fallback={null}>
          <PostFx />
        </Suspense>
      )}
      <AdaptiveQuality />
      <ShadowManager />
    </Canvas>
  )
}
