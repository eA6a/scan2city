//! Primitive types for feature engineering

use engineering_geometry::primitives::*;
use engineering_spatial::primitives::{ProjectedCoord};
use engineering_spatial::crs::CrsRef;
use engineering_spatial::control::{CheckPoint, CheckPointSource, ControlPointType};
use engineering_geometry::primitives::AccuracyMetadata;
use engineering_terrain::{SurfaceType, SurfaceAccuracy, SurfaceSource};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Feature type classification
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeatureType {
    // Corridor features
    CorridorCenterline,
    CorridorRightOfWay,
    CorridorTemplate,
    CorridorSurface,
    // Parcel features
    ParcelBoundary,
    ParcelEasement,
    ParcelSetback,
    ParcelLot,
    // Utility features
    UtilityPipe,
    UtilityCable,
    UtilityStructure,
    UtilityNetwork,
    // Drainage features
    DrainagePipe,
    DrainageChannel,
    DrainageStructure,
    DrainageBasin,
    // General
    Annotation,
    PointFeature,
    LinearFeature,
    PolygonFeature,
}

/// Feature status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeatureStatus {
    Proposed,
    Design,
    Approved,
    UnderConstruction,
    AsBuilt,
    Abandoned,
    Removed,
}

/// Base feature with common attributes
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaseFeature {
    pub id: FeatureId,
    pub feature_type: FeatureType,
    pub status: FeatureStatus,
    pub name: String,
    pub description: String,
    pub layer: String,
    pub attributes: HashMap<String, serde_json::Value>,
    pub metadata: FeatureMetadata,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureMetadata {
    pub created_by: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub modified_by: Option<String>,
    pub modified_at: Option<chrono::DateTime<chrono::Utc>>,
    pub source: DataSource,
    pub accuracy: FeatureAccuracy,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataSource {
    Survey,
    Design,
    GIS,
    Lidar,
    Photogrammetry,
    CAD,
    FieldCollection,
    Imported,
    Computed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeatureAccuracy {
    SurveyGrade,
    MappingGrade,
    SketchGrade,
    Unknown,
}

/// 2D point with elevation
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point3DElevation {
    pub easting: f64,
    pub northing: f64,
    pub elevation: f64,
}

impl Eq for Point3DElevation {}

impl std::hash::Hash for Point3DElevation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.easting.to_bits().hash(state);
        self.northing.to_bits().hash(state);
        self.elevation.to_bits().hash(state);
    }
}

impl Point3DElevation {
    pub fn new(easting: f64, northing: f64, elevation: f64) -> Self {
        Self { easting, northing, elevation }
    }
    
    pub fn to_projected(&self) -> ProjectedCoord {
        ProjectedCoord::new(self.easting, self.northing, Some(self.elevation))
    }
}

/// Template point for corridor cross-sections
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TemplatePoint {
    pub offset: f64,       // Horizontal offset from centerline
    pub elevation: f64,    // Elevation relative to centerline
    pub slope: f64,        // Cross slope (decimal)
    pub material: MaterialType,
    pub width: Option<f64>, // For subgrade layers
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaterialType {
    Surface,
    Base,
    Subbase,
    Subgrade,
    Ditch,
    Shoulder,
    Median,
    Sidewalk,
    Custom(u32),
}

/// Corridor template (typical cross-section)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorridorTemplate {
    pub id: FeatureId,
    pub name: String,
    pub points: Vec<TemplatePoint>,
    pub station_range: (f64, f64), // Start, end stations
    pub superelevation: Option<SuperelevationParams>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SuperelevationParams {
    pub max_rate: f64,         // Maximum superelevation rate
    pub transition_length: f64, // Runoff length
    pub method: SuperelevationMethod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuperelevationMethod {
    AASHTO,
    AUSTROADS,
    Custom,
}

/// Parcel boundary with topology
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParcelPolygon {
    pub id: FeatureId,
    pub exterior: Vec<Point3DElevation>,
    pub holes: Vec<Vec<Point3DElevation>>,
    pub area: f64,
    pub parcel_type: ParcelType,
    pub zoning: String,
    pub setbacks: SetbackRequirements,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParcelType {
    Residential,
    Commercial,
    Industrial,
    Agricultural,
    MixedUse,
    Public,
    Utility,
    Transportation,
    OpenSpace,
    Undefined,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetbackRequirements {
    pub front: f64,
    pub rear: f64,
    pub side_left: f64,
    pub side_right: f64,
    pub corner: f64,
}

/// Easement on a parcel
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Easement {
    pub id: FeatureId,
    pub parcel_id: FeatureId,
    pub geometry: Vec<Point3DElevation>, // Centerline or polygon
    pub easement_type: EasementType,
    pub width: f64,
    pub holder: String,
    pub document_ref: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EasementType {
    Utility,
    Access,
    Drainage,
    Conservation,
    Pipeline,
    PowerLine,
    Temporary,
    Custom,
}

/// Utility network segment
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UtilitySegment {
    pub id: FeatureId,
    pub utility_type: UtilityType,
    pub material: PipeMaterial,
    pub diameter: f64,
    pub start_point: Point3DElevation,
    pub end_point: Point3DElevation,
    pub depth: f64,
    pub slope: f64,
    pub length: f64,
    pub network_id: FeatureId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UtilityType {
    Water,
    Sewer,
    StormDrain,
    Gas,
    Electric,
    Telecommunications,
    FiberOptic,
    Steam,
    Irrigation,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PipeMaterial {
    PVC,
    HDPE,
    DuctileIron,
    Concrete,
    Steel,
    Copper,
    Aluminum,
    Clay,
    AsbestosCement,
    FRP,
    Custom,
}

/// Utility structure (manhole, valve, etc.)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UtilityStructure {
    pub id: FeatureId,
    pub utility_type: UtilityType,
    pub structure_type: StructureType,
    pub location: Point3DElevation,
    pub rim_elevation: f64,
    pub invert_elevations: Vec<(f64, f64)>, // (pipe_id, invert_elev)
    pub diameter: f64,
    pub depth: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StructureType {
    Manhole,
    CatchBasin,
    Inlet,
    Outlet,
    Valve,
    Meter,
    Hydrant,
    Cleanout,
    JunctionBox,
    Vault,
    PumpStation,
    TreatmentPlant,
    Custom,
}

/// Drainage pipe segment
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrainagePipe {
    pub id: FeatureId,
    pub pipe_type: DrainagePipeType,
    pub material: PipeMaterial,
    pub diameter: f64,
    pub length: f64,
    pub start_invert: f64,
    pub end_invert: f64,
    pub slope: f64,
    pub start_point: Point3DElevation,
    pub end_point: Point3DElevation,
    pub manning_n: f64,
    pub capacity: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrainagePipeType {
    Circular,
    Box,
    Arch,
    Elliptical,
    Custom,
}

/// Drainage structure (manhole, inlet, outlet)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrainageStructure {
    pub id: FeatureId,
    pub structure_type: DrainageStructureType,
    pub location: Point3DElevation,
    pub rim_elevation: f64,
    pub invert_elevations: Vec<f64>,
    pub diameter: f64,
    pub depth: f64,
    pub grate_type: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrainageStructureType {
    Manhole,
    CatchBasin,
    CurbInlet,
    GrateInlet,
    JunctionBox,
    Headwall,
    Outfall,
    FlaredEnd,
    Custom,
}

/// Drainage basin/catchment
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrainageBasin {
    pub id: FeatureId,
    pub name: String,
    pub boundary: Vec<Point3DElevation>,
    pub area: f64,
    pub time_of_concentration: f64,
    pub runoff_coefficient: f64,
    pub design_storm: DesignStorm,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignStorm {
    pub return_period: u32, // years
    pub duration: f64,      // minutes
    pub intensity: f64,     // mm/hr or in/hr
    pub method: StormMethod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StormMethod {
    Rational,
    SCS,
    UnitHydrograph,
    Custom,
}

/// Building data for interoperability (IFC, CityGML)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingData {
    pub id: FeatureId,
    pub name: Option<String>,
    pub footprint: Vec<Point3DElevation>,
    pub holes: Vec<Vec<Point3DElevation>>,
    pub height: f64,
    pub levels: usize,
    pub roof_type: String,
    pub usage: String,
}