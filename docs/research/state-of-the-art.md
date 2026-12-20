# R&D phase 0: where others are, and where MPT3D starts

Goal: draw site 3D content (exhibitor models, LiDAR scans, city context) inside MapLibre maps on
the web, iOS and Android with one engine. This note says what already exists, what we reuse, and
what is new.

## What exists (late 2026)

| Area | State | What it means for us |
|---|---|---|
| **MapLibre Tiles (MLT)** | Shipped in GL JS and Native (Android 12.1.0, iOS 6.2.0) with a C++ decoder. Holds 2D vector features; 3D only as a z coordinate on vertices | No textured meshes and no point clouds. MPT3D fills that gap and sits next to MLT basemaps |
| **MapLibre Native Plugin API** | Plugin layers can register shaders for Metal, Vulkan and OpenGL; there is a template repo. 3D models are one of its target examples | Long-term home of our renderer. Still experimental, and not yet exposed in the Android SDK (issue #3593) |
| **Custom layers** | iOS: `MLNCustomStyleLayer` on Metal. Android: C++ `CustomLayerHost` behind `CustomLayer(id, host)` | **What we build on now.** Stable, and it works today on both platforms |
| **Per-drawable depth mask** | Merged (PR #4955) | Lets us mix opaque and transparent materials correctly |
| **Terrain depth for custom layers** | Metal only. GL/Vulkan is still open (PR #5138) | Without terrain, models sit at a given height. We will contribute here in phase 6 |
| **Cesium Native / 3D Tiles** | Mature C++ engine for 3D Tiles (glTF, Draco, meshopt). Its own renderer, heavy, not MapLibre | We copy the ideas (geometric error, refine add/replace, SSE), not the code |
| **Mapbox model layer** | Closed source, Mapbox only | Not usable |
| **COPC** (LiDAR) | Cloud-optimised LAZ with an octree | Good for archives. Our converter reads LAS/LAZ and writes GPU-ready tiles |
| **Gaussian splats** | KHR_gaussian_splatting with SPZ compression is heading for glTF. Cesium streams splats with 3D Tiles LOD | Later phase: a third MPT3D layer type |

## What MPT3D adds

1. **One Rust core everywhere.** Decode, LOD, culling, budget and picking are the same code in
   WASM (web), `libmpt.so` (Android) and `MptCore.xcframework` (iOS). A tileset selects the same
   tiles on every platform, and fixes land once.
2. **One tileset for every kind of content.** Meshes with materials and textures, LiDAR points
   with classification and intensity, and generated city context all live in one tileset with
   one georeference.
3. **GPU-ready payloads.** Positions are u16 and normals are i16 octahedral. They go from the
   decoded buffer straight to `glBufferData` or `MTLBuffer` with no float expansion, which uses
   about half the vertex memory of f32 glTF.
4. **Precision by construction.** The MVP is built in f64 relative to the tileset origin, then
   cast to f32 (`mpt_runtime_update_map`). There is no jitter at zoom 22 and no
   relative-to-eye shader tricks.
5. **Small.** The stripped `libmpt.so` is about 625 KB per ABI, with zstd included. There is no
   Draco and no JS decoder.

## Decisions

- **Android:** C++ `CustomLayerHost` with two backends, one per MapLibre SDK build: Vulkan
  (default, `android-sdk`) and OpenGL ES 3 (`android-sdk-opengl`). They are selected by a Gradle
  flavor. Vulkan custom layers get MapLibre's device, render pass and command buffer (#4348), so
  the layer records into MapLibre's own render pass. Move to a plugin layer once #3593 lands.
- **LiDAR to models:** buildings are reconstructed as LOD2 roof-plane models, the approach of
  ISPRS-benchmark data-driven methods (RANSAC planes, a regular grid aligned to the dominant
  orientation, ridge and step topology). This is preferred to 2.5D DSM meshing (huge,
  non-watertight) and to learning-based methods (need training data and a GPU at conversion).
  It is validated by a reverse test against known models (`docs/MPT3D_FORMAT.md`).
- **iOS:** `MLNCustomStyleLayer` drawing into MapLibre's Metal encoder.
- **Placement:** Web Mercator model matrix from `crs.origin` + `crs.rotation`, at `1/cos(lat)`
  metres per Mercator unit. The same maths as the web `tilesetPlacement`, ported and tested in
  `mpt-runtime::geo`.
- **Not used:** Cesium Native (too large, separate renderer), and 3D Tiles as the wire format.
  We may still emit 3D Tiles later for interop.

## Measured so far

| | Draco GLB | MPT3D |
|---|---|---|
| 11 builtin models, total size | 3.15 MB | 2.27 MB (−28%) |
| Decoder | Draco WASM + JS | Rust (zstd), shared with mobile |
| Android core library | — | 625 KB stripped (arm64-v8a) |
| Android layer + core, linked | — | about 3 MB per ABI with static libstdc++ (Vulkan or GL) |
| LiDAR -> LOD2 buildings, 11 models | — | footprint IoU 0.81–0.999 (median 0.964), roof MAE 0.03–0.98 m |
| Real LiDAR (LINZ Waikato 2024, 37M points, 2.8 km²) -> buildings | — | 675 buildings in 8.5 s; roof MAE 0.07 m; correctness 1.00, completeness 0.96 (1-cell tolerance) |
| Same town on screen (1080p, terrain + buildings) | — | 8–17 draw calls, 47k–207k triangles, 1.1–4.8 MB GPU |

For comparison, a published screenshot of a MapLibre immersive 3D building layer (zoom 16.8)
reports 409 draw calls, 192k triangles, 82 tiles and 36 MB of GPU buffers. That's another
dataset and another machine, so this only compares orders of magnitude. The gap comes from
merging per tile (one draw call per material, not per building), from quantised vertex streams,
and from simplifying parents within a known error.

Still to measure, on real devices in phases 3 and 4:
- Decode time per tile against Draco and meshopt.
- GPU memory against glTF loaded through three.js or a 3D Tiles renderer.
- Frames per second at a 300 MB budget with a real LiDAR scan.

## Risks

| Risk | Mitigation |
|---|---|
| The custom layer ABI changes between MapLibre releases | Pin the SDK versions. The vendored header warns about this; diff it on every upgrade |
| Plugin API churn | Keep the platform layers thin. All logic stays behind the C ABI |
| iOS builds need macOS | Use a macOS CI runner for `npm run mobile:ios` |
| No terrain depth on GL/Vulkan | Use an explicit height offset; contribute to #5138 |
| Large LiDAR on mid-range phones | Point budget and LRU in the runtime. Next: drop points by screen density |

## Sources

- LINZ Waikato LiDAR 1 m DEM / point cloud (2024): https://data.linz.govt.nz/ and https://registry.opendata.aws/nz-elevation/
- Karney, "Transverse Mercator with an accuracy of a few nanometers" (J. Geodesy, 2011): https://doi.org/10.1007/s00190-011-0445-3
- LINZ NZTM2000 projection parameters: https://www.linz.govt.nz/guidance/geodetic-system/coordinate-systems-used-new-zealand/projections/new-zealand-transverse-mercator-2000-nztm2000
- ISPRS urban classification and 3D building reconstruction benchmark (completeness / correctness): https://www.isprs.org/education/benchmarks/UrbanSemLab/default.aspx
- COPC specification: https://copc.io/
- laz-rs (LAZ in Rust, parallel decompression): https://github.com/laz-rs/laz-rs
- meshoptimizer (simplification with locked borders): https://github.com/zeux/meshoptimizer

- MapLibre Native plugin template: https://github.com/louwers/maplibre-native-plugin-template
- MapLibre Native plugins: https://github.com/louwers/maplibre-native-plugins
- Depth mask per drawable: https://github.com/maplibre/maplibre-native/pull/4955
- Terrain depth for custom layers (GL/Vulkan): https://github.com/maplibre/maplibre-native/pull/5138
- Android plugin layer request: https://github.com/maplibre/maplibre-native/issues/3593
- Vulkan custom layer access: https://github.com/maplibre/maplibre-native/pull/4348
- MapLibre Android changelog: https://github.com/maplibre/maplibre-native/blob/main/platform/android/CHANGELOG.md
- MapLibre Vulkan backend: https://github.com/maplibre/maplibre-native/tree/main/src/mbgl/vulkan
- MLT implementation status: https://maplibre.org/maplibre-tile-spec/implementation-status/
- MLT release: https://maplibre.org/news/2026-01-23-mlt-release/
- Cesium 3D Gaussian splats with LOD: https://cesium.com/blog/2026/04/27/3d-gaussian-splats-lod/
- OGC / Khronos 3D Gaussian splats in glTF: https://www.ogc.org/blog-article/ogc-khronos-and-geospatial-leaders-add-3d-gaussian-splats-to-the-gltf-asset-standard/
