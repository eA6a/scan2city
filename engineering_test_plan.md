# Engineering Test Plan

**Project:** Cityscape Master Plan Builder — Engineering Transformation  
**Status:** Design Document (Pre-Implementation)  
**Based On:** All preceding architecture documents  

---

## 1. Test Strategy Overview

### 1.1 Test Pyramid

```
                    ┌─────────────┐
                    │   E2E /     │  ← Few, critical user journeys
                    │  Integration│
                   ┌┴─────────────┴┐
                  │  Integration  │  ← API contracts, WASM↔TS, worker comms
                 ┌┴────────────────┴┐
                │     Unit        │  ← Many, fast, deterministic
               ┌┴──────────────────┴┐
              │  Golden Geometry  │  ← Reference datasets, known results
             ┌┴────────────────────┴┐
            │  Property-Based     │  ← Invariants, round-trips
           ┌┴──────────────────────┴┐
          │  Performance / Load   │  ← Benchmarks, regression
         ┌┴────────────────────────┴┐
        │  Mutation / Fault Inj.  │  ← Fuzzing, failure injection
```

### 1.2 Test Categories

| Category | Scope | Tools | Target Coverage |
|----------|-------|-------|-----------------|
| **Unit (Rust)** | Individual functions, algorithms | `cargo test` | 100% of public API |
| **Unit (TypeScript)** | Components, hooks, utilities | Vitest | 90%+ statements |
| **Integration (Rust)** | Crate boundaries, WASM exports | `cargo test --features wasm` | All WASM entry points |
| **Integration (TS/Rust)** | `EngineeringGeometryEngine` bridge | Vitest + WASM | All public methods |
| **Golden Geometry** | Deterministic datasets | Custom harness | 50+ reference cases |
| **Property-Based** | Invariants (round-trip, commutativity) | `proptest` | Core operations |
| **E2E** | User workflows | Playwright | 20 critical paths |
| **Performance** | Benchmarks, memory, WASM size | Custom + `wasm-opt` | Baselines per milestone |
| **Regression** | Golden dataset hashes | CI pipeline | Every commit |
| **Fault Injection** | Invalid inputs, edge cases | Custom | All public APIs |

---

## 2. Unit Tests (Rust)

### 2.1 `engineering-geometry` Crate

```rust
// engineering-geometry/tests/unit/primitives.rs

#[test]
fn point2d_equality_and_hash() { ... }

#[test]
fn point3d_distance_3d() { ... }

#[test]
fn crs_ref_serialization_round_trip() { ... }

#[test]
fn accuracy_metadata_defaults() { ... }

#[test]
fn provenance_serialization() { ... }

#[test]
fn feature_id_uniqueness() { ... }

// engineering-geometry/tests/unit/geometries.rs

#[test]
fn engineering_polygon_from_exterior() { ... }

#[test]
fn engineering_polygon_with_holes() { ... }

#[test]
fn engineering_polygon_validation_ccw_exterior() { ... }

#[test]
fn engineering_polygon_validation_cw_holes() { ... }

#[test]
fn engineering_polygon_rejects_self_intersection() { ... }

#[test]
fn engineering_tin_constrained_delaunay() { ... }

#[test]
fn engineering_tin_breakline_enforcement() { ... }

#[test]
fn attribute_table_coded_values() { ... }

// engineering-geometry/tests/unit/operations.rs

#[test]
fn distance_point_point_2d() { ... }

#[test]
fn distance_point_point_3d() { ... }

#[test]
fn distance_point_line_string() { ... }

#[test]
fn area_rectangle() { ... }

#[test]
fn area_polygon_with_hole() { ... }

#[test]
fn perimeter_rectangle() { ... }

#[test]
fn intersection_polygon_polygon() { ... }

#[test]
fn intersection_line_polygon() { ... }

#[test]
fn closest_point_on_polygon() { ... }

#[test]
fn point_in_polygon_inside() { ... }

#[test]
fn point_in_polygon_outside() { ... }

#[test]
fn point_in_polygon_on_boundary() { ... }

#[test]
fn polygon_clip_subject_inside_clipper() { ... }

#[test]
fn polygon_clip_subject_outside_clipper() { ... }

#[test]
fn boolean_union_two_squares() { ... }

#[test]
fn boolean_difference_square_minus_circle() { ... }

#[test]
fn buffer_point_circle() { ... }

#[test]
fn buffer_line_polygon() { ... }

#[test]
fn offset_curve_parallel() { ... }

#[test]
fn simplify_douglas_peucker() { ... }

#[test]
fn validate_polygon_valid() { ... }

#[test]
fn validate_polygon_self_intersection() { ... }

#[test]
fn validate_polygon_degenerate() { ... }

#[test]
fn detect_self_intersections() { ... }

#[test]
fn triangulate_constrained() { ... }

#[test]
fn tin_interpolate_barycentric() { ... }

#[test]
fn volume_solid_vs_reference() { ... }
```

