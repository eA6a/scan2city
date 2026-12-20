//! Primitive types for interoperability

use engineering_geometry::primitives::{FeatureId as GeomFeatureId, Point3D as GeomPoint3D, Point2D as GeomPoint2D, CrsRef as GeomCrsRef, AccuracyMetadata as GeomAccuracyMetadata};
use engineering_spatial::crs::CrsRef as SpatialCrsRef;
use engineering_spatial::control::{CheckPoint, CheckPointSource, ControlPointType};
use engineering_terrain::{SurfaceType, SurfaceAccuracy, SurfaceSource, EngineeringGrid, TerrainModel, Breakline};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// Re-export commonly used types with explicit names
pub type FeatureId = engineering_geometry::primitives::FeatureId;
pub type Point3D = engineering_geometry::primitives::Point3D;
pub type Point2D = engineering_geometry::primitives::Point2D;
pub type CrsRef = engineering_geometry::primitives::CrsRef;
pub type AccuracyMetadata = engineering_geometry::primitives::AccuracyMetadata;
pub type Point3DElevation = engineering_features::primitives::Point3DElevation;

/// Supported interoperability formats
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InteropFormat {
    LandXML,
    IFC,
    CityGML,
    GeoPackage,
}

/// Import/export options
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteropOptions {
    pub format: InteropFormat,
    pub target_crs: Option<CrsRef>,
    pub precision: f64,
    pub include_metadata: bool,
    pub validate_on_import: bool,
    pub include_raster: bool,
    pub raster_resolution: Option<f64>,
}

impl Default for InteropOptions {
    fn default() -> Self {
        Self {
            format: InteropFormat::LandXML,
            target_crs: None,
            precision: 0.001,
            include_metadata: true,
            validate_on_import: true,
            include_raster: false,
            raster_resolution: None,
        }
    }
}

/// Import result with statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResult {
    pub format: InteropFormat,
    pub features_imported: usize,
    pub errors: Vec<ImportError>,
    pub warnings: Vec<String>,
    pub statistics: ImportStatistics,
    pub processing_time_ms: u64,
    pub features: Vec<InteropFeature>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportError {
    pub element: String,
    pub message: String,
    pub severity: ImportSeverity,
    pub location: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportStatistics {
    pub points: usize,
    pub lines: usize,
    pub polygons: usize,
    pub surfaces: usize,
    pub alignments: usize,
    pub parcels: usize,
    pub pipes: usize,
    pub structures: usize,
    pub buildings: usize,
    pub total_features: usize,
    pub bounds: Option<BoundingBox>,
}

impl Default for ImportStatistics {
    fn default() -> Self {
        Self {
            points: 0,
            lines: 0,
            polygons: 0,
            surfaces: 0,
            alignments: 0,
            parcels: 0,
            pipes: 0,
            structures: 0,
            buildings: 0,
            total_features: 0,
            bounds: None,
        }
    }
}

/// Export result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportResult {
    pub format: InteropFormat,
    pub file_path: String,
    pub file_size_bytes: u64,
    pub features_exported: usize,
    pub errors: Vec<String>,
    pub processing_time_ms: u64,
}

/// Bounding box
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

impl BoundingBox {
    pub fn new() -> Self {
        Self {
            min_x: f64::INFINITY,
            min_y: f64::INFINITY,
            min_z: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            max_y: f64::NEG_INFINITY,
            max_z: f64::NEG_INFINITY,
        }
    }
    
    pub fn expand(&mut self, point: &Point3D) {
        self.min_x = self.min_x.min(point.x);
        self.min_y = self.min_y.min(point.y);
        self.min_z = self.min_z.min(point.z);
        self.max_x = self.max_x.max(point.x);
        self.max_y = self.max_y.max(point.y);
        self.max_z = self.max_z.max(point.z);
    }
    
    pub fn is_valid(&self) -> bool {
        self.min_x <= self.max_x && self.min_y <= self.max_y && self.min_z <= self.max_z
    }
}

