/** Shown only in diagnostic mode (`?fps`, like the frame-rate meter): it must not sit on the booth screen. */
const SHOW = typeof window !== 'undefined' && new URLSearchParams(window.location.search).has('fps')

/** Reports the active renderer: Three.js on WebGL2 (the Rust crates do not render). */
export function WebGpuStatus() {
  if (!SHOW) return null
  return (
    <div className="pointer-events-none fixed bottom-3 right-3 z-[100] rounded-lg bg-black/55 px-2.5 py-1.5 text-[10px] font-bold uppercase tracking-wide text-white">
      Three.js · WebGL
    </div>
  )
}