### 2.2 `engineering-spatial` Crate

```rust
// engineering-spatial/tests/unit/crs.rs

#[test]
fn geographic_crs_from_epsg_4326() { ... }

#[test]
fn projected_crs_from_epsg_32638() { ... }

#[test]
fn compound_crs_nzgd2000_nzvd2016() { ... }

#[test]
fn local_engineering_crs_from_calibration() { ... }

#[test]
fn crs_wkt_round_trip() { ... }

#[test]
fn crs_proj_string_parsing() { ... }

// engineering-spatial/tests/unit/transform.rs

#[test]
fn wgs84_to_utm38n_round_trip() { ... }

#[test]
fn utm38n_to_wgs84_round_trip() { ... }

#[test]
fn nztm2000_linz_validation() { ... }

#[test]
fn state_plane_ca_round_trip() { ... }

#[test]
fn grid_convergence_northern_hemisphere() { ... }

#[test]
fn grid_convergence_southern_hemisphere() { ... }

#[test]
fn point_scale_factor_utm() { ... }

#[test]
fn vertical_transformation_egm2008() { ... }

#[test]
fn vertical_transformation_geoid18() { ... }

#[test]
fn site_calibration_least_squares() { ... }

#[test]
fn site_calibration_residuals() { ... }

#[test]
fn coordinate_transformer_batch() { ... }

#[test]
fn transformation_metadata_completeness() { ... }
```

### 2.3 `engineering-terrain` Crate

```rust
// engineering-terrain/tests/unit/surface.rs

#[test]
fn tin_from_points_and_breaklines() { ... }

#[test]
fn tin_hard_breakline_preserves_discontinuity() { ... }

#[test]
fn tin_soft_breakline_conforms() { ... }

#[test]
fn contour_generation_marching_triangles() { ... }

#[test]
fn contour_interval_labeling() { ... }

#[test]
fn slope_aspect_calculation() { ... }

#[test]
fn profile_extraction_along_line() { ... }

#[test]
fn cross_section_perpendicular_to_centerline() { ... }

#[test]
fn cut_fill_volume_bounded_by_polygon() { ... }

#[test]
fn surface_comparison_dtm_vs_dsm() { ... }

#[test]
fn grid_interpolation_bilinear() { ... }
```

### 2.4 `engineering-validation` Crate

```rust
// engineering-validation/tests/unit/validator.rs

#[test]
fn validator_catches_vr001_missing_crs() { ... }

#[test]
fn validator_catches_vr005_polygon_topology() { ... }

#[test]
fn validator_catches_vr006_self_intersection() { ... }

#[test]
fn validator_catches_vr008_tin_orientation() { ... }

#[test]
fn validator_catches_vr014_control_point_rmse() { ... }

#[test]
fn checkpoint_comparison_calculates_rmse() { ... }

#[test]
fn checkpoint_comparison_standardized_residuals() { ... }

#[test]
fn checkpoint_comparison_chi_square_test() { ... }

#[test]
fn checkpoint_comparison_outlier_detection() { ... }

#[test]
fn acceptance_criteria_evaluation() { ... }

#[test]
fn quality_report_generation() { ... }
```

### 2.5 `engineering-features` Crate

