//! A LandXML, CityGML or IFC file as triangles and lines in the tileset's local frame
//! (x east, y up, z south), with a list of what it holds.

use crate::engineering::Projected;
use engineering_interop::import::import_bytes;
use engineering_interop::primitives::{InteropFeature, InteropFeatureType, InteropGeometry};
use engineering_geometry::primitives::Point3D;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub struct ImportRequest {
    pub projected: Option<Projected>,
    /// The tileset in its local metres: min x, min z, max x, max z.
    pub bounds: [f64; 4],
    /// Where a file that does not belong here is drawn: local x, z.
    pub centre: [f64; 2],
    /// Local ground height at `centre`; also the height of anything the file gives none.
    pub ground: f64,
}

/// How the file was positioned.
#[derive(Serialize, Debug, PartialEq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// In place: same CRS as the tileset.
    Crs,
    /// In place: the file names no CRS, but its coordinates fall on the tileset.
    Coordinates,
    /// At the centre: the file uses another CRS.
    OtherCrs,
    /// At the centre: its coordinates are somewhere else.
    Elsewhere,
}

#[derive(Serialize, Default)]
pub struct Group {
    pub kind: String,
    pub count: usize,
}

#[derive(Serialize)]
pub struct Item {
    pub kind: String,
    pub name: String,
    /// Square metres (plan area of terrain and parcels, else surface area), cubic metres or metres.
    pub value: f64,
    pub unit: &'static str,
    /// First and past-the-last triangle of an open surface, which cut and fill can use.
    pub faces: Option<[usize; 2]>,
}

#[derive(Serialize)]
pub struct ImportReport {
    pub format: String,
    pub crs: Option<String>,
    pub placement: Placement,
    /// Easting, northing, height extents in the file's own coordinates.
    pub min: [f64; 3],
    pub max: [f64; 3],
    /// The same box where it is drawn, local x, y, z.
    pub local_min: [f64; 3],
    pub local_max: [f64; 3],
    pub warnings: Vec<String>,
    /// Features without any height, drawn at ground level.
    pub without_height: usize,
    pub groups: Vec<Group>,
    /// What an export of the file has to hold.
    pub surface_count: usize,
    pub has_lines: bool,
    pub has_points: bool,
    /// Everything except points.
    pub items: Vec<Item>,
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    /// Segment end points, two per segment.
    pub lines: Vec<f32>,
}

fn kind(f: &InteropFeature) -> String {
    match f.properties.get("class").and_then(|c| c.as_str()) {
        Some(c) => c.to_string(),
        None => format!("{:?}", f.feature_type),
    }
}

fn length(points: &[Point3D]) -> f64 {
    points.windows(2).map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y)).sum()
}

fn measure(f: &InteropFeature) -> Option<(f64, &'static str)> {
    Some(match &f.geometry {
        InteropGeometry::Surface(s) => match s.closed_volume() {
            Some(v) => (v, "m³"),
            None if f.feature_type == InteropFeatureType::Terrain => (s.areas().1, "m²"),
            None => (s.areas().0, "m²"),
        },
        InteropGeometry::Parcel(p) => (p.area, "m²"),
        InteropGeometry::Alignment(a) => (a.horizontal.iter().map(|e| e.length).sum(), "m"),
        InteropGeometry::LineString(l) => (length(l), "m"),
        InteropGeometry::Pipe(p) => (length(&[p.start_point, p.end_point]), "m"),
        _ => return None,
    })
}

fn is_point(f: &InteropFeature) -> bool {
    matches!(f.geometry, InteropGeometry::Point(_) | InteropGeometry::Structure(_))
}

