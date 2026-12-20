//! COGO (Coordinate Geometry) computations

use crate::primitives::*;
use engineering_geometry::primitives::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// COGO computation engine
pub struct CogoEngine;

impl CogoEngine {
    /// Inverse: compute bearing and distance between two points
    pub fn inverse(from: &CogoPoint, to: &CogoPoint) -> Result<InverseResult, CogoError> {
        let dn = to.northing - from.northing;
        let de = to.easting - from.easting;
        let distance = (dn * dn + de * de).sqrt();

        let bearing = if distance < 1e-12 {
            0.0
        } else {
            let b = de.atan2(dn);
            if b < 0.0 { b + 2.0 * std::f64::consts::PI } else { b }
        };

        Ok(InverseResult {
            bearing,
            distance,
            delta_northing: dn,
            delta_easting: de,
            delta_elevation: to.elevation.zip(from.elevation).map(|(a, b)| a - b),
        })
    }

    /// Forward: compute new point from bearing and distance
    pub fn forward(from: &CogoPoint, bearing: f64, distance: f64) -> CogoPoint {
        let northing = from.northing + distance * bearing.cos();
        let easting = from.easting + distance * bearing.sin();
        CogoPoint {
            id: FeatureId::new(),
            northing,
            easting,
            elevation: from.elevation,
            description: "COGO Forward".to_string(),
        }
    }

    /// Intersection: bearing-bearing
    pub fn intersection_bb(
        p1: &CogoPoint, bearing1: f64,
        p2: &CogoPoint, bearing2: f64,
    ) -> Result<CogoPoint, CogoError> {
        let dn = p2.northing - p1.northing;
        let de = p2.easting - p1.easting;

        let sin1 = bearing1.sin();
        let cos1 = bearing1.cos();
        let sin2 = bearing2.sin();
        let cos2 = bearing2.cos();

        let det = sin1 * cos2 - cos1 * sin2;
        if det.abs() < 1e-12 {
            return Err(CogoError::ParallelLines);
        }

        let t1 = (dn * cos2 - de * sin2) / det;
        let northing = p1.northing + t1 * cos1;
        let easting = p1.easting + t1 * sin1;

        Ok(CogoPoint {
            id: FeatureId::new(),
            northing,
            easting,
            elevation: None,
            description: "BB Intersection".to_string(),
        })
    }

    /// Intersection: bearing-distance
    pub fn intersection_bd(
        p1: &CogoPoint, bearing: f64,
        p2: &CogoPoint, distance: f64,
    ) -> Result<Vec<CogoPoint>, CogoError> {
        // Line from p1 at bearing, circle at p2 with radius
        let dx = p2.easting - p1.easting;
        let dy = p2.northing - p1.northing;

        let cos_b = bearing.cos();
        let sin_b = bearing.sin();

        // Project center onto line
        let t = dx * sin_b + dy * cos_b;
        let perp_dist_sq = dx * dx + dy * dy - t * t;

        if perp_dist_sq > distance * distance + 1e-12 {
            return Err(CogoError::NoIntersection);
        }

        let offset = (distance * distance - perp_dist_sq.max(0.0)).sqrt();
        let t1 = t + offset;
        let t2 = t - offset;

        let mut results = vec![];
        for &t_val in &[t1, t2] {
            results.push(CogoPoint {
                id: FeatureId::new(),
                northing: p1.northing + t_val * cos_b,
                easting: p1.easting + t_val * sin_b,
                elevation: None,
                description: "BD Intersection".to_string(),
            });
        }

        if (t1 - t2).abs() < 1e-9 {
            results.truncate(1);
        }

        Ok(results)
    }

