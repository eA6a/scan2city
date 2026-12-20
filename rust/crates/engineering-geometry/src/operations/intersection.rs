//! Intersection operations

use super::*;
use crate::primitives::*;
use crate::geometries::*;
use crate::precision::tolerance;

/// Intersection operation
pub struct IntersectionOp;

impl IntersectionOp {
    pub fn new() -> Self {
        Self
    }
}

impl Default for IntersectionOp {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryOperation<(Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), Box<dyn EngineeringGeometry>> for IntersectionOp {
    fn name(&self) -> &'static str {
        "intersection"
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
            ],
            required_crs: None,
            required_quality: None,
            required_dimension: Some(Dimension::XY),
        }
    }

    fn output_type(&self) -> GeometryType {
        GeometryType::GeometryCollection
    }

    fn tolerance(&self) -> f64 {
        tolerance::PLANAR
    }

    fn execute(&self, input: (Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), params: OperationParams) -> Result<Box<dyn EngineeringGeometry>, GeometryError> {
        let (a, b) = input;
        check_crs_match(a.crs(), b.crs())?;
        intersect_geometries(&*a, &*b, params.tolerance)
    }

    fn provenance(&self, _input: &(Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), _params: &OperationParams) -> Provenance {
        Provenance::generated("intersection", self.version())
    }
}

/// Line segment intersection (2D)
pub fn segment_intersection(a1: &Point2D, a2: &Point2D, b1: &Point2D, b2: &Point2D) -> Option<Point2D> {
    let dx1 = a2.x - a1.x;
    let dy1 = a2.y - a1.y;
    let dx2 = b2.x - b1.x;
    let dy2 = b2.y - b1.y;

    let det = dx1 * dy2 - dy1 * dx2;
    if det.abs() < tolerance::PLANAR {
        return None; // Parallel or collinear
    }

    let t = ((b1.x - a1.x) * dy2 - (b1.y - a1.y) * dx2) / det;
    let u = ((b1.x - a1.x) * dy1 - (b1.y - a1.y) * dx1) / det;

    if t >= -tolerance::PLANAR && t <= 1.0 + tolerance::PLANAR
        && u >= -tolerance::PLANAR && u <= 1.0 + tolerance::PLANAR
    {
        Some(Point2D::new(
            a1.x + t * dx1,
            a1.y + t * dy1,
        ))
    } else {
        None
    }
}

/// Line-line intersection
pub fn linestring_intersection(a: &EngineeringLineString, b: &EngineeringLineString, tolerance: f64) -> Vec<Point2D> {
    let coords_a: Vec<Point2D> = a.coords.iter().filter_map(|p| p.as_2d()).collect();
    let coords_b: Vec<Point2D> = b.coords.iter().filter_map(|p| p.as_2d()).collect();

    let mut intersections = Vec::new();

    for i in 1..coords_a.len() {
        for j in 1..coords_b.len() {
            if let Some(pt) = segment_intersection(&coords_a[i - 1], &coords_a[i], &coords_b[j - 1], &coords_b[j]) {
                intersections.push(pt);
            }
        }
    }

    // Deduplicate
    intersections.dedup_by(|a, b| a.distance_to(b) < tolerance);
    intersections
}

/// Point in polygon test
pub fn point_in_polygon(pt: &Point2D, poly: &EngineeringPolygon, tolerance: f64) -> (bool, PointInPolygonLocation) {
    // Ray casting algorithm
    let mut inside = false;
    let mut on_boundary = false;
    let mut j = poly.exterior.len() - 1;

    for i in 0..poly.exterior.len() {
        let pi = &poly.exterior[i];
        let pj = &poly.exterior[j];

        // Check if point is on edge
        if point_on_segment(pt, pi, pj, tolerance) {
            on_boundary = true;
        }

        if ((pi.y > pt.y) != (pj.y > pt.y))
            && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y) + pi.x)
        {
            inside = !inside;
        }
        j = i;
    }

    // Check holes
    for hole in &poly.holes {
        let mut hole_inside = false;
        let mut j = hole.len() - 1;
        for i in 0..hole.len() {
            let pi = &hole[i];
            let pj = &hole[j];

            if point_on_segment(pt, pi, pj, tolerance) {
                on_boundary = true;
            }

            if ((pi.y > pt.y) != (pj.y > pt.y))
                && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y) + pi.x)
            {
                hole_inside = !hole_inside;
            }
            j = i;
        }
        if hole_inside {
            inside = false;
        }
    }

    let location = if on_boundary {
        PointInPolygonLocation::OnBoundary
    } else if inside {
        PointInPolygonLocation::Inside
    } else {
        PointInPolygonLocation::Outside
    };

    (inside, location)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointInPolygonLocation {
    Inside,
    Outside,
    OnBoundary,
}

