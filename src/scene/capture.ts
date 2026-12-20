/** Lets UI outside the <Canvas> grab a still of the 3D scene. Set by <CaptureBridge/>. */
export const capture: { fn: ((maxWidth: number, quality?: number) => string) | null } = { fn: null }

export function captureScene(maxWidth = 1400, quality = 0.88): string {
  try {
    return capture.fn?.(maxWidth, quality) ?? ''
  } catch {
    return ''
  }
}
