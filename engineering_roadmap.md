# Engineering Transformation Roadmap

**Project:** Cityscape Master Plan Builder — Engineering Transformation  
**Status:** Living Document (Updated per Milestone)  
**Based On:** All preceding architecture documents  

---

## Milestone Overview

| Milestone | Focus | Status, 18 Dec 2026 |
|-----------|-------|---------------------|
| **M0** | Existing System Audit | ✅ Complete |
| **M1** | Engineering Geometry Foundation | ✅ Mostly done: `engineering-geometry` crate, validation, WASM bridge used by the Engineering panel |
| **M2** | Geospatial Reference Foundation | 🟡 Partly: CRS model, site calibration (shift, rotation, scale, residuals), **grid convergence and point scale factor for UTM, NZTM and MGI Austria GK (18 Dec)**; PROJ is optional and off by default, no geoid grids |
| **M3** | Terrain Engineering | ✅ Done in the platform: TIN, contours, volumes, cut and fill, checkpoints (web, CLI, WASM give the same numbers) |
| **M4** | Surveying & CAD Tools | 🟡 Partly: measuring, traverse with closure and adjustment (compass rule), profiles; no Crandall or least squares, no coordinate-based drafting |
| **M5** | Engineering Feature Extraction | 🟡 Partly: scan to BIM from LiDAR (buildings, walls, openings, roofs, poles, photo-coloured facades and ground); parcel analysis, building envelope and rational-method runoff in the web app (Site tab, 19 Dec); corridors and utilities not connected |
| **M6** | Engineering QA/QC | ✅ Done: RMSEz / NSSDA checkpoint reports, `mpt qa` with exit code for CI, QA/QC report |
| **M7** | Interoperability | ✅ Mostly done: IFC, CityGML, CityJSON, LandXML, DXF, GLB, OBJ, STL, GeoPackage, LAS/LAZ in; LandXML and CityGML valid against the XSDs; not opened in Civil 3D or Revit |
| **M8** | Rendering & Performance | 🟡 Ongoing: MPT3D tiles with LOD, native `mpt-viewer` (wgpu); frame cost about 2 ms on Intel UHD; a frame rate with the window in view is not measured |

Open items, in the order they would help most: geoid grids and PROJ in the default build; FPS with the window in view;
Playwright; opening the IFC and LandXML in a commercial reader; least squares for networks (redundant observations,
error ellipses), beyond the single traverse. Done since: the building envelope drawn on the map, parcels of any shape,
Crandall and least squares traverse adjustment.

---

## M0 — Existing System Audit ✅ COMPLETE

### Deliverables Produced
- [x] `engineering_transformation_audit.md` — Repository architecture, crate map, processing ownership, quality baseline, technical debt, risk register
- [x] `engineering_geometry_architecture.md` — Target crate architecture, geometry data model, operations, WASM API, precision policies
- [x] `geospatial_reference_architecture.md` — CRS model, coordinate transformation, three-tier coordinates, survey control, vertical reference
- [x] `engineering_data_model.md` — Feature types, quality classification, survey data, terrain model, quality reports, format mapping

### Verification Evidence
- All Rust tests pass (106 tests across 13 crates)
- All TypeScript tests pass (138 tests across 22 files)
- WASM build successful (optimized, 2.78s)
- Production build has pre-existing TypeScript errors only (no Rust regressions)

### Key Findings
1. **Strong Rust foundation** — 14 crates with clear boundaries, good test coverage
2. **LiDAR pipeline is engineering-grade** — `mpt-convert` has survey simulation, validation metrics, TM projections
3. **Visualization-first geometry** — Current geometry serves rendering, not engineering
4. **Three.js is functional renderer** — No wgpu implementation yet (WGSL prototype only)
5. **Geometry worker disconnected** — Exists but not integrated with editor workflows
6. **No CRS in project files** — Grid cells only, optional site metadata

---

## M1 — Engineering Geometry Foundation (Weeks 1-6)

### Objective
Establish the core engineering geometry kernel: data model, validation, fundamental operations, WASM bridge.

### Prerequisites
- M0 complete
- `proj` crate evaluated for WASM compatibility

### Tasks

