//! Geometry operations with contracts

pub mod distance;
pub mod area;
pub mod length;
pub mod intersection;
pub mod validation;
pub mod offset;
pub mod boolean;

use super::primitives::*;
use serde::{Deserialize, Serialize};

/// Operation requirements (input constraints)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationRequirements {
    pub allowed_input_types: Vec<GeometryType>,
    pub required_crs: Option<CrsRef>,
    pub required_quality: Option<GeometryQuality>,
    pub required_dimension: Option<Dimension>,
}

/// Operation parameters
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationParams {
    pub tolerance: f64,
    pub preserve_attributes: bool,
    pub attribute_merge_strategy: AttributeMergeStrategy,
    pub extensions: serde_json::Value,
}

impl Default for OperationParams {
    fn default() -> Self {
        Self {
            tolerance: crate::precision::tolerance::PLANAR,
            preserve_attributes: true,
            attribute_merge_strategy: AttributeMergeStrategy::First,
            extensions: serde_json::Value::Null,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttributeMergeStrategy {
    First,
    Last,
    Concatenate,
    Custom(String),
}

/// Geometry operation trait
pub trait GeometryOperation<In, Out>: Send + Sync {
    fn name(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn input_requirements(&self) -> OperationRequirements;
    fn output_type(&self) -> GeometryType;
    fn tolerance(&self) -> f64;
    fn execute(&self, input: In, params: OperationParams) -> Result<Out, GeometryError>;
    fn provenance(&self, input: &In, params: &OperationParams) -> Provenance;
}

/// Geometry error
#[derive(Debug, thiserror::Error)]
pub enum GeometryError {
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("CRS mismatch: {0}")]
    CrsMismatch(String),
    #[error("Quality insufficient: required {required:?}, got {actual:?}")]
    QualityInsufficient { required: GeometryQuality, actual: GeometryQuality },
    #[error("Dimension mismatch: required {required:?}, got {actual:?}")]
    DimensionMismatch { required: Dimension, actual: Dimension },
    #[error("Computation failed: {0}")]
    ComputationFailed(String),
    #[error("Numerical instability: {0}")]
    NumericalInstability(String),
    #[error("Not implemented: {0}")]
    NotImplemented(String),
}

// Re-export key types
pub use distance::{DistanceOp, distance_geometries, distance_point_polygon, distance_polygon_polygon};
pub use area::{AreaOp, planar_polygon_area, polygon_area, multipolygon_area, triangle_area_3d, tin_surface_area, tin_projected_area};
pub use length::{LengthOp, perimeter, multipolygon_perimeter};
pub use intersection::{IntersectionOp, intersect_geometries, point_in_polygon, closest_point, PointInPolygonLocation};
pub use validation::{ValidateOp, validate_polygon_comprehensive, validate_tin_comprehensive, detect_self_intersections_line, detect_self_intersections_polygon};
pub use offset::{offset_linestring, offset_polygon, offset_curve, offset_with_miter_limit};
pub use boolean::{BooleanOp, BooleanOpExec, boolean_polygons, boolean_multipolygons, to_geo_polygon, to_geo_multipolygon, from_geo_geometry, polygon_clip, simplify_polygon, offset_curve as boolean_offset_curve};