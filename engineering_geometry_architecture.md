# Engineering Geometry Architecture

**Project:** Cityscape Master Plan Builder — Engineering Transformation  
**Status:** Design Document (Pre-Implementation)  
**Based On:** `engineering_transformation_audit.md`  

---

## 1. Design Principles

| Principle | Rationale |
|-----------|-----------|
| **Engineering Geometry ≠ Visualization Mesh** | Visual meshes are optimized for rendering (triangle count, LOD, GPU layout). Engineering geometry must preserve mathematical representation, topology, accuracy metadata, and provenance. |
| **Authoritative Coordinates ≠ Scene Coordinates** | Three.js scene units are arbitrary (metres from local origin). Engineering coordinates are CRS-referenced, with documented datum, epoch, and transformation provenance. |
| **Single Source of Truth in Rust** | All geometry algorithms, coordinate transformations, and validation logic live in Rust. TypeScript receives typed results via WASM. |
| **Explicit Geometry Classification** | Every geometry object carries a `GeometryQuality` enum: `VisualizationOnly`, `Analytical`, `EngineeringPendingValidation`, `EngineeringValidated`, `Rejected`. |
| **Provenance on Every Operation** | Source dataset, algorithm, parameters, timestamp, operator, and validation evidence attached to derived geometries. |
| **Deterministic & Testable** | Golden geometry tests with independently calculated expected results. No approximate algorithms presented as exact. |

---

## 2. Target Crate Architecture

```
rust/
├── crates/
│   ├── engineering-geometry/     ← NEW: Core geometry kernel
│   ├── engineering-spatial/      ← NEW: Spatial ops, indexing, CRS
│   ├── engineering-terrain/      ← NEW: DTM/DSM/TIN, breaklines, contours
│   ├── engineering-validation/   ← NEW: QA/QC, accuracy, reports
│   ├── engineering-features/     ← NEW: Feature extraction, CAD tools
│   ├── engineering-io/           ← NEW: Format import/export (GeoJSON, DXF, LandXML, LAS, IFC)
│   ├── master-plan-core/         ← EXISTING: Keep for project layouts
│   ├── geometry-engine/          ← EXISTING: Refactor → delegate to engineering-geometry
│   ├── mesh-generator/           ← EXISTING: Keep for visualization boxes
│   ├── spatial-engine/           ← EXISTING: Refactor → delegate to engineering-spatial
│   ├── rendering-engine/         ← EXISTING: WGSL prototype (separate stream)
│   ├── wasm-bindings/            ← EXISTING: Extend with new engineering APIs
│   ├── mpt-format/               ← EXISTING: Keep (tile format)
│   ├── mpt-runtime/              ← EXISTING: Keep (streaming)
│   ├── mpt-lod2/                 ← EXISTING: Keep (LoD2 reconstruction)
│   ├── mpt-convert/              ← EXISTING: Keep (LiDAR pipeline)
│   └── mpt-ffi/                  ← EXISTING: Keep (mobile)
```

**Dependency Rules:**
- `engineering-geometry` has **no dependencies** on other engineering crates (foundation)
- `engineering-spatial` depends on `engineering-geometry` + `proj` crate
- `engineering-terrain` depends on `engineering-geometry` + `engineering-spatial`
- `engineering-validation` depends on all above
- `engineering-features` depends on all above
- `engineering-io` depends on `engineering-geometry` + `engineering-spatial`
- `wasm-bindings` re-exports from all engineering crates
- Existing crates (`master-plan-core`, `geometry-engine`, `spatial-engine`) **delegate** to new engineering crates but maintain their APIs for backward compatibility

---

## 3. Engineering Geometry Data Model (`engineering-geometry`)

### 3.1 Core Types

```rust
// engineering-geometry/src/primitives.rs

/// 2D point with optional measure (M value)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
    pub m: Option<f64>,
}

/// 3D point with optional measure
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point3D {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub m: Option<f64>,
}

/// 2D/3D unified point (dimension determined by context)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Point {
    Point2D(Point2D),
    Point3D(Point3D),
}

/// Geometry dimension
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dimension {
    XY = 2,
    XYZ = 3,
    XYM = 3,
    XYZM = 4,
}
```

### 3.2 Geometry Hierarchy

