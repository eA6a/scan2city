/**
 * Time of day and weather for both views: solar position (NOAA approximation, no dependency),
 * the light and sky colours that follow from it, and a visual weather simulation
 * (clear / cloudy / fog / rain / snow). Time is local mean solar time at the site's longitude
 * offset by `tz` hours (NZ: +12, or +13 in summer).
 */
import { create } from 'zustand'

const DEG = Math.PI / 180

export type Weather = 'clear' | 'cloudy' | 'fog' | 'rain' | 'snow'
export const WEATHERS: Weather[] = ['clear', 'cloudy', 'fog', 'rain', 'snow']

/** Sun azimuth (degrees clockwise from north) and elevation (degrees) at a UTC instant. */
export function sunPosition(lat: number, lon: number, utc: Date): { azimuth: number; elevation: number } {
  const start = Date.UTC(utc.getUTCFullYear(), 0, 1)
  const day = Math.floor((utc.getTime() - start) / 86400000) + 1
  const hours = utc.getUTCHours() + utc.getUTCMinutes() / 60 + utc.getUTCSeconds() / 3600
  const g = ((2 * Math.PI) / 365) * (day - 1 + (hours - 12) / 24)
  const eqTime = 229.18 * (0.000075 + 0.001868 * Math.cos(g) - 0.032077 * Math.sin(g) - 0.014615 * Math.cos(2 * g) - 0.040849 * Math.sin(2 * g))
  const decl =
    0.006918 - 0.399912 * Math.cos(g) + 0.070257 * Math.sin(g) - 0.006758 * Math.cos(2 * g) + 0.000907 * Math.sin(2 * g) - 0.002697 * Math.cos(3 * g) + 0.00148 * Math.sin(3 * g)
  const trueSolar = hours * 60 + eqTime + 4 * lon
  const ha = (trueSolar / 4 - 180) * DEG
  const phi = lat * DEG
  const cosZen = Math.sin(phi) * Math.sin(decl) + Math.cos(phi) * Math.cos(decl) * Math.cos(ha)
  const zen = Math.acos(Math.max(-1, Math.min(1, cosZen)))
  const az = Math.atan2(Math.sin(ha), Math.cos(ha) * Math.sin(phi) - Math.tan(decl) * Math.cos(phi)) / DEG + 180
  return { azimuth: ((az % 360) + 360) % 360, elevation: 90 - zen / DEG }
}

/** Unit sun vector in east/north/up. */
export function sunENU(azimuth: number, elevation: number): [number, number, number] {
  const a = azimuth * DEG
  const e = elevation * DEG
  return [Math.sin(a) * Math.cos(e), Math.cos(a) * Math.cos(e), Math.sin(e)]
}

const mix = (a: string, b: string, t: number) => {
  const p = (s: string) => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16))
  const [x, y] = [p(a), p(b)]
  return '#' + x.map((v, i) => Math.round(v + (y[i] - v) * Math.max(0, Math.min(1, t))).toString(16).padStart(2, '0')).join('')
}
const ramp = (lo: number, hi: number, x: number) => Math.max(0, Math.min(1, (x - lo) / (hi - lo)))

export interface SkyLook {
  sunIntensity: number
  sun: string
  hemi: number
  hemiSky: string
  horizon: string
  skyMid: string
  zenith: string
  fog: [number, number]
  /** 0 day … 1 night: windows light up */
  night: number
  /** sun disc visible */
  sunVisible: number
}

/** Light and sky colours for a sun elevation (degrees) under a weather. */
export function skyLook(elevation: number, weather: Weather): SkyLook {
  const day = ramp(-6, 12, elevation) // civil twilight → full day
  const warm = 1 - ramp(2, 25, elevation) // golden near the horizon
  const night = 1 - ramp(-8, 2, elevation)
  let horizon = mix(mix('#141a2b', '#f2b07a', ramp(-8, 0, elevation)), '#dde7ec', 1 - warm)
  let skyMid = mix(mix('#0e1422', '#e8a982', ramp(-8, 1, elevation)), '#c3d7e8', 1 - warm)
  let zenith = mix('#05080f', '#6f9bd0', day)
  let sun = mix('#ff9a55', '#fff5e6', 1 - warm)
  let sunIntensity = 3.3 * ramp(-2, 15, elevation)
  let hemi = 0.15 + 1.0 * day
  let fog: [number, number] = [55, 170]
  let sunVisible = 1
  const grey = (c: string, t: number) => mix(c, mix('#9aa3ab', '#20242a', night), t)
  if (weather === 'cloudy' || weather === 'rain' || weather === 'snow') {
    const t = weather === 'cloudy' ? 0.65 : 0.85
    ;[horizon, skyMid, zenith] = [grey(horizon, t), grey(skyMid, t), grey(zenith, t)]
    if (weather === 'snow') [horizon, skyMid] = [mix(horizon, '#e6ebf0', 0.4 * day), mix(skyMid, '#dfe5ea', 0.4 * day)]
    sunIntensity *= weather === 'cloudy' ? 0.3 : 0.15
    hemi *= weather === 'snow' ? 1.25 : 1.1
    fog = weather === 'cloudy' ? [45, 150] : [25, 95]
    sunVisible = 0
  } else if (weather === 'fog') {
    ;[horizon, skyMid, zenith] = [grey(horizon, 0.9), grey(skyMid, 0.9), grey(zenith, 0.8)]
    sunIntensity *= 0.2
    fog = [4, 45]
    sunVisible = 0.15
  }
  return { sunIntensity, sun, hemi, hemiSky: mix('#2a3550', '#eaf1ff', day), horizon, skyMid, zenith, fog, night, sunVisible }
}

interface SkyState {
  /** off: the scene keeps its preset look */
  enabled: boolean
  /** local clock hours, 0–24 */
  hour: number
  /** ISO date yyyy-mm-dd */
  date: string
  /** hours ahead of UTC */
  tz: number
  weather: Weather
  playing: boolean
  /** control panel shown */
  open: boolean
  set: (p: Partial<Omit<SkyState, 'set'>>) => void
}

export const useSky = create<SkyState>((set) => ({
  enabled: false,
  hour: 15,
  date: new Date().toISOString().slice(0, 10),
  tz: 12,
  weather: 'clear',
  playing: false,
  open: false,
  set: (p) => set(p),
}))

/** UTC instant of a local clock time. */
export function utcOf(date: string, hour: number, tz: number): Date {
  const [y, m, d] = date.split('-').map(Number)
  return new Date(Date.UTC(y, m - 1, d) + (hour - tz) * 3600000)
}
