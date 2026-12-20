//! One export path for every format: fill a [`Scene`], then [`write`] it.
//!
//! To add a format, write a function `fn(&Scene, &mut Notes) -> InteropResult<Vec<u8>>` and give it a
//! line in [`FORMATS`]; the CLI and the web app list whatever is there. No C code, so all of it
//! runs in the browser.

mod bim;
mod cad;
mod city;
mod gis;
mod mesh;
pub mod solid;

use crate::error::{InteropError, InteropResult};
use crate::primitives::*;
use crate::terrain_export::{landxml, TerrainMesh};
use serde::Serialize;
use solid::Kind;
use std::borrow::Cow;

/// Easting, northing, height in metres, relative to `origin`.
#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub name: String,
    /// EPSG code of the projected CRS; None when unknown or local.
    pub epsg: Option<u32>,
    pub origin: [f64; 3],
    pub surfaces: Vec<Surface>,
    pub lines: Vec<Line>,
    pub points: Vec<(String, [f64; 3])>,
    pub raster: Option<Raster>,
    pub buildings: Vec<Building>,
    /// Upright round things: lamp posts, sign posts, masts.
    pub columns: Vec<Column>,
    /// Assumed thickness of the buildings' walls, roofs and floors in BIM formats, metres.
    pub thickness: f64,
}

/// A vertical cylinder: a column in IFC, a mesh in the other formats.
#[derive(Debug, Clone, Default)]
pub struct Column {
    pub name: String,
    /// What it is: "Pole"...
    pub layer: String,
    /// Centre of the foot.
    pub foot: [f64; 3],
    pub height: f64,
    pub diameter: f64,
}

impl Column {
    fn surface(&self) -> Surface {
        const N: u32 = 12;
        let r = self.diameter / 2.0;
        let [x, y, z] = self.foot;
        let mut points: Vec<[f64; 3]> = Vec::new();
        for k in 0..N {
            let (s, c) = (k as f64 * std::f64::consts::TAU / N as f64).sin_cos();
            points.extend([[x + r * c, y + r * s, z], [x + r * c, y + r * s, z + self.height]]);
        }
        points.extend([self.foot, [x, y, z + self.height]]);
        let faces = (0..N)
            .flat_map(|k| {
                let (a, b) = (2 * k, 2 * ((k + 1) % N));
                [[a, b, b + 1], [a, b + 1, a + 1], [2 * N, b, a], [2 * N + 1, a + 1, b + 1]]
            })
            .collect();
        Surface { name: self.name.clone(), layer: self.layer.clone(), points, faces }
    }
}

/// A scanned building: its outer shell as triangles, outward. Formats with building parts split it
/// into roofs, walls and floor; the others get those as surfaces.
#[derive(Debug, Clone, Default)]
pub struct Building {
    pub name: String,
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<[u32; 3]>,
    /// Ground level at the building.
    pub base: f64,
    pub attributes: Vec<(String, serde_json::Value)>,
    /// Windows and doors in the walls of a closed building; only IFC writes them.
    pub openings: Vec<Opening>,
    /// The walls that were measured; the others come from another source.
    pub seen: Vec<Seen>,
    /// Colour of each of `faces`; empty: the usual one.
    pub colours: Vec<[u8; 3]>,
}

/// An upright rectangle in a wall's outer face.
#[derive(Debug, Clone, Default)]
pub struct Opening {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub bottom: f64,
    pub top: f64,
    pub door: bool,
}

/// A stretch of wall in plan that the scan measured.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// How far it was moved to the scan, and the spread of the points about it, metres.
    pub offset: f64,
    pub rmse: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Surface {
    pub name: String,
    /// What it is: an IFC class, "Terrain"...
    pub layer: String,
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<[u32; 3]>,
}

#[derive(Debug, Clone, Default)]
pub struct Line {
    pub name: String,
    pub layer: String,
    /// One open line, or the exterior and holes of an area (not repeating the first point).
    pub rings: Vec<Vec<[f64; 3]>>,
    pub closed: bool,
}

