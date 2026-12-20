//! Cross-section generation

use serde::{Deserialize, Serialize};

/// Cross-section point
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossSectionPoint {
    pub offset: f64,       // Perpendicular offset from centerline (negative = left)
    pub elevation: f64,    // Interpolated elevation
    pub slope: Option<f64>, // Cross slope (percent)
    pub distance: f64,     // Distance along offset line
}

impl CrossSectionPoint {
    pub fn new(offset: f64, elevation: f64) -> Self {
        Self {
            offset,
            elevation,
            slope: None,
            distance: 0.0,
        }
    }
}

/// Cross-section
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossSection {
    pub id: crate::primitives::FeatureId,
    pub station: f64,              // Station along centerline
    pub centerline: engineering_geometry::geometries::EngineeringLineString,
    pub points: Vec<CrossSectionPoint>,
    pub width: f64,                // Total width (left + right)
    pub interval: f64,             // Sampling interval
    pub crs: crate::primitives::CrsRef,
    pub accuracy: crate::primitives::AccuracyMetadata,
    pub provenance: crate::primitives::Provenance,
}

impl CrossSection {
    pub fn new(station: f64, centerline: engineering_geometry::geometries::EngineeringLineString, crs: crate::primitives::CrsRef) -> Self {
        Self {
            id: crate::primitives::FeatureId::new(),
            station,
            centerline,
            points: Vec::new(),
            width: 0.0,
            interval: 1.0,
            crs,
            accuracy: crate::primitives::AccuracyMetadata::default(),
            provenance: crate::primitives::Provenance::generated("cross_section_generation", "0.1.0"),
        }
    }

    pub fn set_points(&mut self, points: Vec<CrossSectionPoint>) {
        self.points = points;
    }

    pub fn width(&self) -> f64 {
        if self.points.is_empty() { return 0.0; }
        let min = self.points.iter().map(|p| p.offset).fold(f64::INFINITY, f64::min);
        let max = self.points.iter().map(|p| p.offset).fold(f64::NEG_INFINITY, f64::max);
        max - min
    }

    pub fn left_width(&self) -> f64 {
        self.points.iter().filter(|p| p.offset < 0.0).map(|p| -p.offset).fold(0.0, f64::max)
    }

    pub fn right_width(&self) -> f64 {
        self.points.iter().filter(|p| p.offset > 0.0).map(|p| p.offset).fold(0.0, f64::max)
    }
}

/// Cross-section generation parameters
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionParams {
    pub width: f64,                // Total width (left + right)
    pub interval: f64,             // Sampling interval
    pub num_points: Option<usize>, // Alternative to interval: fixed number of points
    pub include_slope: bool,
    pub slope_units: crate::profile::SlopeUnits,
    pub left_width: Option<f64>,   // Override left width
    pub right_width: Option<f64>,  // Override right width
}

impl Default for SectionParams {
    fn default() -> Self {
        Self {
            width: 20.0,
            interval: 1.0,
            num_points: None,
            include_slope: true,
            slope_units: crate::profile::SlopeUnits::Percent,
            left_width: None,
            right_width: None,
        }
    }
}

/// Generate cross-sections from TIN at regular stations
pub fn tin_cross_sections(
    tin: &crate::tin::EngineeringTIN,
    centerline: &engineering_geometry::geometries::EngineeringLineString,
    params: &SectionParams,
) -> Result<Vec<crate::section::CrossSection>, SectionError> {
    let coords: Vec<crate::primitives::Point2D> = centerline.coords.iter().filter_map(|p| p.as_2d()).collect();
    if coords.len() < 2 {
        return Err(SectionError::InvalidCenterline);
    }

    // Compute cumulative distances
    let mut distances = vec![0.0];
    for i in 1..coords.len() {
        distances.push(distances[i - 1] + coords[i - 1].distance_to(&coords[i]));
    }
    let total_length = distances.last().copied().unwrap_or(0.0);

    // Compute perpendicular directions for each segment
    let mut sections = Vec::new();
    let mut station = 0.0;
    let station_interval = 10.0; // Default station interval

    while station <= total_length {
        // Find segment
        let seg_idx = distances.iter().position(|&d| d >= station).unwrap_or(coords.len() - 1).clamp(1, coords.len() - 1);
        let seg_start = distances[seg_idx - 1];
        let seg_end = distances[seg_idx];
        let t = if station > seg_start && seg_end > seg_start {
            (station - seg_start) / (seg_end - seg_start)
        } else {
            0.0
        };

        let seg_start_pt = &coords[seg_idx - 1];
        let seg_end_pt = &coords[seg_idx];
        let dx = seg_end_pt.x - seg_start_pt.x;
        let dy = seg_end_pt.y - seg_start_pt.y;
        let len = (dx * dx + dy * dy).sqrt();

        if len < 1e-9 {
            station += station_interval;
            continue;
        }

        // To the right of the centerline, so negative offsets are left
        let px = dy / len;
        let py = -dx / len;

        // Station point
        let station_x = seg_start_pt.x + t * dx;
        let station_y = seg_start_pt.y + t * dy;

        // Left and right widths
        let left_w = params.left_width.unwrap_or(params.width / 2.0);
        let right_w = params.right_width.unwrap_or(params.width / 2.0);

        // Sample cross-section
        let num_points = params.num_points.unwrap_or(
            ((left_w + right_w) / params.interval).ceil() as usize + 1
        );

        let mut points = Vec::with_capacity(num_points);
        let _half_width = params.width / 2.0;

        for i in 0..num_points {
            let offset = -left_w + (i as f64 / (num_points - 1).max(1) as f64) * (left_w + right_w);
            let x = station_x + offset * px;
            let y = station_y + offset * py;
            
            let z = crate::tin::interpolate(tin, x, y).unwrap_or(f64::NAN);
            if !z.is_nan() {
                let mut point = crate::section::CrossSectionPoint::new(offset, z);
                if params.include_slope && points.len() > 0 {
                    let prev: &crate::section::CrossSectionPoint = &points[points.len() - 1];
                    let doffset = offset - prev.offset;
                    if doffset.abs() > 1e-9 {
                        let cross_slope = (z - prev.elevation) / doffset * 100.0;
                        point.slope = Some(match crate::profile::SlopeUnits::Percent {
                            crate::profile::SlopeUnits::Percent => cross_slope,
                            crate::profile::SlopeUnits::Degrees => (cross_slope / 100.0).atan().to_degrees(),
                            crate::profile::SlopeUnits::Ratio => if cross_slope != 0.0 { 100.0 / cross_slope } else { f64::INFINITY },
                        });
                    }
                }
                point.distance = offset.abs();
                points.push(point);
            }
        }

        let mut section = crate::section::CrossSection::new(station, centerline.clone(), tin.crs.clone());
        section.set_points(points);
        section.width = params.width;
        section.interval = params.interval;
        sections.push(section);

        station += station_interval;
    }

    Ok(sections)
}

