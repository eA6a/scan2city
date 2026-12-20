# Engineering Data Model

**Project:** Cityscape Master Plan Builder — Engineering Transformation  
**Status:** Design Document (Pre-Implementation)  
**Based On:** `engineering_geometry_architecture.md`, `geospatial_reference_architecture.md`  

---

## 1. Core Philosophy

| Principle | Implementation |
|-----------|----------------|
| **Explicit Classification** | Every feature has `GeometryQuality` enum |
| **Provenance on Everything** | Source, algorithm, parameters, operator, timestamp |
| **Accuracy Metadata Required** | No "engineering" claim without RMSE, control points, validation date |
| **CRS on Every Geometry** | No coordinate without reference system |
| **Immutable Once Validated** | `EngineeringValidated` features are append-only |
| **Separation of Concerns** | Visualization ≠ Analytical ≠ Engineering-Validated |

---

## 2. Feature Classification System

### 2.1 Geometry Quality States

```rust
// engineering-geometry/src/quality.rs

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometryQuality {
    /// Visualization mesh (Three.js, MPT3D LoD2) — NO accuracy claims
    VisualizationOnly = 0,
    
    /// Mathematically valid geometry, no survey validation
    /// Source: digitized, calculated, reconstructed from non-survey data
    Analytical = 1,
    
    /// Survey data exists, validation pending
    /// Source: GNSS, total station, LiDAR, photogrammetry
    EngineeringPendingValidation = 2,
    
    /// Validated against independent checkpoints
    /// Accuracy metadata populated, validation date set
    EngineeringValidated = 3,
    
    /// Failed validation, requires correction
    Rejected = 4,
}

impl GeometryQuality {
    pub fn can_be_used_for_engineering(&self) -> bool {
        matches!(self, GeometryQuality::EngineeringValidated)
    }
    
    pub fn requires_validation(&self) -> bool {
        matches!(self, GeometryQuality::EngineeringPendingValidation)
    }
    
    pub fn is_survey_derived(&self) -> bool {
        matches!(self, GeometryQuality::EngineeringPendingValidation | GeometryQuality::EngineeringValidated)
    }
}
```

### 2.2 Quality Transition Rules

```mermaid
stateDiagram-v2
    [*] --> VisualizationOnly: Create mesh
    VisualizationOnly --> Analytical: Add math validation
    Analytical --> EngineeringPendingValidation: Attach survey source
    EngineeringPendingValidation --> EngineeringValidated: Pass QA/QC
    EngineeringPendingValidation --> Rejected: Fail QA/QC
    EngineeringValidated --> Rejected: Re-validation fails
    Rejected --> EngineeringPendingValidation: Corrected & resubmitted
    
    note right of VisualizationOnly
        Three.js buildings, MPT3D LoD2,
        procedural geometry
    end note
    
    note right of Analytical
        Validated topology, correct math,
        but no survey control
    end note
    
    note right of EngineeringPendingValidation
        Survey data attached,
        awaiting checkpoint comparison
    end note
    
    note right of EngineeringValidated
        RMSE documented, checkpoints passed,
        validation date, surveyor signed
    end note
    
    note right of Rejected
        Failed validation, requires
        correction or re-survey
    end note
```

### 2.3 Quality in UI

```typescript
// src/ui/QualityBadge.tsx

export function QualityBadge({ quality }: { quality: GeometryQuality }) {
  const config = {
    VisualizationOnly: { 
      label: 'Visualization Only', 
      color: 'bg-gray-500', 
      icon: '🎨',
      tooltip: 'Rendering geometry only. No accuracy claims.'
    },
    Analytical: { 
      label: 'Analytical', 
      color: 'bg-blue-500', 
      icon: '📐',
      tooltip: 'Mathematically valid. No survey validation.'
    },
    EngineeringPendingValidation: { 
      label: 'Pending Validation', 
      color: 'bg-yellow-500', 
      icon: '⏳',
      tooltip: 'Survey data attached. Awaiting QA/QC.'
    },
    EngineeringValidated: { 
      label: 'Engineering Validated', 
      color: 'bg-green-500', 
      icon: '✅',
      tooltip: 'Validated against checkpoints. Accuracy documented.'
    },
    Rejected: { 
      label: 'Rejected', 
      color: 'bg-red-500', 
      icon: '❌',
      tooltip: 'Failed validation. Requires correction.'
    },
  }
  
  const c = config[quality]
  return (
    <span className={`inline-flex items-center gap-1 px-2 py-1 rounded text-xs font-medium ${c.color} text-white`}>
      {c.icon} {c.label}
    </span>
  )
}
```

