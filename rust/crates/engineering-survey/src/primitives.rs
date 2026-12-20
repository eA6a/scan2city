//! Primitive types for survey and CAD

use engineering_geometry::primitives::*;
use engineering_spatial::primitives::ProjectedCoord;
use serde::{Deserialize, Serialize};

/// Survey observation type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObservationType {
    /// Horizontal angle (degrees)
    HorizontalAngle,
    /// Vertical angle (zenith, degrees)
    VerticalAngle,
    /// Slope distance (meters)
    SlopeDistance,
    /// Horizontal distance (meters)
    HorizontalDistance,
    /// Height difference (meters)
    HeightDifference,
    /// GPS/GNSS vector
    GNSSVector,
    /// Level observation
    Level,
}

/// Unit of measurement
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    Meter,
    Foot,
    USFoot,
    Degree,
    Gon,
    Mil,
    Radian,
}

/// Angle format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AngleFormat {
    /// Degrees, minutes, seconds (DMS)
    DMS,
    /// Decimal degrees
    DecimalDegrees,
    /// Gradians (gons)
    Gon,
    /// Radians
    Radian,
}

/// Survey point quality class
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SurveyQualityClass {
    /// High precision (control)
    Class1,
    /// Medium precision (detail)
    Class2,
    /// Low precision (sketch)
    Class3,
    /// Custom tolerance
    Custom(f64),
}

impl SurveyQualityClass {
    pub fn position_tolerance(&self) -> f64 {
        match self {
            SurveyQualityClass::Class1 => 0.005, // 5mm
            SurveyQualityClass::Class2 => 0.02,  // 2cm
            SurveyQualityClass::Class3 => 0.05,  // 5cm
            SurveyQualityClass::Custom(v) => *v,
        }
    }
}

/// Coordinate with survey metadata
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveyPoint {
    pub id: FeatureId,
    pub coordinate: ProjectedCoord,
    pub description: String,
    pub quality: SurveyQualityClass,
    pub source: PointSource,
    pub metadata: SurveyPointMetadata,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PointSource {
    GNSS,
    TotalStation,
    Level,
    Traverse,
    Digitized,
    Imported,
    Computed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveyPointMetadata {
    pub observed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub observer: Option<String>,
    pub instrument: Option<String>,
    pub conditions: Option<String>,
    pub custom: serde_json::Value,
}

impl Default for SurveyPointMetadata {
    fn default() -> Self {
        Self {
            observed_at: None,
            observer: None,
            instrument: None,
            conditions: None,
            custom: serde_json::Value::Null,
        }
    }
}

/// Raw survey observation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveyObservation {
    pub id: FeatureId,
    pub from_point: FeatureId,
    pub to_point: FeatureId,
    pub obs_type: ObservationType,
    pub value: f64,
    pub unit: Unit,
    pub std_dev: Option<f64>,
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub instrument: String,
    pub metadata: serde_json::Value,
}

/// Traverse station
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraverseStation {
    pub id: FeatureId,
    pub point_id: FeatureId,
    pub backsight_id: Option<FeatureId>,
    pub foresight_id: Option<FeatureId>,
    pub horizontal_angle: Option<f64>,  // degrees
    pub vertical_angle: Option<f64>,    // zenith, degrees
    pub slope_distance: Option<f64>,    // meters
    pub height_instrument: f64,
    pub height_target: f64,
    pub temperature: Option<f64>,
    pub pressure: Option<f64>,
    pub ppm: Option<f64>,
}

/// COGO (Coordinate Geometry) point
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CogoPoint {
    pub id: FeatureId,
    pub northing: f64,
    pub easting: f64,
    pub elevation: Option<f64>,
    pub description: String,
}

/// Alignment element type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlignmentElementType {
    Tangent,
    CircularCurve,
    SpiralCurve,
    ParabolicCurve,
}

/// Horizontal alignment element
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HorizontalAlignmentElement {
    pub element_type: AlignmentElementType,
    pub start_station: f64,
    pub length: f64,
    pub start_point: CogoPoint,
    pub start_direction: f64, // bearing in radians
    // Curve parameters
    pub radius: Option<f64>,
    pub spiral_a: Option<f64>, // clothoid parameter
    pub is_left: Option<bool>, // curve direction
}

/// Vertical alignment element
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalAlignmentElement {
    pub element_type: VerticalElementType,
    pub start_station: f64,
    pub length: f64,
    pub start_elevation: f64,
    pub start_grade: f64, // decimal (e.g., 0.05 = 5%)
    // Curve parameters
    pub end_grade: Option<f64>,
    pub k_value: Option<f64>, // rate of grade change
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerticalElementType {
    Tangent,
    ParabolicCurve,
    CircularCurve,
}

/// Station/offset coordinate
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StationOffset {
    pub station: f64,
    pub offset: f64, // positive = right
    pub elevation: Option<f64>,
}

/// Traverse adjustment method
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TraverseAdjustmentMethod {
    CompassRule,        // Bowditch
    TransitRule,
    CrandallMethod,
    LeastSquares,
}

/// Traverse closure result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraverseClosure {
    pub angular_closure: f64,   // seconds
    pub linear_closure: f64,    // meters
    pub precision_ratio: f64,   // 1:N
    pub meets_tolerance: bool,
    pub adjusted_coordinates: Vec<SurveyPoint>,
}