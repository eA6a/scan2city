//! TIN (Triangulated Irregular Network) with breakline support

use crate::analysis::ContourLine;
use engineering_geometry::{
    primitives::{Point2D, Point3D, FeatureId, CrsRef, GeometryQuality, AccuracyMetadata, Provenance},
    geometries::EngineeringLineString,
    attributes::AttributeTable,
};
use rstar::{RTree, AABB, RTreeObject};
use serde::{Deserialize, Serialize};

/// Breakline type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BreaklineType {
    Hard,
    Soft,
    Boundary,
}

/// Breakline with type (hard, soft, boundary)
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

    pub fn as_linestring(&self) -> EngineeringLineString {
        EngineeringLineString::new_3d(self.vertices.clone(), self.crs.clone())
    }
}

/// TIN with breakline enforcement
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringTIN {
    pub id: FeatureId,
    pub vertices: Vec<Point3D>,
    pub triangles: Vec<[u32; 3]>, // CCW from above
    pub breaklines: Vec<Breakline>,
    pub crs: CrsRef,
    pub quality: GeometryQuality,
    pub accuracy: AccuracyMetadata,
    pub provenance: Provenance,
    pub attributes: AttributeTable,
    /// Lazily built triangle R-tree for point location (not serialized; rebuilt on demand).
    #[serde(skip, default)]
    index: TriangleIndexCache,
}

/// Cache for the triangle R-tree. Equality ignores it and clones start empty, so it never
/// changes what a TIN *is*; call [`EngineeringTIN::invalidate_index`] after editing
/// `vertices` / `triangles` in place.
#[derive(Default)]
pub struct TriangleIndexCache(std::sync::OnceLock<RTree<TriangleEntry>>);

impl Clone for TriangleIndexCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl PartialEq for TriangleIndexCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for TriangleIndexCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.get().is_some() { "TriangleIndexCache(built)" } else { "TriangleIndexCache(empty)" })
    }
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
            index: TriangleIndexCache::default(),
        }
    }

    /// Drop the cached point-location index (needed only after mutating `vertices` or
    /// `triangles` directly).
    pub fn invalidate_index(&mut self) {
        self.index = TriangleIndexCache::default();
    }

    pub fn with_breaklines(mut self, breaklines: Vec<Breakline>) -> Self {
        self.breaklines = breaklines;
        self
    }

    pub fn add_breakline(&mut self, breakline: Breakline) {
        self.breaklines.push(breakline);
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    pub fn bbox(&self) -> engineering_geometry::primitives::BoundingBox {
        let mut bbox = engineering_geometry::primitives::BoundingBox::new_2d(
            f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY
        );
        for v in &self.vertices {
            bbox.min_x = bbox.min_x.min(v.x);
            bbox.min_y = bbox.min_y.min(v.y);
            bbox.max_x = bbox.max_x.max(v.x);
            bbox.max_y = bbox.max_y.max(v.y);
            if let Some(min_z) = bbox.min_z {
                bbox.min_z = Some(min_z.min(v.z));
            } else {
                bbox.min_z = Some(v.z);
            }
            if let Some(max_z) = bbox.max_z {
                bbox.max_z = Some(max_z.max(v.z));
            } else {
                bbox.max_z = Some(v.z);
            }
        }
        bbox
    }

    pub fn get_triangle_vertices(&self, idx: usize) -> Option<(&Point3D, &Point3D, &Point3D)> {
        if idx < self.triangles.len() {
            let tri = self.triangles[idx];
            Some((
                &self.vertices[tri[0] as usize],
                &self.vertices[tri[1] as usize],
                &self.vertices[tri[2] as usize],
            ))
        } else {
            None
        }
    }

    pub fn triangle_area_3d(&self, idx: usize) -> Option<f64> {
        self.get_triangle_vertices(idx).map(|(a, b, c)| {
            let ab = Point3D::new(b.x - a.x, b.y - a.y, b.z - a.z);
            let ac = Point3D::new(c.x - a.x, c.y - a.y, c.z - a.z);
            let cross = Point3D::new(
                ab.y * ac.z - ab.z * ac.y,
                ab.z * ac.x - ab.x * ac.z,
                ab.x * ac.y - ab.y * ac.x,
            );
            (cross.x * cross.x + cross.y * cross.y + cross.z * cross.z).sqrt() * 0.5
        })
    }

    pub fn total_area_3d(&self) -> f64 {
        self.triangles.iter().enumerate().filter_map(|(i, _)| self.triangle_area_3d(i)).sum()
    }

    pub fn total_area_2d(&self) -> f64 {
        self.triangles.iter().enumerate().filter_map(|(i, _)| self.triangle_area_2d(i)).sum()
    }

    fn triangle_area_2d(&self, idx: usize) -> Option<f64> {
        self.get_triangle_vertices(idx).map(|(a, b, c)| {
            ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() * 0.5
        })
    }

    /// Build spatial index for fast point location
    pub fn build_spatial_index(&self) -> RTree<TriangleEntry> {
        let entries: Vec<TriangleEntry> = self.triangles.iter().enumerate()
            .filter_map(|(i, _tri)| {
                let (a, b, c) = self.get_triangle_vertices(i)?;
                let min_x = a.x.min(b.x).min(c.x);
                let max_x = a.x.max(b.x).max(c.x);
                let min_y = a.y.min(b.y).min(c.y);
                let max_y = a.y.max(b.y).max(c.y);
                Some(TriangleEntry { idx: i, aabb: AABB::from_corners([min_x, min_y], [max_x, max_y]) })
            })
            .collect();
        RTree::bulk_load(entries)
    }

    /// Find triangle containing point (x, y)
    pub fn locate_point(&self, x: f64, y: f64) -> Option<usize> {
        let index = self.index.0.get_or_init(|| self.build_spatial_index());
        let point = AABB::from_corners([x, y], [x, y]);

        // Triangles whose bounding box *contains* the point. (`locate_in_envelope` would ask
        // for boxes inside this zero-size query box and never match, so every lookup used
        // to fall through to nearest-neighbour.)
        let candidates: Vec<usize> = index.locate_in_envelope_intersecting(point)
            .filter_map(|entry| {
                if self.point_in_triangle_2d(x, y, entry.idx) {
                    Some(entry.idx)
                } else {
                    None
                }
            })
            .collect();

        candidates.into_iter().next()
    }

    fn point_in_triangle_2d(&self, x: f64, y: f64, tri_idx: usize) -> bool {
        let (a, b, c) = match self.get_triangle_vertices(tri_idx) {
            Some(v) => v,
            None => return false,
        };

        // Barycentric technique
        let denom = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        if denom.abs() < 1e-12 {
            return false;
        }

        let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / denom;
        let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / denom;
        let l3 = 1.0 - l1 - l2;

        l1 >= -1e-9 && l2 >= -1e-9 && l3 >= -1e-9
    }
}

