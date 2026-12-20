//! Parcel engineering: subdivision, lot layout, easements, setbacks

use crate::primitives::*;
use engineering_geometry::primitives::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Parcel subdivision engine
pub struct SubdivisionEngine;

impl SubdivisionEngine {
    /// Subdivide a parcel into lots by area
    pub fn subdivide_by_area(
        parcel: &ParcelPolygon,
        min_lot_area: f64,
        target_lot_area: f64,
        frontage: f64,
        depth: f64,
    ) -> Result<Vec<ParcelPolygon>, ParcelError> {
        let lots = Self::create_lots_grid(parcel, min_lot_area, target_lot_area, frontage, depth)?;
        Ok(lots)
    }

    /// Create lots in a grid pattern within parcel boundary
    fn create_lots_grid(
        parcel: &ParcelPolygon,
        min_lot_area: f64,
        _target_lot_area: f64,
        frontage: f64,
        depth: f64,
    ) -> Result<Vec<ParcelPolygon>, ParcelError> {
        if !(frontage > 0.0 && depth > 0.0) {
            return Err(ParcelError::InvalidSubdivision(format!("lot size {frontage} x {depth}")));
        }
        let (min_x, min_y, max_x, max_y) = Self::bounding_box(&parcel.exterior);
        
        let mut lots = Vec::new();
        let mut x = min_x;
        
        while x + frontage <= max_x {
            let mut y = min_y;
            while y + depth <= max_y {
                let lot_exterior = vec![
                    Point3DElevation::new(x, y, 0.0),
                    Point3DElevation::new(x + frontage, y, 0.0),
                    Point3DElevation::new(x + frontage, y + depth, 0.0),
                    Point3DElevation::new(x, y + depth, 0.0),
                    Point3DElevation::new(x, y, 0.0),
                ];
                
                if Self::inside(&lot_exterior, parcel) {
                    let area = frontage * depth;
                    if area >= min_lot_area {
                        lots.push(ParcelPolygon {
                            id: FeatureId::new(),
                            exterior: lot_exterior,
                            holes: vec![],
                            area,
                            parcel_type: ParcelType::Residential,
                            zoning: "R1".to_string(),
                            setbacks: SetbackRequirements::default(),
                        });
                    }
                }
                
                y += depth;
            }
            x += frontage;
        }
        
        Ok(lots)
    }

    fn bounding_box(polygon: &[Point3DElevation]) -> (f64, f64, f64, f64) {
        let min_x = polygon.iter().map(|p| p.easting).fold(f64::INFINITY, f64::min);
        let max_x = polygon.iter().map(|p| p.easting).fold(f64::NEG_INFINITY, f64::max);
        let min_y = polygon.iter().map(|p| p.northing).fold(f64::INFINITY, f64::min);
        let max_y = polygon.iter().map(|p| p.northing).fold(f64::NEG_INFINITY, f64::max);
        (min_x, min_y, max_x, max_y)
    }

    /// Whether the whole lot lies in the parcel and outside its holes.
    fn inside(lot: &[Point3DElevation], parcel: &ParcelPolygon) -> bool {
        use geo::{Area, BooleanOps};
        let ring = |r: &[Point3DElevation]| geo::LineString::from(r.iter().map(|p| (p.easting, p.northing)).collect::<Vec<_>>());
        let lot = geo::Polygon::new(ring(lot), vec![]);
        let parcel = geo::Polygon::new(ring(&parcel.exterior), parcel.holes.iter().map(|h| ring(h)).collect());
        let area = lot.unsigned_area();
        lot.intersection(&parcel).unsigned_area() >= area * (1.0 - 1e-9)
    }

    /// Subdivide by frontage along a road
    pub fn subdivide_by_frontage(
        parcel: &ParcelPolygon,
        road_edge: &[Point3DElevation],
        min_frontage: f64,
        min_depth: f64,
        min_area: f64,
    ) -> Result<Vec<ParcelPolygon>, ParcelError> {
        // Find parcel edges adjacent to road
        let road_adjacent_edges = Self::find_road_edges(&parcel.exterior, road_edge)?;
        
        let mut lots = Vec::new();
        for edge in road_adjacent_edges {
            let edge_lots = Self::subdivide_edge(&edge, min_frontage, min_depth, min_area, &parcel)?;
            lots.extend(edge_lots);
        }
        
        Ok(lots)
    }

