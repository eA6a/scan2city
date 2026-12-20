//! Engineering Spatial Reference System
//!
//! CRS management, coordinate transformation, survey control, and vertical reference
//! for engineering-grade geospatial applications.

pub mod primitives;
pub mod crs;
pub mod transform;
pub mod control;
pub mod vertical;
pub mod local;
pub mod precision;
pub mod grid;

// Re-exports - use glob imports for modules without conflicts
pub use primitives::*;
pub use crs::*;
pub use precision::*;
pub use grid::{GridFactors, TmGrid};

// transform module - has unique types
pub use transform::{
    TransformError, TransformationMetadata, TransformationMethod,
    TransformationAccuracy, AccuracySource, VerticalTransformation,
    BoundingBox, CoordinateTransformer, VerticalTransformer,
    SiteCalibrationBuilder, ControlPoint as TransformControlPoint,
    OrientationMethod, ScaleMethod, CalibrationResiduals, PointResidual,
};

// control module - survey-specific types (uses SurveyProject instead of ControlNetwork)
pub use control::{
    ControlPoint, ControlPointType, ControlPointObservation,
    ControlPointMetadata, ControlPointStatus, AccuracySource as ControlAccuracySource,
    SurveyProject, SurveyProjectMetadata, SurveyObservation,
    AdjustmentResult, AdjustmentStatistics, AdjustmentQuality,
    GNSSObservation, GNSSSolution, Constellation,
    CheckPoint, CheckPointSource, AccuracyMetadata,
    Monumentation, MonumentType, ObservationMethod,
    Residuals,
};

// vertical module
pub use vertical::{
    VerticalTransformer as VerticalTransformerV,
    VerticalAccuracyClass, VerticalError,
    HeightType, ElevationDerivation, ElevationMetadata,
    GeoidGrid, GeoidInterpolation,
};

// local module
pub use local::{
    LocalEngineeringCrs, LocalOrigin, LocalError,
    OrientationMethod as LocalOrientationMethod,
    ScaleMethod as LocalScaleMethod,
    CalibrationResiduals as LocalCalibrationResiduals,
    PointResidual as LocalPointResidual,
    ControlPointObservation as LocalControlPointObservation,
    CoordinateManager,
};