    /// Intersection: distance-distance
    pub fn intersection_dd(
        p1: &CogoPoint, dist1: f64,
        p2: &CogoPoint, dist2: f64,
    ) -> Result<Vec<CogoPoint>, CogoError> {
        let dx = p2.easting - p1.easting;
        let dy = p2.northing - p1.northing;
        let d = (dx * dx + dy * dy).sqrt();

        if d > dist1 + dist2 + 1e-12 || d < (dist1 - dist2).abs() - 1e-12 {
            return Err(CogoError::NoIntersection);
        }

        let a = (dist1 * dist1 - dist2 * dist2 + d * d) / (2.0 * d);
        let h_sq = dist1 * dist1 - a * a;
        if h_sq < -1e-12 {
            return Err(CogoError::NoIntersection);
        }
        let h = h_sq.max(0.0).sqrt();

        let x2 = p1.easting + a * dx / d;
        let y2 = p1.northing + a * dy / d;

        let rx = -dy * (h / d);
        let ry = dx * (h / d);

        let mut results = vec![
            CogoPoint {
                id: FeatureId::new(),
                northing: y2 + ry,
                easting: x2 + rx,
                elevation: None,
                description: "DD Intersection 1".to_string(),
            },
            CogoPoint {
                id: FeatureId::new(),
                northing: y2 - ry,
                easting: x2 - rx,
                elevation: None,
                description: "DD Intersection 2".to_string(),
            },
        ];

        if h < 1e-9 {
            results.truncate(1);
        }

        Ok(results)
    }

    /// Offset point from line
    pub fn offset_point(
        point: &CogoPoint,
        line_start: &CogoPoint,
        line_end: &CogoPoint,
        offset: f64, // positive = right
    ) -> Result<CogoPoint, CogoError> {
        let dx = line_end.easting - line_start.easting;
        let dy = line_end.northing - line_start.northing;
        let len = (dx * dx + dy * dy).sqrt();

        if len < 1e-12 {
            return Err(CogoError::DegenerateLine);
        }

        // Project point onto line
        let px = point.easting - line_start.easting;
        let py = point.northing - line_start.northing;
        let t = (px * dx + py * dy) / (len * len);

        // Closest point on line
        let proj_x = line_start.easting + t * dx;
        let proj_y = line_start.northing + t * dy;

        // Perpendicular vector
        let perp_x = -dy / len;
        let perp_y = dx / len;

        // Offset point
        Ok(CogoPoint {
            id: FeatureId::new(),
            northing: proj_y + offset * perp_y,
            easting: proj_x + offset * perp_x,
            elevation: point.elevation,
            description: "Offset Point".to_string(),
        })
    }

    /// Compute curve parameters (arc definition)
    pub fn curve_arc_definition(
        radius: f64,
        delta: f64, // central angle in radians
    ) -> CurveParameters {
        let length = radius * delta.abs();
        let chord = 2.0 * radius * (delta.abs() / 2.0).sin();
        let mid_ordinate = radius * (1.0 - (delta.abs() / 2.0).cos());
        let external = radius * (1.0 / (delta.abs() / 2.0).cos() - 1.0);

        CurveParameters {
            radius,
            delta,
            length,
            chord,
            mid_ordinate,
            external,
            tangent: radius * (delta.abs() / 2.0).tan(),
        }
    }

    /// Compute curve parameters (chord definition)
    pub fn curve_chord_definition(
        chord: f64,
        delta: f64,
    ) -> CurveParameters {
        let radius = chord / (2.0 * (delta.abs() / 2.0).sin());
        Self::curve_arc_definition(radius, delta)
    }

    /// Spiral (clothoid) parameters
    pub fn spiral_parameters(length: f64, radius: f64) -> SpiralParameters {
        let a = (length * radius).sqrt(); // clothoid parameter
        let theta_s = length / (2.0 * radius); // spiral angle
        let x = length * (1.0 - theta_s * theta_s / 10.0 + theta_s.powi(4) / 216.0);
        let y = length * (theta_s / 3.0 - theta_s.powi(3) / 42.0 + theta_s.powi(5) / 1320.0);

        SpiralParameters {
            length,
            radius,
            a,
            theta_s,
            x,
            y,
            k: 1.0 / radius,
        }
    }

