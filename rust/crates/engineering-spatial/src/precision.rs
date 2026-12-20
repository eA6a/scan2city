//! Precision and tolerance policies for engineering spatial operations

/// Standard tolerances for engineering spatial operations
pub mod tolerance {
    /// Planar geometry (projected CRS): 1 nanometre
    pub const PLANAR: f64 = 1e-9;

    /// Geographic (lat/lon): ~0.1 nanometre at equator
    pub const GEOGRAPHIC: f64 = 1e-12;

    /// Elevation/vertical: 1 micrometre
    pub const VERTICAL: f64 = 1e-6;

    /// Coordinate transformation (PROJ default)
    pub const TRANSFORM: f64 = 1e-9;

    /// Grid convergence: 1 microarcsecond
    pub const GRID_CONVERGENCE: f64 = 1e-12;

    /// Scale factor: 1 ppm
    pub const SCALE_FACTOR: f64 = 1e-6;

    /// Geoid interpolation: 1 micrometre
    pub const GEOID_INTERP: f64 = 1e-6;

    /// Site calibration: 1 micrometre base
    pub const CALIBRATION: f64 = 1e-6;

    /// Mesh/rendering quantization: tile-dependent
    pub fn mesh_quantum(tile_size_m: f64) -> f64 {
        tile_size_m / 65535.0
    }

    /// Survey observation: 1 millimetre
    pub const SURVEY_OBS: f64 = 1e-3;

    /// GNSS baseline: 5 millimetres + 1 ppm
    pub fn gnss_baseline(distance_m: f64) -> f64 {
        0.005 + distance_m * 1e-6
    }

    /// Total station distance: 2 mm + 2 ppm
    pub fn total_station_distance(distance_m: f64) -> f64 {
        0.002 + distance_m * 2e-6
    }

    /// Leveling: 1 mm * sqrt(km)
    pub fn leveling(distance_km: f64) -> f64 {
        0.001 * distance_km.sqrt()
    }

    /// Point equality (for snapping, vertex merging)
    pub fn vertex_snap(tolerance: f64) -> f64 {
        tolerance.max(PLANAR)
    }

    /// Angle comparison (radians)
    pub const ANGLE: f64 = 1e-12;

    /// Area/Volume computation
    pub const AREA: f64 = 1e-6;
    pub const VOLUME: f64 = 1e-6;
}

/// Robust predicates for spatial operations
pub mod predicates {
    use super::tolerance::*;

    /// Orientation test for 2D points (CCW = positive)
    pub fn orient2d(a: &crate::primitives::Point2D, b: &crate::primitives::Point2D, c: &crate::primitives::Point2D) -> f64 {
        (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
    }

    /// Orientation test for 3D points (projected to XY)
    pub fn orient2d_3d(a: &crate::primitives::Point3D, b: &crate::primitives::Point3D, c: &crate::primitives::Point3D) -> f64 {
        (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
    }

    /// Check if point is CCW relative to directed edge
    pub fn is_ccw(a: &crate::primitives::Point2D, b: &crate::primitives::Point2D, c: &crate::primitives::Point2D) -> bool {
        orient2d(a, b, c) > PLANAR
    }

    /// In-circle test for Delaunay triangulation
    pub fn in_circle(a: &crate::primitives::Point2D, b: &crate::primitives::Point2D, c: &crate::primitives::Point2D, d: &crate::primitives::Point2D) -> f64 {
        let adx = a.x - d.x;
        let ady = a.y - d.y;
        let bdx = b.x - d.x;
        let bdy = b.y - d.y;
        let cdx = c.x - d.x;
        let cdy = c.y - d.y;

        let abdet = adx * bdy - bdx * ady;
        let bcdet = bdx * cdy - cdx * bdy;
        let cadet = cdx * ady - adx * cdy;

        let alift = adx * adx + ady * ady;
        let blift = bdx * bdx + bdy * bdy;
        let clift = cdx * cdx + cdy * cdy;

        alift * bcdet + blift * cadet + clift * abdet
    }

    /// Check if point d is inside circumcircle of triangle abc (CCW)
    pub fn is_in_circle(a: &crate::primitives::Point2D, b: &crate::primitives::Point2D, c: &crate::primitives::Point2D, d: &crate::primitives::Point2D) -> bool {
        in_circle(a, b, c, d) > PLANAR
    }
}

/// Coordinate quantization utilities
pub mod quantization {
    use crate::primitives::{Point2D, Point3D};

    /// Quantize f64 to i64 with given precision
    pub fn quantize_coord(value: f64, precision: f64) -> i64 {
        (value / precision).round() as i64
    }

    /// Dequantize i64 back to f64
    pub fn dequantize_coord(value: i64, precision: f64) -> f64 {
        value as f64 * precision
    }

    /// Quantize Point2D
    pub fn quantize_point2d(pt: &Point2D, precision: f64) -> (i64, i64) {
        (quantize_coord(pt.x, precision), quantize_coord(pt.y, precision))
    }

    /// Dequantize Point2D
    pub fn dequantize_point2d(x: i64, y: i64, precision: f64) -> Point2D {
        Point2D::new(dequantize_coord(x, precision), dequantize_coord(y, precision))
    }

    /// Quantize Point3D
    pub fn quantize_point3d(pt: &Point3D, precision: f64) -> (i64, i64, i64) {
        (quantize_coord(pt.x, precision), quantize_coord(pt.y, precision), quantize_coord(pt.z, precision))
    }

    /// Dequantize Point3D
    pub fn dequantize_point3d(x: i64, y: i64, z: i64, precision: f64) -> Point3D {
        Point3D::new(dequantize_coord(x, precision), dequantize_coord(y, precision), dequantize_coord(z, precision))
    }
}

/// Numerical utilities
pub mod numeric {
    /// Compare two f64 values with relative and absolute tolerance
    pub fn approx_eq(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
        let diff = (a - b).abs();
        if diff <= abs_tol {
            return true;
        }
        let max_abs = a.abs().max(b.abs());
        diff <= rel_tol * max_abs
    }

    /// Clamp value to range
    pub fn clamp(value: f64, min: f64, max: f64) -> f64 {
        value.max(min).min(max)
    }

    /// Linear interpolation
    pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
        a + (b - a) * t
    }

    /// Bilinear interpolation
    pub fn bilerp(q11: f64, q12: f64, q21: f64, q22: f64, x: f64, y: f64) -> f64 {
        lerp(lerp(q11, q21, x), lerp(q12, q22, x), y)
    }

    /// Check if value is NaN or infinite
    pub fn is_valid_f64(value: f64) -> bool {
        value.is_finite()
    }
}