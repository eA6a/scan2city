# Geospatial Reference Architecture

**Project:** Cityscape Master Plan Builder — Engineering Transformation  
**Status:** Design Document (Pre-Implementation)  
**Based On:** `engineering_transformation_audit.md`, `engineering_geometry_architecture.md`  

---

## 1. Coordinate Reference System (CRS) Model

### 1.1 CRS Type Hierarchy

```rust
// engineering-spatial/src/crs.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CrsType {
    /// Geographic (lat/lon/height) — e.g., WGS84 (EPSG:4326), NAD83 (EPSG:4269)
    Geographic(GeographicCrs),
    
    /// Projected (easting/northing/elevation) — e.g., UTM zones, State Plane, NZTM2000
    Projected(ProjectedCrs),
    
    /// Geocentric (X/Y/Z from Earth center) — e.g., WGS84 geocentric (EPSG:4978)
    Geocentric(GeocentricCrs),
    
    /// Local Engineering (site calibration) — arbitrary origin, orientation, scale
    LocalEngineering(LocalEngineeringCrs),
    
    /// Compound (horizontal + vertical) — e.g., NZGD2000 + NZVD2016
    Compound(CompoundCrs),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeographicCrs {
    pub authority: String,      // "EPSG"
    pub code: u32,              // 4326, 4269, etc.
    pub name: String,           // "WGS 84"
    pub datum: HorizontalDatum,
    pub prime_meridian: PrimeMeridian,
    pub unit: AngularUnit,      // degree, grad, radian
    pub axis_order: AxisOrder,  // LatLon, LonLat
    pub epoch: Option<f64>,     // For dynamic datums (ITRF2020@2020.0)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectedCrs {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub base_geographic_crs: GeographicCrs,
    pub projection: Projection,
    pub unit: LinearUnit,       // metre, foot, US survey foot
    pub axis_order: AxisOrder,  // EastingNorthing, NorthingEasting
    pub epoch: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeocentricCrs {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub datum: HorizontalDatum,
    pub unit: LinearUnit,
    pub axis_order: AxisOrder,  // XYZ, ZXY, etc.
    pub epoch: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalEngineeringCrs {
    pub name: String,
    pub description: String,
    pub origin: LocalOrigin,        // Reference point in parent CRS
    pub orientation: f64,           // Rotation from parent grid north (degrees)
    pub scale: f64,                 // Scale factor (1.0 = no distortion)
    pub parent_crs: Box<CrsType>,   // Usually a ProjectedCrs
    pub vertical_datum: Option<VerticalDatum>,
    pub epoch: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompoundCrs {
    pub horizontal: Box<CrsType>,   // Geographic or Projected
    pub vertical: VerticalCrs,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalCrs {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub datum: VerticalDatum,
    pub unit: LinearUnit,
    pub axis_direction: VerticalAxisDirection, // Up, Down
}
```

### 1.2 Datum Definitions

```rust
// engineering-spatial/src/datum.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HorizontalDatum {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub ellipsoid: Ellipsoid,
    pub realization: Option<String>, // "G1762", "G2139" for WGS84
    pub is_dynamic: bool,
    pub plate: Option<String>,       // "Pacific", "North American", etc.
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalDatum {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub type_: VerticalDatumType,
    pub realization: Option<String>, // "EGM2008", "NAVD88", "NZVD2016"
    pub geoid_model: Option<String>, // "egm08_25", "geoid18", "nzgeoid2016"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerticalDatumType {
    Geoidal,      // Mean sea level / geoid
    Orthometric,  // Heights above geoid
    Ellipsoidal,  // Heights above ellipsoid (GNSS native)
    Tidal,        // Chart datum, LAT, MSL
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ellipsoid {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub semi_major_axis: f64,    // metres
    pub inverse_flattening: f64, // 1/f
}
```

### 1.3 Projection Definitions