    /// Buildable area of a convex parcel: each side moved in by its own setback.
    ///
    /// `front_edge` is the side on the street, from `exterior[front_edge]` to the next point.
    /// Sides facing it are the rear; left and right are as seen from the street. The corner
    /// setback is not applied. An empty result means nothing is left to build on.
    pub fn building_envelope(
        parcel: &ParcelPolygon,
        setbacks: &SetbackRequirements,
        front_edge: usize,
    ) -> Result<Vec<Point3DElevation>, ParcelError> {
        let ring = Self::open_ring(&parcel.exterior)?;
        let n = ring.len();
        if front_edge >= n {
            return Err(ParcelError::InvalidGeometry(format!("no side {front_edge}")));
        }
        let o = Self::signed_area(&ring).signum();
        let dir = |i: usize| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let (dx, dy) = (b.easting - a.easting, b.northing - a.northing);
            let len = dx.hypot(dy);
            (dx / len, dy / len)
        };
        let cross = |a: (f64, f64), b: (f64, f64)| a.0 * b.1 - a.1 * b.0;
        if (0..n).any(|i| o * cross(dir(i), dir((i + 1) % n)) < -1e-9) {
            return Err(ParcelError::InvalidGeometry("setbacks are implemented for convex parcels only".to_string()));
        }
        let front = dir(front_edge);
        let mut envelope = ring.clone();
        for i in 0..n {
            let d = dir(i);
            let facing = front.0 * d.0 + front.1 * d.1;
            let setback = if i == front_edge || facing > std::f64::consts::FRAC_1_SQRT_2 {
                setbacks.front
            } else if facing < -std::f64::consts::FRAC_1_SQRT_2 {
                setbacks.rear
            } else if cross(front, d) > 0.0 {
                setbacks.side_right
            } else {
                setbacks.side_left
            };
            // keep what is at least the setback inside this side
            let depth = |p: &Point3DElevation| o * cross(d, (p.easting - ring[i].easting, p.northing - ring[i].northing)) - setback;
            let mut kept = Vec::new();
            for (k, p) in envelope.iter().enumerate() {
                let q = &envelope[(k + 1) % envelope.len()];
                let (dp, dq) = (depth(p), depth(q));
                if dp >= 0.0 {
                    kept.push(*p);
                }
                if (dp > 0.0 && dq < 0.0) || (dp < 0.0 && dq > 0.0) {
                    let t = dp / (dp - dq);
                    let mix = |a: f64, b: f64| a + t * (b - a);
                    kept.push(Point3DElevation::new(mix(p.easting, q.easting), mix(p.northing, q.northing), mix(p.elevation, q.elevation)));
                }
            }
            envelope = kept;
        }
        if envelope.len() < 3 {
            return Ok(Vec::new());
        }
        envelope.push(envelope[0]);
        Ok(envelope)
    }

    /// The ring without its closing point.
    fn open_ring(polygon: &[Point3DElevation]) -> Result<Vec<Point3DElevation>, ParcelError> {
        let mut ring = polygon.to_vec();
        ring.dedup_by(|a, b| (a.easting - b.easting).hypot(a.northing - b.northing) < 1e-9);
        if ring.len() > 1 && (ring[0].easting - ring[ring.len() - 1].easting).hypot(ring[0].northing - ring[ring.len() - 1].northing) < 1e-9 {
            ring.pop();
        }
        if ring.len() < 3 || Self::signed_area(&ring) == 0.0 {
            return Err(ParcelError::InvalidGeometry("Polygon must have at least 3 points and an area".to_string()));
        }
        Ok(ring)
    }

    /// Positive for counter-clockwise rings. Taken about the first point to keep large coordinates exact.
    fn signed_area(ring: &[Point3DElevation]) -> f64 {
        let o = ring[0];
        ring.windows(2)
            .map(|w| (w[0].easting - o.easting) * (w[1].northing - o.northing) - (w[1].easting - o.easting) * (w[0].northing - o.northing))
            .sum::<f64>()
            * 0.5
    }

    /// Parcel sides with both ends within 10 m of the road line.
    fn find_road_edges(
        parcel: &[Point3DElevation],
        road: &[Point3DElevation],
    ) -> Result<Vec<(Point3DElevation, Point3DElevation)>, ParcelError> {
        if road.len() < 2 {
            return Err(ParcelError::InvalidGeometry("the road needs at least 2 points".to_string()));
        }
        let near = |p: Point3DElevation| road.windows(2).any(|r| Self::point_line_distance(p, r[0], r[1]) < 10.0);
        let ring = Self::open_ring(parcel)?;
        Ok((0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).filter(|(a, b)| near(*a) && near(*b)).collect())
    }

    /// Equal lots at least `frontage` wide along a side, square to it; those that do not fit
    /// in the parcel or are under `min_area` are left out.
    fn subdivide_edge(
        edge: &(Point3DElevation, Point3DElevation),
        frontage: f64,
        depth: f64,
        min_area: f64,
        parcel: &ParcelPolygon,
    ) -> Result<Vec<ParcelPolygon>, ParcelError> {
        if !(frontage > 0.0 && depth > 0.0) {
            return Err(ParcelError::InvalidSubdivision(format!("lot size {frontage} x {depth}")));
        }
        let (dx, dy) = (edge.1.easting - edge.0.easting, edge.1.northing - edge.0.northing);
        let length = dx.hypot(dy);
        let num_lots = (length / frontage + 1e-9).floor() as usize;
        if num_lots == 0 || length / num_lots as f64 * depth < min_area {
            return Ok(vec![]);
        }
        // into the parcel, square to the side
        let o = Self::signed_area(&Self::open_ring(&parcel.exterior)?).signum();
        let back = (-o * dy / length * depth, o * dx / length * depth);
        let at = |i: usize, back: (f64, f64)| {
            let t = i as f64 / num_lots as f64;
            Point3DElevation::new(edge.0.easting + t * dx + back.0, edge.0.northing + t * dy + back.1, edge.0.elevation + t * (edge.1.elevation - edge.0.elevation))
        };
        Ok((0..num_lots)
            .map(|i| vec![at(i, (0.0, 0.0)), at(i + 1, (0.0, 0.0)), at(i + 1, back), at(i, back), at(i, (0.0, 0.0))])
            .filter(|lot| Self::inside(lot, parcel))
            .map(|exterior| ParcelPolygon {
                id: FeatureId::new(),
                exterior,
                holes: vec![],
                area: length / num_lots as f64 * depth,
                parcel_type: ParcelType::Residential,
                zoning: "R1".to_string(),
                setbacks: SetbackRequirements::default(),
            })
            .collect())
    }

    fn distance_3d(a: Point3DElevation, b: Point3DElevation) -> f64 {
        let dx = a.easting - b.easting;
        let dy = a.northing - b.northing;
        let dz = a.elevation - b.elevation;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    fn point_line_distance(pt: Point3DElevation, line_start: Point3DElevation, line_end: Point3DElevation) -> f64 {
        let dx = line_end.easting - line_start.easting;
        let dy = line_end.northing - line_start.northing;
        let len_sq = dx * dx + dy * dy;
        
        if len_sq < 1e-12 {
            return Self::distance_3d(pt, line_start);
        }
        
        let t = ((pt.easting - line_start.easting) * dx + (pt.northing - line_start.northing) * dy) / len_sq;
        let t = t.clamp(0.0, 1.0);
        
        let proj_x = line_start.easting + t * dx;
        let proj_y = line_start.northing + t * dy;
        
        ((pt.easting - proj_x).powi(2) + (pt.northing - proj_y).powi(2)).sqrt()
    }

    /// Every side moved inwards by `distance`, with mitred corners.
    fn offset_polygon(polygon: &[Point3DElevation], distance: f64) -> Result<Vec<Point3DElevation>, ParcelError> {
        let ring = Self::open_ring(polygon)?;
        let n = ring.len();
        let o = Self::signed_area(&ring).signum();
        let side = |a: Point3DElevation, b: Point3DElevation| (b.easting - a.easting, b.northing - a.northing);
        let inward = |i: usize| {
            let (dx, dy) = side(ring[i % n], ring[(i + 1) % n]);
            let len = dx.hypot(dy);
            (-o * dy / len, o * dx / len)
        };
        let mut result = Vec::with_capacity(n + 1);
        for i in 0..n {
            let (n1, n2) = (inward(i + n - 1), inward(i));
            let k = 1.0 + n1.0 * n2.0 + n1.1 * n2.1;
            if k < 1e-6 {
                return Err(ParcelError::InvalidGeometry("a side doubles back on itself".to_string()));
            }
            result.push(Point3DElevation::new(
                ring[i].easting + distance * (n1.0 + n2.0) / k,
                ring[i].northing + distance * (n1.1 + n2.1) / k,
                ring[i].elevation,
            ));
        }
        // a side that turned round has been offset past the middle of the polygon
        for i in 0..n {
            let (a, b) = (side(ring[i], ring[(i + 1) % n]), side(result[i], result[(i + 1) % n]));
            if a.0 * b.0 + a.1 * b.1 <= 0.0 {
                return Err(ParcelError::InvalidGeometry(format!("the parcel is too narrow for an offset of {distance} m")));
            }
        }
        result.push(result[0]);
        Ok(result)
    }
}

