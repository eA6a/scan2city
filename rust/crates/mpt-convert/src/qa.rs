//! `mpt qa`: terrain analysis and vertical-accuracy QA of a LiDAR tileset, with the same
//! engineering code (`master_plan_wasm::engineering`) and the same ground sampling as the web
//! app's Engineering panel (src/engineering/ground.ts).
//!
//! Coordinates are the tileset's local metres; a ground point is [x, z, height] (the frame is y-up).

use anyhow::{bail, Context, Result};
use master_plan_wasm::engineering::{checkpoint_report, terrain_report, Checkpoint, CheckpointRequest, Projected, TerrainRequest};
use master_plan_wasm::buildings::{BuildingsRequest, Model};
use master_plan_wasm::export::{convert, earthwork_report, map_export, terrain_export, EarthworkReport, EarthworkRequest, ExportRequest, Exported, MapExportRequest};
use master_plan_wasm::import::{import_report, ImportRequest, Placement};
use mpt_format::tileset::{Refine, TileNode, Tileset};
use mpt_format::{decode::decode_tile, Layer};
use std::collections::HashMap;
use std::path::Path;

const GROUND: u8 = 2;

#[derive(Clone, Copy)]
pub struct Area {
    pub min_x: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_z: f64,
}

impl Area {
    /// "cx,cz,size" in local metres.
    pub fn parse(s: &str) -> Result<Area> {
        let v: Vec<f64> = s.split(',').map(|t| t.trim().parse::<f64>()).collect::<Result<_, _>>().context("--area cx,cz,size")?;
        let [cx, cz, size] = v[..] else { bail!("--area takes cx,cz,size") };
        let h = size.abs() / 2.0;
        Ok(Area { min_x: cx - h, min_z: cz - h, max_x: cx + h, max_z: cz + h })
    }
}

fn overlaps(n: &TileNode, a: &Area) -> bool {
    n.bounds.max[0] >= a.min_x && n.bounds.min[0] <= a.max_x && n.bounds.max[2] >= a.min_z && n.bounds.min[2] <= a.max_z
}

/// Most detailed tiles over the area (as `finestTiles` in ground.ts).
fn finest_tiles(n: &TileNode, a: &Area, out: &mut Vec<String>) -> bool {
    if !overlaps(n, a) {
        return false;
    }
    let mut child_hit = false;
    for c in &n.children {
        child_hit |= finest_tiles(c, a, out);
    }
    if let Some(c) = &n.content {
        if !child_hit || n.refine == Refine::Add {
            out.push(c.clone());
        }
    }
    child_hit || n.content.is_some()
}