---

## 3. Engineering Feature Types

### 3.1 Site & Land Features

```rust
// engineering-features/src/site.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropertyBoundary {
    pub base: EngineeringPolygon,
    pub parcel_id: String,
    pub legal_description: Option<String>,
    pub area_m2: f64,
    pub area_source: AreaSource,
    pub boundary_evidence: Vec<BoundaryEvidence>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AreaSource {
    Surveyed,      // Measured in field
    Calculated,    // From coordinates
    Deed,          // From legal description
    GIS,           // From GIS dataset
    Estimated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundaryEvidence {
    pub type_: EvidenceType,
    pub source: String,           // "GNSS survey 2024-03", "Deed book 123 p.45"
    pub confidence: f64,          // 0.0-1.0
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvidenceType {
    MonumentFound,      // Physical monument recovered
    MonumentSet,        // New monument placed
    LineOccupation,     // Fence, wall, hedge line
    NaturalFeature,     // River, ridge, tree line
    CoordinateGeometry, // COGO from records
    Photogrammetric,    // From imagery
    LiDAR,              // From point cloud
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Parcel {
    pub base: EngineeringMultiPolygon,
    pub parcel_id: String,
    pub apn: Option<String>,           // Assessor's Parcel Number
    pub zoning: Option<String>,
    pub land_use: Option<String>,
    pub area_m2: f64,
    pub frontage_m: Option<f64>,
    pub setbacks: Vec<Setback>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setback {
    pub boundary_id: FeatureId,        // Which boundary
    pub distance_m: f64,
    pub type_: SetbackType,
    pub source: String,                // "Zoning ordinance 12.3.4"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetbackType {
    Front,
    Rear,
    Side,
    StreetSide,
    Waterbody,
    Wetland,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingFootprint {
    pub base: EngineeringPolygon,
    pub building_id: String,
    pub name: Option<String>,
    pub name_ar: Option<String>,
    pub floors: Option<u32>,
    pub height_m: Option<f64>,
    pub roof_type: Option<RoofType>,
    pub construction_type: Option<ConstructionType>,
    pub occupancy: Option<OccupancyType>,
    pub footprint_source: FootprintSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FootprintSource {
    Surveyed,
    LiDARExtracted,
    Photogrammetry,
    DigitizedFromImagery,
    CADImport,
    DesignModel,
    Estimated,
}
```

### 3.2 Road & Infrastructure Features

```rust
// engineering-features/src/roads.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoadCenterline {
    pub base: EngineeringLineString,   // 3D (with elevation)
    pub road_id: String,
    pub name: Option<String>,
    pub name_ar: Option<String>,
    pub classification: RoadClassification,
    pub design_speed_kmh: Option<f64>,
    pub lanes: u8,
    pub lane_width_m: f64,
    pub surface_type: SurfaceType,
    pub horizontal_alignment: HorizontalAlignment,
    pub vertical_alignment: VerticalAlignment,
    pub cross_section: CrossSectionTemplate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoadClassification {
    Arterial,
    Collector,
    Local,
    Alley,
    Driveway,
    Ramp,
    Highway,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceType {
    Asphalt,
    Concrete,
    Pavers,
    Gravel,
    Dirt,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HorizontalAlignment {
    pub elements: Vec<AlignmentElement>,
    pub stationing: Stationing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AlignmentElement {
    Tangent { start_station: f64, length: f64, bearing: f64 },
    Curve { start_station: f64, length: f64, radius: f64, direction: CurveDirection },
    Spiral { start_station: f64, length: f64, radius_start: f64, radius_end: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurveDirection {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalAlignment {
    pub profile: EngineeringLineString, // Station vs Elevation
    pub pvc_points: Vec<PVCPoint>,      // Points of Vertical Curvature
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PVCPoint {
    pub station: f64,
    pub elevation: f64,
    pub curve_length: f64,
    pub k_value: f64, // Rate of vertical curvature
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossSectionTemplate {
    pub id: FeatureId,
    pub elements: Vec<CrossSectionElement>,
    pub typical: bool, // True = typical section, False = specific station
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossSectionElement {
    pub offset_start: f64,     // From centerline (negative = left)
    pub offset_end: f64,
    pub slope: f64,            // Cross slope (%, positive = down to right)
    pub surface: SurfaceType,
    pub thickness_mm: Option<f64>,
    pub layer_name: String,    // "Surface", "Base", "Subbase"
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoadEdge {
    pub base: EngineeringLineString,
    pub centerline_id: FeatureId,
    pub side: EdgeSide,
    pub edge_type: EdgeType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdgeSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdgeType {
    PavementEdge,
    Curb,
    Gutter,
    Shoulder,
    Ditch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Curb {
    pub base: EngineeringLineString,
    pub curb_type: CurbType,
    pub height_mm: f64,
    pub width_mm: f64,
    pub face_slope: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurbType {
    Barrier,
    Mountable,
    Rolled,
    Monolithic,
    ValleyGutter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrainageStructure {
    pub base: EngineeringPoint3D,
    pub structure_id: String,
    pub type_: DrainageType,
    pub size: DrainageSize,
    pub invert_elevations: HashMap<String, f64>, // "inlet", "outlet"
    pub pipe_connections: Vec<PipeConnection>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrainageType {
    CatchBasin,
    Manhole,
    Inlet,
    Outlet,
    Headwall,
    Culvert,
    Pipe,
    Swale,
    DetentionPond,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PipeConnection {
    pub connected_structure_id: FeatureId,
    pub diameter_mm: f64,
    pub material: PipeMaterial,
    pub slope: f64,
    pub length_m: f64,
}
```

