//! Scan to BIM: the buildings that `mpt lidar` modelled from a point cloud, measured against that
//! cloud and exported with their parts (roofs, walls, floor) and attributes.

use crate::engineering::{terrain_mesh, Projected};
use crate::export::{write, Exported};
use engineering_interop::export::solid::{Kind, Solid};
use engineering_interop::export::{format, Building, Column, Opening, Seen, Holds, Scene, Surface};
use mpt_format::{decode::decode_tile, ColumnValues, Layer, MeshLayer};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

type P = [f64; 3];

/// One building of a "buildings" tile layer.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Item {
    pub name: String,
    /// Height above the ground around it, as the reconstruction measured it.
    pub height: Option<f64>,
    /// First and past-the-last triangle.
    pub faces: [usize; 2],
    #[serde(default)]
    pub attributes: Vec<(String, Value)>,
    /// Openings in its walls and the walls that the scan measured, for buildings of a street scan.
    #[serde(skip)]
    pub openings: Vec<Opening>,
    #[serde(skip)]
    pub seen: Vec<Seen>,
    /// Colour of each triangle, when an aerial photo gave the roofs theirs.
    #[serde(skip)]
    pub colours: Vec<[u8; 3]>,
}

#[derive(Deserialize, Default)]
pub struct BuildingsRequest {
    pub name: String,
    #[serde(default)]
    pub items: Vec<Item>,
    pub projected: Option<Projected>,
    /// Ground points [x, z, height] to add as terrain; empty = none.
    #[serde(default)]
    pub ground: Vec<P>,
    /// Assumed thickness of walls, roofs and floors, metres.
    #[serde(default)]
    pub thickness: Option<f64>,
    /// Edits made in the viewer, applied to the buildings before they are written.
    #[serde(default)]
    pub edits: Vec<Edit>,
    /// x, height, z of the triangles' vertices.
    #[serde(skip)]
    pub positions: Vec<f64>,
    #[serde(skip)]
    pub indices: Vec<u32>,
    /// x, height, z of the scan's building points (class 6); empty = not measured.
    #[serde(skip)]
    pub scan: Vec<f32>,
    /// Poles of a scan from the street, in the export's frame (east, north, height).
    #[serde(skip)]
    pub columns: Vec<Column>,
    /// Mesh layers of tiles whose walls have photos on their relief, and the area asked for.
    #[serde(skip)]
    pub pictures: Arc<Vec<MeshLayer>>,
    #[serde(skip)]
    pub area: [f64; 4],
}

/// A building moved, turned or raised in the viewer, about a pivot in the tileset's local frame
/// (x east, y up, z south): the centre of its footprint at its base.
#[derive(Deserialize, Clone, Debug)]
pub struct Edit {
    pub building_id: String,
    pub pivot: [f64; 3],
    #[serde(default)]
    pub east: f64,
    #[serde(default)]
    pub north: f64,
    /// Degrees, anticlockwise seen from above.
    #[serde(default)]
    pub turn: f64,
    #[serde(default = "one")]
    pub height: f64,
    /// Faces pushed or pulled, applied first.
    #[serde(default)]
    pub pushes: Vec<Push>,
}

/// Vertices on the plane n·p = d (local frame, n of unit length) move `by` metres along n.
#[derive(Deserialize, Clone, Debug)]
pub struct Push {
    pub n: [f64; 3],
    pub d: f64,
    pub by: f64,
    /// The picked face's bounds in the local frame [min x, y, z, max x, y, z]; only vertices inside move.
    #[serde(default)]
    pub r#box: Option<[f64; 6]>,
}

/// As in the viewer (`ON_PLANE` in src/workspace/buildingEdits.ts).
const ON_PLANE: f64 = 0.05;

/// A point of the export frame (east, north, height) after the pushes.
fn pushed(p: [f64; 3], pushes: &[Push]) -> [f64; 3] {
    let local = [p[0], p[2], -p[1]];
    let mut q = local;
    for s in pushes {
        let inside = s.r#box.is_none_or(|b| (0..3).all(|k| local[k] >= b[k] && local[k] <= b[k + 3]));
        if inside && (s.n[0] * local[0] + s.n[1] * local[1] + s.n[2] * local[2] - s.d).abs() <= ON_PLANE {
            for k in 0..3 {
                q[k] += s.n[k] * s.by;
            }
        }
    }
    [q[0], -q[2], q[1]]
}

