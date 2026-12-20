# Performance analysis

## Input trace

`Trace-20261119T122051.json.gz` was captured on 2026-11-19 from
`http://localhost:5173/`, served by the Rsbuild development server. The trace
contains source maps for this project and covers approximately 5.9 seconds.
It does not include reliable machine/GPU identification or a production-build
measurement.

## Observations

- The trace contains 318 `DroppedFrame` events and 127 `DrawFrame` events.
  These are trace event counts, not a reliable FPS calculation; use a release
  build and a fixed-duration browser run for comparable frame-rate numbers.
- Main-thread `RunTask` events include 2,072 ms and 1,729 ms events. Their
  nested animation-frame intervals are unusually long and need reproduction
  in a production build before attributing the duration to application code.
- Source-mapped CPU samples include Three.js renderer/context initialization,
  React Three Fiber, and app code for contact shadows/facade textures. The
  largest app-specific sampled functions include `contactAlpha` and the
  procedural facade texture helpers; these are sampled observations, not
  exclusive elapsed-time totals.
- The embedded profile contains 4,374 samples. The most frequent mapped frame
  was Three.js `onFirstUse` (931 samples), followed by React Three Fiber (467);
  app samples included `contactAlpha` (98) and facade `dots` (28). Counts are
  not elapsed-time measurements.
- The trace captured about 38.8 ms in one layout event; other layout events
  are much smaller. That is a secondary concern compared with rendering and
  initialization.
- React sources in the trace are development builds. Development/HMR and
  instrumentation make it unsuitable for claiming production performance.
- The Playwright sample in this environment used SwiftShader/software WebGL:
  65 draw calls/frame, 67 meshes, 400.1 ms p50 / 833.3 ms p95 / 866.7 ms
  maximum sampled frame interval. This is a useful regression signal for the
  test environment, not a performance claim for a physical Chrome kiosk.

## Changes based on this evidence

- The 3D canvas now stops rendering when the browser document is hidden and
  resumes when it becomes visible.
- Removed an unused `navigator.gpu.requestAdapter()` call. The app still
  renders with Three.js/WebGL; capability detection alone did not mean the
  scene was being rendered by WebGPU.
- The Playwright draw-call check now records sampled p50/p95/max frame
  intervals as well as draw calls and mesh count. These values are reported
  by the test and deliberately have no hardware-specific FPS threshold.
- Free placement now indexes road cells and avenue samples into cached
  spatial buckets. Pointer updates query only the local area before applying
  the existing exact collision checks. This reduces candidate work for
  large layouts; no timing improvement is claimed until it is benchmarked on
  the target kiosk.

## Next measurement pass

1. Build with `npm run build`, serve `dist`, and capture a Chrome Performance
   trace with the same viewport, project, look, and interactions.
2. Record Chrome version, OS, CPU, GPU/driver, viewport and device-pixel ratio.
3. Capture separate cold-start, idle showcase, camera movement, editor
   interaction, and large-scene runs; include a no-DevTools baseline if the
   capture overhead is material.
4. Compare frame-time p50/p95, dropped frames, main-thread long tasks, GPU
   memory, draw calls and startup time before setting a performance budget.

Run `npm run benchmark` to capture a real browser frame-time sample and the
scene's draw-call/mesh counts. Repeat the run on the target kiosk PC for
hardware-specific numbers.

## Architecture recommendation

Do not rewrite the whole application in Rust. Keep React/TypeScript for UI,
editor workflows, state, forms, kiosk behavior and browser APIs. Move
benchmarked CPU-heavy geometry, triangulation, road/OSM processing, spatial
indexing and mesh generation into Rust/WASM; call them through typed APIs and
workers. Keep the existing Three.js renderer until a separate `wgpu` renderer
has feature parity and can be compared on the same scenes. The trace alone
does not establish that a Rust renderer would fix the observed startup/frame
issues.

In the current tree the Rust engine is compiled and its bridge is initialized,
but existing project/editing flows do not yet call its geometry/metrics API.
Likewise, the Rust rendering crate is a WGSL source prototype, not an
integrated WebGPU renderer. Treat the migration as staged groundwork rather
than a completed Rust rendering migration.