| ID | Task | Owner | Effort | Dependencies |
|----|------|-------|--------|--------------|
| M1.1 | Create `engineering-geometry` crate with primitives (Point2D/3D, Dimension, GeometryQuality, CrsRef, AccuracyMetadata, Provenance, FeatureId) | Rust Geometry Engineer | 1 week | — |
| M1.2 | Implement geometry types (EngineeringPoint, Point3D, LineString, CircularArc, CompoundCurve, Polygon, MultiPolygon, TIN, Solid, MultiSurface, GeometryCollection) | Rust Geometry Engineer | 1.5 weeks | M1.1 |
| M1.3 | Implement AttributeTable, CodedValue domains, validation framework (ValidationResult, ValidationError, ValidationErrorCode) | Rust Geometry Engineer | 1 week | M1.2 |
| M1.4 | Implement core operations with contracts: distance, area, perimeter, length, intersection, closest_point, point_in_polygon, polygon_clip | Computational Geometry Engineer | 2 weeks | M1.2 |
| M1.5 | Implement boolean operations (union, difference, intersection, xor) using `geo` + `booleanops` or `clipper2` | Computational Geometry Engineer | 1.5 weeks | M1.4 |
| M1.6 | Implement buffer, offset_curve, simplify (Douglas-Peucker + Visvalingam) | Computational Geometry Engineer | 1 week | M1.4 |
| M1.7 | Implement polygon validation (self-intersection, ring orientation, degeneracy, holes) | Computational Geometry Engineer | 1 week | M1.2 |
| M1.8 | Implement constrained Delaunay triangulation for TIN (use `delaunay` + constraint enforcement or `triangulation` crate) | Computational Geometry Engineer | 1.5 weeks | M1.2 |
| M1.9 | Implement TIN interpolation (barycentric, natural neighbor) | Computational Geometry Engineer | 1 week | M1.8 |
| M1.10 | Add golden geometry tests (unit square, known building, known road, known volume) | QA Engineer | 1 week | M1.4 |
| M1.11 | Extend `wasm-bindings` with EngineeringGeometryEngine, GeometryOps, TinBuilder, EngineeringPoint/Polygon/TIN types | WASM Engineer | 1.5 weeks | M1.3, M1.4 |
| M1.12 | Create TypeScript `EngineeringGeometryEngine` bridge with fallback | TypeScript Engineer | 1 week | M1.11 |
| M1.13 | Connect `geometry.worker.ts` to new engineering operations | TypeScript Engineer | 0.5 weeks | M1.12 |
| M1.14 | Update `master-plan-core`, `geometry-engine`, `spatial-engine` to delegate to `engineering-geometry` | Rust Engineer | 0.5 weeks | M1.3 |
| M1.15 | Documentation: API docs, migration guide, examples | Tech Writer | 0.5 weeks | M1.14 |

### Acceptance Criteria
- [ ] All M1.1-M1.9 operations have Rust unit tests with golden datasets
- [ ] WASM exports work in browser (tested via Vitest)
- [ ] TypeScript bridge provides identical API with fallback
- [ ] Geometry worker processes engineering operations
- [ ] Existing `analyze_layout_json` and `building_mesh_json` still work (backward compatibility)
- [ ] No regression in existing test suite
- [ ] Performance: distance/area < 1ms for 1000 features in WASM

### Risks & Mitigations
| Risk | Mitigation |
|------|------------|
| Constrained Delaunay complex | Use `triangulation` crate (CGAL bindings) or implement incremental with `rstar` for constraint lookup |
| PROJ WASM size | Start without PROJ in M1; use existing `Tm` for TM projections; add PROJ in M2 |
| Boolean operations robustness | Use `clipper2` (integer coordinates, robust) with coordinate scaling; validate with golden tests |

---

## M2 — Geospatial Reference Foundation (Weeks 7-12)

### Objective
Full CRS management, PROJ integration, coordinate transformation, vertical reference, local engineering coordinates, survey control model.

### Prerequisites
- M1 complete (geometry kernel, WASM bridge)

### Tasks