/// Values at cell centres, rows from north to south; NaN = no data.
#[derive(Debug, Clone, Default)]
pub struct Raster {
    /// West and north edge, relative to the origin.
    pub west: f64,
    pub north: f64,
    pub cell: f64,
    pub columns: usize,
    pub rows: usize,
    /// Written as they are: the scene's height origin is not added.
    pub values: Vec<f64>,
}

/// What the file does not hold, or the reader should know.
pub type Notes = Vec<String>;

#[derive(Clone, Copy, Serialize)]
pub struct Format {
    pub id: &'static str,
    pub label: &'static str,
    pub extension: &'static str,
    /// What it can hold.
    pub surfaces: Holds,
    pub lines: bool,
    pub points: bool,
    pub raster: bool,
    /// Buildings with their parts and attributes, not only their surfaces.
    pub buildings: bool,
    #[serde(skip)]
    write: fn(&Scene, &mut Notes) -> InteropResult<Vec<u8>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    None,
    /// One terrain surface.
    Terrain,
    Any,
}

pub const FORMATS: &[Format] = &[
    Format { id: "landxml", label: "LandXML", extension: "xml", surfaces: Holds::Terrain, lines: false, points: false, raster: false, buildings: false, write: |s, n| Ok(landxml(&terrain(s, n)?)?.into_bytes()) },
    Format { id: "ifc", label: "IFC", extension: "ifc", surfaces: Holds::Any, lines: false, points: false, raster: false, buildings: true, write: bim::ifc },
    Format { id: "citygml", label: "CityGML", extension: "gml", surfaces: Holds::Any, lines: false, points: false, raster: false, buildings: true, write: city::citygml },
    Format { id: "cityjson", label: "CityJSON", extension: "city.json", surfaces: Holds::Any, lines: false, points: false, raster: false, buildings: true, write: city::cityjson },
    Format { id: "dxf", label: "DXF", extension: "dxf", surfaces: Holds::Any, lines: true, points: true, raster: false, buildings: false, write: cad::dxf },
    Format { id: "glb", label: "glTF (GLB)", extension: "glb", surfaces: Holds::Any, lines: true, points: false, raster: false, buildings: false, write: mesh::glb },
    Format { id: "obj", label: "OBJ", extension: "obj", surfaces: Holds::Any, lines: true, points: false, raster: false, buildings: false, write: mesh::obj },
    Format { id: "stl", label: "STL", extension: "stl", surfaces: Holds::Any, lines: false, points: false, raster: false, buildings: false, write: mesh::stl },
    Format { id: "geotiff", label: "GeoTIFF", extension: "tif", surfaces: Holds::None, lines: false, points: false, raster: true, buildings: false, write: gis::geotiff },
    Format { id: "asc", label: "Esri ASCII", extension: "asc", surfaces: Holds::None, lines: false, points: false, raster: true, buildings: false, write: gis::ascii_grid },
    Format { id: "geojson", label: "GeoJSON", extension: "geojson", surfaces: Holds::None, lines: true, points: true, raster: false, buildings: false, write: gis::geojson },
    Format { id: "csv", label: "CSV", extension: "csv", surfaces: Holds::None, lines: false, points: true, raster: false, buildings: false, write: gis::csv },
];

/// By id, or by file extension.
pub fn format(id: &str) -> InteropResult<&'static Format> {
    let id = id.to_ascii_lowercase();
    let alias = match id.as_str() {
        "tiff" => "tif",
        "json" => "geojson",
        "gltf" => "glb",
        other => other,
    };
    FORMATS
        .iter()
        .find(|f| f.id == alias || f.extension == alias)
        .ok_or_else(|| InteropError::UnsupportedFormat(format!("{id:?}; one of {}", FORMATS.iter().map(|f| f.id).collect::<Vec<_>>().join(", "))))
}