```rust
// engineering-spatial/src/projection.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Projection {
    pub method: ProjectionMethod,
    pub parameters: HashMap<String, f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectionMethod {
    // Transverse Mercator family
    TransverseMercator,           // Gauss-Krüger
    UniversalTransverseMercator,  // UTM
    HotineObliqueMercator,        // RSO, etc.
    LambertConformalConic,        // 1SP, 2SP
    LambertAzimuthalEqualArea,
    AlbersEqualArea,
    Stereographic,                // Polar, Oblique
    Mercator,                     // 1SP, 2SP
    ObliqueMercator,
    CassiniSoldner,
    Krovak,
    // Add as needed
}

impl ProjectionMethod {
    pub fn required_parameters(&self) -> Vec<&'static str> {
        match self {
            ProjectionMethod::TransverseMercator => vec![
                "latitude_of_origin",
                "central_meridian",
                "scale_factor",
                "false_easting",
                "false_northing",
            ],
            ProjectionMethod::UniversalTransverseMercator => vec![
                "zone", "hemisphere", // Derived to standard params
            ],
            ProjectionMethod::LambertConformalConic => vec![
                "latitude_of_origin",
                "central_meridian",
                "standard_parallel_1",
                "standard_parallel_2",
                "false_easting",
                "false_northing",
            ],
            // ...
            _ => vec![],
        }
    }
}
```

---

## 2. Coordinate Transformation Architecture

### 2.1 PROJ Integration Strategy

```rust
// engineering-spatial/src/transform.rs

use proj::{Proj, TransformError};

/// High-level coordinate transformer using PROJ
pub struct CoordinateTransformer {
    proj: Proj,
    source_crs: CrsDefinition,
    target_crs: CrsDefinition,
    /// Whether to apply grid convergence correction for local engineering frames
    apply_grid_convergence: bool,
}

impl CoordinateTransformer {
    /// Create from CRS definitions (WKT, PROJ string, or authority:code)
    pub fn new(source: &CrsDefinition, target: &CrsDefinition) -> Result<Self, TransformError> {
        let source_proj = source.to_proj_string()?;
        let target_proj = target.to_proj_string()?;
        let pipeline = format!("+proj=pipeline +step +proj=unitconvert +xy_in=deg +xy_out=rad +step +init={} +step +inv +init={}", source_proj, target_proj);
        let proj = Proj::new(&pipeline)?;
        Ok(Self { proj, source_crs: source.clone(), target_crs: target.clone(), apply_grid_convergence: false })
    }
    
    /// Transform a single 2D/3D coordinate
    pub fn transform(&self, coord: &Coordinate) -> Result<Coordinate, TransformError> {
        let mut xyz = match coord {
            Coordinate::XY(x, y) => [*x, *y, 0.0],
            Coordinate::XYZ(x, y, z) => [*x, *y, *z],
        };
        self.proj.transform(&mut xyz)?;
        Ok(match coord {
            Coordinate::XY(_, _) => Coordinate::XY(xyz[0], xyz[1]),
            Coordinate::XYZ(_, _, _) => Coordinate::XYZ(xyz[0], xyz[1], xyz[2]),
        })
    }
    
    /// Batch transform (more efficient)
    pub fn transform_batch(&self, coords: &[Coordinate]) -> Result<Vec<Coordinate>, TransformError> {
        coords.iter().map(|c| self.transform(c)).collect()
    }
    
    /// Get grid convergence at a point (degrees clockwise from true north to grid north)
    pub fn grid_convergence(&self, coord: &Coordinate) -> Result<f64, TransformError> {
        // Use PROJ's geodetic convergence calculation
        let geod = Proj::new("+proj=geod +ellps=WGS84")?;
        let (lat, lon) = self.to_geographic(coord)?;
        let (_, _, conv) = geod.geod_inverse(lat, lon, lat + 1e-6, lon)?;
        Ok(conv.to_degrees())
    }
    
    /// Get point scale factor at a point
    pub fn point_scale_factor(&self, coord: &Coordinate) -> Result<f64, TransformError> { ... }
}
```

### 2.2 CRS Definition Sources

| Source | Format | Example |
|--------|--------|---------|
| EPSG Registry | Authority:Code | `EPSG:32638` (UTM 38N) |
| PROJ String | `+proj=utm +zone=38 +datum=WGS84` | Legacy projects |
| WKT 1 (ESRI) | `PROJCS["WGS 84 / UTM zone 38N",...]` | Shapefile .prj |
| WKT 2 (ISO 19162) | `PROJCRS["WGS 84 / UTM zone 38N",...]` | Modern standards |
| GeoTIFF Keys | VLR 34735 | LAS/GeoTIFF files |
| LAS WKT | VLR 2112 | LiDAR files |
| Custom | Local calibration parameters | Site engineering |

### 2.3 Transformation Metadata (Provenance)

