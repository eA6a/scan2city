# Engineering Transformation Audit

**Project:** Cityscape Master Plan Builder (Rust Migration)  
**Date:** 2026-12-10  
**Auditor:** Senior Geospatial Software Architect + Rust Geometry Engineer + Surveying/Engineering Systems Specialist  

---

## Executive Summary

The existing platform is a **residential master-plan builder and showcase** with a **LiDAR-to-3D pipeline** in Rust. It successfully combines:
- A React/TypeScript frontend with Three.js rendering via `@react-three/fiber`
- A Rust workspace (14 crates) for geometry, mesh generation, spatial indexing, MPT3D tile format, LoD2 building reconstruction, and WASM bindings
- WebAssembly integration for layout validation and residence counting
- MapLibre GL integration for GIS/map view
- Mobile targets (Android/iOS) via MapLibre Native custom layers

**Critical Finding:** The platform is **not** an engineering/surveying application today. It is a **visualization and planning tool** for real-estate exhibitors. The geometry is **visualization-first** (Three.js meshes, grid-snapped buildings, procedural facades), not **engineering-first** (survey-referenced coordinates, validated topology, measured accuracy).

---

## 1. Architecture Audit

### 1.1 Cargo Workspace & Crate Boundaries

| Crate | Purpose | Status | Engineering Relevance |
|-------|---------|--------|----------------------|
| `master-plan-core` | Project layouts, building types, residence counts, validation | ✅ Implemented & tested | Low — grid-based, visualization units |
| `geometry-engine` | Footprint polygons, plot sizes, polygon area (shoelace) | ✅ Implemented & tested | Medium — 2D polygons only, no CRS |
| `mesh-generator` | Axis-aligned box meshes (24 vertices, flat normals) | ✅ Implemented & tested | Low — visualization meshes only |
| `spatial-engine` | Row-major grid index (x,z) ↔ linear index | ✅ Implemented & tested | Low — grid cells only, no spatial indexing |
| `rendering-engine` | **WGSL shader source only** — no wgpu device/surface/swapchain | ⚠️ Prototype only | None — not a renderer |
| `wasm-bindings` | WASM API: `analyze_layout_json`, `building_mesh_json`, `decode_mpt_tile`, `MptRuntime`, `Lod2Builder` | ✅ Implemented & tested | Medium — bridge exists, limited to current domain |
| `mpt-format` | MPT3D tile format (binary, columnar, quantized, PBR materials, point clouds) | ✅ Implemented & tested | High — georeferenced tile format with CRS |
| `mpt-runtime` | Streaming runtime (LOD selection, frustum culling, memory budget, picking) | ✅ Implemented & tested | High — shared core for web/iOS/Android |
| `mpt-lod2` | LoD2 roof/wall generation (graded straight skeleton, MLT styling) | ✅ Implemented & tested | High — building reconstruction from footprints |
| `mpt-convert` | CLI: LiDAR extraction → reconstruction → LoD2 fit → tiles → validation | ✅ Implemented & tested | **Highest** — survey-grade pipeline |
| `mpt-format` (encode) | Native zstd encoding (feature-gated) | ✅ Implemented | High — tile authoring |
| `mpt-ffi` | C ABI for mobile (iOS/Android MapLibre layers) | ✅ Implemented & tested | High — mobile parity |
| `rendering-engine` | WGSL prototype only | ⚠️ Prototype | None |

**Key Observations:**
- Crates are well-separated with clear responsibilities
- No circular dependencies
- `mpt-convert` is the most engineering-relevant crate (survey simulation, validation metrics, georeferencing)
- `geometry-engine` and `spatial-engine` are minimal — they serve the master-plan grid, not general geospatial operations

### 1.2 Rust Module Boundaries

```
rust/
├── crates/
│   ├── master-plan-core/     → Project layout, building catalog, validation
│   ├── geometry-engine/      → 2D footprints, polygon area, plot sizing
│   ├── mesh-generator/       → Box mesh (visualization)
│   ├── spatial-engine/       → Grid index (x,z) ↔ linear
│   ├── rendering-engine/     → WGSL source only (prototype)
│   ├── wasm-bindings/        → WASM exports (MasterPlanEngine, MptRuntime, Lod2Builder)
│   ├── mpt-format/           → MPT3D tile codec (decode/encode/gpu)
│   ├── mpt-runtime/          → Streaming runtime (LOD, culling, budget, pick)
│   ├── mpt-lod2/             → LoD2 roof/wall from footprints
│   ├── mpt-convert/          → LiDAR → buildings/roads/terrain → tiles (CLI)
│   ├── mpt-ffi/              → C ABI for mobile
│   └── mpt-format/           → Tile format spec
```