/// Triangle entry for R-tree
#[derive(Clone)]
pub struct TriangleEntry {
    idx: usize,
    aabb: AABB<[f64; 2]>,
}

impl RTreeObject for TriangleEntry {
    type Envelope = AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.aabb
    }
}

/// TIN builder with constrained Delaunay triangulation
pub struct TinBuilder {
    crs: CrsRef,
    vertices: Vec<Point3D>,
    breaklines: Vec<Breakline>,
    vertex_map: std::collections::HashMap<(i64, i64), usize>,
    precision: f64,
}

impl TinBuilder {
    pub fn new(crs: CrsRef) -> Self {
        Self {
            crs,
            vertices: Vec::new(),
            breaklines: Vec::new(),
            vertex_map: std::collections::HashMap::new(),
            precision: 1e-9,
        }
    }

    pub fn set_precision(&mut self, precision: f64) {
        self.precision = precision;
    }

    pub fn add_point(&mut self, point: Point3D) -> usize {
        let key = (
            (point.x / self.precision).round() as i64,
            (point.y / self.precision).round() as i64,
        );

        if let Some(&idx) = self.vertex_map.get(&key) {
            if point.z > self.vertices[idx].z {
                self.vertices[idx] = point;
            }
            idx
        } else {
            let idx = self.vertices.len();
            self.vertices.push(point);
            self.vertex_map.insert(key, idx);
            idx
        }
    }

    pub fn add_breakline(&mut self, breakline: Breakline) {
        for pt in &breakline.vertices {
            self.add_point(*pt);
        }
        self.breaklines.push(breakline);
    }