```rust
// engineering-features/tests/unit/extraction.rs

#[test]
fn parcel_extraction_from_roads() { ... }

#[test]
fn building_footprint_from_lidar() { ... }

#[test]
fn road_edge_offset_from_centerline() { ... }

#[test]
fn curb_generation_from_road_edge() { ... }

#[test]
fn drainage_connectivity_validation() { ... }

#[test]
fn feature_provenance_completeness() { ... }

#[test]
fn feature_confidence_scoring() { ... }
```

---

## 3. Unit Tests (TypeScript)

### 3.1 `EngineeringGeometryEngine` Bridge

```typescript
// src/engine/EngineeringGeometryEngine.test.ts

describe('EngineeringGeometryEngine', () => {
  beforeAll(async () => {
    await engineeringGeometryEngine.initialize()
  })
  
  describe('Core Operations', () => {
    test('distance between two points', async () => { ... })
    test('area of polygon', async () => { ... })
    test('perimeter of polygon', async () => { ... })
    test('length of linestring', async () => { ... })
    test('intersection of two polygons', async () => { ... })
    test('closest point on geometry', async () => { ... })
    test('point in polygon', async () => { ... })
    test('polygon clip', async () => { ... })
    test('boolean union', async () => { ... })
    test('boolean difference', async () => { ... })
    test('buffer', async () => { ... })
    test('offset curve', async () => { ... })
    test('simplify', async () => { ... })
    test('validate polygon', async () => { ... })
    test('detect self intersections', async () => { ... })
    test('triangulate', async () => { ... })
    test('tin interpolate', async () => { ... })
    test('volume', async () => { ... })
  })
  
  describe('Coordinate Transformation', () => {
    test('create transformer WGS84 -> UTM 38N', async () => { ... })
    test('transform point', async () => { ... })
    test('transform points batch', async () => { ... })
    test('grid convergence', async () => { ... })
    test('point scale factor', async () => { ... })
    test('round trip WGS84 <-> UTM 38N', async () => { ... })
    test('site calibration', async () => { ... })
  })
  
  describe('TIN Operations', () => {
    test('create TIN builder', async () => { ... })
    test('add points', async () => { ... })
    test('add breaklines', async () => { ... })
    test('build TIN', async () => { ... })
    test('contours', async () => { ... })
    test('slope aspect', async () => { ... })
    test('profile', async () => { ... })
    test('section', async () => { ... })
    test('cut fill volume', async () => { ... })
  })
  
  describe('Fallback Behavior', () => {
    test('falls back to TS when WASM unavailable', async () => { ... })
    test('falls back on WASM error', async () => { ... })
    test('identical results WASM vs TS for core ops', async () => { ... })
  })
})
```

### 3.2 Coordinate Manager

```typescript
// src/engine/CoordinateManager.test.ts

describe('CoordinateManager', () => {
  test('authoritative to project', () => { ... })
  test('project to rendering', () => { ... })
  test('rendering to project (picking)', () => { ... })
  test('project to authoritative (export)', () => { ... })
  test('grid convergence at point', () => { ... })
  test('scale factor at point', () => { ... })
  test('three-tier round trip', () => { ... })
})
```

### 3.3 UI Components

```typescript
// src/ui/qa/ValidationDashboard.test.tsx

describe('ValidationDashboard', () => {
  test('runs validation and displays results', () => { ... })
  test('filters by severity', () => { ... })
  test('filters by geometry type', () => { ... })
  test('shows feature on map when selected', () => { ... })
  test('exports report as PDF', () => { ... })
})

// src/ui/CoordinateInspector.test.tsx

describe('CoordinateInspector', () => {
  test('displays authoritative coordinates', () => { ... })
  test('displays project coordinates', () => { ... })
  test('displays rendering coordinates', () => { ... })
  test('shows accuracy metadata for validated features', () => { ... })
  test('shows grid convergence for project coords', () => { ... })
})
```

---

## 4. Integration Tests

### 4.1 WASM ↔ TypeScript