### 3.3 Building Geometry

```rust
// engineering-features/src/buildings.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Building3D {
    pub footprint: EngineeringPolygon,
    pub building_id: String,
    pub name: Option<String>,
    pub name_ar: Option<String>,
    pub levels: Vec<BuildingLevel>,
    pub roof: RoofGeometry,
    pub walls: Vec<WallGeometry>,
    pub lod_representations: Vec<LODRepresentation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingLevel {
    pub level_number: i32,           // 0 = ground, -1 = basement, etc.
    pub elevation_m: f64,            // Finished floor elevation
    pub height_m: f64,               // Floor-to-floor height
    pub footprint: EngineeringPolygon, // May differ from ground footprint
    pub usage: OccupancyType,
    pub units: Vec<UnitLayout>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OccupancyType {
    Residential,
    Commercial,
    Office,
    Industrial,
    Institutional,
    Assembly,
    Parking,
    Utility,
    Mixed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofGeometry {
    pub type_: RoofType,
    pub ridge_elevation: f64,
    pub eave_elevation: f64,
    pub planes: Vec<RoofPlane>,
    pub drainage: RoofDrainage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoofType {
    Flat,
    Gable,
    Hip,
    Gambrel,
    Mansard,
    Shed,
    Butterfly,
    Sawtooth,
    Dome,
    Complex,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofPlane {
    pub polygon: EngineeringPolygon,  // 3D polygon
    pub slope: f64,                   // Rise:run (e.g., 4:12 = 0.333)
    pub aspect: f64,                  // Degrees from north
    pub material: RoofMaterial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoofMaterial {
    Membrane,
    Metal,
    Tile,
    Shingle,
    Concrete,
    GreenRoof,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofDrainage {
    pub type_: DrainageType,
    pub drains: Vec<RoofDrain>,
    pub scuppers: Vec<Scupper>,
    pub gutters: Vec<Gutter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrainageType {
    Internal,
    External,
    Siphonic,
    Gravity,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallGeometry {
    pub base: EngineeringPolygon,     // Vertical polygon (3D)
    pub wall_type: WallType,
    pub construction: WallConstruction,
    pub openings: Vec<Opening>,
    pub finish: WallFinish,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallType {
    Exterior,
    Interior,
    Partition,
    CurtainWall,
    Retaining,
    Parapet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallConstruction {
    Concrete,
    Masonry,
    SteelStud,
    WoodStud,
    SIP,
    ICF,
    Precast,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    pub polygon: EngineeringPolygon,  // In wall plane
    pub type_: OpeningType,
    pub width_m: f64,
    pub height_m: f64,
    pub sill_height_m: f64,
    pub header_height_m: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningType {
    Window,
    Door,
    Louver,
    AccessPanel,
    CurtainWallPanel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LODRepresentation {
    pub lod: u8,                      // 0 = highest detail
    pub mesh: EngineeringTriangleMesh, // Simplified mesh
    pub max_screen_error: f64,        // MPT3D screen-space error
    pub source: LODSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LODSource {
    Original,          // Full detail
    Simplified,        // Algorithmically simplified
    LoD2Reconstructed, // From mpt-lod2 reconstruction
    ArtistModeled,     // Hand-modeled GLB
}
```

