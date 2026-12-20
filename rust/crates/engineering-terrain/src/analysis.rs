//! Terrain analysis: contours, slope, aspect, hillshade, curvature

use crate::surface::EngineeringGrid;
use engineering_geometry::primitives::{Point2D, Point3D};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Contour line with elevation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContourLine {
    pub id: crate::primitives::FeatureId,
    pub elevation: f64,
    pub geometry: engineering_geometry::geometries::EngineeringLineString,
    pub index: u32, // 1 = index contour, 0 = intermediate
    pub label: Option<String>,
}

impl ContourLine {
    pub fn new(elevation: f64, geometry: engineering_geometry::geometries::EngineeringLineString) -> Self {
        Self {
            id: crate::primitives::FeatureId::new(),
            elevation,
            geometry,
            index: 0,
            label: None,
        }
    }
}

/// Contour generation parameters
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContourParams {
    pub interval: f64,
    pub index_interval: u32, // Every Nth contour is an index contour
    pub min_elevation: Option<f64>,
    pub max_elevation: Option<f64>,
    pub smoothing: ContourSmoothing,
    pub min_length: f64, // Minimum contour length to keep
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ContourSmoothing {
    None,
    DouglasPeucker { tolerance: f64 },
    Spline { tension: f64 },
}

impl Default for ContourParams {
    fn default() -> Self {
        Self {
            interval: 1.0,
            index_interval: 5,
            min_elevation: None,
            max_elevation: None,
            smoothing: ContourSmoothing::None,
            min_length: 0.0,
        }
    }
}

/// Slope and aspect result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlopeAspectGrid {
    pub slope: EngineeringGrid,      // Slope in degrees
    pub aspect: EngineeringGrid,     // Aspect in degrees (0=N, 90=E, 180=S, 270=W)
    pub crs: crate::primitives::CrsRef,
}

/// Hillshade grid
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HillshadeGrid {
    pub values: EngineeringGrid,     // 0-255 intensity
    pub azimuth: f64,                // Sun azimuth (degrees from north)
    pub altitude: f64,               // Sun altitude (degrees above horizon)
    pub crs: crate::primitives::CrsRef,
}

/// Curvature grid
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurvatureGrid {
    pub profile: EngineeringGrid,    // Profile curvature
    pub plan: EngineeringGrid,       // Plan curvature
    pub combined: EngineeringGrid,   // Profile - plan = -(zxx + zyy); positive on a crest
    pub crs: crate::primitives::CrsRef,
}

/// Viewshed analysis result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewshedResult {
    pub visible: EngineeringGrid,    // 1 = visible, 0 = not visible
    pub distance: EngineeringGrid,   // Distance to horizon
    pub observer: Point3D,
    pub crs: crate::primitives::CrsRef,
}

/// Watershed analysis result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WatershedResult {
    pub flow_direction: EngineeringGrid,    // D8 flow direction (1-8)
    pub flow_accumulation: EngineeringGrid, // Number of upstream cells
    pub stream_network: Vec<engineering_geometry::geometries::EngineeringLineString>,
    pub catchments: Vec<engineering_geometry::geometries::EngineeringPolygon>,
    pub crs: crate::primitives::CrsRef,
}

/// Generate contours from TIN
pub fn tin_contours(tin: &crate::tin::EngineeringTIN, params: &ContourParams) -> Result<Vec<ContourLine>, AnalysisError> {
    crate::tin::tin_contours(tin, params)
}

/// Generate contours from grid: between cell centres, two triangles per four neighbours
pub fn grid_contours(grid: &EngineeringGrid, params: &ContourParams) -> Result<Vec<ContourLine>, AnalysisError> {
    tin_contours(&grid.to_tin(), params)
}

/// Compute slope and aspect from grid
pub fn grid_slope_aspect(grid: &crate::surface::EngineeringGrid) -> Result<SlopeAspectGrid, AnalysisError> {
    let mut slope = crate::surface::EngineeringGrid::new(grid.origin, grid.cell_size, grid.rows, grid.cols, grid.crs.clone());
    let mut aspect = crate::surface::EngineeringGrid::new(grid.origin, grid.cell_size, grid.rows, grid.cols, grid.crs.clone());
    
    for row in 1..grid.rows.saturating_sub(1) {
        for col in 1..grid.cols.saturating_sub(1) {
            let z = grid.get(row, col);
            let zn = grid.get(row + 1, col); // rows count northwards
            let zs = grid.get(row - 1, col);
            let zw = grid.get(row, col - 1);
            let ze = grid.get(row, col + 1);
            
            if z.is_none() || zn.is_none() || zs.is_none() || zw.is_none() || ze.is_none() {
                continue;
            }
            
            let zn = zn.unwrap() as f64;
            let zs = zs.unwrap() as f64;
            let zw = zw.unwrap() as f64;
            let ze = ze.unwrap() as f64;
            
            let dz_dx = (ze - zw) / (2.0 * grid.cell_size);
            let dz_dy = (zn - zs) / (2.0 * grid.cell_size);
            
            let slope_rad = (dz_dx * dz_dx + dz_dy * dz_dy).sqrt().atan();
            let slope_deg = slope_rad.to_degrees();
            
            let aspect_rad = if dz_dx.abs() < 1e-12 && dz_dy.abs() < 1e-12 {
                0.0
            } else {
                // downslope, clockwise from north
                let a = (-dz_dx).atan2(-dz_dy);
                if a < 0.0 { a + std::f64::consts::TAU } else { a }
            };
            let aspect_deg = aspect_rad.to_degrees();
            
            slope.set(row, col, slope_deg as f32);
            aspect.set(row, col, aspect_deg as f32);
        }
    }
    
    Ok(SlopeAspectGrid { slope, aspect, crs: grid.crs.clone() })
}

