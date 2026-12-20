//! Vertical reference system: geoid models, height types, vertical transformations

use crate::primitives::Point3D;
use crate::crs::CrsRef;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Vertical reference error
#[derive(Debug, Error)]
pub enum VerticalError {
    #[error("No geoid model available")]
    NoGeoidModel,
    #[error("Point outside geoid grid: {0}")]
    OutsideGrid(String),
    #[error("Interpolation failed: {0}")]
    InterpolationFailed(String),
    #[error("Invalid height type conversion: {0}")]
    InvalidConversion(String),
    #[error("Missing vertical CRS: {0}")]
    MissingVerticalCrs(String),
}

/// Height type enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeightType {
    Ellipsoidal,    // h (GNSS native)
    Orthometric,    // H (above geoid/MSL)
    Normal,         // H* (above quasi-geoid)
    Dynamic,        // Geopotential
    ChartDatum,     // LAT, MLLW, etc.
    Local,          // Arbitrary local datum
}

/// Elevation derivation method
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElevationDerivation {
    GNSS,
    Leveling,
    LiDAR,
    Photogrammetry,
    IfSAR,
    DTMInterpolation,
    DesignGrade,
    Unknown,
}

/// Elevation metadata (attached to every feature with elevation)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElevationMetadata {
    pub height_type: HeightType,
    pub vertical_crs: CrsRef,
    pub geoid_model: Option<String>,
    pub vertical_accuracy: Option<f64>,
    pub derivation: ElevationDerivation,
}

/// Geoid grid for interpolation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeoidGrid {
    pub name: String,
    pub min_lat: f64,
    pub max_lat: f64,
    pub min_lon: f64,
    pub max_lon: f64,
    pub lat_step: f64,
    pub lon_step: f64,
    pub data: Vec<f32>, // Undulations in metres, row-major (lat major)
    pub interpolation: GeoidInterpolation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeoidInterpolation {
    Bilinear,
}

impl GeoidGrid {
    /// Interpolate geoid undulation at lat/lon
    pub fn interpolate(&self, lat: f64, lon: f64) -> Result<f64, VerticalError> {
        // the predefined models carry no data until their grid is loaded
        if self.data.len() < self.rows() * self.cols() {
            return Err(VerticalError::NoGeoidModel);
        }
        // Check bounds
        if lat < self.min_lat || lat > self.max_lat || lon < self.min_lon || lon > self.max_lon {
            return Err(VerticalError::OutsideGrid(format!("Point ({}, {}) outside grid bounds", lat, lon)));
        }

        // Compute grid indices
        let lat_ratio = (lat - self.min_lat) / self.lat_step;
        let lon_ratio = (lon - self.min_lon) / self.lon_step;

        let lat_idx = lat_ratio.floor() as usize;
        let lon_idx = lon_ratio.floor() as usize;

        let lat_idx = lat_idx.min(self.rows() - 2);
        let lon_idx = lon_idx.min(self.cols() - 2);

        let lat_frac = lat_ratio - lat_idx as f64;
        let lon_frac = lon_ratio - lon_idx as f64;

        // Bilinear interpolation
        let n_rows = self.cols();
        let v00 = self.data[lat_idx * n_rows + lon_idx] as f64;
        let v01 = self.data[lat_idx * n_rows + lon_idx + 1] as f64;
        let v10 = self.data[(lat_idx + 1) * n_rows + lon_idx] as f64;
        let v11 = self.data[(lat_idx + 1) * n_rows + lon_idx + 1] as f64;

        let v0 = v00 + (v01 - v00) * lon_frac;
        let v1 = v10 + (v11 - v10) * lon_frac;
        let result = v0 + (v1 - v0) * lat_frac;

        Ok(result)
    }

    fn rows(&self) -> usize {
        ((self.max_lat - self.min_lat) / self.lat_step).ceil() as usize + 1
    }

    fn cols(&self) -> usize {
        ((self.max_lon - self.min_lon) / self.lon_step).ceil() as usize + 1
    }
}

/// Vertical transformer between height systems
pub struct VerticalTransformer {
    geoid_model: Option<GeoidGrid>,
    source_vertical_crs: String,
    target_vertical_crs: String,
}

impl VerticalTransformer {
    /// Create new vertical transformer
    pub fn new(source_vertical_crs: String, target_vertical_crs: String, geoid_model: Option<GeoidGrid>) -> Self {
        Self {
            geoid_model,
            source_vertical_crs,
            target_vertical_crs,
        }
    }

    /// Ellipsoidal height -> Orthometric height (H = h - N)
    pub fn ellipsoidal_to_orthometric(&self, lat: f64, lon: f64, h: f64) -> Result<f64, VerticalError> {
        let n = self.geoid_model.as_ref()
            .ok_or(VerticalError::NoGeoidModel)?
            .interpolate(lat, lon)?;
        Ok(h - n)
    }

    /// Orthometric height -> Ellipsoidal height (h = H + N)
    pub fn orthometric_to_ellipsoidal(&self, lat: f64, lon: f64, H: f64) -> Result<f64, VerticalError> {
        let n = self.geoid_model.as_ref()
            .ok_or(VerticalError::NoGeoidModel)?
            .interpolate(lat, lon)?;
        Ok(H + n)
    }