---

## 4. Survey Data Model

### 4.1 Survey Observations

```rust
// engineering-features/src/survey.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveyProject {
    pub project_id: FeatureId,
    pub name: String,
    pub description: String,
    pub authoritative_crs: CrsDefinition,
    pub vertical_crs: VerticalCrs,
    pub geoid_model: Option<String>,
    pub epoch: f64,
    pub control_points: Vec<ControlPoint>,
    pub check_points: Vec<CheckPoint>,
    pub observations: Vec<SurveyObservation>,
    pub adjustments: Vec<AdjustmentResult>,
    pub metadata: SurveyProjectMetadata,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveyObservation {
    pub id: FeatureId,
    pub observation_type: ObservationType,
    pub instrument: Instrument,
    pub observer: String,
    pub date: DateTime<Utc>,
    pub station: StationSetup,
    pub target: TargetSetup,
    pub measurements: Vec<Measurement>,
    pub environmental: EnvironmentalConditions,
    pub quality: ObservationQuality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObservationType {
    GNSS_Baseline,      // Vector between two stations
    GNSS_PPP,           // Precise Point Positioning
    TotalStation_Angle, // Horizontal/vertical angle
    TotalStation_Distance, // Slope distance
    Level_HeightDifference, // Differential leveling
    LiDAR_Point,        // Single point from LiDAR
    Photogrammetric_Point,  // Point from photo triangulation
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instrument {
    pub make: String,
    pub model: String,
    pub serial: String,
    pub calibration_date: DateTime<Utc>,
    pub calibration_certificate: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StationSetup {
    pub point_id: FeatureId,
    pub instrument_height: f64,
    pub instrument_height_method: HeightMethod,
    pub antenna_type: Option<String>, // For GNSS
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetSetup {
    pub point_id: FeatureId,
    pub target_height: f64,
    pub target_height_method: HeightMethod,
    pub prism_type: Option<String>,   // For total station
    pub prism_constant: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeightMethod {
    Measured,     // Tape/rod measurement
    Known,        // From database
    Estimated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Measurement {
    Angle { horizontal: f64, vertical: f64, face: Face },
    Distance { slope: f64, ppm: f64, reflector: bool },
    HeightDiff { backsight: f64, foresight: f64 },
    GNSSVector { dx: f64, dy: f64, dz: f64, covariance: [f64; 6] },
    Coordinate { x: f64, y: f64, z: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Face {
    Direct,
    Reverse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentalConditions {
    pub temperature_c: Option<f64>,
    pub pressure_hpa: Option<f64>,
    pub humidity_percent: Option<f64>,
    pub weather: WeatherCondition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeatherCondition {
    Clear,
    PartlyCloudy,
    Overcast,
    Rain,
    Fog,
    Wind,
    ExtremeHeat,
    ExtremeCold,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObservationQuality {
    pub residuals: Option<Residuals>,
    pub outlier_flag: bool,
    pub redundancy: f64,
    pub standardized_residual: Option<f64>,
}
```

### 4.2 GNSS Specific

```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GNSSObservation {
    pub base: SurveyObservation,
    pub session: GNSSEpoch,
    pub satellites: Vec<SatelliteObservation>,
    pub solution: GNSSSolution,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GNSSEpoch {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub epoch_interval_s: f64,
    pub cutoff_angle_deg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SatelliteObservation {
    pub prn: u8,
    pub constellation: Constellation,
    pub frequency: Frequency,
    pub snr: f64,
    pub elevation_deg: f64,
    pub azimuth_deg: f64,
    pub carrier_phase: Option<f64>,
    pub pseudorange: Option<f64>,
    pub lock_time_s: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Constellation {
    GPS,
    GLONASS,
    Galileo,
    BeiDou,
    QZSS,
    NavIC,
    SBAS,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frequency {
    L1, L2, L5, L6,
    G1, G2, G3,
    E1, E5a, E5b, E6,
    B1, B2, B3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GNSSSolution {
    Fixed,      // Integer ambiguity resolved
    Float,      // Real-valued ambiguity
    DGPS,       // Code-based differential
    SPP,        // Single Point Positioning
    PPP,        // Precise Point Positioning
    Unknown,
}
```

