//! Survey control points and observations

use crate::primitives::{Point3D, FeatureId};
use crate::crs::CrsRef;
use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};

/// Survey control point
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlPoint {
    pub id: FeatureId,
    pub name: String,
    pub point_type: ControlPointType,
    pub coordinate: Point3D,
    pub crs: CrsRef,
    pub accuracy: AccuracyMetadata,
    pub monumentation: Monumentation,
    pub history: Vec<ControlPointObservation>,
    pub metadata: ControlPointMetadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlPointType {
    Horizontal,
    Vertical,
    HorizontalVertical,
    GNSSBase,
    CheckPoint,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Monumentation {
    pub monument_type: MonumentType,
    pub description: String,
    pub photos: Vec<String>,
    pub access_notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub coordinate: Point3D,
    pub residuals: Option<Residuals>,
    pub adjusted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObservationMethod {
    GnssRtk,
    GnssPpk,
    GnssStatic,
    TotalStation,
    Level,
    LiDAR,
    Photogrammetry,
    Digitized,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Residuals {
    pub horizontal: f64,
    pub vertical: f64,
    pub standardized: f64,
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

/// Independent checkpoint (NOT used in adjustment, ONLY for validation)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckPoint {
    pub id: FeatureId,
    pub name: String,
    pub coordinate: Point3D,
    pub crs: CrsRef,
    pub accuracy: AccuracyMetadata,
    pub source: CheckPointSource,
    pub observation_date: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckPointSource {
    HigherOrderSurvey,
    IndependentGNSS,
    IndependentLevel,
    LiDARGroundControl,
    PhotogrammetryGCPs,
}

/// Accuracy metadata
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AccuracyMetadata {
    pub horizontal_rmse: Option<f64>,
    pub vertical_rmse: Option<f64>,
    pub horizontal_confidence: Option<f64>,
    pub vertical_confidence: Option<f64>,
    pub source: AccuracySource,
    pub validation_date: Option<chrono::DateTime<Utc>>,
    pub control_points_used: usize,
    pub checkpoints_used: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AccuracySource {
    #[default]
    Unknown,
    GNSS,
    TotalStation,
    LiDAR,
    Photogrammetry,
    Digitized,
    Calculated,
}

/// Survey project containing control points and observations
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveyProject {
    pub project_id: FeatureId,
    pub name: String,
    pub description: String,
    pub authoritative_crs: CrsRef,
    pub vertical_crs: CrsRef,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObservationType {
    GnssBaseline,
    GnssPpp,
    TotalStationAngle,
    TotalStationDistance,
    LevelHeightDifference,
    LiDARPoint,
    PhotogrammetricPoint,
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
    pub antenna_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetSetup {
    pub point_id: FeatureId,
    pub target_height: f64,
    pub target_height_method: HeightMethod,
    pub prism_type: Option<String>,
    pub prism_constant: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeightMethod {
    Measured,
    Known,
    Estimated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Measurement {
    Angle { horizontal: f64, vertical: f64, face: Face },
    Distance { slope: f64, ppm: f64, reflector: bool },
    HeightDiff { backsight: f64, foresight: f64 },
    GnssVector { dx: f64, dy: f64, dz: f64, covariance: [f64; 6] },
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// Least-squares adjustment result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdjustmentResult {
    pub adjusted_coordinates: std::collections::HashMap<FeatureId, Point3D>,
    pub covariance_matrix: CovarianceMatrix,
    pub residuals: Vec<ObservationResidual>,
    pub statistics: AdjustmentStatistics,
    pub quality: AdjustmentQuality,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CovarianceMatrix {
    pub dimension: usize,
    pub data: Vec<f64>, // Lower triangular packed
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObservationResidual {
    pub observation_id: FeatureId,
    pub residual: f64,
    pub standardized: f64,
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
    pub confidence: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdjustmentQuality {
    Excellent,
    Good,
    Acceptable,
    Poor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveyProjectMetadata {
    pub source_dataset: String,
    pub processing_software: String,
    pub processing_date: DateTime<Utc>,
    pub operator: String,
    pub notes: Option<String>,
}

/// GNSS-specific observation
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Constellation {
    GPS,
    GLONASS,
    Galileo,
    BeiDou,
    QZSS,
    NavIC,
    SBAS,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frequency {
    L1, L2, L5, L6,
    G1, G2, G3,
    E1, E5a, E5b, E6,
    B1, B2, B3,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GNSSSolution {
    Fixed,
    Float,
    DGPS,
    SPP,
    PPP,
    Unknown,
}