```typescript
// src/engine/integration/wasm-bridge.test.ts

describe('WASM Bridge Integration', () => {
  test('EngineeringGeometryEngine initializes WASM', async () => { ... })
  test('CoordinateTransformer initializes WASM', async () => { ... })
  test('TinBuilder initializes WASM', async () => { ... })
  test('Large geometry transfer (100k points)', async () => { ... })
  test('Memory cleanup after operations', async () => { ... })
  test('Error propagation from WASM to TS', async () => { ... })
  test('Cancellation of long-running operations', async () => { ... })
  test('Progress reporting for batch operations', async () => { ... })
})
```

### 4.2 Geometry Worker

```typescript
// src/workers/engineering-geometry.worker.test.ts

describe('Engineering Geometry Worker', () => {
  test('worker processes distance request', async () => { ... })
  test('worker processes area request', async () => { ... })
  test('worker processes triangulate request', async () => { ... })
  test('worker handles transform request', async () => { ... })
  test('worker returns structured errors', async () => { ... })
  test('worker cancels on termination', async () => { ... })
  test('multiple concurrent requests', async () => { ... })
})
```

### 4.3 Project Load/Save

```typescript
// src/lib/project.integration.test.ts

describe('Project Integration', () => {
  test('load project with CRS metadata', () => { ... })
  test('save project preserves CRS metadata', () => { ... })
  test('project with calibration round-trips', () => { ... })
  test('legacy project (no CRS) loads with defaults', () => { ... })
  test('exhibitor pack with engineering features', () => { ... })
})
```

---

## 5. Golden Geometry Tests

### 5.1 Reference Datasets

| Dataset ID | Description | Geometry Type | Expected Results |
|------------|-------------|---------------|------------------|
| GG-001 | Unit square (0,0)-(10,10) | Polygon | Area=100, Perimeter=40 |
| GG-002 | Rectangle with hole | Polygon | Area=outer-inner |
| GG-003 | 20m × 30m building footprint | Polygon | Area=600 m² |
| GG-004 | Road centerline (3 points) | LineString 3D | Length, elevation profile |
| GG-005 | Circular curve (radius=50m, 90°) | CircularArc | Length=78.54m |
| GG-006 | Compound curve (tangent + curve + tangent) | CompoundCurve | Total length |
| GG-007 | Simple TIN (4 points, 2 triangles) | TIN | Interpolation at centroid |
| GG-008 | TIN with hard breakline | TIN + Breakline | Discontinuity preserved |
| GG-009 | UTM 38N round-trip (Riyadh) | Point3D | < 1mm error |
| GG-010 | NZTM2000 LINZ validation | Point3D | < 1mm error |
| GG-011 | EGM2008 undulation (Riyadh) | Vertical | ~18.5m |
| GG-012 | Known DTM volume (prism) | TIN | Volume = base × height |
| GG-013 | Cut/fill between two planes | 2 TINs | Known volume |
| GG-014 | Profile along 3D line | LineString + TIN | Known elevations |
| GG-015 | Cross-section perpendicular | LineString + TIN | Known shape |
| GG-016 | Parcel from 4 road edges | 4 LineStrings | Closed polygon, area |
| GG-017 | Building footprint from LiDAR | Point cloud | Matches reference |
| GG-018 | Road edges from centerline | LineString + width | Parallel offset |
| GG-019 | Checkpoint comparison (5 pts) | 5 Point3D pairs | Known RMSE |
| GG-020 | Chi-square test (known residuals) | Residuals | Known p-value |

### 5.2 Golden Test Harness

```rust
// engineering-geometry/tests/golden/mod.rs

macro_rules! golden_test {
    ($name:ident, $dataset:expr, $operation:expr, $expected:expr, $tolerance:expr) => {
        #[test]
        fn $name() {
            let input = load_golden_dataset($dataset);
            let result = $operation(&input).unwrap();
            let expected = load_golden_expected($expected);
            assert_geometry_close(&result, &expected, $tolerance);
        }
    };
}

golden_test!(golden_unit_square_area, "GG-001", area, "GG-001-area", 1e-9);
golden_test!(golden_building_footprint_area, "GG-003", area, "GG-003-area", 1e-6);
golden_test!(golden_utm38n_round_trip, "GG-009", transform_round_trip, "GG-009-roundtrip", 1e-6);
golden_test!(golden_egm2008_undulation, "GG-011", vertical_transform, "GG-011-undulation", 0.05);
golden_test!(golden_tin_interpolation, "GG-007", tin_interpolate, "GG-007-interp", 1e-6);
golden_test!(golden_checkpoint_rmse, "GG-019", checkpoint_compare, "GG-019-rmse", 1e-6);
```

