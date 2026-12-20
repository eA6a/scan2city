//! Longitudinal profile generation

use engineering_geometry::operations::offset::offset_linestring;
use serde::{Deserialize, Serialize};

/// Profile point
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfilePoint {
    pub station: f64,        // Distance along profile line
    pub elevation: f64,      // Interpolated elevation
    pub offset: f64,         // Perpendicular offset from centerline (0 = on centerline)
    pub slope: Option<f64>,  // Longitudinal slope (percent)
    pub chainage: Option<f64>, // Chainage (same as station but with formatting)
}

impl ProfilePoint {
    pub fn new(station: f64, elevation: f64) -> Self {
        Self {
            station,
            elevation,
            offset: 0.0,
            slope: None,
            chainage: None,
        }
    }
}

/// Longitudinal profile
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: crate::primitives::FeatureId,
    pub name: String,
    pub centerline: engineering_geometry::geometries::EngineeringLineString,
    pub points: Vec<ProfilePoint>,
    pub station_interval: f64,
    pub vertical_exaggeration: f64,
    pub crs: crate::primitives::CrsRef,
    pub accuracy: crate::primitives::AccuracyMetadata,
    pub provenance: crate::primitives::Provenance,
}

impl Profile {
    pub fn new(name: String, centerline: engineering_geometry::geometries::EngineeringLineString, crs: crate::primitives::CrsRef) -> Self {
        Self {
            id: crate::primitives::FeatureId::new(),
            name,
            centerline,
            points: Vec::new(),
            station_interval: 1.0,
            vertical_exaggeration: 10.0,
            crs,
            accuracy: crate::primitives::AccuracyMetadata::default(),
            provenance: crate::primitives::Provenance::generated("profile_generation", "0.1.0"),
        }
    }

    pub fn set_points(&mut self, points: Vec<ProfilePoint>) {
        self.points = points;
    }

    pub fn length(&self) -> f64 {
        self.points.last().map(|p| p.station).unwrap_or(0.0)
    }

    pub fn min_elevation(&self) -> f64 {
        self.points.iter().map(|p| p.elevation).fold(f64::INFINITY, f64::min)
    }

    pub fn max_elevation(&self) -> f64 {
        self.points.iter().map(|p| p.elevation).fold(f64::NEG_INFINITY, f64::max)
    }
}

