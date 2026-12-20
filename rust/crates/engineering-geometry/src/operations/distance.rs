//! Distance operations

use super::*;
use crate::primitives::{EngineeringGeometry, *};
use crate::geometries::*;
use crate::precision::tolerance;

/// Distance operation
pub struct DistanceOp;

impl DistanceOp {
    pub fn new() -> Self {
        Self
    }
}

impl Default for DistanceOp {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryOperation<(Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), f64> for DistanceOp {
    fn name(&self) -> &'static str {
        "distance"
    }

    fn version(&self) -> &'static str {
        "0.1.0"
    }

    fn input_requirements(&self) -> OperationRequirements {
        OperationRequirements {
            allowed_input_types: vec![
                GeometryType::Point,
                GeometryType::LineString,
                GeometryType::Polyline3D,
                GeometryType::Polygon,
                GeometryType::MultiPolygon,
                GeometryType::TIN,
            ],
            required_crs: None, // Will check at runtime
            required_quality: None,
            required_dimension: None,
        }
    }

    fn output_type(&self) -> GeometryType {
        GeometryType::Point // Actually returns f64, but using Point as placeholder
    }

    fn tolerance(&self) -> f64 {
        tolerance::PLANAR
    }

    fn execute(&self, input: (Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), params: OperationParams) -> Result<f64, GeometryError> {
        let (a, b) = input;
        check_crs_match(a.crs(), b.crs())?;
        distance_geometries(&*a, &*b, params.tolerance)
    }

    fn provenance(&self, _input: &(Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), _params: &OperationParams) -> Provenance {
        Provenance::generated("distance", self.version())
    }
}

/// Distance from point to point
pub fn distance_point_point(a: &Point2D, b: &Point2D) -> f64 {
    a.distance_to(b)
}

pub fn distance_point_point_3d(a: &Point3D, b: &Point3D) -> f64 {
    a.distance_to(b)
}

/// Distance from point to LineString
pub fn distance_point_linestring(pt: &Point2D, line: &EngineeringLineString, _tolerance: f64) -> f64 {
    let coords_2d: Vec<Point2D> = line.coords.iter().filter_map(|p| p.as_2d()).collect();
    if coords_2d.len() < 2 {
        return f64::INFINITY;
    }

    let mut min_dist = f64::INFINITY;
    for i in 1..coords_2d.len() {
        let dist = distance_point_segment(pt, &coords_2d[i - 1], &coords_2d[i]);
        if dist < min_dist {
            min_dist = dist;
        }
    }
    min_dist
}

/// Distance from point to segment
fn distance_point_segment(pt: &Point2D, a: &Point2D, b: &Point2D) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;

    if len2 < tolerance::PLANAR {
        return pt.distance_to(a);
    }

    let t = ((pt.x - a.x) * dx + (pt.y - a.y) * dy) / len2;

    if t < 0.0 {
        pt.distance_to(a)
    } else if t > 1.0 {
        pt.distance_to(b)
    } else {
        let proj_x = a.x + t * dx;
        let proj_y = a.y + t * dy;
        let dx = pt.x - proj_x;
        let dy = pt.y - proj_y;
        (dx * dx + dy * dy).sqrt()
    }
}

/// Distance from point to polygon (0 if inside)
pub fn distance_point_polygon(pt: &Point2D, poly: &EngineeringPolygon, tolerance: f64) -> f64 {
    if poly.contains_point_2d(pt) {
        return 0.0;
    }

    // Distance to exterior ring
    let mut min_dist = distance_point_linestring(pt, &linestring_from_ring(&poly.exterior), tolerance);

    // Distance to holes
    for hole in &poly.holes {
        let dist = distance_point_linestring(pt, &linestring_from_ring(hole), tolerance);
        if dist < min_dist {
            min_dist = dist;
        }
    }

    min_dist
}

fn linestring_from_ring(ring: &[Point2D]) -> EngineeringLineString {
    EngineeringLineString::new_2d(ring.to_vec(), CrsRef::wgs84())
}

