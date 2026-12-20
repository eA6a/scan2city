//! Primitive types and core definitions for engineering geometry

use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

/// Geometry dimension
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Dimension {
    XY = 2,
    XYZ = 3,
    XYM = 5,
    XYZM = 4,
}

/// Geometry quality classification — MUST be present on every engineering feature
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum GeometryQuality {
    /// Visualization mesh (Three.js, MPT3D LoD2) — NO accuracy claims
    VisualizationOnly = 0,
    /// Mathematically valid geometry, no survey validation
    Analytical = 1,
    /// Survey data exists, validation pending
    EngineeringPendingValidation = 2,
    /// Validated against independent checkpoints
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
        matches!(
            self,
            GeometryQuality::EngineeringPendingValidation | GeometryQuality::EngineeringValidated
        )
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            GeometryQuality::VisualizationOnly => "VisualizationOnly",
            GeometryQuality::Analytical => "Analytical",
            GeometryQuality::EngineeringPendingValidation => "EngineeringPendingValidation",
            GeometryQuality::EngineeringValidated => "EngineeringValidated",
            GeometryQuality::Rejected => "Rejected",
        }
    }
}

impl fmt::Display for GeometryQuality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Unique feature identifier (UUID v7 with timestamp)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FeatureId(pub Uuid);

impl FeatureId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn nil() -> Self {
        Self(Uuid::nil())
    }
}

impl Default for FeatureId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for FeatureId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<Uuid> for FeatureId {
    fn from(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl From<FeatureId> for Uuid {
    fn from(id: FeatureId) -> Self {
        id.0
    }
}

/// 2D point with optional measure (M value)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
    pub m: Option<f64>,
}

impl Point2D {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y, m: None }
    }

    pub fn with_m(x: f64, y: f64, m: f64) -> Self {
        Self { x, y, m: Some(m) }
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.m.map_or(true, |m| m.is_finite())
    }

    pub fn distance_to(&self, other: &Point2D) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

impl From<[f64; 2]> for Point2D {
    fn from(arr: [f64; 2]) -> Self {
        Self::new(arr[0], arr[1])
    }
}

impl From<Point2D> for [f64; 2] {
    fn from(pt: Point2D) -> Self {
        [pt.x, pt.y]
    }
}

/// 3D point with optional measure
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point3D {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub m: Option<f64>,
}

impl Point3D {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z, m: None }
    }

    pub fn with_m(x: f64, y: f64, z: f64, m: f64) -> Self {
        Self { x, y, z, m: Some(m) }
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.z.is_finite()
            && self.m.map_or(true, |m| m.is_finite())
    }

    pub fn distance_to(&self, other: &Point3D) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    pub fn distance_2d(&self, other: &Point3D) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }

    pub fn to_2d(&self) -> Point2D {
        Point2D::new(self.x, self.y)
    }
}

impl From<[f64; 3]> for Point3D {
    fn from(arr: [f64; 3]) -> Self {
        Self::new(arr[0], arr[1], arr[2])
    }
}

impl From<Point3D> for [f64; 3] {
    fn from(pt: Point3D) -> Self {
        [pt.x, pt.y, pt.z]
    }
}

/// Unified point type (dimension determined by context)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Point {
    Point2D(Point2D),
    Point3D(Point3D),
}

impl Point {
    pub fn dimension(&self) -> Dimension {
        match self {
            Point::Point2D(_) => Dimension::XY,
            Point::Point3D(_) => Dimension::XYZ,
        }
    }

    pub fn is_finite(&self) -> bool {
        match self {
            Point::Point2D(p) => p.is_finite(),
            Point::Point3D(p) => p.is_finite(),
        }
    }

    pub fn as_2d(&self) -> Option<Point2D> {
        match self {
            Point::Point2D(p) => Some(*p),
            Point::Point3D(p) => Some(p.to_2d()),
        }
    }

    pub fn as_3d(&self) -> Option<Point3D> {
        match self {
            Point::Point3D(p) => Some(*p),
            Point::Point2D(p) => Some(Point3D::new(p.x, p.y, 0.0)),
        }
    }
}

impl From<Point2D> for Point {
    fn from(p: Point2D) -> Self {
        Point::Point2D(p)
    }
}

impl From<Point3D> for Point {
    fn from(p: Point3D) -> Self {
        Point::Point3D(p)
    }
}

impl From<&Point2D> for Point {
    fn from(p: &Point2D) -> Self {
        Point::Point2D(*p)
    }
}

impl From<&Point3D> for Point {
    fn from(p: &Point3D) -> Self {
        Point::Point3D(*p)
    }
}