/// Lowest point per plan grid cell, at most ~`max` points (as `thinToGrid`).
fn thin_to_grid(pts: Vec<[f64; 3]>, max: usize) -> Vec<[f64; 3]> {
    if pts.len() <= max {
        return pts;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &pts {
        x0 = x0.min(p[0]); x1 = x1.max(p[0]); y0 = y0.min(p[1]); y1 = y1.max(p[1]);
    }
    let cell = (((x1 - x0) * (y1 - y0)) / max as f64).sqrt().max(1e-9);
    let nx = ((x1 - x0) / cell).ceil() as i64 + 1;
    let mut best: HashMap<i64, usize> = HashMap::new();
    for (i, p) in pts.iter().enumerate() {
        let k = ((p[1] - y0) / cell).floor() as i64 * nx + ((p[0] - x0) / cell).floor() as i64;
        let e = best.entry(k).or_insert(i);
        if p[2] < pts[*e][2] {
            *e = i;
        }
    }
    let mut keep: Vec<usize> = best.into_values().collect();
    keep.sort_unstable();
    keep.into_iter().map(|i| pts[i]).collect()
}

pub struct Ground {
    pub tiles: usize,
    pub source: &'static str,
    pub name: String,
    pub projected: Option<Projected>,
    pub ground_points: usize,
    pub points: Vec<[f64; 3]>,
}

pub fn load_ground(tileset_path: &Path, area: &Area, max_points: usize) -> Result<Ground> {
    let ts: Tileset = serde_json::from_slice(&std::fs::read(tileset_path).with_context(|| format!("{}", tileset_path.display()))?)?;
    let dir = tileset_path.parent().unwrap_or(Path::new("."));
    let mut tiles = Vec::new();
    finest_tiles(&ts.root, area, &mut tiles);
    let mut pts = Vec::new();
    // tilesets without a point cloud (web / mobile profiles): the "terrain" mesh vertices
    let mut mesh = Vec::new();
    let inside = |p: &[f64; 3]| p[0] >= area.min_x && p[0] <= area.max_x && p[2] >= area.min_z && p[2] <= area.max_z;
    for c in &tiles {
        let tile = decode_tile(&std::fs::read(dir.join(c))?).map_err(|e| anyhow::anyhow!("{c}: {e:?}"))?;
        for layer in &tile.layers {
            if let Layer::Mesh(m) = layer {
                if m.name == "terrain" {
                    mesh.extend(m.positions.iter().map(|q| m.bounds.dequantize(*q)).filter(inside).map(|p| [p[0], p[2], p[1]]));
                }
                continue;
            }
            let Layer::Points(pl) = layer else { continue };
            let Some(cls) = &pl.classification else { continue };
            for (q, &k) in pl.positions.iter().zip(cls) {
                if k != GROUND {
                    continue;
                }
                let p = pl.bounds.dequantize(*q);
                if p[0] < area.min_x || p[0] > area.max_x || p[2] < area.min_z || p[2] > area.max_z {
                    continue;
                }
                pts.push([p[0], p[2], p[1]]);
            }
        }
    }
    let source = if pts.len() >= 3 { "ground points" } else { "terrain mesh" };
    if pts.len() < 3 {
        pts = mesh;
    }
    let ground_points = pts.len();
    let projected = ts.crs.projected.as_ref().map(|p| Projected { epsg: p.epsg.into(), origin: p.origin });
    Ok(Ground { tiles: tiles.len(), source, name: ts.name.clone(), projected, ground_points, points: thin_to_grid(pts, max_points) })
}

/// id,x,z,height lines. Blank lines and a header are skipped; any other bad line is an error.
fn read_checkpoints(path: &Path) -> Result<Vec<Checkpoint>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("{}", path.display()))?;
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split([',', ';', '\t']).map(str::trim).collect();
        let v: Vec<f64> = f.iter().skip(1).take(3).filter_map(|s| s.parse().ok()).filter(|v: &f64| v.is_finite()).collect();
        match v[..] {
            [x, y, z] => out.push(Checkpoint { id: f[0].to_string(), x, y, z }),
            _ if i == 0 => {}
            _ => bail!("{} line {}: {line:?}", path.display(), i + 1),
        }
    }
    Ok(out)
}

pub struct QaOptions<'a> {
    pub tileset: &'a Path,
    pub area: Area,
    pub contour_interval: f64,
    pub datum: Option<f64>,
    pub checkpoints: Option<&'a Path>,
    /// Checkpoints are easting, northing, height in the tileset's projected CRS.
    pub projected: bool,
    pub tolerance: f64,
    pub max_points: usize,
    pub out: Option<&'a Path>,
}