/// The lines of a feature; a surface gives its breaklines.
fn paths(g: &InteropGeometry) -> Vec<Vec<Point3D>> {
    let ring = |r: &Vec<Point3D>| r.iter().chain(r.first()).copied().collect::<Vec<_>>();
    match g {
        InteropGeometry::LineString(l) => vec![l.clone()],
        InteropGeometry::Polygon(r) => r.iter().map(ring).collect(),
        InteropGeometry::Surface(s) => s.breaklines.clone(),
        InteropGeometry::Parcel(p) => std::iter::once(&p.boundary).chain(&p.holes).map(ring).collect(),
        InteropGeometry::Building(b) => std::iter::once(&b.footprint).chain(&b.holes).map(ring).collect(),
        InteropGeometry::Pipe(p) => vec![vec![p.start_point, p.end_point]],
        InteropGeometry::Alignment(a) => {
            let mut l: Vec<Point3D> = a.stations.iter().map(|s| s.point).collect();
            // stations beyond the profile have height 0: hold the profile's end height
            if let (Some(i), Some(j)) = (l.iter().position(|p| p.z != 0.0), l.iter().rposition(|p| p.z != 0.0)) {
                let (a, b) = (l[i].z, l[j].z);
                l[..i].iter_mut().for_each(|p| p.z = a);
                l[j + 1..].iter_mut().for_each(|p| p.z = b);
            }
            vec![l]
        }
        // a 1 m cross
        InteropGeometry::Point(p) | InteropGeometry::Structure(engineering_interop::primitives::StructureData { location: p, .. }) => {
            let at = |dx, dy| Point3D::new(p.x + dx, p.y + dy, p.z);
            vec![vec![at(-0.5, 0.0), at(0.5, 0.0)], vec![at(0.0, -0.5), at(0.0, 0.5)]]
        }
        InteropGeometry::Raster(_) => Vec::new(),
    }
}