/// Feature type for interoperability
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InteropFeatureType {
    Point,
    LineString,
    Polygon,
    Surface,
    Alignment,
    Parcel,
    Pipe,
    Structure,
    Building,
    Bridge,
    Tunnel,
    Railway,
    WaterBody,
    LandUse,
    Terrain,
    Raster,
    Metadata,
}

/// Generic feature for interoperability
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteropFeature {
    pub id: FeatureId,
    pub feature_type: InteropFeatureType,
    pub geometry: InteropGeometry,
    pub properties: HashMap<String, serde_json::Value>,
    pub crs: Option<CrsRef>,
    pub metadata: FeatureMetadata,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InteropGeometry {
    Point(Point3D),
    LineString(Vec<Point3D>),
    Polygon(Vec<Vec<Point3D>>), // exterior + holes
    Surface(TerrainSurface),
    Alignment(AlignmentData),
    Parcel(ParcelData),
    Pipe(PipeData),
    Structure(StructureData),
    Building(BuildingData),
    Raster(RasterReference),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerrainSurface {
    pub surface_type: String,
    pub points: Vec<Point3D>,
    pub triangles: Option<Vec<[usize; 3]>>,
    pub breaklines: Vec<Vec<Point3D>>,
}

impl TerrainSurface {
    /// The surface as a mesh for the text writers (x = easting, y = northing).
    pub fn to_mesh(&self, name: &str) -> crate::terrain_export::TerrainMesh {
        crate::terrain_export::TerrainMesh {
            name: name.to_string(),
            points: self.points.iter().map(|p| [p.x, p.y, p.z]).collect(),
            faces: self.triangles.iter().flatten().map(|t| [t[0] as u32, t[1] as u32, t[2] as u32]).collect(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignmentData {
    pub name: String,
    pub horizontal: Vec<AlignmentElement>,
    pub vertical: Vec<VerticalElement>,
    pub stations: Vec<StationPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignmentElement {
    pub element_type: String,
    pub start_station: f64,
    pub length: f64,
    pub geometry: Vec<Point3D>,
    pub parameters: HashMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerticalElement {
    pub element_type: String,
    pub start_station: f64,
    pub length: f64,
    pub start_elevation: f64,
    pub start_grade: f64,
    pub end_grade: Option<f64>,
    pub k_value: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StationPoint {
    pub station: f64,
    pub point: Point3D,
    pub direction: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParcelData {
    pub parcel_id: String,
    pub boundary: Vec<Point3D>,
    pub holes: Vec<Vec<Point3D>>,
    pub area: f64,
    pub parcel_type: String,
    pub zoning: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipeData {
    pub pipe_id: String,
    pub pipe_type: String,
    /// Metres.
    pub diameter: f64,
    pub material: String,
    pub start_point: Point3D,
    pub end_point: Point3D,
    pub start_invert: f64,
    pub end_invert: f64,
    pub slope: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructureData {
    pub structure_id: String,
    pub structure_type: String,
    pub location: Point3D,
    pub rim_elevation: f64,
    pub invert_elevations: Vec<f64>,
    pub diameter: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildingData {
    pub building_id: String,
    pub name: Option<String>,
    pub footprint: Vec<Point3D>,
    pub holes: Vec<Vec<Point3D>>,
    pub height: f64,
    pub levels: usize,
    pub roof_type: String,
    pub usage: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RasterReference {
    pub name: String,
    pub bounds: BoundingBox,
    pub resolution: f64,
    pub bands: usize,
    pub data_type: String,
    pub file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureMetadata {
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub source: String,
    pub version: String,
    pub tags: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_bounding_box() {
        let mut bbox = BoundingBox::new();
        bbox.expand(&Point3D::new(0.0, 0.0, 0.0));
        bbox.expand(&Point3D::new(10.0, 10.0, 10.0));
        
        assert_eq!(bbox.min_x, 0.0);
        assert_eq!(bbox.max_x, 10.0);
        assert!(bbox.is_valid());
    }
    
    #[test]
    fn test_interop_options() {
        let opts = InteropOptions::default();
        assert_eq!(opts.format, InteropFormat::LandXML);
        assert!(opts.validate_on_import);
    }
}