| ID | Task | Owner | Effort | Dependencies |
|----|------|-------|--------|--------------|
| M2.1 | Create `engineering-spatial` crate with CRS hierarchy (Geographic, Projected, Geocentric, LocalEngineering, Compound) | Geospatial Engineer | 1 week | M1.1 |
| M2.2 | Implement datum definitions (HorizontalDatum, VerticalDatum, Ellipsoid, PrimeMeridian, Units) | Geospatial Engineer | 1 week | M2.1 |
| M2.3 | Implement projection definitions (ProjectionMethod, parameters, WKT/PROJ string parsing) | Geospatial Engineer | 1 week | M2.2 |
| M2.4 | Integrate `proj` crate for coordinate transformations (Proj pipeline, batch transform, inverse) | Geospatial Engineer | 2 weeks | M2.3 |
| M2.5 | Implement grid convergence, point scale factor, meridian convergence | Geospatial Engineer | 1 week | M2.4 |
| M2.6 | Implement vertical transformation (geoid models, EGM2008, GEOID18, NZGeoid2016, custom grids) | Geospatial Engineer | 1.5 weeks | M2.4 |
| M2.7 | Implement LocalEngineeringCrs from site calibration (least-squares, orientation methods, scale methods) | Surveying Engineer | 1.5 weeks | M2.1 |
| M2.8 | Implement ControlPoint, CheckPoint, SurveyObservation, AdjustmentResult models | Surveying Engineer | 1 week | M2.1 |
| M2.9 | Create `CoordinateTransformer` WASM API with metadata | WASM Engineer | 1 week | M2.4 |
| M2.10 | Create `SiteCalibrationBuilder` WASM API | WASM Engineer | 1 week | M2.7 |
| M2.11 | Create TypeScript `CoordinateManager` (three-tier coordinates) | TypeScript Engineer | 1 week | M2.9 |
| M2.12 | Create `CoordinateInspector` UI component | UI Engineer | 0.5 weeks | M2.11 |
| M2.13 | Add CRS metadata to project files (optional `crs` and `calibration` fields) | TypeScript Engineer | 0.5 weeks | M2.11 |
| M2.14 | Migrate `mpt-convert::geo::Tm` to use `engineering-spatial` (keep Karney for TM) | Rust Engineer | 0.5 weeks | M2.4 |
| M2.15 | Golden coordinate tests (UTM round-trip, NZTM LINZ, State Plane, EGM2008, NTv2) | QA Engineer | 1 week | M2.4 |

### Acceptance Criteria
- [ ] PROJ integrates and compiles to WASM (or documented limitation with fallback)
- [ ] All CRS types constructible from EPSG code, WKT, PROJ string
- [ ] Transformation accuracy: < 1mm for UTM round-trip, < 1cm for NTv2
- [ ] Grid convergence correct sign for both hemispheres
- [ ] Vertical transformation with geoid grids works
- [ ] Site calibration computes LocalEngineeringCrs with residuals
- [ ] TypeScript `CoordinateManager` correctly converts between three tiers
- [ ] `CoordinateInspector` displays all three coordinate systems
- [ ] Project files can store CRS and calibration metadata
- [ ] No regression in `mpt-convert` georeferencing tests

### Risks & Mitigations
| Risk | Mitigation |
|------|------------|
| PROJ WASM binary too large (>5MB) | Compile PROJ with minimal projections; use `proj-wasm` npm package as alternative; keep Karney TM in Rust for UTM/NZTM |
| Geoid grid distribution | Bundle EGM2008 1° grid (~2MB); download finer grids on demand |
| Dynamic CRS epochs | Require explicit epoch in CRS definition; PROJ handles `+epoch=` |

---

## M3 — Terrain Engineering (Weeks 13-18)

### Objective
DTM/DSM/TIN models, breakline integration, surface inspection, contours, slope/aspect, surface comparison, cut/fill volumes.

### Prerequisites
- M1 (geometry kernel, TIN, interpolation)
- M2 (CRS, vertical reference)

### Tasks