```rust
// engineering-geometry/src/geometry.rs

/// Geometry quality classification — MUST be present on every engineering feature
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometryQuality {
    VisualizationOnly,        // Three.js mesh, no accuracy claims
    Analytical,               // Mathematically valid, no survey validation
    EngineeringPendingValidation, // Survey data exists, not yet validated
    EngineeringValidated,     // Validated against control points/checkpoints
    Rejected,                 // Failed validation, requires correction
}

/// Unique feature identifier (UUID v7 with timestamp)
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FeatureId(pub uuid::Uuid);

/// Coordinate Reference System reference
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrsRef {
    pub authority: String,      // "EPSG", "OGC", "LOCAL"
    pub code: u32,              // 4326, 32638, 2193, etc.
    pub epoch: Option<f64>,     // 2020.0 for dynamic CRS
    pub vertical_datum: Option<String>, // "EGM2008", "NZVD2016", etc.
    pub geoid_model: Option<String>,    // "egm08_25", "nzgeoid2016", etc.
}

/// Accuracy metadata (survey-grade)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccuracyMetadata {
    pub horizontal_rmse: Option<f64>,   // metres
    pub vertical_rmse: Option<f64>,     // metres
    pub horizontal_confidence: Option<f64>, // 0.95 for 95%
    pub vertical_confidence: Option<f64>,
    pub source: AccuracySource,
    pub validation_date: Option<chrono::DateTime<chrono::Utc>>,
    pub control_points_used: usize,
    pub checkpoints_used: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccuracySource {
    GNSS,           // RTK/PPK GNSS
    TotalStation,   // Conventional survey
    LiDAR,          // Airborne/mobile LiDAR
    Photogrammetry, // UAV/airborne
    Digitized,      // Manual digitization from imagery
    Calculated,     // Derived from other features
    Unknown,
}

/// Provenance tracking
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    pub source_dataset: String,       // Dataset name/ID
    pub source_feature_id: Option<FeatureId>,
    pub algorithm: String,            // "buffer", "intersection", "reconstruction", etc.
    pub algorithm_version: String,
    pub parameters: serde_json::Value,
    pub operator: Option<String>,     // User or automated process
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub parent_features: Vec<FeatureId>,
}

/// Base trait for all engineering geometries
pub trait EngineeringGeometry: Send + Sync + std::fmt::Debug {
    fn geometry_type(&self) -> GeometryType;
    fn dimension(&self) -> Dimension;
    fn quality(&self) -> GeometryQuality;
    fn crs(&self) -> &CrsRef;
    fn accuracy(&self) -> &AccuracyMetadata;
    fn provenance(&self) -> &Provenance;
    fn feature_id(&self) -> FeatureId;
    fn bbox(&self) -> BoundingBox;
    fn validate(&self) -> ValidationResult;
}

/// Geometry type discriminant
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometryType {
    Point,
    MultiPoint,
    LineString,
    Polyline3D,
    CircularArc,
    CompoundCurve,
    Polygon,
    MultiPolygon,
    Triangle,
    TriangleMesh,
    TIN,
    Solid,
    MultiSurface,
    GeometryCollection,
}
```

### 3.3 Concrete Geometry Types

```rust
// engineering-geometry/src/geometries.rs

/// 2D Point with engineering metadata
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringPoint {
    pub id: FeatureId,
    pub coord: Point2D,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// 3D Point (e.g., survey control point)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringPoint3D {
    pub id: FeatureId,
    pub coord: Point3D,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// LineString (2D or 3D)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringLineString {
    pub id: FeatureId,
    pub coords: Vec<Point>,  // Point2D or Point3D (homogeneous)
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// Circular Arc (defined by 3 points or center+radius+angles)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringCircularArc {
    pub id: FeatureId,
    pub center: Point2D,
    pub radius: f64,
    pub start_angle: f64,  // radians
    pub end_angle: f64,    // radians
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// Compound Curve (sequence of arcs and lines)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringCompoundCurve {
    pub id: FeatureId,
    pub segments: Vec<CurveSegment>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CurveSegment {
    Line(EngineeringLineString),
    Arc(EngineeringCircularArc),
}

/// Polygon (exterior ring + optional holes)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringPolygon {
    pub id: FeatureId,
    pub exterior: Vec<Point2D>,  // CCW, closed (first == last)
    pub holes: Vec<Vec<Point2D>>, // CW, closed
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// MultiPolygon
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringMultiPolygon {
    pub id: FeatureId,
    pub polygons: Vec<EngineeringPolygon>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// TIN (Triangulated Irregular Network)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringTIN {
    pub id: FeatureId,
    pub vertices: Vec<Point3D>,
    pub triangles: Vec<[u32; 3]>,  // indices into vertices, CCW from above
    pub breaklines: Vec<Breakline>, // constrained edges
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// Breakline for TIN constraint
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Breakline {
    pub id: FeatureId,
    pub vertices: Vec<Point3D>,
    pub breakline_type: BreaklineType,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BreaklineType {
    Hard,       // Triangle edges must follow this line (elevation discontinuity)
    Soft,       // Triangles conform but no elevation break (grade break)
    Boundary,   // Clipping boundary
}

/// Solid (boundary representation — shells with orientation)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringSolid {
    pub id: FeatureId,
    pub shells: Vec<EngineeringMultiSurface>, // First = exterior, rest = voids
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// MultiSurface (collection of polygons forming a surface)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringMultiSurface {
    pub id: FeatureId,
    pub polygons: Vec<EngineeringPolygon>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

/// Geometry Collection (heterogeneous)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringGeometryCollection {
    pub id: FeatureId,
    pub geometries: Vec<Box<dyn EngineeringGeometry>>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}
```

### 3.4 Attribute Table

```rust
// engineering-geometry/src/attributes.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttributeTable {
    pub columns: Vec<AttributeColumn>,
    pub rows: Vec<AttributeRow>,  // One row per feature (or per vertex for vertex attributes)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttributeColumn {
    pub name: String,
    pub data_type: AttributeDataType,
    pub unit: Option<String>,           // "m", "deg", "m2", "m3", etc.
    pub description: Option<String>,
    pub domain: Option<AttributeDomain>, // Coded values, range, etc.
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttributeDataType {
    Integer,
    Double,
    String,
    Boolean,
    DateTime,
    Geometry,       // Embedded geometry (rare)
    Blob,           // Binary (e.g., photo)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AttributeDomain {
    CodedValues(Vec<CodedValue>),
    Range { min: f64, max: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodedValue {
    pub code: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AttributeValue {
    Integer(i64),
    Double(f64),
    String(String),
    Boolean(bool),
    DateTime(chrono::DateTime<chrono::Utc>),
    Null,
}

pub type AttributeRow = Vec<AttributeValue>;
```

