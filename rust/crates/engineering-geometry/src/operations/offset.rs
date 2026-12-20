//! Offset curve operations

use super::*;
use crate::primitives::*;
use crate::geometries::*;
use crate::precision::tolerance;
use geo::{Buffer, LineString, Coord, Geometry};

/// Offset curve operation
pub struct OffsetCurveOp;

impl OffsetCurveOp {
    pub fn new() -> Self {
        Self
    }
}

impl Default for OffsetCurveOp {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryOperation<(Box<dyn EngineeringGeometry>, f64), Box<dyn EngineeringGeometry>> for OffsetCurveOp {
    fn name(&self) -> &'static str {
        "offset_curve"
    }

    fn version(&self) -> &'static str {
        "0.1.0"
    }

    fn input_requirements(&self) -> OperationRequirements {
        OperationRequirements {
            allowed_input_types: vec![GeometryType::LineString, GeometryType::Polyline3D],
            required_crs: None,
            required_quality: None,
            required_dimension: Some(Dimension::XY),
        }
    }

    fn output_type(&self) -> GeometryType {
        GeometryType::LineString
    }

    fn tolerance(&self) -> f64 {
        tolerance::BUFFER_BASE
    }

    fn execute(&self, input: (Box<dyn EngineeringGeometry>, f64), params: OperationParams) -> Result<Box<dyn EngineeringGeometry>, GeometryError> {
        let (geom, distance) = input;
        let tolerance = params.tolerance;

        match geom.geometry_type() {
            GeometryType::LineString | GeometryType::Polyline3D => {
                let line = geom.as_any().downcast_ref::<EngineeringLineString>().unwrap();
                Ok(Box::new(offset_linestring(line, distance, tolerance)?))
            }
            _ => Err(GeometryError::InvalidInput("Offset requires LineString or Polyline3D".to_string())),
        }
    }

    fn provenance(&self, _input: &(Box<dyn EngineeringGeometry>, f64), _params: &OperationParams) -> Provenance {
        Provenance::generated("offset_curve", self.version())
    }
}

/// Simple parallel offset implementation for geo LineString
pub fn offset_linestring_simple(line: &LineString<f64>, distance: f64) -> Result<LineString<f64>, GeometryError> {
    let coords: Vec<Coord<f64>> = line.0.iter().cloned().collect();
    if coords.len() < 2 {
        return Err(GeometryError::InvalidInput("LineString must have at least 2 points".to_string()));
    }

    let mut offset_coords = Vec::with_capacity(coords.len());
    
    for i in 0..coords.len() {
        let p = coords[i];
        
        // Calculate normal vector
        let (nx, ny) = if i == 0 {
            // First point - use first segment
            let dx = coords[1].x - coords[0].x;
            let dy = coords[1].y - coords[0].y;
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-12 {
                return Err(GeometryError::InvalidInput("Zero-length segment".to_string()));
            }
            (-dy / len, dx / len)
        } else if i == coords.len() - 1 {
            // Last point - use last segment
            let n = coords.len() - 1;
            let dx = coords[n].x - coords[n - 1].x;
            let dy = coords[n].y - coords[n - 1].y;
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-12 {
                return Err(GeometryError::InvalidInput("Zero-length segment".to_string()));
            }
            (-dy / len, dx / len)
        } else {
            // Interior point - average of adjacent segments
            let dx1 = coords[i].x - coords[i - 1].x;
            let dy1 = coords[i].y - coords[i - 1].y;
            let len1 = (dx1 * dx1 + dy1 * dy1).sqrt();
            
            let dx2 = coords[i + 1].x - coords[i].x;
            let dy2 = coords[i + 1].y - coords[i].y;
            let len2 = (dx2 * dx2 + dy2 * dy2).sqrt();
            
            if len1 < 1e-12 || len2 < 1e-12 {
                return Err(GeometryError::InvalidInput("Zero-length segment".to_string()));
            }
            
            let nx1 = -dy1 / len1;
            let ny1 = dx1 / len1;
            let nx2 = -dy2 / len2;
            let ny2 = dx2 / len2;
            
            // Average the normals
            let nx = (nx1 + nx2) / 2.0;
            let ny = (ny1 + ny2) / 2.0;
            let len = (nx * nx + ny * ny).sqrt();
            if len < 1e-12 {
                return Err(GeometryError::InvalidInput("Degenerate normal".to_string()));
            }
            (nx / len, ny / len)
        };
        
        offset_coords.push(Coord {
            x: p.x + nx * distance,
            y: p.y + ny * distance,
        });
    }
    
    Ok(LineString::new(offset_coords))
}