---

## 6. Property-Based Tests

```rust
// engineering-geometry/tests/proptest/operations.rs

use proptest::prelude::*;

proptest! {
    #[test]
    fn distance_symmetry(a in point2d(), b in point2d()) {
        let d1 = distance(&a, &b);
        let d2 = distance(&b, &a);
        prop_assert!((d1 - d2).abs() < 1e-12);
    }
    
    #[test]
    fn area_non_negative(poly in simple_polygon()) {
        let a = area(&poly);
        prop_assert!(a >= 0.0);
    }
    
    #[test]
    fn buffer_contains_original(geom in geometry(), dist in 0.1f64..100.0) {
        let buffered = buffer(&geom, dist).unwrap();
        prop_assert!(contains(&buffered, &geom));
    }
    
    #[test]
    fn intersection_commutative(a in polygon(), b in polygon()) {
        let i1 = intersection(&a, &b);
        let i2 = intersection(&b, &a);
        prop_assert!(geometries_equal(&i1, &i2));
    }
    
    #[test]
    fn union_idempotent(poly in polygon()) {
        let u1 = boolean_union(&poly, &poly).unwrap();
        prop_assert!(geometries_equal(&u1, &poly));
    }
    
    #[test]
    fn simplify_preserves_endpoints(line in linestring(2..100)) {
        let simplified = simplify(&line, 0.1).unwrap();
        prop_assert_eq!(simplified.first(), line.first());
        prop_assert_eq!(simplified.last(), line.last());
    }
    
    #[test]
    fn transform_round_trip_wgs84_utm(
        lat in -80.0f64..80.0,
        lon in -180.0f64..180.0,
        h in -100.0f64..10000.0
    ) {
        let pt = Point3D { x: lon, y: lat, z: h };
        let transformer = CoordinateTransformer::new(&WGS84, &UTM_ZONE(lat, lon)).unwrap();
        let projected = transformer.transform(&pt).unwrap();
        let back = CoordinateTransformer::new(&UTM_ZONE(lat, lon), &WGS84).unwrap()
            .transform(&projected).unwrap();
        prop_assert!(pt.distance_3d(&back) < 1e-6);
    }
}
```

---

## 7. E2E Tests (Playwright)

### 7.1 Critical User Journeys

| Test ID | Journey | Steps | Assertions |
|---------|---------|-------|------------|
| E2E-001 | Open project with engineering data | 1. Load project JSON with CRS<br>2. Switch to Engineering Mode<br>3. Inspect coordinate systems | CRS displayed, three-tier coords match |
| E2E-002 | Measure distance in project coords | 1. Select Measure tool<br>2. Click two points<br>3. Verify distance in project coords | Distance matches golden value |
| E2E-003 | Create profile along road | 1. Select road centerline<br>2. Generate profile<br>3. Verify stations/elevations | Profile matches golden dataset |
| E2E-004 | Run validation on project | 1. Open Validation Dashboard<br>2. Run validation<br>3. Check results | Errors/warnings displayed correctly |
| E2E-005 | Import GeoJSON with CRS | 1. Drag GeoJSON file<br>2. Verify CRS detected<br>3. Check features loaded | Features have correct quality |
| E2E-006 | Export validated features to DXF | 1. Select EngineeringValidated features<br>2. Export DXF<br>3. Verify in external viewer | DXF opens correctly |
| E2E-007 | Survey point management | 1. Import control points CSV<br>2. Run site calibration<br>3. Verify local CRS | Calibration residuals < threshold |
| E2E-008 | Coordinate inspector | 1. Click feature<br>2. Open inspector<br>3. Switch between three tiers | All three coordinate systems shown |
| E2E-009 | Engineering editing | 1. Enter Engineering Mode<br>2. Edit point numerically<br>3. Verify constraint solving | Geometry updates correctly |
| E2E-010 | Quality report generation | 1. Run validation<br>2. Generate report<br>3. Export PDF | Report contains all sections |