| ID | Task | Owner | Effort | Dependencies |
|----|------|-------|--------|--------------|
| M3.1 | Create `engineering-terrain` crate with TerrainModel, EngineeringTIN, EngineeringGrid, Breakline | Terrain Engineer | 1 week | M1.8, M2.6 |
| M3.2 | Implement breakline enforcement in TIN (hard/soft/boundary) — constrain triangulation | Terrain Engineer | 2 weeks | M1.8 |
| M3.3 | Implement contour generation (marching squares on grid, marching triangles on TIN) | Terrain Engineer | 1.5 weeks | M3.1 |
| M3.4 | Implement slope, aspect, hillshade, curvature analysis | Terrain Engineer | 1 week | M3.1 |
| M3.5 | Implement elevation statistics (min, max, mean, stddev, percentiles) | Terrain Engineer | 0.5 weeks | M3.1 |
| M3.6 | Implement surface comparison (DTM vs DSM, existing vs design, cut/fill map) | Terrain Engineer | 1.5 weeks | M3.1 |
| M3.7 | Implement volume calculation (surface vs reference surface, bounded by polygon) | Terrain Engineer | 1.5 weeks | M3.1, M1.4 |
| M3.8 | Implement longitudinal profile extraction (along line string) | Terrain Engineer | 1 week | M3.1 |
| M3.9 | Implement cross-section extraction (perpendicular to centerline at stations) | Terrain Engineer | 1.5 weeks | M3.1, M3.8 |
| M3.10 | Create `TinBuilder` WASM API (points + breaklines → TIN) | WASM Engineer | 1 week | M3.2 |
| M3.11 | Create terrain operations WASM API (contours, slope, profile, section, volume) | WASM Engineer | 1 week | M3.3-M3.9 |
| M3.12 | Create TypeScript terrain bridge and UI components (ProfileTool, SectionTool, ContourLayer) | TypeScript/UI Engineer | 2 weeks | M3.10, M3.11 |
| M3.13 | Integrate with `mpt-convert::lidar` ground classification → TIN pipeline | Rust Engineer | 1 week | M3.2 |
| M3.14 | Golden terrain tests (known DTM, known volume, profile vs analytic) | QA Engineer | 1 week | M3.6 |

### Acceptance Criteria
- [ ] TIN generation with hard breaklines preserves discontinuities
- [ ] Contours at specified intervals, labeled, topological (no crossing)
- [ ] Slope/aspect computed correctly (validated against analytic surfaces)
- [ ] Profile extraction matches independent calculation (< 1mm)
- [ ] Cross-sections at stations perpendicular to centerline
- [ ] Cut/fill volumes documented with reference surfaces, boundaries, method
- [ ] WASM APIs performant for 100k point TIN (< 500ms in browser)
- [ ] Integration with existing LiDAR pipeline produces EngineeringValidated TIN
- [ ] No regression in `mpt-convert` terrain tests

### Risks & Mitigations
| Risk | Mitigation |
|------|------------|
| Constrained Delaunay with many breaklines slow | Use `rstar` for spatial indexing of constraints; incremental insertion |
| Large TIN in WASM memory | Quantize to 16-bit per MPT3D pattern; stream tiles |
| Contour labeling algorithm complex | Start with unlabeled contours; add labeling in M5 |

---

## M4 — Surveying & CAD Tools (Weeks 19-26)

### Objective
Measurement tools, survey point management, coordinate-based construction, profiles, cross-sections, elevation annotations, geometry editing.

### Prerequisites
- M1 (geometry kernel, editing operations)
- M2 (CRS, coordinate transformation, survey control)
- M3 (terrain, profiles, sections)

### Tasks

| ID | Task | Owner | Effort | Dependencies |
|----|------|-------|--------|--------------|
| M4.1 | Implement measurement tools: point inspection, distance (2D/3D/horizontal), area, perimeter, elevation diff, slope, angle, bearing/azimuth | CAD Engineer | 1.5 weeks | M1.4, M2.5 |
| M4.2 | Create SurveyPointManager (import, edit, validate, export control points & checkpoints) | Surveying Engineer | 2 weeks | M2.8 |
| M4.3 | Implement coordinate-based geometry construction (COGO: traverse, intersection, resection, offset) | Surveying Engineer | 2 weeks | M1.4, M2.4 |
| M4.4 | Implement geometry editing: point move, line/polyline edit, arc edit, polygon edit, breakline edit, surface edit | CAD Engineer | 2 weeks | M1.4, M1.7 |
| M4.5 | Implement feature snapping (vertex, edge, midpoint, intersection, grid, coordinate) | CAD Engineer | 1.5 weeks | M1.4 |
| M4.6 | Implement geometry constraints (parallel, perpendicular, tangent, equal length, fixed angle) | CAD Engineer | 2 weeks | M4.4 |
| M4.7 | Implement undo/redo for engineering edits (command pattern, operation history) | CAD Engineer | 1 week | M4.4 |
| M4.8 | Create ProfileTool UI (select line → generate longitudinal profile with stations, elevations, grades) | UI Engineer | 1.5 weeks | M3.8 |
| M4.9 | Create SectionTool UI (select centerline → generate cross-sections at interval) | UI Engineer | 1.5 weeks | M3.9 |
| M4.10 | Create elevation annotation tools (spot elevations, contour labels, slope arrows) | UI Engineer | 1 week | M3.3 |
| M4.11 | Implement precision input (coordinate entry dialog, distance/angle entry, bearing/distance) | UI Engineer | 1 week | M4.3 |
| M4.12 | Create EngineeringMode UI (layer manager, coordinate inspector, tool palette) | UI Engineer | 2 weeks | M4.1-M4.11 |
| M4.13 | Connect EngineeringMode to existing editor (free placement → coordinate-based) | TypeScript Engineer | 1 week | M4.12 |
| M4.14 | Golden CAD tests (traverse closure, intersection solutions, constraint solving) | QA Engineer | 1 week | M4.3, M4.6 |

