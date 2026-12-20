//! Length operations

use super::*;
use crate::primitives::*;
use crate::geometries::*;
use crate::precision::tolerance;

/// Length operation
pub struct LengthOp;

impl LengthOp {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LengthOp {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryOperation<Box<dyn EngineeringGeometry>, f64> for LengthOp {
    fn name(&self) -> &'static str {
        "length"
    }

    fn version(&self) -> &'static str {
        "0.1.0"
    }

    fn input_requirements(&self) -> OperationRequirements {
        OperationRequirements {
            allowed_input_types: vec![GeometryType::LineString, GeometryType::Polyline3D],
            required_crs: None,
            required_quality: None,
            required_dimension: None,
        }
    }

    fn output_type(&self) -> GeometryType {
        GeometryType::Point // Returns f64
    }

    fn tolerance(&self) -> f64 {
        tolerance::PLANAR
    }

    fn execute(&self, input: Box<dyn EngineeringGeometry>, params: OperationParams) -> Result<f64, GeometryError> {
        match input.geometry_type() {
            GeometryType::LineString | GeometryType::Polyline3D => {
                let line = input.as_any().downcast_ref::<EngineeringLineString>().unwrap();
                Ok(line.length(params.tolerance))
            }
            _ => Err(GeometryError::InvalidInput("Length requires LineString or Polyline3D".to_string())),
        }
    }

    fn provenance(&self, _input: &Box<dyn EngineeringGeometry>, _params: &OperationParams) -> Provenance {
        Provenance::generated("length", self.version())
    }
}

impl EngineeringLineString {
    pub fn length(&self, _tolerance: f64) -> f64 {
        if self.coords.len() < 2 {
            return 0.0;
        }

        let mut len = 0.0;
        for i in 1..self.coords.len() {
            match (&self.coords[i - 1], &self.coords[i]) {
                (Point::Point2D(a), Point::Point2D(b)) => {
                    len += a.distance_to(b);
                }
                (Point::Point3D(a), Point::Point3D(b)) => {
                    len += a.distance_to(b);
                }
                _ => {
                    // Mixed dimensions - project to 2D
                    let a2d = self.coords[i - 1].as_2d().unwrap();
                    let b2d = self.coords[i].as_2d().unwrap();
                    len += a2d.distance_to(&b2d);
                }
            }
        }
        len
    }
}

/// Perimeter of polygon
pub fn perimeter(poly: &EngineeringPolygon) -> f64 {
    if poly.exterior.len() < 2 {
        return 0.0;
    }
    let mut perim = 0.0;
    for i in 1..poly.exterior.len() {
        perim += poly.exterior[i - 1].distance_to(&poly.exterior[i]);
    }
    for hole in &poly.holes {
        for i in 1..hole.len() {
            perim += hole[i - 1].distance_to(&hole[i]);
        }
    }
    perim
}

/// Perimeter of MultiPolygon
pub fn multipolygon_perimeter(mpoly: &EngineeringMultiPolygon) -> f64 {
    mpoly.polygons.iter().map(|p| perimeter(p)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::*;
    use crate::geometries::*;

    #[test]
    fn length_linestring_2d() {
        let line = EngineeringLineString::new_2d(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(3.0, 0.0),
            Point2D::new(3.0, 4.0),
        ], CrsRef::wgs84());
        assert!((line.length(1e-9) - 7.0).abs() < 1e-9);
    }

    #[test]
    fn length_linestring_3d() {
        let line = EngineeringLineString::new_3d(vec![
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(3.0, 0.0, 0.0),
            Point3D::new(3.0, 4.0, 0.0),
        ], CrsRef::wgs84());
        assert!((line.length(1e-9) - 7.0).abs() < 1e-9);
    }

    #[test]
    fn perimeter_rectangle() {
        let poly = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 5.0),
            Point2D::new(0.0, 5.0),
            Point2D::new(0.0, 0.0),
        ]);
        assert!((perimeter(&poly) - 30.0).abs() < 1e-9);
    }
}