/// Distance between two polygons
pub fn distance_polygon_polygon(a: &EngineeringPolygon, b: &EngineeringPolygon, tolerance: f64) -> f64 {
    // Check if they intersect (distance = 0)
    // Simplified: check bounding boxes first
    let bbox_a = a.bbox();
    let bbox_b = b.bbox();

    if bbox_a.max_x + tolerance < bbox_b.min_x
        || bbox_b.max_x + tolerance < bbox_a.min_x
        || bbox_a.max_y + tolerance < bbox_b.min_y
        || bbox_b.max_y + tolerance < bbox_a.min_y
    {
        // Separated - compute distance between edges
        return distance_polygon_edges(a, b, tolerance);
    }

    // Might intersect - check containment
    if a.contains_point_2d(&b.centroid().unwrap_or(Point2D::new(0.0, 0.0))) {
        return 0.0;
    }
    if b.contains_point_2d(&a.centroid().unwrap_or(Point2D::new(0.0, 0.0))) {
        return 0.0;
    }

    // Check edge intersections
    if polygons_intersect(a, b) {
        return 0.0;
    }

    // No intersection - compute edge distance
    distance_polygon_edges(a, b, tolerance)
}

fn distance_polygon_edges(a: &EngineeringPolygon, b: &EngineeringPolygon, tolerance: f64) -> f64 {
    let mut min_dist = f64::INFINITY;

    // Exterior to exterior
    min_dist = min_dist.min(distance_rings(&a.exterior, &b.exterior, tolerance));

    // Exterior to holes
    for hole in &b.holes {
        min_dist = min_dist.min(distance_rings(&a.exterior, hole, tolerance));
    }
    for hole in &a.holes {
        min_dist = min_dist.min(distance_rings(hole, &b.exterior, tolerance));
    }

    // Hole to hole
    for hole_a in &a.holes {
        for hole_b in &b.holes {
            min_dist = min_dist.min(distance_rings(hole_a, hole_b, tolerance));
        }
    }

    min_dist
}

fn distance_rings(ring_a: &[Point2D], ring_b: &[Point2D], tolerance: f64) -> f64 {
    let line_a = linestring_from_ring(ring_a);
    let line_b = linestring_from_ring(ring_b);
    distance_linestring_linestring(&line_a, &line_b, tolerance)
}

/// Distance between two LineStrings
pub fn distance_linestring_linestring(a: &EngineeringLineString, b: &EngineeringLineString, _tolerance: f64) -> f64 {
    let coords_a: Vec<Point2D> = a.coords.iter().filter_map(|p| p.as_2d()).collect();
    let coords_b: Vec<Point2D> = b.coords.iter().filter_map(|p| p.as_2d()).collect();

    if coords_a.len() < 2 || coords_b.len() < 2 {
        return f64::INFINITY;
    }

    let mut min_dist = f64::INFINITY;

    // Check all segment pairs
    for i in 1..coords_a.len() {
        for j in 1..coords_b.len() {
            let dist = segment_distance(&coords_a[i - 1], &coords_a[i], &coords_b[j - 1], &coords_b[j]);
            if dist < min_dist {
                min_dist = dist;
            }
        }
    }

    min_dist
}

/// Distance between two segments
fn segment_distance(a1: &Point2D, a2: &Point2D, b1: &Point2D, b2: &Point2D) -> f64 {
    // Check if segments intersect
    if segments_intersect(a1, a2, b1, b2) {
        return 0.0;
    }

    // Minimum of point-to-segment distances
    distance_point_segment(a1, b1, b2)
        .min(distance_point_segment(a2, b1, b2))
        .min(distance_point_segment(b1, a1, a2))
        .min(distance_point_segment(b2, a1, a2))
}

/// Check if two segments intersect
fn segments_intersect(a1: &Point2D, a2: &Point2D, b1: &Point2D, b2: &Point2D) -> bool {
    use crate::precision::predicates::orient2d;

    let o1 = orient2d(a1, a2, b1);
    let o2 = orient2d(a1, a2, b2);
    let o3 = orient2d(b1, b2, a1);
    let o4 = orient2d(b1, b2, a2);

    if (o1 > 0.0 && o2 < 0.0 || o1 < 0.0 && o2 > 0.0)
        && (o3 > 0.0 && o4 < 0.0 || o3 < 0.0 && o4 > 0.0)
    {
        return true;
    }

    // Check collinear cases (simplified)
    false
}

/// Check if two polygons intersect
fn polygons_intersect(a: &EngineeringPolygon, b: &EngineeringPolygon) -> bool {
    // Check edge intersections
    let edges_a = rings_to_edges(&a.exterior);
    let edges_b = rings_to_edges(&b.exterior);

    for (a1, a2) in &edges_a {
        for (b1, b2) in &edges_b {
            if segments_intersect(a1, a2, b1, b2) {
                return true;
            }
        }
    }

    // Check holes
    for hole in &a.holes {
        let edges = rings_to_edges(hole);
        for (a1, a2) in &edges {
            for (b1, b2) in &edges_b {
                if segments_intersect(a1, a2, b1, b2) {
                    return true;
                }
            }
        }
    }

    for hole in &b.holes {
        let edges = rings_to_edges(hole);
        for (a1, a2) in &edges_a {
            for (b1, b2) in &edges {
                if segments_intersect(a1, a2, b1, b2) {
                    return true;
                }
            }
        }
    }

    false
}