### 7.2 Playwright Test Structure

```typescript
// tests/e2e/engineering-mode.spec.ts

import { test, expect } from '@playwright/test'

test.describe('Engineering Mode', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/')
    await page.waitForLoadState('networkidle')
    // Switch to Engineering Mode
    await page.click('[data-testid="mode-toggle-engineering"]')
  })
  
  test('E2E-001: Project with CRS loads correctly', async ({ page }) => {
    await page.click('[data-testid="open-project"]')
    await page.setInputFiles('[data-testid="file-input"]', 'test-data/project-with-crs.json')
    await expect(page.locator('[data-testid="crs-badge"]')).toContainText('EPSG:32638')
    await expect(page.locator('[data-testid="coordinate-inspector"]')).toBeVisible()
  })
  
  test('E2E-002: Measure distance', async ({ page }) => {
    await page.click('[data-testid="tool-measure"]')
    await page.click('[data-testid="canvas"]', { position: { x: 100, y: 100 } })
    await page.click('[data-testid="canvas"]', { position: { x: 200, y: 100 } })
    await expect(page.locator('[data-testid="measure-result"]')).toContainText('15.00 m')
  })
  
  // ... more tests
})
```

---

## 8. Performance Tests

### 8.1 Benchmarks (Rust)

```rust
// engineering-geometry/benches/operations.rs

use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn bench_distance(c: &mut Criterion) {
    let a = Point2D { x: 0.0, y: 0.0 };
    let b = Point2D { x: 100.0, y: 100.0 };
    c.bench_function("distance_point_point", |b| {
        b.iter(|| distance(black_box(&a), black_box(&b)))
    });
}

fn bench_area_polygon_100_vertices(c: &mut Criterion) {
    let poly = generate_regular_polygon(100, 100.0);
    c.bench_function("area_100_vertices", |b| {
        b.iter(|| area(black_box(&poly)))
    });
}

fn bench_intersection_1000_vertices(c: &mut Criterion) {
    let poly1 = generate_complex_polygon(1000);
    let poly2 = generate_complex_polygon(1000);
    c.bench_function("intersection_1000_vertices", |b| {
        b.iter(|| intersection(black_box(&poly1), black_box(&poly2)))
    });
}

fn bench_tin_interpolation_10000_points(c: &mut Criterion) {
    let tin = generate_large_tin(10000);
    let queries = generate_random_points(1000);
    c.bench_function("tin_interpolate_1000", |b| {
        b.iter(|| {
            for q in &queries {
                black_box(tin_interpolate(&tin, q.x, q.y).unwrap());
            }
        })
    });
}

fn bench_coordinate_transform_batch_10000(c: &mut Criterion) {
    let transformer = CoordinateTransformer::new(&WGS84, &UTM_38N).unwrap();
    let points = generate_random_wgs84(10000);
    c.bench_function("transform_batch_10000", |b| {
        b.iter(|| transformer.transform_batch(black_box(&points)).unwrap())
    });
}

criterion_group!(benches, 
    bench_distance,
    bench_area_polygon_100_vertices,
    bench_intersection_1000_vertices,
    bench_tin_interpolation_10000_points,
    bench_coordinate_transform_batch_10000
);
criterion_main!(benches);
```

### 8.2 WASM Performance

```typescript
// src/engine/performance.test.ts

describe('WASM Performance', () => {
  test('distance 10000 pairs < 100ms', async () => { ... })
  test('area 1000 polygons < 200ms', async () => { ... })
  test('intersection 100 pairs < 500ms', async () => { ... })
  test('transform 10000 points < 300ms', async () => { ... })
  test('TIN build 50000 points < 2000ms', async () => { ... })
  test('TIN interpolate 1000 points < 100ms', async () => { ... })
  test('WASM memory < 50MB for typical project', async () => { ... })
  test('WASM bundle size < 5MB (gzipped)', async () => { ... })
})
```

### 8.3 Performance Baselines (Per Milestone)