fn one() -> f64 {
    1.0
}

/// The id a building is edited by: its `building_id` attribute, else its name.
fn edit_id(b: &Building) -> String {
    b.attributes.iter().find(|(k, _)| k == "building_id").map(|(_, v)| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_else(|| b.name.clone())
}

/// Apply viewer edits to buildings in the export frame (east, north, height). Returns how many changed.
pub fn apply_edits(buildings: &mut [Building], edits: &[Edit]) -> usize {
    let mut changed = 0;
    for b in buildings.iter_mut() {
        let id = edit_id(b);
        let Some(e) = edits.iter().find(|e| e.building_id == id) else { continue };
        // pivot in the export frame
        let (pe, pn, ph) = (e.pivot[0], -e.pivot[2], e.pivot[1]);
        let (sin, cos) = e.turn.to_radians().sin_cos();
        let plan = |p: [f64; 2]| {
            let (dx, dy) = (p[0] - pe, p[1] - pn);
            [pe + dx * cos - dy * sin + e.east, pn + dx * sin + dy * cos + e.north]
        };
        let up = |h: f64| ph + (h - ph) * e.height;
        for p in &mut b.points {
            *p = pushed(*p, &e.pushes);
            let q = plan([p[0], p[1]]);
            *p = [q[0], q[1], up(p[2])];
        }
        for o in &mut b.openings {
            o.a = plan(o.a);
            o.b = plan(o.b);
            o.bottom = up(o.bottom);
            o.top = up(o.top);
        }
        for s in &mut b.seen {
            s.a = plan(s.a);
            s.b = plan(s.b);
        }
        b.base = up(b.base);
        b.attributes.push(("edited".into(), serde_json::json!({ "east_m": e.east, "north_m": e.north, "turn_deg": e.turn, "height_factor": e.height, "faces_pushed": e.pushes.len() })));
        changed += 1;
    }
    changed
}

/// ASPRS class of building points.
const BUILDING: u8 = 6;

impl BuildingsRequest {
    /// The buildings centred in `area` (min x, min z, max x, max z, local metres) and the building
    /// points in it, from one of the most detailed tiles.
    pub fn add_tile(&mut self, bytes: &[u8], area: [f64; 4]) -> Result<(), String> {
        let tile = decode_tile(bytes).map_err(|e| format!("{e:?}"))?;
        let relief = tile.layers.iter().any(|l| matches!(l, Layer::Mesh(m) if m.name == "relief"));
        self.area = area;
        for layer in &tile.layers {
            if let Layer::Mesh(m) = layer {
                // the other tiles of such a street have buildings without photos
                if (relief || m.name != "openings") && crate::pictures::LAYERS.contains(&m.name.as_str()) {
                    Arc::make_mut(&mut self.pictures).push(m.clone());
                }
            }
            match layer {
                Layer::Mesh(m) if m.name == "buildings" => self.add_layer(m, area),
                Layer::Mesh(m) if m.name == "poles" => self.add_poles(m, area),
                Layer::Points(p) => {
                    let Some(classes) = &p.classification else { continue };
                    for (q, _) in p.positions.iter().zip(classes).filter(|(_, c)| **c == BUILDING) {
                        let p = p.bounds.dequantize(*q);
                        if within(area, p[0], p[2]) {
                            self.scan.extend(p.map(|v| v as f32));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn add_poles(&mut self, m: &MeshLayer, area: [f64; 4]) {
        let column = |name: &str| {
            m.features.columns.iter().find(|c| c.name == name).and_then(|c| match &c.values {
                ColumnValues::F64(v) => Some(v),
                _ => None,
            })
        };
        let (Some(x), Some(z), Some(ground), Some(height), Some(diameter)) = (column("x"), column("z"), column("ground"), column("height"), column("diameter")) else { return };
        for i in 0..m.features.count {
            let (Some(x), Some(z), Some(ground), Some(height), Some(diameter)) = (x[i], z[i], ground[i], height[i], diameter[i]) else { continue };
            if within(area, x, z) {
                self.columns.push(Column { name: format!("Pole {}", self.columns.len() + 1), layer: "Pole".into(), foot: [x, 0.0 - z, ground], height, diameter });
            }
        }
    }

    fn add_layer(&mut self, m: &MeshLayer, area: [f64; 4]) {
        let Some(ids) = &m.feature_ids else { return };
        let mut of: Vec<Vec<u32>> = vec![Vec::new(); m.features.count];
        for t in m.indices.chunks_exact(3) {
            if let Some(v) = of.get_mut(ids[t[0] as usize] as usize) {
                v.extend(t);
            }
        }
        let base = (self.positions.len() / 3) as u32;
        self.positions.extend(m.positions.iter().flat_map(|q| m.bounds.dequantize(*q)));
        for (row, index) in of.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            let mid = |k: usize| index.iter().map(|&i| self.positions[(base + i) as usize * 3 + k]).sum::<f64>() / index.len() as f64;
            if !within(area, mid(0), mid(2)) {
                continue;
            }
            let mut item = Item { name: (row + 1).to_string(), ..Default::default() };
            // walls that a photo lies on: their vertices are white, their colour is listed
            let mut pictured: Vec<[f64; 7]> = vec![];
            for c in &m.features.columns {
                let v: Value = match &c.values {
                    ColumnValues::Str(v) => v[row].clone().into(),
                    ColumnValues::F64(v) => v[row].into(),
                    ColumnValues::I64(v) => v[row].into(),
                    ColumnValues::Bool(v) => v[row].into(),
                };
                match c.name.as_str() {
                    "building_id" => item.name = v.to_string(),
                    "height" => item.height = v.as_f64(),
                    "class" => {}
                    "scan_walls" => {
                        let w: Vec<[f64; 6]> = v.as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
                        item.seen = w.into_iter().map(|w| Seen { a: [w[0], 0.0 - w[1]], b: [w[2], 0.0 - w[3]], offset: w[4], rmse: w[5] }).collect();
                    }
                    "photo_walls" => {
                        let w: Vec<[f64; 7]> = v.as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
                        pictured = w;
                    }
                    "scan_openings" => {
                        let w: Vec<[f64; 7]> = v.as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
                        item.openings = w.into_iter().map(|w| Opening { a: [w[0], 0.0 - w[1]], b: [w[2], 0.0 - w[3]], bottom: w[4], top: w[5], door: w[6] > 0.5 }).collect();
                    }
                    "roof_colour_source" if v == "none" => {}
                    "roof_colour_source" => {
                        if let Some(c) = &m.colors {
                            item.colours = index.chunks_exact(3).map(|t| c[t[0] as usize]).map(|c| [c[0], c[1], c[2]]).collect();
                        }
                        item.attributes.push((c.name.clone(), v));
                    }
                    _ if v.is_null() => {}
                    _ => item.attributes.push((c.name.clone(), v)),
                }
            }
            if !pictured.is_empty() {
                if item.colours.is_empty() {
                    item.colours = index.chunks_exact(3).map(|t| m.colors.as_ref().map_or([255; 3], |c| [c[t[0] as usize][0], c[t[0] as usize][1], c[t[0] as usize][2]])).collect();
                }
                for (t, c) in index.chunks_exact(3).zip(&mut item.colours).filter(|(_, c)| **c == [255; 3]) {
                    let p: Vec<[f64; 2]> = t.iter().map(|&i| (base + i) as usize * 3).map(|i| [self.positions[i], self.positions[i + 2]]).collect();
                    // how far the triangle is off the wall's line
                    let off = |w: &[f64; 7]| {
                        let (d, l) = ([w[2] - w[0], w[3] - w[1]], (w[2] - w[0]).hypot(w[3] - w[1]).max(1e-9));
                        p.iter().map(|q| {
                            let r = [q[0] - w[0], q[1] - w[1]];
                            let u = (r[0] * d[0] + r[1] * d[1]) / l;
                            ((r[0] * d[1] - r[1] * d[0]) / l).abs().max(0.0 - u).max(u - l)
                        }).fold(0.0, f64::max)
                    };
                    if let Some(w) = pictured.iter().min_by(|a, b| off(a).total_cmp(&off(b))).filter(|w| off(w) < 1.6) {
                        // in steps, so that a model has tens of wall styles and not one per wall
                        *c = [w[4], w[5], w[6]].map(|v| ((v / 12.0).round() * 12.0).min(252.0) as u8);
                    }
                }
            }
            let first = self.indices.len() / 3;
            self.indices.extend(index.iter().map(|i| base + i));
            item.faces = [first, self.indices.len() / 3];
            self.items.push(item);
        }
    }
}

fn within(a: [f64; 4], x: f64, z: f64) -> bool {
    x >= a[0] && x <= a[2] && z >= a[1] && z <= a[3]
}

/// Distances from scan points to the model.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ScanFit {
    pub points: usize,
    pub rmse: f64,
    pub median: f64,
    pub p95: f64,
    /// Share of the points within 10 and 20 cm.
    pub within_10cm: f64,
    pub within_20cm: f64,
}

#[derive(Serialize)]
pub struct BuildingRow {
    pub name: String,
    /// Centre in local metres.
    pub x: f64,
    pub z: f64,
    /// Ground level, metres.
    pub base: f64,
    pub height: f64,
    pub footprint: f64,
    pub roofs: usize,
    pub walls: usize,
    pub closed: bool,
    pub volume: f64,
    pub scan: Option<ScanFit>,
}

#[derive(Serialize)]
pub struct BuildingsReport {
    pub buildings: Vec<BuildingRow>,
    pub closed: usize,
    pub footprint: f64,
    /// Of the closed buildings.
    pub volume: f64,
    pub scan: Option<ScanFit>,
    /// Building points more than `REACH` from any model: parts or buildings that are not modelled.
    pub unmodelled: f64,
}

/// Points farther than this from every building are not compared, metres.
pub const REACH: f64 = 1.0;

fn fit(mut d: Vec<f64>) -> Option<ScanFit> {
    if d.is_empty() {
        return None;
    }
    d.sort_by(f64::total_cmp);
    let n = d.len();
    let share = |limit: f64| d.partition_point(|v| *v <= limit) as f64 / n as f64;
    Some(ScanFit {
        points: n,
        rmse: (d.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt(),
        median: d[n / 2],
        p95: d[(n * 95 / 100).min(n - 1)],
        within_10cm: share(0.1),
        within_20cm: share(0.2),
    })
}

/// Squared distance from a point to a triangle (Ericson, Real-Time Collision Detection, 5.1.5).
fn distance2(p: P, [a, b, c]: [P; 3]) -> f64 {
    let sub = |a: P, b: P| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: P, b: P| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let to = |q: P| dot(sub(p, q), sub(p, q));
    let on = |o: P, v: P, t: f64| [o[0] + t * v[0], o[1] + t * v[1], o[2] + t * v[2]];
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return to(a);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return to(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return to(on(a, ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return to(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return to(on(a, ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return to(on(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let k = 1.0 / (va + vb + vc);
    to(on(on(a, ab, vb * k), ac, vc * k))
}

/// The buildings with their scan comparison.
pub struct Model {
    buildings: Vec<Building>,
    pictures: Arc<Vec<MeshLayer>>,
    area: [f64; 4],
    pub report: BuildingsReport,
}

impl Model {
    pub fn new(req: &BuildingsRequest) -> Result<Model, String> {
        let vertex = |i: u32| -> Option<P> {
            let p = req.positions.get(i as usize * 3..i as usize * 3 + 3)?;
            Some([p[0], 0.0 - p[2], p[1]])
        };
        let mut buildings = Vec::with_capacity(req.items.len());
        for item in &req.items {
            let part = req.indices.get(item.faces[0] * 3..item.faces[1] * 3).ok_or("triangle range")?;
            let mut b = Building { name: item.name.clone(), attributes: item.attributes.clone(), openings: item.openings.clone(), seen: item.seen.clone(), colours: item.colours.clone(), ..Default::default() };
            let mut ids = HashMap::new();
            for f in part.chunks_exact(3) {
                let mut t = [0; 3];
                for k in 0..3 {
                    t[k] = match ids.get(&f[k]) {
                        Some(&i) => i,
                        None => {
                            b.points.push(vertex(f[k]).ok_or("vertex index")?);
                            ids.insert(f[k], b.points.len() as u32 - 1);
                            b.points.len() as u32 - 1
                        }
                    };
                }
                b.faces.push(t);
            }
            if b.faces.is_empty() {
                continue;
            }
            let z = |f: fn(f64, f64) -> f64, start: f64| b.points.iter().map(|p| p[2]).fold(start, f);
            b.base = item.height.map_or(z(f64::min, f64::INFINITY), |h| z(f64::max, f64::NEG_INFINITY) - h);
            buildings.push(b);
        }
        if buildings.is_empty() {
            return Err("no buildings in the area".into());
        }

        // triangles by plan cell
        let cell = |v: f64| (v / REACH).floor() as i32;
        let mut grid: HashMap<(i32, i32), Vec<(u32, u32)>> = HashMap::new();
        if !req.scan.is_empty() {
            for (i, b) in buildings.iter().enumerate() {
                for (j, f) in b.faces.iter().enumerate() {
                    let t = f.map(|k| b.points[k as usize]);
                    let range = |k: usize| (cell(t[0][k].min(t[1][k]).min(t[2][k]) - REACH), cell(t[0][k].max(t[1][k]).max(t[2][k]) + REACH));
                    let (x, y) = (range(0), range(1));
                    for cy in y.0..=y.1 {
                        for cx in x.0..=x.1 {
                            grid.entry((cx, cy)).or_default().push((i as u32, j as u32));
                        }
                    }
                }
            }
        }
        let mut distances: Vec<Vec<f64>> = vec![Vec::new(); buildings.len()];
        let (mut far, mut total) = (0usize, 0usize);
        for p in req.scan.chunks_exact(3) {
            let p = [p[0] as f64, 0.0 - p[2] as f64, p[1] as f64];
            total += 1;
            let mut best = (REACH * REACH, None);
            for &(i, j) in grid.get(&(cell(p[0]), cell(p[1]))).map_or(&[][..], |v| v) {
                let b = &buildings[i as usize];
                let d = distance2(p, b.faces[j as usize].map(|k| b.points[k as usize]));
                if d < best.0 {
                    best = (d, Some(i));
                }
            }
            match best.1 {
                Some(i) => distances[i as usize].push(best.0.sqrt()),
                None => far += 1,
            }
        }
        let scan = fit(distances.concat());

        let round = |v: f64| (1000.0 * v).round() / 1000.0;
        let mut rows = Vec::with_capacity(buildings.len());
        for (b, d) in buildings.iter_mut().zip(distances) {
            let s = Solid::new(&b.points, &b.faces);
            let n = b.points.len() as f64;
            let count = |k| s.faces.iter().filter(|f| f.kind == k).count();
            let fit = fit(d);
            if let Some(f) = &fit {
                for (k, v) in [("scan_points", f.points as f64), ("scan_rmse_m", f.rmse), ("scan_median_m", f.median), ("scan_p95_m", f.p95), ("scan_within_10cm", f.within_10cm)] {
                    b.attributes.push((k.into(), if k == "scan_points" { (f.points as u64).into() } else { round(v).into() }));
                }
            }
            rows.push(BuildingRow {
                name: b.name.clone(),
                x: b.points.iter().map(|p| p[0]).sum::<f64>() / n,
                z: -b.points.iter().map(|p| p[1]).sum::<f64>() / n,
                base: b.base,
                    height: b.points.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max) - b.base,
                footprint: s.faces.iter().filter(|f| f.kind == Kind::Floor).map(|f| f.area * -f.normal[2]).sum(),
                roofs: count(Kind::Roof),
                walls: count(Kind::Wall),
                closed: s.closed,
                volume: if s.closed { s.volume } else { 0.0 },
                scan: fit,
            });
        }
        let report = BuildingsReport {
            closed: rows.iter().filter(|r| r.closed).count(),
            footprint: rows.iter().map(|r| r.footprint).sum(),
            volume: rows.iter().map(|r| r.volume).sum(),
            buildings: rows,
            scan,
            unmodelled: if total > 0 { far as f64 / total as f64 } else { 0.0 },
        };
        Ok(Model { buildings, pictures: req.pictures.clone(), area: req.area, report })
    }

    /// Name, CRS, ground and thickness come from `req`.
    pub fn export(&self, req: &BuildingsRequest, id: &str) -> Result<Exported, String> {
        let format = format(id).map_err(|e| e.to_string())?;
        let mut surfaces = Vec::new();
        if !req.ground.is_empty() && format.surfaces != Holds::None {
            let pts: Vec<P> = req.ground.iter().map(|p| [p[0], -p[1], p[2]]).collect();
            let (points, faces, _) = terrain_mesh(&pts, 0.0)?;
            surfaces.push(Surface { name: "Ground".into(), layer: "Terrain".into(), points, faces });
        }
        let mut buildings = self.buildings.clone();
        let edited = apply_edits(&mut buildings, &req.edits);
        let scene = Scene {
                name: req.name.clone(),
                epsg: req.projected.as_ref().map(|p| p.epsg),
                origin: req.projected.as_ref().map_or([0.0; 3], |p| p.origin),
                surfaces,
                buildings,
                columns: req.columns.clone(),
                thickness: req.thickness.unwrap_or(0.2),
                ..Default::default()
        };
        if id == "glb" && edited == 0 && self.pictures.iter().any(|l| l.name == "relief") {
            let mut out = Exported { bytes: crate::pictures::glb(&self.pictures, self.area, &scene)?, extension: "glb", notes: Default::default() };
            out.notes.push("walls that the car's photos show have their relief and pictures; the closed solids are in the other formats".into());
            if !req.ground.is_empty() {
                out.notes.push("the ground is not in it".into());
            }
            return Ok(out);
        }
        let mut out = write(format, &scene)?;
        if edited > 0 {
            out.notes.push(format!("{edited} building(s) moved, turned or raised as edited in the viewer; their photo textures are left out"));
        }
        if self.report.scan.is_none() {
            out.notes.push("the tileset has no building points, so the models were not compared with the scan".into());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10 × 10 × 4 m box: x 0..10, z 0..10, ground at 1.
    fn request() -> BuildingsRequest {
        let positions: Vec<f64> = (0..8).flat_map(|i| [10.0 * (i & 1) as f64, 1.0 + 4.0 * (i >> 2) as f64, 10.0 * (i >> 1 & 1) as f64]).collect();
        // outward, seen in the y-up frame
        let quads = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
        let indices: Vec<u32> = quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
        // the roof was measured 5 cm too high everywhere; one point is far away
        let mut scan: Vec<f32> = (1..10).flat_map(|i| [i as f32, 5.05, 5.0]).collect();
        scan.extend([50.0, 5.0, 50.0]);
        BuildingsRequest {
            name: "town".into(),
            items: vec![Item { name: "7".into(), height: Some(4.0), faces: [0, 12], attributes: vec![("roof_type".into(), "flat".into())], ..Default::default() }],
            projected: Some(Projected { epsg: 2193, origin: [1_752_639.0, 5_860_319.0, -8.0] }),
            positions,
            indices,
            scan,
            ..Default::default()
        }
    }

    #[test]
    fn edits_move_turn_and_raise_the_exported_building() {
        let req = request();
        let m = Model::new(&req).unwrap();
        let mut b = m.buildings.clone();
        let before: Vec<[f64; 3]> = b[0].points.clone();
        // pivot at the centre of the box's footprint, at its base (local x 5, height 1, z 5)
        let e = Edit { building_id: b[0].name.clone(), pivot: [5.0, 1.0, 5.0], east: 3.0, north: -2.0, turn: 90.0, height: 2.0, pushes: vec![] };
        assert_eq!(apply_edits(&mut b, &[e.clone()]), 1);
        for (p, q) in before.iter().zip(&b[0].points) {
            // export frame: east, north (= -z), height; turned 90 degrees anticlockwise about (5, -5)
            let (dx, dy) = (p[0] - 5.0, p[1] + 5.0);
            assert!((q[0] - (5.0 - dy + 3.0)).abs() < 1e-9 && (q[1] - (-5.0 + dx - 2.0)).abs() < 1e-9, "{p:?} {q:?}");
            assert!((q[2] - (1.0 + (p[2] - 1.0) * 2.0)).abs() < 1e-9);
        }
        assert!(b[0].attributes.iter().any(|(k, _)| k == "edited"));
        // another id: nothing changes
        let mut c = m.buildings.clone();
        assert_eq!(apply_edits(&mut c, &[Edit { building_id: "nope".into(), ..e }]), 0);
        // the export carries the edit and says so
        let mut req = request();
        req.edits = vec![Edit { building_id: m.buildings[0].name.clone(), pivot: [5.0, 1.0, 5.0], east: 0.0, north: 0.0, turn: 0.0, height: 2.0, pushes: vec![] }];
        let f = Model::new(&req).unwrap().export(&req, "obj").unwrap();
        assert!(f.notes.iter().any(|n| n.contains("1 building")), "{:?}", f.notes);
    }

    #[test]
    fn a_pushed_roof_raises_the_top_and_stretches_the_walls() {
        let req = request();
        let m = Model::new(&req).unwrap();
        let mut b = m.buildings.clone();
        let top = b[0].points.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        let bottom = b[0].points.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        // the roof plane y = top in the local frame, pushed up 3 m
        let e = Edit { building_id: b[0].name.clone(), pivot: [5.0, 1.0, 5.0], east: 0.0, north: 0.0, turn: 0.0, height: 1.0, pushes: vec![Push { n: [0.0, 1.0, 0.0], d: top, by: 3.0, r#box: None }] };
        assert_eq!(apply_edits(&mut b, &[e]), 1);
        let new_top = b[0].points.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        let new_bottom = b[0].points.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        assert!((new_top - top - 3.0).abs() < 1e-9 && (new_bottom - bottom).abs() < 1e-9, "{top} {new_top}");
        // a wall: the plane x = 10 (east side) pushed out 2 m
        let mut c = m.buildings.clone();
        let e = Edit { building_id: c[0].name.clone(), pivot: [5.0, 1.0, 5.0], east: 0.0, north: 0.0, turn: 0.0, height: 1.0, pushes: vec![Push { n: [1.0, 0.0, 0.0], d: 10.0, by: 2.0, r#box: None }] };
        apply_edits(&mut c, &[e]);
        let east = c[0].points.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        assert!((east - 12.0).abs() < 1e-9, "{east}");
        // bounds that hold none of the wall leave it in place
        let mut d = m.buildings.clone();
        let e = Edit { building_id: d[0].name.clone(), pivot: [5.0, 1.0, 5.0], east: 0.0, north: 0.0, turn: 0.0, height: 1.0, pushes: vec![Push { n: [1.0, 0.0, 0.0], d: 10.0, by: 2.0, r#box: Some([9.9, -1e3, 100.0, 10.1, 1e3, 200.0]) }] };
        apply_edits(&mut d, &[e]);
        let east = d[0].points.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        assert!((east - 10.0).abs() < 1e-9, "{east}");
    }

    #[test]
    fn a_box_is_measured_against_its_scan() {
        let m = Model::new(&request()).unwrap();
        let r = &m.report;
        assert!(r.closed == 1 && (r.volume - 400.0).abs() < 1e-9 && (r.footprint - 100.0).abs() < 1e-9, "{}", r.volume);
        let b = &r.buildings[0];
        assert_eq!((b.roofs, b.walls, b.x, b.z, b.height), (1, 4, 5.0, 5.0, 4.0));
        let s = r.scan.as_ref().unwrap();
        assert!(s.points == 9 && (s.rmse - 0.05).abs() < 1e-6 && (s.median - 0.05).abs() < 1e-6 && s.within_10cm == 1.0, "{s:?}");
        assert!((r.unmodelled - 0.1).abs() < 1e-9);
    }

    #[test]
    fn buildings_export_with_the_ground() {
        let mut req = request();
        req.ground = vec![[-5.0, -5.0, 1.0], [15.0, -5.0, 1.0], [15.0, 15.0, 1.0], [-5.0, 15.0, 1.0]];
        let f = Model::new(&req).unwrap().export(&req, "ifc").unwrap();
        let t = String::from_utf8(f.bytes).unwrap();
        assert!(t.contains("IFCGEOGRAPHICELEMENT") && t.matches("=IFCWALL(").count() == 4 && t.contains("'scan_rmse_m',$,IFCREAL(0.0500)"), "{t}");
        // z 0..10 south is north 0..-10
        assert!(t.contains("IFCCARTESIANPOINT((5.0000,-5.0000,1.0000))"));
        req.scan.clear();
        let f = Model::new(&req).unwrap().export(&req, "cityjson").unwrap();
        assert!(f.notes.iter().any(|n| n.contains("not compared")));
        assert!(Model::new(&BuildingsRequest::default()).is_err());
    }

    #[test]
    fn distances_to_a_triangle() {
        let t = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
        for (p, d) in [([1.0, 1.0, 2.0], 2.0), ([-3.0, -4.0, 0.0], 5.0), ([2.0, -1.0, 0.0], 1.0), ([7.0, 0.0, 4.0], 5.0), ([4.0, 4.0, 0.0], 8f64.sqrt())] {
            assert!((distance2(p, t).sqrt() - d).abs() < 1e-12, "{p:?}");
        }
    }
}