### 3.5 Validation Result

```rust
// engineering-geometry/src/validation.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationResult {
    pub is_valid: bool,
    pub errors: Vec<ValidationError>,
    pub warnings: Vec<ValidationWarning>,
    pub checks_performed: Vec<ValidationCheck>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationError {
    pub code: ValidationErrorCode,
    pub message: String,
    pub location: Option<GeometryLocation>, // Which part of geometry
    pub severity: Severity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValidationErrorCode {
    // Polygon errors
    SelfIntersection,
    RingNotClosed,
    RingOrientationInvalid, // Exterior must be CCW, holes CW
    DuplicateVertices,
    DegenerateRing,         // < 3 distinct vertices
    HoleOutsideExterior,
    HolesOverlap,
    // Line errors
    DisconnectedSegments,
    ZeroLengthSegment,
    // General
    InvalidCoordinate,      // NaN, Inf, out of CRS bounds
    CRSIncompatible,
    DimensionMismatch,
    // Topology
    NonManifoldEdge,
    NonManifoldVertex,
    OpenBoundary,           // For solids
    // Accuracy
    AccuracyBelowThreshold,
    MissingProvenance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,      // Geometry invalid
    Warning,    // Geometry valid but questionable
    Info,       // Informational
}
```

---

## 4. Geometry Operations (`engineering-geometry/src/operations/`)

### 4.1 Operation Contract

```rust
// engineering-geometry/src/operations/mod.rs

pub trait GeometryOperation<In, Out> {
    /// Operation name for provenance
    fn name(&self) -> &'static str;
    
    /// Version for reproducibility
    fn version(&self) -> &'static str;
    
    /// Input requirements (geometry types, CRS, quality)
    fn input_requirements(&self) -> OperationRequirements;
    
    /// Output type
    fn output_type(&self) -> GeometryType;
    
    /// Numerical tolerance used
    fn tolerance(&self) -> f64;
    
    /// Execute the operation
    fn execute(&self, input: In, params: OperationParams) -> Result<Out, GeometryError>;
    
    /// Generate provenance for output
    fn provenance(&self, input: &In, params: &OperationParams) -> Provenance;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationRequirements {
    pub allowed_input_types: Vec<GeometryType>,
    pub required_crs: Option<CrsRef>,     // None = any, but all inputs must match
    pub required_quality: Option<GeometryQuality>, // Minimum quality
    pub required_dimension: Option<Dimension>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationParams {
    pub tolerance: f64,
    pub preserve_attributes: bool,
    pub attribute_merge_strategy: AttributeMergeStrategy,
    // Operation-specific parameters in extensions
    pub extensions: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttributeMergeStrategy {
    First,      // Take from first input
    Last,       // Take from last input
    Concatenate, // Combine (for collections)
    Custom(String), // Function name
}
```

### 4.2 Required Operations (Priority Order)

| Operation | Input | Output | Tolerance | Priority |
|-----------|-------|--------|-----------|----------|
| `distance` | Point/Line/Polygon + Point/Line/Polygon | f64 | 1e-9 | **P0** |
| `area` | Polygon/MultiPolygon | f64 | 1e-9 | **P0** |
| `perimeter` | Polygon/MultiPolygon | f64 | 1e-9 | **P0** |
| `length` | LineString/Polyline3D | f64 | 1e-9 | **P0** |
| `intersection` | Geometry + Geometry | GeometryCollection | 1e-9 | **P0** |
| `closest_point` | Geometry + Point | Point + distance | 1e-9 | **P0** |
| `point_in_polygon` | Point + Polygon | bool + location | 1e-9 | **P0** |
| `polygon_clip` | Polygon + Polygon (clipper) | Polygon/MultiPolygon | 1e-9 | **P0** |
| `boolean_union` | Geometry + Geometry | Geometry | 1e-9 | **P1** |
| `boolean_difference` | Geometry + Geometry | Geometry | 1e-9 | **P1** |
| `boolean_intersection` | Geometry + Geometry | Geometry | 1e-9 | **P1** |
| `boolean_xor` | Geometry + Geometry | Geometry | 1e-9 | **P1** |
| `buffer` | Geometry + distance | Polygon/MultiPolygon | 1e-6 | **P1** |
| `offset_curve` | LineString + distance | LineString/Polyline3D | 1e-6 | **P1** |
| `simplify` | LineString/Polygon + tolerance | LineString/Polygon | param | **P1** |
| `polygon_validate` | Polygon | ValidationResult | 1e-9 | **P0** |
| `self_intersection_detect` | LineString/Polygon | Vec<Point> | 1e-9 | **P0** |
| `triangulate` | Polygon/MultiPolygon + constraints | TIN | 1e-9 | **P1** |
| `tin_interpolate` | TIN + Point2D | f64 (elevation) | 1e-6 | **P1** |
| `surface_interpolate` | Point cloud + method | TIN/Grid | 1e-3 | **P2** |
| `volume` | Solid / (Surface + reference) | f64 | 1e-6 | **P1** |

---