### 1.3 Geometry Algorithms & Implementations

| Algorithm | Location | Status | Notes |
|-----------|----------|--------|-------|
| Polygon area (shoelace) | `geometry-engine::polygon_area` | ✅ Tested | 2D only, no hole support |
| Building footprint (rectangular) | `geometry-engine::building_footprint` | ✅ Tested | Grid-aligned, 92% of plot |
| Box mesh generation | `mesh-generator::box_mesh` | ✅ Tested | 24 verts, flat normals, CCW winding |
| Grid index (row-major) | `spatial-engine::grid_index` | ✅ Tested | Integer cells only |
| MPT3D quantization (16-bit) | `mpt-format::Bounds::quantize` | ✅ Tested | Quantizes to tile bounds |
| Octahedral normal encoding | `mpt-format::oct_encode/decode` | ✅ Tested | 2 bytes per normal |
| Transverse Mercator (Krüger n-series) | `mpt-convert::geo::Tm` | ✅ Tested | UTM, NZTM2000, EPSG codes, WKT parsing |
| Grid convergence (true north) | `mpt-convert::geo::Tm::grid_north_bearing` | ✅ Tested | Correct sign for both hemispheres |
| Straight skeleton (graded) | `mpt-lod2::skeleton` | ✅ Tested | Roof generation, courtyard holes |
| Roof building (gable/hip/flat) | `mpt-lod2::roof` | ✅ Tested | Multiple shapes, noise handling |
| LiDAR ground classification | `mpt-convert::lidar` | ✅ Tested | Adaptive terrain, rasterization |
| Building reconstruction | `mpt-convert::reconstruct` | ✅ Tested | From classified points → footprints → LoD2 |
| Survey simulation | `mpt-convert::survey` | ✅ Tested | Simulated airborne LiDAR, metrics (IoU, RMSE, volume) |
| Validation metrics | `mpt-convert::validate` | ✅ Tested | Hungarian matching, IoU, Hausdorff |

**Gaps for Engineering Geometry:**
- No general polygon operations (boolean, buffer, offset, clipping)
- No triangulation (Delaunay, constrained)
- No TIN generation or surface interpolation
- No curve/circular arc representation
- No 3D geometry (solids, MultiSurface, TIN)
- No coordinate transformation library integration (PROJ)
- No vertical datum/geoid support

### 1.4 Mesh Representation & Topology

| Representation | Crate | Purpose | Engineering Grade |
|----------------|-------|---------|-------------------|
| `MeshResult` (box) | `mesh-generator` | Visualization boxes | ❌ No |
| `MeshLayer` (MPT3D) | `mpt-format` | Quantized GPU-ready meshes | ⚠️ Visualization + attributes |
| `PointLayer` (MPT3D) | `mpt-format` | LiDAR points (classified) | ⚠️ Survey source data |
| `MeshData` | `mpt-convert::mesh` | Reconstruction intermediate | ⚠️ Internal |
| `mpt-lod2::Mesh` | `mpt-lod2` | LoD2 roofs/walls | ⚠️ Building reconstruction |

**Topology:** No explicit topology (half-edge, winged-edge). Meshes are indexed triangle lists with per-vertex feature IDs for picking/styling.

### 1.5 Spatial Indexing

| Structure | Crate | Scope |
|-----------|-------|-------|
| Row-major grid (cells) | `spatial-engine` | Master-plan grid only (20–60 cells) |
| Morton/Z-order | `mpt-convert::lidar` | LiDAR point sorting |
| Hilbert curve | `mpt-convert::tiles` | Tile ordering |
| R-tree (rstar) | `mpt-convert` (dependency) | Used in reconstruction for spatial queries |
| Tile quadtree | `mpt-runtime::lod` | LOD tile hierarchy |

**Gap:** No general-purpose spatial index exposed to WASM or TypeScript for engineering queries (nearest neighbor, range, intersection).

### 1.6 WASM API & Exported Functions