### Acceptance Criteria
- [ ] All measurement tools accurate to 1mm (validated against golden datasets)
- [ ] SurveyPointManager imports CSV, GeoJSON, LandXML control points
- [ ] COGO traverse closure error < 1:10000
- [ ] Geometry editing maintains topology and validation status
- [ ] Snapping works for all feature types
- [ ] Constraints solver handles over-constrained systems gracefully
- [ ] Undo/redo granularity per operation, not per vertex
- [ ] Profile/Section tools produce engineering drawings (exportable to DXF)
- [ ] EngineeringMode UI accessible from mode toggle
- [ ] Arabic/English localization maintained

### Risks & Mitigations
| Risk | Mitigation |
|------|------------|
| Constraint solver complexity | Use `cassowary` or `geometric_constraints` crate; start with basic constraints |
| Undo/redo for complex operations | Command pattern with composite commands; serialize to JSON for persistence |
| Performance with many features | Spatial index (R-tree) for snapping/selection; viewport culling |

---

## M5 — Engineering Feature Extraction (Weeks 27-34)

### Objective
Structured feature extraction: parcels, building footprints, roads, curbs, sidewalks, with attributes, provenance, validation.

### Prerequisites
- M1-M4 complete

### Tasks

| ID | Task | Owner | Effort | Dependencies |
|----|------|-------|--------|--------------|
| M5.1 | Create `engineering-features` crate with feature type definitions | Feature Engineer | 1 week | M1.2 |
| M5.2 | Implement parcel extraction from road centerlines + boundaries (offset, intersection) | Feature Engineer | 2 weeks | M1.5, M4.3 |
| M5.3 | Implement building footprint extraction from LiDAR/imagery (reuse `mpt-convert::reconstruct`) | Feature Engineer | 2 weeks | `mpt-convert` |
| M5.4 | Implement road feature extraction (centerline → edges, curbs, sidewalks, lanes) | Feature Engineer | 2 weeks | M3.2, M4.3 |
| M5.5 | Implement drainage feature extraction (inverts from LiDAR, connectivity) | Feature Engineer | 1.5 weeks | M3.1 |
| M5.6 | Implement utility network extraction (from LiDAR intensity, GPR, records) | Feature Engineer | 2 weeks | — |
| M5.7 | Attribute assignment (zoning, address, material, condition) from GIS join | Feature Engineer | 1 week | M5.2-M5.6 |
| M5.8 | Provenance tracking on every extracted feature (source, algorithm, params, confidence) | Feature Engineer | 1 week | M1.3 |
| M5.9 | Extraction validation rules (topology, completeness, accuracy vs checkpoints) | QA Engineer | 1.5 weeks | M5.2-M5.6 |
| M5.10 | Manual correction workflow (review queue, edit, re-validate) | UI Engineer | 2 weeks | M5.9 |
| M5.11 | Create FeatureExtractionManager UI (run extraction, review results, approve/reject) | UI Engineer | 2 weeks | M5.10 |
| M5.12 | WASM APIs for extraction algorithms | WASM Engineer | 1 week | M5.2-M5.6 |
| M5.13 | Golden extraction tests (known site, known features, expected counts/geometry) | QA Engineer | 1 week | M5.2-M5.6 |

### Acceptance Criteria
- [ ] Parcel extraction produces topologically clean polygons (no gaps/overlaps > tolerance)
- [ ] Building footprints match `mpt-convert` reconstruction quality
- [ ] Road features include edges, curbs, sidewalks with correct offsets
- [ ] All features have complete provenance and confidence scores
- [ ] Validation catches topology errors, missing features, accuracy issues
- [ ] Manual correction workflow integrated with QA/QC dashboard
- [ ] Extraction runs in WASM for browser-based processing
- [ ] No regression in existing building reconstruction