/// Easement management
pub struct EasementManager;

impl EasementManager {
    /// Create easement along parcel boundary
    pub fn create_boundary_easement(
        parcel: &ParcelPolygon,
        easement_type: EasementType,
        width: f64,
        holder: String,
        document: String,
    ) -> Result<Easement, ParcelError> {
        let centerline = Self::extract_boundary_centerline(&parcel.exterior, width)?;
        
        Ok(Easement {
            id: FeatureId::new(),
            parcel_id: parcel.id,
            geometry: centerline,
            easement_type,
            width,
            holder,
            document_ref: document,
        })
    }

    /// Create utility easement across parcel
    pub fn create_utility_easement(
        parcel: &ParcelPolygon,
        start: Point3DElevation,
        end: Point3DElevation,
        width: f64,
        easement_type: EasementType,
        holder: String,
        document: String,
    ) -> Result<Easement, ParcelError> {
        // Check if line crosses parcel
        if !Self::line_intersects_polygon(start, end, &parcel.exterior) {
            return Err(ParcelError::EasementOutsideParcel);
        }
        
        let geometry = vec![start, end];
        
        Ok(Easement {
            id: FeatureId::new(),
            parcel_id: parcel.id,
            geometry,
            easement_type,
            width,
            holder,
            document_ref: document,
        })
    }

