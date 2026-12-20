//! Contour generation and processing

use crate::analysis::{ContourLine, ContourParams};
use engineering_geometry::primitives::Point2D;
use serde::{Deserialize, Serialize};

/// Contour dataset
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContourDataset {
    pub id: crate::primitives::FeatureId,
    pub name: String,
    pub contours: Vec<ContourLine>,
    pub params: ContourParams,
    pub source_surface: crate::primitives::FeatureId,
    pub crs: crate::primitives::CrsRef,
    pub elevation_range: (f64, f64),
    pub index_interval: u32,
}

impl ContourDataset {
    pub fn new(name: String, params: ContourParams, source_id: crate::primitives::FeatureId, crs: crate::primitives::CrsRef) -> Self {
        Self {
            id: crate::primitives::FeatureId::new(),
            name,
            contours: Vec::new(),
            params,
            source_surface: source_id,
            crs,
            elevation_range: (0.0, 0.0),
            index_interval: 5,
        }
    }

    pub fn add_contours(&mut self, contours: Vec<ContourLine>) {
        self.contours.extend(contours);
        self.update_elevation_range();
    }

    fn update_elevation_range(&mut self) {
        if self.contours.is_empty() {
            self.elevation_range = (0.0, 0.0);
        } else {
            let min = self.contours.iter().map(|c| c.elevation).fold(f64::INFINITY, f64::min);
            let max = self.contours.iter().map(|c| c.elevation).fold(f64::NEG_INFINITY, f64::max);
            self.elevation_range = (min, max);
        }
    }

    pub fn index_contours(&self) -> Vec<&ContourLine> {
        self.contours.iter().filter(|c| c.index == 1).collect()
    }

    pub fn intermediate_contours(&self) -> Vec<&ContourLine> {
        self.contours.iter().filter(|c| c.index == 0).collect()
    }

    pub fn total_length(&self) -> f64 {
        self.contours.iter().map(|c| c.geometry.length(crate::primitives::tolerance::PLANAR)).sum()
    }
}

/// Generate contours from TIN
pub fn generate_tin_contours(
    tin: &crate::tin::EngineeringTIN,
    params: &crate::analysis::ContourParams,
) -> Result<ContourDataset, ContourError> {
    let contours = crate::analysis::tin_contours(tin, params).map_err(|e| ContourError::InterpolationFailed(e.to_string()))?;
    
    let mut dataset = ContourDataset::new(
        format!("Contours: {}", tin.id),
        params.clone(),
        tin.id,
        tin.crs.clone(),
    );
    dataset.add_contours(contours);
    
    Ok(dataset)
}

/// Generate contours from grid
pub fn generate_grid_contours(
    grid: &crate::surface::EngineeringGrid,
    params: &ContourParams,
) -> Result<ContourDataset, ContourError> {
    let contours = crate::analysis::grid_contours(grid, params).map_err(|e| ContourError::InterpolationFailed(e.to_string()))?;
    
    let mut dataset = ContourDataset::new(
        format!("Contours: {}", grid.crs),
        params.clone(),
        crate::primitives::FeatureId::new(),
        grid.crs.clone(),
    );
    dataset.add_contours(contours);
    
    Ok(dataset)
}

/// Smooth contours using Douglas-Peucker
pub fn smooth_contours(
    contours: &mut [ContourLine],
    tolerance: f64,
) -> Result<(), ContourError> {
    for contour in contours {
        let coords: Vec<crate::primitives::Point2D> = contour.geometry.coords.iter()
            .filter_map(|p| p.as_2d())
            .collect();
        
        if coords.len() < 3 {
            continue;
        }

        let simplified = douglas_peucker(&coords, tolerance);
        
        if simplified.len() >= 2 {
            contour.geometry = engineering_geometry::geometries::EngineeringLineString::new_2d(simplified, contour.geometry.crs.clone());
        }
    }
    Ok(())
}

/// Douglas-Peucker line simplification
fn douglas_peucker(points: &[crate::primitives::Point2D], tolerance: f64) -> Vec<crate::primitives::Point2D> {
    if points.len() < 3 {
        return points.to_vec();
    }

    // Find point with maximum distance
    let mut max_dist = 0.0;
    let mut index = 0;
    let start = points[0];
    let end = points[points.len() - 1];

    for i in 1..points.len() - 1 {
        let dist = perpendicular_distance(&points[i], &start, &end);
        if dist > max_dist {
            max_dist = dist;
            index = i;
        }
    }

    if max_dist > tolerance {
        let left = douglas_peucker(&points[0..=index], tolerance);
        let right = douglas_peucker(&points[index..], tolerance);
        
        let mut result = left;
        result.extend(right[1..].to_vec());
        result
    } else {
        vec![points[0], points[points.len() - 1]]
    }
}