fn rings_to_edges(ring: &[Point2D]) -> Vec<(Point2D, Point2D)> {
    let mut edges = Vec::new();
    for i in 1..ring.len() {
        edges.push((ring[i - 1], ring[i]));
    }
    edges
}

/// Main distance dispatch function
pub fn distance_geometries(a: &dyn EngineeringGeometry, b: &dyn EngineeringGeometry, tolerance: f64) -> Result<f64, GeometryError> {
    match (a.geometry_type(), b.geometry_type()) {
        (GeometryType::Point, GeometryType::Point) => {
            let pa = a.as_any().downcast_ref::<EngineeringPoint>().ok_or_else(|| GeometryError::InvalidInput("Expected EngineeringPoint".to_string()))?;
            let pb = b.as_any().downcast_ref::<EngineeringPoint>().ok_or_else(|| GeometryError::InvalidInput("Expected EngineeringPoint".to_string()))?;
            Ok(pa.coord.distance_to(&pb.coord))
        }
        (GeometryType::Point, GeometryType::LineString) | (GeometryType::LineString, GeometryType::Point) => {
            let (pt, line) = if a.geometry_type() == GeometryType::Point {
                (a.as_any().downcast_ref::<EngineeringPoint>().unwrap(), b.as_any().downcast_ref::<EngineeringLineString>().unwrap())
            } else {
                (b.as_any().downcast_ref::<EngineeringPoint>().unwrap(), a.as_any().downcast_ref::<EngineeringLineString>().unwrap())
            };
            Ok(distance_point_linestring(&pt.coord, line, tolerance))
        }
        (GeometryType::Point, GeometryType::Polygon) | (GeometryType::Polygon, GeometryType::Point) => {
            let (pt, poly) = if a.geometry_type() == GeometryType::Point {
                (a.as_any().downcast_ref::<EngineeringPoint>().unwrap(), b.as_any().downcast_ref::<EngineeringPolygon>().unwrap())
            } else {
                (b.as_any().downcast_ref::<EngineeringPoint>().unwrap(), a.as_any().downcast_ref::<EngineeringPolygon>().unwrap())
            };
            Ok(distance_point_polygon(&pt.coord, poly, tolerance))
        }
        (GeometryType::LineString, GeometryType::LineString) => {
            let la = a.as_any().downcast_ref::<EngineeringLineString>().unwrap();
            let lb = b.as_any().downcast_ref::<EngineeringLineString>().unwrap();
            Ok(distance_linestring_linestring(la, lb, tolerance))
        }
        (GeometryType::Polygon, GeometryType::Polygon) => {
            let pa = a.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
            let pb = b.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
            Ok(distance_polygon_polygon(pa, pb, tolerance))
        }
        _ => Err(GeometryError::NotImplemented(format!(
            "Distance between {:?} and {:?} not implemented",
            a.geometry_type(),
            b.geometry_type()
        ))),
    }
}

fn check_crs_match(a: &CrsRef, b: &CrsRef) -> Result<(), GeometryError> {
    if a.authority != b.authority || a.code != b.code {
        return Err(GeometryError::CrsMismatch(format!(
            "CRS mismatch: {} vs {}",
            a, b
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::*;
    use crate::geometries::*;

    #[test]
    fn test_distance_point_point() {
        let a = Point2D::new(0.0, 0.0);
        let b = Point2D::new(3.0, 4.0);
        assert!((distance_point_point(&a, &b) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn test_distance_point_segment() {
        let pt = Point2D::new(0.0, 1.0);
        let a = Point2D::new(-1.0, 0.0);
        let b = Point2D::new(1.0, 0.0);
        assert!((distance_point_segment(&pt, &a, &b) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn test_distance_point_polygon_inside() {
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]);
        let pt = Point2D::new(5.0, 5.0);
        assert!((distance_point_polygon(&pt, &poly, 1e-9) - 0.0).abs() < 1e-9);
    }

    #[test]
    fn test_distance_point_polygon_outside() {
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]);
        let pt = Point2D::new(15.0, 5.0);
        assert!((distance_point_polygon(&pt, &poly, 1e-9) - 5.0).abs() < 1e-9);
    }
}