pub fn run(o: &QaOptions) -> Result<()> {
    let g = load_ground(o.tileset, &o.area, o.max_points)?;
    if g.points.len() < 3 {
        bail!("only {} ground points in the area ({} tiles)", g.points.len(), g.tiles);
    }
    println!("ground: {} of {} {} from {} tiles", g.points.len(), g.ground_points, g.source, g.tiles);
    let t = terrain_report(&TerrainRequest { points: g.points.clone(), datum: o.datum, contour_interval: o.contour_interval, index_every: None, cell_size: None })
        .map_err(anyhow::Error::msg)?;
    println!("TIN: {} vertices, {} triangles", t.vertices, t.triangles);
    println!("area: {:.0} m² plan, {:.0} m² surface; height {:.2} .. {:.2} m", t.area_2d, t.area_3d, t.z_min, t.z_max);
    println!("volume above datum {:.2} m: {:.0} m³ (voids below {:.0} m³, cell {:.2} m)", t.datum, t.volume_above_datum, t.volume_below_datum, t.cell_size);
    println!("contours: {} ({} index)", t.contours.len(), t.contours.iter().filter(|c| c.index).count());

    let mut report = serde_json::json!({ "ground": { "source": g.source, "tiles": g.tiles, "points": g.ground_points, "used": g.points.len() }, "terrain": t });
    let mut failed = false;
    if let Some(cp) = o.checkpoints {
        let mut cps = read_checkpoints(cp)?;
        if o.projected {
            let Some(p) = &g.projected else { bail!("the tileset has no projected CRS") };
            for c in &mut cps {
                (c.x, c.y, c.z) = (c.x - p.origin[0], p.origin[1] - c.y, c.z - p.origin[2]);
            }
        }
        let r = checkpoint_report(&CheckpointRequest { surface: g.points, checkpoints: cps, tolerance: Some(o.tolerance) }).map_err(anyhow::Error::msg)?;
        println!(
            "checkpoints: {} used, {} outside; RMSEz {:.3} m (tolerance {:.3}) {}; mean {:+.3}, σ {:.3}, max |Δz| {:.3}, NSSDA 95% {:.3} m",
            r.used, r.outside, r.rmse_z, r.tolerance, if r.passes { "PASS" } else { "FAIL" }, r.mean_dz, r.std_dz, r.max_abs_dz, r.nssda_95
        );
        match r.voids.first() {
            Some(v) => println!("areas without checkpoints: {}, the largest {:.0} m² around {:.1}, {:.1} (tileset metres)", r.voids.len(), v.area, v.x, v.y),
            None => println!("areas without checkpoints: none"),
        }
        failed = !r.passes;
        report["checkpoints"] = serde_json::to_value(&r)?;
    }
    if let Some(out) = o.out {
        std::fs::write(out, serde_json::to_string_pretty(&report)?)?;
        println!("report: {}", out.display());
    }
    if failed {
        bail!("vertical accuracy above tolerance");
    }
    Ok(())
}

fn save(out: &Path, format: &str, what: &str, f: &Exported) -> Result<()> {
    std::fs::write(out, &f.bytes).with_context(|| out.display().to_string())?;
    println!("{format}: {what}, {:.2} MB -> {}", f.bytes.len() as f64 / 1e6, out.display());
    f.notes.iter().for_each(|n| println!("  note: {n}"));
    Ok(())
}

fn format_for<'a>(format: Option<&'a str>, out: &'a Path) -> Result<&'a str> {
    format.or_else(|| out.extension().and_then(|e| e.to_str())).context("give --format, or an output file with an extension")
}

pub struct ExportOptions<'a> {
    /// A tileset.json, or a LandXML, CityGML or IFC file to convert.
    pub input: &'a Path,
    pub area: Area,
    pub format: Option<&'a str>,
    pub contour_interval: f64,
    pub cell: Option<f64>,
    pub max_points: usize,
    pub out: &'a Path,
}

/// `mpt export`: the ground of an area, or a design file, in the format of `--format` or the extension.
pub fn export(o: &ExportOptions) -> Result<()> {
    let format = format_for(o.format, o.out)?;
    if !o.input.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        let name = o.input.file_stem().unwrap_or_default().to_string_lossy();
        let bytes = std::fs::read(o.input).with_context(|| o.input.display().to_string())?;
        return save(o.out, format, &name, &convert(&bytes, &name, format, o.cell).map_err(anyhow::Error::msg)?);
    }
    let g = load_ground(o.input, &o.area, o.max_points)?;
    let what = format!(
        "{} of {} {} from {} tiles, {}",
        g.points.len(), g.ground_points, g.source, g.tiles,
        g.projected.as_ref().map_or("local coordinates".into(), |p| format!("EPSG:{}", p.epsg))
    );
    let request = ExportRequest { points: g.points, format: format.into(), name: g.name, projected: g.projected, contour_interval: o.contour_interval, cell: o.cell };
    save(o.out, format, &what, &terrain_export(&request).map_err(anyhow::Error::msg)?)
}