---

## 5. Terrain & Surface Model

```rust
// engineering-features/src/terrain.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainModel {
    pub model_id: FeatureId,
    pub name: String,
    pub type_: TerrainModelType,
    pub surface: EngineeringTIN,        // Primary representation
    pub grid: Option<EngineeringGrid>,  // Regular grid for fast query
    pub breaklines: Vec<EngineeringBreakline>,
    pub boundaries: Vec<EngineeringPolygon>, // Clipping boundaries
    pub holes: Vec<EngineeringPolygon>,      // Interior voids
    pub vertical_crs: VerticalCrs,
    pub geoid_model: Option<String>,
    pub accuracy: SurfaceAccuracy,
    pub source: SurfaceSource,
    pub processing_history: Vec<ProcessingStep>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerrainModelType {
    DTM,        // Digital Terrain Model (bare earth)
    DSM,        // Digital Surface Model (top of vegetation/structures)
    DEM,        // Generic Digital Elevation Model
    DesignSurface, // Engineering design surface (proposed)
    ExistingSurface, // As-built surface
    DifferenceSurface, // Cut/fill map
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringGrid {
    pub origin: Point2D,          // Lower-left corner
    pub cell_size: f64,           // Metres
    pub rows: u32,
    pub cols: u32,
    pub values: Vec<f32>,         // Row-major, NaN = no data
    pub nodata_value: f32,
    pub interpolation: GridInterpolation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridInterpolation {
    Nearest,
    Bilinear,
    Bicubic,
    IDW,
    Kriging,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceAccuracy {
    pub horizontal_rmse: f64,
    pub vertical_rmse: f64,
    pub vertical_accuracy_class: VerticalAccuracyClass, // ASPRS, NMAS, etc.
    pub checkpoint_rmse: Option<f64>,  // Independent checkpoints
    pub checkpoint_count: usize,
    pub systematic_bias: Option<f64>,  // Mean error
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerticalAccuracyClass {
    ASPRS_Class1,   // 0.05m RMSEz
    ASPRS_Class2,   // 0.10m RMSEz
    ASPRS_Class3,   // 0.20m RMSEz
    NMAS_1,         // National Map Accuracy Standard
    NMAS_2,
    Custom(f64),    // User-defined RMSEz
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceSource {
    pub type_: SourceType,
    pub datasets: Vec<String>,       // Source file/dataset names
    pub acquisition_date: DateTime<Utc>,
    pub sensor: Option<String>,      // "Leica ALS80", "DJI Zenmuse L1"
    pub flight_params: Option<FlightParameters>,
    pub processing_software: String, // "mpt-convert 0.1.0"
    pub processing_date: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceType {
    AirborneLiDAR,
    MobileLiDAR,
    TerrestrialLiDAR,
    UAVPhotogrammetry,
    AerialPhotogrammetry,
    SatellitePhotogrammetry,
    IfSAR,
    SurveyPoints,
    ContourDigitization,
    DesignModel,
    Composite,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlightParameters {
    pub altitude_agl_m: f64,
    pub speed_ms: f64,
    pub overlap_percent: f64,
    pub sidelap_percent: f64,
    pub pulse_rate_khz: f64,
    pub scan_frequency_hz: f64,
    pub scan_angle_deg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessingStep {
    pub step: ProcessingStepType,
    pub algorithm: String,
    pub version: String,
    pub parameters: serde_json::Value,
    pub input_hash: String,          // Hash of input data
    pub output_hash: String,         // Hash of output data
    pub timestamp: DateTime<Utc>,
    pub operator: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessingStepType {
    GroundClassification,
    OutlierRemoval,
    BreaklineExtraction,
    BoundaryExtraction,
    TINGeneration,
    GridInterpolation,
    Smoothing,
    HoleFilling,
    Merging,
    Clipping,
    VerticalAdjustment,
    QualityAssessment,
}
```

---

## 6. Quality Report Model