pub fn write(format: &Format, scene: &Scene) -> InteropResult<(Vec<u8>, Notes)> {
    check(scene)?;
    let openings: usize = scene.buildings.iter().map(|b| b.openings.len()).sum();
    let shells = if format.buildings || format.surfaces != Holds::Any { Cow::Borrowed(scene) } else { scene.with_shells() };
    let mut scene = &*shells;
    let mut with_columns;
    if format.id != "ifc" && !scene.columns.is_empty() {
        with_columns = scene.clone();
        with_columns.surfaces.extend(scene.columns.iter().map(Column::surface));
        with_columns.columns.clear();
        scene = &with_columns;
    }
    let mut notes = Notes::new();
    let has = [
        (scene.surfaces.len(), format.surfaces != Holds::None, "surfaces"),
        (scene.lines.len(), format.lines, "lines"),
        (scene.points.len(), format.points, "points"),
        (scene.raster.is_some() as usize, format.raster, "grids"),
        (scene.buildings.len(), format.buildings, "buildings"),
        (scene.columns.len(), true, "columns"),
    ];
    if !has.iter().any(|(n, held, _)| *n > 0 && *held) {
        return Err(InteropError::UnsupportedFeature(format!("there is nothing here that {} can hold", format.label)));
    }
    for (n, held, what) in has {
        // LandXML says itself which lines it takes
        if n > 0 && !held && !(what == "lines" && format.surfaces == Holds::Terrain) {
            notes.push(format!("{} holds no {what}: {n} left out", format.label));
        }
    }
    if openings > 0 && format.id != "ifc" {
        notes.push(format!("{openings} windows and doors of closed buildings left out: only IFC holds them"));
    }
    let bytes = (format.write)(scene, &mut notes)?;
    Ok((bytes, notes))
}

fn check(s: &Scene) -> InteropResult<()> {
    let bad = |what: &str| Err(InteropError::InvalidGeometry(what.into()));
    let finite = |p: &[f64; 3]| p.iter().all(|v| v.is_finite());
    if !finite(&s.origin) || !s.vertices().all(finite) {
        return bad("non-finite coordinate");
    }
    if s.columns.iter().any(|c| !finite(&c.foot) || !(c.height > 0.0 && c.diameter > 0.0) || !(c.height + c.diameter).is_finite()) {
        return bad("column size");
    }
    if s.surfaces.iter().any(|s| s.faces.iter().flatten().any(|&i| i as usize >= s.points.len())) {
        return bad("face index out of range");
    }
    if s.buildings.iter().any(|b| b.faces.is_empty() || b.faces.iter().flatten().any(|&i| i as usize >= b.points.len()) || !b.base.is_finite()) {
        return bad("building without triangles, or face index out of range");
    }
    let fine = |v: &[f64]| v.iter().all(|v| v.is_finite());
    if s.buildings.iter().any(|b| b.openings.iter().any(|o| !fine(&[o.a[0], o.a[1], o.b[0], o.b[1], o.bottom, o.top])) || b.seen.iter().any(|w| !fine(&[w.a[0], w.a[1], w.b[0], w.b[1], w.offset, w.rmse]))) {
        return bad("non-finite opening or measured wall");
    }
    if !s.buildings.is_empty() && !(0.01..=2.0).contains(&s.thickness) {
        return bad("thickness must be 0.01 to 2 m");
    }
    if s.raster.as_ref().is_some_and(|r| r.values.len() != r.columns * r.rows || r.values.is_empty() || !(r.cell > 0.0) || !(r.west + r.north).is_finite()) {
        return bad("grid size");
    }
    Ok(())
}

/// What importers and exporters call a ground surface.
fn is_terrain(layer: &str) -> bool {
    ["", "Terrain", "Surface", "ReliefFeature", "TINRelief", "IfcGeographicElement", "IfcSite"].iter().any(|t| t.eq_ignore_ascii_case(layer))
}

