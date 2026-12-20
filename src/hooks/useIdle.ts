import { useEffect } from 'react'
import { branding } from '../config/branding'
import { useStore } from '../store/useStore'

/** After `idleSeconds` without input in showcase mode, switch to the attract screen. */
export function useIdle() {
  const mode = useStore((s) => s.mode)
  useEffect(() => {
    if (mode !== 'showcase') return
    const ms = Math.max(5, branding.idleSeconds) * 1000
    let timer = window.setTimeout(fire, ms)
    function fire() {
      // a visitor watching the auto tour is not idle
      if (useStore.getState().tourAuto) return reset()
      useStore.getState().setAttract(true)
    }
    const reset = () => {
      window.clearTimeout(timer)
      timer = window.setTimeout(fire, ms)
    }
    const events = ['pointerdown', 'pointermove', 'keydown', 'wheel', 'touchstart'] as const
    events.forEach((e) => window.addEventListener(e, reset, { passive: true }))
    return () => {
      window.clearTimeout(timer)
      events.forEach((e) => window.removeEventListener(e, reset))
    }
  }, [mode])
}
