//! Surface models: DTM, DSM, TIN, Grid

use crate::tin::{EngineeringTIN, Breakline};
use engineering_geometry::primitives::{Point2D, FeatureId, CrsRef};
use engineering_geometry::geometries::EngineeringPolygon;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Surface model type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceType {
    DTM,                // Digital Terrain Model (bare earth)
    DSM,                // Digital Surface Model (top of vegetation/structures)
    DEM,                // Generic Digital Elevation Model
    DesignSurface,      // Engineering design surface (proposed)
    ExistingSurface,    // As-built surface
    DifferenceSurface,  // Cut/fill map
}

/// Surface accuracy metadata
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceAccuracy {
    pub horizontal_rmse: f64,
    pub vertical_rmse: f64,
    pub vertical_accuracy_class: VerticalAccuracyClass,
    pub checkpoint_rmse: Option<f64>,
    pub checkpoint_count: usize,
    pub systematic_bias: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum VerticalAccuracyClass {
    AsprsClass1,   // 0.05m RMSEz
    AsprsClass2,   // 0.10m RMSEz
    AsprsClass3,   // 0.20m RMSEz
    Nmas1,
    Nmas2,
    Custom(f64),
}

impl VerticalAccuracyClass {
    pub fn rmse_z(&self) -> f64 {
        match self {
            VerticalAccuracyClass::AsprsClass1 => 0.05,
            VerticalAccuracyClass::AsprsClass2 => 0.10,
            VerticalAccuracyClass::AsprsClass3 => 0.20,
            VerticalAccuracyClass::Nmas1 => 0.3048,
            VerticalAccuracyClass::Nmas2 => 0.6096,
            VerticalAccuracyClass::Custom(v) => *v,
        }
    }
}

/// Surface source metadata
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceSource {
    pub source_type: SourceType,
    pub datasets: Vec<String>,
    pub acquisition_date: chrono::DateTime<chrono::Utc>,
    pub sensor: Option<String>,
    pub flight_params: Option<FlightParameters>,
    pub processing_software: String,
    pub processing_date: chrono::DateTime<chrono::Utc>,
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

/// Processing step metadata
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessingStep {
    pub step_type: ProcessingStepType,
    pub algorithm: String,
    pub version: String,
    pub parameters: serde_json::Value,
    pub input_hash: String,
    pub output_hash: String,
    pub timestamp: chrono::DateTime<chrono::Utc>,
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

/// Regular grid surface
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringGrid {
    pub origin: Point2D,
    pub cell_size: f64,
    pub rows: u32,
    pub cols: u32,
    pub values: Vec<f32>, // Row-major, NaN = no data
    pub nodata_value: f32,
    pub interpolation: GridInterpolation,
    pub crs: CrsRef,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridInterpolation {
    Nearest,
    Bilinear,
}

impl EngineeringGrid {
    pub fn new(origin: Point2D, cell_size: f64, rows: u32, cols: u32, crs: CrsRef) -> Self {
        let size = (rows * cols) as usize;
        Self {
            origin,
            cell_size,
            rows,
            cols,
            values: vec![f32::NAN; size],
            nodata_value: f32::NAN,
            interpolation: GridInterpolation::Bilinear,
            crs,
        }
    }

    pub fn index(&self, row: u32, col: u32) -> usize {
        (row * self.cols + col) as usize
    }

    pub fn get(&self, row: u32, col: u32) -> Option<f32> {
        if row < self.rows && col < self.cols {
            let v = self.values[self.index(row, col)];
            if v.is_nan() { None } else { Some(v) }
        } else { None }
    }

    pub fn set(&mut self, row: u32, col: u32, value: f32) {
        if row < self.rows && col < self.cols {
            let idx = self.index(row, col);
            self.values[idx] = value;
        }
    }

    pub fn world_to_grid(&self, x: f64, y: f64) -> Option<(u32, u32)> {
        let col = ((x - self.origin.x) / self.cell_size).floor() as i64;
        let row = ((y - self.origin.y) / self.cell_size).floor() as i64;
        if col >= 0 && col < self.cols as i64 && row >= 0 && row < self.rows as i64 {
            Some((row as u32, col as u32))
        } else { None }
    }

    /// Cell centres joined by two triangles per four neighbours; cells without data leave a gap.
    pub fn to_tin(&self) -> crate::tin::EngineeringTIN {
        let mut vertex = vec![None; self.values.len()];
        let mut points = Vec::new();
        for row in 0..self.rows {
            for col in 0..self.cols {
                if let Some(z) = self.get(row, col) {
                    let p = self.grid_to_world(row, col);
                    vertex[self.index(row, col)] = Some(points.len() as u32);
                    points.push(engineering_geometry::primitives::Point3D::new(p.x, p.y, z as f64));
                }
            }
        }
        let mut triangles = Vec::new();
        for row in 1..self.rows {
            for col in 1..self.cols {
                let at = |r, c| vertex[self.index(r, c)];
                let corners = [at(row - 1, col - 1), at(row - 1, col), at(row, col), at(row, col - 1)];
                for t in [[0, 1, 2], [0, 2, 3]] {
                    if let [Some(a), Some(b), Some(c)] = t.map(|i: usize| corners[i]) {
                        triangles.push([a, b, c]);
                    }
                }
            }
        }
        crate::tin::EngineeringTIN::new(points, triangles, self.crs.clone())
    }

    pub fn grid_to_world(&self, row: u32, col: u32) -> Point2D {
        Point2D::new(
            self.origin.x + (col as f64 + 0.5) * self.cell_size,
            self.origin.y + (row as f64 + 0.5) * self.cell_size,
        )
    }

    pub fn interpolate(&self, x: f64, y: f64) -> Option<f64> {
        match self.interpolation {
            GridInterpolation::Nearest => self.interpolate_nearest(x, y),
            GridInterpolation::Bilinear => self.interpolate_bilinear(x, y),
        }
    }

    fn interpolate_nearest(&self, x: f64, y: f64) -> Option<f64> {
        self.world_to_grid(x, y).and_then(|(r, c)| self.get(r, c)).map(|v| v as f64)
    }

    /// Between the four surrounding cell centres; the outer half cell takes the edge values.
    fn interpolate_bilinear(&self, x: f64, y: f64) -> Option<f64> {
        self.world_to_grid(x, y)?;
        let u = ((x - self.origin.x) / self.cell_size - 0.5).clamp(0.0, (self.cols - 1) as f64);
        let v = ((y - self.origin.y) / self.cell_size - 0.5).clamp(0.0, (self.rows - 1) as f64);
        let (c, r) = (u.floor() as u32, v.floor() as u32);
        let (wx, wy) = (u - c as f64, v - r as f64);
        let mut z = 0.0;
        for (dr, dc, w) in [(0, 0, (1.0 - wx) * (1.0 - wy)), (0, 1, wx * (1.0 - wy)), (1, 0, (1.0 - wx) * wy), (1, 1, wx * wy)] {
            if w > 0.0 {
                z += w * self.get(r + dr, c + dc)? as f64;
            }
        }
        Some(z)
    }
}

/// Terrain model combining TIN and/or Grid
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainModel {
    pub model_id: FeatureId,
    pub name: String,
    pub surface_type: SurfaceType,
    pub tin: Option<EngineeringTIN>,
    pub grid: Option<EngineeringGrid>,
    pub breaklines: Vec<Breakline>,
    pub boundaries: Vec<EngineeringPolygon>,
    pub holes: Vec<EngineeringPolygon>,
    pub vertical_crs: CrsRef,
    pub geoid_model: Option<String>,
    pub accuracy: SurfaceAccuracy,
    pub source: SurfaceSource,
    pub processing_history: Vec<ProcessingStep>,
}

impl TerrainModel {
    pub fn new_dtm(name: String, crs: CrsRef) -> Self {
        Self {
            model_id: FeatureId::new(),
            name,
            surface_type: SurfaceType::DTM,
            tin: None,
            grid: None,
            breaklines: Vec::new(),
            boundaries: Vec::new(),
            holes: Vec::new(),
            vertical_crs: crs,
            geoid_model: None,
            accuracy: SurfaceAccuracy::default(),
            source: SurfaceSource::default(),
            processing_history: Vec::new(),
        }
    }

    pub fn new_dsm(name: String, crs: CrsRef) -> Self {
        Self {
            model_id: FeatureId::new(),
            name,
            surface_type: SurfaceType::DSM,
            tin: None,
            grid: None,
            breaklines: Vec::new(),
            boundaries: Vec::new(),
            holes: Vec::new(),
            vertical_crs: crs,
            geoid_model: None,
            accuracy: SurfaceAccuracy::default(),
            source: SurfaceSource::default(),
            processing_history: Vec::new(),
        }
    }

    pub fn set_tin(&mut self, tin: EngineeringTIN) {
        self.tin = Some(tin);
    }

    pub fn set_grid(&mut self, grid: EngineeringGrid) {
        self.grid = Some(grid);
    }

    pub fn add_breakline(&mut self, breakline: Breakline) {
        self.breaklines.push(breakline);
    }

    pub fn add_boundary(&mut self, boundary: EngineeringPolygon) {
        self.boundaries.push(boundary);
    }

    pub fn add_hole(&mut self, hole: EngineeringPolygon) {
        self.holes.push(hole);
    }

    pub fn elevation_at(&self, x: f64, y: f64) -> Option<f64> {
        // Try TIN first, then grid
        if let Some(tin) = &self.tin {
            if let Ok(z) = crate::tin::interpolate(tin, x, y) {
                return Some(z);
            }
        }
        if let Some(grid) = &self.grid {
            return grid.interpolate(x, y);
        }
        None
    }
}

impl Default for SurfaceAccuracy {
    fn default() -> Self {
        Self {
            horizontal_rmse: 0.0,
            vertical_rmse: 0.0,
            vertical_accuracy_class: VerticalAccuracyClass::AsprsClass1,
            checkpoint_rmse: None,
            checkpoint_count: 0,
            systematic_bias: None,
        }
    }
}

impl Default for SurfaceSource {
    fn default() -> Self {
        Self {
            source_type: SourceType::Composite,
            datasets: Vec::new(),
            acquisition_date: chrono::Utc::now(),
            sensor: None,
            flight_params: None,
            processing_software: "engineering-terrain".to_string(),
            processing_date: chrono::Utc::now(),
        }
    }
}

#[derive(Debug, Error)]
pub enum SurfaceError {
    #[error("No surface data available")]
    NoSurfaceData,
    #[error("Point outside surface bounds: ({0}, {1})")]
    OutsideBounds(f64, f64),
    #[error("Interpolation failed: {0}")]
    InterpolationFailed(String),
    #[error("Invalid surface type for operation: {0}")]
    InvalidSurfaceType(String),
    #[error("Grid interpolation failed: {0}")]
    GridInterpolationFailed(String),
}