//! Reading LandXML, CityGML and IFC into features with geometry.
//!
//! Coordinates come out as x = easting, y = northing, z = height in metres, whatever the file's
//! units. Anything a file holds that is not read is named in `ImportResult::warnings`.

pub mod citygml;
mod detect;
pub mod ifc;
pub mod landxml;
mod xml;

pub use detect::{format_of, import_bytes};

use crate::error::{InteropError, InteropResult};
use crate::primitives::*;
use std::collections::{BTreeMap, HashMap};

/// Read text of a known format.
pub fn import_str(format: InteropFormat, text: &str) -> InteropResult<ImportResult> {
    let mut c = Collector::default();
    match format {
        InteropFormat::LandXML => landxml::read(text, &mut c)?,
        InteropFormat::CityGML => citygml::read(text, &mut c)?,
        InteropFormat::IFC => ifc::read(text, &mut c)?,
        InteropFormat::GeoPackage => return Err(InteropError::UnsupportedFormat("GeoPackage is not a text format".into())),
    }
    Ok(c.finish(format))
}

pub(crate) fn import_reader(format: InteropFormat, mut reader: impl std::io::Read) -> InteropResult<ImportResult> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    import_str(format, &String::from_utf8_lossy(&bytes))
}

/// Features found so far, and what was skipped.
#[derive(Default)]
pub(crate) struct Collector {
    features: Vec<InteropFeature>,
    skipped: BTreeMap<String, usize>,
    pub crs: Option<CrsRef>,
}

impl Collector {
    /// Report something that was not read; repeats are counted.
    pub fn warn(&mut self, what: impl Into<String>) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }

    pub fn add(&mut self, feature_type: InteropFeatureType, name: &str, geometry: InteropGeometry, properties: &[(&str, serde_json::Value)]) {
        let mut properties: HashMap<String, serde_json::Value> = properties.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        if !name.is_empty() {
            properties.insert("name".into(), name.into());
        }
        self.features.push(InteropFeature {
            id: FeatureId::new(),
            feature_type,
            geometry,
            properties,
            crs: self.crs.clone(),
            metadata: FeatureMetadata { created_at: chrono::Utc::now(), source: "import".into(), version: String::new(), tags: Vec::new() },
        });
    }

    pub fn finish(self, format: InteropFormat) -> ImportResult {
        let mut statistics = ImportStatistics { total_features: self.features.len(), ..Default::default() };
        let mut bounds = BoundingBox::new();
        for f in &self.features {
            use InteropFeatureType as T;
            match f.feature_type {
                T::Point => statistics.points += 1,
                T::LineString => statistics.lines += 1,
                T::Polygon => statistics.polygons += 1,
                T::Surface | T::Terrain => statistics.surfaces += 1,
                T::Alignment => statistics.alignments += 1,
                T::Parcel => statistics.parcels += 1,
                T::Pipe => statistics.pipes += 1,
                T::Structure => statistics.structures += 1,
                T::Building => statistics.buildings += 1,
                _ => {}
            }
            f.geometry.points().for_each(|p| bounds.expand(p));
        }
        statistics.bounds = bounds.is_valid().then_some(bounds);
        ImportResult {
            format,
            features_imported: self.features.len(),
            errors: Vec::new(),
            warnings: self.skipped.into_iter().map(|(what, n)| if n > 1 { format!("{what} (x{n})") } else { what }).collect(),
            statistics,
            processing_time_ms: 0,
            features: self.features,
        }
    }
}

impl InteropGeometry {
    /// Every vertex of the geometry.
    pub fn points(&self) -> Box<dyn Iterator<Item = &Point3D> + '_> {
        match self {
            Self::Point(p) => Box::new(std::iter::once(p)),
            Self::LineString(l) => Box::new(l.iter()),
            Self::Polygon(r) => Box::new(r.iter().flatten()),
            Self::Surface(s) => Box::new(s.points.iter()),
            Self::Alignment(a) => Box::new(a.stations.iter().map(|s| &s.point)),
            Self::Parcel(p) => Box::new(p.boundary.iter()),
            Self::Pipe(p) => Box::new([&p.start_point, &p.end_point].into_iter()),
            Self::Structure(s) => Box::new(std::iter::once(&s.location)),
            Self::Building(b) => Box::new(b.footprint.iter()),
            Self::Raster(_) => Box::new(std::iter::empty()),
        }
    }
}