## 5. Coordinate & Precision Policies

### 5.1 Numerical Precision

| Context | Type | Tolerance | Rationale |
|---------|------|-----------|-----------|
| Coordinate storage | `f64` | — | 15 decimal digits; sufficient for mm at planetary scale |
| CRS transformation | `f64` | 1e-12 | PROJ uses double; Karney n-series ~5nm |
| Geometry operations | `f64` | 1e-9 (planar), 1e-12 (geographic) | Robust predicates (Shewchuk) where needed |
| Mesh quantization (MPT3D) | `u16` | 1/65535 of tile extent | GPU-friendly, ~mm for 100m tiles |
| Elevation (terrain) | `f32` or `f64` | 1e-3 | mm precision for engineering |
| Area/Volume | `f64` | 1e-6 relative | Accumulate in f64 |

### 5.2 Tolerance Policy

```rust
// engineering-geometry/src/precision.rs

/// Standard tolerances for engineering geometry
pub mod tolerance {
    /// Planar geometry (projected CRS): 1 nanometre
    pub const PLANAR: f64 = 1e-9;
    
    /// Geographic (lat/lon): ~0.1 nanometre at equator
    pub const GEOGRAPHIC: f64 = 1e-12;
    
    /// Elevation/vertical: 1 micrometre
    pub const VERTICAL: f64 = 1e-6;
    
    /// Mesh/rendering quantization: tile-dependent
    pub fn mesh_quantum(tile_size_m: f64) -> f64 {
        tile_size_m / 65535.0
    }
    
    /// Buffer/offset operations: 1 micrometre base
    pub const BUFFER_BASE: f64 = 1e-6;
    
    /// Simplification: user-specified (never smaller than PLANAR)
    pub fn simplification(user_tol: f64) -> f64 {
        user_tol.max(PLANAR)
    }
    
    /// Point equality (for snapping, vertex merging)
    pub fn vertex_snap(tolerance: f64) -> f64 {
        tolerance.max(PLANAR)
    }
}
```

### 5.3 Coordinate Epochs

- All CRS references **must** include epoch for dynamic datums (e.g., NAD83(2011), ITRF2020)
- Default epoch: 2020.0 for static datums (WGS84, NZGD2000)
- Transformation metadata records source and target epochs
- Time-dependent transformations (HTDP, NADCON) via PROJ

---

## 6. WASM API Design (`wasm-bindings` extensions)

### 6.1 New WASM Exports

