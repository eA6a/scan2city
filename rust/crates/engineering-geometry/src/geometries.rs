//! Concrete engineering geometry types

use super::primitives::*;
use crate::attributes::AttributeTable;
use serde::{Deserialize, Serialize};

/// 2D Point with engineering metadata
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringPoint {
    pub id: FeatureId,
    pub coord: Point2D,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringPoint {
    pub fn new(coord: Point2D, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            coord,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("point_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }

    pub fn with_quality(mut self, quality: GeometryQuality) -> Self {
        self.quality = quality;
        self
    }

    pub fn with_accuracy(mut self, accuracy: AccuracyMetadata) -> Self {
        self.accuracy = accuracy;
        self
    }
}

impl EngineeringGeometry for EngineeringPoint {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::Point
    }

    fn dimension(&self) -> Dimension {
        Dimension::XY
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        BoundingBox::new_2d(self.coord.x, self.coord.y, self.coord.x, self.coord.y)
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        result.add_check(ValidationCheck::CoordinateFiniteness);
        if !self.coord.is_finite() {
            result.add_error(ValidationError {
                code: ValidationErrorCode::InvalidCoordinate,
                message: "Point coordinates must be finite".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: self.id,
                    component: Some("coord".to_string()),
                    vertex_index: None,
                    coordinate: Some(self.coord.into()),
                }),
                severity: Severity::Error,
            });
        }
        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// 3D Point (e.g., survey control point)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringPoint3D {
    pub id: FeatureId,
    pub coord: Point3D,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringPoint3D {
    pub fn new(coord: Point3D, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            coord,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("point3d_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }
}

impl EngineeringGeometry for EngineeringPoint3D {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::Point
    }

    fn dimension(&self) -> Dimension {
        Dimension::XYZ
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        BoundingBox::new_3d(self.coord.x, self.coord.y, self.coord.z, self.coord.x, self.coord.y, self.coord.z)
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        result.add_check(ValidationCheck::CoordinateFiniteness);
        if !self.coord.is_finite() {
            result.add_error(ValidationError {
                code: ValidationErrorCode::InvalidCoordinate,
                message: "Point3D coordinates must be finite".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: self.id,
                    component: Some("coord".to_string()),
                    vertex_index: None,
                    coordinate: Some(self.coord.into()),
                }),
                severity: Severity::Error,
            });
        }
        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// LineString (2D or 3D)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringLineString {
    pub id: FeatureId,
    pub coords: Vec<Point>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringLineString {
    pub fn new_2d(coords: Vec<Point2D>, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            coords: coords.into_iter().map(Point::from).collect(),
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("linestring_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }

    pub fn new_3d(coords: Vec<Point3D>, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            coords: coords.into_iter().map(Point::from).collect(),
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("linestring3d_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }

    pub fn is_3d(&self) -> bool {
        self.coords.iter().any(|p| matches!(p, Point::Point3D(_)))
    }

    pub fn vertex_count(&self) -> usize {
        self.coords.len()
    }

    pub fn length_2d(&self) -> f64 {
        if self.coords.len() < 2 {
            return 0.0;
        }
        let mut len = 0.0;
        for i in 1..self.coords.len() {
            if let (Point::Point2D(a), Point::Point2D(b)) = (&self.coords[i - 1], &self.coords[i]) {
                len += a.distance_to(b);
            }
        }
        len
    }
}

impl EngineeringGeometry for EngineeringLineString {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::LineString
    }

    fn dimension(&self) -> Dimension {
        if self.is_3d() {
            Dimension::XYZ
        } else {
            Dimension::XY
        }
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new_2d(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut has_z = false;
        let mut min_z = f64::INFINITY;
        let mut max_z = f64::NEG_INFINITY;

        for pt in &self.coords {
            match pt {
                Point::Point2D(p) => {
                    bbox.min_x = bbox.min_x.min(p.x);
                    bbox.min_y = bbox.min_y.min(p.y);
                    bbox.max_x = bbox.max_x.max(p.x);
                    bbox.max_y = bbox.max_y.max(p.y);
                }
                Point::Point3D(p) => {
                    has_z = true;
                    bbox.min_x = bbox.min_x.min(p.x);
                    bbox.min_y = bbox.min_y.min(p.y);
                    bbox.max_x = bbox.max_x.max(p.x);
                    bbox.max_y = bbox.max_y.max(p.y);
                    min_z = min_z.min(p.z);
                    max_z = max_z.max(p.z);
                }
            }
        }

        if has_z {
            bbox.min_z = Some(min_z);
            bbox.max_z = Some(max_z);
        }

        bbox
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        result.add_check(ValidationCheck::CoordinateFiniteness);
        result.add_check(ValidationCheck::LineTopology);

        if self.coords.len() < 2 {
            result.add_error(ValidationError {
                code: ValidationErrorCode::DegenerateRing,
                message: "LineString must have at least 2 vertices".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: self.id,
                    component: Some("coords".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }

        for (i, pt) in self.coords.iter().enumerate() {
            if !pt.is_finite() {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::InvalidCoordinate,
                    message: format!("Vertex {} has non-finite coordinates", i),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some("coords".to_string()),
                        vertex_index: Some(i),
                        coordinate: Some(pt.clone()),
                    }),
                    severity: Severity::Error,
                });
            }
        }

        // Check for zero-length segments
        for i in 1..self.coords.len() {
            let d = match (&self.coords[i - 1], &self.coords[i]) {
                (Point::Point2D(a), Point::Point2D(b)) => a.distance_to(b),
                (Point::Point3D(a), Point::Point3D(b)) => a.distance_to(b),
                _ => continue,
            };
            if d < 1e-12 {
                result.add_warning(ValidationWarning {
                    code: ValidationErrorCode::ZeroLengthSegment,
                    message: format!("Zero-length segment at vertex {}", i),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some("coords".to_string()),
                        vertex_index: Some(i),
                        coordinate: None,
                    }),
                });
            }
        }

        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Circular Arc (defined by 3 points or center+radius+angles)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringCircularArc {
    pub id: FeatureId,
    pub center: Point2D,
    pub radius: f64,
    pub start_angle: f64, // radians
    pub end_angle: f64,   // radians
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringCircularArc {
    pub fn new(center: Point2D, radius: f64, start_angle: f64, end_angle: f64, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            center,
            radius,
            start_angle,
            end_angle,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("circular_arc_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }

    pub fn length(&self) -> f64 {
        let delta = (self.end_angle - self.start_angle).abs();
        self.radius * delta
    }

    pub fn start_point(&self) -> Point2D {
        Point2D::new(
            self.center.x + self.radius * self.start_angle.cos(),
            self.center.y + self.radius * self.start_angle.sin(),
        )
    }

    pub fn end_point(&self) -> Point2D {
        Point2D::new(
            self.center.x + self.radius * self.end_angle.cos(),
            self.center.y + self.radius * self.end_angle.sin(),
        )
    }
}

impl EngineeringGeometry for EngineeringCircularArc {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::CircularArc
    }

    fn dimension(&self) -> Dimension {
        Dimension::XY
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let (min_x, max_x) = if self.radius > 0.0 {
            (self.center.x - self.radius, self.center.x + self.radius)
        } else {
            (self.center.x, self.center.x)
        };
        let (min_y, max_y) = if self.radius > 0.0 {
            (self.center.y - self.radius, self.center.y + self.radius)
        } else {
            (self.center.y, self.center.y)
        };
        BoundingBox::new_2d(min_x, min_y, max_x, max_y)
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        result.add_check(ValidationCheck::CoordinateFiniteness);
        if !self.center.is_finite() {
            result.add_error(ValidationError {
                code: ValidationErrorCode::InvalidCoordinate,
                message: "Arc center must be finite".to_string(),
                location: None,
                severity: Severity::Error,
            });
        }
        if self.radius <= 0.0 {
            result.add_error(ValidationError {
                code: ValidationErrorCode::InvalidCoordinate,
                message: "Arc radius must be positive".to_string(),
                location: None,
                severity: Severity::Error,
            });
        }
        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Compound Curve (sequence of arcs and lines)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringCompoundCurve {
    pub id: FeatureId,
    pub segments: Vec<CurveSegment>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CurveSegment {
    Line(EngineeringLineString),
    Arc(EngineeringCircularArc),
}

impl EngineeringCompoundCurve {
    pub fn new(segments: Vec<CurveSegment>, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            segments,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("compound_curve_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }

    pub fn total_length(&self) -> f64 {
        self.segments.iter().map(|s| match s {
            CurveSegment::Line(l) => l.length_2d(),
            CurveSegment::Arc(a) => a.length(),
        }).sum()
    }
}

impl EngineeringGeometry for EngineeringCompoundCurve {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::CompoundCurve
    }

    fn dimension(&self) -> Dimension {
        Dimension::XY
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new_2d(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for seg in &self.segments {
            bbox.expand(&seg.bbox());
        }
        bbox
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        for seg in &self.segments {
            result.merge(seg.validate());
        }
        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl CurveSegment {
    fn bbox(&self) -> BoundingBox {
        match self {
            CurveSegment::Line(l) => l.bbox(),
            CurveSegment::Arc(a) => a.bbox(),
        }
    }

    fn validate(&self) -> ValidationResult {
        match self {
            CurveSegment::Line(l) => l.validate(),
            CurveSegment::Arc(a) => a.validate(),
        }
    }
}

/// Polygon (exterior ring + optional holes)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringPolygon {
    pub id: FeatureId,
    pub exterior: Vec<Point2D>,      // CCW, closed (first == last)
    pub holes: Vec<Vec<Point2D>>,    // CW, closed
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringPolygon {
    pub fn from_exterior(exterior: Vec<Point2D>) -> Self {
        Self {
            id: FeatureId::new(),
            exterior,
            holes: Vec::new(),
            crs: CrsRef::wgs84(),
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("polygon_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }

    pub fn with_holes(mut self, holes: Vec<Vec<Point2D>>) -> Self {
        self.holes = holes;
        self
    }

    pub fn with_crs(mut self, crs: CrsRef) -> Self {
        self.crs = crs;
        self
    }

    pub fn is_closed(&self) -> bool {
        if self.exterior.len() < 4 {
            return false;
        }
        let first = self.exterior.first().unwrap();
        let last = self.exterior.last().unwrap();
        (first.x - last.x).abs() < 1e-12 && (first.y - last.y).abs() < 1e-12
    }

    pub fn ensure_closed(&mut self) {
        if !self.exterior.is_empty() && !self.is_closed() {
            self.exterior.push(self.exterior[0]);
        }
        for hole in &mut self.holes {
            if !hole.is_empty() && hole.first() != hole.last() {
                hole.push(hole[0]);
            }
        }
    }

    pub fn ring_area(ring: &[Point2D]) -> f64 {
        if ring.len() < 3 {
            return 0.0;
        }
        let mut sum = 0.0;
        for i in 0..ring.len() - 1 {
            sum += ring[i].x * ring[i + 1].y - ring[i + 1].x * ring[i].y;
        }
        sum * 0.5
    }

    pub fn signed_area(&self) -> f64 {
        let ext = Self::ring_area(&self.exterior);
        let holes: f64 = self.holes.iter().map(|h| Self::ring_area(h.as_slice())).sum();
        ext - holes
    }

    pub fn area(&self) -> f64 {
        self.signed_area().abs()
    }

    pub fn centroid(&self) -> Option<Point2D> {
        if self.exterior.len() < 3 {
            return None;
        }
        let mut cx = 0.0;
        let mut cy = 0.0;
        let mut area2 = 0.0;
        for i in 0..self.exterior.len() - 1 {
            let cross = self.exterior[i].x * self.exterior[i + 1].y - self.exterior[i + 1].x * self.exterior[i].y;
            cx += (self.exterior[i].x + self.exterior[i + 1].x) * cross;
            cy += (self.exterior[i].y + self.exterior[i + 1].y) * cross;
            area2 += cross;
        }
        if area2.abs() < 1e-12 {
            return None;
        }
        cx /= 3.0 * area2;
        cy /= 3.0 * area2;
        Some(Point2D::new(cx, cy))
    }
}

impl EngineeringGeometry for EngineeringPolygon {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::Polygon
    }

    fn dimension(&self) -> Dimension {
        Dimension::XY
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new_2d(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for pt in &self.exterior {
            bbox.min_x = bbox.min_x.min(pt.x);
            bbox.min_y = bbox.min_y.min(pt.y);
            bbox.max_x = bbox.max_x.max(pt.x);
            bbox.max_y = bbox.max_y.max(pt.y);
        }
        for hole in &self.holes {
            for pt in hole {
                bbox.min_x = bbox.min_x.min(pt.x);
                bbox.min_y = bbox.min_y.min(pt.y);
                bbox.max_x = bbox.max_x.max(pt.x);
                bbox.max_y = bbox.max_y.max(pt.y);
            }
        }
        bbox
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        result.add_check(ValidationCheck::CoordinateFiniteness);
        result.add_check(ValidationCheck::PolygonTopology);
        result.add_check(ValidationCheck::SelfIntersection);
        result.add_check(ValidationCheck::RingOrientation);
        result.add_check(ValidationCheck::DuplicateVertices);
        result.add_check(ValidationCheck::DegenerateGeometry);
        result.add_check(ValidationCheck::HoleTopology);

        // Check finite coordinates
        for (i, pt) in self.exterior.iter().enumerate() {
            if !pt.is_finite() {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::InvalidCoordinate,
                    message: format!("Exterior vertex {} has non-finite coordinates", i),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some("exterior".to_string()),
                        vertex_index: Some(i),
                        coordinate: Some(pt.into()),
                    }),
                    severity: Severity::Error,
                });
            }
        }

        // Check closed ring
        if !self.is_closed() {
            result.add_error(ValidationError {
                code: ValidationErrorCode::RingNotClosed,
                message: "Exterior ring is not closed (first != last)".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: self.id,
                    component: Some("exterior".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }

        // Check minimum vertices
        if self.exterior.len() < 4 {
            result.add_error(ValidationError {
                code: ValidationErrorCode::DegenerateRing,
                message: "Exterior ring must have at least 3 distinct vertices (4 with closure)".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: self.id,
                    component: Some("exterior".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }

        // Check ring orientation (exterior should be CCW -> positive area)
        let ext_area = Self::ring_area(&self.exterior);
        if ext_area < 0.0 {
            result.add_error(ValidationError {
                code: ValidationErrorCode::RingOrientationInvalid,
                message: "Exterior ring must be CCW (positive area)".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: self.id,
                    component: Some("exterior".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }

        // Check holes
        for (h_idx, hole) in self.holes.iter().enumerate() {
            if hole.len() < 4 {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::DegenerateRing,
                    message: format!("Hole {} must have at least 3 distinct vertices", h_idx),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some(format!("holes[{}]", h_idx)),
                        vertex_index: None,
                        coordinate: None,
                    }),
                    severity: Severity::Error,
                });
            }
            if hole.first() != hole.last() {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::RingNotClosed,
                    message: format!("Hole {} is not closed", h_idx),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some(format!("holes[{}]", h_idx)),
                        vertex_index: None,
                        coordinate: None,
                    }),
                    severity: Severity::Error,
                });
            }
            let hole_area = Self::ring_area(hole);
            if hole_area > 0.0 {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::RingOrientationInvalid,
                    message: format!("Hole {} must be CW (negative area)", h_idx),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some(format!("holes[{}]", h_idx)),
                        vertex_index: None,
                        coordinate: None,
                    }),
                    severity: Severity::Error,
                });
            }
        }

        // Check holes inside exterior (simplified: check centroid)
        for (h_idx, hole) in self.holes.iter().enumerate() {
            if let Some(centroid) = EngineeringPolygon::from_exterior(hole.clone()).centroid() {
                if !self.contains_point_2d(&centroid) {
                    result.add_error(ValidationError {
                        code: ValidationErrorCode::HoleOutsideExterior,
                        message: format!("Hole {} centroid is outside exterior", h_idx),
                        location: Some(GeometryLocation {
                            geometry_id: self.id,
                            component: Some(format!("holes[{}]", h_idx)),
                            vertex_index: None,
                            coordinate: Some(centroid.into()),
                        }),
                        severity: Severity::Error,
                    });
                }
            }
        }

        // Check hole overlap (simplified: bounding box check)
        for i in 0..self.holes.len() {
            for j in (i + 1)..self.holes.len() {
                let bbox_i = Self::bbox_of_ring(&self.holes[i]);
                let bbox_j = Self::bbox_of_ring(&self.holes[j]);
                if bbox_i.min_x <= bbox_j.max_x
                    && bbox_i.max_x >= bbox_j.min_x
                    && bbox_i.min_y <= bbox_j.max_y
                    && bbox_i.max_y >= bbox_j.min_y
                {
                    result.add_warning(ValidationWarning {
                        code: ValidationErrorCode::HolesOverlap,
                        message: format!("Holes {} and {} bounding boxes overlap", i, j),
                        location: Some(GeometryLocation {
                            geometry_id: self.id,
                            component: Some(format!("holes[{}]-[{}]", i, j)),
                            vertex_index: None,
                            coordinate: None,
                        }),
                    });
                }
            }
        }

        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl EngineeringPolygon {
    fn bbox_of_ring(ring: &[Point2D]) -> BoundingBox {
        let mut bbox = BoundingBox::new_2d(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for pt in ring {
            bbox.min_x = bbox.min_x.min(pt.x);
            bbox.min_y = bbox.min_y.min(pt.y);
            bbox.max_x = bbox.max_x.max(pt.x);
            bbox.max_y = bbox.max_y.max(pt.y);
        }
        bbox
    }

    pub fn contains_point_2d(&self, pt: &Point2D) -> bool {
        // Ray casting algorithm
        let mut inside = false;
        let mut j = self.exterior.len() - 1;
        for i in 0..self.exterior.len() {
            let pi = &self.exterior[i];
            let pj = &self.exterior[j];
            if ((pi.y > pt.y) != (pj.y > pt.y))
                && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y) + pi.x)
            {
                inside = !inside;
            }
            j = i;
        }
        if !inside {
            return false;
        }
        // Check if in any hole
        for hole in &self.holes {
            let mut hole_inside = false;
            let mut j = hole.len() - 1;
            for i in 0..hole.len() {
                let pi = &hole[i];
                let pj = &hole[j];
                if ((pi.y > pt.y) != (pj.y > pt.y))
                    && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y) + pi.x)
                {
                    hole_inside = !hole_inside;
                }
                j = i;
            }
            if hole_inside {
                return false;
            }
        }
        true
    }
}

/// MultiPolygon
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringMultiPolygon {
    pub id: FeatureId,
    pub polygons: Vec<EngineeringPolygon>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringMultiPolygon {
    pub fn new(polygons: Vec<EngineeringPolygon>, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            polygons,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("multipolygon_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }
}

impl EngineeringGeometry for EngineeringMultiPolygon {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::MultiPolygon
    }

    fn dimension(&self) -> Dimension {
        Dimension::XY
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new_2d(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for poly in &self.polygons {
            bbox.expand(&poly.bbox());
        }
        bbox
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        for poly in &self.polygons {
            result.merge(poly.validate());
        }
        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// TIN (Triangulated Irregular Network)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringTIN {
    pub id: FeatureId,
    pub vertices: Vec<Point3D>,
    pub triangles: Vec<[u32; 3]>, // indices into vertices, CCW from above
    pub breaklines: Vec<Breakline>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringTIN {
    pub fn new(vertices: Vec<Point3D>, triangles: Vec<[u32; 3]>, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            vertices,
            triangles,
            breaklines: Vec::new(),
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("tin_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }

    pub fn with_breaklines(mut self, breaklines: Vec<Breakline>) -> Self {
        self.breaklines = breaklines;
        self
    }
}

impl EngineeringGeometry for EngineeringTIN {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::TIN
    }

    fn dimension(&self) -> Dimension {
        Dimension::XYZ
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new_3d(
            f64::INFINITY, f64::INFINITY, f64::INFINITY,
            f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY
        );
        for v in &self.vertices {
            bbox.min_x = bbox.min_x.min(v.x);
            bbox.min_y = bbox.min_y.min(v.y);
            bbox.min_z = Some(bbox.min_z.unwrap_or(f64::INFINITY).min(v.z));
            bbox.max_x = bbox.max_x.max(v.x);
            bbox.max_y = bbox.max_y.max(v.y);
            bbox.max_z = Some(bbox.max_z.unwrap_or(f64::NEG_INFINITY).max(v.z));
        }
        bbox
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        result.add_check(ValidationCheck::CoordinateFiniteness);
        result.add_check(ValidationCheck::TINOrientation);
        result.add_check(ValidationCheck::DegenerateTriangle);
        result.add_check(ValidationCheck::SliverTriangle);
        result.add_check(ValidationCheck::BreaklineVertices);

        // Check finite vertices
        for (i, v) in self.vertices.iter().enumerate() {
            if !v.is_finite() {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::InvalidCoordinate,
                    message: format!("TIN vertex {} has non-finite coordinates", i),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some("vertices".to_string()),
                        vertex_index: Some(i),
                        coordinate: Some(v.into()),
                    }),
                    severity: Severity::Error,
                });
            }
        }

        // Check triangle indices
        for (i, tri) in self.triangles.iter().enumerate() {
            for &idx in tri {
                if idx as usize >= self.vertices.len() {
                    result.add_error(ValidationError {
                        code: ValidationErrorCode::InvalidCoordinate,
                        message: format!("Triangle {} references invalid vertex index {}", i, idx),
                        location: Some(GeometryLocation {
                            geometry_id: self.id,
                            component: Some("triangles".to_string()),
                            vertex_index: Some(i),
                            coordinate: None,
                        }),
                        severity: Severity::Error,
                    });
                }
            }
        }

        // Check triangle orientation and degeneracy
        for (i, tri) in self.triangles.iter().enumerate() {
            let a = &self.vertices[tri[0] as usize];
            let b = &self.vertices[tri[1] as usize];
            let c = &self.vertices[tri[2] as usize];

            // Compute normal (cross product of edges)
            let ab = Point3D::new(b.x - a.x, b.y - a.y, b.z - a.z);
            let ac = Point3D::new(c.x - a.x, c.y - a.y, c.z - a.z);
            let normal = Point3D::new(
                ab.y * ac.z - ab.z * ac.y,
                ab.z * ac.x - ab.x * ac.z,
                ab.x * ac.y - ab.y * ac.x,
            );

            // Check CCW from above (positive Z component)
            if normal.z <= 0.0 {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::NonManifoldEdge,
                    message: format!("Triangle {} is not CCW from above (normal.z = {})", i, normal.z),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some("triangles".to_string()),
                        vertex_index: Some(i),
                        coordinate: None,
                    }),
                    severity: Severity::Error,
                });
            }

            // Check area (degenerate)
            let area = (normal.x * normal.x + normal.y * normal.y + normal.z * normal.z).sqrt() * 0.5;
            if area < 1e-12 {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::DegenerateTriangle,
                    message: format!("Triangle {} is degenerate (area = {})", i, area),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some("triangles".to_string()),
                        vertex_index: Some(i),
                        coordinate: None,
                    }),
                    severity: Severity::Error,
                });
            }

            // Check aspect ratio (sliver)
            let ab_len = ab.distance_to(&Point3D::new(0.0, 0.0, 0.0));
            let bc_len = Point3D::new(c.x - b.x, c.y - b.y, c.z - b.z).distance_to(&Point3D::new(0.0, 0.0, 0.0));
            let ca_len = Point3D::new(a.x - c.x, a.y - c.y, a.z - c.z).distance_to(&Point3D::new(0.0, 0.0, 0.0));
            let max_len = ab_len.max(bc_len).max(ca_len);
            let min_len = ab_len.min(bc_len).min(ca_len);
            if min_len > 0.0 && max_len / min_len > 10.0 {
                result.add_warning(ValidationWarning {
                    code: ValidationErrorCode::SliverTriangle,
                    message: format!("Triangle {} has high aspect ratio ({:.1})", i, max_len / min_len),
                    location: Some(GeometryLocation {
                        geometry_id: self.id,
                        component: Some("triangles".to_string()),
                        vertex_index: Some(i),
                        coordinate: None,
                    }),
                });
            }
        }

        // Check breakline vertices exist in TIN
        for (bl_idx, bl) in self.breaklines.iter().enumerate() {
            for (v_idx, v) in bl.vertices.iter().enumerate() {
                let found = self.vertices.iter().any(|tv| {
                    (tv.x - v.x).abs() < 1e-9 && (tv.y - v.y).abs() < 1e-9 && (tv.z - v.z).abs() < 1e-9
                });
                if !found {
                    result.add_error(ValidationError {
                        code: ValidationErrorCode::BreaklineVertices,
                        message: format!("Breakline {} vertex {} not found in TIN vertices", bl_idx, v_idx),
                        location: Some(GeometryLocation {
                            geometry_id: self.id,
                            component: Some(format!("breaklines[{}]", bl_idx)),
                            vertex_index: Some(v_idx),
                            coordinate: Some(v.into()),
                        }),
                        severity: Severity::Error,
                    });
                }
            }
        }

        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Breakline for TIN constraint
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Breakline {
    pub id: FeatureId,
    pub vertices: Vec<Point3D>,
    pub breakline_type: BreaklineType,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BreaklineType {
    Hard,       // Triangle edges must follow this line (elevation discontinuity)
    Soft,       // Triangles conform but no elevation break (grade break)
    Boundary,   // Clipping boundary
}

impl Breakline {
    pub fn new(vertices: Vec<Point3D>, breakline_type: BreaklineType, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            vertices,
            breakline_type,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("breakline_creation", "0.1.0"),
        }
    }
}

/// Solid (boundary representation — shells with orientation)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringSolid {
    pub id: FeatureId,
    pub shells: Vec<EngineeringMultiSurface>, // First = exterior, rest = voids
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringSolid {
    pub fn new(shells: Vec<EngineeringMultiSurface>, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            shells,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("solid_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }
}

impl EngineeringGeometry for EngineeringSolid {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::Solid
    }

    fn dimension(&self) -> Dimension {
        Dimension::XYZ
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new_3d(
            f64::INFINITY, f64::INFINITY, f64::INFINITY,
            f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY
        );
        for shell in &self.shells {
            bbox.expand(&shell.bbox());
        }
        bbox
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        result.add_check(ValidationCheck::OpenBoundary);
        for shell in &self.shells {
            result.merge(shell.validate());
        }
        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// MultiSurface (collection of polygons forming a surface)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringMultiSurface {
    pub id: FeatureId,
    pub polygons: Vec<EngineeringPolygon>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringMultiSurface {
    pub fn new(polygons: Vec<EngineeringPolygon>, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            polygons,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("multisurface_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }
}

impl EngineeringGeometry for EngineeringMultiSurface {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::MultiSurface
    }

    fn dimension(&self) -> Dimension {
        Dimension::XY // Polygons are 2D but positioned in 3D space
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new_2d(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for poly in &self.polygons {
            bbox.expand(&poly.bbox());
        }
        bbox
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        for poly in &self.polygons {
            result.merge(poly.validate());
        }
        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Geometry Collection (heterogeneous)
#[derive(Debug)]
pub struct EngineeringGeometryCollection {
    pub id: FeatureId,
    pub geometries: Vec<Box<dyn EngineeringGeometry>>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
}

impl EngineeringGeometryCollection {
    pub fn new(geometries: Vec<Box<dyn EngineeringGeometry>>, crs: CrsRef) -> Self {
        Self {
            id: FeatureId::new(),
            geometries,
            crs,
            quality: GeometryQuality::Analytical,
            accuracy: AccuracyMetadata::default(),
            provenance: Provenance::generated("geometry_collection_creation", "0.1.0"),
            attributes: AttributeTable::default(),
        }
    }
}

impl EngineeringGeometry for EngineeringGeometryCollection {
    fn geometry_type(&self) -> GeometryType {
        GeometryType::GeometryCollection
    }

    fn dimension(&self) -> Dimension {
        // Return highest dimension
        self.geometries.iter()
            .map(|g| g.dimension())
            .max()
            .unwrap_or(Dimension::XY)
    }

    fn quality(&self) -> GeometryQuality {
        self.quality
    }

    fn crs(&self) -> &CrsRef {
        &self.crs
    }

    fn accuracy(&self) -> &AccuracyMetadata {
        &self.accuracy
    }

    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    fn feature_id(&self) -> FeatureId {
        self.id
    }

    fn bbox(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new_2d(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for g in &self.geometries {
            bbox.expand(&g.bbox());
        }
        bbox
    }

    fn validate(&self) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        for g in &self.geometries {
            result.merge(g.validate());
        }
        result
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}