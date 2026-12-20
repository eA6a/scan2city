# Implementation Roadmap - Master Plan Builder Platform

## Quick Start: Current Working Commands

```bash
# Build all crates
cd rust && cargo build --workspace

# Run all tests (179 tests)
cd rust && cargo test --workspace

# Build viewer (native desktop)
cd rust && cargo build -p mpt-viewer --release

# Run viewer (requires tileset at hardcoded path)
cd rust && cargo run -p mpt-viewer --release

# Build WASM
cd rust && cargo build -p wasm-bindings --target wasm32-unknown-unknown

# Build mobile FFI (iOS/Android)
cd rust && cargo build -p mpt-ffi --release

# Run converter CLI
cd rust && cargo run -p mpt-convert -- --help
```

---

## Phase 1: MPT Runtime → Rendering Engine Integration (P0)

### Goal: Feature-aware tile rendering with materials, quality metadata

### Files to Modify:

#### 1. `rust/crates/mpt-runtime/src/lod.rs`
```rust
// ADD: Feature-aware tile loading
use rendering_engine::{RenderableGeometry, PbrMaterial, FeatureType, GeometryQuality};

impl Runtime {
    pub fn load_tile_features(&mut self, tile_id: u32) -> Vec<TileFeature> {
        // Decode tile, extract geometry + material assignments
        // Return Vec<TileFeature> for rendering engine
    }
}

pub struct TileFeature {
    pub geometry: Box<dyn RenderableGeometry>,
    pub material: PbrMaterial,
    pub quality: GeometryQuality,
    pub layer_id: u32,
    pub feature_id: FeatureId,
}
```

#### 2. `rust/crates/mpt-runtime/src/geo.rs`
```rust
// ADD: Camera integration with rendering engine
impl Runtime {
    pub fn prepare_render_frame(&mut self, camera: &Camera) -> RenderFrame {
        let view_proj = camera.view_proj;
        let features = self.visible_features(camera);
        
        RenderFrame {
            view_proj,
            features,
            shadow_config: self.shadow_config.clone(),
        }
    }
}
```

#### 3. `rust/crates/mpt-format/src/gpu.rs`
```rust
// EXTEND: GPU buffer layout for feature metadata
#[repr(C)]
#[derive(Pod, Zeroable, Clone, Copy)]
pub struct FeatureMetadata {
    pub feature_id: u32,
    pub quality: u32,           // GeometryQuality as u32
    pub layer_id: u32,
    pub material_id: u32,       // Index into material table
    pub flags: u32,             // CastShadow | ReceiveShadow | etc.
}
```

#### 4. `rust/crates/rendering-engine/src/lib.rs`
```rust
// ADD: Batch render API for runtime
impl WgpuRenderer {
    pub fn render_frame_with_features(
        &mut self,
        view_proj: Mat4,
        camera_pos: Vec3,
        output_view: &TextureView,
        features: &[TileFeature],
        depth_view: Option<&TextureView>,
        hdr_view: Option<&TextureView>,
    ) -> Result<(), RendererError> {
        // Batch render all features with instancing
    }
}
```

---

## Phase 2: mpt-convert Engineering Geometry Output (P1)

### Goal: Preserve engineering metadata through conversion pipeline

### Files to Modify:

#### 1. `rust/crates/mpt-convert/src/tiles.rs`
```rust
// ADD: Feature extraction from reconstructed buildings
use engineering_geometry::{EngineeringPolygon, EngineeringSolid, GeometryQuality, AccuracyMetadata, Provenance};

fn extract_building_features(
    reconstruction: &Reconstruction,
    lidar_metadata: &LidarMetadata,
) -> Vec<BuildingFeature> {
    // Convert roof/wall polygons to EngineeringPolygon/Solid
    // Assign quality based on lidar accuracy
    // Generate provenance from processing pipeline
}
```

#### 2. `rust/crates/mpt-format/src/codec.rs`
```rust
// EXTEND: Tile payload schema
#[derive(Serialize, Deserialize)]
pub struct TilePayload {
    pub meshes: Vec<MeshData>,
    pub features: Vec<FeatureProperties>,  // NEW
    pub materials: Vec<PbrMaterial>,       // NEW
}

#[derive(Serialize, Deserialize)]
pub struct FeatureProperties {
    pub feature_id: Uuid,
    pub geometry_type: FeatureType,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub material_id: u32,
    pub bbox: BoundingBox,
}
```

#### 3. `rust/crates/mpt-convert/src/appearance.rs`
```rust
// ADD: Material assignment based on building semantics
fn assign_building_materials(
    building: &Reconstruction,
    context: &SiteContext,
) -> HashMap<MeshId, PbrMaterial> {
    // Roof → roofing material (by roof type)
    // Walls → facade material (by orientation, building kind)
    // Windows → glazing (by window-to-wall ratio)
    // Ground → terrain material
}
```

---

## Phase 3: LoD2 Material System (P1)

### Goal: PBR materials per building part (roof, walls, windows, doors)

### Files to Modify:

#### 1. `rust/crates/mpt-lod2/src/style.rs`
```rust
// ADD: Material table per building kind
pub struct BuildingMaterials {
    pub roof: PbrMaterial,
    pub wall_north: PbrMaterial,
    pub wall_south: PbrMaterial,
    pub wall_east: PbrMaterial,
    pub wall_west: PbrMaterial,
    pub window: PbrMaterial,
    pub door: PbrMaterial,
    pub ground: PbrMaterial,
}

impl BuildingMaterials {
    pub fn for_kind(kind: &str) -> Self {
        match kind {
            "tower" => Self::glass_tower(),
            "villa" => Self::residential(),
            "najdi" => Self::traditional(),
            // ...
        }
    }
}
```

#### 2. `rust/crates/mpt-lod2/src/roof.rs`
```rust
// MODIFY: assign_material_id to roof mesh
fn build_roof_mesh(&self, skeleton: &Skeleton, materials: &BuildingMaterials) -> MeshData {
    let mut mesh = self.triangulate_roof(skeleton);
    mesh.material = materials.roof.clone();
    mesh.material_name = "roof".to_string();
    mesh
}
```

#### 3. `rust/crates/mpt-lod2/src/tile.rs`
```rust
// MODIFY: Output material IDs in tile
pub fn write_lod2_tile(
    buildings: &[Reconstruction],
    materials: &BuildingMaterials,
    output: &mut dyn Write,
) -> Result<()> {
    // Include material table in tile header
    // Reference material_id in each mesh
}
```

---

## Phase 4: Unified CLI (P2)

### New Crate: `rust/crates/master-plan-cli/`

#### `Cargo.toml`
```toml
[package]
name = "master-plan-cli"
version.workspace = true
edition.workspace = true

[[bin]]
name = "master-plan"
path = "src/main.rs"

[dependencies]
master-plan-core = { path = "../master-plan-core" }
mpt-convert = { path = "../mpt-convert" }
mpt-runtime = { path = "../mpt-runtime" }
rendering-engine = { path = "../rendering-engine" }
engineering-qaqc = { path = "../engineering-qaqc" }
engineering-interop = { path = "../engineering-interop" }
clap = { version = "4", features = ["derive"] }
anyhow = "1"
tokio = { version = "1", features = ["full"] }
```

#### `src/main.rs`
```rust
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "master-plan", version, about = "Master Plan Builder Platform")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Convert LiDAR to MPT3D tiles
    Convert {
        #[arg(short, long)] input: PathBuf,
        #[arg(short, long)] output: PathBuf,
        #[arg(long)] quality: Option<String>,
    },
    /// Serve tiles via HTTP for web viewer
    Serve {
        #[arg(short, long)] tiles: PathBuf,
        #[arg(short, long, default_value = "8080")] port: u16,
    },
    /// Render frame headlessly
    Render {
        #[arg(short, long)] tiles: PathBuf,
        #[arg(short, long)] output: PathBuf,
        #[arg(long)] camera: Option<String>, // JSON camera
        #[arg(long)] width: Option<u32>,
        #[arg(long)] height: Option<u32>,
    },
    /// Validate project with QA/QC
    Validate {
        #[arg(short, long)] input: PathBuf,
        #[arg(short, long)] output: Option<PathBuf>,
        #[arg(long)] format: Option<String>, // json, markdown, html
    },
    /// Export to interchange format
    Export {
        #[arg(short, long)] input: PathBuf,
        #[arg(short, long)] format: String, // citygml, ifc, landxml, gpkg
        #[arg(short, long)] output: PathBuf,
    },
    /// Inspect tile contents
    Inspect {
        #[arg(short, long)] tiles: PathBuf,
        #[arg(long)] tile: Option<u32>,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Convert { input, output, quality } => {
            convert_cmd(input, output, quality)
        }
        Commands::Serve { tiles, port } => {
            serve_cmd(tiles, port)
        }
        Commands::Render { tiles, output, camera, width, height } => {
            render_cmd(tiles, output, camera, width, height)
        }
        Commands::Validate { input, output, format } => {
            validate_cmd(input, output, format)
        }
        Commands::Export { input, format, output } => {
            export_cmd(input, format, output)
        }
        Commands::Inspect { tiles, tile } => {
            inspect_cmd(tiles, tile)
        }
    }
}
```

---

## Phase 5: WASM Rendering Parity (P2)

### Files to Modify:

#### 1. `rust/crates/rendering-engine/Cargo.toml`
```toml
[features]
default = []
wasm = ["wgpu/webgpu", "web-sys", "js-sys"]
headless = []
```

#### 2. `rust/crates/rendering-engine/src/lib.rs`
```rust
#[cfg(feature = "wasm")]
pub mod webgpu {
    use wasm_bindgen::prelude::*;
    
    #[wasm_bindgen]
    pub struct WasmRenderer {
        inner: WgpuRenderer,
    }
    
    #[wasm_bindgen]
    impl WasmRenderer {
        #[wasm_bindgen(constructor)]
        pub async fn new(config: JsValue) -> Result<WasmRenderer, JsValue> {
            // Initialize WebGPU adapter/device
            // Return renderer instance
        }
        
        #[wasm_bindgen]
        pub fn render_frame(&mut self, view_proj: &[f32], camera_pos: &[f32]) -> Result<(), JsValue> {
            // Render to canvas
        }
    }
}
```