```rust
// wasm-bindings/src/engineering.rs (NEW)

use engineering_geometry::*;
use engineering_spatial::*;
use engineering_terrain::*;
use engineering_validation::*;
use wasm_bindgen::prelude::*;

/// Geometry quality enum for JS
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryQuality {
    VisualizationOnly = 0,
    Analytical = 1,
    EngineeringPendingValidation = 2,
    EngineeringValidated = 3,
    Rejected = 4,
}

/// CRS reference for JS
#[wasm_bindgen]
#[derive(Debug, Clone, PartialEq)]
pub struct CrsRef {
    authority: String,
    code: u32,
    epoch: Option<f64>,
    vertical_datum: Option<String>,
    geoid_model: Option<String>,
}

#[wasm_bindgen]
impl CrsRef {
    #[wasm_bindgen(constructor)]
    pub fn new(authority: String, code: u32) -> CrsRef { ... }
    
    #[wasm_bindgen(getter)]
    pub fn authority(&self) -> String { ... }
    
    #[wasm_bindgen(getter)]
    pub fn code(&self) -> u32 { ... }
    
    #[wasm_bindgen(getter)]
    pub fn epoch(&self) -> Option<f64> { ... }
    
    #[wasm_bindgen(getter)]
    pub fn vertical_datum(&self) -> Option<String> { ... }
    
    #[wasm_bindgen(getter)]
    pub fn geoid_model(&self) -> Option<String> { ... }
}

/// Engineering Point (2D)
#[wasm_bindgen]
#[derive(Debug, Clone, PartialEq)]
pub struct EngineeringPoint {
    id: String,           // UUID
    x: f64,
    y: f64,
    crs: CrsRef,
    quality: GeometryQuality,
    accuracy: AccuracyMetadata,
    provenance: Provenance,
    attributes: JsValue,  // Serialized AttributeTable
}

#[wasm_bindgen]
impl EngineeringPoint {
    #[wasm_bindgen(constructor)]
    pub fn new(id: String, x: f64, y: f64, crs: CrsRef) -> EngineeringPoint { ... }
    
    #[wasm_bindgen(getter)]
    pub fn id(&self) -> String { ... }
    
    #[wasm_bindgen(getter)]
    pub fn x(&self) -> f64 { ... }
    
    #[wasm_bindgen(getter)]
    pub fn y(&self) -> f64 { ... }
    
    #[wasm_bindgen(getter)]
    pub fn crs(&self) -> CrsRef { ... }
    
    #[wasm_bindgen(getter)]
    pub fn quality(&self) -> GeometryQuality { ... }
    
    #[wasm_bindgen]
    pub fn to_geojson(&self) -> String { ... }
    
    #[wasm_bindgen]
    pub fn validate(&self) -> ValidationResult { ... }
}

/// Engineering LineString
#[wasm_bindgen]
#[derive(Debug, Clone, PartialEq)]
pub struct EngineeringLineString { ... }

/// Engineering Polygon
#[wasm_bindgen]
#[derive(Debug, Clone, PartialEq)]
pub struct EngineeringPolygon { ... }

/// Engineering TIN
#[wasm_bindgen]
#[derive(Debug, Clone, PartialEq)]
pub struct EngineeringTIN { ... }

/// Geometry Operations (static methods on a namespace object)
#[wasm_bindgen]
pub struct GeometryOps;

#[wasm_bindgen]
impl GeometryOps {
    /// Distance between two geometries
    #[wasm_bindgen]
    pub fn distance(a: &JsValue, b: &JsValue, tolerance: f64) -> Result<f64, JsValue> { ... }
    
    /// Area of polygon(s)
    #[wasm_bindgen]
    pub fn area(geom: &JsValue, tolerance: f64) -> Result<f64, JsValue> { ... }
    
    /// Perimeter of polygon(s)
    #[wasm_bindgen]
    pub fn perimeter(geom: &JsValue, tolerance: f64) -> Result<f64, JsValue> { ... }
    
    /// Length of line string
    #[wasm_bindgen]
    pub fn length(geom: &JsValue, tolerance: f64) -> Result<f64, JsValue> { ... }
    
    /// Intersection of two geometries
    #[wasm_bindgen]
    pub fn intersection(a: &JsValue, b: &JsValue, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Closest point on geometry to point
    #[wasm_bindgen]
    pub fn closest_point(geom: &JsValue, point: &JsValue, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Point in polygon test
    #[wasm_bindgen]
    pub fn point_in_polygon(point: &JsValue, polygon: &JsValue, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Polygon clipping (subject vs clipper)
    #[wasm_bindgen]
    pub fn polygon_clip(subject: &JsValue, clipper: &JsValue, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Boolean union
    #[wasm_bindgen]
    pub fn boolean_union(a: &JsValue, b: &JsValue, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Boolean difference
    #[wasm_bindgen]
    pub fn boolean_difference(a: &JsValue, b: &JsValue, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Buffer geometry
    #[wasm_bindgen]
    pub fn buffer(geom: &JsValue, distance: f64, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Offset curve
    #[wasm_bindgen]
    pub fn offset_curve(line: &JsValue, distance: f64, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Simplify geometry
    #[wasm_bindgen]
    pub fn simplify(geom: &JsValue, tolerance: f64) -> Result<JsValue, JsValue> { ... }
    
    /// Validate polygon
    #[wasm_bindgen]
    pub fn validate_polygon(polygon: &JsValue, tolerance: f64) -> Result<ValidationResult, JsValue> { ... }
    
    /// Detect self-intersections
    #[wasm_bindgen]
    pub fn detect_self_intersections(geom: &JsValue, tolerance: f64) -> Result<Vec<JsValue>, JsValue> { ... }
    
    /// Triangulate polygon (constrained Delaunay)
    #[wasm_bindgen]
    pub fn triangulate(polygon: &JsValue, breaklines: &[JsValue], tolerance: f64) -> Result<EngineeringTIN, JsValue> { ... }
    
    /// Interpolate elevation from TIN
    #[wasm_bindgen]
    pub fn tin_interpolate(tin: &EngineeringTIN, x: f64, y: f64) -> Result<f64, JsValue> { ... }
    
    /// Volume calculation (solid or surface vs reference)
    #[wasm_bindgen]
    pub fn volume(geom: &JsValue, reference: Option<&JsValue>, tolerance: f64) -> Result<f64, JsValue> { ... }
}

/// Coordinate Transformation
#[wasm_bindgen]
pub struct CoordinateTransformer;

#[wasm_bindgen]
impl CoordinateTransformer {
    #[wasm_bindgen(constructor)]
    pub fn new(source_crs: &CrsRef, target_crs: &CrsRef) -> Result<CoordinateTransformer, JsValue> { ... }
    
    /// Transform a single point
    #[wasm_bindgen]
    pub fn transform_point(&self, point: &EngineeringPoint) -> Result<EngineeringPoint, JsValue> { ... }
    
    /// Transform multiple points (batch)
    #[wasm_bindgen]
    pub fn transform_points(&self, points: &[EngineeringPoint]) -> Result<Vec<EngineeringPoint>, JsValue> { ... }
    
    /// Transform geometry (any type)
    #[wasm_bindgen]
    pub fn transform_geometry(&self, geom: &JsValue) -> Result<JsValue, JsValue> { ... }
    
    /// Get grid convergence at point (degrees)
    #[wasm_bindgen]
    pub fn grid_convergence(&self, point: &EngineeringPoint) -> Result<f64, JsValue> { ... }
}

/// TIN Builder (from point cloud + breaklines)
#[wasm_bindgen]
pub struct TinBuilder;

#[wasm_bindgen]
impl TinBuilder {
    #[wasm_bindgen(constructor)]
    pub fn new(crs: &CrsRef) -> TinBuilder { ... }
    
    /// Add point cloud (classified ground points)
    #[wasm_bindgen]
    pub fn add_points(&mut self, points: &[EngineeringPoint3D]) { ... }
    
    /// Add breaklines
    #[wasm_bindgen]
    pub fn add_breaklines(&mut self, breaklines: &[EngineeringBreakline]) { ... }
    
    /// Build TIN (constrained Delaunay)
    #[wasm_bindgen]
    pub fn build(&mut self, tolerance: f64) -> Result<EngineeringTIN, JsValue> { ... }
}

/// Validation Result for JS
#[wasm_bindgen]
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationResult {
    is_valid: bool,
    errors: Vec<ValidationError>,
    warnings: Vec<ValidationWarning>,
    checks_performed: Vec<String>,
}

#[wasm_bindgen]
impl ValidationResult {
    #[wasm_bindgen(getter)]
    pub fn is_valid(&self) -> bool { ... }
    
    #[wasm_bindgen(getter)]
    pub fn errors(&self) -> Vec<ValidationError> { ... }
    
    #[wasm_bindgen(getter)]
    pub fn warnings(&self) -> Vec<ValidationWarning> { ... }
    
    #[wasm_bindgen(getter)]
    pub fn checks_performed(&self) -> Vec<String> { ... }
}
```

