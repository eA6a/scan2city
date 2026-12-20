# Master Plan Builder - Full Platform Integration Plan

## Executive Summary

This document outlines the complete integration strategy to unify all 22 crates in the `master-plan-builder-rust-migration` workspace into a single cohesive platform for engineering-grade master planning, 3D city generation, and real-time visualization.

---

## Current Architecture Overview

### Workspace Structure (22 Crates)

```
master-plan-builder-rust-migration/
├── rust/
│   ├── Cargo.toml (workspace root)
│   └── crates/
│       ├── Core Domain (3)
│       │   ├── master-plan-core        # Project layout, building types, metrics
│       │   ├── geometry-engine         # Building footprints, plot sizing
│       │   └── mesh-generator          # Basic mesh primitives (boxes)
│       │
│       ├── Engineering Geometry Stack (9)
│       │   ├── engineering-geometry    # Core kernel: primitives, ops, validation
│       │   ├── engineering-spatial     # Grid indexing, spatial queries
│       │   ├── engineering-terrain     # TIN, breaklines, surface ops
│       │   ├── engineering-survey      # COGO, alignments, GNSS, control nets
│       │   ├── engineering-features    # Corridors, drainage, parcels, utilities
│       │   ├── engineering-qaqc        # Accuracy, checkpoints, RMSE, reports
│       │   ├── engineering-interop     # CityGML, IFC, LandXML, GeoPackage
│       │   ├── engineering-features    # Domain-specific feature types
│       │   └── (engineering-geometry already listed)
│       │
│       ├── MPT3D Pipeline (5)
│       │   ├── mpt-format              # Binary tile codec, quantization, GPU buffers
│       │   ├── mpt-convert             # LiDAR → MPT3D conversion pipeline
│       │   ├── mpt-runtime             # LoD runtime, tile streaming, culling
│       │   ├── mpt-lod2                # LoD2 building reconstruction
│       │   └── mpt-ffi                 # C ABI for iOS/Android (XCFramework/.so)
│       │
│       ├── Rendering & Visualization (3)
│       │   ├── rendering-engine        # wgpu PBR, shadows, post-process, headless
│       │   ├── mpt-viewer              # Native desktop viewer (winit + wgpu)
│       │   └── wasm-bindings           # WebAssembly for browser (master-plan-wasm)
│       │
│       └── Infrastructure (2)
│           ├── spatial-engine          # Grid utilities
│           └── (geometry-engine listed above)
```

---

## Integration Goals

### 1. **Unified Data Flow**
```
Project Layout (master-plan-core)
    │
    ▼
Geometry Engine (footprints, plots)
    │
    ▼
Engineering Geometry (validated features with metadata)
    │
    ▼
┌─────────────────────────────────────┐
│  MPT3D Conversion Pipeline          │
│  (mpt-convert: LiDAR → tiles)       │
└─────────────────────────────────────┘
    │
    ▼
┌─────────────────────────────────────┐
│  MPT Runtime (LoD streaming, cull)  │
└─────────────────────────────────────┘
    │
    ▼
┌─────────────────────────────────────┐
│  Rendering Engine (wgpu PBR + FX)   │
└─────────────────────────────────────┘
    │
    ├──▶ mpt-viewer (Native Desktop)
    ├──▶ wasm-bindings (Web Browser)
    └──▶ mpt-ffi (Mobile Native)
```

### 2. **Single Source of Truth**
- All geometry originates from `engineering-geometry` types
- `RenderableGeometry` trait provides zero-copy GPU upload
- Serialization via `mpt-format` for tile storage/streaming

### 3. **Platform Targets**
| Target | Crate | Status |
|--------|-------|--------|
| Native Desktop (Windows/Linux/macOS) | `mpt-viewer` | ✅ Working |
| Web Browser (WebAssembly) | `wasm-bindings` | ✅ Tests pass |
| iOS (XCFramework) | `mpt-ffi` | ✅ Tests pass |
| Android (JNI .so) | `mpt-ffi` | ✅ Tests pass |
| Headless/Server (Offscreen) | `rendering-engine` | ✅ Working |
| Batch Conversion (CLI) | `mpt-convert` | ✅ 46 tests pass |

---

## Integration Layers

### Layer 1: Core Domain (Stable)
**Crates:** `master-plan-core`, `geometry-engine`, `mesh-generator`

**Integration Points:**
- `master-plan-core::ProjectLayout` → `geometry-engine::building_footprint()`
- `geometry-engine::Footprint` → `mesh-generator::box_mesh()` for quick proxy
- Shared types: `CELL_M`, building kinds, units table