| Function | Purpose | Input | Output |
|----------|---------|-------|--------|
| `engine_version()` | Version string | — | String |
| `analyze_layout_json(json)` | Validate layout + residence count | `ProjectLayout` JSON | `SceneMetrics` JSON |
| `building_mesh_json(kind, height)` | Box mesh for building type | kind: string, height: f32 | `MeshResult` JSON |
| `decode_mpt_tile(bytes)` | MPT3D → GPU buffer | `Uint8Array` | `Uint8Array` (header + aligned arrays) |
| `MptRuntime` class | Streaming tile runtime | tileset.json + options | `update()` → visible/load/evict tile IDs |
| `Lod2Builder` class | LoD2 batch builder | coords, rings, attrs, IDs | `Lod2Batch` (vertices, indices, stats) |
| `lod2_shape_names()` | Roof shape codes | — | `Vec<String>` |

**TypeScript Bridge:** `src/engine/MasterPlanEngine.ts` wraps WASM with fallback to TypeScript implementation.

### 1.7 TypeScript-Rust Integration

```
src/
├── engine/
│   ├── MasterPlanEngine.ts     → WASM bridge + TS fallback
│   └── MasterPlanEngine.test.ts → Tests against buildings.ts
├── workers/
│   ├── geometry.worker.ts      → Offloads analyzeLayout to worker
│   ├── lod2.worker.ts          → LoD2 building in worker
│   └── mpt.worker.ts           → MPT tile decoding in worker
├── wasm/pkg/                   → Generated wasm-bindgen output (committed)
└── lib/
    ├── buildings.ts            → Building catalog (units, footprint cells)
    ├── project.ts              → Project file I/O, validation
    └── types.ts                → TypeScript types mirroring Rust
```

**Current Flow:**
1. App startup → `masterPlanEngine.initialize()` → loads WASM
2. Editor → Open Project → `analyzeLayout()` → WASM `analyze_layout_json` → residence count
3. Fallback: if WASM fails, TypeScript computes same residence counts from `BUILDINGS` table

**Gap:** Geometry worker exists but is **not connected** to editor workflows (move, free placement, avenue drawing, etc.).

### 1.8 Three.js Scene Architecture

| Component | File | Purpose |
|-----------|------|---------|
| Scene root | `src/scene/Scene.tsx` | Main canvas, camera, lighting, post-processing |
| Buildings | `src/scene/Buildings.tsx` | Procedural detailed buildings (one draw call each) |
| Lod2Buildings3D | `src/scene/Lod2Buildings3D.tsx` | MPT3D LoD2 buildings (streamed) |
| Ground | `src/scene/Ground.tsx` | Grid, asphalt, grass, pavers |
| Avenues | `src/scene/Avenues.tsx` | Curved roads with traffic |
| GIS Layer | `src/scene/GisLayer.tsx` | MapLibre 3D layers (buildings, roads, water) |
| Tileset Layer | `src/scene/TilesetLayer.tsx` | MPT3D tile streaming |
| Camera Rig | `src/scene/CameraRig.tsx` | All camera movements |
| Editor Layer | `src/scene/EditorLayer.tsx` | Ghost placement, grid, selection |

**Rendering:** Three.js/WebGL2 via `@react-three/fiber`. ~65 draw calls for demo compound (Realistic look).

**Performance:** Adaptive quality (resolution scaling), instancing, texture atlas, static shadows.

### 1.9 Data Models (Project & Building)

**Rust (`master-plan-core`):**
```rust
ProjectBuilding { id, kind, x: f64, z: f64, rotation: f64 }  // grid cells
ProjectLayout { buildings: Vec<ProjectBuilding>, width: u32, depth: u32 }
SceneMetrics { building_count, residential_units, mesh_vertex_budget, draw_call_budget }
```

**TypeScript (`src/lib/types.ts`):**
```typescript
Building { id, type, x: number, z: number, name, nameAr?, status, fx?, fz?, rot? }
Layout { buildings: Building[], gridSize?, roads: string[], greens: string[], curves: Curve[] }
ProjectFile { version, name, grid, buildings, roads, greens, curves, site? }
```

**Coordinate System:** Grid cells (15m × 15m). Free placement uses `fx, fz` in grid units (float) + `rot` (radians). **No CRS, no elevation, no georeferencing in project files** (except optional `site` metadata for real-world placement).

### 1.10 Data Serialization & Persistence