    fn extract_boundary_centerline(
        polygon: &[Point3DElevation],
        width: f64,
    ) -> Result<Vec<Point3DElevation>, ParcelError> {
        // the strip along the boundary is `width` wide, so its centerline is half that inside
        let offset = SubdivisionEngine::offset_polygon(polygon, width / 2.0)?;
        Ok(offset)
    }

    fn line_intersects_polygon(a: Point3DElevation, b: Point3DElevation, polygon: &[Point3DElevation]) -> bool {
        let turn = |p: Point3DElevation, q: Point3DElevation, r: Point3DElevation| {
            (q.easting - p.easting) * (r.northing - p.northing) - (q.northing - p.northing) * (r.easting - p.easting)
        };
        Self::point_in_polygon(a, polygon)
            || Self::point_in_polygon(b, polygon)
            || (0..polygon.len()).any(|i| {
                let (p, q) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                turn(a, b, p) * turn(a, b, q) < 0.0 && turn(p, q, a) * turn(p, q, b) < 0.0
            })
    }

    fn point_in_polygon(pt: Point3DElevation, polygon: &[Point3DElevation]) -> bool {
        let mut inside = false;
        let mut j = polygon.len() - 1;
        
        for i in 0..polygon.len() {
            let pi = &polygon[i];
            let pj = &polygon[j];
            
            if ((pi.northing > pt.northing) != (pj.northing > pt.northing)) &&
                (pt.easting < (pj.easting - pi.easting) * (pt.northing - pi.northing) / (pj.northing - pi.northing) + pi.easting) {
                inside = !inside;
            }
            j = i;
        }
        inside
    }
}

/// Parcel analysis
pub struct ParcelAnalyzer;

impl ParcelAnalyzer {
    /// Compute parcel metrics. `front_edge` is the side on the street, from
    /// `exterior[front_edge]` to the next point.
    pub fn analyze(parcel: &ParcelPolygon, front_edge: usize) -> Result<ParcelAnalysis, ParcelError> {
        let envelope = SubdivisionEngine::building_envelope(parcel, &parcel.setbacks, front_edge)?;
        let frontage = Self::distance_3d(parcel.exterior[front_edge], parcel.exterior[(front_edge + 1) % parcel.exterior.len()]);
        Ok(ParcelAnalysis {
            id: parcel.id,
            area: parcel.area,
            perimeter: Self::perimeter(&parcel.exterior),
            centroid: Self::centroid(&parcel.exterior),
            bounding_box: Self::bounding_box(&parcel.exterior),
            buildable_area: Self::polygon_area(&envelope),
            frontage,
            depth: Self::polygon_area(&parcel.exterior) / frontage, // mean depth behind the street side
            shape_index: Self::shape_index(parcel.area, Self::perimeter(&parcel.exterior)),
        })
    }