### Risks & Mitigations
| Risk | Mitigation |
|------|------------|
| Extraction accuracy variable | Confidence scores on every feature; validation rules configurable per project |
| Utility network from LiDAR unreliable | Mark as `Analytical` quality; require survey validation for `EngineeringValidated` |
| Manual correction workflow scope | Start with simple review/approve; enhance in later iterations |

---

## M6 — Engineering QA/QC (Weeks 35-40)

### Objective
Geometry validator, survey checkpoint comparison, RMSE reporting, surface quality checks, validation dashboard, engineering acceptance reports.

### Prerequisites
- M1-M5 complete

### Tasks

| ID | Task | Owner | Effort | Dependencies |
|----|------|-------|--------|--------------|
| M6.1 | Create `engineering-validation` crate with validation engine | QA Engineer | 1 week | M1.3 |
| M6.2 | Implement geometry validator (all VR-001 to VR-017 rules) | QA Engineer | 1.5 weeks | M1.7 |
| M6.3 | Implement survey checkpoint comparison (control vs check, residuals, statistics) | Surveying Engineer | 1.5 weeks | M2.8 |
| M6.4 | Implement RMSE calculations (horizontal, vertical, 3D, component) with formulas documented | Surveying Engineer | 1 week | M6.3 |
| M6.5 | Implement surface quality checks (point density, ground classification accuracy, breakline adherence) | Terrain Engineer | 1.5 weeks | M3.1 |
| M6.6 | Implement feature quality checks (completeness, correctness, positional accuracy per ISPRS) | Feature Engineer | 1.5 weeks | M5.9 |
| M6.7 | Create ValidationDashboard UI (run validation, view results, filter by severity, export) | UI Engineer | 2 weeks | M6.1-M6.6 |
| M6.8 | Create QualityReport generator (executive summary, sections, metrics, sign-off) | QA Engineer | 1.5 weeks | M6.1-M6.6 |
| M6.9 | Implement acceptance criteria engine (project-specific thresholds, mandatory vs advisory) | QA Engineer | 1 week | M6.8 |
| M6.10 | Create data quality state transitions (VisualizationOnly → Analytical → Pending → Validated/Rejected) | QA Engineer | 1 week | M1.1 |
| M6.11 | WASM APIs for validation, checkpoint comparison, report generation | WASM Engineer | 1 week | M6.1-M6.6 |
| M6.12 | Golden QA/QC tests (known dataset, known errors, expected report) | QA Engineer | 1 week | M6.1-M6.6 |

### Acceptance Criteria
- [ ] Geometry validator catches all VR rules with correct severity
- [ ] Checkpoint comparison produces RMSE, MAE, P95, max residual, standardized residuals
- [ ] Surface quality checks match ASPRS/NMAS standards
- [ ] Feature quality uses ISPRS completeness/correctness metrics
- [ ] ValidationDashboard shows real-time results with filtering
- [ ] QualityReport includes all required sections, metrics, sign-off
- [ ] Acceptance criteria configurable per project (JSON/YAML)
- [ ] Quality state transitions enforced (no skipping Validated)
- [ ] Reports exportable as PDF, HTML, JSON
- [ ] All formulas documented in report appendix

### Risks & Mitigations
| Risk | Mitigation |
|------|------------|
| Statistical assumptions unclear | Document all formulas (RMSE, chi-square, confidence intervals) in code comments and report |
| Project-specific criteria complex | Start with template criteria (ASPRS, client standard); allow JSON override |
| Report generation slow | Generate asynchronously in worker; stream results |

---

## M7 — Interoperability (Weeks 41-46)

### Objective
Import/export: GeoPackage, DXF, LandXML, LAS/LAZ, IFC, CityGML/CityJSON, 3D Tiles.

### Prerequisites
- M1-M6 complete

### Tasks