/// Profile generation parameters
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileParams {
    pub station_interval: f64,
    pub vertical_exaggeration: f64,
    pub include_slope: bool,
    pub slope_units: SlopeUnits,
    pub interpolation_method: ProfileInterpolation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlopeUnits {
    Percent,
    Degrees,
    Ratio, // 1:N
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileInterpolation {
    Linear,
    CubicSpline,
    Akima,
}

impl Default for ProfileParams {
    fn default() -> Self {
        Self {
            station_interval: 1.0,
            vertical_exaggeration: 10.0,
            include_slope: true,
            slope_units: SlopeUnits::Percent,
            interpolation_method: ProfileInterpolation::Linear,
        }
    }
}

/// Generate longitudinal profile from TIN
pub fn tin_profile(
    tin: &crate::tin::EngineeringTIN,
    centerline: &engineering_geometry::geometries::EngineeringLineString,
    params: &ProfileParams,
) -> Result<crate::profile::Profile, ProfileError> {
    let mut profile = crate::profile::Profile::new("Profile".to_string(), centerline.clone(), tin.crs.clone());
    profile.station_interval = params.station_interval;
    profile.vertical_exaggeration = params.vertical_exaggeration;

    // Compute cumulative distances along centerline
    let coords: Vec<crate::primitives::Point2D> = centerline.coords.iter().filter_map(|p| p.as_2d()).collect();
    if coords.len() < 2 {
        return Err(ProfileError::InvalidCenterline);
    }

    let mut distances = vec![0.0];
    for i in 1..coords.len() {
        distances.push(distances[i - 1] + coords[i - 1].distance_to(&coords[i]));
    }
    let total_length = distances.last().copied().unwrap_or(0.0);

    // Sample at intervals
    let mut station = 0.0;
    let mut points = Vec::new();
    while station <= total_length {
        // Find segment containing this station
        let seg_idx = distances.iter().position(|&d| d >= station).unwrap_or(coords.len() - 1).clamp(1, coords.len() - 1);
        let seg_start = distances[seg_idx - 1];
        let seg_end = distances[seg_idx];
        let t = if seg_end > seg_start {
            (station - seg_start) / (seg_end - seg_start)
        } else {
            0.0
        };

        let x = coords[seg_idx - 1].x + t * (coords[seg_idx].x - coords[seg_idx - 1].x);
        let y = coords[seg_idx - 1].y + t * (coords[seg_idx].y - coords[seg_idx - 1].y);

        let z = crate::tin::interpolate(tin, x, y).unwrap_or(f64::NAN);
        if !z.is_nan() {
            let mut point = ProfilePoint::new(station, z);
            if params.include_slope && station > 0.0 && !points.is_empty() {
                let prev: &ProfilePoint = &points[points.len() - 1];
                let ds = station - prev.station;
                if ds > 0.0 {
                    let slope = (z - prev.elevation) / ds * 100.0; // percent
                    point.slope = Some(match params.slope_units {
                        crate::profile::SlopeUnits::Percent => slope,
                        crate::profile::SlopeUnits::Degrees => (slope / 100.0).atan().to_degrees(),
                        crate::profile::SlopeUnits::Ratio => {
                            if slope != 0.0 { 100.0 / slope } else { f64::INFINITY }
                        }
                    });
                }
            }
            points.push(point);
        }
        station += params.station_interval;
    }

    profile.set_points(points);
    Ok(profile)
}

/// Generate longitudinal profile from grid
pub fn grid_profile(
    grid: &crate::surface::EngineeringGrid,
    centerline: &engineering_geometry::geometries::EngineeringLineString,
    params: &ProfileParams,
) -> Result<crate::profile::Profile, ProfileError> {
    let mut profile = crate::profile::Profile::new("Profile".to_string(), centerline.clone(), grid.crs.clone());
    profile.station_interval = params.station_interval;
    profile.vertical_exaggeration = params.vertical_exaggeration;

    let coords: Vec<crate::primitives::Point2D> = centerline.coords.iter().filter_map(|p| p.as_2d()).collect();
    if coords.len() < 2 {
        return Err(ProfileError::InvalidCenterline);
    }

    let mut distances = vec![0.0];
    for i in 1..coords.len() {
        distances.push(distances[i - 1] + coords[i - 1].distance_to(&coords[i]));
    }
    let total_length = distances.last().copied().unwrap_or(0.0);

    let mut station = 0.0;
    let mut points = Vec::new();
    while station <= total_length {
        let seg_idx = distances.iter().position(|&d| d >= station).unwrap_or(coords.len() - 1).clamp(1, coords.len() - 1);
        let seg_start = distances[seg_idx - 1];
        let seg_end = distances[seg_idx];
        let t = if seg_end > seg_start {
            (station - seg_start) / (seg_end - seg_start)
        } else {
            0.0
        };

        let x = coords[seg_idx - 1].x + t * (coords[seg_idx].x - coords[seg_idx - 1].x);
        let y = coords[seg_idx - 1].y + t * (coords[seg_idx].y - coords[seg_idx - 1].y);

        let z = grid.interpolate(x, y).unwrap_or(f64::NAN);
        if !z.is_nan() {
            let mut point = ProfilePoint::new(station, z);
            if params.include_slope && station > 0.0 && !points.is_empty() {
                let prev: &ProfilePoint = &points[points.len() - 1];
                let ds = station - prev.station;
                if ds > 0.0 {
                    let slope = (z - prev.elevation) / ds * 100.0;
                    point.slope = Some(match params.slope_units {
                        crate::profile::SlopeUnits::Percent => slope,
                        crate::profile::SlopeUnits::Degrees => (slope / 100.0).atan().to_degrees(),
                        crate::profile::SlopeUnits::Ratio => if slope != 0.0 { 100.0 / slope } else { f64::INFINITY },
                    });
                }
            }
            points.push(point);
        }
        station += params.station_interval;
    }

    profile.set_points(points);
    Ok(profile)
}

/// Profile from TIN at multiple offsets (for cross-section comparison)
pub fn tin_multi_offset_profile(
    tin: &crate::tin::EngineeringTIN,
    centerline: &engineering_geometry::geometries::EngineeringLineString,
    offsets: &[f64],
    params: &ProfileParams,
) -> Result<Vec<crate::profile::Profile>, ProfileError> {
    let mut profiles = Vec::new();
    
    for &offset in offsets {
        // Create offset centerline
        let offset_line = offset_linestring(centerline, offset, params.station_interval)
            .map_err(|e| ProfileError::InterpolationFailed(e.to_string()))?;
        
        let profile = tin_profile(tin, &offset_line, params)?;
        profiles.push(profile);
    }
    
    Ok(profiles)
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("Invalid centerline: must have at least 2 points")]
    InvalidCenterline,
    #[error("Interpolation failed: {0}")]
    InterpolationFailed(String),
    #[error("Invalid parameters: {0}")]
    InvalidParameters(String),
}