```rust
// engineering-spatial/src/transform_metadata.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformationMetadata {
    pub source_crs: CrsDefinition,
    pub target_crs: CrsDefinition,
    pub method: TransformationMethod,
    pub area_of_use: Option<BoundingBox>, // Validity area
    pub accuracy: TransformationAccuracy,
    pub grid_convergence_applied: bool,
    pub vertical_transformation: Option<VerticalTransformation>,
    pub timestamp: DateTime<Utc>,
    pub software: String, // "PROJ 9.4.0 via engineering-spatial 0.1.0"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransformationMethod {
    Direct,           // Same datum, projection change only
    Helmert7Param,    // 7-parameter (dx, dy, dz, rx, ry, rz, scale)
    Helmert3Param,    // 3-parameter (dx, dy, dz) — approximate
    Molodensky,       // Molodensky/Badekas
    GridShift,        // NTv2, NADCON, etc. (high accuracy)
    GeoidModel,       // Vertical only (EGM2008, geoid18, etc.)
    Compound,         // Horizontal + vertical
    LocalCalibration, // Site-specific (least-squares fit)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformationAccuracy {
    pub horizontal_rmse: Option<f64>, // metres
    pub vertical_rmse: Option<f64>,   // metres
    pub source: AccuracySource,
}
```

---

## 3. Three-Tier Coordinate System

### 3.1 Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                    AUTHORITATIVE GEOSPATIAL COORDINATES         │
│  • CRS-referenced (EPSG:XXXX)                                   │
│  • Survey-grade accuracy metadata                               │
│  • Datum, epoch, geoid model documented                         │
│  • Source: GNSS, total station, LiDAR, photogrammetry           │
│  • Immutable once validated                                     │
└─────────────────────┬───────────────────────────────────────────┘
                      │ CoordinateTransformation (PROJ)
                      │ + Metadata (provenance, accuracy)
                      ▼
┌─────────────────────────────────────────────────────────────────┐
│                   PROJECT ENGINEERING COORDINATES               │
│  • Local engineering CRS (site calibration)                     │
│  • Origin = project benchmark / control point                   │
│  • Orientation = true north or grid north (documented)          │
│  • Units = metres (or feet)                                     │
│  • Used for: design, construction, QA/QC, volumes              │
│  • All engineering features reference this                      │
└─────────────────────┬───────────────────────────────────────────┘
                      │ LocalEngineeringCrs transformation
                      │ (origin shift, rotation, scale)
                      ▼
┌─────────────────────────────────────────────────────────────────┐
│                     LOCAL RENDERING COORDINATES                 │
│  • Three.js scene units (metres from scene origin)              │
│  • Origin = arbitrary (e.g., first building, grid center)       │
│  • No CRS, no accuracy claims                                   │
│  • Used ONLY for visualization                                  │
│  • Derived from Project Engineering Coordinates at render time  │
└─────────────────────────────────────────────────────────────────┘
```

### 3.2 Coordinate Flow in Application

```typescript
// src/engine/CoordinateManager.ts (NEW)

export class CoordinateManager {
  // Authoritative CRS (from project site metadata or survey data)
  private authoritativeCrs: CrsRef
  
  // Project engineering CRS (derived from authoritative + site calibration)
  private projectCrs: LocalEngineeringCrs
  
  // Rendering origin (Three.js scene origin in project coordinates)
  private renderingOrigin: { x: number; y: number; z: number }
  
  // Transformers
  private authoritativeToProject: CoordinateTransformer
  private projectToRendering: Matrix4  // Simple affine
  
  /**
   * Convert authoritative (survey) coordinates → project engineering coordinates
   */
  authoritativeToProject(point: AuthoritativePoint): ProjectPoint { ... }
  
  /**
   * Convert project engineering coordinates → rendering (Three.js) coordinates
   */
  projectToRendering(point: ProjectPoint): THREE.Vector3 { ... }
  
  /**
   * Convert rendering coordinates → project engineering coordinates (for picking)
   */
  renderingToProject(vector: THREE.Vector3): ProjectPoint { ... }
  
  /**
   * Convert project engineering coordinates → authoritative (for export)
   */
  projectToAuthoritative(point: ProjectPoint): AuthoritativePoint { ... }
  
  /**
   * Get grid convergence at project point (for true north display)
   */
  gridConvergenceAt(point: ProjectPoint): number { ... }
  
  /**
   * Get scale factor at project point (for distance correction)
   */
  scaleFactorAt(point: ProjectPoint): number { ... }
}
```

### 3.3 UI Representation

```typescript
// src/ui/CoordinateInspector.tsx (NEW)