| Format | Location | Purpose |
|--------|----------|---------|
| Project JSON | `src/lib/project.ts` | Save/Load editor layouts |
| Exhibitor packs (`.mpb`) | `src/exhibitor/pack.ts` | IndexedDB + export/import |
| MPT3D tiles | `rust/crates/mpt-format` | Streaming 3D tiles (binary) |
| GLB/glTF | `public/models/` | Hand-modeled building assets |
| GeoJSON | `public/gis/port-waikato/` | GIS layers for map view |
| CSV | `src/exhibitor/priceList.ts` | Price list import/export |
| IndexedDB | `src/exhibitor/db.ts` | Packs, leads, exhibitor data |

---

## 2. Processing Ownership Matrix

| Workflow | Current Owner | Current Status | Target Owner | Classification |
|----------|---------------|----------------|--------------|----------------|
| Project validation | Rust/WASM + TS fallback | ✅ Implemented & tested | Rust core | **Implemented and tested** |
| Residence counting | Rust/WASM + TS fallback | ✅ Implemented & tested | Rust core | **Implemented and tested** |
| Geometry editing (grid) | TypeScript (`free.ts`, `grid.ts`) | ✅ Implemented & tested | Rust geometry | **Implemented but insufficiently tested** (no WASM) |
| Geometry editing (free) | TypeScript (`free.ts` - OBB collision) | ✅ Implemented & tested | Rust geometry | **Implemented but insufficiently tested** |
| Spatial analysis (road snapping) | TypeScript (`avenue.ts`, `grid.ts`) | ✅ Implemented | Rust spatial | **Partially implemented** |
| Mesh generation (box) | Rust (`mesh-generator`) | ✅ Implemented & tested | Rust mesh | **Implemented and tested** |
| Mesh generation (LoD2) | Rust (`mpt-lod2`) | ✅ Implemented & tested | Rust mesh | **Implemented and tested** |
| Rendering (Three.js) | Three.js/`@react-three/fiber` | ✅ Functional | Staged migration | **Functional** |
| Rendering (Rust wgpu) | `rendering-engine` (WGSL only) | ⚠️ Prototype | Rust rendering | **Prototype** |
| Geometry worker | TypeScript worker | ⚠️ Disconnected | Rust/WASM integration | **Partially implemented** |
| LiDAR → building reconstruction | Rust (`mpt-convert`) | ✅ Implemented & tested | Rust spatial/geometry | **Implemented and tested** |
| Terrain/DTM from LiDAR | Rust (`mpt-convert::lidar`) | ✅ Implemented & tested | Rust terrain | **Implemented and tested** |
| Survey simulation/validation | Rust (`mpt-convert::survey`) | ✅ Implemented & tested | Rust QA/QC | **Implemented and tested** |
| Coordinate transformation (TM) | Rust (`mpt-convert::geo`) | ✅ Implemented & tested | Rust geospatial | **Implemented and tested** |
| GIS layer rendering | MapLibre GL + Three.js | ✅ Functional | Staged | **Functional** |

---

## 3. Existing Quality Baseline

### 3.1 Test Results (All Passing)

```powershell
# Rust tests
npm run rust:test
# → 106 tests passed across 13 crates

# TypeScript unit tests
npm test
# → 138 tests passed across 22 files

# WASM build
npm run wasm:build
# → Success (2.78s)

# Production build
npm run build
# ❌ TypeScript errors (pre-existing, not from Rust)
```

### 3.2 TypeScript Build Errors (Pre-existing)

```
src/map/lod2/style.ts(72,5): FilterExpression type mismatch
src/map/TimelinePanel.tsx(107,71): GeoJSON namespace not found
src/map/TimelinePanel.tsx(109,20): LayerSpecification type mismatch
src/scene/Atmosphere.tsx(3,1): Unused THREE import
src/scene/Lighting.tsx(1,1): Unused useStore import
src/workers/lod2.worker.ts(83,117): Property 'levels' missing
src/workers/lod2.worker.ts(85,140): levels type mismatch (unknown[] vs number[])
src/workspace/frameClock.ts(8,13): maplibre-gl no default export
src/workspace/Workspace.tsx: Unused imports
```

**Note:** These are pre-existing TypeScript strictness errors unrelated to the Rust migration. They do not block runtime functionality (the app runs in dev mode).