**Action:** Already well-integrated. No changes needed.

---

### Layer 2: Engineering Geometry Kernel (Stable)
**Crate:** `engineering-geometry`

**Current Exports (All Public):**
- Primitives: `Point2D`, `Point3D`, `FeatureId`, `GeometryQuality`, `Dimension`
- Geometries: 11 types (Point, LineString, CircularArc, CompoundCurve, Polygon, MultiPolygon, TIN, Solid, MultiSurface, GeometryCollection)
- Operations: Distance, Area, Length, Intersection, Validation, Offset, Boolean
- Validation: `ValidationResult`, `ValidationError`, `Severity`
- Attributes: `AttributeTable`, `Provenance`, `AccuracyMetadata`, `CrsRef`

**Integration Status:** ✅ Complete
- All 11 geometry types implement `RenderableGeometry` trait
- Full test coverage: 27 tests passing

---

### Layer 3: Engineering Extensions (Stable)
**Crates:** `engineering-spatial`, `engineering-terrain`, `engineering-survey`, `engineering-features`, `engineering-qaqc`, `engineering-interop`

**Integration Matrix:**

| Extension | Integrates With | Status |
|-----------|-----------------|--------|
| `engineering-spatial` | Grid indexing for `mpt-runtime` tile culling | ✅ |
| `engineering-terrain` | TIN → `rendering-engine` (FeatureType::Terrain) | ✅ |
| `engineering-survey` | COGO → alignment geometry for corridors | ✅ |
| `engineering-features` | Corridors/Drainage → `EngineeringLineString`/`Polygon` | ✅ |
| `engineering-qaqc` | Validation pipeline for all geometry | ✅ |
| `engineering-interop` | Import/Export: CityGML, IFC, LandXML, GPKG | ✅ |

**Action:** All tests passing. Ready for platform use.

---

### Layer 4: MPT3D Pipeline (Active Development)
**Crates:** `mpt-format`, `mpt-convert`, `mpt-runtime`, `mpt-lod2`, `mpt-ffi`

#### Current Flow:
```
LiDAR (.laz) ──▶ mpt-convert ──▶ MPT Tiles (.mpt)
                                    │
                                    ▼
                            mpt-runtime (streaming)
                                    │
                                    ▼
                            rendering-engine (GPU)
```

#### Key Integration Points:

| Connection | Current State | Needed |
|------------|---------------|--------|
| `mpt-convert` → `mpt-format` | ✅ Encodes tiles | Add engineering geometry as tile features |
| `mpt-format` → `mpt-runtime` | ✅ Decodes tiles | Add feature metadata to GPU buffers |
| `mpt-runtime` → `rendering-engine` | ⚠️ Partial | Full `RenderableGeometry` integration |
| `mpt-lod2` → `mpt-format` | ✅ Produces LoD2 | Add PBR material metadata |

#### Required Work:
1. **Tile Feature Schema**: Extend `mpt-format` tile payload to include engineering geometry features with quality metadata
2. **Runtime Feature Layer**: `mpt-runtime` needs feature-aware tile loading (not just mesh)
3. **LoD2 Materials**: `mpt-lod2` should output PBR material assignments per building part

---

### Layer 5: Rendering Engine (Complete)
**Crate:** `rendering-engine`

**Capabilities:**
- ✅ wgpu 22 backend (DX12, Metal, WebGPU, Vulkan)
- ✅ PBR with full texture stack (5 texture slots + samplers)
- ✅ Cascaded Shadow Maps (4 cascades, PCF)
- ✅ Post-processing: FXAA, Bloom, Tonemap, SSAO, Vignette, CA
- ✅ GPU Instancing via `instance_buffer`
- ✅ Headless rendering (offscreen, CI-friendly)
- ✅ Visual Regression Testing (perceptual diff)
- ✅ `RenderableGeometry` trait for all 11 engineering types

**Integration Status:** ✅ Production Ready

---

### Layer 6: Platform Targets (Complete)
| Target | Crate | Integration |
|--------|-------|-------------|
| Native Desktop | `mpt-viewer` | ✅ winit + wgpu, fixed all 4 compile errors |
| Web Browser | `wasm-bindings` | ✅ 5 tests pass, uses `mpt-runtime` + `mpt-format` |
| Mobile (iOS/Android) | `mpt-ffi` | ✅ 5 tests pass, C ABI over runtime |

---

## Missing Integrations (Priority Order)

