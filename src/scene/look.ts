import { useStore } from '../store/useStore'
import { PAL } from './palette'
import { useSkyDerived } from './skyDerived'

export type Look = 'golden' | 'daylight' | 'realistic'

export interface LookDef {
  label: string
  ground: string
  plot: string
  asphalt: string
  sidewalk: string
  grass: string
  grassDeep: string
  water: string
  horizon: string
  skyMid: string
  zenith: string
  sun: string
  sunIntensity: number
  /** Minimum sun height (y of the unit sun vector). */
  sunMinY: number
  hemiSky: string
  hemiGround: string
  hemi: number
  fog: [number, number]
  /** Share of windows glowing warm (0–1). */
  litWindows: number
  /** Reflected sky strength on glass and paint. */
  env: number
  /** Photo-like surfaces, ambient occlusion and bloom. */
  realistic: boolean
  exposure: number
}

export const LOOKS: Record<Look, LookDef> = {
  golden: {
    label: 'Golden hour',
    ground: PAL.ground,
    plot: PAL.plot,
    asphalt: PAL.asphalt,
    sidewalk: PAL.sidewalk,
    grass: PAL.grass,
    grassDeep: PAL.grassDeep,
    water: PAL.water,
    horizon: PAL.horizon,
    skyMid: '#f4c3a0',
    zenith: '#a9bfdc',
    sun: '#ffc98f',
    sunIntensity: 2.9,
    sunMinY: 0,
    hemiSky: '#fde8d2',
    hemiGround: '#a99a86',
    hemi: 1.2,
    fog: [40, 120],
    litWindows: 0.55,
    env: 0.55,
    realistic: false,
    exposure: 1,
  },
  daylight: {
    label: 'Daylight',
    ground: '#d9c49c',
    plot: '#d3d0c7',
    asphalt: '#66676a',
    sidewalk: '#c9c6bd',
    grass: '#86b552',
    grassDeep: '#5f913d',
    water: '#4aa6c4',
    horizon: '#dde7ec',
    skyMid: '#c3d7e8',
    zenith: '#7ea7d4',
    sun: '#fff5e6',
    sunIntensity: 3.3,
    sunMinY: 0.72,
    hemiSky: '#eaf1ff',
    hemiGround: '#a8936e',
    hemi: 1.15,
    fog: [55, 170],
    litWindows: 0,
    env: 0.7,
    realistic: false,
    exposure: 1,
  },
  realistic: {
    label: 'Realistic',
    ground: '#e3cfa8',
    plot: '#d8d2c6',
    asphalt: '#5d5e61',
    sidewalk: '#cdc8bd',
    grass: '#7fae4f',
    grassDeep: '#557f36',
    water: '#3f9fbf',
    horizon: '#e9e3d6',
    skyMid: '#d7dfe4',
    zenith: '#7fa3cd',
    sun: '#ffe7c4',
    sunIntensity: 2.7,
    sunMinY: 0.5,
    hemiSky: '#e3ecf7',
    hemiGround: '#9a8564',
    hemi: 0.45,
    fog: [60, 190],
    litWindows: 0.18,
    env: 0.5,
    realistic: true,
    exposure: 0.88,
  },
}

const merged = new WeakMap<LookDef, WeakMap<object, LookDef>>()

/** The preset look, overridden by the time/weather controls when they are on. */
export const useLook = (): LookDef => {
  const base = LOOKS[useStore((s) => s.look)]
  const sky = useSkyDerived()
  if (!sky) return base
  let m = merged.get(base)
  if (!m) merged.set(base, (m = new WeakMap()))
  let l = m.get(sky)
  if (!l) {
    const { night, sunVisible: _v, ...over } = sky.look
    l = { ...base, ...over, hemiGround: base.hemiGround, sunMinY: -1, litWindows: Math.max(base.litWindows, night * 0.75), exposure: base.exposure * (0.6 + 0.4 * (1 - night)), env: base.env * (0.08 + 0.92 * (1 - night)) }
    m.set(sky, l)
  }
  return l
}

/** Sun direction for lights and sky: the computed sun when time is on, else the lifted preset sun. */
export function useSun(): [number, number, number] {
  const look = useLook()
  const preset = useStore((s) => s.sunDir)
  const sky = useSkyDerived()
  return sky ? sky.sun : lookSun(preset, look)
}

/** Lift the sun for daylight while keeping its compass direction. */
export function lookSun(sun: [number, number, number], look: LookDef): [number, number, number] {
  if (sun[1] >= look.sunMinY) return sun
  const flat = Math.hypot(sun[0], sun[2]) || 1
  const y = look.sunMinY
  const r = Math.sqrt(1 - y * y)
  return [(sun[0] / flat) * r, y, (sun[2] / flat) * r]
}