    /// Build constrained Delaunay triangulation
    pub fn build(self) -> Result<EngineeringTIN, TinError> {
        if self.vertices.len() < 3 {
            return Err(TinError::InsufficientVertices);
        }

        // Constrained Delaunay triangulation of the (deduplicated) points; breaklines become
        // constraint edges so no triangle crosses a ridge, toe or kerb line.
        use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
        let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> = ConstrainedDelaunayTriangulation::new();
        let mut handles = Vec::with_capacity(self.vertices.len());
        let mut owner: Vec<u32> = Vec::with_capacity(self.vertices.len());
        for (i, v) in self.vertices.iter().enumerate() {
            let h = cdt
                .insert(Point2::new(v.x, v.y))
                .map_err(|e| TinError::DelaunayFailed(format!("{e:?}")))?;
            if h.index() >= owner.len() {
                owner.resize(h.index() + 1, u32::MAX);
            }
            if owner[h.index()] == u32::MAX {
                owner[h.index()] = i as u32;
            }
            handles.push(h);
        }
        for bl in &self.breaklines {
            for pair in bl.vertices.windows(2) {
                let key = |p: &Point3D| ((p.x / self.precision).round() as i64, (p.y / self.precision).round() as i64);
                let (Some(&a), Some(&b)) = (self.vertex_map.get(&key(&pair[0])), self.vertex_map.get(&key(&pair[1]))) else { continue };
                let (ha, hb) = (handles[a], handles[b]);
                if ha != hb && cdt.can_add_constraint(ha, hb) {
                    cdt.add_constraint(ha, hb);
                }
            }
        }
        let triangles: Vec<[u32; 3]> = cdt
            .inner_faces()
            .map(|f| f.vertices().map(|v| owner[v.fix().index()]))
            .collect();
        if triangles.is_empty() {
            return Err(TinError::DelaunayFailed("all points are collinear".into()));
        }

        Ok(EngineeringTIN::new(self.vertices, triangles, self.crs)
            .with_breaklines(self.breaklines))
    }
}

/// Convert EngineeringTIN to legacy EngTIN for compatibility
impl From<EngineeringTIN> for engineering_geometry::geometries::EngineeringTIN {
    fn from(tin: EngineeringTIN) -> Self {
        engineering_geometry::geometries::EngineeringTIN::new(tin.vertices, tin.triangles, tin.crs)
    }
}

/// TIN error
#[derive(Debug, thiserror::Error)]
pub enum TinError {
    #[error("Insufficient vertices: need at least 3")]
    InsufficientVertices,
    #[error("Delaunay triangulation failed: {0}")]
    DelaunayFailed(String),
    #[error("Breakline enforcement failed: {0}")]
    BreaklineEnforcementFailed(String),
    #[error("Point is outside the TIN")]
    OutsideTin,
    #[error("Invalid breakline: {0}")]
    InvalidBreakline(String),
}

/// TIN interpolation (barycentric); `OutsideTin` where the surface has no triangle.
pub fn interpolate(tin: &EngineeringTIN, x: f64, y: f64) -> Result<f64, TinError> {
    // Find containing triangle using spatial index
    if let Some(tri_idx) = tin.locate_point(x, y) {
        let tri = tin.triangles[tri_idx];
        let a = &tin.vertices[tri[0] as usize];
        let b = &tin.vertices[tri[1] as usize];
        let c = &tin.vertices[tri[2] as usize];

        // Barycentric interpolation
        let denom = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        if denom.abs() < 1e-12 {
            return Err(TinError::DelaunayFailed("Degenerate triangle".to_string()));
        }

        let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / denom;
        let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / denom;
        let l3 = 1.0 - l1 - l2;

        if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
            return Err(TinError::DelaunayFailed("Point outside triangle".to_string()));
        }

        return Ok(l1 * a.z + l2 * b.z + l3 * c.z);
    }

    Err(TinError::OutsideTin)
}

/// TIN contours (marching triangles)
pub fn tin_contours(tin: &EngineeringTIN, params: &crate::analysis::ContourParams) -> Result<Vec<ContourLine>, crate::analysis::AnalysisError> {
    use crate::analysis::{AnalysisError, ContourSmoothing};
    if !(params.interval > 0.0 && params.interval.is_finite()) {
        return Err(AnalysisError::InvalidContourParams(format!("interval {}", params.interval)));
    }
    if matches!(params.smoothing, ContourSmoothing::Spline { .. }) {
        return Err(AnalysisError::InvalidContourParams("spline smoothing is not implemented".to_string()));
    }
    let mut contours = Vec::new();
    if tin.triangles.is_empty() {
        return Ok(contours);
    }

    // Determine elevation range
    let min_z = tin.vertices.iter().map(|v| v.z).fold(f64::INFINITY, f64::min);
    let max_z = tin.vertices.iter().map(|v| v.z).fold(f64::NEG_INFINITY, f64::max);

    let min_elev = params.min_elevation.unwrap_or(min_z);
    let max_elev = params.max_elevation.unwrap_or(max_z);

    let start = (min_elev / params.interval).floor() * params.interval;
    let mut z = start;

    while z <= max_elev {
        if z >= params.min_elevation.unwrap_or(f64::NEG_INFINITY) {
            let contour_lines = extract_contour_at_z(tin, z)?;
            for mut line in contour_lines {
                line.elevation = z;
                line.index = if (z / params.interval).round() as i64 % params.index_interval.max(1) as i64 == 0 {
                    1
                } else {
                    0
                };
                if line.geometry.vertex_count() >= 2 {
                    contours.push(line);
                }
            }
        }
        z += params.interval;
    }

    if let ContourSmoothing::DouglasPeucker { tolerance } = params.smoothing {
        crate::contour::smooth_contours(&mut contours, tolerance).map_err(|e| AnalysisError::InvalidContourParams(e.to_string()))?;
    }
    if params.min_length > 0.0 {
        crate::contour::filter_contours_by_length(&mut contours, params.min_length);
    }
    Ok(contours)
}

