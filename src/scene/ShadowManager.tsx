import { useFrame, useThree } from '@react-three/fiber'
import { useEffect } from 'react'
import { useStore } from '../store/useStore'

/** How long to keep refreshing shadows after a change (covers the building pop-in animation). */
const SETTLE_MS = 2600

/**
 * Static shadows: the shadow map is only re-rendered while something that casts a real shadow
 * is changing (layout edits, pop-in, sun/look changes, selection lift). Moving things — cars,
 * the crane jib — use cheap contact shadows instead, so most frames skip the shadow pass entirely.
 */
let dirtyUntil = 0

/** Something that casts shadows changed outside the store (e.g. a model file finished loading). */
export function touchShadows() {
  dirtyUntil = Math.max(dirtyUntil, performance.now() + SETTLE_MS)
}

export function ShadowManager() {
  const gl = useThree((s) => s.gl)

  useEffect(() => {
    dirtyUntil = performance.now() + SETTLE_MS * 2
    gl.shadowMap.autoUpdate = false
    gl.shadowMap.needsUpdate = true
    const touch = touchShadows
    const unsub = useStore.subscribe((s, prev) => {
      if (
        s.layout !== prev.layout ||
        s.layoutVersion !== prev.layoutVersion ||
        s.sunDir !== prev.sunDir ||
        s.look !== prev.look ||
        s.site !== prev.site ||
        s.selectedId !== prev.selectedId ||
        s.moving !== prev.moving ||
        s.exhibitorModels !== prev.exhibitorModels ||
        s.explore?.buildingId !== prev.explore?.buildingId ||
        s.explore?.floor !== prev.explore?.floor
      )
        touch()
    })
    return () => {
      unsub()
      gl.shadowMap.autoUpdate = true
    }
  }, [gl])

  useFrame(() => {
    if (performance.now() < dirtyUntil) gl.shadowMap.needsUpdate = true
  })
  return null
}