impl From<[f64; 2]> for Point {
    fn from(arr: [f64; 2]) -> Self {
        Point::Point2D(Point2D::from(arr))
    }
}

impl From<[f64; 3]> for Point {
    fn from(arr: [f64; 3]) -> Self {
        Point::Point3D(Point3D::from(arr))
    }
}

/// Bounding box
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: Option<f64>,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: Option<f64>,
}

impl BoundingBox {
    pub fn new_2d(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Self {
        Self {
            min_x,
            min_y,
            min_z: None,
            max_x,
            max_y,
            max_z: None,
        }
    }

    pub fn new_3d(min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64) -> Self {
        Self {
            min_x,
            min_y,
            min_z: Some(min_z),
            max_x,
            max_y,
            max_z: Some(max_z),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.min_x > self.max_x || self.min_y > self.max_y
    }

    pub fn contains_2d(&self, x: f64, y: f64) -> bool {
        x >= self.min_x && x <= self.max_x && y >= self.min_y && y <= self.max_y
    }

    pub fn contains_3d(&self, x: f64, y: f64, z: f64) -> bool {
        self.contains_2d(x, y)
            && self.min_z.map_or(true, |min| z >= min)
            && self.max_z.map_or(true, |max| z <= max)
    }

    pub fn expand(&mut self, other: &BoundingBox) {
        self.min_x = self.min_x.min(other.min_x);
        self.min_y = self.min_y.min(other.min_y);
        self.max_x = self.max_x.max(other.max_x);
        self.max_y = self.max_y.max(other.max_y);
        if let (Some(a), Some(b)) = (self.min_z, other.min_z) {
            self.min_z = Some(a.min(b));
        } else if self.min_z.is_none() {
            self.min_z = other.min_z;
        }
        if let (Some(a), Some(b)) = (self.max_z, other.max_z) {
            self.max_z = Some(a.max(b));
        } else if self.max_z.is_none() {
            self.max_z = other.max_z;
        }
    }
}

/// Coordinate Reference System reference
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrsRef {
    pub authority: String,
    pub code: u32,
    pub epoch: Option<f64>,
    pub vertical_datum: Option<String>,
    pub geoid_model: Option<String>,
}

impl CrsRef {
    pub fn new(authority: String, code: u32) -> Self {
        Self {
            authority,
            code,
            epoch: None,
            vertical_datum: None,
            geoid_model: None,
        }
    }

    pub fn wgs84() -> Self {
        Self::new("EPSG".to_string(), 4326)
    }

    pub fn utm_zone(zone: u32, northern: bool) -> Self {
        let code = if northern { 32600 + zone } else { 32700 + zone };
        Self::new("EPSG".to_string(), code)
    }

    pub fn with_epoch(mut self, epoch: f64) -> Self {
        self.epoch = Some(epoch);
        self
    }

    pub fn with_vertical_datum(mut self, datum: String) -> Self {
        self.vertical_datum = Some(datum);
        self
    }

    pub fn with_geoid_model(mut self, model: String) -> Self {
        self.geoid_model = Some(model);
        self
    }

    pub fn is_geographic(&self) -> bool {
        self.authority == "EPSG" && self.code == 4326
    }

    pub fn is_projected(&self) -> bool {
        self.authority == "EPSG" && ((32601..=32660).contains(&self.code) || (32701..=32760).contains(&self.code))
    }
}

impl fmt::Display for CrsRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.authority, self.code)?;
        if let Some(epoch) = self.epoch {
            write!(f, "@{}", epoch)?;
        }
        Ok(())
    }
}

/// Accuracy metadata (survey-grade)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccuracyMetadata {
    pub horizontal_rmse: Option<f64>,
    pub vertical_rmse: Option<f64>,
    pub horizontal_confidence: Option<f64>,
    pub vertical_confidence: Option<f64>,
    pub source: AccuracySource,
    pub validation_date: Option<chrono::DateTime<chrono::Utc>>,
    pub control_points_used: usize,
    pub checkpoints_used: usize,
}