/// The single surface that LandXML takes, with its contours.
fn terrain(s: &Scene, notes: &mut Notes) -> InteropResult<TerrainMesh> {
    let [surface] = &s.surfaces[..] else {
        return Err(InteropError::UnsupportedFeature(format!("this format takes one terrain surface, not {}; use IFC, DXF, GLB or OBJ", s.surfaces.len())));
    };
    let levels: Vec<_> = s
        .lines
        .iter()
        .filter(|l| l.layer.starts_with(CONTOURS))
        .flat_map(|l| &l.rings)
        .filter(|r| !r.is_empty())
        .map(|r| (r[0][2], r.iter().map(|p| [p[0], p[1]]).collect()))
        .collect();
    let left = s.lines.len() - levels.len();
    if left > 0 {
        notes.push(format!("lines are not written in this format: {left} left out"));
    }
    let name = if surface.name.is_empty() { &s.name } else { &surface.name };
    Ok(TerrainMesh { name: name.clone(), epsg: s.epsg, origin: s.origin, points: surface.points.clone(), faces: surface.faces.clone(), contours: levels })
}

/// Layer name (prefix) of contour lines.
pub const CONTOURS: &str = "Contours";

impl Scene {
    fn world(&self, p: &[f64; 3]) -> [f64; 3] {
        std::array::from_fn(|k| p[k] + self.origin[k])
    }

    fn vertices(&self) -> impl Iterator<Item = &[f64; 3]> {
        let lines = self.lines.iter().flat_map(|l| l.rings.iter().flatten());
        self.surfaces.iter().flat_map(|s| &s.points).chain(self.buildings.iter().flat_map(|b| &b.points)).chain(lines).chain(self.points.iter().map(|p| &p.1))
    }

    /// Buildings as roof, wall and floor surfaces.
    fn with_shells(&self) -> Cow<'_, Scene> {
        if self.buildings.is_empty() {
            return Cow::Borrowed(self);
        }
        let mut s = self.clone();
        for b in std::mem::take(&mut s.buildings) {
            let solid = solid::Solid::new(&b.points, &b.faces);
            for (kind, part) in [(Kind::Roof, "roof"), (Kind::Wall, "wall"), (Kind::Floor, "floor")] {
                let mut t = Surface { name: format!("{} {part}", b.name), layer: format!("Building_{part}"), ..Default::default() };
                let mut ids = std::collections::HashMap::new();
                for f in solid.faces.iter().filter(|f| f.kind == kind).flat_map(|f| &f.triangles) {
                    let f = f.map(|i| {
                        *ids.entry(i).or_insert_with(|| {
                            t.points.push(solid.points[i as usize]);
                            t.points.len() as u32 - 1
                        })
                    });
                    t.faces.push(f);
                }
                if !t.faces.is_empty() {
                    s.surfaces.push(t);
                }
            }
        }
        Cow::Owned(s)
    }

    /// For formats with 32-bit coordinates.
    fn relative_note(&self, notes: &mut Notes) {
        if self.origin != [0.0; 3] {
            let [e, n, h] = self.origin;
            notes.push(format!("coordinates are relative to E {e:.3}, N {n:.3}, H {h:.3}{}", self.epsg.map_or(String::new(), |c| format!(" (EPSG:{c})"))));
        }
    }

    /// Everything read from a file.
    pub fn from_import(name: &str, r: &ImportResult) -> Self {
        // whole metres near the model, so that local coordinates are small
        let far = |b: &BoundingBox| b.min_x.abs().max(b.min_y.abs()) > 10_000.0;
        let origin = r.statistics.bounds.as_ref().filter(|b| far(b)).map_or([0.0; 3], |b| [b.min_x.floor(), b.min_y.floor(), 0.0]);
        let at = |p: &Point3D| [p.x - origin[0], p.y - origin[1], p.z - origin[2]];
        let ring = |r: &Vec<Point3D>| {
            let mut v: Vec<_> = r.iter().map(at).collect();
            if v.len() > 1 && v.first() == v.last() {
                v.pop();
            }
            v
        };
        let epsg = r.features.iter().find_map(|f| f.crs.as_ref()).filter(|c| c.authority.eq_ignore_ascii_case("EPSG")).map(|c| c.code);
        let mut s = Scene { name: name.into(), epsg, origin, ..Default::default() };
        for f in &r.features {
            let text = |k: &str| f.properties.get(k).and_then(|v| v.as_str()).map(str::to_string);
            let name = text("name").unwrap_or_default();
            let layer = text("class").unwrap_or_else(|| format!("{:?}", f.feature_type));
            let mut line = |rings, closed| s.lines.push(Line { name: name.clone(), layer: layer.clone(), rings, closed });
            match &f.geometry {
                InteropGeometry::Surface(t) => {
                    for b in &t.breaklines {
                        s.lines.push(Line { name: name.clone(), layer: "Breaklines".into(), rings: vec![b.iter().map(at).collect()], closed: false });
                    }
                    let faces = t.triangles.iter().flatten().map(|f| f.map(|i| i as u32)).collect();
                    s.surfaces.push(Surface { name, layer, points: t.points.iter().map(at).collect(), faces });
                }
                InteropGeometry::LineString(l) => line(vec![l.iter().map(at).collect()], false),
                InteropGeometry::Alignment(a) => line(vec![a.stations.iter().map(|s| at(&s.point)).collect()], false),
                InteropGeometry::Pipe(p) => line(vec![vec![at(&p.start_point), at(&p.end_point)]], false),
                InteropGeometry::Polygon(r) => line(r.iter().map(ring).collect(), true),
                InteropGeometry::Parcel(p) => line(std::iter::once(&p.boundary).chain(&p.holes).map(ring).collect(), true),
                InteropGeometry::Building(b) => line(std::iter::once(&b.footprint).chain(&b.holes).map(ring).collect(), true),
                InteropGeometry::Point(p) => s.points.push((name, at(p))),
                InteropGeometry::Structure(t) => s.points.push((name, at(&t.location))),
                InteropGeometry::Raster(_) => {}
            }
        }
        s.lines.retain(|l| !l.rings.is_empty() && l.rings.iter().all(|r| r.len() > 1));
        s
    }
}