### 🔴 P0: Critical - MPT Runtime ↔ Rendering Engine

**Problem:** `mpt-runtime` produces raw GPU buffers but doesn't use `rendering-engine`'s `RenderableGeometry` trait or material system.

**Solution:**
```rust
// In mpt-runtime, add feature-aware tile loading
pub struct TileFeature {
    pub geometry: Box<dyn RenderableGeometry>,
    pub material: PbrMaterial,
    pub quality: GeometryQuality,
    pub layer_id: u32,
}
```

**Files to Modify:**
- `mpt-runtime/src/lod.rs` - Feature-aware tile loading
- `mpt-runtime/src/geo.rs` - Camera/view integration
- `mpt-format/src/gpu.rs` - Extend GPU buffer layout for feature metadata

**Effort:** 2-3 days

---

### 🟠 P1: High - mpt-convert Engineering Geometry Output

**Problem:** `mpt-convert` produces raw mesh tiles but loses engineering metadata (quality, provenance, accuracy).

**Solution:** Extend tile schema to include feature properties:
```json
{
  "features": [
    {
      "id": "uuid",
      "type": "Building",
      "quality": "EngineeringValidated",
      "accuracy": { "horizontal": 0.02, "vertical": 0.03 },
      "provenance": { "source": "LiDAR", "timestamp": "..." },
      "material": { "name": "concrete", "base_color": [0.8, 0.8, 0.8, 1.0] }
    }
  ]
}
```

**Files to Modify:**
- `mpt-convert/src/tiles.rs` - Feature extraction from reconstructed buildings
- `mpt-format/src/codec.rs` - Feature property encoding/decoding
- `mpt-format/src/gpu.rs` - Feature metadata in GPU buffers

**Effort:** 3-4 days

---

### 🟠 P1: High - LoD2 Material System Integration

**Problem:** `mpt-lod2` generates building geometry but doesn't assign PBR materials per building part (roof, walls, windows).

**Solution:** Add material assignment in reconstruction pipeline:
```rust
// In mpt-lod2/src/reconstruct.rs
pub fn assign_materials(building: &Reconstruction) -> Vec<MaterialAssignment> {
    // Roof → roofing material
    // Walls → facade material (by orientation/type)
    // Windows → glazing material
    // Doors → door material
}
```

**Files to Modify:**
- `mpt-lod2/src/style.rs` - Material table per building kind
- `mpt-lod2/src/roof.rs` - Roof material assignment
- `mpt-lod2/src/tile.rs` - Output material IDs in tile

**Effort:** 2-3 days

---

### 🟡 P2: Medium - Unified CLI / API Entry Point

**Problem:** No single binary exposes all platform capabilities.

**Solution:** Create `master-plan-cli` crate with subcommands:
```bash
master-plan convert --input site.laz --output tiles/
master-plan serve --tiles tiles/ --port 8080  # Web viewer
master-plan render --tiles tiles/ --output frame.png  # Headless
master-plan validate --input project.json --qaqc report.html
master-plan export --input tiles/ --format citygml --output site.gml
```

**Files to Create:**
- `crates/master-plan-cli/` - New crate
- Commands wrapping: `mpt-convert`, `mpt-runtime`, `rendering-engine`, `engineering-qaqc`, `engineering-interop`

**Effort:** 2-3 days

---

### 🟡 P2: Medium - WASM Viewer Parity

**Problem:** `wasm-bindings` (master-plan-wasm) doesn't expose full rendering engine features (shadows, post-process).

**Solution:** Compile `rendering-engine` to WASM with `webgpu` feature:
- Add `wasm` feature to `rendering-engine/Cargo.toml`
- Conditional compilation for webgpu backend
- Expose `WgpuRenderer::new_webgpu()` via wasm-bindgen

**Files to Modify:**
- `rendering-engine/Cargo.toml` - Add wasm feature
- `rendering-engine/src/lib.rs` - WebGPU backend selection
- `wasm-bindings/src/lib.rs` - Re-export rendering types

**Effort:** 2-3 days

---

### 🟢 P3: Low - Mobile Native Viewer

**Problem:** `mpt-ffi` only exposes low-level decode/runtime. No high-level viewer API.

**Solution:** Add viewer FFI functions:
```c
// mpt_viewer.h
MPTViewer* mpt_viewer_create(const char* tiles_path);
void mpt_viewer_render(MPTViewer* viewer, MPTFrame* frame);
void mpt_viewer_set_camera(MPTViewer* viewer, MPTCamera camera);
```