pub struct BimOptions<'a> {
    pub tileset: &'a Path,
    /// None: the whole tileset.
    pub area: Option<Area>,
    pub format: Option<&'a str>,
    pub thickness: f64,
    pub ground: bool,
    pub max_points: usize,
    pub report: Option<&'a Path>,
    pub out: Option<&'a Path>,
}

/// `mpt bim`: the scanned buildings, compared with the scan, as BIM, city or 3D models.
pub fn bim(o: &BimOptions) -> Result<()> {
    let ts: Tileset = serde_json::from_slice(&std::fs::read(o.tileset).with_context(|| o.tileset.display().to_string())?)?;
    let dir = o.tileset.parent().unwrap_or(Path::new("."));
    let all = &ts.root.bounds;
    let area = o.area.unwrap_or(Area { min_x: all.min[0], min_z: all.min[2], max_x: all.max[0], max_z: all.max[2] });
    let mut tiles = Vec::new();
    finest_tiles(&ts.root, &area, &mut tiles);
    let mut r = BuildingsRequest { name: ts.name.clone(), thickness: Some(o.thickness), ..Default::default() };
    for c in &tiles {
        r.add_tile(&std::fs::read(dir.join(c))?, [area.min_x, area.min_z, area.max_x, area.max_z]).map_err(|e| anyhow::anyhow!("{c}: {e}"))?;
    }
    r.projected = ts.crs.projected.as_ref().map(|p| Projected { epsg: p.epsg.into(), origin: p.origin });
    let model = Model::new(&r).map_err(anyhow::Error::msg)?;
    let m = &model.report;
    if !r.columns.is_empty() {
        println!("poles: {}", r.columns.len());
    }
    let fronts = m.buildings.iter().filter(|b| b.footprint.abs() < 0.01).count();
    if fronts > 0 {
        println!("street fronts: {fronts}, without back, roof or floor");
    }
    if fronts < m.buildings.len() {
        println!("buildings: {}, {} closed; {:.0} m² footprint, {:.0} m³", m.buildings.len() - fronts, m.closed, m.footprint, m.volume);
    }
    match &m.scan {
        Some(s) => println!(
            "model against {} building points: median {:.3} m, RMSE {:.3} m, 95 % within {:.3} m; {:.1} % within 10 cm; {:.1} % of the points are over 1 m from any model",
            s.points, s.median, s.rmse, s.p95, 100.0 * s.within_10cm, 100.0 * m.unmodelled
        ),
        None => println!("the tileset has no building points: not compared with the scan"),
    }
    if let Some(p) = o.report {
        std::fs::write(p, serde_json::to_string_pretty(m)?)?;
        println!("report: {}", p.display());
    }
    let Some(out) = o.out else { return Ok(()) };
    let name = out.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let format = o.format.map_or_else(|| if name.ends_with(".city.json") { Ok("cityjson") } else { format_for(None, out) }, Ok)?;
    if o.ground {
        r.ground = load_ground(o.tileset, &area, o.max_points)?.points;
    }
    let what = if r.columns.is_empty() { format!("{} buildings", m.buildings.len()) } else { format!("{} buildings and fronts, {} poles", m.buildings.len(), r.columns.len()) };
    save(out, format, &what, &model.export(&r, format).map_err(anyhow::Error::msg)?)
}

pub struct EarthworkOptions<'a> {
    pub tileset: &'a Path,
    pub design: &'a Path,
    /// Name of the surface, when the file has several.
    pub surface: Option<&'a str>,
    pub cell: Option<f64>,
    pub max_points: usize,
    /// Cut/fill map, or a .json report.
    pub out: Option<&'a Path>,
}

