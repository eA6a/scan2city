//! Cut/fill volume calculations

use engineering_geometry::EngineeringGeometry;
use serde::{Deserialize, Serialize};

/// Cut/fill result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CutFillResult {
    pub cut_volume: f64,
    pub fill_volume: f64,
    pub net_volume: f64,
    pub cut_area: f64,
    pub fill_area: f64,
    pub total_area: f64,
    pub reference_surface: SurfaceReference,
    pub boundary: engineering_geometry::geometries::EngineeringPolygon,
    pub cell_size: f64,
    pub crs: crate::primitives::CrsRef,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SurfaceReference {
    Datum(f64),           // Horizontal datum plane at elevation
    Surface(String),      // Another surface by ID
    DesignSurface,        // Design surface
    ExistingSurface,      // Existing ground surface
}

/// Volume calculation parameters
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VolumeParams {
    pub reference: SurfaceReference,
    pub boundary: Option<engineering_geometry::geometries::EngineeringPolygon>,
    pub cell_size: f64,
    pub method: VolumeMethod,
    pub cut_fill_boundary: Option<engineering_geometry::geometries::EngineeringPolygon>, // Separate cut/fill boundary
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VolumeMethod {
    Grid,           // Grid-based (prismoidal)
    Tin,            // TIN-based (prism)
    Prismoidal,     // Prismoidal formula
    AverageEndArea, // Average end area
    Pyramid,        // Pyramid/frustum
}

impl Default for VolumeParams {
    fn default() -> Self {
        Self {
            reference: SurfaceReference::Datum(0.0),
            boundary: None,
            cell_size: 1.0,
            method: VolumeMethod::Grid,
            cut_fill_boundary: None,
        }
    }
}

/// Mass haul diagram point
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MassHaulPoint {
    pub station: f64,
    pub cumulative_volume: f64, // Cumulative cut/fill volume
    pub cut_volume: f64,
    pub fill_volume: f64,
    pub net_volume: f64,
}

/// Mass haul diagram
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MassHaulDiagram {
    pub points: Vec<MassHaulPoint>,
    pub free_haul_distance: f64,
    pub overhaul_distance: f64,
    pub project_length: f64,
}

/// Calculate cut/fill between two TIN surfaces
pub fn tin_cut_fill(
    existing: &crate::tin::EngineeringTIN,
    design: &crate::tin::EngineeringTIN,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    params: &VolumeParams,
) -> Result<CutFillResult, VolumeError> {
    // Use grid sampling over boundary
    let bbox = boundary.bbox();
    let cell_size = params.cell_size;

    let nx = ((bbox.max_x - bbox.min_x) / cell_size).ceil() as usize;
    let ny = ((bbox.max_y - bbox.min_y) / cell_size).ceil() as usize;

    let mut cut_volume = 0.0;
    let mut fill_volume = 0.0;
    let mut cut_area = 0.0;
    let mut fill_area = 0.0;

    for i in 0..nx {
        for j in 0..ny {
            let x = bbox.min_x + (i as f64 + 0.5) * cell_size;
            let y = bbox.min_y + (j as f64 + 0.5) * cell_size;

            if !boundary.contains_point_2d(&crate::primitives::Point2D::new(x, y)) {
                continue;
            }

            let z_existing = crate::tin::interpolate(existing, x, y).unwrap_or(f64::NAN);
            let z_design = crate::tin::interpolate(design, x, y).unwrap_or(f64::NAN);

            if z_existing.is_nan() || z_design.is_nan() {
                continue;
            }

            let diff = z_design - z_existing;
            let cell_area = cell_size * cell_size;

            if diff > 0.0 {
                fill_volume += diff * cell_area;
                fill_area += cell_area;
            } else {
                cut_volume += diff.abs() * cell_area;
                cut_area += cell_area;
            }
        }
    }

    let net_volume = fill_volume - cut_volume;

    Ok(CutFillResult {
        cut_volume,
        fill_volume,
        net_volume,
        cut_area,
        fill_area,
        total_area: cut_area + fill_area,
        reference_surface: params.reference.clone(),
        boundary: boundary.clone(),
        cell_size: params.cell_size,
        crs: existing.crs.clone(),
    })
}

/// Volume between a TIN and a horizontal datum, inside `boundary` and the TIN.
///
/// `fill_volume` is the material above the datum and `cut_volume` the void below it: the datum is
/// the "existing" surface here. Levelling the ground to the datum would cut `fill_volume`.
pub fn tin_volume_above_datum(
    tin: &crate::tin::EngineeringTIN,
    datum_z: f64,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    params: &VolumeParams,
) -> Result<CutFillResult, VolumeError> {
    let bbox = boundary.bbox();
    let cell_size = params.cell_size;

    let nx = ((bbox.max_x - bbox.min_x) / cell_size).ceil() as usize;
    let ny = ((bbox.max_y - bbox.min_y) / cell_size).ceil() as usize;

    let mut cut_volume = 0.0;
    let mut fill_volume = 0.0;
    let mut cut_area = 0.0;
    let mut fill_area = 0.0;

    for i in 0..nx {
        for j in 0..ny {
            let x = bbox.min_x + (i as f64 + 0.5) * cell_size;
            let y = bbox.min_y + (j as f64 + 0.5) * cell_size;

            if !boundary.contains_point_2d(&crate::primitives::Point2D::new(x, y)) {
                continue;
            }

            let z = crate::tin::interpolate(tin, x, y).unwrap_or(f64::NAN);

            if z.is_nan() {
                continue;
            }

            let diff = z - datum_z;
            let cell_area = cell_size * cell_size;

            if diff > 0.0 {
                fill_volume += diff * cell_area;
                fill_area += cell_area;
            } else {
                cut_volume += diff.abs() * cell_area;
                cut_area += cell_area;
            }
        }
    }

    let net_volume = fill_volume - cut_volume;

    Ok(CutFillResult {
        cut_volume,
        fill_volume,
        net_volume,
        cut_area,
        fill_area,
        total_area: cut_area + fill_area,
        reference_surface: SurfaceReference::Datum(datum_z),
        boundary: boundary.clone(),
        cell_size: params.cell_size,
        crs: tin.crs.clone(),
    })
}

/// Calculate volume between TIN and reference TIN (prism method)
pub fn tin_volume_vs_reference(
    tin: &crate::tin::EngineeringTIN,
    reference: &crate::tin::EngineeringTIN,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    cell_size: f64,
) -> Result<CutFillResult, VolumeError> {
    tin_cut_fill(tin, reference, boundary, &VolumeParams {
        reference: SurfaceReference::Surface(reference.id.to_string()),
        boundary: Some(boundary.clone()),
        cell_size,
        method: VolumeMethod::Grid,
        cut_fill_boundary: None,
    })
}

/// Volume of a polygon prism (base area × height)
pub fn prism_volume(base_area: f64, height: f64) -> f64 {
    base_area * height
}

/// Volume of a pyramid/cone
pub fn pyramid_volume(base_area: f64, height: f64) -> f64 {
    base_area * height / 3.0
}

/// Volume of a truncated pyramid (frustum)
pub fn frustum_volume(area1: f64, area2: f64, height: f64) -> f64 {
    height / 3.0 * (area1 + area2 + (area1 * area2).sqrt())
}

/// Prismoidal formula for volume between two cross-sections
pub fn prismoidal_volume(area1: f64, area2: f64, area_mid: f64, distance: f64) -> f64 {
    distance / 6.0 * (area1 + 4.0 * area_mid + area2)
}

/// Average end area formula
pub fn average_end_area_volume(area1: f64, area2: f64, distance: f64) -> f64 {
    distance * (area1 + area2) / 2.0
}

/// Mass haul diagram from cut/fill sections
pub fn generate_mass_haul(
    sections: &[(f64, f64, f64)], // (station, cut_volume, fill_volume)
    free_haul_distance: f64,
) -> MassHaulDiagram {
    let mut points = Vec::new();
    let mut cumulative = 0.0;

    for (station, cut, fill) in sections {
        cumulative += *fill - *cut;
        points.push(MassHaulPoint {
            station: *station,
            cumulative_volume: cumulative,
            cut_volume: *cut,
            fill_volume: *fill,
            net_volume: *fill - *cut,
        });
    }

    let project_length = sections.last().map(|(s, _, _)| *s).unwrap_or(0.0);

    MassHaulDiagram {
        points,
        free_haul_distance,
        overhaul_distance: 0.0, // Would calculate based on economics
        project_length,
    }
}

/// Earthwork balance report
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EarthworkReport {
    pub total_cut: f64,
    pub total_fill: f64,
    pub net: f64,          // Positive = excess fill, negative = excess cut
    pub shrink_swell_factor: f64, // Typical: 0.85 for cut, 1.15 for fill
    pub adjusted_cut: f64,
    pub adjusted_fill: f64,
    pub adjusted_net: f64,
    pub borrow_needed: f64,  // If net < 0
    pub waste_excess: f64,   // If net > 0
    pub haul_distance_avg: f64,
    pub haul_distance_max: f64,
}

pub fn earthwork_balance(
    cut_fill: &CutFillResult,
    shrink_factor: f64,
    swell_factor: f64,
) -> EarthworkReport {
    let adjusted_cut = cut_fill.cut_volume * shrink_factor;
    let adjusted_fill = cut_fill.fill_volume * swell_factor;
    let adjusted_net = adjusted_fill - adjusted_cut;

    let (borrow_needed, waste_excess) = if adjusted_net < 0.0 {
        (adjusted_net.abs(), 0.0)
    } else {
        (0.0, adjusted_net)
    };

    EarthworkReport {
        total_cut: cut_fill.cut_volume,
        total_fill: cut_fill.fill_volume,
        net: cut_fill.net_volume,
        shrink_swell_factor: (shrink_factor + swell_factor) / 2.0,
        adjusted_cut,
        adjusted_fill,
        adjusted_net,
        borrow_needed,
        waste_excess,
        haul_distance_avg: 0.0, // Would calculate from mass haul
        haul_distance_max: 0.0,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VolumeError {
    #[error("Invalid boundary: {0}")]
    InvalidBoundary(String),
    #[error("Interpolation failed: {0}")]
    InterpolationFailed(String),
    #[error("Invalid reference surface: {0}")]
    InvalidReference(String),
    #[error("Invalid parameters: {0}")]
    InvalidParameters(String),
    #[error("Insufficient data: {0}")]
    InsufficientData(String),
}