| ID | Task | Owner | Effort | Dependencies |
|----|------|-------|--------|--------------|
| M7.1 | Create `engineering-io` crate with format traits | IO Engineer | 1 week | M1.2 |
| M7.2 | Implement GeoPackage reader/writer (use `geopackage` crate) | IO Engineer | 1.5 weeks | M7.1 |
| M7.3 | Implement DXF reader/writer (use `dxf` crate) — 2D + 3D entities | IO Engineer | 2 weeks | M7.1 |
| M7.4 | Implement LandXML reader/writer (alignments, surfaces, pipe networks) | IO Engineer | 2 weeks | M7.1 |
| M7.5 | Implement LAS/LAZ reader (use `las` crate) — classification, intensity, RGB | IO Engineer | 1.5 weeks | M7.1 |
| M7.6 | Implement IFC reader (use `ifc` crate) — building elements, spaces | IO Engineer | 2 weeks | M7.1 |
| M7.7 | Implement CityGML/CityJSON reader (semantic city models) | IO Engineer | 2 weeks | M7.1 |
| M7.8 | Implement 3D Tiles writer (MPT3D → 3D Tiles conversion) | IO Engineer | 1.5 weeks | M7.1, `mpt-format` |
| M7.9 | Format validation on import (geometry validation + schema validation) | QA Engineer | 1 week | M7.2-M7.8 |
| M7.10 | Import/Export UI (drag-drop, format selection, CRS handling, preview) | UI Engineer | 2 weeks | M7.2-M7.8 |
| M7.11 | Round-trip tests for each format (import → export → compare) | QA Engineer | 1.5 weeks | M7.2-M7.8 |
| M7.12 | Performance tests (large files: 100MB LAS, 50MB IFC) | QA Engineer | 1 week | M7.2-M7.8 |

### Acceptance Criteria
- [ ] GeoPackage: reads/writes features, tiles, attributes, CRS
- [ ] DXF: reads/writes 2D/3D polylines, 3D faces, inserts, layers
- [ ] LandXML: reads/writes alignments, surfaces, pipe networks, monuments
- [ ] LAS/LAZ: reads classified points, writes with preserved classification
- [ ] IFC: reads building elements (IfcWall, IfcSlab, IfcDoor, etc.)
- [ ] CityGML/CityJSON: reads CityObjects, geometry, semantics
- [ ] 3D Tiles: writes batched 3D models, point clouds, composite
- [ ] CRS preserved through import/export (or transformed with metadata)
- [ ] Validation runs on import; errors reported with location
- [ ] Round-trip geometry difference < tolerance
- [ ] Large files processed in worker with progress

### Risks & Mitigations
| Risk | Mitigation |
|------|------------|
| Format complexity (IFC, LandXML) | Use established crates; implement subset first; expand incrementally |
| Large file memory in WASM | Stream processing; use web workers; IndexedDB for temporary storage |
| CRS mismatch on import | Always require/assume CRS; transform to project CRS with metadata |

---

## M8 — Rendering & Performance Evolution (Ongoing, Staged)

### Objective
Progressive migration from Three.js to native Rust `wgpu` renderer with engineering geometry interoperability.

### Prerequisites
- M1 (geometry contracts) complete
- M3 (terrain rendering) for terrain shaders

### Approach: **Staged Migration with Parity Gates**

| Stage | Target | Parity Gate | Timeline |
|-------|--------|-------------|----------|
| **S1** | Geometry → Renderable conversion | Visual match for buildings, roads, terrain | M3+ |
| **S2** | Three.js scene components → Rust draw calls | One component at a time (ground, then buildings) | M4+ |
| **S3** | Full frame parity | Automated screenshot diff < 1 pixel | M5+ |
| **S4** | Interaction parity | Camera, selection, editing work identically | M6+ |
| **S5** | Performance benchmark | ≥ Three.js FPS at same quality | M7+ |
| **S6** | Three.js removal | All gates passed, stakeholder sign-off | M8+ |

### Tasks (Parallel with M3-M7)

| ID | Task | Owner | Effort |
|----|------|-------|--------|
| M8.1 | Define `Renderable` trait in `engineering-geometry` (to_renderable() → VertexBuffer, IndexBuffer, Material) | Rendering Engineer | 1 week |
| M8.2 | Implement `rendering-engine` wgpu device/surface/swapchain/renderer | Rendering Engineer | 3 weeks |
| M8.3 | Port WGSL shaders to `wgpu` pipeline (PBR, instancing, shadows) | Rendering Engineer | 2 weeks |
| M8.4 | Implement Three.js ↔ Rust renderable conversion for each feature type | Rendering Engineer | 2 weeks per type |
| M8.5 | Automated visual regression testing (Playwright + pixelmatch) | QA Engineer | 1 week |
| M8.6 | Performance benchmarking suite (draw calls, GPU memory, frame time) | Rendering Engineer | 1 week |
| M8.7 | Progressive component migration (ground → buildings → roads → terrain → effects) | Rendering Engineer | Ongoing |

