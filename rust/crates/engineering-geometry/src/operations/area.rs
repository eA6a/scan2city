//! Area operations

use super::*;
use crate::primitives::*;
use crate::geometries::*;
use crate::precision::tolerance;

/// Area operation
pub struct AreaOp;

impl AreaOp {
    pub fn new() -> Self {
        Self
    }
}

impl Default for AreaOp {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryOperation<Box<dyn EngineeringGeometry>, f64> for AreaOp {
    fn name(&self) -> &'static str {
        "area"
    }

    fn version(&self) -> &'static str {
        "0.1.0"
    }

    fn input_requirements(&self) -> OperationRequirements {
        OperationRequirements {
            allowed_input_types: vec![GeometryType::Polygon, GeometryType::MultiPolygon],
            required_crs: None,
            required_quality: None,
            required_dimension: Some(Dimension::XY),
        }
    }

    fn output_type(&self) -> GeometryType {
        GeometryType::Point // Returns f64
    }

    fn tolerance(&self) -> f64 {
        tolerance::PLANAR
    }

    fn execute(&self, input: Box<dyn EngineeringGeometry>, _params: OperationParams) -> Result<f64, GeometryError> {
        match input.geometry_type() {
            GeometryType::Polygon => {
                let poly = input.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
                Ok(poly.area())
            }
            GeometryType::MultiPolygon => {
                let mpoly = input.as_any().downcast_ref::<EngineeringMultiPolygon>().unwrap();
                Ok(mpoly.polygons.iter().map(|p| p.area()).sum())
            }
            _ => Err(GeometryError::InvalidInput("Area requires Polygon or MultiPolygon".to_string())),
        }
    }

    fn provenance(&self, _input: &Box<dyn EngineeringGeometry>, _params: &OperationParams) -> Provenance {
        Provenance::generated("area", self.version())
    }
}

/// Planar polygon area (shoelace formula)
pub fn planar_polygon_area(points: &[Point2D]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..points.len() {
        let j = (i + 1) % points.len();
        sum += points[i].x * points[j].y - points[j].x * points[i].y;
    }
    sum.abs() * 0.5
}

/// Polygon area with holes
pub fn polygon_area(poly: &EngineeringPolygon) -> f64 {
    poly.area()
}

/// MultiPolygon area
pub fn multipolygon_area(mpoly: &EngineeringMultiPolygon) -> f64 {
    mpoly.polygons.iter().map(|p| p.area()).sum()
}

/// Area of a triangle in 3D
pub fn triangle_area_3d(a: &Point3D, b: &Point3D, c: &Point3D) -> f64 {
    let ab = Point3D::new(b.x - a.x, b.y - a.y, b.z - a.z);
    let ac = Point3D::new(c.x - a.x, c.y - a.y, c.z - a.z);
    let cross = Point3D::new(
        ab.y * ac.z - ab.z * ac.y,
        ab.z * ac.x - ab.x * ac.z,
        ab.x * ac.y - ab.y * ac.x,
    );
    (cross.x * cross.x + cross.y * cross.y + cross.z * cross.z).sqrt() * 0.5
}

/// Surface area of TIN
pub fn tin_surface_area(tin: &EngineeringTIN) -> f64 {
    let mut area = 0.0;
    for tri in &tin.triangles {
        let a = &tin.vertices[tri[0] as usize];
        let b = &tin.vertices[tri[1] as usize];
        let c = &tin.vertices[tri[2] as usize];
        area += triangle_area_3d(a, b, c);
    }
    area
}

/// Projected area of TIN (planar)
pub fn tin_projected_area(tin: &EngineeringTIN) -> f64 {
    let mut area = 0.0;
    for tri in &tin.triangles {
        let a = &tin.vertices[tri[0] as usize];
        let b = &tin.vertices[tri[1] as usize];
        let c = &tin.vertices[tri[2] as usize];
        area += planar_polygon_area(&[a.to_2d(), b.to_2d(), c.to_2d()]);
    }
    area
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::*;
    use crate::geometries::*;

    #[test]
    fn area_unit_square() {
        let pts = vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(1.0, 0.0),
            Point2D::new(1.0, 1.0),
            Point2D::new(0.0, 1.0),
            Point2D::new(0.0, 0.0),
        ];
        assert!((planar_polygon_area(&pts) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn area_rectangle() {
        let pts = vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 5.0),
            Point2D::new(0.0, 5.0),
            Point2D::new(0.0, 0.0),
        ];
        assert!((planar_polygon_area(&pts) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn area_polygon_with_hole() {
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]).with_holes(vec![vec![
            Point2D::new(3.0, 3.0),
            Point2D::new(7.0, 3.0),
            Point2D::new(7.0, 7.0),
            Point2D::new(3.0, 7.0),
            Point2D::new(3.0, 3.0),
        ]]);
        // Outer: 100, hole: 16, total: 84
        assert!((poly.area() - 84.0).abs() < 1e-6);
    }

    #[test]
    fn triangle_area_3d_test() {
        let a = Point3D::new(0.0, 0.0, 0.0);
        let b = Point3D::new(1.0, 0.0, 0.0);
        let c = Point3D::new(0.0, 1.0, 0.0);
        assert!((triangle_area_3d(&a, &b, &c) - 0.5).abs() < 1e-9);
    }
}