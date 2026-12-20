import { useThree } from '@react-three/fiber'
import { useEffect, useMemo } from 'react'
import { useStore } from '../store/useStore'
import { useLook, useSun } from './look'
import { ENV_MAX_MAPS, EnvCache, estimateMapBytes } from './envCache'
import { gpuBudget } from '../workspace/gpuBudget'
import { deriveSky, useSkyDerived } from './skyDerived'
import { useSky } from '../workspace/sky'
import { glassUniforms } from './models'
import { setWindowGlow } from './facades'

/**
 * Reflected sky for glass, car paint and water, rendered once from simple light shapes
 * (works offline: no HDRI download).
 */
export function SkyReflections() {
  const look = useLook()
  const sun = useSun()
  const gl = useThree((st) => st.gl)
  useEffect(() => {
    glassUniforms.uLit.value = look.litWindows
    setWindowGlow(look.litWindows)
    gl.toneMappingExposure = look.exposure
  }, [look, gl])
  // reflected sky from the cache: a played day swaps prebuilt maps instead of re-rendering
  const scene = useThree((st) => st.scene)
  const cache = useMemo(() => new EnvCache(gl), [gl])
  // what the sky colours depend on besides the sun: the preset, and the weather when simulating
  const simulating = useSkyDerived() != null
  const weather = useSky((k) => k.weather)
  const preset = useStore((st) => st.look)
  const tag = simulating ? `${preset}|${weather}` : `${preset}|static`
  useEffect(() => () => cache.dispose(), [cache])
  // its size comes from the shared GPU budget: a few maps while the map view is in front
  useEffect(
    () =>
      gpuBudget.register({ id: 'env', label: 'sky', view: '3d', weight: 1, min: 4 * estimateMapBytes(), max: ENV_MAX_MAPS * estimateMapBytes(), used: () => cache.bytes, apply: (b) => cache.capBytes(b) }),
    [cache],
  )
  useEffect(() => {
    scene.environment = cache.get(sun, look, tag)
    scene.environmentIntensity = look.env
    if (import.meta.env.DEV) Object.assign(window, { __envCache: cache })
  }, [cache, scene, sun[0], sun[1], sun[2], look, tag])
  useEffect(() => () => void (scene.environment = null), [scene])

  // while the day plays, build the next two hours' maps in idle time
  const playing = useSky((k) => k.playing)
  const hour = useSky((k) => k.hour)
  useEffect(() => {
    if (!playing) return
    const idle = (window.requestIdleCallback ?? ((f: () => void) => setTimeout(f, 50))) as (f: () => void) => number
    let stop = false
    idle(() => {
      for (let dh = 0.25; dh <= 2 && !stop; dh += 0.25) {
        const d = deriveSky((hour + dh) % 24)
        if (d) cache.warm(d.sun, { ...look, ...d.look }, tag)
      }
    })
    return () => {
      stop = true
    }
    // one warm-up per whole hour is enough
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [playing, Math.floor(hour), cache, tag])
  return null
}