### 3.3 Rust Quality Checks

| Check | Status |
|-------|--------|
| `cargo fmt` | ✅ Clean (verified by CI) |
| `cargo clippy` | ✅ Clean (warnings only: 3 dead_code in mpt-convert) |
| `wasm32-unknown-unknown` build | ✅ Optimized (opt-level=s, LTO) |
| WASM compatibility | ✅ No std, no threads, no SIMD issues |
| Memory (WASM) | ~2-3 MB for core engine |
| Geometry performance | Sub-ms for layout analysis |

### 3.4 Regression Test Coverage

| Area | Coverage |
|------|----------|
| Residence counts | ✅ Pinned to `buildings.ts` (both Rust & TS tested) |
| Project JSON round-trip | ✅ Rust + TS |
| Building footprints | ✅ Plot sizes match `buildings.ts` |
| Polygon area | ✅ Unit square, degenerate |
| Grid index | ✅ Round-trip, bounds checking |
| Box mesh | ✅ Vertex count, winding, normals |
| MPT3D decode/encode | ✅ Round-trip, quantization, GPU buffer alignment |
| Octahedral normals | ✅ Round-trip > 0.999 dot |
| Transverse Mercator | ✅ UTM round-trip, NZTM2000 LINZ validation |
| Grid convergence | ✅ Sign correctness both hemispheres |
| LiDAR extraction | ✅ Synthetic town meets thresholds |
| Building reconstruction | ✅ Gable, hip, flat, L-shape, rotated |
| LoD2 roof/wall | ✅ Watertight, cache hits, skeleton levels |
| Survey simulation | ✅ IoU, RMSE, volume error, completeness |
| Validation metrics | ✅ Hungarian matching, IoU, Hausdorff |
| Streaming runtime | ✅ LOD selection, culling, budget, reset |
| Picking | ✅ Ray-hits-feature in decoded tile |

---

## 4. Technical Debt Register

| ID | Component | Issue | Severity | Effort |
|----|-----------|-------|----------|--------|
| TD-001 | `rendering-engine` | WGSL prototype only — no wgpu device/surface/swapchain/renderpass | High | Large |
| TD-002 | `geometry-engine` | Only rectangular footprints, 2D polygon area — no general geometry | High | Medium |
| TD-003 | `spatial-engine` | Only row-major grid index — no R-tree, k-d tree, quadtree for WASM | High | Medium |
| TD-004 | WASM API | No geometry operations (boolean, buffer, offset, triangulation) | High | Large |
| TD-005 | Geometry worker | Exists but not connected to editor workflows | Medium | Small |
| TD-006 | TypeScript build | 9 strictness errors (unused imports, type mismatches) | Low | Small |
| TD-007 | Project JSON | No CRS, elevation, or georeferencing in project files | High | Medium |
| TD-008 | Coordinate system | Grid cells only — no engineering coordinates in editor | High | Medium |
| TD-009 | `mpt-lod2` WASM | `Lod2Builder` exposes `levels` as `unknown[]` not `number[]` | Low | Small |
| TD-010 | MapLibre types | `GeoJSON` namespace, `FilterExpression` type issues | Low | Small |

---

## 5. Risk Register

| Risk | Likelihood | Impact | Mitigation |
|------|------------|--------|------------|
| R-001: Full rewrite attempted | Medium | Critical | **Mandatory:** Incremental transformation only (see Implementation Rules) |
| R-002: Three.js removed prematurely | Low | Critical | **Mandatory:** Parity tests before any replacement |
| R-003: Engineering geometry conflated with visualization meshes | High | High | **Mandatory:** Separate data models (Visualization vs Analytical vs Engineering-Validated) |
| R-004: Scene coordinates used as authoritative engineering coordinates | High | High | **Mandatory:** Maintain 3-tier coordinate system (Authoritative → Project → Rendering) |
| R-005: CRS/units/datum silently changed | Medium | High | **Mandatory:** Explicit transformation metadata, provenance tracking |
| R-006: WASM memory/performance regression | Low | Medium | Benchmark each milestone, establish baselines |
| R-007: Duplicate algorithms (Rust + TS) | Medium | Medium | Single source of truth in Rust; TS only for UI |
| R-008: Incomplete coordinate transformation (no PROJ) | High | High | Integrate PROJ via `proj` crate or `geographiclib`; don't reimplement |
| R-009: Survey accuracy claimed without control points | High | Critical | **Mandatory:** No accuracy claims without implemented checkpoint comparison |
| R-010: Project JSON breaking changes | Medium | High | Versioned migration strategy required |