pub fn import_report(bytes: &[u8], req: &ImportRequest) -> Result<ImportReport, String> {
    let r = import_bytes(bytes).map_err(|e| e.to_string())?;
    let b = r.statistics.bounds.as_ref().ok_or_else(|| format!("nothing to show in this {:?} file. {}", r.format, r.warnings.join("; ")))?;
    let (min, max) = ([b.min_x, b.min_y, b.min_z], [b.max_x, b.max_y, b.max_z]);

    let crs = r.features.iter().find_map(|f| f.crs.as_ref());
    let epsg = req.projected.as_ref().map(|p| p.epsg);
    let origin = req.projected.as_ref().map_or([0.0; 3], |p| p.origin);
    let [x0, z0, x1, z1] = req.bounds;
    let overlaps = min[0] - origin[0] <= x1 && max[0] - origin[0] >= x0 && origin[1] - max[1] <= z1 && origin[1] - min[1] >= z0;
    // a file without a CRS over a tileset without one proves nothing
    let placement = match crs {
        Some(c) if Some(c.code) != epsg => Placement::OtherCrs,
        _ if !overlaps || epsg.is_none() => Placement::Elsewhere,
        Some(_) => Placement::Crs,
        None => Placement::Coordinates,
    };
    let in_place = matches!(placement, Placement::Crs | Placement::Coordinates);

    // LandXML plan features carry height 0 throughout
    let flat = |f: &InteropFeature| !matches!(f.geometry, InteropGeometry::Surface(_)) && f.geometry.points().all(|p| p.z == 0.0);
    let base = if in_place {
        origin[2]
    } else {
        let low = r.features.iter().filter(|f| !flat(f)).flat_map(|f| paths(&f.geometry).into_iter().flatten().map(|p| p.z).chain(f.geometry.points().filter(|_| matches!(f.geometry, InteropGeometry::Surface(_))).map(|p| p.z)).collect::<Vec<_>>()).fold(f64::INFINITY, f64::min);
        if low.is_finite() { low - req.ground } else { 0.0 }
    };
    let shift = if in_place { [origin[0], origin[1]] } else { [(min[0] + max[0]) / 2.0 - req.centre[0], (min[1] + max[1]) / 2.0 + req.centre[1]] };
    let local = |p: &Point3D, flat: bool| [p.x - shift[0], if flat { req.ground } else { p.z - base }, shift[1] - p.y];

    let (mut positions, mut indices, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    let (mut local_min, mut local_max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut push = |out: &mut Vec<f32>, p: [f64; 3]| {
        for k in 0..3 {
            local_min[k] = local_min[k].min(p[k]);
            local_max[k] = local_max[k].max(p[k]);
            out.push(p[k] as f32);
        }
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let (mut items, mut without_height) = (Vec::new(), 0);
    for f in &r.features {
        let flat = flat(f);
        without_height += flat as usize;
        let kind = kind(f);
        *counts.entry(kind.clone()).or_default() += 1;
        if let Some((value, unit)) = measure(f) {
            let faces = match &f.geometry {
                InteropGeometry::Surface(s) if unit == "m²" => Some([indices.len() / 3, indices.len() / 3 + s.triangles.as_ref().map_or(0, Vec::len)]),
                _ => None,
            };
            items.push(Item { kind, name: f.properties.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_string(), value, unit, faces });
        }
        if let InteropGeometry::Surface(s) = &f.geometry {
            let first = (positions.len() / 3) as u32;
            s.points.iter().for_each(|p| push(&mut positions, local(p, false)));
            indices.extend(s.triangles.iter().flatten().flatten().map(|&i| first + i as u32));
        }
        for path in paths(&f.geometry) {
            for w in path.windows(2) {
                push(&mut lines, local(&w[0], flat));
                push(&mut lines, local(&w[1], flat));
            }
        }
    }
    Ok(ImportReport {
        format: format!("{:?}", r.format),
        crs: crs.map(|c| format!("{}:{}", c.authority, c.code)),
        placement,
        min,
        max,
        local_min,
        local_max,
        warnings: r.warnings,
        without_height,
        surface_count: r.features.iter().filter(|f| matches!(f.geometry, InteropGeometry::Surface(_))).count(),
        has_lines: r.features.iter().any(|f| !is_point(f) && !paths(&f.geometry).is_empty()),
        has_points: r.features.iter().any(is_point),
        groups: counts.into_iter().map(|(kind, count)| Group { kind, count }).collect(),
        items,
        positions,
        indices,
        lines,
    })
}

pub fn import_report_json(bytes: &[u8], request: &str) -> Result<String, String> {
    let req: ImportRequest = serde_json::from_str(request).map_err(|e| format!("request: {e}"))?;
    serde_json::to_string(&import_report(bytes, &req)?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{terrain_export, ExportRequest};

    fn request(epsg: u32) -> ImportRequest {
        ImportRequest { projected: Some(Projected { epsg, origin: [1000.0, 2000.0, 100.0] }), bounds: [-50.0, -50.0, 50.0, 50.0], centre: [20.0, 30.0], ground: 7.0 }
    }

    /// Our own exports come back where they were.
    #[test]
    fn exports_return_to_their_place() {
        let points = vec![[0.0, 0.0, 5.0], [10.0, 0.0, 5.0], [0.0, 10.0, 5.0], [1.0, 2.0, 7.0]];
        for format in ["landxml", "citygml", "ifc"] {
            let text = terrain_export(&ExportRequest { points: points.clone(), format: format.into(), name: "t".into(), projected: request(2193).projected, contour_interval: 0.0, cell: None }).unwrap().bytes;
            let r = import_report(&text, &request(2193)).unwrap();
            assert_eq!(r.placement, Placement::Crs, "{format}");
            for p in &points {
                assert!(r.positions.chunks(3).any(|q| (q[0] as f64 - p[0]).abs() < 1e-3 && (q[2] as f64 - p[1]).abs() < 1e-3 && (q[1] as f64 - p[2]).abs() < 1e-3), "{format} {p:?}");
            }
            // faces still look up (+y)
            let v = |i: u32| { let k = i as usize * 3; [r.positions[k], r.positions[k + 1], r.positions[k + 2]] };
            for t in r.indices.chunks(3) {
                let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
                assert!((b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]) > 0.0, "{format}");
            }
            assert!((r.items[0].value - 50.0).abs() < 1e-3);

            // another CRS: centred on the requested spot, standing on the ground
            let r = import_report(&text, &request(32760)).unwrap();
            assert_eq!(r.placement, Placement::OtherCrs);
            assert!((r.local_min[0] - 15.0).abs() < 1e-3 && (r.local_max[2] - 35.0).abs() < 1e-3 && (r.local_min[1] - 7.0).abs() < 1e-3, "{:?}", r.local_min);
        }
    }

    #[test]
    fn plan_lines_lie_on_the_ground() {
        let xml = |n: f64| format!(r#"<LandXML><Units><Metric linearUnit="meter"/></Units><Alignments><Alignment name="A" length="5" staStart="0"><CoordGeom><Line><Start>{n} 1000</Start><End>{} 1003</End></Line></CoordGeom></Alignment></Alignments></LandXML>"#, n + 4.0);
        let r = import_report(xml(2000.0).as_bytes(), &request(2193)).unwrap();
        assert_eq!((r.placement, r.without_height, r.items[0].unit), (Placement::Coordinates, 1, "m"));
        assert_eq!(r.lines, [0.0, 7.0, 0.0, 3.0, 7.0, -4.0]);
        assert!((r.items[0].value - 5.0).abs() < 1e-9);
        let r = import_report(xml(9000.0).as_bytes(), &request(2193)).unwrap();
        assert_eq!((r.placement, r.surface_count, r.has_lines, r.has_points), (Placement::Elsewhere, 0, true, false));
        assert_eq!(r.lines, [18.5, 7.0, 32.0, 21.5, 7.0, 28.0]);
    }
}