| Operation | M1 Target | M2 Target | M3 Target | M4 Target | M5 Target | M6 Target | M7 Target |
|-----------|-----------|-----------|-----------|-----------|-----------|-----------|-----------|
| Distance (10k pairs) | 50ms | 50ms | 50ms | 50ms | 50ms | 50ms | 50ms |
| Area (1k polys) | 100ms | 100ms | 100ms | 100ms | 100ms | 100ms | 100ms |
| Intersection (100 pairs) | 200ms | 200ms | 200ms | 200ms | 200ms | 200ms | 200ms |
| Transform (10k pts) | 200ms | 150ms | 150ms | 150ms | 150ms | 150ms | 150ms |
| TIN Build (50k pts) | — | — | 2000ms | 2000ms | 2000ms | 2000ms | 2000ms |
| TIN Interpolate (1k) | — | — | 50ms | 50ms | 50ms | 50ms | 50ms |
| WASM Bundle (gz) | 3MB | 4MB | 4MB | 4MB | 5MB | 5MB | 5MB |
| WASM Memory (typical) | 10MB | 20MB | 30MB | 30MB | 40MB | 40MB | 50MB |

---

## 9. Regression Tests

### 9.1 Golden Dataset Hashes

```json
// tests/golden/hashes.json
{
  "GG-001": "sha256:a1b2c3d4...",
  "GG-002": "sha256:e5f6g7h8...",
  "GG-003": "sha256:i9j0k1l2...",
  "project-demo-compound": "sha256:m3n4o5p6...",
  "project-port-waikato": "sha256:q7r8s9t0..."
}
```

### 9.2 Regression Test Script

```bash
#!/bin/bash
# scripts/regression-test.sh

set -e

echo "=== Running Rust Tests ==="
cargo test --manifest-path rust/Cargo.toml --all

echo "=== Running TypeScript Tests ==="
npm test

echo "=== Running Golden Geometry Tests ==="
cargo test --manifest-path rust/Cargo.toml -p engineering-geometry golden_

echo "=== Checking Golden Dataset Hashes ==="
node scripts/verify-golden-hashes.js

echo "=== Running E2E Tests ==="
npm run test:e2e

echo "=== Performance Regression Check ==="
node scripts/check-performance-baselines.js

echo "=== All Regression Tests Passed ==="
```

### 9.3 CI Integration

```yaml
# .github/workflows/regression.yml
name: Regression Tests

on:
  push:
    branches: [main]
  pull_request:
    branches: [main]

jobs:
  regression:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Setup Rust
        uses: dtolnay/rust-toolchain@stable
      - name: Setup Node
        uses: actions/setup-node@v4
        with:
          node-version: '20'
      - name: Cache cargo
        uses: actions/cache@v4
        with:
          path: ~/.cargo
          key: cargo-${{ runner.os }}-${{ hashFiles('**/Cargo.lock') }}
      - name: Run regression tests
        run: ./scripts/regression-test.sh
      - name: Upload performance artifacts
        uses: actions/upload-artifact@v4
        with:
          name: performance-results
          path: target/criterion/
```

---

## 10. Fault Injection Tests

### 10.1 Input Validation

```rust
// engineering-geometry/tests/fault_injection/inputs.rs

#[test]
fn distance_with_nan_coordinates() { ... }

#[test]
fn distance_with_inf_coordinates() { ... }

#[test]
fn area_with_self_intersecting_polygon() { ... }

#[test]
fn intersection_with_empty_geometry() { ... }

#[test]
fn buffer_with_negative_distance() { ... }

#[test]
fn transform_with_invalid_crs() { ... }

#[test]
fn triangulate_with_collinear_points() { ... }

#[test]
fn tin_interpolate_outside_bounds() { ... }

#[test]
fn checkpoint_comparison_mismatched_crs() { ... }
```

### 10.2 Resource Exhaustion

```typescript
// src/engine/fault-injection.test.ts

describe('Fault Injection', () => {
  test('handles OOM on large geometry', async () => { ... })
  test('handles WASM module initialization failure', async () => { ... })
  test('handles worker termination', async () => { ... })
  test('handles malformed WASM response', async () => { ... })
  test('handles network failure during tile load', async () => { ... })
  test('recovers from validation engine crash', async () => { ... })
})
```

