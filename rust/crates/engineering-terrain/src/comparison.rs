//! Surface comparison: DTM vs DSM, existing vs design, change detection

use crate::surface::{TerrainModel, EngineeringGrid};
use engineering_geometry::EngineeringGeometry;
use serde::{Deserialize, Serialize};

/// Surface comparison result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceComparison {
    pub comparison_id: crate::primitives::FeatureId,
    pub name: String,
    pub surface_a: SurfaceReference,
    pub surface_b: SurfaceReference,
    pub difference_grid: EngineeringGrid,
    pub statistics: ComparisonStatistics,
    pub change_polygons: Vec<ChangePolygon>,
    pub crs: crate::primitives::CrsRef,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SurfaceReference {
    ModelId(crate::primitives::FeatureId),
    Name(String),
    Grid(EngineeringGrid),
    Tin(crate::tin::EngineeringTIN),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonStatistics {
    pub mean_difference: f64,
    pub median_difference: f64,
    pub std_deviation: f64,
    pub min_difference: f64,
    pub max_difference: f64,
    pub rmse: f64,
    pub mae: f64,
    pub positive_area: f64,
    pub negative_area: f64,
    pub zero_area: f64,
    pub percentile_5: f64,
    pub percentile_95: f64,
    pub within_tolerance_area: f64,
    pub tolerance: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangePolygon {
    pub id: crate::primitives::FeatureId,
    pub polygon: engineering_geometry::geometries::EngineeringPolygon,
    pub change_type: ChangeType,
    pub mean_difference: f64,
    pub max_difference: f64,
    pub area: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeType {
    Cut,        // Negative difference (material removed)
    Fill,       // Positive difference (material added)
    Unchanged,  // Within tolerance
    NoData,     // No data in one or both surfaces
}

/// Compare two TIN surfaces
pub fn compare_tins(
    tin_a: &crate::tin::EngineeringTIN,
    tin_b: &crate::tin::EngineeringTIN,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    tolerance: f64,
    cell_size: f64,
) -> Result<SurfaceComparison, ComparisonError> {
    let bbox_a = tin_a.bbox();
    let bbox_b = tin_b.bbox();
    
    let min_x = bbox_a.min_x.min(bbox_b.min_x);
    let max_x = bbox_a.max_x.max(bbox_b.max_x);
    let min_y = bbox_a.min_y.min(bbox_b.min_y);
    let max_y = bbox_a.max_y.max(bbox_b.max_y);

    // Intersect with boundary
    let boundary_bbox = boundary.bbox();
    let min_x = min_x.max(boundary_bbox.min_x);
    let max_x = max_x.min(boundary_bbox.max_x);
    let min_y = min_y.max(boundary_bbox.min_y);
    let max_y = max_y.min(boundary_bbox.max_y);

    let nx = ((max_x - min_x) / cell_size).ceil() as u32;
    let ny = ((max_y - min_y) / cell_size).ceil() as u32;

    let mut diff_grid = crate::surface::EngineeringGrid::new(
        crate::primitives::Point2D::new(min_x, min_y),
        cell_size, ny, nx,
        tin_a.crs.clone(),
    );

    let mut differences = Vec::new();

    for i in 0..nx {
        for j in 0..ny {
            let x = min_x + (i as f64 + 0.5) * cell_size;
            let y = min_y + (j as f64 + 0.5) * cell_size;

            if !boundary.contains_point_2d(&crate::primitives::Point2D::new(x, y)) {
                diff_grid.set(j, i, f32::NAN);
                continue;
            }

            let z_a = crate::tin::interpolate(tin_a, x, y).unwrap_or(f64::NAN);
            let z_b = crate::tin::interpolate(tin_b, x, y).unwrap_or(f64::NAN);

            if z_a.is_nan() || z_b.is_nan() {
                diff_grid.set(j, i, f32::NAN);
                continue;
            }

            let diff = z_b - z_a;
            diff_grid.set(j, i, diff as f32);
            differences.push(diff);
        }
    }

    // Compute statistics
    let stats = compute_statistics(&differences, tolerance, cell_size);

    // Extract change polygons
    let change_polygons = extract_change_polygons(&diff_grid, tolerance);

    Ok(SurfaceComparison {
        comparison_id: crate::primitives::FeatureId::new(),
        name: format!("Comparison: {} vs {}", tin_a.id, tin_b.id),
        surface_a: crate::comparison::SurfaceReference::ModelId(tin_a.id),
        surface_b: crate::comparison::SurfaceReference::ModelId(tin_b.id),
        difference_grid: diff_grid,
        statistics: stats,
        change_polygons,
        crs: tin_a.crs.clone(),
    })
}

/// Compare two grid surfaces
pub fn compare_grids(
    grid_a: &crate::surface::EngineeringGrid,
    grid_b: &crate::surface::EngineeringGrid,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    tolerance: f64,
) -> Result<SurfaceComparison, ComparisonError> {
    if grid_a.cell_size != grid_b.cell_size || grid_a.origin != grid_b.origin || (grid_a.rows, grid_a.cols) != (grid_b.rows, grid_b.cols) {
        return Err(ComparisonError::GridMismatch);
    }

    let mut diff_grid = crate::surface::EngineeringGrid::new(
        grid_a.origin, grid_a.cell_size, grid_a.rows, grid_a.cols,
        grid_a.crs.clone(),
    );

    let mut differences = Vec::new();

    for row in 0..grid_a.rows {
        for col in 0..grid_a.cols {
            let v_a = grid_a.get(row, col);
            let v_b = grid_b.get(row, col);

            if v_a.is_none() || v_b.is_none() {
                diff_grid.set(row, col, f32::NAN);
                continue;
            }

            let x = grid_a.grid_to_world(row, col).x;
            let y = grid_a.grid_to_world(row, col).y;

            if !boundary.contains_point_2d(&crate::primitives::Point2D::new(x, y)) {
                diff_grid.set(row, col, f32::NAN);
                continue;
            }

            let diff = v_b.unwrap() as f64 - v_a.unwrap() as f64;
            diff_grid.set(row, col, diff as f32);
            differences.push(diff);
        }
    }

    let stats = compute_statistics(&differences, tolerance, grid_a.cell_size);
    let change_polygons = extract_change_polygons(&diff_grid, tolerance);

    Ok(SurfaceComparison {
        comparison_id: crate::primitives::FeatureId::new(),
        name: "Grid Comparison".to_string(),
        surface_a: crate::comparison::SurfaceReference::Grid(grid_a.clone()),
        surface_b: crate::comparison::SurfaceReference::Grid(grid_b.clone()),
        difference_grid: diff_grid,
        statistics: stats,
        change_polygons,
        crs: grid_a.crs.clone(),
    })
}

/// Compare TIN with grid
pub fn compare_tin_grid(
    tin: &crate::tin::EngineeringTIN,
    grid: &crate::surface::EngineeringGrid,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    tolerance: f64,
) -> Result<SurfaceComparison, ComparisonError> {
    let mut diff_grid = crate::surface::EngineeringGrid::new(
        grid.origin, grid.cell_size, grid.rows, grid.cols,
        grid.crs.clone(),
    );

    let mut differences = Vec::new();

    for row in 0..grid.rows {
        for col in 0..grid.cols {
            let v_grid = grid.get(row, col);
            if v_grid.is_none() {
                continue;
            }

            let x = grid.grid_to_world(row, col).x;
            let y = grid.grid_to_world(row, col).y;

            if !boundary.contains_point_2d(&crate::primitives::Point2D::new(x, y)) {
                continue;
            }

            let z_tin = crate::tin::interpolate(tin, x, y).unwrap_or(f64::NAN);
            if z_tin.is_nan() {
                continue;
            }

            let v_grid = v_grid.unwrap() as f64;
            let diff = v_grid - z_tin; // b - a, like the other comparisons
            diff_grid.set(row, col, diff as f32);
            differences.push(diff);
        }
    }

    let stats = compute_statistics(&differences, tolerance, grid.cell_size);
    let change_polygons = extract_change_polygons(&diff_grid, tolerance);

    Ok(SurfaceComparison {
        comparison_id: crate::primitives::FeatureId::new(),
        name: "TIN vs Grid Comparison".to_string(),
        surface_a: crate::comparison::SurfaceReference::Tin(tin.clone()),
        surface_b: crate::comparison::SurfaceReference::Grid(grid.clone()),
        difference_grid: diff_grid,
        statistics: stats,
        change_polygons,
        crs: tin.crs.clone(),
    })
}

fn compute_statistics(differences: &[f64], tolerance: f64, cell_size: f64) -> ComparisonStatistics {
    if differences.is_empty() {
        return ComparisonStatistics {
            mean_difference: 0.0,
            median_difference: 0.0,
            std_deviation: 0.0,
            min_difference: 0.0,
            max_difference: 0.0,
            rmse: 0.0,
            mae: 0.0,
            positive_area: 0.0,
            negative_area: 0.0,
            zero_area: 0.0,
            percentile_5: 0.0,
            percentile_95: 0.0,
            within_tolerance_area: 0.0,
            tolerance,
        };
    }

    let mut sorted = differences.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let n = differences.len() as f64;
    let mean = differences.iter().sum::<f64>() / n;
    let median = sorted[n as usize / 2];
    let min = sorted[0];
    let max = sorted[sorted.len() - 1];

    let variance = differences.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / n;
    let std_dev = variance.sqrt();

    let rmse = (differences.iter().map(|d| d * d).sum::<f64>() / n).sqrt();
    let mae = differences.iter().map(|d| d.abs()).sum::<f64>() / n;

    let positive = differences.iter().filter(|&&d| d > tolerance).count() as f64;
    let negative = differences.iter().filter(|&&d| d < -tolerance).count() as f64;
    let zero = differences.iter().filter(|&&d| d.abs() <= tolerance).count() as f64;

    let positive_area = positive * cell_size * cell_size;
    let negative_area = negative * cell_size * cell_size;
    let zero_area = zero * cell_size * cell_size;

    let p5_idx = (n * 0.05) as usize;
    let p95_idx = (n * 0.95) as usize;

    ComparisonStatistics {
        mean_difference: mean,
        median_difference: median,
        std_deviation: std_dev,
        min_difference: min,
        max_difference: max,
        rmse,
        mae,
        positive_area,
        negative_area,
        zero_area,
        percentile_5: sorted[p5_idx],
        percentile_95: sorted[p95_idx],
        within_tolerance_area: zero_area,
        tolerance,
    }
}

/// Regions of edge-connected cells that all changed by more than the tolerance in the same
/// direction, outlined along the cell edges (holes included).
fn extract_change_polygons(grid: &crate::surface::EngineeringGrid, tolerance: f64) -> Vec<ChangePolygon> {
    let (rows, cols) = (grid.rows as i64, grid.cols as i64);
    let sign = |r: i64, c: i64| -> i8 {
        if r < 0 || c < 0 || r >= rows || c >= cols {
            return 0;
        }
        match grid.get(r as u32, c as u32) {
            Some(v) if v as f64 > tolerance => 1,
            Some(v) if (v as f64) < -tolerance => -1,
            _ => 0,
        }
    };
    let mut seen = vec![false; (rows * cols) as usize];
    let mut out = Vec::new();
    for start in 0..rows * cols {
        let (r0, c0) = (start / cols, start % cols);
        let s = sign(r0, c0);
        if s == 0 || std::mem::replace(&mut seen[start as usize], true) {
            continue;
        }
        let (mut stack, mut cells) = (vec![(r0, c0)], std::collections::BTreeSet::new());
        while let Some((r, c)) = stack.pop() {
            cells.insert((r, c));
            for (nr, nc) in [(r + 1, c), (r - 1, c), (r, c + 1), (r, c - 1)] {
                if sign(nr, nc) == s && !std::mem::replace(&mut seen[(nr * cols + nc) as usize], true) {
                    stack.push((nr, nc));
                }
            }
        }
        let (mut sum, mut extreme) = (0.0, 0.0f64);
        for &(r, c) in &cells {
            let d = grid.get(r as u32, c as u32).unwrap() as f64;
            sum += d;
            if d.abs() > extreme.abs() {
                extreme = d;
            }
        }
        let mut rings = outline(&cells);
        // the one counter-clockwise ring is the exterior
        let ext = rings.iter().position(|r| ring_area2(r) > 0).expect("a region has an exterior");
        let exterior = rings.swap_remove(ext);
        let world = |ring: Vec<(i64, i64)>| -> Vec<crate::primitives::Point2D> {
            ring.into_iter().map(|(x, y)| crate::primitives::Point2D::new(grid.origin.x + x as f64 * grid.cell_size, grid.origin.y + y as f64 * grid.cell_size)).collect()
        };
        let cell_area = grid.cell_size * grid.cell_size;
        out.push(ChangePolygon {
            id: crate::primitives::FeatureId::new(),
            polygon: engineering_geometry::geometries::EngineeringPolygon::from_exterior(world(exterior)).with_holes(rings.into_iter().map(world).collect()).with_crs(grid.crs.clone()),
            change_type: if s > 0 { ChangeType::Fill } else { ChangeType::Cut },
            mean_difference: sum / cells.len() as f64,
            max_difference: extreme,
            area: cells.len() as f64 * cell_area,
            volume: sum.abs() * cell_area,
        });
    }
    out
}

/// Twice the signed area of a closed ring, in cells.
fn ring_area2(ring: &[(i64, i64)]) -> i64 {
    ring.windows(2).map(|w| w[0].0 * w[1].1 - w[1].0 * w[0].1).sum()
}

/// Closed rings of grid corners (x, y) around a set of (row, col) cells: exterior
/// counter-clockwise, holes clockwise, corners only.
fn outline(cells: &std::collections::BTreeSet<(i64, i64)>) -> Vec<Vec<(i64, i64)>> {
    // cell edges with the cell on their left, where the neighbour is not in the set
    let mut next: std::collections::BTreeMap<(i64, i64), Vec<(i64, i64)>> = Default::default();
    for &(r, c) in cells {
        for (outside, from, to) in [
            ((r - 1, c), (c, r), (c + 1, r)),
            ((r, c + 1), (c + 1, r), (c + 1, r + 1)),
            ((r + 1, c), (c + 1, r + 1), (c, r + 1)),
            ((r, c - 1), (c, r + 1), (c, r)),
        ] {
            if !cells.contains(&outside) {
                next.entry(from).or_default().push(to);
            }
        }
    }
    let mut rings = Vec::new();
    while let Some((&start, _)) = next.iter().next() {
        let mut ring = vec![start];
        let (mut at, mut dir) = (start, (0, 0));
        loop {
            let ends = next.get_mut(&at).expect("edges form closed rings");
            // where two cells touch at a corner, turn left to stay on the same cell
            let k = (0..ends.len()).max_by_key(|&k| dir.0 * (ends[k].1 - at.1) - dir.1 * (ends[k].0 - at.0)).unwrap();
            let to = ends.swap_remove(k);
            if ends.is_empty() {
                next.remove(&at);
            }
            let d = (to.0 - at.0, to.1 - at.1);
            if d == dir {
                ring.pop();
            }
            ring.push(to);
            (at, dir) = (to, d);
            if at == start {
                break;
            }
        }
        rings.push(ring);
    }
    rings
}

/// DTM vs DSM comparison (vegetation/structure height)
pub fn dtm_dsm_comparison(
    dtm: &TerrainModel,
    dsm: &TerrainModel,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    tolerance: f64,
    _cell_size: f64,
) -> Result<SurfaceComparison, ComparisonError> {
    // Both should have grids for efficient comparison
    let grid_a = dtm.grid.as_ref().ok_or(ComparisonError::NoGrid)?;
    let grid_b = dsm.grid.as_ref().ok_or(ComparisonError::NoGrid)?;

    compare_grids(grid_a, grid_b, boundary, tolerance)
}

/// Existing vs Design comparison
pub fn existing_vs_design(
    existing: &TerrainModel,
    design: &TerrainModel,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    tolerance: f64,
    cell_size: f64,
) -> Result<SurfaceComparison, ComparisonError> {
    if let (Some(grid_a), Some(grid_b)) = (&existing.grid, &design.grid) {
        compare_grids(grid_a, grid_b, boundary, tolerance)
    } else if let (Some(tin_a), Some(tin_b)) = (&existing.tin, &design.tin) {
        compare_tins(tin_a, tin_b, boundary, tolerance, cell_size)
    } else {
        Err(ComparisonError::IncompatibleSurfaces)
    }
}

/// Change detection over time
pub fn change_detection(
    surface_t1: &TerrainModel,
    surface_t2: &TerrainModel,
    boundary: &engineering_geometry::geometries::EngineeringPolygon,
    tolerance: f64,
    cell_size: f64,
) -> Result<SurfaceComparison, ComparisonError> {
    // Similar to existing vs design but with time metadata
    existing_vs_design(surface_t1, surface_t2, boundary, tolerance, cell_size)
}

#[derive(Debug, thiserror::Error)]
pub enum ComparisonError {
    #[error("No grid available for surface")]
    NoGrid,
    #[error("Grid mismatch: different origin, cell size, or dimensions")]
    GridMismatch,
    #[error("Incompatible surface types for comparison")]
    IncompatibleSurfaces,
    #[error("Interpolation failed: {0}")]
    InterpolationFailed(String),
    #[error("Invalid boundary: {0}")]
    InvalidBoundary(String),
    #[error("Invalid tolerance: {0}")]
    InvalidTolerance(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::{CrsRef, Point2D};
    use engineering_geometry::geometries::EngineeringPolygon;

    fn grid(rows: &[&[f32]]) -> EngineeringGrid {
        let mut g = EngineeringGrid::new(Point2D::new(100.0, 200.0), 2.0, rows.len() as u32, rows[0].len() as u32, CrsRef::wgs84());
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                g.set(r as u32, c as u32, *v);
            }
        }
        g
    }

    #[test]
    fn change_regions_have_their_area_volume_and_holes() {
        // a ring of +1 m around an unchanged cell, and one separate cell of -0.5 m
        let b = grid(&[&[1.0, 1.0, 1.0, 0.0, -0.5], &[1.0, 0.02, 1.0, 0.0, 0.0], &[1.0, 1.0, 3.0, 0.0, 0.0]]);
        let a = grid(&[&[0.0; 5][..]; 3]);
        let all = EngineeringPolygon::from_exterior([(99.0, 199.0), (200.0, 199.0), (200.0, 300.0), (99.0, 300.0), (99.0, 199.0)].map(|(x, y)| Point2D::new(x, y)).to_vec());
        let r = compare_grids(&a, &b, &all, 0.05).unwrap();
        assert_eq!(r.change_polygons.len(), 2);
        let fill = r.change_polygons.iter().find(|p| p.change_type == ChangeType::Fill).unwrap();
        assert_eq!((fill.area, fill.volume, fill.max_difference), (32.0, 40.0, 3.0));
        assert_eq!((fill.polygon.exterior.len(), fill.polygon.holes.len(), fill.polygon.holes[0].len()), (5, 1, 5));
        assert!(!fill.polygon.contains_point_2d(&Point2D::new(103.0, 203.0)) && fill.polygon.contains_point_2d(&Point2D::new(101.0, 201.0)));
        let cut = r.change_polygons.iter().find(|p| p.change_type == ChangeType::Cut).unwrap();
        assert_eq!((cut.area, cut.volume), (4.0, 2.0));
        assert_eq!((r.statistics.positive_area, r.statistics.negative_area, r.statistics.zero_area), (32.0, 4.0, 24.0));
        // the tolerance asked for is the one used
        assert_eq!(compare_grids(&a, &b, &all, 2.0).unwrap().change_polygons.len(), 1);
    }

    #[test]
    fn bilinear_is_exact_on_a_ramp() {
        let g = grid(&[&[0.0, 2.0, 4.0], &[10.0, 12.0, 14.0]]);
        // centres at x 101, 103, 105 and y 201, 203
        assert_eq!(g.interpolate(101.0, 201.0), Some(0.0));
        assert_eq!(g.interpolate(102.5, 202.0), Some(6.5));
        assert_eq!(g.interpolate(107.0, 201.0), None);
    }
}