    /// Transform between vertical datums
    pub fn transform_vertical_datum(&self, coord: &crate::primitives::Point3D, from: &str, to: &str) -> Result<Point3D, VerticalError> {
        match (from, to) {
            ("ellipsoidal", "orthometric") => {
                let H = self.ellipsoidal_to_orthometric(coord.y, coord.x, coord.z)?;
                Ok(Point3D::new(coord.x, coord.y, H))
            }
            ("orthometric", "ellipsoidal") => {
                let h = self.orthometric_to_ellipsoidal(coord.y, coord.x, coord.z)?;
                Ok(Point3D::new(coord.x, coord.y, h))
            }
            _ => Err(VerticalError::InvalidConversion(format!("{} -> {}", from, to))),
        }
    }

    /// Get geoid undulation at point
    pub fn geoid_undulation(&self, lat: f64, lon: f64) -> Result<f64, VerticalError> {
        self.geoid_model.as_ref()
            .ok_or(VerticalError::NoGeoidModel)?
            .interpolate(lat, lon)
    }
}

/// Predefined geoid models
pub mod geoid_models {
    use super::GeoidGrid;

    /// EGM2008 1-degree grid (global, ~2MB)
    pub fn egm2008_1deg() -> GeoidGrid {
        GeoidGrid {
            name: "EGM2008 1-degree".to_string(),
            min_lat: -90.0,
            max_lat: 90.0,
            min_lon: -180.0,
            max_lon: 180.0,
            lat_step: 1.0,
            lon_step: 1.0,
            data: Vec::new(), // Would be loaded from file
            interpolation: super::GeoidInterpolation::Bilinear,
        }
    }

    /// EGM2008 2.5-minute grid (global, ~144MB)
    pub fn egm2008_2_5min() -> GeoidGrid {
        GeoidGrid {
            name: "EGM2008 2.5-min".to_string(),
            min_lat: -90.0,
            max_lat: 90.0,
            min_lon: -180.0,
            max_lon: 180.0,
            lat_step: 2.5 / 60.0,
            lon_step: 2.5 / 60.0,
            data: Vec::new(),
            interpolation: super::GeoidInterpolation::Bilinear,
        }
    }

    /// GEOID18 (USA)
    pub fn geoid18() -> GeoidGrid {
        GeoidGrid {
            name: "GEOID18".to_string(),
            min_lat: 15.0,
            max_lat: 72.0,
            min_lon: -180.0,
            max_lon: -60.0,
            lat_step: 1.0 / 60.0, // 1 arc-minute
            lon_step: 1.0 / 60.0,
            data: Vec::new(),
            interpolation: super::GeoidInterpolation::Bilinear,
        }
    }

    /// NZGeoid2016 (New Zealand)
    pub fn nzgeoid2016() -> GeoidGrid {
        GeoidGrid {
            name: "NZGeoid2016".to_string(),
            min_lat: -55.0,
            max_lat: -25.0,
            min_lon: 160.0,
            max_lon: 180.0,
            lat_step: 1.0 / 60.0,
            lon_step: 1.0 / 60.0,
            data: Vec::new(),
            interpolation: super::GeoidInterpolation::Bilinear,
        }
    }

    /// AUSGeoid2020 (Australia)
    pub fn ausgeoid2020() -> GeoidGrid {
        GeoidGrid {
            name: "AUSGeoid2020".to_string(),
            min_lat: -55.0,
            max_lat: -5.0,
            min_lon: 100.0,
            max_lon: 160.0,
            lat_step: 1.0 / 60.0,
            lon_step: 1.0 / 60.0,
            data: Vec::new(),
            interpolation: super::GeoidInterpolation::Bilinear,
        }
    }
}

/// Height type conversion utilities
pub fn convert_height(
    height: f64,
    from: HeightType,
    to: HeightType,
    transformer: &VerticalTransformer,
    lat: f64,
    lon: f64,
) -> Result<f64, VerticalError> {
    match (from, to) {
        (HeightType::Ellipsoidal, HeightType::Orthometric) => {
            transformer.ellipsoidal_to_orthometric(lat, lon, height)
        }
        (HeightType::Orthometric, HeightType::Ellipsoidal) => {
            transformer.orthometric_to_ellipsoidal(lat, lon, height)
        }
        (HeightType::Ellipsoidal, HeightType::Normal) => {
            // Normal height requires quasi-geoid
            Err(VerticalError::InvalidConversion("Normal height conversion requires quasi-geoid".to_string()))
        }
        _ => Err(VerticalError::InvalidConversion(format!("{} -> {} not implemented", from as u8, to as u8))),
    }
}

/// Vertical accuracy class (ASPRS, NMAS, etc.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerticalAccuracyClass {
    AsprsClass1,   // 0.05m RMSEz
    AsprsClass2,   // 0.10m RMSEz
    AsprsClass3,   // 0.20m RMSEz
    Nmas1,
    Nmas2,
    Custom(i32),    // User-defined RMSEz in micrometers
}

impl VerticalAccuracyClass {
    pub fn rmse_z(&self) -> f64 {
        match self {
            VerticalAccuracyClass::AsprsClass1 => 0.05,
            VerticalAccuracyClass::AsprsClass2 => 0.10,
            VerticalAccuracyClass::AsprsClass3 => 0.20,
            VerticalAccuracyClass::Nmas1 => 0.3048, // 1 ft at 90% confidence
            VerticalAccuracyClass::Nmas2 => 0.6096, // 2 ft at 90% confidence
            VerticalAccuracyClass::Custom(v) => *v as f64 / 1_000_000.0, // micrometers to meters
        }
    }
}