    fn perimeter(polygon: &[Point3DElevation]) -> f64 {
        let mut perim = 0.0;
        for i in 0..polygon.len() {
            let j = (i + 1) % polygon.len();
            perim += Self::distance_3d(polygon[i], polygon[j]);
        }
        perim
    }

    fn centroid(polygon: &[Point3DElevation]) -> Point3DElevation {
        let mut cx = 0.0;
        let mut cy = 0.0;
        let mut area2 = 0.0;
        
        for i in 0..polygon.len() {
            let j = (i + 1) % polygon.len();
            let cross = polygon[i].easting * polygon[j].northing - polygon[j].easting * polygon[i].northing;
            cx += (polygon[i].easting + polygon[j].easting) * cross;
            cy += (polygon[i].northing + polygon[j].northing) * cross;
            area2 += cross;
        }
        
        cx /= 3.0 * area2;
        cy /= 3.0 * area2;
        
        Point3DElevation::new(cx, cy, 0.0)
    }

    fn bounding_box(polygon: &[Point3DElevation]) -> (f64, f64, f64, f64) {
        let min_x = polygon.iter().map(|p| p.easting).fold(f64::INFINITY, f64::min);
        let max_x = polygon.iter().map(|p| p.easting).fold(f64::NEG_INFINITY, f64::max);
        let min_y = polygon.iter().map(|p| p.northing).fold(f64::INFINITY, f64::min);
        let max_y = polygon.iter().map(|p| p.northing).fold(f64::NEG_INFINITY, f64::max);
        (min_x, min_y, max_x, max_y)
    }

    fn shape_index(area: f64, perimeter: f64) -> f64 {
        if perimeter > 0.0 {
            4.0 * std::f64::consts::PI * area / (perimeter * perimeter)
        } else { 0.0 }
    }

    fn polygon_area(polygon: &[Point3DElevation]) -> f64 {
        let mut area = 0.0;
        for i in 0..polygon.len() {
            let j = (i + 1) % polygon.len();
            area += polygon[i].easting * polygon[j].northing - polygon[j].easting * polygon[i].northing;
        }
        area.abs() * 0.5
    }