/// Compute hillshade from grid
pub fn grid_hillshade(grid: &crate::surface::EngineeringGrid, azimuth: f64, altitude: f64) -> Result<HillshadeGrid, AnalysisError> {
    let slope_aspect = grid_slope_aspect(grid)?;
    let mut hillshade = crate::surface::EngineeringGrid::new(grid.origin, grid.cell_size, grid.rows, grid.cols, grid.crs.clone());
    
    let azimuth_rad = azimuth.to_radians();
    let altitude_rad = altitude.to_radians();
    let sin_alt = altitude_rad.sin();
    let cos_alt = altitude_rad.cos();
    
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            let slope = slope_aspect.slope.get(row, col);
            let aspect = slope_aspect.aspect.get(row, col);
            
            if slope.is_none() || aspect.is_none() {
                continue;
            }
            
            let slope_rad = slope.unwrap() as f64 * std::f64::consts::PI / 180.0;
            let aspect_rad = aspect.unwrap() as f64 * std::f64::consts::PI / 180.0;
            
            let intensity = sin_alt * slope_rad.cos() + cos_alt * slope_rad.sin() * (azimuth_rad - aspect_rad).cos();
            let value = (255.0 * intensity.max(0.0)).round() as u8;
            
            hillshade.set(row, col, value as f32);
        }
    }
    
    Ok(HillshadeGrid { values: hillshade, azimuth, altitude, crs: grid.crs.clone() })
}

/// Compute curvature from grid
pub fn grid_curvature(grid: &crate::surface::EngineeringGrid) -> Result<CurvatureGrid, AnalysisError> {
    let mut profile = crate::surface::EngineeringGrid::new(grid.origin, grid.cell_size, grid.rows, grid.cols, grid.crs.clone());
    let mut plan = crate::surface::EngineeringGrid::new(grid.origin, grid.cell_size, grid.rows, grid.cols, grid.crs.clone());
    let mut combined = crate::surface::EngineeringGrid::new(grid.origin, grid.cell_size, grid.rows, grid.cols, grid.crs.clone());
    
    for row in 1..grid.rows.saturating_sub(1) {
        for col in 1..grid.cols.saturating_sub(1) {
            let z = grid.get(row, col);
            let zn = grid.get(row - 1, col);
            let zs = grid.get(row + 1, col);
            let zw = grid.get(row, col - 1);
            let ze = grid.get(row, col + 1);
            let znw = grid.get(row - 1, col - 1);
            let zne = grid.get(row - 1, col + 1);
            let zsw = grid.get(row + 1, col - 1);
            let zse = grid.get(row + 1, col + 1);
            
            if z.is_none() || zn.is_none() || zs.is_none() || zw.is_none() || ze.is_none() ||
               znw.is_none() || zne.is_none() || zsw.is_none() || zse.is_none() {
                continue;
            }
            
            let z = z.unwrap() as f64;
            let zn = zn.unwrap() as f64;
            let zs = zs.unwrap() as f64;
            let zw = zw.unwrap() as f64;
            let ze = ze.unwrap() as f64;
            let znw = znw.unwrap() as f64;
            let zne = zne.unwrap() as f64;
            let zsw = zsw.unwrap() as f64;
            let zse = zse.unwrap() as f64;
            
            let dx = grid.cell_size;
            let dy = grid.cell_size;
            
            // Second derivatives
            let d2z_dx2 = (ze - 2.0 * z + zw) / (dx * dx);
            let d2z_dy2 = (zs - 2.0 * z + zn) / (dy * dy);
            let d2z_dxdy = (zse - zsw - zne + znw) / (4.0 * dx * dy);
            
            let p = (ze - zw) / (2.0 * dx); // dz/dx
            let q = (zs - zn) / (2.0 * dy); // dz/drow, as in d2z_dxdy
            let g = p * p + q * q;

            // Zevenbergen & Thorne (1987): along the slope and across it; no direction on the flat
            let (profile_curv, plan_curv) = if g > 1e-12 {
                (
                    -(d2z_dx2 * p * p + 2.0 * d2z_dxdy * p * q + d2z_dy2 * q * q) / g,
                    (d2z_dx2 * q * q - 2.0 * d2z_dxdy * p * q + d2z_dy2 * p * p) / g,
                )
            } else {
                (0.0, 0.0)
            };

            profile.set(row, col, profile_curv as f32);
            plan.set(row, col, plan_curv as f32);
            combined.set(row, col, -(d2z_dx2 + d2z_dy2) as f32);
        }
    }
    
    Ok(CurvatureGrid { profile, plan, combined, crs: grid.crs.clone() })
}

#[derive(Debug, Error)]
pub enum AnalysisError {
    #[error("No surface data available")]
    NoSurfaceData,
    #[error("Point outside surface bounds: ({0}, {1})")]
    OutsideBounds(f64, f64),
    #[error("Interpolation failed: {0}")]
    InterpolationFailed(String),
    #[error("Invalid contour parameters: {0}")]
    InvalidContourParams(String),
    #[error("Grid interpolation failed: {0}")]
    GridInterpolationFailed(String),
    #[error("TIN interpolation failed: {0}")]
    TinInterpolationFailed(String),
}