    /// Area by coordinates (shoelace formula)
    pub fn area_by_coordinates(points: &[CogoPoint]) -> f64 {
        if points.len() < 3 {
            return 0.0;
        }
        let mut sum = 0.0;
        for i in 0..points.len() {
            let j = (i + 1) % points.len();
            sum += points[i].northing * points[j].easting - points[j].northing * points[i].easting;
        }
        sum.abs() * 0.5
    }

    /// Traverse closure area
    pub fn traverse_area(points: &[CogoPoint]) -> Result<f64, CogoError> {
        if points.len() < 4 {
            return Err(CogoError::InsufficientPoints(points.len()));
        }
        // Check closure
        let first = &points[0];
        let last = points.last().unwrap();
        let closure = ((first.northing - last.northing).powi(2) + (first.easting - last.easting).powi(2)).sqrt();
        if closure > 1e-6 {
            return Err(CogoError::TraverseNotClosed(closure));
        }
        Ok(Self::area_by_coordinates(points))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InverseResult {
    pub bearing: f64,        // radians
    pub distance: f64,       // meters
    pub delta_northing: f64,
    pub delta_easting: f64,
    pub delta_elevation: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveParameters {
    pub radius: f64,
    pub delta: f64,         // radians
    pub length: f64,        // arc length
    pub chord: f64,
    pub mid_ordinate: f64,
    pub external: f64,
    pub tangent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpiralParameters {
    pub length: f64,
    pub radius: f64,
    pub a: f64,             // clothoid parameter
    pub theta_s: f64,       // spiral angle
    pub x: f64,             // tangent offset
    pub y: f64,             // tangent distance
    pub k: f64,             // curvature rate
}

#[derive(Debug, Error)]
pub enum CogoError {
    #[error("Parallel lines - no intersection")]
    ParallelLines,
    #[error("No intersection found")]
    NoIntersection,
    #[error("Degenerate line")]
    DegenerateLine,
    #[error("Insufficient points (need at least {0})")]
    InsufficientPoints(usize),
    #[error("Traverse not closed: misclosure = {0:.6}m")]
    TraverseNotClosed(f64),
    #[error("Invalid curve parameters: {0}")]
    InvalidCurve(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inverse() {
        let p1 = CogoPoint { id: FeatureId::new(), northing: 1000.0, easting: 1000.0, elevation: Some(100.0), description: "".to_string() };
        let p2 = CogoPoint { id: FeatureId::new(), northing: 1100.0, easting: 1100.0, elevation: Some(110.0), description: "".to_string() };

        let result = CogoEngine::inverse(&p1, &p2).unwrap();
        assert!((result.distance - 141.421356).abs() < 0.001);
        assert!((result.bearing - std::f64::consts::FRAC_PI_4).abs() < 0.001);
    }

    #[test]
    fn test_forward() {
        let p1 = CogoPoint { id: FeatureId::new(), northing: 1000.0, easting: 1000.0, elevation: Some(100.0), description: "".to_string() };
        let p2 = CogoEngine::forward(&p1, std::f64::consts::FRAC_PI_4, 141.421356);
        assert!((p2.northing - 1100.0).abs() < 0.01);
        assert!((p2.easting - 1100.0).abs() < 0.01);
    }

    #[test]
    fn test_intersection_bb() {
        let p1 = CogoPoint { id: FeatureId::new(), northing: 0.0, easting: 0.0, elevation: None, description: "".to_string() };
        let p2 = CogoPoint { id: FeatureId::new(), northing: 100.0, easting: 0.0, elevation: None, description: "".to_string() };
        let result = CogoEngine::intersection_bb(&p1, 0.0, &p2, std::f64::consts::FRAC_PI_2).unwrap();
        assert!((result.northing - 0.0).abs() < 0.001);
        assert!((result.easting - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_curve_arc() {
        let curve = CogoEngine::curve_arc_definition(100.0, std::f64::consts::PI / 2.0); // 90°
        assert!((curve.length - 157.0796).abs() < 0.01);
        assert!((curve.chord - 141.421).abs() < 0.01);
        assert!((curve.tangent - 100.0).abs() < 0.01);
    }
}