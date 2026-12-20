/**
 * The time/weather controls turned into what the 3D scene draws: a look override and the sun
 * vector in the tileset frame (x east-ish, y up, -z the frame's north). Null while disabled.
 */
import { create } from 'zustand'

import { useStore } from '../store/useStore'
import { enToFrame, type Anchor } from '../workspace/geo'
import { skyLook, sunENU, sunPosition, useSky, utcOf, type SkyLook } from '../workspace/sky'
import { useWorkspace } from '../workspace/useWorkspace'

export interface SkyDerived {
  look: SkyLook
  /** unit sun vector in the scene frame */
  sun: [number, number, number]
  azimuth: number
  elevation: number
}

export const useSkyDerived = create<SkyDerived | null>(() => null)

/** Port Waikato, when neither a tileset nor a site has loaded yet */
const FALLBACK: Anchor = { lat: -37.39133612, lon: 174.7243147, rotation: -1.0473 }

function anchor(): Anchor {
  const a = useWorkspace.getState().anchor
  if (a) return a
  const s = useStore.getState().site as { lat?: number; lon?: number; rotation?: number } | null
  return s?.lat != null && s.lon != null ? { lat: s.lat, lon: s.lon, rotation: s.rotation ?? 0 } : FALLBACK
}

export function deriveSky(hour?: number): SkyDerived | null {
  const k = useSky.getState()
  if (!k.enabled) return null
  const a = anchor()
  const { azimuth, elevation } = sunPosition(a.lat, a.lon, utcOf(k.date, hour ?? k.hour, k.tz))
  const [e, n, u] = sunENU(azimuth, elevation)
  const [x, z] = enToFrame(a, e, n)
  return { look: skyLook(elevation, k.weather), sun: [x, u, z], azimuth, elevation }
}

const update = () => useSkyDerived.setState(deriveSky(), true)
useSky.subscribe(update)
useWorkspace.subscribe((s, p) => s.anchor !== p.anchor && update())
useStore.subscribe((s, p) => s.site !== p.site && update())