export function CoordinateInspector({ 
  point, 
  coordinateManager 
}: { 
  point: ProjectPoint | AuthoritativePoint
  coordinateManager: CoordinateManager
}) {
  const [mode, setMode] = useState<'authoritative' | 'project' | 'rendering'>('project')
  
  const coords = useMemo(() => {
    switch (mode) {
      case 'authoritative':
        return coordinateManager.projectToAuthoritative(point)
      case 'project':
        return point // Already in project coords
      case 'rendering':
        return coordinateManager.projectToRendering(point)
    }
  }, [point, mode, coordinateManager])
  
  return (
    <div className="coordinate-inspector">
      <ModeToggle value={mode} onChange={setMode} options={[
        { value: 'authoritative', label: 'Authoritative (CRS)', desc: 'Survey-grade, EPSG-referenced' },
        { value: 'project', label: 'Project Engineering', desc: 'Local site coordinates, true north' },
        { value: 'rendering', label: 'Rendering (Three.js)', desc: 'Scene units, visualization only' },
      ]} />
      
      <CoordinateDisplay>
        <CoordinateRow label="Easting / X" value={coords.x} unit={mode === 'authoritative' ? '°' : 'm'} />
        <CoordinateRow label="Northing / Y" value={coords.y} unit={mode === 'authoritative' ? '°' : 'm'} />
        <CoordinateRow label="Elevation / Z" value={coords.z} unit="m" />
        {mode === 'authoritative' && (
          <>
            <CoordinateRow label="CRS" value={coords.crs?.code} />
            <CoordinateRow label="Horizontal RMSE" value={coords.accuracy?.horizontalRmse} unit="m" />
            <CoordinateRow label="Vertical RMSE" value={coords.accuracy?.verticalRmse} unit="m" />
          </>
        )}
        {mode === 'project' && (
          <CoordinateRow label="Grid Convergence" value={coordinateManager.gridConvergenceAt(point)} unit="°" />
        )}
      </CoordinateDisplay>
    </div>
  )
}
```

---

## 4. Survey Control Data Model

### 4.1 Control Points

```rust
// engineering-spatial/src/survey_control.rs