fn point_on_segment(pt: &Point2D, a: &Point2D, b: &Point2D, tolerance: f64) -> bool {
    // Check if segment is degenerate (zero-length)
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 < tolerance * tolerance {
        return false; // Degenerate segment
    }

    // Check if point is collinear with segment
    let cross = dx * (pt.y - a.y) - dy * (pt.x - a.x);
    if cross.abs() > tolerance {
        return false;
    }

    // Check if within bounds
    let dot = (pt.x - a.x) * dx + (pt.y - a.y) * dy;
    if dot < -tolerance {
        return false;
    }

    if dot > len2 + tolerance {
        return false;
    }

    true
}

/// Closest point on geometry to point
pub fn closest_point(geom: &dyn EngineeringGeometry, pt: &Point2D, tolerance: f64) -> Option<(Point2D, f64)> {
    match geom.geometry_type() {
        GeometryType::Point => {
            let p = geom.as_any().downcast_ref::<EngineeringPoint>().unwrap();
            Some((p.coord, p.coord.distance_to(pt)))
        }
        GeometryType::LineString => {
            let line = geom.as_any().downcast_ref::<EngineeringLineString>().unwrap();
            closest_point_linestring(line, pt)
        }
        GeometryType::Polygon => {
            let poly = geom.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
            closest_point_polygon(poly, pt, tolerance)
        }
        _ => None,
    }
}

fn closest_point_linestring(line: &EngineeringLineString, pt: &Point2D) -> Option<(Point2D, f64)> {
    let coords: Vec<Point2D> = line.coords.iter().filter_map(|p| p.as_2d()).collect();
    if coords.len() < 2 {
        return None;
    }

    let mut best_pt = coords[0];
    let mut best_dist = f64::INFINITY;

    for i in 1..coords.len() {
        let a = &coords[i - 1];
        let b = &coords[i];
        let (proj, dist) = project_point_to_segment(pt, a, b);
        if dist < best_dist {
            best_dist = dist;
            best_pt = proj;
        }
    }

    Some((best_pt, best_dist))
}

fn project_point_to_segment(pt: &Point2D, a: &Point2D, b: &Point2D) -> (Point2D, f64) {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;

    if len2 < tolerance::PLANAR {
        return (a.clone(), pt.distance_to(a));
    }

    let t = ((pt.x - a.x) * dx + (pt.y - a.y) * dy) / len2;

    if t <= 0.0 {
        (a.clone(), pt.distance_to(a))
    } else if t >= 1.0 {
        (b.clone(), pt.distance_to(b))
    } else {
        let proj = Point2D::new(a.x + t * dx, a.y + t * dy);
        (proj, pt.distance_to(&proj))
    }
}

fn closest_point_polygon(poly: &EngineeringPolygon, pt: &Point2D, tolerance: f64) -> Option<(Point2D, f64)> {
    // If inside, closest point is on boundary
    let (inside, _) = point_in_polygon(pt, poly, tolerance);
    if inside {
        // Find closest point on boundary
        let mut best_pt = poly.exterior[0];
        let mut best_dist = f64::INFINITY;

        // Check exterior
        for i in 1..poly.exterior.len() {
            let (proj, dist) = project_point_to_segment(pt, &poly.exterior[i - 1], &poly.exterior[i]);
            if dist < best_dist {
                best_dist = dist;
                best_pt = proj;
            }
        }

        // Check holes
        for hole in &poly.holes {
            for i in 1..hole.len() {
                let (proj, dist) = project_point_to_segment(pt, &hole[i - 1], &hole[i]);
                if dist < best_dist {
                    best_dist = dist;
                    best_pt = proj;
                }
            }
        }

        Some((best_pt, best_dist))
    } else {
        // Outside - same as boundary
        let mut best_pt = poly.exterior[0];
        let mut best_dist = f64::INFINITY;

        for i in 1..poly.exterior.len() {
            let (proj, dist) = project_point_to_segment(pt, &poly.exterior[i - 1], &poly.exterior[i]);
            if dist < best_dist {
                best_dist = dist;
                best_pt = proj;
            }
        }

        for hole in &poly.holes {
            for i in 1..hole.len() {
                let (proj, dist) = project_point_to_segment(pt, &hole[i - 1], &hole[i]);
                if dist < best_dist {
                    best_dist = dist;
                    best_pt = proj;
                }
            }
        }

        Some((best_pt, best_dist))
    }
}