### 10.3 Data Corruption

```rust
// engineering-validation/tests/fault_injection/data.rs

#[test]
fn validator_handles_corrupted_feature_id() { ... }

#[test]
fn validator_handles_missing_accuracy_metadata() { ... }

#[test]
fn checkpoint_comparison_handles_duplicate_points() { ... }

#[test]
fn quality_report_handles_unicode_in_fields() { ... }
```

---

## 11. Test Data Management

### 11.1 Test Data Repository

```
tests/
├── golden/
│   ├── datasets/
│   │   ├── GG-001.json
│   │   ├── GG-002.json
│   │   └── ...
│   ├── expected/
│   │   ├── GG-001-area.json
│   │   └── ...
│   └── hashes.json
├── fixtures/
│   ├── project-demo-compound.json
│   ├── project-port-waikato.json
│   ├── control-points-riyadh.csv
│   ├── checkpoints-riyadh.csv
│   ├── survey-observations.json
│   └── lidar-sample.laz
├── e2e/
│   ├── project-with-crs.json
│   ├── geojson-sample.geojson
│   ├── dxf-sample.dxf
│   └── landxml-sample.xml
└── performance/
    ├── baseline-m1.json
    ├── baseline-m2.json
    └── ...
```

### 11.2 Test Data Generation

```rust
// tests/generate_golden.rs

fn main() {
    // Generate all golden datasets with known expected results
    // Run once, commit results
    generate_unit_square();
    generate_building_footprint();
    generate_utm_validation();
    generate_egm2008();
    generate_checkpoint_comparison();
    // ...
}
```

---

## 12. Test Reporting

### 12.1 Coverage Targets

| Layer | Target | Tool |
|-------|--------|------|
| Rust unit | 95% lines, 90% branches | `cargo tarpaulin` |
| TypeScript unit | 90% statements, 85% branches | `vitest --coverage` |
| Integration | 100% WASM exports | Manual tracking |
| Golden geometry | 100% datasets | Custom |
| E2E | 20 critical paths | Playwright report |

### 12.2 Test Report Artifacts

| Artifact | Format | Retention |
|----------|--------|-----------|
| Rust test results | JUnit XML | 30 days |
| TypeScript coverage | HTML, LCOV | 30 days |
| Golden test comparison | JSON | Permanent (in repo) |
| Performance benchmarks | JSON, HTML (criterion) | 90 days |
| E2E screenshots/videos | PNG, WebM | 7 days (failures) |
| Mutation testing report | HTML | 30 days |

---

## 13. Test Execution Schedule

| Trigger | Tests Run | Timeout |
|---------|-----------|---------|
| Pre-commit (local) | Rust fmt, clippy, TS typecheck, unit (changed) | 2 min |
| Push to feature branch | All unit, integration, golden | 10 min |
| Pull Request | All above + E2E (subset) | 20 min |
| Merge to main | Full regression suite | 45 min |
| Nightly (2 AM) | Full regression + performance + fault injection | 60 min |
| Release Candidate | Full regression + all E2E + mutation testing | 90 min |

---

## 14. Definitions of Done

### 14.1 Unit Test Complete
- [ ] All public functions have tests
- [ ] Edge cases covered (empty, NaN, Inf, boundaries)
- [ ] Property-based tests for invariants
- [ ] Coverage targets met
- [ ] No flaky tests

### 14.2 Integration Test Complete
- [ ] All WASM exports tested
- [ ] TypeScript bridge tested with WASM and fallback
- [ ] Worker communication tested
- [ ] Project load/save round-trip tested

### 14.3 Golden Test Complete
- [ ] All reference datasets produce expected results
- [ ] Tolerances documented per test
- [ ] Hashes committed to repo

### 14.4 E2E Test Complete
- [ ] All 20 critical paths pass
- [ ] Screenshots captured for visual regression
- [ ] Runs in CI without flakiness

### 14.5 Performance Test Complete
- [ ] All benchmarks run
- [ ] Results within baseline thresholds
- [ ] No regression > 10% from previous milestone

---

*End of Engineering Test Plan Document*