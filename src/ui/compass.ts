/** The north-arrow element; the camera rig rotates it every frame (no React re-renders). */
export const compass: { el: HTMLElement | null; gridRotation: number } = { el: null, gridRotation: 0 }

/** Screen angle (degrees clockwise from up) of true north for a camera at `azimuth` around the target. */
export function northOnScreen(azimuth: number, gridRotationDeg: number) {
  const t = (gridRotationDeg * Math.PI) / 180
  const nx = -Math.sin(t)
  const nz = -Math.cos(t)
  const fx = -Math.sin(azimuth)
  const fz = -Math.cos(azimuth)
  const rx = Math.cos(azimuth)
  const rz = -Math.sin(azimuth)
  return (Math.atan2(nx * rx + nz * rz, nx * fx + nz * fz) * 180) / Math.PI
}