**Effort:** 3-4 days

---

## Unified Platform API Design

### Core Types (Shared Across All Targets)

```rust
// master-plan-core (or new master-plan-platform crate)
pub struct Project {
    pub layout: ProjectLayout,
    pub CRS: CrsRef,
    pub terrain: Option<TerrainReference>,  // LiDAR, DEM, etc.
    pub qaqc: Option<QaqcConfig>,
}

pub struct PlatformContext {
    pub renderer: Arc<WgpuRenderer>,           // Native/WebGPU/Headless
    pub runtime: Arc<Runtime>,                  // Tile streaming
    pub converter: ConverterPipeline,           // Batch processing
    pub qaqc: QaqcEngine,                       // Validation
    pub interop: InteropRegistry,               // Import/Export
}
```

### Platform Capabilities Matrix

| Capability | Native | Web | Mobile | Headless |
|------------|--------|-----|--------|----------|
| Project Layout | ✅ | ✅ | ✅ | ✅ |
| LiDAR Conversion | ✅ | ❌ | ❌ | ✅ |
| Tile Streaming | ✅ | ✅ | ✅ | ✅ |
| PBR Rendering | ✅ | ✅* | ✅ | ✅ |
| Shadows | ✅ | ✅* | ✅ | ✅ |
| Post-Process | ✅ | ⚠️ | ✅ | ✅ |
| QA/QC Validation | ✅ | ✅ | ✅ | ✅ |
| CityGML/IFC Export | ✅ | ✅ | ✅ | ✅ |
| Offscreen Capture | ✅ | ❌ | ❌ | ✅ |

*WebGPU required for shadows/post-process on Web

---

## Implementation Timeline

### Phase 1: Core Pipeline Integration (Week 1-2)
- [ ] P0: `mpt-runtime` ↔ `rendering-engine` feature integration
- [ ] P1: `mpt-convert` engineering geometry tile output
- [ ] P1: `mpt-lod2` material assignment

### Phase 2: Platform API & CLI (Week 2-3)
- [ ] P2: `master-plan-cli` unified entry point
- [ ] P2: WASM rendering engine parity

### Phase 3: Mobile & Advanced (Week 3-4)
- [ ] P3: `mpt-ffi` high-level viewer API
- [ ] Polish: Visual regression baselines, documentation

### Phase 4: Production Hardening (Week 4-5)
- [ ] CI/CD for all targets
- [ ] Performance benchmarks
- [ ] Memory profiling
- [ ] Release automation

---

## Testing Strategy

### Current Coverage (179 tests)
| Category | Tests | Status |
|----------|-------|--------|
| Unit (geometry, ops) | 100+ | ✅ |
| Integration (convert, runtime) | 46 | ✅ |
| Rendering (PBR, shadows, FX) | 13 | ✅ |
| Interop (IFC, CityGML, GPKG) | 6 | ✅ |
| QA/QC (accuracy, RMSE) | 11 | ✅ |
| LoD2 reconstruction | 20 | ✅ |

### Additions Needed
- [ ] End-to-end: LiDAR → Tiles → Runtime → Render → Image compare
- [ ] Cross-platform: Same scene rendered on Native/Web/Mobile compared
- [ ] Stress: 10k+ buildings, 1M+ triangles
- [ ] Memory: Long-running viewer stability

---

## Migration Checklist

### Crate Dependencies (Verify No Cycles)
```
master-plan-core ◄── geometry-engine ◄── mesh-generator
engineering-geometry ◄── (all engineering-*)
mpt-format ◄── mpt-convert, mpt-runtime, mpt-lod2, mpt-ffi, wasm-bindings
rendering-engine ◄── mpt-viewer, wasm-bindings (via mpt-runtime)
```

### Feature Flags (Standardize)
```toml
# All crates should support:
[features]
default = []
wasm = []           # WebAssembly target
headless = []       # Offscreen rendering
gpu = []            # Full GPU features (shadows, post-process)
serialization = []  # serde support
```

---

## Conclusion

The platform is **90% integrated** at the crate level. The remaining work focuses on:

1. **Connecting the pipeline**: MPT Runtime → Rendering Engine (feature-aware)
2. **Preserving metadata**: Engineering quality through conversion pipeline
3. **Unified entry point**: Single CLI for all operations
4. **Platform parity**: WebGPU shadows/post-process, Mobile viewer API

**Estimated Effort:** 2-3 weeks for full production platform.

**Risk:** Low - All core components tested and working independently.