    fn distance_3d(a: Point3DElevation, b: Point3DElevation) -> f64 {
        let dx = a.easting - b.easting;
        let dy = a.northing - b.northing;
        let dz = a.elevation - b.elevation;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParcelAnalysis {
    pub id: FeatureId,
    pub area: f64,
    pub perimeter: f64,
    pub centroid: Point3DElevation,
    pub bounding_box: (f64, f64, f64, f64),
    pub buildable_area: f64,
    pub frontage: f64,
    pub depth: f64,
    pub shape_index: f64,
}

impl Default for SetbackRequirements {
    fn default() -> Self {
        Self {
            front: 7.5,
            rear: 7.5,
            side_left: 3.0,
            side_right: 3.0,
            corner: 4.5,
        }
    }
}

#[derive(Debug, Error)]
pub enum ParcelError {
    #[error("Invalid parcel geometry: {0}")]
    InvalidGeometry(String),
    #[error("Easement outside parcel")]
    EasementOutsideParcel,
    #[error("Lot area below minimum: {0} < {1}")]
    AreaBelowMinimum(f64, f64),
    #[error("Frontage below minimum: {0} < {1}")]
    FrontageBelowMinimum(f64, f64),
    #[error("Invalid subdivision: {0}")]
    InvalidSubdivision(String),
    #[error("Setback violation: {0}")]
    SetbackViolation(String),
    #[error("Parcel not closed")]
    NotClosed,
    #[error("Self-intersecting polygon")]
    SelfIntersecting,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parcel_analysis() {
        let parcel = ParcelPolygon {
            id: FeatureId::new(),
            exterior: vec![
                Point3DElevation::new(0.0, 0.0, 0.0),
                Point3DElevation::new(30.0, 0.0, 0.0),
                Point3DElevation::new(30.0, 40.0, 0.0),
                Point3DElevation::new(0.0, 40.0, 0.0),
                Point3DElevation::new(0.0, 0.0, 0.0),
            ],
            holes: vec![],
            area: 1200.0,
            parcel_type: ParcelType::Residential,
            zoning: "R1".to_string(),
            setbacks: SetbackRequirements::default(),
        };
        
        let analysis = ParcelAnalyzer::analyze(&parcel, 0).unwrap();
        assert!((analysis.area - 1200.0).abs() < 1.0);
        assert!((analysis.perimeter - 140.0).abs() < 1.0);
        assert!((analysis.shape_index - 0.77).abs() < 0.05); // Rectangle ~0.77
            // 30 m wide less 3 + 3 at the sides, 40 m deep less 7.5 + 7.5
        assert!((analysis.buildable_area - 24.0 * 25.0).abs() < 1e-9);
        assert_eq!((analysis.frontage, analysis.depth), (30.0, 40.0));
    }

    fn parcel(points: &[(f64, f64)]) -> ParcelPolygon {
        ParcelPolygon {
            id: FeatureId::new(),
            exterior: points.iter().chain(&points[..1]).map(|p| Point3DElevation::new(p.0, p.1, 0.0)).collect(),
            holes: vec![],
            area: 0.0,
            parcel_type: ParcelType::Residential,
            zoning: String::new(),
            setbacks: SetbackRequirements { front: 5.0, rear: 8.0, side_left: 1.0, side_right: 2.0, corner: 0.0 },
        }
    }

    #[test]
    fn setbacks_apply_to_their_own_sides_whatever_the_winding() {
        let bounds = |p: &ParcelPolygon, front| {
            let e = SubdivisionEngine::building_envelope(p, &p.setbacks, front).unwrap();
            ParcelAnalyzer::bounding_box(&e)
        };
        let ccw = parcel(&[(0.0, 0.0), (30.0, 0.0), (30.0, 40.0), (0.0, 40.0)]);
        let cw = parcel(&[(0.0, 0.0), (0.0, 40.0), (30.0, 40.0), (30.0, 0.0)]);
        // street to the south: left is west
        assert_eq!(bounds(&ccw, 0), (1.0, 5.0, 28.0, 32.0));
        assert_eq!(bounds(&cw, 3), (1.0, 5.0, 28.0, 32.0));
        let l_shape = parcel(&[(0.0, 0.0), (30.0, 0.0), (30.0, 10.0), (10.0, 10.0), (10.0, 40.0), (0.0, 40.0)]);
        assert!(SubdivisionEngine::building_envelope(&l_shape, &l_shape.setbacks, 0).is_err());
    }

    #[test]
    fn lots_stay_inside_the_parcel() {
        let l_shape = parcel(&[(0.0, 0.0), (40.0, 0.0), (40.0, 15.0), (15.0, 15.0), (15.0, 40.0), (0.0, 40.0)]);
        // only the corner lot and nothing that straddles the notch
        assert_eq!(SubdivisionEngine::subdivide_by_area(&l_shape, 1.0, 1.0, 15.0, 15.0).unwrap().len(), 3);
        // a slanted 50 m street front: five 10 x 20 m lots
        let slanted = parcel(&[(0.0, 0.0), (40.0, 30.0), (10.0, 70.0), (-30.0, 40.0)]);
        let road = [Point3DElevation::new(0.0, -5.0, 0.0), Point3DElevation::new(40.0, 25.0, 0.0)];
        let lots = SubdivisionEngine::subdivide_by_frontage(&slanted, &road, 10.0, 20.0, 150.0).unwrap();
        assert_eq!(lots.len(), 5);
        for lot in &lots {
            assert!((lot.area - 200.0).abs() < 1e-9 && (ParcelAnalyzer::polygon_area(&lot.exterior) - 200.0).abs() < 1e-9);
        }
    }

    #[test]
    fn easements_run_inside_the_boundary_and_across_it() {
        let p = parcel(&[(0.0, 0.0), (30.0, 0.0), (30.0, 40.0), (0.0, 40.0)]);
        let e = EasementManager::create_boundary_easement(&p, EasementType::Utility, 3.0, String::new(), String::new()).unwrap();
        assert_eq!(ParcelAnalyzer::bounding_box(&e.geometry), (1.5, 1.5, 28.5, 38.5));
        assert_eq!(e.geometry.len(), 5);
        // right through, with both ends outside
        let across = |y| EasementManager::create_utility_easement(&p, Point3DElevation::new(-5.0, y, 0.0), Point3DElevation::new(35.0, y, 0.0), 3.0, EasementType::Utility, String::new(), String::new());
        assert!(across(20.0).is_ok() && across(50.0).is_err());
    }
}