/// `mpt earthwork`: cut and fill from the tileset's ground to a design surface.
pub fn earthwork(o: &EarthworkOptions) -> Result<()> {
    let ts: Tileset = serde_json::from_slice(&std::fs::read(o.tileset).with_context(|| o.tileset.display().to_string())?)?;
    let projected = ts.crs.projected.as_ref().map(|p| Projected { epsg: p.epsg.into(), origin: p.origin });
    let (a, b) = (ts.root.bounds.min, ts.root.bounds.max);
    let place = ImportRequest { projected, bounds: [a[0], a[2], b[0], b[2]], centre: [0.0, 0.0], ground: a[1] };
    let bytes = std::fs::read(o.design).with_context(|| o.design.display().to_string())?;
    let r = import_report(&bytes, &place).map_err(anyhow::Error::msg)?;
    if !matches!(r.placement, Placement::Crs | Placement::Coordinates) {
        bail!("the design is not on this tileset: file CRS {}, extent {:.1?} .. {:.1?}", r.crs.as_deref().unwrap_or("not stated"), r.min, r.max);
    }
    let surfaces: Vec<_> = r.items.iter().filter_map(|i| i.faces.map(|f| (i, f))).filter(|(i, _)| o.surface.map_or(true, |s| i.name == s)).collect();
    let [(item, faces)] = surfaces[..] else {
        let names: Vec<_> = r.items.iter().filter(|i| i.faces.is_some()).map(|i| i.name.as_str()).collect();
        bail!("choose one open surface with --surface; the file has {names:?}");
    };
    let indices = r.indices[faces[0] * 3..faces[1] * 3].to_vec();
    let mut area = Area { min_x: f64::MAX, min_z: f64::MAX, max_x: f64::MIN, max_z: f64::MIN };
    for &i in &indices {
        let (x, z) = (r.positions[i as usize * 3] as f64, r.positions[i as usize * 3 + 2] as f64);
        area = Area { min_x: area.min_x.min(x), min_z: area.min_z.min(z), max_x: area.max_x.max(x), max_z: area.max_z.max(z) };
    }
    let positions: Vec<f64> = r.positions.iter().map(|v| *v as f64).collect();
    // ground points may be far apart: widen the margin until the ground covers the design's edge
    let mut best: Option<(Ground, EarthworkReport)> = None;
    let mut failure = "no ground points under the design".to_string();
    for margin in [5.0, 25.0, 100.0] {
        let area = Area { min_x: area.min_x - margin, min_z: area.min_z - margin, max_x: area.max_x + margin, max_z: area.max_z + margin };
        let mut g = load_ground(o.tileset, &area, o.max_points)?;
        if g.points.len() < 3 {
            continue;
        }
        let request = EarthworkRequest { ground: std::mem::take(&mut g.points), positions: positions.clone(), indices: indices.clone(), cell: o.cell };
        let e = match earthwork_report(&request) {
            Ok(e) => e,
            Err(e) => {
                failure = e;
                continue;
            }
        };
        g.points = request.ground;
        let covered = e.compared_area > e.design_area * 0.9999;
        if best.as_ref().map_or(true, |(_, b)| e.compared_area > b.compared_area * 1.0001) {
            best = Some((g, e));
        }
        if covered {
            break;
        }
    }
    let (g, e) = best.ok_or_else(|| anyhow::anyhow!(failure))?;
    println!("ground: {} of {} {} from {} tiles", g.points.len(), g.ground_points, g.source, g.tiles);
    println!("design: {:?}, {:.0} m², {:.1} % of it over measured ground", item.name, e.design_area, 100.0 * e.compared_area / e.design_area);
    println!("cut  {:>12.1} m³ over {:.0} m², at most {:.2} m deep", e.cut, e.cut_area, e.max_cut);
    println!("fill {:>12.1} m³ over {:.0} m², at most {:.2} m high", e.fill, e.fill_area, e.max_fill);
    println!("net  {:>+12.1} m³ (fill - cut, without swell or shrinkage)", e.net);
    let Some(out) = o.out else { return Ok(()) };
    if out.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")) {
        std::fs::write(out, serde_json::to_vec(&e)?)?;
        println!("report: {}", out.display());
        return Ok(());
    }
    let format = format_for(None, out)?;
    let map = map_export(&MapExportRequest { map: e.map, format: format.into(), name: "cut and fill".into(), projected: g.projected }).map_err(anyhow::Error::msg)?;
    save(out, format, "cut/fill map", &map)
}