```rust
// engineering-validation/src/report.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringQualityReport {
    pub report_id: FeatureId,
    pub project_id: FeatureId,
    pub dataset_name: String,
    pub generated_at: DateTime<Utc>,
    pub generated_by: String,
    pub software_version: String,
    pub executive_summary: String,
    pub sections: Vec<ReportSection>,
    pub overall_status: OverallStatus,
    pub acceptance_criteria: AcceptanceCriteria,
    pub sign_off: Option<SignOff>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverallStatus {
    Pass,           // All criteria met
    ConditionalPass, // Minor issues, acceptable with notes
    Fail,           // Major issues, not acceptable
    Incomplete,     // Missing data/checks
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportSection {
    pub section_id: String,
    pub title: String,
    pub description: String,
    pub status: SectionStatus,
    pub findings: Vec<Finding>,
    pub metrics: Vec<Metric>,
    pub recommendations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectionStatus {
    Pass,
    Warning,
    Fail,
    NotApplicable,
    NotEvaluated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    pub affected_features: Vec<FeatureId>,
    pub location: Option<GeometryLocation>,
    pub reference: Option<String>, // Standard/spec reference
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    pub name: String,
    pub value: f64,
    pub unit: String,
    pub threshold: Option<f64>,
    pub threshold_type: ThresholdType,
    pub passed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThresholdType {
    LessThan,       // Value < threshold
    LessThanOrEqual,
    GreaterThan,    // Value > threshold
    GreaterThanOrEqual,
    Equal,
    WithinRange,    // [min, max]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcceptanceCriteria {
    pub project_name: String,
    pub criteria: Vec<Criterion>,
    pub version: String,
    pub date: DateTime<Utc>,
    pub approved_by: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Criterion {
    pub id: String,
    pub description: String,
    pub metric: String,           // Metric name
    pub threshold: f64,
    pub threshold_type: ThresholdType,
    pub mandatory: bool,          // Must pass vs advisory
    pub reference: String,        // "ASPRS 2014", "Client Spec v2.1"
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignOff {
    pub reviewer: String,
    pub role: String,
    pub license_number: Option<String>,
    pub date: DateTime<Utc>,
    pub signature: String,        // Digital signature hash
    pub comments: Option<String>,
}
```

---

## 7. Format Mapping

| Engineering Feature | GeoJSON | DXF | LandXML | IFC | MPT3D |
|---------------------|---------|-----|---------|-----|-------|
| PropertyBoundary | Feature (Polygon) | POLYLINE/LWPOLYLINE | Parcel | IfcPropertySet | FeatureLayer |
| Parcel | Feature (MultiPolygon) | LWPOLYLINE | Parcel | IfcSpace | FeatureLayer |
| BuildingFootprint | Feature (Polygon) | LWPOLYLINE | Building | IfcBuildingElementProxy | MeshLayer |
| RoadCenterline | Feature (LineString 3D) | 3DPOLY | Alignment | IfcAlignment | FeatureLayer |
| RoadEdge/Curb | Feature (LineString 3D) | 3DPOLY | Curb | IfcCurb | FeatureLayer |
| DrainageStructure | Feature (Point 3D) | POINT | PipeNetwork | IfcFlowController | FeatureLayer |
| Building3D | Feature (MultiSurface) | 3DFACE/MESH | Building | IfcBuilding | MeshLayer |
| TerrainModel (TIN) | Feature (TIN) | 3DFACE | Surface (TIN) | IfcTriangulatedFaceSet | PointLayer/MeshLayer |
| TerrainModel (Grid) | Coverage | GRID | Surface (Grid) | IfcGridPlacement | PointLayer |
| ControlPoint | Feature (Point 3D) | POINT | ControlPoint | IfcSurveyPoint | FeatureLayer |
| CheckPoint | Feature (Point 3D) | POINT | CheckPoint | IfcSurveyPoint | FeatureLayer |

---

## 8. Data Lifecycle

```mermaid
flowchart TD
    A[Raw Survey Data] --> B[Processing<br/>mpt-convert]
    B --> C[Engineering Geometry<br/>Analytical Quality]
    C --> D{Validation<br/>vs Checkpoints}
    D -->|Pass| E[EngineeringValidated]
    D -->|Fail| F[Rejected]
    F --> G[Correction/Resurvey]
    G --> C
    E --> H[Engineering Deliverables<br/>Reports, Exports]
    C --> I[Visualization Meshes<br/>VisualizationOnly]
    I --> J[Three.js / MPT3D]
    
    style E fill:#90EE90
    style F fill:#FFB6C1
    style I fill:#D3D3D3
```

---

## 9. TypeScript Type Definitions