### 6.2 TypeScript Bridge Extensions

```typescript
// src/engine/EngineeringGeometryEngine.ts (NEW)

import type { SceneMetrics } from './MasterPlanEngine'

export type GeometryQuality = 
  | 'VisualizationOnly'
  | 'Analytical'
  | 'EngineeringPendingValidation'
  | 'EngineeringValidated'
  | 'Rejected'

export type CrsRef = {
  authority: string
  code: number
  epoch?: number
  verticalDatum?: string
  geoidModel?: string
}

export type AccuracyMetadata = {
  horizontalRmse?: number
  verticalRmse?: number
  horizontalConfidence?: number
  verticalConfidence?: number
  source: 'GNSS' | 'TotalStation' | 'LiDAR' | 'Photogrammetry' | 'Digitized' | 'Calculated' | 'Unknown'
  validationDate?: string
  controlPointsUsed: number
  checkpointsUsed: number
}

export type Provenance = {
  sourceDataset: string
  sourceFeatureId?: string
  algorithm: string
  algorithmVersion: string
  parameters: Record<string, unknown>
  operator?: string
  timestamp: string
  parentFeatures: string[]
}

export type EngineeringPoint = {
  id: string
  x: number
  y: number
  crs: CrsRef
  quality: GeometryQuality
  accuracy: AccuracyMetadata
  provenance: Provenance
  attributes: Record<string, unknown>
}

export type EngineeringLineString = {
  id: string
  coords: Array<[number, number] | [number, number, number]>
  crs: CrsRef
  quality: GeometryQuality
  accuracy: AccuracyMetadata
  provenance: Provenance
  attributes: Record<string, unknown>
}

export type EngineeringPolygon = {
  id: string
  exterior: [number, number][]
  holes: [number, number][][]
  crs: CrsRef
  quality: GeometryQuality
  accuracy: AccuracyMetadata
  provenance: Provenance
  attributes: Record<string, unknown>
}

export type EngineeringTIN = {
  id: string
  vertices: [number, number, number][]
  triangles: [number, number, number][]
  breaklines: EngineeringBreakline[]
  crs: CrsRef
  quality: GeometryQuality
  accuracy: AccuracyMetadata
  provenance: Provenance
  attributes: Record<string, unknown>
}

export type ValidationResult = {
  isValid: boolean
  errors: ValidationError[]
  warnings: ValidationWarning[]
  checksPerformed: string[]
}

export type GeometryOps = {
  distance(a: unknown, b: unknown, tolerance: number): Promise<number>
  area(geom: unknown, tolerance: number): Promise<number>
  perimeter(geom: unknown, tolerance: number): Promise<number>
  length(geom: unknown, tolerance: number): Promise<number>
  intersection(a: unknown, b: unknown, tolerance: number): Promise<unknown>
  closestPoint(geom: unknown, point: unknown, tolerance: number): Promise<unknown>
  pointInPolygon(point: unknown, polygon: unknown, tolerance: number): Promise<{ inside: boolean; location: string }>
  polygonClip(subject: unknown, clipper: unknown, tolerance: number): Promise<unknown>
  booleanUnion(a: unknown, b: unknown, tolerance: number): Promise<unknown>
  booleanDifference(a: unknown, b: unknown, tolerance: number): Promise<unknown>
  buffer(geom: unknown, distance: number, tolerance: number): Promise<unknown>
  offsetCurve(line: unknown, distance: number, tolerance: number): Promise<unknown>
  simplify(geom: unknown, tolerance: number): Promise<unknown>
  validatePolygon(polygon: unknown, tolerance: number): Promise<ValidationResult>
  detectSelfIntersections(geom: unknown, tolerance: number): Promise<unknown[]>
  triangulate(polygon: unknown, breaklines: unknown[], tolerance: number): Promise<EngineeringTIN>
  tinInterpolate(tin: EngineeringTIN, x: number, y: number): Promise<number>
  volume(geom: unknown, reference?: unknown, tolerance: number): Promise<number>
}

export class EngineeringGeometryEngine {
  private wasm: EngineeringGeometryWasmApi | null = null
  
  async initialize(): Promise<string> { ... }
  
  // All operations with TS fallback where feasible
  async distance(a: unknown, b: unknown, tolerance = 1e-9): Promise<number> { ... }
  async area(geom: unknown, tolerance = 1e-9): Promise<number> { ... }
  // ... etc.
  
  // Coordinate transformation
  async createTransformer(sourceCrs: CrsRef, targetCrs: CrsRef): Promise<CoordinateTransformer> { ... }
  
  // TIN building
  async createTinBuilder(crs: CrsRef): Promise<TinBuilder> { ... }
}

export const engineeringGeometryEngine = new EngineeringGeometryEngine()
```

