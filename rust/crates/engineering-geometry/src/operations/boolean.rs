//! Boolean operations (union, difference, intersection, xor)

use super::*;
use crate::primitives::*;
use crate::geometries::*;
use geo::{LineString, Coord, Geometry};
use crate::operations::offset::offset_linestring_simple;

/// Boolean operation type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BooleanOp {
    Union,
    Difference,
    Intersection,
    Xor,
}

/// Boolean operation
pub struct BooleanOpExec {
    pub op: BooleanOp,
}

impl BooleanOpExec {
    pub fn new(op: BooleanOp) -> Self {
        Self { op }
    }
}

impl Default for BooleanOpExec {
    fn default() -> Self {
        Self::new(BooleanOp::Union)
    }
}

impl GeometryOperation<(Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), Box<dyn EngineeringGeometry>> for BooleanOpExec {
    fn name(&self) -> &'static str {
        match self.op {
            BooleanOp::Union => "boolean_union",
            BooleanOp::Difference => "boolean_difference",
            BooleanOp::Intersection => "boolean_intersection",
            BooleanOp::Xor => "boolean_xor",
        }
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
        GeometryType::Polygon // or MultiPolygon
    }

    fn tolerance(&self) -> f64 {
        crate::precision::tolerance::PLANAR
    }

    fn execute(&self, input: (Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), params: OperationParams) -> Result<Box<dyn EngineeringGeometry>, GeometryError> {
        let (a, b) = input;
        check_crs_match(a.crs(), b.crs())?;

        match (a.geometry_type(), b.geometry_type()) {
            (GeometryType::Polygon, GeometryType::Polygon) => {
                let pa = a.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
                let pb = b.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
                boolean_polygons(pa, pb, self.op, params.tolerance)
            }
            (GeometryType::MultiPolygon, GeometryType::MultiPolygon) => {
                let ma = a.as_any().downcast_ref::<EngineeringMultiPolygon>().unwrap();
                let mb = b.as_any().downcast_ref::<EngineeringMultiPolygon>().unwrap();
                boolean_multipolygons(ma, mb, self.op, params.tolerance)
            }
            (GeometryType::Polygon, GeometryType::MultiPolygon) | (GeometryType::MultiPolygon, GeometryType::Polygon) => {
                // Convert to MultiPolygon
                let (ma, mb) = if a.geometry_type() == GeometryType::Polygon {
                    let pa = a.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
                    let mb = b.as_any().downcast_ref::<EngineeringMultiPolygon>().unwrap();
                    (EngineeringMultiPolygon::new(vec![pa.clone()], pa.crs.clone()), mb.clone())
                } else {
                    let ma = a.as_any().downcast_ref::<EngineeringMultiPolygon>().unwrap();
                    let pb = b.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
                    (ma.clone(), EngineeringMultiPolygon::new(vec![pb.clone()], pb.crs.clone()))
                };
                boolean_multipolygons(&ma, &mb, self.op, params.tolerance)
            }
            _ => Err(GeometryError::InvalidInput("Boolean operations require Polygon or MultiPolygon".to_string())),
        }
    }

    fn provenance(&self, _input: &(Box<dyn EngineeringGeometry>, Box<dyn EngineeringGeometry>), _params: &OperationParams) -> Provenance {
        Provenance::generated(self.name(), self.version())
    }
}

/// Boolean operations on polygons using geo crate
pub fn boolean_polygons(a: &EngineeringPolygon, b: &EngineeringPolygon, op: BooleanOp, _tolerance: f64) -> Result<Box<dyn EngineeringGeometry>, GeometryError> {
    // Convert to geo crate types
    let poly_a = to_geo_polygon(a)?;
    let poly_b = to_geo_polygon(b)?;

    let result = match op {
        BooleanOp::Union => geo::BooleanOps::union(&poly_a, &poly_b),
        BooleanOp::Difference => geo::BooleanOps::difference(&poly_a, &poly_b),
        BooleanOp::Intersection => geo::BooleanOps::intersection(&poly_a, &poly_b),
        BooleanOp::Xor => geo::BooleanOps::xor(&poly_a, &poly_b),
    };

    // Convert back - result is MultiPolygon, handle single polygon case
    let result_geom = match result {
        geo::MultiPolygon(polys) if polys.len() == 1 => {
            Geometry::Polygon(polys.into_iter().next().unwrap())
        }
        geo::MultiPolygon(polys) => Geometry::MultiPolygon(geo::MultiPolygon(polys)),
    };
    from_geo_geometry(result_geom, a.crs.clone())
}