### Acceptance Criteria (Per Component)
- [ ] Visual diff < 0.5% pixels different (anti-aliasing variance)
- [ ] Interaction identical (camera, picking, selection highlight)
- [ ] Performance ≥ Three.js baseline
- [ ] No regression in engineering geometry data flow

### Risk
**Never report WGSL prototype as functioning renderer.** This document explicitly prohibits claiming M8 complete until all parity gates pass for all components.

---

## Resource Allocation

| Role | M1 | M2 | M3 | M4 | M5 | M6 | M7 | M8 |
|------|----|----|----|----|----|----|----|----|
| Principal Architect | 20% | 20% | 15% | 15% | 15% | 15% | 15% | 10% |
| Rust Geometry Engineer | 100% | 50% | 50% | 50% | 30% | 20% | 10% | 20% |
| Computational Geometry Engineer | 100% | 0% | 50% | 30% | 20% | 10% | 0% | 0% |
| Geospatial/Surveying Engineer | 0% | 100% | 50% | 50% | 30% | 50% | 20% | 0% |
| Terrain Engineer | 0% | 0% | 100% | 0% | 0% | 50% | 0% | 10% |
| Feature Engineer | 0% | 0% | 0% | 0% | 100% | 50% | 0% | 0% |
| QA/Validation Engineer | 50% | 50% | 50% | 50% | 50% | 100% | 50% | 50% |
| WASM Engineer | 50% | 50% | 50% | 30% | 30% | 30% | 30% | 20% |
| TypeScript Engineer | 50% | 50% | 50% | 50% | 30% | 30% | 30% | 10% |
| UI Engineer | 0% | 20% | 50% | 100% | 50% | 50% | 50% | 0% |
| Rendering Engineer | 0% | 0% | 10% | 10% | 10% | 10% | 10% | 100% |

---

## Success Metrics (Per Milestone)

| Metric | M1 | M2 | M3 | M4 | M5 | M6 | M7 | M8 |
|--------|----|----|----|----|----|----|----|----|
| Rust tests added | 50+ | 30+ | 30+ | 20+ | 30+ | 40+ | 20+ | 10+ |
| WASM APIs added | 20 | 10 | 15 | 10 | 15 | 10 | 15 | 5 |
| TypeScript tests | 30+ | 20+ | 20+ | 30+ | 20+ | 20+ | 15+ | 10+ |
| Golden datasets | 10 | 15 | 10 | 10 | 10 | 10 | 10 | 5 |
| Performance benchmarks | 5 | 5 | 10 | 5 | 5 | 5 | 5 | 10 |
| Documentation pages | 20 | 15 | 15 | 15 | 15 | 15 | 15 | 10 |

---

## Go/No-Go Gates

| Gate | Criteria | Decision |
|------|----------|----------|
| **M1 Complete** | All core ops tested, WASM working, no regressions | ✅ Proceed to M2 |
| **M2 Complete** | PROJ integrated, CRS round-trip < 1mm, calibration working | ✅ Proceed to M3 |
| **M3 Complete** | TIN with breaklines, contours, volumes validated | ✅ Proceed to M4 |
| **M4 Complete** | COGO, editing, profiles/sections functional | ✅ Proceed to M5 |
| **M5 Complete** | Extraction produces validated features | ✅ Proceed to M6 |
| **M6 Complete** | QA/QC dashboard operational, reports signed | ✅ Proceed to M7 |
| **M7 Complete** | Round-trip for 3+ formats | ✅ Proceed to M8 |
| **M8 Stage S3** | Full frame visual parity | ✅ Proceed to S4 |
| **M8 Stage S6** | All parity gates, stakeholder sign-off | ✅ Remove Three.js |

---

## Timeline Summary

```
Weeks 1-6:    ████████████ M1 Engineering Geometry Foundation
Weeks 7-12:         ████████████ M2 Geospatial Reference Foundation
Weeks 13-18:              ████████████ M3 Terrain Engineering
Weeks 19-26:                    ████████████████ M4 Surveying & CAD Tools
Weeks 27-34:                          ████████████████ M5 Feature Extraction
Weeks 35-40:                                ████████████ M6 Engineering QA/QC
Weeks 41-46:                                      ████████████ M7 Interoperability
Ongoing:                                         ████████████████████ M8 Rendering Evolution
```

**Total: ~46 weeks (11.5 months) to M7 complete, M8 ongoing**

---

*End of Engineering Roadmap Document*