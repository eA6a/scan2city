//! Geometry validation operations

use super::*;
use crate::primitives::*;
use crate::geometries::*;
use crate::precision::tolerance;

/// Validation operation
pub struct ValidateOp;

impl ValidateOp {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ValidateOp {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryOperation<Box<dyn EngineeringGeometry>, ValidationResult> for ValidateOp {
    fn name(&self) -> &'static str {
        "validate"
    }

    fn version(&self) -> &'static str {
        "0.1.0"
    }

    fn input_requirements(&self) -> OperationRequirements {
        OperationRequirements {
            allowed_input_types: vec![
                GeometryType::Point,
                GeometryType::LineString,
                GeometryType::Polygon,
                GeometryType::MultiPolygon,
                GeometryType::TIN,
                GeometryType::Solid,
            ],
            required_crs: None,
            required_quality: None,
            required_dimension: None,
        }
    }

    fn output_type(&self) -> GeometryType {
        GeometryType::Point // Returns ValidationResult
    }

    fn tolerance(&self) -> f64 {
        tolerance::PLANAR
    }

    fn execute(&self, input: Box<dyn EngineeringGeometry>, params: OperationParams) -> Result<ValidationResult, GeometryError> {
        let _tolerance = params.tolerance;

        // Use the geometry's built-in validate method
        let mut result = input.validate();

        // Add additional checks based on tolerance
        result.add_check(ValidationCheck::CoordinateFiniteness);

        Ok(result)
    }

    fn provenance(&self, _input: &Box<dyn EngineeringGeometry>, _params: &OperationParams) -> Provenance {
        Provenance::generated("validate", self.version())
    }
}

/// Self-intersection detection for LineString
pub fn detect_self_intersections_line(line: &EngineeringLineString, tolerance: f64) -> Vec<Point2D> {
    let coords: Vec<Point2D> = line.coords.iter().filter_map(|p| p.as_2d()).collect();
    let mut intersections = Vec::new();

    for i in 1..coords.len() {
        for j in (i + 1)..coords.len() {
            // Skip adjacent segments
            if j == i + 1 {
                continue;
            }
            // Skip first and last segment if closed
            if i == 1 && j == coords.len() - 1 && coords.first() == coords.last() {
                continue;
            }

            if let Some(pt) = super::intersection::segment_intersection(
                &coords[i - 1], &coords[i],
                &coords[j - 1], &coords[j]
            ) {
                intersections.push(pt);
            }
        }
    }

    // Deduplicate
    intersections.dedup_by(|a, b| a.distance_to(b) < tolerance);
    intersections
}

/// Self-intersection detection for Polygon
pub fn detect_self_intersections_polygon(poly: &EngineeringPolygon, tolerance: f64) -> Vec<Point2D> {
    let mut intersections = Vec::new();

    // Check exterior self-intersections
    intersections.extend(detect_self_intersections_ring(&poly.exterior, tolerance));

    // Check hole self-intersections
    for hole in &poly.holes {
        intersections.extend(detect_self_intersections_ring(hole, tolerance));
    }

    // Check exterior-hole intersections
    for hole in &poly.holes {
        for i in 1..poly.exterior.len() {
            for j in 1..hole.len() {
                if let Some(pt) = super::intersection::segment_intersection(
                    &poly.exterior[i - 1], &poly.exterior[i],
                    &hole[j - 1], &hole[j]
                ) {
                    intersections.push(pt);
                }
            }
        }
    }

    // Check hole-hole intersections
    for i in 0..poly.holes.len() {
        for j in (i + 1)..poly.holes.len() {
            for hi in 1..poly.holes[i].len() {
                for hj in 1..poly.holes[j].len() {
                    if let Some(pt) = super::intersection::segment_intersection(
                        &poly.holes[i][hi - 1], &poly.holes[i][hi],
                        &poly.holes[j][hj - 1], &poly.holes[j][hj]
                    ) {
                        intersections.push(pt);
                    }
                }
            }
        }
    }

    intersections.dedup_by(|a, b| a.distance_to(b) < tolerance);
    intersections
}