#### 3. `rust/crates/wasm-bindings/src/lib.rs`
```rust
// RE-EXPORT: Full rendering engine API
pub use rendering_engine::webgpu::*;
pub use rendering_engine::{RendererConfig, RenderableGeometry, PbrMaterial, FeatureType};
```

---

## Phase 6: Mobile FFI Viewer API (P3)

### Files to Modify:

#### 1. `rust/crates/mpt-ffi/src/lib.rs`
```rust
// ADD: High-level viewer API
#[no_mangle]
pub extern "C" fn mpt_viewer_create(tiles_path: *const c_char) -> *mut MPTViewer {
    let path = unsafe { CStr::from_ptr(tiles_path).to_str().unwrap() };
    let runtime = Runtime::new_from_path(path).unwrap();
    let renderer = WgpuRenderer::new_headless(Default::default()).await.unwrap();
    
    Box::into_raw(Box::new(MPTViewer { runtime, renderer }))
}

#[no_mangle]
pub extern "C" fn mpt_viewer_render(
    viewer: *mut MPTViewer,
    view_proj: *const f32,
    camera_pos: *const f32,
    output_texture: *mut c_void, // Platform texture handle
) -> i32 {
    // Render frame to provided texture
}

#[no_mangle]
pub extern "C" fn mpt_viewer_set_camera(
    viewer: *mut MPTViewer,
    camera: MPTCamera,
) {
    // Update camera
}

#[no_mangle]
pub extern "C" fn mpt_viewer_destroy(viewer: *mut MPTViewer) {
    drop(unsafe { Box::from_raw(viewer) });
}
```

#### 2. `rust/crates/mpt-ffi/include/mpt_viewer.h`
```c
#ifndef MPT_VIEWER_H
#define MPT_VIEWER_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MPTViewer MPTViewer;

typedef struct {
    float view_proj[16];
    float position[3];
    float near_plane;
    float far_plane;
} MPTCamera;

MPTViewer* mpt_viewer_create(const char* tiles_path);
int mpt_viewer_render(MPTViewer* viewer, const float* view_proj, const float* camera_pos, void* output_texture);
void mpt_viewer_set_camera(MPTViewer* viewer, MPTCamera camera);
void mpt_viewer_destroy(MPTViewer* viewer);

#ifdef __cplusplus
}
#endif

#endif // MPT_VIEWER_H
```

---

## Verification Checklist

After each phase, verify:

| Phase | Command | Expected |
|-------|---------|----------|
| 1 | `cargo test -p mpt-runtime -p rendering-engine` | All tests pass |
| 2 | `cargo run -p mpt-convert -- input.laz output/` | Tiles have feature metadata |
| 3 | `cargo run -p mpt-lod2 -- test_building.json` | Output has material IDs |
| 4 | `cargo run -p master-plan-cli -- convert -i in.laz -o tiles/` | CLI works |
| 5 | `wasm-pack build --target web` | WASM module loads in browser |
| 6 | `cargo build -p mpt-ffi --release` | XCFramework/.so builds |

---

## Dependencies Between Phases

```
Phase 1 (Runtime→Renderer) ──────┐
                                  ├──→ Phase 4 (CLI uses all)
Phase 2 (Convert→Features) ──────┤
                                  ├──→ Phase 5 (WASM uses Runtime+Renderer)
Phase 3 (LoD2→Materials) ────────┤
                                  └──→ Phase 6 (Mobile uses Runtime+Renderer)
```

**Recommended Order:** 1 → (2, 3 parallel) → 4 → 5 → 6

---

## Risk Mitigation

| Risk | Impact | Mitigation |
|------|--------|------------|
| WebGPU not available in all browsers | High (Web) | Fallback to WebGL2 via `wgpu` webgl backend |
| Mobile texture sharing | High (iOS/Android) | Use platform-specific external texture APIs (IOSurface, AHardwareBuffer) |
| Large tile memory | Medium | Implement tile eviction LRU in runtime |
| Shader compilation time | Low | Pre-compile pipelines, cache SPIRV |
| Cross-platform floating point | Low | Use `f32` consistently, avoid `f64` in GPU paths |

---

## Success Criteria

- [ ] Single `master-plan` CLI builds and runs all workflows
- [ ] LiDAR → Tiles → Viewer works on Native, Web, Mobile
- [ ] Engineering metadata (quality, accuracy) preserved end-to-end
- [ ] PBR materials visible on all platforms
- [ ] Shadows and post-process on Native + Web (WebGPU)
- [ ] 179+ tests pass in CI
- [ ] Release artifacts: Windows .exe, Linux binary, macOS .app, WASM .js, iOS .xcframework, Android .so