#[cfg(test)]
pub(crate) fn sample() -> Scene {
    let points = vec![[0.0, 0.0, 1.0], [10.0, 0.0, 1.0], [10.0, 10.0, 2.0], [0.0, 10.0, 2.0]];
    Scene {
        columns: vec![],
        name: "Démo & <test>".into(),
        epsg: Some(2193),
        origin: [1_752_639.0, 5_860_319.0, -8.0],
        surfaces: vec![Surface { name: "pad".into(), layer: "Terrain".into(), points, faces: vec![[0, 1, 2], [0, 2, 3]] }],
        lines: vec![
            Line { name: "1.5".into(), layer: "Contours".into(), rings: vec![vec![[0.0, 5.0, 1.5], [10.0, 5.0, 1.5]]], closed: false },
            Line {
                name: "قطعة".into(),
                layer: "Parcel".into(),
                rings: vec![vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0]], vec![[2.0, 1.0, 0.0], [3.0, 1.0, 0.0], [3.0, 2.0, 0.0]]],
                closed: true,
            },
        ],
        points: vec![("P,1".into(), [1.0, 2.0, 3.0])],
        thickness: 0.2,
        buildings: vec![],
        raster: Some(Raster { west: 0.0, north: 4.0, cell: 2.0, columns: 3, rows: 2, values: vec![1.0, 2.0, 3.0, 4.0, 5.0, f64::NAN] }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_writes_and_names_what_it_leaves_out() {
        for f in FORMATS {
            let (bytes, notes) = write(f, &sample()).unwrap_or_else(|e| panic!("{}: {e}", f.id));
            assert!(bytes.len() > 40, "{}", f.id);
            assert_eq!(notes.iter().any(|n| n.contains("grids")), !f.raster, "{} {notes:?}", f.id);
            assert_eq!(notes.iter().any(|n| n.contains("lines")), !f.lines, "{} {notes:?}", f.id);
            assert!(write(f, &Scene::default()).is_err(), "{}", f.id);
            let mut bad = sample();
            bad.surfaces[0].faces[0] = [0, 1, 9];
            assert!(write(f, &bad).is_err());
        }
        assert_eq!((format("TIFF").unwrap().id, format("xml").unwrap().id), ("geotiff", "landxml"));
        assert!(format("dwg").is_err());
    }

    #[test]
    fn imported_files_keep_their_coordinates() {
        let (xml, _) = write(format("landxml").unwrap(), &sample()).unwrap();
        let s = Scene::from_import("x", &crate::import::import_bytes(&xml).unwrap());
        assert_eq!((s.epsg, s.surfaces.len()), (Some(2193), 1));
        let p = s.world(&s.surfaces[0].points[2]);
        assert!((p[0] - 1_752_649.0).abs() < 1e-6 && (p[1] - 5_860_329.0).abs() < 1e-6 && (p[2] + 6.0).abs() < 1e-6, "{p:?}");
    }

    fn town() -> Scene {
        let (points, faces) = solid::house();
        let attributes = vec![("roof_type".into(), "gable".into()), ("lidar_points".into(), 1200.into()), ("scan_rmse_m".into(), 0.05.into())];
        let b = |name: &str| Building { name: name.into(), points: points.clone(), faces: faces.clone(), base: 0.0, attributes: attributes.clone(), ..Default::default() };
        Scene { buildings: vec![b("1"), b("بيت <2>")], lines: vec![], points: vec![], raster: None, ..sample() }
    }

    #[test]
    fn buildings_in_bim_and_city_formats() {
        let get = |id: &str| {
            let (b, notes) = write(format(id).unwrap(), &town()).unwrap();
            (String::from_utf8(b).unwrap(), notes)
        };
        let count = |d: &str, what: &str| d.matches(what).count();
        let (d, notes) = get("ifc");
        assert_eq!([count(&d, "=IFCBUILDING("), count(&d, "=IFCWALL("), count(&d, ".ROOF.)"), count(&d, ".BASESLAB.)"), count(&d, "=IFCGEOGRAPHICELEMENT(")], [2, 8, 4, 2, 1]);
        assert!(d.contains("'GrossVolume',$,#5,240.0000") && d.contains("'FootprintArea',$,#4,60.0000"), "{d}");
        assert!(notes.iter().any(|n| n.contains("assumed (0.2 m")), "{notes:?}");
        // the same model gives the same GlobalIds, all different from each other
        let guids = |d: &str| -> Vec<String> { d.lines().filter(|l| !l.contains("HEADER")).filter_map(|l| l.split_once("('")).map(|(_, g)| g.split('\'').next().unwrap().to_string()).filter(|g| g.len() == 22 && !g.contains(' ')).collect() };
        let all = guids(&d);
        assert_eq!(all, guids(&get("ifc").0));
        assert!(all.len() > 30 && all.iter().collect::<std::collections::HashSet<_>>().len() == all.len());

        let (g, notes) = get("citygml");
        assert_eq!([count(&g, "<bldg:Building "), count(&g, "<bldg:RoofSurface "), count(&g, "<bldg:WallSurface "), count(&g, "<bldg:lod2Solid>")], [2, 4, 8, 2]);
        assert!(!notes.iter().any(|n| n.contains("not closed")), "{notes:?}");
        let r = crate::import::import_bytes(g.as_bytes()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);

        let j: serde_json::Value = serde_json::from_str(&get("cityjson").0).unwrap();
        let b = &j["CityObjects"]["building_0_1"];
        assert_eq!((b["geometry"][0]["type"].as_str(), b["geometry"][0]["boundaries"][0].as_array().unwrap().len()), (Some("Solid"), 7));
        assert_eq!(b["attributes"]["measuredHeight"], 5.0);

        // elsewhere: roofs, walls and floors on their own layers
        let (d, _) = get("dxf");
        assert!(d.contains("BUILDING_ROOF") && count(&d, "3DFACE") == 2 + 2 * 16, "{}", count(&d, "3DFACE"));
        assert!(write(format("landxml").unwrap(), &town()).unwrap().1.iter().any(|n| n.contains("no buildings")));
    }
}