```typescript
// src/lib/engineering-types.ts (NEW)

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

export type EngineeringFeatureBase = {
  id: string
  crs: CrsRef
  quality: GeometryQuality
  accuracy: AccuracyMetadata
  provenance: Provenance
  attributes: Record<string, unknown>
}

export type EngineeringPoint = EngineeringFeatureBase & {
  type: 'Point'
  x: number
  y: number
  z?: number
}

export type EngineeringLineString = EngineeringFeatureBase & {
  type: 'LineString'
  coords: Array<[number, number] | [number, number, number]>
}

export type EngineeringPolygon = EngineeringFeatureBase & {
  type: 'Polygon'
  exterior: [number, number][]
  holes: [number, number][][]
}

export type EngineeringTIN = EngineeringFeatureBase & {
  type: 'TIN'
  vertices: [number, number, number][]
  triangles: [number, number, number][]
  breaklines: EngineeringBreakline[]
}

export type PropertyBoundary = EngineeringPolygon & {
  featureType: 'PropertyBoundary'
  parcelId: string
  legalDescription?: string
  areaM2: number
  areaSource: 'Surveyed' | 'Calculated' | 'Deed' | 'GIS' | 'Estimated'
  boundaryEvidence: BoundaryEvidence[]
}

export type Parcel = EngineeringFeatureBase & {
  featureType: 'Parcel'
  polygons: EngineeringPolygon[]
  parcelId: string
  apn?: string
  zoning?: string
  landUse?: string
  areaM2: number
  frontageM?: number
  setbacks: Setback[]
}

export type BuildingFootprint = EngineeringPolygon & {
  featureType: 'BuildingFootprint'
  buildingId: string
  name?: string
  nameAr?: string
  floors?: number
  heightM?: number
  roofType?: string
  constructionType?: string
  occupancy?: string
  footprintSource: 'Surveyed' | 'LiDARExtracted' | 'Photogrammetry' | 'DigitizedFromImagery' | 'CADImport' | 'DesignModel' | 'Estimated'
}

export type RoadCenterline = EngineeringLineString & {
  featureType: 'RoadCenterline'
  roadId: string
  name?: string
  nameAr?: string
  classification: 'Arterial' | 'Collector' | 'Local' | 'Alley' | 'Driveway' | 'Ramp' | 'Highway'
  designSpeedKmh?: number
  lanes: number
  laneWidthM: number
  surfaceType: string
}

export type TerrainModel = EngineeringFeatureBase & {
  featureType: 'TerrainModel'
  modelType: 'DTM' | 'DSM' | 'DEM' | 'DesignSurface' | 'ExistingSurface' | 'DifferenceSurface'
  tin: EngineeringTIN
  grid?: EngineeringGrid
  verticalCrs: CrsRef
  geoidModel?: string
  surfaceAccuracy: SurfaceAccuracy
  source: SurfaceSource
}
```

---

## 10. Validation Rules

| Rule | Applies To | Severity | Description |
|------|------------|----------|-------------|
| VR-001 | All features | Error | Must have valid CRS reference |
| VR-002 | EngineeringPendingValidation | Error | Must have accuracy metadata with source |
| VR-003 | EngineeringValidated | Error | Must have validation date, control points, checkpoints |
| VR-004 | All geometries | Error | Coordinates must be finite (no NaN/Inf) |
| VR-005 | Polygons | Error | Exterior ring CCW, holes CW, rings closed |
| VR-006 | Polygons | Error | No self-intersections |
| VR-007 | Polygons | Warning | No duplicate consecutive vertices |
| VR-008 | TIN | Error | All triangles CCW from above |
| VR-009 | TIN | Error | No degenerate triangles (area > tolerance) |
| VR-010 | TIN | Warning | Aspect ratio < 10 (no slivers) |
| VR-011 | Breaklines | Error | Vertices must exist in TIN vertices |
| VR-012 | RoadCenterline | Error | Elevation must be monotonic or have vertical curves |
| VR-013 | BuildingFootprint | Warning | Area > 1 m² |
| VR-014 | ControlPoint | Error | Accuracy metadata must have RMSE values |
| VR-015 | CheckPoint | Error | Accuracy must be better than control points |
| VR-016 | TerrainModel | Error | Vertical CRS and geoid model specified |
| VR-017 | All features | Error | Provenance must have source dataset and timestamp |

---

*End of Engineering Data Model Document*