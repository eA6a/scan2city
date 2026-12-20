//! Coordinate transformation using PROJ

pub mod proj;
pub mod pipeline;

use crate::primitives::{Coordinate, Point3D, FeatureId};
use crate::crs::{CrsType, CrsRef, LocalEngineeringCrs};
use thiserror::Error;

/// Transformation error
#[derive(Debug, Error)]
pub enum TransformError {
    #[error("CRS mismatch: {0}")]
    CrsMismatch(String),
    #[error("PROJ error: {0}")]
    ProjError(String),
    #[error("Invalid coordinate: {0}")]
    InvalidCoordinate(String),
    #[error("Transformation failed: {0}")]
    Failed(String),
    #[error("Unsupported CRS type: {0}")]
    UnsupportedCrs(String),
    #[error("Missing geoid grid: {0}")]
    MissingGeoidGrid(String),
}

/// Convergence and scale at an easting and northing of a Transverse Mercator grid known by its EPSG code.
pub fn grid_factors(crs: &CrsRef, coord: &Coordinate) -> Result<crate::grid::GridFactors, TransformError> {
    let grid = (crs.authority == "EPSG").then(|| crate::grid::TmGrid::for_epsg(crs.code)).flatten();
    let grid = grid.ok_or_else(|| TransformError::UnsupportedCrs(format!("{crs} is not a Transverse Mercator grid this code knows")))?;
    let (e, n) = match coord {
        Coordinate::XY(x, y) | Coordinate::XYZ(x, y, _) => (*x, *y),
    };
    Ok(grid.factors(e, n))
}