fn detect_self_intersections_ring(ring: &[Point2D], _tolerance: f64) -> Vec<Point2D> {
    let mut intersections = Vec::new();
    for i in 1..ring.len() {
        for j in (i + 1)..ring.len() {
            if j == i + 1 {
                continue;
            }
            if i == 1 && j == ring.len() - 1 && ring.first() == ring.last() {
                continue;
            }
            if let Some(pt) = super::intersection::segment_intersection(
                &ring[i - 1], &ring[i],
                &ring[j - 1], &ring[j]
            ) {
                intersections.push(pt);
            }
        }
    }
    intersections
}

/// Check polygon validity (comprehensive)
pub fn validate_polygon_comprehensive(poly: &EngineeringPolygon, tolerance: f64) -> ValidationResult {
    let mut result = poly.validate();

    // Additional checks
    result.add_check(ValidationCheck::SelfIntersection);
    let intersections = detect_self_intersections_polygon(poly, tolerance);
    if !intersections.is_empty() {
        result.add_error(ValidationError {
            code: ValidationErrorCode::SelfIntersection,
            message: format!("Polygon has {} self-intersections", intersections.len()),
            location: Some(GeometryLocation {
                geometry_id: poly.id,
                component: Some("self_intersections".to_string()),
                vertex_index: None,
                coordinate: intersections.first().cloned().map(|p| p.into()),
            }),
            severity: Severity::Error,
        });
    }

    // Check for duplicate consecutive vertices
    for ring in std::iter::once(&poly.exterior).chain(poly.holes.iter()) {
        for i in 1..ring.len() {
            if ring[i - 1].distance_to(&ring[i]) < tolerance {
                result.add_warning(ValidationWarning {
                    code: ValidationErrorCode::DuplicateVertices,
                    message: format!("Duplicate consecutive vertices at index {}", i),
                    location: Some(GeometryLocation {
                        geometry_id: poly.id,
                        component: Some("vertices".to_string()),
                        vertex_index: Some(i),
                        coordinate: Some(ring[i].into()),
                    }),
                });
            }
        }
    }

    result
}

/// Check TIN validity
pub fn validate_tin_comprehensive(tin: &EngineeringTIN, _tolerance: f64) -> ValidationResult {
    let mut result = tin.validate();

    result.add_check(ValidationCheck::TINOrientation);
    result.add_check(ValidationCheck::DegenerateTriangle);
    result.add_check(ValidationCheck::SliverTriangle);
    result.add_check(ValidationCheck::BreaklineVertices);

    // Check for non-manifold edges
    use std::collections::HashMap;
    let mut edge_count: HashMap<(u32, u32), usize> = HashMap::new();

    for tri in &tin.triangles {
        let edges = [
            (tri[0].min(tri[1]), tri[0].max(tri[1])),
            (tri[1].min(tri[2]), tri[1].max(tri[2])),
            (tri[2].min(tri[0]), tri[2].max(tri[0])),
        ];
        for edge in edges {
            *edge_count.entry(edge).or_insert(0) += 1;
        }
    }

    for (edge, count) in edge_count {
        if count > 2 {
            result.add_error(ValidationError {
                code: ValidationErrorCode::NonManifoldEdge,
                message: format!("Edge {:?} is shared by {} triangles (non-manifold)", edge, count),
                location: Some(GeometryLocation {
                    geometry_id: tin.id,
                    component: Some("triangles".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::*;
    use crate::geometries::*;

    #[test]
    fn detect_self_intersection_bowtie() {
        // Bow-tie polygon (self-intersecting)
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(0.0, 0.0),
        ]);

        let intersections = detect_self_intersections_polygon(&poly, 1e-9);
        assert_eq!(intersections.len(), 1);
    }

    #[test]
    fn validate_valid_polygon() {
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]);

        let result = validate_polygon_comprehensive(&poly, 1e-9);
        assert!(result.is_valid);
    }

    #[test]
    fn validate_invalid_polygon() {
        // Self-intersecting
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(0.0, 0.0),
        ]);

        let result = validate_polygon_comprehensive(&poly, 1e-9);
        assert!(!result.is_valid);
        assert!(result.errors.iter().any(|e| e.code == ValidationErrorCode::SelfIntersection));
    }
}