### 6.3 Geometry Worker Integration

```typescript
// src/workers/engineering-geometry.worker.ts (NEW)

import type { EngineeringPoint, EngineeringPolygon, ValidationResult } from '../engine/EngineeringGeometryEngine'

type Request = 
  | { type: 'distance'; id: number; a: unknown; b: unknown; tolerance: number }
  | { type: 'area'; id: number; geom: unknown; tolerance: number }
  | { type: 'intersection'; id: number; a: unknown; b: unknown; tolerance: number }
  | { type: 'validate'; id: number; polygon: unknown; tolerance: number }
  | { type: 'triangulate'; id: number; polygon: unknown; breaklines: unknown[]; tolerance: number }
  | { type: 'transform'; id: number; geom: unknown; sourceCrs: unknown; targetCrs: unknown }
  | { type: 'tin_build'; id: number; points: EngineeringPoint[]; breaklines: unknown[]; crs: unknown }

type Response = 
  | { id: number; ok: true; result: unknown }
  | { id: number; ok: false; error: string }

self.onmessage = async (event: MessageEvent<Request>) => {
  const { id, type, ...params } = event.data
  try {
    const { engineeringGeometryEngine } = await import('../engine/EngineeringGeometryEngine')
    await engineeringGeometryEngine.initialize()
    
    let result: unknown
    switch (type) {
      case 'distance':
        result = await engineeringGeometryEngine.distance(params.a, params.b, params.tolerance)
        break
      case 'area':
        result = await engineeringGeometryEngine.area(params.geom, params.tolerance)
        break
      // ... other operations
    }
    self.postMessage({ id, ok: true, result })
  } catch (error) {
    self.postMessage({ id, ok: false, error: error instanceof Error ? error.message : String(error) })
  }
}
```

---

## 7. Serialization Contracts

### 7.1 Engineering GeoJSON Extension

```json
{
  "type": "Feature",
  "id": "uuid-v7",
  "geometry": { ... },
  "properties": {
    "engineering": {
      "quality": "EngineeringValidated",
      "crs": { "authority": "EPSG", "code": 32638, "epoch": 2020.0, "verticalDatum": "EGM2008" },
      "accuracy": { "horizontalRmse": 0.02, "verticalRmse": 0.03, "source": "GNSS", "controlPointsUsed": 12, "checkpointsUsed": 5 },
      "provenance": { "sourceDataset": "survey-2024-03", "algorithm": "reconstruction", "algorithmVersion": "1.2.0", "timestamp": "2024-03-15T10:30:00Z" },
      "featureType": "BuildingFootprint",
      "attributes": { "buildingId": "B-101", "floors": 12, "use": "Residential" }
    }
  }
}
```

### 7.2 Binary Format (MPT3D Engineering Extension)

Extend `mpt-format` with engineering feature layers:
- `FeatureLayer` with `EngineeringFeatureTable` (columns: feature_id, quality, accuracy, provenance, attributes)
- Geometry in existing `MeshLayer`/`PointLayer` but referenced by feature_id
- Tile metadata includes CRS, vertical datum, quality summary

---

## 8. Integration with Existing Crates

### 8.1 `master-plan-core` → Delegation

```rust
// master-plan-core/src/lib.rs (MODIFIED)

use engineering_geometry::{EngineeringPolygon, EngineeringPoint, CrsRef, GeometryQuality, AccuracyMetadata, Provenance};

impl ProjectLayout {
    /// Convert to engineering polygons (grid cells → authoritative coordinates)
    pub fn to_engineering_polygons(&self, site_crs: &CrsRef, cell_m: f64) -> Vec<EngineeringPolygon> {
        self.buildings.iter().map(|b| {
            let footprint = geometry_engine::building_footprint(&b.kind);
            // Convert grid cells to engineering coordinates
            let exterior = footprint.points.iter().map(|[x, z]| {
                Point2D { x: (b.x as f64 + x / cell_m) * cell_m, y: (b.z as f64 + z / cell_m) * cell_m }
            }).collect();
            EngineeringPolygon {
                id: FeatureId(uuid::Uuid::parse_str(&b.id).unwrap_or(uuid::Uuid::nil())),
                exterior,
                holes: vec![],
                crs: site_crs.clone(),
                quality: GeometryQuality::Analytical, // Grid-based, not survey-validated
                accuracy: AccuracyMetadata::default(),
                provenance: Provenance::generated("master_plan_grid", "0.1.0"),
                attributes: AttributeTable::from_building(b),
            }
        }).collect()
    }
}
```

### 8.2 `geometry-engine` → Delegation

```rust
// geometry-engine/src/lib.rs (MODIFIED)

pub use engineering_geometry::{
    polygon_area,        // Re-export with engineering tolerance
    EngineeringPolygon,  // New type
    // ... 
};

// Keep existing API for backward compatibility
pub fn polygon_area(points: &[[f64; 2]]) -> f64 {
    engineering_geometry::operations::area::planar_polygon_area(points, tolerance::PLANAR)
}
```

### 8.3 `mpt-lod2` → Engineering Integration