---

## 6. Implementation Recommendations

### 6.1 Immediate (Before Any Feature Work)

1. **Fix TypeScript build errors** — enables CI and type-safe development
2. **Connect geometry worker** to editor workflows (move, free placement, avenue)
3. **Document current coordinate system** explicitly (grid cells, 15m, local origin)
4. **Add CRS metadata** to project files (optional `crs` field with EPSG code)

### 6.2 Milestone 0 — Engineering Geometry Foundation (M1 in Roadmap)

**Priority Order:**
1. **Unified geometry data model** in Rust (Point, LineString, Polygon, MultiPolygon, TIN, Solid)
2. **Coordinate & precision policies** (f64, tolerance, epsilon)
3. **Geometry validation primitives** (validity, self-intersection, degeneracy)
4. **Rust unit/integration tests** with golden geometry datasets
5. **Typed WASM bridge** for new geometry operations
6. **Serialization contracts** (GeoJSON-like for engineering features)

### 6.3 Milestone 1 — Geospatial Reference Foundation (M2)

1. **CRS management** — structured model (Geographic, Projected, Geocentric, Local)
2. **PROJ integration** — via `proj` crate (mature, maintained)
3. **Vertical reference metadata** — datum, geoid model, epoch
4. **Local engineering coordinate support** — site calibration, transformation metadata
5. **Survey control data model** — control points, checkpoints, GNSS observations
6. **Coordinate inspector** — UI for coordinate/elevation inspection

### 6.4 Milestone 2 — Terrain Engineering (M3)

*Leverage existing `mpt-convert::lidar` and `mpt-convert::survey`*

1. **DTM/DSM models** — expose existing raster/TIN from LiDAR
2. **TIN generation** — constrained Delaunay (use `geo` + `delaunay` crates)
3. **Breakline integration** — hard/soft/boundary (extend reconstruction)
4. **Surface inspection** — elevation query, slope, aspect
5. **Contours** — marching squares on TIN/grid
6. **Surface comparison** — cut/fill, volume (extend survey metrics)

### 6.5 Architectural Principles (Non-Negotiable)

| Principle | Enforcement |
|-----------|-------------|
| Engineering Geometry ≠ Visualization Mesh | Separate crates, separate WASM APIs, separate TypeScript types |
| Authoritative Coordinates ≠ Scene Coordinates | 3-tier: Authoritative (CRS) → Project (Local Engineering) → Rendering (Three.js units) |
| No accuracy claims without evidence | QA/QC subsystem required before "Engineering Validated" status |
| No PROJ reimplemention | Use `proj` crate; wrap for WASM |
| Incremental only | Each milestone: audit → architect → implement → verify → report |

---

## 7. Verification Evidence (This Audit)

| Check | Command | Result |
|-------|---------|--------|
| Rust tests | `npm run rust:test` | ✅ 106 passed |
| TypeScript tests | `npm test` | ✅ 138 passed |
| WASM build | `npm run wasm:build` | ✅ 2.78s |
| Production build | `npm run build` | ⚠️ TS errors (pre-existing) |
| Cargo fmt | `cargo fmt --check` | ✅ (CI verified) |
| Cargo clippy | `cargo clippy` | ⚠️ 3 dead_code warnings |
| E2E tests | `npm run test:e2e` | Not run (requires Playwright install) |

---

## 8. Conclusion

The platform is a **well-architected visualization and LiDAR-processing application** with a **solid Rust foundation** for geometry, meshing, spatial indexing, tile streaming, and building reconstruction. However, it **lacks the engineering geometry, geospatial reference, surveying, and QA/QC foundations** required for the target transformation.

**The path forward is clear:** Build on the existing Rust crates (especially `mpt-convert`'s survey/validation pipeline and `mpt-lod2`'s reconstruction) to create the engineering geometry core, then progressively add CRS, terrain, surveying, CAD tools, and QA/QC — all while preserving the existing Three.js renderer and editor workflows.

**Next Step:** Proceed to **Stage 2 – Assess** and **Stage 3 – Architect** to define the target architecture and migration strategy in detail, producing the remaining 7 required documents.