/// Offset an EngineeringLineString
pub fn offset_linestring(line: &EngineeringLineString, distance: f64, _tolerance: f64) -> Result<EngineeringLineString, GeometryError> {
    let coords: Vec<Point2D> = line.coords.iter().filter_map(|p| p.as_2d()).collect();
    let geo_line = LineString::new(coords.into_iter().map(|p| Coord { x: p.x, y: p.y }).collect());
    
    let offset = offset_linestring_simple(&geo_line, distance)?;
    
    let new_coords: Vec<Point2D> = offset.coords()
        .map(|c| Point2D::new(c.x, c.y))
        .collect();
    
    Ok(EngineeringLineString::new_2d(new_coords, line.crs.clone()))
}

/// Offset a Polygon (creates parallel polygon using buffer)
pub fn offset_polygon(poly: &EngineeringPolygon, distance: f64, _tolerance: f64) -> Result<EngineeringPolygon, GeometryError> {
    // Positive distance = outward offset, negative = inward
    let geo_poly = super::boolean::to_geo_polygon(poly)?;
    let buffered = geo_poly.buffer(distance);
    // buffer returns MultiPolygon, handle both cases
    let result = match buffered {
        geo::MultiPolygon(polys) if polys.len() == 1 => {
            // Single polygon result
            super::boolean::from_geo_geometry(Geometry::Polygon(polys.into_iter().next().unwrap()), poly.crs.clone())
        }
        geo::MultiPolygon(polys) => {
            // MultiPolygon result - return first polygon or create a multipolygon
            if let Some(first) = polys.into_iter().next() {
                super::boolean::from_geo_geometry(Geometry::Polygon(first), poly.crs.clone())
            } else {
                return Err(GeometryError::ComputationFailed("Buffer produced empty result".to_string()));
            }
        }
    };
    result.and_then(|g| g.as_any().downcast_ref::<EngineeringPolygon>()
        .map(|b| b.clone())
        .ok_or(GeometryError::ComputationFailed("Buffer produced non-polygon".to_string())))
}

/// Offset curve (alias for offset_linestring)
pub fn offset_curve(line: &EngineeringLineString, distance: f64, tolerance: f64) -> Result<EngineeringLineString, GeometryError> {
    offset_linestring(line, distance, tolerance)
}

/// Offset with miter limit (for sharp corners)
pub fn offset_with_miter_limit(line: &EngineeringLineString, distance: f64, _miter_limit: f64, tolerance: f64) -> Result<EngineeringLineString, GeometryError> {
    // geo crate doesn't directly support miter limit
    // Fall back to standard offset
    offset_linestring(line, distance, tolerance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::*;
    use crate::geometries::*;

    #[test]
    fn offset_parallel_line() {
        let line = EngineeringLineString::new_2d(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
        ], CrsRef::wgs84());

        let offset = offset_linestring(&line, 1.0, 1e-6).unwrap();

        // Should be parallel line at y=1
        let coords: Vec<Point2D> = offset.coords.iter().filter_map(|p| p.as_2d()).collect();
        assert!((coords[0].y - 1.0).abs() < 1e-6);
        assert!((coords[1].y - 1.0).abs() < 1e-6);
    }

    #[test]
    fn offset_negative() {
        let line = EngineeringLineString::new_2d(vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 0.0),
        ], CrsRef::wgs84());

        let offset = offset_linestring(&line, -1.0, 1e-6).unwrap();

        let coords: Vec<Point2D> = offset.coords.iter().filter_map(|p| p.as_2d()).collect();
        assert!((coords[0].y + 1.0).abs() < 1e-6);
    }
}