/// Boolean operations on MultiPolygons
pub fn boolean_multipolygons(a: &EngineeringMultiPolygon, b: &EngineeringMultiPolygon, op: BooleanOp, _tolerance: f64) -> Result<Box<dyn EngineeringGeometry>, GeometryError> {
    let multi_a = to_geo_multipolygon(a)?;
    let multi_b = to_geo_multipolygon(b)?;

    let result = match op {
        BooleanOp::Union => geo::BooleanOps::union(&multi_a, &multi_b),
        BooleanOp::Difference => geo::BooleanOps::difference(&multi_a, &multi_b),
        BooleanOp::Intersection => geo::BooleanOps::intersection(&multi_a, &multi_b),
        BooleanOp::Xor => geo::BooleanOps::xor(&multi_a, &multi_b),
    };

    from_geo_geometry(geo::Geometry::MultiPolygon(result), a.crs.clone())
}

/// Convert EngineeringPolygon to geo::Polygon
pub fn to_geo_polygon(poly: &EngineeringPolygon) -> Result<geo::Polygon<f64>, GeometryError> {
    use geo::{Polygon, LineString, Coord};

    let exterior: Vec<Coord<f64>> = poly.exterior.iter()
        .map(|p| Coord { x: p.x, y: p.y })
        .collect();

    let holes: Vec<LineString<f64>> = poly.holes.iter()
        .map(|hole| LineString::new(hole.iter().map(|p| Coord { x: p.x, y: p.y }).collect()))
        .collect();

    Ok(Polygon::new(LineString::new(exterior), holes))
}

/// Convert EngineeringMultiPolygon to geo::MultiPolygon
pub fn to_geo_multipolygon(mpoly: &EngineeringMultiPolygon) -> Result<geo::MultiPolygon<f64>, GeometryError> {
    use geo::MultiPolygon;
    let polys: Vec<geo::Polygon<f64>> = mpoly.polygons.iter()
        .map(to_geo_polygon)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(MultiPolygon::new(polys))
}

/// Convert geo geometry back to EngineeringGeometry
pub fn from_geo_geometry(geom: geo::Geometry<f64>, crs: CrsRef) -> Result<Box<dyn EngineeringGeometry>, GeometryError> {
    use geo::Geometry;

    match geom {
        Geometry::Polygon(poly) => Ok(Box::new(from_geo_polygon(poly, crs)?)),
        Geometry::MultiPolygon(mpoly) => Ok(Box::new(from_geo_multipolygon(mpoly, crs)?)),
        Geometry::GeometryCollection(gc) => {
            let geoms: Vec<Box<dyn EngineeringGeometry>> = gc.into_iter()
                .filter_map(|g| from_geo_geometry(g, crs.clone()).ok())
                .collect();
            Ok(Box::new(EngineeringGeometryCollection::new(geoms, crs)))
        }
        _ => Err(GeometryError::ComputationFailed("Unexpected geometry type from boolean operation".to_string())),
    }
}

fn from_geo_polygon(poly: geo::Polygon<f64>, crs: CrsRef) -> Result<EngineeringPolygon, GeometryError> {
    let exterior: Vec<Point2D> = poly.exterior().coords()
        .map(|c| Point2D::new(c.x, c.y))
        .collect();

    let holes: Vec<Vec<Point2D>> = poly.interiors()
        .into_iter()
        .map(|hole| hole.coords().map(|c| Point2D::new(c.x, c.y)).collect())
        .collect();

    Ok(EngineeringPolygon::from_exterior(exterior).with_holes(holes).with_crs(crs))
}

fn from_geo_multipolygon(mpoly: geo::MultiPolygon<f64>, crs: CrsRef) -> Result<EngineeringMultiPolygon, GeometryError> {
    let polys: Vec<EngineeringPolygon> = mpoly.into_iter()
        .map(|p| from_geo_polygon(p, crs.clone()))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(EngineeringMultiPolygon::new(polys, crs))
}