/// Generate cross-sections from grid
pub fn grid_cross_sections(
    _grid: &crate::surface::EngineeringGrid,
    _centerline: &engineering_geometry::geometries::EngineeringLineString,
    _params: &SectionParams,
) -> Result<Vec<crate::section::CrossSection>, SectionError> {
    // Similar implementation using grid.interpolate instead of tin_interpolate
    // Simplified - would follow same pattern as tin_cross_sections
    Err(SectionError::NotImplemented)
}

/// Generate cross-sections at specific stations
pub fn tin_cross_sections_at_stations(
    tin: &crate::tin::EngineeringTIN,
    centerline: &engineering_geometry::geometries::EngineeringLineString,
    stations: &[f64],
    params: &SectionParams,
) -> Result<Vec<crate::section::CrossSection>, SectionError> {
    let mut sections = Vec::new();
    
    for &station in stations {
        // Find segment containing this station
        let coords: Vec<crate::primitives::Point2D> = centerline.coords.iter().filter_map(|p| p.as_2d()).collect();
        if coords.len() < 2 {
            return Err(SectionError::InvalidCenterline);
        }

        let mut distances = vec![0.0];
        for i in 1..coords.len() {
            distances.push(distances[i - 1] + coords[i - 1].distance_to(&coords[i]));
        }

        let seg_idx = distances.iter().position(|&d| d >= station).unwrap_or(coords.len() - 1).clamp(1, coords.len() - 1);
        let seg_start = distances[seg_idx - 1];
        let seg_end = distances[seg_idx];
        let t = if station > seg_start && seg_end > seg_start {
            (station - seg_start) / (seg_end - seg_start)
        } else {
            0.0
        };

        let seg_start_pt = &coords[seg_idx - 1];
        let seg_end_pt = &coords[seg_idx];
        let dx = seg_end_pt.x - seg_start_pt.x;
        let dy = seg_end_pt.y - seg_start_pt.y;
        let len = (dx * dx + dy * dy).sqrt();

        if len < 1e-9 {
            continue;
        }

        let px = dy / len;
        let py = -dx / len;

        let station_x = seg_start_pt.x + t * dx;
        let station_y = seg_start_pt.y + t * dy;

        let left_w = params.left_width.unwrap_or(params.width / 2.0);
        let right_w = params.right_width.unwrap_or(params.width / 2.0);

        let num_points = params.num_points.unwrap_or(
            ((left_w + right_w) / params.interval).ceil() as usize + 1
        );

        let mut points = Vec::with_capacity(num_points);
        for i in 0..num_points {
            let offset = -left_w + (i as f64 / (num_points - 1).max(1) as f64) * (left_w + right_w);
            let x = station_x + offset * px;
            let y = station_y + offset * py;
            
            let z = crate::tin::interpolate(tin, x, y).unwrap_or(f64::NAN);
            if !z.is_nan() {
                let mut point = crate::section::CrossSectionPoint::new(offset, z);
                if params.include_slope && points.len() > 0 {
                    let prev: &crate::section::CrossSectionPoint = &points[points.len() - 1];
                    let doffset = offset - prev.offset;
                    if doffset.abs() > 1e-9 {
                        let cross_slope = (z - prev.elevation) / doffset * 100.0;
                        point.slope = Some(cross_slope);
                    }
                }
                point.distance = offset.abs();
                points.push(point);
            }
        }

        let mut section = crate::section::CrossSection::new(station, centerline.clone(), tin.crs.clone());
        section.set_points(points);
        section.width = params.width;
        section.interval = params.interval;
        sections.push(section);
    }

    Ok(sections)
}

#[derive(Debug, thiserror::Error)]
pub enum SectionError {
    #[error("Invalid centerline: must have at least 2 points")]
    InvalidCenterline,
    #[error("Interpolation failed: {0}")]
    InterpolationFailed(String),
    #[error("Invalid parameters: {0}")]
    InvalidParameters(String),
    #[error("Not implemented")]
    NotImplemented,
}