/// Transformation metadata (provenance)
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TransformationMetadata {
    pub source_crs: CrsRef,
    pub target_crs: CrsRef,
    pub method: TransformationMethod,
    pub area_of_use: Option<BoundingBox>,
    pub accuracy: TransformationAccuracy,
    pub grid_convergence_applied: bool,
    pub vertical_transformation: Option<VerticalTransformation>,
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub software: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TransformationMethod {
    Direct,
    Helmert7Param,
    Helmert3Param,
    Molodensky,
    GridShift,
    GeoidModel,
    Compound,
    LocalCalibration,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TransformationAccuracy {
    pub horizontal_rmse: Option<f64>,
    pub vertical_rmse: Option<f64>,
    pub source: AccuracySource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AccuracySource {
    Specification,
    Empirical,
    Manufacturer,
    Calibration,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VerticalTransformation {
    pub source_vertical_crs: String,
    pub target_vertical_crs: String,
    pub geoid_model: Option<String>,
    pub accuracy: TransformationAccuracy,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BoundingBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

/// High-level coordinate transformer using PROJ
pub struct CoordinateTransformer {
    proj: Option<proj::Proj>,
    source_crs: CrsRef,
    target_crs: CrsRef,
    apply_grid_convergence: bool,
    #[allow(dead_code)]
    vertical_transform: Option<VerticalTransformer>,
}

impl CoordinateTransformer {
    /// Create from CRS definitions
    pub fn new(source: &CrsType, target: &CrsType) -> Result<Self, TransformError> {
        let source_ref = crs_to_ref(source)?;
        let target_ref = crs_to_ref(target)?;
        
        let pipeline = build_pipeline(&source_ref, &target_ref)?;
        let proj = proj::Proj::new(&pipeline)?;
        
        Ok(Self {
            proj: Some(proj),
            source_crs: source_ref,
            target_crs: target_ref,
            apply_grid_convergence: false,
            vertical_transform: None,
        })
    }

    /// Create from CRS references
    pub fn from_refs(source: &CrsRef, target: &CrsRef) -> Result<Self, TransformError> {
        let pipeline = build_pipeline(source, target)?;
        let proj = proj::Proj::new(&pipeline)?;
        
        Ok(Self {
            proj: Some(proj),
            source_crs: source.clone(),
            target_crs: target.clone(),
            apply_grid_convergence: false,
            vertical_transform: None,
        })
    }

    /// Transform a single coordinate
    pub fn transform(&self, coord: &Coordinate) -> Result<Coordinate, TransformError> {
        let proj = self.proj.as_ref().ok_or(TransformError::Failed("No PROJ pipeline".to_string()))?;
        
        let mut xyz = match coord {
            Coordinate::XY(x, y) => [*x, *y, 0.0],
            Coordinate::XYZ(x, y, z) => [*x, *y, *z],
        };
        
        proj.transform(&mut xyz)?;
        
        Ok(match coord {
            Coordinate::XY(_, _) => Coordinate::XY(xyz[0], xyz[1]),
            Coordinate::XYZ(_, _, _) => Coordinate::XYZ(xyz[0], xyz[1], xyz[2]),
        })
    }

    /// Batch transform (more efficient)
    pub fn transform_batch(&self, coords: &[Coordinate]) -> Result<Vec<Coordinate>, TransformError> {
        coords.iter().map(|c| self.transform(c)).collect()
    }

    /// Grid convergence in degrees at a point of the source grid (Transverse Mercator grids only).
    pub fn grid_convergence(&self, coord: &Coordinate) -> Result<f64, TransformError> {
        grid_factors(&self.source_crs, coord).map(|f| f.convergence)
    }

    /// Point scale factor at a point of the source grid (Transverse Mercator grids only).
    pub fn point_scale_factor(&self, coord: &Coordinate) -> Result<f64, TransformError> {
        grid_factors(&self.source_crs, coord).map(|f| f.scale)
    }

    /// Get transformation metadata
    pub fn metadata(&self) -> TransformationMetadata {
        TransformationMetadata {
            source_crs: self.source_crs.clone(),
            target_crs: self.target_crs.clone(),
            method: TransformationMethod::Direct,
            area_of_use: None,
            accuracy: TransformationAccuracy { horizontal_rmse: None, vertical_rmse: None, source: AccuracySource::Unknown },
            grid_convergence_applied: self.apply_grid_convergence,
            vertical_transformation: self.vertical_transform.as_ref().map(|v| v.metadata()),
            timestamp: chrono::Utc::now(),
            software: format!("engineering-spatial {}", env!("CARGO_PKG_VERSION")),
        }
    }
}

/// Vertical transformer for geoid models
pub struct VerticalTransformer {
    geoid_model: Option<String>,
    source_vertical: String,
    target_vertical: String,
}

impl VerticalTransformer {
    pub fn new(source_vertical: String, target_vertical: String, geoid_model: Option<String>) -> Self {
        Self { geoid_model, source_vertical, target_vertical }
    }

    /// Ellipsoidal height -> Orthometric height (H = h - N)
    pub fn ellipsoidal_to_orthometric(&self, lat: f64, lon: f64, h: f64) -> Result<f64, TransformError> {
        let n = self.interpolate_geoid(lat, lon)?;
        Ok(h - n)
    }

    /// Orthometric height -> Ellipsoidal height (h = H + N)
    pub fn orthometric_to_ellipsoidal(&self, lat: f64, lon: f64, H: f64) -> Result<f64, TransformError> {
        let n = self.interpolate_geoid(lat, lon)?;
        Ok(H + n)
    }

    /// No grid is loaded here; [`crate::vertical::VerticalTransformer`] interpolates one.
    fn interpolate_geoid(&self, _lat: f64, _lon: f64) -> Result<f64, TransformError> {
        Err(TransformError::MissingGeoidGrid(self.geoid_model.clone().unwrap_or_else(|| "none".to_string())))
    }

    pub fn metadata(&self) -> VerticalTransformation {
        VerticalTransformation {
            source_vertical_crs: self.source_vertical.clone(),
            target_vertical_crs: self.target_vertical.clone(),
            geoid_model: self.geoid_model.clone(),
            accuracy: TransformationAccuracy { horizontal_rmse: None, vertical_rmse: None, source: AccuracySource::Unknown },
        }
    }
}

/// Site calibration builder
pub struct SiteCalibrationBuilder {
    authoritative_crs: CrsRef,
    control_points: Vec<ControlPoint>,
    orientation_method: OrientationMethod,
    scale_method: ScaleMethod,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ControlPoint {
    pub id: FeatureId,
    pub name: String,
    pub authoritative: Point3D,
    pub local: Point3D,
}

pub use crate::local::{CalibrationResiduals, OrientationMethod, PointResidual, ScaleMethod};

impl SiteCalibrationBuilder {
    pub fn new(authoritative_crs: CrsRef) -> Self {
        Self {
            authoritative_crs,
            control_points: Vec::new(),
            orientation_method: OrientationMethod::GridNorth,
            scale_method: ScaleMethod::None,
        }
    }

    pub fn add_control_point(&mut self, id: FeatureId, name: String, auth_x: f64, auth_y: f64, auth_z: f64, local_x: f64, local_y: f64, local_z: f64) {
        self.control_points.push(ControlPoint {
            id,
            name,
            authoritative: Point3D::new(auth_x, auth_y, auth_z),
            local: Point3D::new(local_x, local_y, local_z),
        });
    }

    pub fn set_orientation(&mut self, method: OrientationMethod) {
        self.orientation_method = method;
    }

    pub fn set_scale_method(&mut self, method: ScaleMethod) {
        self.scale_method = method;
    }

    fn calibrate(&self) -> Result<crate::local::SiteCalibration, TransformError> {
        let observations = self
            .control_points
            .iter()
            .map(|p| crate::local::ControlPointObservation { point_id: p.id, authoritative: p.authoritative, local: p.local, weight: 1.0 })
            .collect();
        crate::local::SiteCalibration::compute("Site_Calibration".to_string(), self.authoritative_crs.clone(), observations, self.orientation_method, self.scale_method)
            .map_err(|e| TransformError::Failed(e.to_string()))
    }

    pub fn compute(&self) -> Result<LocalEngineeringCrs, TransformError> {
        Ok(self.calibrate()?.to_local_crs())
    }

    pub fn residuals(&self) -> Result<CalibrationResiduals, TransformError> {
        Ok(self.calibrate()?.residuals)
    }
}

/// Convert CrsType to CrsRef
fn crs_to_ref(crs: &CrsType) -> Result<CrsRef, TransformError> {
    match crs {
        CrsType::Geographic(g) => Ok(CrsRef::new(g.authority.clone(), g.code).with_epoch(g.epoch.unwrap_or(2020.0))),
        CrsType::Projected(p) => Ok(CrsRef::new(p.authority.clone(), p.code).with_epoch(p.epoch.unwrap_or(2020.0))),
        CrsType::Geocentric(g) => Ok(CrsRef::new(g.authority.clone(), g.code).with_epoch(g.epoch.unwrap_or(2020.0))),
        CrsType::LocalEngineering(_l) => Ok(CrsRef::new("LOCAL".to_string(), 0)),
        CrsType::Compound(c) => crs_to_ref(&c.horizontal),
    }
}

/// Build PROJ pipeline string
fn build_pipeline(source: &CrsRef, target: &CrsRef) -> Result<String, TransformError> {
    // Simplified: create basic pipeline
    // Full implementation would handle all CRS types and use PROJ's pipeline
    Ok(format!("+proj=pipeline +step +proj=unitconvert +xy_in=deg +xy_out=rad +step +init={}:{} +step +inv +init={}:{}", 
        source.authority, source.code, target.authority, target.code))
}

pub(crate) fn crs_from_ref(ref_: &CrsRef) -> CrsType {
        if ref_.authority == "EPSG" && ref_.code == 4326 {
            CrsType::Geographic(crate::crs::GeographicCrs {
                authority: "EPSG".to_string(),
                code: 4326,
                name: "WGS 84".to_string(),
                datum: crate::crs::datums::wgs84(),
                prime_meridian: crate::crs::PrimeMeridian::Greenwich,
                unit: crate::crs::AngularUnit::Degree,
                axis_order: crate::crs::AxisOrder::LatLon,
                epoch: ref_.epoch,
            })
        } else {
            CrsType::Projected(crate::crs::ProjectedCrs {
                authority: ref_.authority.clone(),
                code: ref_.code,
                name: format!("{}:{}", ref_.authority, ref_.code),
                base_geographic_crs: crate::crs::GeographicCrs {
                    authority: "EPSG".to_string(),
                    code: 4326,
                    name: "WGS 84".to_string(),
                    datum: crate::crs::datums::wgs84(),
                    prime_meridian: crate::crs::PrimeMeridian::Greenwich,
                    unit: crate::crs::AngularUnit::Degree,
                    axis_order: crate::crs::AxisOrder::LatLon,
                    epoch: ref_.epoch,
                },
                projection: crate::crs::Projection {
                    method: crate::crs::ProjectionMethod::TransverseMercator,
                    parameters: std::collections::HashMap::new(),
                },
                unit: crate::crs::LinearUnit::Metre,
                axis_order: crate::crs::AxisOrder::EastingNorthing,
                epoch: ref_.epoch,
            })
        }
    }
