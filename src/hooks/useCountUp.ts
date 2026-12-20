import { animate } from 'framer-motion'
import { useEffect, useRef, useState } from 'react'

/**
 * Animates a number toward `value` whenever it changes.
 * With `fromZero`, the first render counts up from 0 (an intro reveal); otherwise it starts settled.
 */
export function useCountUp(value: number, { duration = 0.9, fromZero = false } = {}) {
  const [display, setDisplay] = useState(fromZero ? 0 : value)
  const from = useRef(fromZero ? 0 : value)
  useEffect(() => {
    if (from.current === value) return
    const controls = animate(from.current, value, {
      duration,
      ease: [0.16, 1, 0.3, 1],
      onUpdate: (v) => {
        from.current = v
        setDisplay(Math.round(v))
      },
      onComplete: () => {
        from.current = value
        setDisplay(value)
      },
    })
    return () => controls.stop()
  }, [value, duration])
  return display
}