/// Main intersection dispatch
pub fn intersect_geometries(a: &dyn EngineeringGeometry, b: &dyn EngineeringGeometry, tolerance: f64) -> Result<Box<dyn EngineeringGeometry>, GeometryError> {
    match (a.geometry_type(), b.geometry_type()) {
        (GeometryType::LineString, GeometryType::LineString) => {
            let la = a.as_any().downcast_ref::<EngineeringLineString>().unwrap();
            let lb = b.as_any().downcast_ref::<EngineeringLineString>().unwrap();
            let pts = linestring_intersection(la, lb, tolerance);
            // Return as MultiPoint or GeometryCollection
            Ok(Box::new(EngineeringGeometryCollection::new(
                pts.into_iter().map(|pt| Box::new(EngineeringPoint::new(pt, la.crs.clone())) as Box<dyn EngineeringGeometry>).collect(),
                la.crs.clone(),
            )))
        }
        (GeometryType::Polygon, GeometryType::Polygon) => {
            let pa = a.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
            let pb = b.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
            super::boolean::boolean_polygons(pa, pb, super::boolean::BooleanOp::Intersection, tolerance)
        }
        _ => Err(GeometryError::NotImplemented(format!(
            "Intersection between {:?} and {:?} not implemented",
            a.geometry_type(),
            b.geometry_type()
        ))),
    }
}

fn check_crs_match(a: &CrsRef, b: &CrsRef) -> Result<(), GeometryError> {
    if a.authority != b.authority || a.code != b.code {
        return Err(GeometryError::CrsMismatch(format!("CRS mismatch: {} vs {}", a, b)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::*;
    use crate::geometries::*;

    #[test]
    fn segment_intersection_crossing() {
        let a1 = Point2D::new(0.0, 0.0);
        let a2 = Point2D::new(10.0, 10.0);
        let b1 = Point2D::new(0.0, 10.0);
        let b2 = Point2D::new(10.0, 0.0);
        let pt = segment_intersection(&a1, &a2, &b1, &b2).unwrap();
        assert!((pt.x - 5.0).abs() < 1e-9);
        assert!((pt.y - 5.0).abs() < 1e-9);
    }

    #[test]
    fn overlapping_polygons_share_their_common_area() {
        let square = |o: f64| EngineeringPolygon::from_exterior([(o, o), (o + 10.0, o), (o + 10.0, o + 10.0), (o, o + 10.0), (o, o)].map(|(x, y)| Point2D::new(x, y)).to_vec());
        let r = intersect_geometries(&square(0.0), &square(4.0), 1e-9).unwrap();
        let b = r.bbox();
        assert_eq!((b.min_x, b.min_y, b.max_x, b.max_y), (4.0, 4.0, 10.0, 10.0));
    }

    #[test]
    fn segment_intersection_parallel() {
        let a1 = Point2D::new(0.0, 0.0);
        let a2 = Point2D::new(10.0, 0.0);
        let b1 = Point2D::new(0.0, 5.0);
        let b2 = Point2D::new(10.0, 5.0);
        assert!(segment_intersection(&a1, &a2, &b1, &b2).is_none());
    }

    #[test]
    fn point_in_polygon_inside() {
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]);
        let pt = Point2D::new(5.0, 5.0);
        let (inside, loc) = point_in_polygon(&pt, &poly, 1e-9);
        assert!(inside);
        assert_eq!(loc, PointInPolygonLocation::Inside);
    }

    #[test]
    fn point_in_polygon_outside() {
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]);
        let pt = Point2D::new(15.0, 5.0);
        let (inside, loc) = point_in_polygon(&pt, &poly, 1e-9);
        assert!(!inside);
        assert_eq!(loc, PointInPolygonLocation::Outside);
    }

    #[test]
    fn point_in_polygon_on_boundary() {
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]);
        let pt = Point2D::new(5.0, 0.0);
        let (inside, loc) = point_in_polygon(&pt, &poly, 1e-9);
        assert_eq!(loc, PointInPolygonLocation::OnBoundary);
    }

    #[test]
    fn test_closest_point_linestring() {
        let line = EngineeringLineString::new_2d(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
        ], CrsRef::wgs84());
        let pt = Point2D::new(5.0, 5.0);
        let (proj, dist) = closest_point_linestring(&line, &pt).unwrap();
        assert!((proj.x - 5.0).abs() < 1e-9);
        assert!((proj.y - 0.0).abs() < 1e-9);
        assert!((dist - 5.0).abs() < 1e-9);
    }
}