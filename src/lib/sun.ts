import SunCalc from 'suncalc'
import { rotateToGrid } from './osm'

export { DEMO_SUN_DIR } from './sunDemo'

/**
 * Golden-hour sun for a real site: true azimuth for ~70 minutes before today's sunset,
 * altitude kept in a flattering 20–32° band so long shadows stay inside the shadow map.
 * Returned in scene space (x east-ish, y up, z south-ish after the grid rotation).
 */
export function goldenHourSun(lat: number, lon: number, rotationDeg: number, now = new Date()): [number, number, number] {
  const times = SunCalc.getTimes(now, lat, lon)
  const when = new Date(times.sunset.getTime() - 70 * 60 * 1000)
  const { azimuth, altitude } = SunCalc.getPosition(when, lat, lon)
  const alt = Math.min(Math.max(altitude, (20 * Math.PI) / 180), (32 * Math.PI) / 180)
  // suncalc azimuth: 0 = south, +PI/2 = west
  const ex = -Math.sin(azimuth) * Math.cos(alt)
  const ez = Math.cos(azimuth) * Math.cos(alt)
  const [gx, gz] = rotateToGrid([ex, ez], rotationDeg)
  const v: [number, number, number] = [gx, Math.sin(alt), gz]
  const len = Math.hypot(...v)
  return [v[0] / len, v[1] / len, v[2] / len]
}