- LoD2 reconstruction produces `EngineeringMultiSurface` (roof + walls) with `GeometryQuality::Analytical`
- Breaklines from reconstruction → `EngineeringBreakline` (Hard type for roof edges)
- Validation against survey → `GeometryQuality::EngineeringValidated` with accuracy metadata

---

## 9. Testing Strategy

### 9.1 Golden Geometry Tests

```rust
// engineering-geometry/tests/golden.rs

#[test]
fn unit_square_area() {
    let poly = EngineeringPolygon::from_exterior([
        [0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]
    ]);
    let area = operations::area::execute(&poly, Default::default()).unwrap();
    assert!((area - 100.0).abs() < 1e-9);
}

#[test]
fn known_building_footprint() {
    // 20m × 30m rectangle, known area = 600 m²
    let poly = rectangle(20.0, 30.0);
    let area = operations::area::execute(&poly, Default::default()).unwrap();
    assert!((area - 600.0).abs() < 1e-6);
}

#[test]
fn utm_zone_38n_round_trip() {
    let pt = EngineeringPoint3D::new(24.834, 46.68, 100.0, crs::WGS84);
    let transformer = CoordinateTransformer::new(&crs::WGS84, &crs::UTM_38N).unwrap();
    let projected = transformer.transform_point(&pt).unwrap();
    let back = transformer.inverse_transform_point(&projected).unwrap();
    assert!(pt.distance_3d(&back) < 1e-6);
}
```

### 9.2 WASM Integration Tests

```typescript
// src/engine/EngineeringGeometryEngine.test.ts

import { engineeringGeometryEngine } from './EngineeringGeometryEngine'

describe('Engineering Geometry WASM', () => {
  beforeAll(async () => {
    await engineeringGeometryEngine.initialize()
  })
  
  test('distance between two points', async () => {
    const a = createPoint(0, 0, EPSG_32638)
    const b = createPoint(10, 0, EPSG_32638)
    const dist = await engineeringGeometryEngine.distance(a, b, 1e-9)
    expect(dist).toBeCloseTo(10, 9)
  })
  
  test('polygon area', async () => {
    const poly = createPolygon([[0,0], [10,0], [10,10], [0,10], [0,0]], EPSG_32638)
    const area = await engineeringGeometryEngine.area(poly, 1e-9)
    expect(area).toBeCloseTo(100, 6)
  })
  
  test('coordinate transformation WGS84 -> UTM 38N', async () => {
    const pt = createPoint3D(24.834, 46.68, 100, EPSG_4326)
    const transformer = await engineeringGeometryEngine.createTransformer(EPSG_4326, EPSG_32638)
    const projected = await transformer.transformPoint(pt)
    expect(projected.x).toBeCloseTo(466800, 1) // Approximate
    expect(projected.y).toBeCloseTo(2753400, 1)
  })
})
```

---

## 10. Implementation Phases

| Phase | Crate | Deliverables | Dependencies |
|-------|-------|--------------|--------------|
| **M1** | `engineering-geometry` | Primitives, geometries, validation, core ops (distance, area, intersection, buffer, boolean) | `geo-types`, `geo`, `rstar`, `proj` (optional for now) |
| **M1** | `wasm-bindings` | WASM exports for all M1 types + ops | `engineering-geometry` |
| **M1** | `engineering-spatial` | CRS management, PROJ integration, transformation, grid convergence | `engineering-geometry`, `proj` |
| **M2** | `wasm-bindings` | `CoordinateTransformer`, `CrsRef` WASM exports | `engineering-spatial` |
| **M3** | `engineering-terrain` | TIN, breaklines, contours, slope/aspect, surface interpolation, volume | `engineering-geometry`, `engineering-spatial` |
| **M3** | `wasm-bindings` | `TinBuilder`, `EngineeringTIN`, terrain ops | `engineering-terrain` |
| **M4** | `engineering-validation` | Geometry validator, survey checkpoint comparison, RMSE, quality reports | All above |
| **M5** | `engineering-features` | Feature extraction (parcels, roads, buildings), CAD tools | All above |
| **M6** | `engineering-io` | GeoJSON, DXF, LandXML, LAS/LAZ, IFC import/export | All above |

---

## 11. Migration Strategy for Existing Code

1. **Add new crates** alongside existing ones (no breaking changes)
2. **Implement delegation** in `master-plan-core`, `geometry-engine`, `spatial-engine` to new crates
3. **Extend WASM bindings** with new engineering APIs (versioned)
4. **Update TypeScript bridge** with new `EngineeringGeometryEngine` class
5. **Connect geometry worker** to new engineering operations
6. **Add engineering UI mode** (separate from editor/showcase)
7. **Gradually migrate** editor workflows to use engineering geometry (free placement → coordinate-based)
8. **Deprecate** old APIs only after full migration and test coverage

---

## 12. Open Questions

1. **PROJ crate WASM support** — `proj` crate uses C library; may need `proj-wasm` or compile PROJ to WASM separately
2. **Robust predicates** — Use `robust` crate (Shewchuk) for orientation/incircle tests in triangulation
3. **Constrained Delaunay** — `delaunay` crate doesn't support constraints; may need `triangulation` or custom implementation
4. **AttributeTable WASM serialization** — Use `serde_json::Value` for flexibility, or define fixed schema
5. **Large geometry transfer** — Use `wasm-bindgen` `Vec<u8>` for binary geometry (like MPT3D) instead of JSON for performance

---

*End of Architecture Document*