/// Survey control point (known position, used for calibration)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlPoint {
    pub id: FeatureId,
    pub name: String,              // "BM-101", "CP-001"
    pub point_type: ControlPointType,
    pub coordinate: EngineeringPoint3D, // In authoritative CRS
    pub accuracy: AccuracyMetadata,
    pub monumentation: Monumentation,
    pub history: Vec<ControlPointObservation>,
    pub metadata: ControlPointMetadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlPointType {
    Horizontal,      // 2D position only
    Vertical,        // Elevation only
    HorizontalVertical, // 3D
    GNSSBase,        // GNSS reference station
    CheckPoint,      // Independent checkpoint (not used in adjustment)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Monumentation {
    pub type_: MonumentType,
    pub description: String,
    pub photos: Vec<String>, // URLs or paths
    pub access_notes: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonumentType {
    ConcreteMonument,
    BrassCap,
    IronPin,
    PKNail,
    ChiseledMark,
    GNSSAntenna,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlPointObservation {
    pub date: DateTime<Utc>,
    pub observer: String,
    pub instrument: String,
    pub method: ObservationMethod,
    pub coordinate: EngineeringPoint3D,
    pub residuals: Option<Residuals>,
    pub adjusted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObservationMethod {
    GNSS_RTK,
    GNSS_PPK,
    GNSS_Static,
    TotalStation,
    Level,
    LiDAR,
    Photogrammetry,
    Digitized,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Residuals {
    pub horizontal: f64,   // metres
    pub vertical: f64,     // metres
    pub standardized: f64, // Sigma
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlPointMetadata {
    pub source_dataset: String,
    pub project: String,
    pub surveyor: String,
    pub license_number: Option<String>,
    pub date_established: DateTime<Utc>,
    pub last_verified: Option<DateTime<Utc>>,
    pub status: ControlPointStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlPointStatus {
    Active,
    Disturbed,
    Destroyed,
    Unverified,
}
```

### 4.2 Independent Checkpoints

```rust
/// Independent checkpoint — NOT used in adjustment, ONLY for validation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckPoint {
    pub id: FeatureId,
    pub name: String,
    pub coordinate: EngineeringPoint3D, // "True" position (higher accuracy)
    pub accuracy: AccuracyMetadata,      // Higher than control points
    pub source: CheckPointSource,
    pub observation_date: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckPointSource {
    HigherOrderSurvey,    // e.g., NGS control, CORS
    IndependentGNSS,      // Separate GNSS session
    IndependentLevel,     // Separate level run
    LiDARGroundControl,   // LiDAR ground survey
    PhotogrammetryGCPs,   // Photo-identified GCPs
}
```

### 4.3 Survey Adjustment (Future)

```rust
// engineering-spatial/src/adjustment.rs (Future)

/// Least-squares adjustment result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdjustmentResult {
    pub adjusted_coordinates: HashMap<FeatureId, EngineeringPoint3D>,
    pub covariance_matrix: CovarianceMatrix,
    pub residuals: Vec<ObservationResidual>,
    pub statistics: AdjustmentStatistics,
    pub quality: AdjustmentQuality,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdjustmentStatistics {
    pub degrees_of_freedom: usize,
    pub chi_square_test: ChiSquareTest,
    pub reference_variance: f64,
    pub estimated_variance_factor: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChiSquareTest {
    pub value: f64,
    pub critical_value: f64,
    pub passed: bool,
    pub confidence: f64, // 0.95, 0.99
}
```

---

## 5. Vertical Reference System

### 5.1 Geoid Models

| Model | Region | Accuracy | Format | Integration |
|-------|--------|----------|--------|-------------|
| EGM2008 | Global | ~0.5m | .gtx, .tif | PROJ built-in |
| EGM96 | Global | ~1m | .gtx | PROJ built-in |
| GEOID18 | USA | ~2cm | .bin | PROJ + `geoid18` grid |
| GEOID12B | USA | ~2cm | .bin | PROJ + `geoid12b` grid |
| NZGeoid2016 | New Zealand | ~3cm | .gtx | PROJ + LINZ grid |
| AUSGeoid2020 | Australia | ~4cm | .tif | PROJ + GA grid |
| Custom | Project site | Variable | .gtx, .tif, .bin | User-provided |

### 5.2 Vertical Transformation

```rust
// engineering-spatial/src/vertical.rs

pub struct VerticalTransformer {
    geoid_model: Option<GeoidGrid>,
    source_vertical_crs: VerticalCrs,
    target_vertical_crs: VerticalCrs,
}

impl VerticalTransformer {
    /// Ellipsoidal height → Orthometric height (H = h - N)
    pub fn ellipsoidal_to_orthometric(&self, lat: f64, lon: f64, h: f64) -> Result<f64, VerticalError> {
        let n = self.geoid_model.as_ref().ok_or(VerticalError::NoGeoidModel)?.interpolate(lat, lon)?;
        Ok(h - n)
    }
    
    /// Orthometric height → Ellipsoidal height (h = H + N)
    pub fn orthometric_to_ellipsoidal(&self, lat: f64, lon: f64, H: f64) -> Result<f64, VerticalError> {
        let n = self.geoid_model.as_ref().ok_or(VerticalError::NoGeoidModel)?.interpolate(lat, lon)?;
        Ok(H + n)
    }
    
    /// Transform between vertical datums (e.g., NAVD88 → NGVD29)
    pub fn transform_vertical_datum(&self, coord: &Coordinate, from: &VerticalCrs, to: &VerticalCrs) -> Result<Coordinate, VerticalError> {
        // Use PROJ vertical transformation pipelines
        // e.g., +proj=vgridshift +grids=geoid18.gtx
    }
}
```

### 5.3 Elevation Metadata on Features

```rust
// Every engineering feature with elevation MUST include:
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElevationMetadata {
    pub height_type: HeightType,
    pub vertical_crs: VerticalCrs,
    pub geoid_model: Option<String>,
    pub vertical_accuracy: Option<f64>, // RMSE
    pub derivation: ElevationDerivation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeightType {
    Ellipsoidal,    // h (GNSS native)
    Orthometric,    // H (above geoid/MSL)
    Normal,         // H* (above quasi-geoid)
    Dynamic,        // Geopotential
    ChartDatum,     // LAT, MLLW, etc.
    Local,          // Arbitrary local datum
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElevationDerivation {
    GNSS,              // Direct GNSS observation
    Leveling,          // Spirit level / digital level
    LiDAR,             // Airborne/mobile LiDAR
    Photogrammetry,    // Dense matching
    Ifsar,             // Interferometric SAR
    DTMInterpolation,  // Interpolated from surface
    DesignGrade,       // Engineering design elevation
    Unknown,
}
```

---

## 6. Local Engineering Coordinate Systems

### 6.1 Site Calibration

```rust
// engineering-spatial/src/local_calibration.rs

/// Site calibration: establishes LocalEngineeringCrs from control points
pub struct SiteCalibration {
    pub project_name: String,
    pub authoritative_crs: CrsDefinition,
    pub control_points: Vec<ControlPoint>, // In authoritative CRS
    pub local_origin: LocalOrigin,          // Chosen control point
    pub orientation: OrientationMethod,
    pub scale_method: ScaleMethod,
    pub residuals: CalibrationResiduals,
    pub quality: CalibrationQuality,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalOrigin {
    pub control_point_id: FeatureId,
    pub authoritative_coord: EngineeringPoint3D,
    pub local_coord: Point3D, // Usually (0, 0, 0) or (E0, N0, Z0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrientationMethod {
    TrueNorth,           // Align to true north (from grid convergence)
    GridNorth,           // Align to projected grid north
    ControlLine,         // Align to line between two control points
    ExistingSite,        // Match existing local grid
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScaleMethod {
    None,                // 1:1 (no scale factor)
    SinglePoint,         // Scale at origin only
    MultiPoint,          // Least-squares from multiple control points
    ProjectionScale,     // Use projection's point scale factor
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationResiduals {
    pub horizontal_rms: f64,
    pub vertical_rms: f64,
    pub max_horizontal: f64,
    pub max_vertical: f64,
    pub per_point: Vec<PointResidual>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PointResidual {
    pub point_id: FeatureId,
    pub horizontal: f64,
    pub vertical: f64,
}
```

### 6.2 Local CRS Definition

```rust
impl LocalEngineeringCrs {
    /// Create from site calibration
    pub fn from_calibration(cal: &SiteCalibration) -> Self {
        let origin = cal.local_origin;
        let rotation = match cal.orientation {
            OrientationMethod::TrueNorth => {
                // Compute grid convergence at origin
                let tm = cal.authoritative_crs.as_transverse_mercator().unwrap();
                tm.grid_north_bearing(origin.authoritative_coord.x, origin.authoritative_coord.y)
            }
            OrientationMethod::GridNorth => 0.0,
            OrientationMethod::ControlLine => {
                // Angle from control point 1 to 2
                let p1 = &cal.control_points[0];
                let p2 = &cal.control_points[1];
                (p2.coordinate.y - p1.coordinate.y).atan2(p2.coordinate.x - p1.coordinate.x).to_degrees()
            }
            OrientationMethod::ExistingSite => 0.0, // User provides
        };
        
        let scale = match cal.scale_method {
            ScaleMethod::None => 1.0,
            ScaleMethod::ProjectionScale => {
                // Average point scale factor at control points
                cal.control_points.iter().map(|cp| {
                    cal.authoritative_crs.point_scale_factor(&cp.coordinate).unwrap_or(1.0)
                }).sum::<f64>() / cal.control_points.len() as f64
            }
            _ => 1.0, // Computed from residuals
        };
        
        Self {
            name: format!("{}_Local", cal.project_name),
            description: format!("Site calibration for {}", cal.project_name),
            origin: origin.clone(),
            orientation: rotation,
            scale,
            parent_crs: Box::new(cal.authoritative_crs.clone().into()),
            vertical_datum: cal.authoritative_crs.vertical_datum().cloned(),
            epoch: cal.authoritative_crs.epoch(),
        }
    }
}
```

---

## 7. Integration with Existing Code

### 7.1 Current CRS Handling (`mpt-convert::geo`)

```rust
// Current: Tm struct for Transverse Mercator only
// Target: Full CRS hierarchy with PROJ integration

// mpt-convert/src/geo.rs (CURRENT)
pub struct Tm { ... } // Krüger n-series implementation

// engineering-spatial/src/crs.rs (NEW)
pub enum CrsType { Geographic, Projected, Geocentric, LocalEngineering, Compound }

// Migration:
// 1. Keep Tm for high-precision TM calculations (Karney n-series)
// 2. Wrap PROJ for all other projections and datum shifts
// 3. Use Tm internally for UTM/NZTM where Karney is more accurate than PROJ
// 4. Expose unified CoordinateTransformer via WASM
```

### 7.2 Project Site Metadata (`src/lib/osm.ts`)

```typescript
// Current: SiteMeta has lat, lon, rotation, cellMeters
// Target: Full CRS + site calibration

export interface SiteMeta {
  id: string
  label: string
  area: string
  lat: number
  lon: number
  rotation: number      // Degrees from true north to grid north
  cellMeters: number
  
  // NEW: Authoritative CRS
  crs?: {
    authority: string   // "EPSG"
    code: number        // 32638
    epoch?: number      // 2020.0
    verticalDatum?: string
    geoidModel?: string
  }
  
  // NEW: Site calibration (if different from CRS)
  calibration?: {
    origin: { lat: number; lon: number; elevation: number }
    orientation: 'TrueNorth' | 'GridNorth' | 'ControlLine'
    controlPoints: Array<{
      id: string
      lat: number
      lon: number
      elevation: number
      localX: number
      localY: number
      localZ: number
    }>
  }
}
```

---

## 8. WASM API for Coordinate Operations

```rust
// wasm-bindings/src/spatial.rs (NEW EXPORTS)

#[wasm_bindgen]
pub struct CrsDefinition {
    wkt: String,
    authority: String,
    code: u32,
}

#[wasm_bindgen]
impl CrsDefinition {
    #[wasm_bindgen(constructor)]
    pub fn from_authority_code(authority: String, code: u32) -> Result<CrsDefinition, JsValue> { ... }
    
    #[wasm_bindgen(constructor)]
    pub fn from_wkt(wkt: String) -> Result<CrsDefinition, JsValue> { ... }
    
    #[wasm_bindgen(constructor)]
    pub fn from_proj_string(proj: String) -> Result<CrsDefinition, JsValue> { ... }
    
    #[wasm_bindgen(getter)]
    pub fn authority(&self) -> String { ... }
    
    #[wasm_bindgen(getter)]
    pub fn code(&self) -> u32 { ... }
    
    #[wasm_bindgen(getter)]
    pub fn wkt(&self) -> String { ... }
    
    #[wasm_bindgen]
    pub fn is_projected(&self) -> bool { ... }
    
    #[wasm_bindgen]
    pub fn is_geographic(&self) -> bool { ... }
    
    #[wasm_bindgen]
    pub fn is_compound(&self) -> bool { ... }
    
    #[wasm_bindgen]
    pub fn vertical_datum(&self) -> Option<String> { ... }
    
    #[wasm_bindgen]
    pub fn geoid_model(&self) -> Option<String> { ... }
}

#[wasm_bindgen]
pub struct CoordinateTransformer;

#[wasm_bindgen]
impl CoordinateTransformer {
    #[wasm_bindgen(constructor)]
    pub fn new(source: &CrsDefinition, target: &CrsDefinition) -> Result<CoordinateTransformer, JsValue> { ... }
    
    #[wasm_bindgen]
    pub fn transform_point(&self, x: f64, y: f64, z: Option<f64>) -> Result<TransformedPoint, JsValue> { ... }
    
    #[wasm_bindgen]
    pub fn transform_points(&self, coords: &[f64]) -> Result<Vec<TransformedPoint>, JsValue> { ... }
    // coords: [x1, y1, z1?, x2, y2, z2?, ...]
    
    #[wasm_bindgen]
    pub fn grid_convergence(&self, x: f64, y: f64) -> Result<f64, JsValue> { ... }
    
    #[wasm_bindgen]
    pub fn point_scale_factor(&self, x: f64, y: f64) -> Result<f64, JsValue> { ... }
    
    #[wasm_bindgen]
    pub fn transformation_metadata(&self) -> TransformationMetadata { ... }
}

#[wasm_bindgen]
pub struct TransformedPoint {
    x: f64,
    y: f64,
    z: Option<f64>,
    metadata: TransformationMetadata,
}

#[wasm_bindgen]
impl TransformedPoint {
    #[wasm_bindgen(getter)]
    pub fn x(&self) -> f64 { ... }
    #[wasm_bindgen(getter)]
    pub fn y(&self) -> f64 { ... }
    #[wasm_bindgen(getter)]
    pub fn z(&self) -> Option<f64> { ... }
    #[wasm_bindgen(getter)]
    pub fn metadata(&self) -> TransformationMetadata { ... }
}

#[wasm_bindgen]
pub struct SiteCalibrationBuilder;

#[wasm_bindgen]
impl SiteCalibrationBuilder {
    #[wasm_bindgen(constructor)]
    pub fn new(authoritative_crs: &CrsDefinition) -> SiteCalibrationBuilder { ... }
    
    #[wasm_bindgen]
    pub fn add_control_point(&mut self, id: String, auth_x: f64, auth_y: f64, auth_z: f64, local_x: f64, local_y: f64, local_z: f64) { ... }
    
    #[wasm_bindgen]
    pub fn set_orientation(&mut self, method: OrientationMethod, params: JsValue) { ... }
    
    #[wasm_bindgen]
    pub fn set_scale_method(&mut self, method: ScaleMethod) { ... }
    
    #[wasm_bindgen]
    pub fn compute(&self) -> Result<LocalEngineeringCrs, JsValue> { ... }
    
    #[wasm_bindgen]
    pub fn residuals(&self) -> CalibrationResiduals { ... }
}
```

---

## 9. Testing Strategy

### 9.1 CRS Round-Trip Tests

```rust
#[test]
fn wgs84_to_utm38n_round_trip() {
    let transformer = CoordinateTransformer::new(&crs::WGS84, &crs::UTM_38N).unwrap();
    let pt = Coordinate::XYZ(46.68, 24.834, 100.0); // lon, lat, h
    let projected = transformer.transform(&pt).unwrap();
    let back = CoordinateTransformer::new(&crs::UTM_38N, &crs::WGS84).unwrap().transform(&projected).unwrap();
    assert!(pt.distance(&back) < 1e-9);
}

#[test]
fn nztm2000_linz_validation() {
    let transformer = CoordinateTransformer::new(&crs::WGS84, &crs::NZTM2000).unwrap();
    let (e, n) = transformer.transform(&Coordinate::XY(173.0, 0.0)).unwrap().xy();
    assert!((e - 1_600_000.0).abs() < 1e-3);
    assert!((n - 10_000_000.0).abs() < 1e-3);
}

#[test]
fn grid_convergence_sign() {
    // East of central meridian in north: grid north is east of true north
    let utm38n = CoordinateTransformer::new(&crs::WGS84, &crs::UTM_38N).unwrap();
    let conv = utm38n.grid_convergence(46.68, 24.834).unwrap();
    assert!(conv > 0.0);
    
    // Southern hemisphere east of meridian: opposite sign
    let nztm = CoordinateTransformer::new(&crs::WGS84, &crs::NZTM2000).unwrap();
    let conv = nztm.grid_convergence(175.0, -37.2).unwrap();
    assert!(conv < -1.0);
}

#[test]
fn vertical_transformation_egm2008() {
    let vt = VerticalTransformer::new(&crs::WGS84_ELLIPSOIDAL, &crs::EGM2008_ORTHOMETRIC).unwrap();
    let h = vt.ellipsoidal_to_orthometric(24.834, 46.68, 100.0).unwrap();
    // Known geoid undulation at Riyadh ~ 18.5m
    assert!((h - 81.5).abs() < 0.5);
}
```

### 9.2 Golden Coordinate Datasets

| Dataset | Source | Points | Expected Accuracy |
|---------|--------|--------|-------------------|
| UTM 38N Riyadh | Karney test suite | 100 | < 1nm |
| NZTM2000 LINZ | LINZ validation | 50 | < 1mm |
| State Plane CA | NGS test data | 200 | < 1mm |
| EGM2008 undulations | NGA test points | 1000 | < 1cm |
| NTv2 Canada | NRCan test data | 500 | < 1cm |

---

## 10. Open Questions

1. **PROJ WASM compilation** — `proj` crate links to C library. Options:
   - Compile PROJ to WASM via Emscripten (large binary ~5-10MB)
   - Use `proj-wasm` npm package (separate download)
   - Implement critical paths (TM, UTM) in Rust (Karney) and delegate rest to PROJ via native addon (not WASM)
   
2. **Geoid grid distribution** — Large files (EGM2008 2.5' = 144MB). Options:
   - Bundle common grids (EGM2008 1° = ~2MB)
   - Download on demand (CDN)
   - User provides local grid files

3. **Dynamic CRS epochs** — How to handle ITRF2020@2020.0 vs ITRF2020@2024.5?
   - Store epoch in CRS definition
   - PROJ handles time-dependent transformations via `+epoch=`
   - Require explicit epoch for dynamic datums

4. **Local engineering CRS persistence** — Store in project file or separate calibration file?
   - Embed in project JSON as `localCrs` object
   - Export/import as `.cal` calibration file
   - Both

---

*End of Geospatial Reference Architecture Document*