/// Polygon clipping (subject polygon clipped by clipper polygon)
pub fn polygon_clip(subject: &EngineeringPolygon, clipper: &EngineeringPolygon, tolerance: f64) -> Result<Box<dyn EngineeringGeometry>, GeometryError> {
    boolean_polygons(subject, clipper, BooleanOp::Intersection, tolerance)
}

/// Simplify polygon using Douglas-Peucker
pub fn simplify_polygon(poly: &EngineeringPolygon, tolerance: f64) -> Result<EngineeringPolygon, GeometryError> {
    // Convert to geo, simplify, convert back
    let geo_poly = to_geo_polygon(poly)?;
    let simplified = geo::Simplify::simplify(&geo_poly, tolerance);
    from_geo_geometry(geo::Geometry::Polygon(simplified), poly.crs.clone())
        .and_then(|g| g.as_any().downcast_ref::<EngineeringPolygon>()
            .map(|b| b.clone())
            .ok_or(GeometryError::ComputationFailed("Simplify produced non-polygon".to_string())))
}

/// Offset curve (parallel offset)
pub fn offset_curve(line: &EngineeringLineString, distance: f64, _tolerance: f64) -> Result<EngineeringLineString, GeometryError> {
    // Use our own offset implementation
    let coords: Vec<Point2D> = line.coords.iter().filter_map(|p| p.as_2d()).collect();
    let ls = LineString::new(coords.into_iter().map(|p| Coord { x: p.x, y: p.y }).collect());

    let offset = offset_linestring_simple(&ls, distance)?;

    let new_coords: Vec<Point2D> = offset.coords()
        .map(|c| Point2D::new(c.x, c.y))
        .collect();

    Ok(EngineeringLineString::new_2d(new_coords, line.crs.clone()))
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
    fn boolean_union_two_squares() {
        let a = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(2.0, 0.0),
            Point2D::new(2.0, 2.0),
            Point2D::new(0.0, 2.0),
            Point2D::new(0.0, 0.0),
        ]).with_crs(CrsRef::wgs84());

        let b = EngineeringPolygon::from_exterior(vec![
            Point2D::new(1.0, 1.0),
            Point2D::new(3.0, 1.0),
            Point2D::new(3.0, 3.0),
            Point2D::new(1.0, 3.0),
            Point2D::new(1.0, 1.0),
        ]).with_crs(CrsRef::wgs84());

        let op = BooleanOpExec::new(BooleanOp::Union);
        let result = op.execute((Box::new(a), Box::new(b)), OperationParams::default()).unwrap();

        // Result should be a polygon covering the union
        assert_eq!(result.geometry_type(), GeometryType::Polygon);
    }

    #[test]
    fn boolean_difference() {
        let a = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]).with_crs(CrsRef::wgs84());

        let b = EngineeringPolygon::from_exterior(vec![
            Point2D::new(2.0, 2.0),
            Point2D::new(8.0, 2.0),
            Point2D::new(8.0, 8.0),
            Point2D::new(2.0, 8.0),
            Point2D::new(2.0, 2.0),
        ]).with_crs(CrsRef::wgs84());

        let op = BooleanOpExec::new(BooleanOp::Difference);
        let result = op.execute((Box::new(a), Box::new(b)), OperationParams::default()).unwrap();

        // Result should be a polygon with hole (or multi-polygon)
        assert!(matches!(result.geometry_type(), GeometryType::Polygon | GeometryType::MultiPolygon));
    }

    #[test]
    fn polygon_clip_test() {
        let subject = EngineeringPolygon::from_exterior(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(0.0, 10.0),
            Point2D::new(0.0, 0.0),
        ]).with_crs(CrsRef::wgs84());

        let clipper = EngineeringPolygon::from_exterior(vec![
            Point2D::new(2.0, 2.0),
            Point2D::new(8.0, 2.0),
            Point2D::new(8.0, 8.0),
            Point2D::new(2.0, 8.0),
            Point2D::new(2.0, 2.0),
        ]).with_crs(CrsRef::wgs84());

        let result = super::polygon_clip(&subject, &clipper, 1e-9).unwrap();
        assert_eq!(result.geometry_type(), GeometryType::Polygon);

        let poly = result.as_any().downcast_ref::<EngineeringPolygon>().unwrap();
        // Clipped area should be 36 (6x6)
        assert!((poly.area() - 36.0).abs() < 1e-6);
    }
}