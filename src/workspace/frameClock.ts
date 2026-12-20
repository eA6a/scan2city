/**
 * A deterministic clock over both renderers. Browsers stop requestAnimationFrame in hidden tabs
 * and headless runs, so nothing draws and MapLibre never fires `load`. `frameClock.step(n)`
 * renders n frames on demand (R3F `advance`, MapLibre `redraw`), `settle()` steps until the
 * map's tiles are in, and `capture()` / `diffImages()` turn a view into comparable pixels for
 * visual regression checks. Dev global: `__frames`.
 */
import type * as maplibregl from 'maplibre-gl'

type R3F = { get: () => { setFrameloop: (f: 'always' | 'demand' | 'never') => void; frameloop: string; gl: { domElement: HTMLCanvasElement } }; advance: (t: number) => void }

export const frameClock = {
  r3f: null as R3F | null,
  map: null as maplibregl.Map | null,
  t: 0,
  /** layers that stream on their own (workers, custom layers) report here while they still have work */
  busy: new Set<() => boolean>(),
  frozen: null as string | null,
  /** stop the renderers' own loops: only `step` draws */
  freeze() {
    const s = this.r3f?.get()
    if (s && this.frozen == null) {
      this.frozen = s.frameloop
      s.setFrameloop('never')
    }
    this.t = performance.now()
  },
  resume() {
    if (this.frozen != null) this.r3f?.get().setFrameloop(this.frozen as 'always' | 'demand')
    this.frozen = null
  },
  /** render `n` frames, `dt` ms apart, in both views */
  step(n = 1, dt = 1000 / 60) {
    for (let i = 0; i < n; i++) {
      this.t += dt
      this.r3f?.advance(this.t)
      this.map?.redraw()
    }
  },
  /** step (yielding so fetches and workers can finish) until the map is loaded and idle */
  async settle(maxFrames = 900, quiet = 10): Promise<boolean> {
    let idle = 0
    for (let i = 0; i < maxFrames; i++) {
      this.step(1)
      const m = this.map
      const done = (!m || (m.loaded() && m.areTilesLoaded())) && ![...this.busy].some((b) => b())
      idle = done ? idle + 1 : 0
      if (idle >= quiet) return true
      await new Promise((r) => setTimeout(r, 4))
    }
    return false
  },
  /** draw one frame and read the view's pixels (read in the same task, so no preserveDrawingBuffer is needed) */
  capture(view: '3d' | 'map'): string | null {
    const canvas = view === 'map' ? this.map?.getCanvas() : this.r3f?.get().gl.domElement
    if (!canvas) return null
    this.step(1)
    return canvas.toDataURL('image/png')
  },
}

/** Share of pixels whose RGB differs by more than `tol` (0–255), between two equally sized images. */
export function diffPixels(a: Uint8ClampedArray, b: Uint8ClampedArray, tol = 16): number {
  if (a.length !== b.length || !a.length) return 1
  let bad = 0
  for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) > tol || Math.abs(a[i + 1] - b[i + 1]) > tol || Math.abs(a[i + 2] - b[i + 2]) > tol) bad++
  return bad / (a.length / 4)
}

/** Compare two data URLs (e.g. a capture against a stored reference). */
export async function diffImages(a: string, b: string, tol = 16): Promise<number> {
  const px = async (src: string) => {
    const img = new Image()
    img.src = src
    await img.decode()
    const c = document.createElement('canvas')
    ;[c.width, c.height] = [img.width, img.height]
    const g = c.getContext('2d')!
    g.drawImage(img, 0, 0)
    return g.getImageData(0, 0, c.width, c.height).data
  }
  return diffPixels(await px(a), await px(b), tol)
}

if (import.meta.env.DEV && typeof window !== 'undefined') Object.assign(window, { __frames: frameClock, __diffImages: diffImages })