fn extract_contour_at_z(tin: &EngineeringTIN, z: f64) -> Result<Vec<ContourLine>, crate::analysis::AnalysisError> {
    // Marching triangles. A vertex exactly at `z` counts as above it (symbolic perturbation),
    // so every crossed triangle yields exactly one segment between two of its edges, and the
    // crossing on an edge is shared bit-for-bit with the neighbouring triangle.
    use std::collections::HashMap;
    type EdgeKey = (u32, u32);
    let above = |i: u32| tin.vertices[i as usize].z >= z;
    let key = |i: u32, j: u32| if i < j { (i, j) } else { (j, i) };
    let crossing = |(i, j): EdgeKey| {
        let (p, q) = (&tin.vertices[i as usize], &tin.vertices[j as usize]);
        let t = ((z - p.z) / (q.z - p.z)).clamp(0.0, 1.0);
        Point2D::new(p.x + t * (q.x - p.x), p.y + t * (q.y - p.y))
    };

    // Each crossed triangle contributes one segment, stored as the pair of edges it joins.
    let mut segments: Vec<[EdgeKey; 2]> = Vec::new();
    for tri in &tin.triangles {
        let mut cut = Vec::with_capacity(2);
        for (i, j) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            if above(i) != above(j) {
                cut.push(key(i, j));
            }
        }
        if cut.len() == 2 {
            segments.push([cut[0], cut[1]]);
        }
    }

    // Chain segments through shared edges (each edge is used by at most two triangles).
    let mut by_edge: HashMap<EdgeKey, Vec<usize>> = HashMap::new();
    for (s, seg) in segments.iter().enumerate() {
        for e in seg {
            by_edge.entry(*e).or_default().push(s);
        }
    }
    let mut used = vec![false; segments.len()];
    let mut lines = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut chain: std::collections::VecDeque<EdgeKey> = segments[start].iter().copied().collect();
        // Grow from both ends.
        for forward in [true, false] {
            loop {
                let end = if forward { *chain.back().unwrap() } else { *chain.front().unwrap() };
                let next = by_edge.get(&end).and_then(|ss| ss.iter().copied().find(|&s| !used[s]));
                let Some(s) = next else { break };
                used[s] = true;
                let other = if segments[s][0] == end { segments[s][1] } else { segments[s][0] };
                if forward {
                    chain.push_back(other);
                } else {
                    chain.push_front(other);
                }
            }
        }
        let mut coords: Vec<Point2D> = Vec::with_capacity(chain.len());
        for e in chain {
            let p = crossing(e);
            // Crossings exactly at a shared vertex repeat; keep one.
            if coords.last().map_or(true, |q: &Point2D| (q.x - p.x).abs() > 1e-12 || (q.y - p.y).abs() > 1e-12) {
                coords.push(p);
            }
        }
        if coords.len() >= 2 {
            lines.push(ContourLine::new(z, EngineeringLineString::new_2d(coords, tin.crs.clone())));
        }
    }
    Ok(lines)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::*;

    #[test]
    fn tin_creation() {
        let crs = CrsRef::wgs84();
        let tin = EngineeringTIN::new(
            vec![
                Point3D::new(0.0, 0.0, 0.0),
                Point3D::new(10.0, 0.0, 10.0),
                Point3D::new(0.0, 10.0, 5.0),
            ],
            vec![[0, 1, 2]],
            crs,
        );
        assert_eq!(tin.vertex_count(), 3);
        assert_eq!(tin.triangle_count(), 1);
    }

    #[test]
    fn tin_area_3d() {
        let crs = CrsRef::wgs84();
        let tin = EngineeringTIN::new(
            vec![
                Point3D::new(0.0, 0.0, 0.0),
                Point3D::new(10.0, 0.0, 10.0),
                Point3D::new(0.0, 10.0, 0.0),
            ],
            vec![[0, 1, 2]],
            crs,
        );
        let area = tin.total_area_3d();
        // 3D area of triangle with vertices (0,0,0), (10,0,10), (0,10,0)
        // Cross product magnitude = sqrt(20000) = 141.42, half = 70.71
        assert!((area - 70.71).abs() < 1.0);
    }
}