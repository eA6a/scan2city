import { PerformanceMonitor } from '@react-three/drei'
import { useThree } from '@react-three/fiber'
import { lazy, Suspense, useEffect, useRef } from 'react'

const Stats = lazy(() => import('@react-three/drei').then((m) => ({ default: m.Stats })))
import { useStore } from '../store/useStore'

/** Pixels we are willing to shade per frame (~2560x1440). A 4K kiosk renders at ~0.65x and upscales. */
const PIXEL_BUDGET = 3.7e6
const params = typeof location !== 'undefined' ? new URLSearchParams(location.search) : new URLSearchParams()
const FORCE_FX = params.get('fx') === 'on'
const SHOW_FPS = params.has('fps')
/** ?quality=fixed: no adaptation (benchmarks, known-good booth PCs). */
const FIXED = params.get('quality') === 'fixed'

/**
 * Keeps the booth smooth on whatever hardware it gets:
 * 1. caps resolution to a pixel budget (big screens don't melt the GPU),
 * 2. scales resolution down/up in steps as measured frame rate changes,
 * 3. only if that is not enough, turns post-processing off.
 */
export function AdaptiveQuality() {
  const setDpr = useThree((s) => s.setDpr)
  const { width, height } = useThree((s) => s.size)
  const factor = useRef(1)
  const base = Math.min(window.devicePixelRatio || 1, 1.75, Math.sqrt(PIXEL_BUDGET / Math.max(1, width * height)))

  const apply = () => setDpr(Math.max(0.5, base * (0.6 + 0.4 * factor.current)))
  useEffect(apply, [base])

  return (
    <>
      {!FIXED && (
      <PerformanceMonitor
        factor={1}
        step={0.2}
        flipflops={4}
        onChange={({ factor: f }) => {
          factor.current = f
          apply()
        }}
        onDecline={() => {
          // already at the lowest resolution and still too slow: drop post-processing
          if (factor.current <= 0.01 && !FORCE_FX) useStore.setState({ postFx: false })
        }}
        onFallback={() => {
          if (!FORCE_FX) useStore.setState({ postFx: false })
        }}
      />
      )}
      {SHOW_FPS && (
        <Suspense fallback={null}>
          <Stats />
        </Suspense>
      )}
    </>
  )
}