fn perpendicular_distance(pt: &crate::primitives::Point2D, a: &crate::primitives::Point2D, b: &crate::primitives::Point2D) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    
    if dx.abs() < 1e-12 && dy.abs() < 1e-12 {
        return pt.distance_to(a);
    }
    
    let t = ((pt.x - a.x) * dx + (pt.y - a.y) * dy) / (dx * dx + dy * dy);
    
    if t < 0.0 {
        return pt.distance_to(a);
    } else if t > 1.0 {
        return pt.distance_to(b);
    }
    
    let proj_x = a.x + t * dx;
    let proj_y = a.y + t * dy;
    
    ((pt.x - proj_x).powi(2) + (pt.y - proj_y).powi(2)).sqrt()
}

/// Label contours with elevation text
pub fn label_contours(
    contours: &mut [ContourLine],
    interval: f64,
    _index_interval: u32,
) {
    for contour in contours {
        if contour.index == 1 || contour.elevation % interval == 0.0 {
            contour.label = Some(format!("{:.1}", contour.elevation));
        }
    }
}

/// Filter contours by length
pub fn filter_contours_by_length(
    contours: &mut Vec<ContourLine>,
    min_length: f64,
) {
    contours.retain(|c| {
        c.geometry.length(crate::primitives::tolerance::PLANAR) >= min_length
    });
}

/// Filter contours by elevation range
pub fn filter_contours_by_elevation(
    contours: &mut Vec<ContourLine>,
    min_elev: f64,
    max_elev: f64,
) {
    contours.retain(|c| c.elevation >= min_elev && c.elevation <= max_elev);
}

/// Merge adjacent contour lines with same elevation
pub fn merge_adjacent_contours(
    contours: &mut Vec<ContourLine>,
    tolerance: f64,
) {
    // Sort by elevation
    contours.sort_by(|a, b| a.elevation.partial_cmp(&b.elevation).unwrap());
    
    let mut merged = Vec::new();
    let mut i = 0;
    
    while i < contours.len() {
        let mut current = contours[i].clone();
        let mut j = i + 1;
        
        while j < contours.len() {
            if (contours[j].elevation - current.elevation).abs() < 1e-6 {
                // Try to connect
                if let Some(connected) = try_connect(&current, &contours[j], tolerance) {
                    current = connected;
                    j += 1;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        
        merged.push(current);
        i = j;
    }
    
    *contours = merged;
}

fn try_connect(
    a: &ContourLine,
    b: &ContourLine,
    tolerance: f64,
) -> Option<ContourLine> {
    // Check if endpoints are close
    let a_coords: Vec<Point2D> = a.geometry.coords.iter().filter_map(|p| p.as_2d()).collect();
    let b_coords: Vec<Point2D> = b.geometry.coords.iter().filter_map(|p| p.as_2d()).collect();
    
    if a_coords.is_empty() || b_coords.is_empty() {
        return None;
    }
    
    let a_end = a_coords.last()?;
    let b_start = b_coords.first()?;
    
    if a_end.distance_to(b_start) < tolerance {
        // Connect a -> b
        let mut coords = a_coords;
        coords.extend(b_coords[1..].to_vec());
        let geometry = engineering_geometry::geometries::EngineeringLineString::new_2d(coords, a.geometry.crs.clone());
        return Some(ContourLine {
            id: crate::primitives::FeatureId::new(),
            elevation: a.elevation,
            geometry,
            index: a.index,
            label: a.label.clone(),
        });
    }
    
    let b_end = b_coords.last()?;
    let a_start = a_coords.first()?;
    
    if b_end.distance_to(a_start) < tolerance {
        // Connect b -> a
        let mut coords = b_coords;
        coords.extend(a_coords[1..].to_vec());
        let geometry = engineering_geometry::geometries::EngineeringLineString::new_2d(coords, a.geometry.crs.clone());
        return Some(ContourLine {
            id: crate::primitives::FeatureId::new(),
            elevation: a.elevation,
            geometry,
            index: a.index,
            label: a.label.clone(),
        });
    }
    
    None
}

#[derive(Debug, thiserror::Error)]
pub enum ContourError {
    #[error("No surface data available")]
    NoSurfaceData,
    #[error("Invalid contour parameters: {0}")]
    InvalidParameters(String),
    #[error("Interpolation failed: {0}")]
    InterpolationFailed(String),
    #[error("Smoothing failed: {0}")]
    SmoothingFailed(String),
}