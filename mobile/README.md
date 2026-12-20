# MPT3D on MapLibre Native (iOS and Android)

One Rust engine draws MPT3D tilesets (LiDAR, city context, 3D models) on the web and inside
MapLibre Native maps:

```
rust/crates/mpt-format    decode .mpt tiles (u16 positions, oct normals, zstd)
rust/crates/mpt-runtime   LOD (screen-space error), culling, load priority, LRU budget,
                          Web Mercator placement, picking
rust/crates/mpt-ffi       C ABI (include/mpt.h, cbindgen) -> libmpt.so / MptCore.xcframework
rust/crates/wasm-bindings same runtime as WASM -> src/scene/TilesetLayer.tsx (web)

mobile/android/mpt-maplibre   Kotlin MptLayer + C++ CustomLayerHost (Vulkan, or OpenGL ES 3)
mobile/ios                    Swift MPTLayer (MLNCustomStyleLayer, Metal)
```

The platform code only fetches bytes, uploads buffers and issues draws. Which tiles to draw,
load or free, and the model-view-projection (built in f64 relative to the tileset origin, so
float32 does not jitter at street zoom), come from the shared core, so a tileset streams the
same way on all three platforms.

## Build

```sh
npm run mobile:header    # regenerate rust/crates/mpt-ffi/include/mpt.h (cargo install cbindgen)
npm run mobile:android   # libmpt.so for arm64-v8a + x86_64 (cargo install cargo-ndk; Android NDK)
npm run mobile:shaders   # Vulkan SPIR-V from cpp/shaders/*.vert|frag (NDK glslc) -> cpp/vk_shaders.h
npm run mobile:ios       # MptCore.xcframework (macOS + Xcode only)
```

Android: open `mobile/android` in Android Studio, or include the `:mpt-maplibre` module in an app.
Its `preBuild` runs `npm run mobile:android`. minSdk is 30 (AImageDecoder for textures).

MapLibre Android ships two SDK builds, one per renderer, and the layer must match the one the app
uses. The module has a `renderer` flavor dimension:

| Flavor | MapLibre artifact (13.8.0) | Native backend | Manifest |
|---|---|---|---|
| `vulkan` (default) | `org.maplibre.gl:android-sdk` | `vk_renderer.cpp`, links `libvulkan` | requires Vulkan 1.0 |
| `opengl` | `org.maplibre.gl:android-sdk-opengl` | `gl_renderer.cpp`, links `GLESv3` | GL ES 3.0 |

The Vulkan renderer records into MapLibre's command buffer inside its render pass: one
host-visible buffer per tile (vertex streams, indices and RGBA8 textures as texel buffers with a
CPU mip chain, filtered in the shader), instanced quads for LiDAR points (no `largePoints`
needed), pipelines cached per vertex layout and rebuilt when MapLibre's render pass changes, the
surface pre-rotation applied in clip space, and GPU memory freed four frames after a tile leaves.

iOS: run `npm run mobile:ios` on a Mac, then add `mobile/ios` as a local Swift package.

## Use

Kotlin:

```kotlin
map.getStyle { style ->
    MptLayer.load("https://example.com/tiles/site/tileset.json") { layer ->
        layer.addTo(style)
        map.addOnMapClickListener { p ->
            val pt = map.projection.toScreenLocation(p)
            layer.pick(pt.x, pt.y, mapView.width, mapView.height)?.let { Log.i("mpt", it) }
            true
        }
    }
}
```

Swift:

```swift
MPTLayer.load(url: URL(string: "https://example.com/tiles/site/tileset.json")!) { result in
    if case .success(let layer) = result { mapView.style?.addLayer(layer) }
}
```

The tileset must be georeferenced (`crs.origin` in tileset.json; `npm run mpt -- ... --origin lat,lon`).

## Status

| Part | State |
|---|---|
| Rust runtime, C ABI, WASM, web layer | Done, unit-tested (`cargo test`, `npx vitest run`) |
| Android `libmpt.so` cross-compile | Done (cargo-ndk, NDK 28) |
| Android C++ layer, Vulkan + GL ES 3 | Both link against `libmpt.so` for arm64-v8a and x86_64 with NDK 28 clang (`-Wall -Wextra`, no warnings, `--no-undefined`, 6 JNI exports); not yet run on a device |
| Vulkan SPIR-V | Compiled with the NDK's glslc (`npm run mobile:shaders`) |
| Kotlin / Gradle / CMake | Written; not yet built against MapLibre |
| iOS Swift + Metal | Written; needs a Mac to build and test |

### Check on the first device run

- `src/main/cpp/mln/custom_layer_host.hpp` and `mln/vulkan_params.hpp` copy MapLibre's
  `CustomLayerHost`, `CustomLayerRenderParameters` and the Vulkan init/render parameters (namespace
  `mln`). They must match the pinned SDK (13.8.0) field for field: re-check them when bumping
  `maplibreVersion` in `build.gradle.kts`.
- Vulkan: the layer assumes MapLibre's render pass has a depth attachment and that viewport and
  scissor are dynamic state set before custom layers draw.
- The Metal depth range is 0..1. Check that `context.projectionMatrix` on Metal already maps
  depth that way. If not, apply a z remap in `MPTLayer.draw`.
- `MPTLayer` reads the colour, depth and sample formats from MapLibre's `MTKView`. If MapLibre
  renders through another view type, set the formats in `Pipelines`.
- Terrain: custom layers don't get terrain depth yet on GL/Vulkan (maplibre-native#5138), so
  models sit at the `heightMetres` you pass.

## 3D buildings from LiDAR

`mpt buildings scan.laz -o out/ --epsg 32638` turns a classified point cloud into watertight LOD2
building models (roof planes, ridges, step walls, one feature per building with height, footprint
and roof type). A directory output gets `tileset.json` (kind `buildings`, streamed by these layers
on both platforms), `buildings.glb` (for SceneView/Filament on Android, or Blender/Reality
Converter -> USDZ for ARKit/Quick Look on iPhone) and `buildings.json`. `mpt reverse-test model.glb`
checks the pipeline: see `docs/MPT3D_FORMAT.md`.

The buildings tileset is a quadtree with simplified parents (`refine: replace`) and a
`building_id` column at every level. A phone draws a whole town in about 8 draw calls and
1 MB of GPU buffers, and only loads full-detail leaves near the camera. On real LINZ data
(Waiuku, 37M points) that is 675 buildings in 2.4 MB. `mpt lidar` adds the adaptive terrain
and the point cloud to the same tileset. The tileset's `crs.rotation` carries the grid
convergence (−1.05° in Waikato, about 0.7° in Riyadh), which the layers apply as a yaw so
buildings line up with the basemap.