type V3 = [f64; 3];

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Triangles with shared vertices.
#[derive(Default)]
pub(crate) struct Mesh {
    points: Vec<V3>,
    index: HashMap<[u64; 3], usize>,
    faces: Vec<[usize; 3]>,
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    pub fn triangle(&mut self, t: [V3; 3]) {
        let mut at = |p: V3| {
            // + 0.0 turns -0.0 into 0.0
            *self.index.entry(p.map(|v| (v + 0.0).to_bits())).or_insert_with(|| {
                self.points.push(p);
                self.points.len() - 1
            })
        };
        let f = [at(t[0]), at(t[1]), at(t[2])];
        if f[0] != f[1] && f[1] != f[2] && f[2] != f[0] {
            self.faces.push(f);
        }
    }

    /// A planar polygon: exterior then holes, closed or not. False when it has no area.
    pub fn polygon(&mut self, rings: &[Vec<V3>]) -> bool {
        let open: Vec<&[V3]> = rings.iter().map(|r| if r.len() > 1 && r.first() == r.last() { &r[..r.len() - 1] } else { &r[..] }).filter(|r| r.len() > 2).collect();
        let Some(outer) = open.first() else { return false };
        // Newell normal of the exterior, about its first point
        let o = outer[0];
        let mut n = [0.0; 3];
        for i in 1..outer.len() - 1 {
            let c = cross(sub(outer[i], o), sub(outer[i + 1], o));
            (0..3).for_each(|k| n[k] += c[k]);
        }
        let drop = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs())).unwrap();
        if !(n[drop].abs() > 1e-12) {
            return false;
        }
        let points: Vec<V3> = open.iter().flat_map(|r| r.iter().copied()).collect();
        if points.len() == 3 {
            self.triangle([points[0], points[1], points[2]]);
            return true;
        }
        let (u, v) = ((drop + 1) % 3, (drop + 2) % 3);
        let flat: Vec<f64> = points.iter().flat_map(|p| [p[u] - o[u], p[v] - o[v]]).collect();
        let mut at = 0;
        let holes: Vec<usize> = open[..open.len() - 1].iter().map(|r| { at += r.len(); at }).collect();
        let Ok(tris) = earcutr::earcut(&flat, &holes, 2) else { return false };
        for t in tris.chunks_exact(3) {
            let [a, b, c] = [points[t[0]], points[t[1]], points[t[2]]];
            let up = cross(sub(b, a), sub(c, a))[drop] * n[drop] >= 0.0;
            self.triangle(if up { [a, b, c] } else { [a, c, b] });
        }
        !tris.is_empty()
    }

    pub fn surface(self, surface_type: &str) -> InteropGeometry {
        InteropGeometry::Surface(TerrainSurface {
            surface_type: surface_type.into(),
            points: self.points.iter().map(|p| Point3D::new(p[0], p[1], p[2])).collect(),
            triangles: Some(self.faces),
            breaklines: Vec::new(),
        })
    }
}

impl TerrainSurface {
    fn corners(&self) -> impl Iterator<Item = [V3; 3]> + '_ {
        self.triangles.iter().flatten().map(|t| t.map(|i| { let p = &self.points[i]; [p.x, p.y, p.z] }))
    }

    /// Area of the triangles: true area and plan area.
    pub fn areas(&self) -> (f64, f64) {
        self.corners().fold((0.0, 0.0), |(a, p), [x, y, z]| {
            let n = cross(sub(y, x), sub(z, x));
            (a + 0.5 * dot(n, n).sqrt(), p + 0.5 * n[2].abs())
        })
    }

    /// Enclosed volume, when the triangles form a closed, consistently turned shell.
    pub fn closed_volume(&self) -> Option<f64> {
        let mut edges: HashMap<(usize, usize), i32> = HashMap::new();
        for t in self.triangles.iter().flatten() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
            }
        }
        if edges.is_empty() || edges.values().any(|n| *n != 0) {
            return None;
        }
        let o = self.corners().next()?[0];
        Some(self.corners().map(|[a, b, c]| dot(sub(a, o), cross(sub(b, o), sub(c, o))) / 6.0).sum::<f64>().abs())
    }
}

/// Numbers separated by white space.
pub(crate) fn numbers(s: &str) -> Vec<f64> {
    s.split_ascii_whitespace().filter_map(|v| v.parse().ok()).collect()
}
