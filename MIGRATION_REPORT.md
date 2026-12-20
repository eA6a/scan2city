# Migration report

## Completed

- Replaced Vite configuration and scripts with Rsbuild/Rspack.
- Removed Vite from application scripts and build configuration.
- Added a Rust workspace with core, geometry, mesh, spatial, rendering prototype, and WASM crates.
- Added Rust unit tests and an optimized `wasm32-unknown-unknown` build.
- Added generated WASM integration under `src/wasm/pkg`.
- Added a typed `MasterPlanEngine` TypeScript bridge.
- Added a transferable-message geometry worker.
- Removed unused WebGPU adapter probing; the UI now accurately reports the active Three.js/WebGL renderer.
- Preserved the existing Three.js renderer for feature parity and staged replacement.
- Preserved project JSON, exhibitor packs, IndexedDB data, Arabic/English UI, kiosk, editor, and tour workflows.
- Production build and browser test suite are available through npm scripts.

## Pending / staged

- Full native Rust `wgpu` surface/device/swapchain implementation and per-frame scene parity. The current rendering crate only contains WGSL shader source; it is not a functioning renderer.
- Progressive replacement of individual Three.js scene components.
- Full benchmark collection across real Chrome hardware.
- Complete removal of Three.js after a dedicated Rust renderer reaches visual and interaction parity.

These items are intentionally staged rather than replaced by placeholder or simulated rendering.

The app initializes the Rust/WASM module at start-up, and **Editor → Open project** runs the
imported plan through it (`analyze_layout_json`: validation plus the residence count shown in the
"Loaded … · … residences" message, with the TypeScript fallback when WASM is unavailable). Rust
residence counts are pinned to `src/lib/buildings.ts` by tests on both sides. Other editor workflows
still compute in TypeScript, and the geometry worker is not yet connected to them.

## Windows setup

```powershell
winget install Rustlang.Rustup
winget install OpenJS.NodeJS.LTS
rustup target add wasm32-unknown-unknown
npm install
npm run dev
```

## Build and test

```powershell
npm run rust:test
npm run wasm:build
npm test
npm run build
npm run test:e2e
```

Run the browser suite once with Playwright installed:

```powershell
npx playwright install chromium
```