impl Default for AccuracyMetadata {
    fn default() -> Self {
        Self {
            horizontal_rmse: None,
            vertical_rmse: None,
            horizontal_confidence: None,
            vertical_confidence: None,
            source: AccuracySource::Unknown,
            validation_date: None,
            control_points_used: 0,
            checkpoints_used: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccuracySource {
    GNSS,
    TotalStation,
    LiDAR,
    Photogrammetry,
    Digitized,
    Calculated,
    Unknown,
}

/// Provenance tracking
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Provenance {
    pub source_dataset: String,
    pub source_feature_id: Option<FeatureId>,
    pub algorithm: String,
    pub algorithm_version: String,
    pub parameters: serde_json::Value,
    pub operator: Option<String>,
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub parent_features: Vec<FeatureId>,
}

impl Provenance {
    pub fn generated(algorithm: &str, version: &str) -> Self {
        Self {
            source_dataset: "generated".to_string(),
            source_feature_id: None,
            algorithm: algorithm.to_string(),
            algorithm_version: version.to_string(),
            parameters: serde_json::Value::Null,
            operator: None,
            timestamp: chrono::Utc::now(),
            parent_features: Vec::new(),
        }
    }

    pub fn from_dataset(dataset: &str, algorithm: &str, version: &str) -> Self {
        Self {
            source_dataset: dataset.to_string(),
            source_feature_id: None,
            algorithm: algorithm.to_string(),
            algorithm_version: version.to_string(),
            parameters: serde_json::Value::Null,
            operator: None,
            timestamp: chrono::Utc::now(),
            parent_features: Vec::new(),
        }
    }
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

/// Base trait for all engineering geometries
pub trait EngineeringGeometry: Send + Sync + fmt::Debug {
    fn geometry_type(&self) -> GeometryType;
    fn dimension(&self) -> Dimension;
    fn quality(&self) -> GeometryQuality;
    fn crs(&self) -> &CrsRef;
    fn accuracy(&self) -> &AccuracyMetadata;
    fn provenance(&self) -> &Provenance;
    fn feature_id(&self) -> FeatureId;
    fn bbox(&self) -> BoundingBox;
    fn validate(&self) -> ValidationResult;
    
    /// Downcast to concrete type
    fn as_any(&self) -> &dyn std::any::Any;
}

/// Validation result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationResult {
    pub is_valid: bool,
    pub errors: Vec<ValidationError>,
    pub warnings: Vec<ValidationWarning>,
    pub checks_performed: Vec<ValidationCheck>,
}

impl Default for ValidationResult {
    fn default() -> Self {
        Self {
            is_valid: true,
            errors: Vec::new(),
            warnings: Vec::new(),
            checks_performed: Vec::new(),
        }
    }
}

impl ValidationResult {
    pub fn add_error(&mut self, error: ValidationError) {
        self.is_valid = false;
        self.errors.push(error);
    }

    pub fn add_warning(&mut self, warning: ValidationWarning) {
        self.warnings.push(warning);
    }

    pub fn add_check(&mut self, check: ValidationCheck) {
        self.checks_performed.push(check);
    }

    pub fn merge(&mut self, other: ValidationResult) {
        self.is_valid = self.is_valid && other.is_valid;
        self.errors.extend(other.errors);
        self.warnings.extend(other.warnings);
        self.checks_performed.extend(other.checks_performed);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationError {
    pub code: ValidationErrorCode,
    pub message: String,
    pub location: Option<GeometryLocation>,
    pub severity: Severity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValidationErrorCode {
    // Polygon errors
    SelfIntersection,
    RingNotClosed,
    RingOrientationInvalid,
    DuplicateVertices,
    DegenerateRing,
    HoleOutsideExterior,
    HolesOverlap,
    // Line errors
    DisconnectedSegments,
    ZeroLengthSegment,
    // General
    InvalidCoordinate,
    CRSIncompatible,
    DimensionMismatch,
    // Topology
    NonManifoldEdge,
    NonManifoldVertex,
    OpenBoundary,
    // Accuracy
    AccuracyBelowThreshold,
    MissingProvenance,
    // TIN/Triangle errors
    DegenerateTriangle,
    SliverTriangle,
    BreaklineVertices,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationWarning {
    pub code: ValidationErrorCode,
    pub message: String,
    pub location: Option<GeometryLocation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometryLocation {
    pub geometry_id: FeatureId,
    pub component: Option<String>,
    pub vertex_index: Option<usize>,
    pub coordinate: Option<Point>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValidationCheck {
    CRSReference,
    CoordinateFiniteness,
    PolygonTopology,
    SelfIntersection,
    RingOrientation,
    DuplicateVertices,
    DegenerateGeometry,
    HoleTopology,
    LineTopology,
    TINOrientation,
    DegenerateTriangle,
    SliverTriangle,
    BreaklineVertices,
    RoadElevation,
    MinimumArea,
    ControlPointRMSE,
    CheckpointAccuracy,
    TerrainVerticalCRS,
    ProvenanceCompleteness,
    OpenBoundary,
}

impl fmt::Display for ValidationCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self)
    }
}