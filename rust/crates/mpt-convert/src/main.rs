//! `mpt`: convert 3D models, LiDAR and city context into MPT3D tilesets.

mod appearance;
mod bench;
mod tiles;
mod extract;
mod imagery;
mod import;
mod geo;
mod ground;
mod city;
mod photos;
mod roofs;
mod street;
mod gltf_in;
mod gltf_out;
mod lidar;
mod lod2_fit;
mod mesh;
mod out;
mod pack;
mod qa;
mod traverse;
mod reconstruct;
mod relief;
mod site;
mod survey;
mod tiling;
mod trees;
mod validate;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use mpt_format::tileset::*;
use mpt_format::*;
use out::{file_size, Output};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Parser)]
#[command(name = "mpt", version, about = "Convert 3D models, LiDAR and city context into MPT3D tilesets")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// glTF / GLB model (Draco supported) -> tileset with mesh LODs, materials and textures
    Model {
        input: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        /// Number of simplified LODs below full detail (0 = full detail only)
        #[arg(long, default_value_t = 2)]
        lods: usize,
        /// Only make LODs for models with at least this many triangles
        #[arg(long, default_value_t = 20_000)]
        lod_min_triangles: usize,
        /// Georeference: WGS84 position of the model origin
        #[arg(long, value_parser = parse_latlon)]
        origin: Option<(f64, f64)>,
        #[arg(long, default_value_t = 19)]
        level: i32,
    },
    /// LAS / LAZ point clouds -> point quadtree (+ terrain and building meshes)
    Lidar {
        inputs: Vec<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
        /// Output target: `web` (browser, full detail) or `mobile` (Android / iPhone: smaller
        /// textures, coarser terrain, no point cloud, plus mobile.json with layer settings)
        #[arg(long, value_enum, default_value_t = Profile::Web)]
        profile: Profile,
        /// Source CRS (e.g. 32638 = WGS84 / UTM 38N for Riyadh); read from the file when omitted
        #[arg(long)]
        epsg: Option<u32>,
        /// WGS84 position of the data's centre, if the CRS is not UTM
        #[arg(long, value_parser = parse_latlon)]
        origin: Option<(f64, f64)>,
        /// Points per point tile (default 250000 web, 100000 mobile)
        #[arg(long)]
        max_points: Option<usize>,
        /// Raster cell in metres for terrain and building meshes (0 = points only)
        /// [default: 1, or 0.25 for a scan from the street]
        #[arg(long)]
        mesh_cell: Option<f64>,
        /// Skip the reconstructed building models (class-6 points)
        #[arg(long)]
        no_buildings: bool,
        /// Terrain tolerance in metres for the adaptive TIN (default 0.15 web, 0.35 mobile,
        /// 0.04 for a scan from the street;
        /// LiDAR vertical accuracy is ~0.1-0.2 m)
        #[arg(long)]
        terrain_error: Option<f64>,
        /// Skip the point tiles (meshes only; the mobile profile skips them unless --points)
        #[arg(long)]
        no_points: bool,
        /// Keep the point tiles with the mobile profile
        #[arg(long)]
        points: bool,
        /// Largest terrain texture per tile in texels (default 1024 web, 512 mobile)
        #[arg(long)]
        texture_px: Option<usize>,
        /// Plain colours instead of the pseudo-orthophoto and per-building roof / facade looks
        #[arg(long)]
        plain: bool,
        /// Skip the individual tree models (classes 4 and 5)
        #[arg(long)]
        no_trees: bool,
        /// For a scan from the street: building outlines with heights of the same place (GeoJSON
        /// polygons in the points' grid with top and ground heights: `top`/`ground`, optionally
        /// `bottom` and `building_id`, or Vienna's O_KOTE/T_KOTE/U_KOTE/BW_GEB_ID). The measured
        /// facades then become closed buildings
        #[arg(long, value_name = "GEOJSON")]
        city: Option<PathBuf>,
        /// With --city: its roof model (CityGML LOD2 in the points' grid), one or more files.
        /// The closed buildings then get their roofs' shapes instead of level tops
        #[arg(long, value_name = "CITYGML", num_args = 1.., requires = "city")]
        roofs: Vec<PathBuf>,
        /// For a scan from the street: the folder of the car's oriented photos (the City of
        /// Vienna's `image_meta.txt` and `interior_orientation.txt`, photos of any scale in
        /// `<camera>/<name>`). They are laid on the facades
        #[arg(long, value_name = "DIR")]
        photos: Option<PathBuf>,
        /// True-colour orthophoto for the terrain and roofs: WebP COGs in the points' grid, such as
        /// the LINZ aerial imagery (s3://nz-imagery), or JPEG / PNG with a world file beside them
        #[arg(long, num_args = 1..)]
        imagery: Vec<PathBuf>,
        #[arg(long, default_value = "lidar")]
        name: String,
        #[arg(long, default_value_t = 19)]
        level: i32,
    },
    /// Reconstruct 3D building models from classified airborne LiDAR (LAS / LAZ).
    /// `-o x.glb`: one GLB; `-o x.mpt`: one MPT3D tile; `-o dir`: tileset + buildings.glb
    Buildings {
        inputs: Vec<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        epsg: Option<u32>,
        #[arg(long, value_parser = parse_latlon)]
        origin: Option<(f64, f64)>,
        #[command(flatten)]
        recon: ReconArgs,
        #[arg(long, default_value = "buildings")]
        name: String,
        #[arg(long, default_value_t = 19)]
        level: i32,
    },
    /// Round-trip test: simulate an airborne survey of a GLB model, reconstruct the building from
    /// the points and measure it against the model (writes scan.laz, the models and report.json)
    ReverseTest {
        model: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        /// Pulse spacing on the ground, metres
        #[arg(long, default_value_t = 0.25)]
        spacing: f64,
        /// Vertical noise (1 sigma), metres
        #[arg(long, default_value_t = 0.03)]
        noise: f64,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Where the simulated survey is georeferenced (WGS84)
        #[arg(long, value_parser = parse_latlon, default_value = "24.7136,46.6753")]
        origin: (f64, f64),
        #[command(flatten)]
        recon: ReconArgs,
    },
    /// Baked OpenStreetMap site JSON (public/sites/<id>.json) -> city-context tileset
    Site {
        input: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, default_value_t = 19)]
        level: i32,
    },
    /// LiDAR -> GIS layers (GeoJSON, WGS84): building footprints, trees, roads + centre lines, paved
    /// areas, water bodies, bridges, plus summary.json and preview.png
    Extract {
        inputs: Vec<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        epsg: Option<u32>,
        #[arg(long, value_parser = parse_latlon)]
        origin: Option<(f64, f64)>,
        #[arg(long, default_value = "lidar")]
        name: String,
    },
    /// Synthetic LoD2 benchmark: a procedural town (truth from the LoD2 generator) surveyed,
    /// reconstructed, fitted and validated at every spacing × noise (report.json, report.md,
    /// truth.geojson, validation_*.geojson)
    Bench {
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, default_value_t = 49)]
        buildings: usize,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Pulse spacings, metres (comma separated)
        #[arg(long, value_delimiter = ',', default_values_t = vec![0.25, 0.5])]
        spacing: Vec<f64>,
        /// Vertical noise levels (1 sigma), metres (comma separated)
        #[arg(long, value_delimiter = ',', default_values_t = vec![0.03, 0.08])]
        noise: Vec<f64>,
    },
    /// GeoJSON layers (WGS84; each file a layer named after it) -> MapLibre Tiles: z/x/y.mlt and
    /// a TileJSON metadata.json (`encoding: "mlt"`); whole footprints, importance + Hilbert order
    Tiles {
        /// GeoJSON inputs, e.g. buildings.geojson
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// building_parts.geojson of `mpt extract`: buildings with parts are drawn by them
        #[arg(long)]
        parts: Option<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, default_value_t = 13)]
        minzoom: u8,
        #[arg(long, default_value_t = 16)]
        maxzoom: u8,
        /// below the max zoom, keep at most this many features per tile (most important first)
        #[arg(long, default_value_t = 2000)]
        max_features: usize,
        /// below the max zoom, keep at most this many vertices per tile
        #[arg(long, default_value_t = 60000)]
        max_vertices: usize,
        /// tile coordinate extent
        #[arg(long, default_value_t = 8192)]
        extent: u32,
    },
    /// Validate extracted buildings (buildings.geojson) against reference outlines (LINZ, OSM:
    /// matched by footprint IoU) or manual labels (labels.geojson: matched by building id)
    Validate {
        /// The extracted buildings.geojson
        buildings: PathBuf,
        /// Reference outlines (GeoJSON, WGS84 or the same frame as `buildings`)
        #[arg(long)]
        reference: Option<PathBuf>,
        /// Manual labels written by the annotation panel
        #[arg(long)]
        labels: Option<PathBuf>,
        /// Output directory: validation.json, validation.geojson, validation.md
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Terrain analysis and vertical-accuracy QA of a LiDAR tileset's ground points (the same
    /// code as the web app's Engineering panel). Exits non-zero when RMSEz exceeds the tolerance.
    Qa {
        /// tileset.json
        tileset: PathBuf,
        /// Area in local metres: cx,cz,size
        #[arg(long, default_value = "0,0,200", allow_hyphen_values = true)]
        area: String,
        /// Contour interval in metres (0 = none)
        #[arg(long, default_value_t = 1.0)]
        interval: f64,
        /// Volume datum in metres (default: lowest ground point)
        #[arg(long, allow_hyphen_values = true)]
        datum: Option<f64>,
        /// Checkpoints CSV: id,x,z,height in local metres
        #[arg(long)]
        checkpoints: Option<PathBuf>,
        /// The checkpoints are id,easting,northing,height in the tileset's projected CRS
        #[arg(long)]
        projected: bool,
        /// RMSEz tolerance in metres
        #[arg(long, default_value_t = 0.10)]
        tolerance: f64,
        /// Ground points kept after thinning
        #[arg(long, default_value_t = 150_000)]
        max_points: usize,
        /// Write the full report as JSON
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Adjust a closed-loop traverse; exits 1 when it misses the tolerances
    Traverse {
        /// CSV: id, angle right, distance[, zenith]; angles in degrees or d-m-s
        stations: PathBuf,
        /// Start point: easting,northing[,height]
        #[arg(long, allow_hyphen_values = true)]
        start: String,
        /// Azimuth of the first leg, degrees or d-m-s
        #[arg(long)]
        azimuth: String,
        /// Transit rule instead of the compass rule
        #[arg(long)]
        transit: bool,
        /// Adjustment: compass, transit, crandall or least_squares (wins over --transit).
        #[arg(long)]
        method: Option<String>,
        /// Allowed angular misclosure, seconds
        #[arg(long, default_value_t = 30.0)]
        angular_tolerance: f64,
        /// Required precision 1:N
        #[arg(long, default_value_t = 10_000.0)]
        min_precision: f64,
        /// JSON report
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Read a LandXML, CityGML or IFC file: what it holds, its measures, and what could not be read
    Import {
        input: PathBuf,
        /// Every feature with its geometry as JSON (easting, northing, height in metres)
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Export a LiDAR tileset's ground in its projected CRS, or convert a LandXML, CityGML or IFC file
    Export {
        /// tileset.json, or the file to convert
        input: PathBuf,
        /// Area in local metres: cx,cz,size
        #[arg(long, default_value = "0,0,200", allow_hyphen_values = true)]
        area: String,
        /// landxml, ifc, citygml, cityjson, dxf, glb, obj, stl, geotiff, asc, geojson or csv (default: from the output's extension)
        #[arg(long)]
        format: Option<String>,
        /// Contour interval in metres, where the format holds lines (0 = none)
        #[arg(long, default_value_t = 0.0)]
        interval: f64,
        /// Cell of a grid format (geotiff, asc) in metres [default: 1]
        #[arg(long)]
        cell: Option<f64>,
        /// Ground points kept after thinning
        #[arg(long, default_value_t = 50_000)]
        max_points: usize,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Scan to BIM: the buildings modelled from the point cloud, compared with it and exported with their roofs, walls and floors
    Bim {
        /// tileset.json
        tileset: PathBuf,
        /// Only buildings centred in this area, local metres: cx,cz,size [default: all]
        #[arg(long, allow_hyphen_values = true)]
        area: Option<String>,
        /// ifc, citygml, cityjson, dxf, glb, obj or stl (default: from the output's extension; .city.json is CityJSON)
        #[arg(long)]
        format: Option<String>,
        /// Assumed thickness of walls, roofs and floors in IFC, metres
        #[arg(long, default_value_t = 0.2)]
        thickness: f64,
        /// Add the ground
        #[arg(long)]
        ground: bool,
        /// Ground points kept after thinning
        #[arg(long, default_value_t = 50_000)]
        max_points: usize,
        /// Every building with its distance from the scan (.json)
        #[arg(long)]
        report: Option<PathBuf>,
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Cut and fill from a tileset's ground to a design surface (LandXML, CityGML or IFC)
    Earthwork {
        /// tileset.json
        tileset: PathBuf,
        design: PathBuf,
        /// Name of the design surface, when the file has several
        #[arg(long)]
        surface: Option<String>,
        /// Cell of the cut/fill map in metres (default: about 1/250 of the extent)
        #[arg(long)]
        cell: Option<f64>,
        /// Ground points kept after thinning
        #[arg(long, default_value_t = 150_000)]
        max_points: usize,
        /// Cut/fill map (.tif, .asc), or the whole report (.json)
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Summarise a tileset.json or .mpt tile
    Info { input: PathBuf },
    /// Archive a tileset as a byte-exact delta against a base tileset (e.g. an older conversion of the same area)
    Pack {
        dir: PathBuf,
        #[arg(long)]
        base: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Restore a tileset from `mpt pack` output (needs the same base tileset)
    Unpack {
        input: PathBuf,
        #[arg(long)]
        base: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
    },
}

#[derive(clap::ValueEnum, Clone, Copy, PartialEq, Eq, Debug)]
enum Profile {
    Web,
    Mobile,
}

#[derive(clap::Args, Clone)]
struct ReconArgs {
    /// Grid cell in metres (0 = from the point spacing)
    #[arg(long, default_value_t = 0.0)]
    cell: f64,
    /// Roof plane inlier distance in metres (about 3x the vertical noise)
    #[arg(long, default_value_t = 0.15)]
    tolerance: f64,
    /// Smallest footprint kept, m² (10 = the LINZ / OSM outline threshold: garages and sheds)
    #[arg(long, default_value_t = 10.0)]
    min_area: f64,
    /// Height jump between roof planes that becomes a vertical wall, metres
    #[arg(long, default_value_t = 0.5)]
    step: f64,
    /// Print one line per building
    #[arg(long, short)]
    verbose: bool,
}

impl ReconArgs {
    fn options(&self) -> reconstruct::ReconOptions {
        reconstruct::ReconOptions { cell: self.cell, tolerance: self.tolerance, min_area: self.min_area, step: self.step, verbose: self.verbose, ..Default::default() }
    }
}

/// mobile.json next to tileset.json: what the Android / iPhone layers need to show this tileset
/// (`MptLayer.load(url, Options(...))` / `MPTLayer.Options`), and how big the bundle is.
fn write_mobile_manifest(out: &std::path::Path, ts: &Tileset, opts: &lidar::LidarOptions) -> Result<()> {
    let bytes: u64 = walk_bytes(out);
    let geo = ts.crs.origin.as_ref();
    let m = serde_json::json!({
        "format": "mpt-mobile",
        "version": 1,
        "name": ts.name,
        "tileset": "tileset.json",
        "origin": geo.map(|o| serde_json::json!({ "lat": o.lat, "lon": o.lon })),
        "georeferenced": geo.is_some(),
        "bytes": bytes,
        "tiles": ts.stats.tiles,
        "points": opts.points,
        "layer": { "maxScreenError": 24.0, "budgetMB": 150.0, "pointSize": 2.0, "heightMetres": 0.0 },
        "notes": "Unzip into app storage and load file://<dir>/tileset.json, or host the folder and load its https URL."
    });
    std::fs::write(out.join("mobile.json"), serde_json::to_string_pretty(&m)?)?;
    eprintln!("lidar: mobile.json written ({:.1} MB bundle)", bytes as f64 / 1e6);
    Ok(())
}

fn walk_bytes(dir: &std::path::Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |rd| rd.flatten().map(|e| if e.path().is_dir() { walk_bytes(&e.path()) } else { file_size(&e.path()) }).sum())
}

fn parse_latlon(s: &str) -> Result<(f64, f64), String> {
    let (a, b) = s.split_once(',').ok_or("expected LAT,LON")?;
    let lat: f64 = a.trim().parse().map_err(|_| "bad latitude")?;
    let lon: f64 = b.trim().parse().map_err(|_| "bad longitude")?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err("LAT,LON out of range".into());
    }
    Ok((lat, lon))
}

/// The argument parser and the commands' large locals need more than the 1 MB main-thread stack Windows gives,
/// in unoptimised builds (even `--help` overflowed), so the program runs on a thread with a 64 MB stack.
fn main() -> Result<()> {
    std::thread::Builder::new()
        .name("mpt".into())
        .stack_size(64 << 20)
        .spawn(run)
        .context("starting the main thread")?
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let t0 = Instant::now();
    let ts = match cli.cmd {
        Cmd::Model { input, out, level, .. } if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("mpt")) => return single_tile(&input, &out, level, t0),
        Cmd::Model { input, out, lods, lod_min_triangles, origin, level } => model(&input, Output::new(&out, level)?, lods, lod_min_triangles, origin)?,
        Cmd::Lidar { inputs, out, profile, epsg, origin, max_points, mesh_cell, no_buildings, terrain_error, no_points, points, texture_px, plain, no_trees, imagery, city, roofs, photos, name, level } => {
            let mobile = profile == Profile::Mobile;
            let opts = lidar::LidarOptions {
                inputs,
                epsg,
                origin_latlon: origin,
                max_points: max_points.unwrap_or(if mobile { 100_000 } else { 250_000 }).max(1000),
                points: !no_points && (!mobile || points),
                mesh_cell,
                buildings: !no_buildings,
                terrain_error: terrain_error.map(|e| e.max(0.0)),
                mobile,
                textured: !plain,
                trees: !no_trees,
                imagery,
                city,
                roofs,
                photos,
                name,
                texture_px: texture_px.unwrap_or(if mobile { 512 } else { 1024 }),
            };
            if !opts.points && opts.mesh_cell.is_some_and(|c| c <= 0.0) {
                bail!("nothing to do: --no-points with --mesh-cell 0");
            }
            eprintln!("lidar: profile {}", if mobile { "mobile" } else { "web" });
            let ts = lidar::run(&opts, Output::new(&out, level)?)?;
            if mobile {
                write_mobile_manifest(&out, &ts, &opts)?;
            }
            ts
        }
        Cmd::Buildings { inputs, out, epsg, origin, recon, name, level } => {
            let l = lidar::load(&inputs, epsg)?;
            eprintln!("buildings: read in {:.1}s", t0.elapsed().as_secs_f64());
            let crs = lidar::crs(l.origin, l.epsg, l.tm, origin);
            let t1 = Instant::now();
            if l.street {
                bail!("this scan was taken from the street: it shows facades, not roofs; use an aerial scan for building models");
            }
            let rec = reconstruct::reconstruct(&l.cloud, &recon.options());
            eprintln!("buildings: {} reconstructed in {:.1}s", rec.buildings.len(), t1.elapsed().as_secs_f64());
            if rec.buildings.is_empty() {
                eprintln!("warning: no buildings found (needs class-6 points, or unclassified points standing 2 m above class-2 ground); nothing written");
                return Ok(());
            }
            let tiled = out.extension().is_none();
            let ground = tiled.then(|| lidar::rasterize(&l.cloud, 1.0));
            if let Some(ground) = &ground {
                // measured against the classified points themselves: no reference model needed
                let t2 = Instant::now();
                let (m, png) = survey::compare_cloud(&l.cloud, ground, &rec.mesh, recon.options().min_height, 0.5);
                std::fs::create_dir_all(&out)?;
                std::fs::write(out.join("diff.png"), png)?;
                std::fs::write(
                    out.join("report.json"),
                    serde_json::to_vec_pretty(&serde_json::json!({"points": l.cloud.pos.len(), "buildings": rec.buildings.len(), "against_points": m}))?,
                )?;
                let objs: Vec<String> = m.objects.iter().map(|c| format!("{}-{} m² {}/{}", c.min_m2, c.max_m2, c.detected, c.reference)).collect();
                eprintln!(
                    "buildings vs points: completeness {:.3} (tolerant {:.3}), correctness {:.3} (tolerant {:.3}), IoU {:.3}, roof MAE {:.2} m, RMSE {:.2} m, within 50 cm {:.1}%; objects {} ({:.1}s; report.json, diff.png)",
                    m.completeness,
                    m.completeness_tolerant,
                    m.correctness,
                    m.correctness_tolerant,
                    m.area.footprint_iou,
                    m.area.height_mae_m,
                    m.area.height_rmse_m,
                    m.area.within_50cm * 100.0,
                    objs.join(", "),
                    t2.elapsed().as_secs_f64()
                );
            }
            let look = ground.as_ref().map(|g| appearance::look(&l.cloud, g, 0.5));
            match write_buildings(&rec, look.as_ref().map(|l| &l.roofs), &out, &name, level, crs, l.source_bytes)? {
                Some(ts) => ts,
                None => return Ok(()),
            }
        }
        Cmd::ReverseTest { model, out, spacing, noise, seed, origin, recon } => return reverse_test(&model, &out, spacing, noise, seed, origin, &recon.options()),
        Cmd::Site { input, out, level } => site::run(&input, Output::new(&out, level)?)?,
        Cmd::Info { input } => return info(&input),
        Cmd::Traverse { stations, start, azimuth, transit, method, angular_tolerance, min_precision, out } => {
            return traverse::run(&traverse::Options { stations: &stations, start: &start, azimuth: &azimuth, transit, method: method.as_deref(), angular_tolerance, min_precision, out: out.as_deref() });
        }
        Cmd::Import { input, out } => return import::run(&input, out.as_deref()),
        Cmd::Export { input, area, format, interval, cell, max_points, out } => {
            return qa::export(&qa::ExportOptions { input: &input, area: qa::Area::parse(&area)?, format: format.as_deref(), contour_interval: interval, cell, max_points, out: &out });
        }
        Cmd::Bim { tileset, area, format, thickness, ground, max_points, report, out } => {
            let area = area.as_deref().map(qa::Area::parse).transpose()?;
            return qa::bim(&qa::BimOptions { tileset: &tileset, area, format: format.as_deref(), thickness, ground, max_points, report: report.as_deref(), out: out.as_deref() });
        }
        Cmd::Earthwork { tileset, design, surface, cell, max_points, out } => {
            return qa::earthwork(&qa::EarthworkOptions { tileset: &tileset, design: &design, surface: surface.as_deref(), cell, max_points, out: out.as_deref() });
        }
        Cmd::Qa { tileset, area, interval, datum, checkpoints, projected, tolerance, max_points, out } => {
            return qa::run(&qa::QaOptions {
                tileset: &tileset,
                area: qa::Area::parse(&area)?,
                contour_interval: interval,
                datum,
                checkpoints: checkpoints.as_deref(),
                projected,
                tolerance,
                max_points,
                out: out.as_deref(),
            });
        }
        Cmd::Bench { out, buildings, seed, spacing, noise } => return bench::bench(&bench::BenchOptions { seed, buildings, spacings: spacing, noises: noise }, &out),
        Cmd::Tiles { inputs, out, minzoom, maxzoom, max_features, max_vertices, extent, parts } => {
            return tiles::run(&inputs, parts.as_deref(), &out, &tiles::TileOptions { minzoom, maxzoom, max_features, max_vertices, extent, ..Default::default() });
        }
        Cmd::Validate { buildings, reference, labels, out } => return validate_cmd(&buildings, reference.as_deref(), labels.as_deref(), &out),
        Cmd::Extract { inputs, out, epsg, origin, name } => {
            extract::run(&extract::ExtractOptions { inputs, epsg, origin_latlon: origin, name }, &out)?;
            return Ok(());
        }
        Cmd::Pack { dir, base, out } => return pack::pack(&dir, &base, &out),
        Cmd::Unpack { input, base, out } => return pack::unpack(&input, &base, &out),
    };
    let s = &ts.stats;
    let ratio = if s.bytes > 0 { s.source_bytes as f64 / s.bytes as f64 } else { 0.0 };
    eprintln!(
        "done in {:.1}s: {} tiles, {:.2} MB ({} triangles, {} points, {} features); source {:.2} MB, {:.1}x smaller",
        t0.elapsed().as_secs_f64(),
        s.tiles,
        s.bytes as f64 / 1e6,
        s.triangles,
        s.points,
        s.features,
        s.source_bytes as f64 / 1e6,
        ratio
    );
    Ok(())
}

fn model(input: &PathBuf, out: Output, lods: usize, lod_min: usize, origin: Option<(f64, f64)>) -> Result<Tileset> {
    let g = gltf_in::load(input)?;
    let md = g.to_mesh().with_context(|| format!("converting {}", input.display()))?;
    if md.triangles() == 0 {
        bail!("{} has no triangles", input.display());
    }
    let bounds = md.bounds();
    let full = out.write("full", &Tile { layers: vec![Layer::Mesh(md.to_layer("model"))], engineering: None })?;
    let mut node = TileNode { bounds, error: 0.0, refine: Refine::Replace, content: Some(full), children: vec![] };
    // LOD chain: each coarser level is the parent of the finer one (refine = replace)
    if md.triangles() >= lod_min {
        let mut cur = md.clone();
        for level in 1..=lods {
            let (s, err) = cur.simplified(0.3);
            if s.triangles() == 0 || s.triangles() * 10 > cur.triangles() * 9 {
                break;
            }
            let content = out.write(&format!("lod{level}"), &Tile { layers: vec![Layer::Mesh(s.to_layer("model"))], engineering: None })?;
            // error never shrinks going up the chain
            let error = (err + node.error).max(node.error * 1.5).max(1e-3);
            node = TileNode { bounds, error, refine: Refine::Replace, content: Some(content), children: vec![node] };
            cur = s;
        }
    }
    let name = input.file_stem().and_then(|s| s.to_str()).unwrap_or("model").to_string();
    let crs = Crs { origin: origin.map(|(lat, lon)| GeoOrigin { lat, lon, h: 0.0 }), projected: None, rotation: 0.0 };
    out.finish(&name, "model", crs, node, file_size(input))
}

/// `-o name.mpt`: one full-detail tile, no tileset (small models placed like a glTF file).
fn single_tile(input: &PathBuf, out: &PathBuf, level: i32, t0: Instant) -> Result<()> {
    let md = gltf_in::load(input)?.to_mesh().with_context(|| format!("converting {}", input.display()))?;
    if md.triangles() == 0 {
        bail!("{} has no triangles", input.display());
    }
    let bytes = encode::encode_tile(&Tile { layers: vec![Layer::Mesh(md.to_layer("model"))], engineering: None }, level);
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(out, &bytes).with_context(|| format!("writing {}", out.display()))?;
    let src = file_size(input);
    eprintln!(
        "{} -> {}: {:.1} KB -> {:.1} KB ({:.0}%), {} triangles, {:.1}s",
        input.display(),
        out.display(),
        src as f64 / 1e3,
        bytes.len() as f64 / 1e3,
        bytes.len() as f64 * 100.0 / src.max(1) as f64,
        md.triangles(),
        t0.elapsed().as_secs_f64()
    );
    Ok(())
}

/// Write reconstructed buildings as GLB, a single MPT3D tile or a tileset directory (+ GLB).
/// Returns the tileset when one was written.
fn write_buildings(rec: &reconstruct::Reconstruction, look: Option<&appearance::RoofIntensity>, out: &std::path::Path, name: &str, level: i32, crs: Crs, source_bytes: u64) -> Result<Option<Tileset>> {
    if rec.buildings.is_empty() {
        bail!("no buildings found (needs class-6 points, or unclassified points standing 2 m above class-2 ground)");
    }
    let ext = out.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    match ext.as_deref() {
        Some("glb") => {
            std::fs::write(out, gltf_out::write_glb(&rec.mesh, name))?;
            eprintln!("{} buildings -> {}", rec.buildings.len(), out.display());
            Ok(None)
        }
        Some("mpt") => {
            std::fs::write(out, encode::encode_tile(&Tile { layers: vec![Layer::Mesh(rec.mesh.to_layer(name))], engineering: None }, level))?;
            eprintln!("{} buildings -> {}", rec.buildings.len(), out.display());
            Ok(None)
        }
        _ => {
            let o = Output::new(out, level)?;
            let root = tiling::building_tree(rec, look, &o, name)?;
            std::fs::write(out.join(format!("{name}.glb")), gltf_out::write_glb(&rec.mesh, name))?;
            std::fs::write(out.join(format!("{name}.json")), serde_json::to_vec_pretty(&rec.buildings)?)?;
            Ok(Some(o.finish(name, "buildings", crs, root, source_bytes)?))
        }
    }
}

/// model.glb -> simulated survey (scan.laz) -> reconstruction from the LAZ -> metrics.
#[allow(clippy::too_many_arguments)]
fn reverse_test(model: &PathBuf, out: &PathBuf, spacing: f64, noise: f64, seed: u64, origin: (f64, f64), o: &reconstruct::ReconOptions) -> Result<()> {
    let t0 = Instant::now();
    let original = gltf_in::load(model)?.to_mesh().with_context(|| format!("converting {}", model.display()))?;
    if original.triangles() == 0 {
        bail!("{} has no triangles", model.display());
    }
    std::fs::create_dir_all(out)?;
    let survey = survey::SurveyOptions { spacing, noise, seed, ..Default::default() };
    let cloud = survey::simulate(&original, &survey);
    let ground = original.bounds().min[1];

    // write it as a georeferenced LAZ (UTM) and read it back through the normal LiDAR path
    let zone = ((origin.1 + 180.0) / 6.0).floor() as u32 + 1;
    let (e0, n0) = geo::latlon_to_utm(origin.0, origin.1, zone);
    let epsg = if origin.0 >= 0.0 { 32600 + zone } else { 32700 + zone };
    let (z0, laz) = (600.0, out.join("scan.laz"));
    {
        let mut b = las::Builder::from((1, 4));
        b.point_format = las::point::Format::new(1).unwrap();
        b.point_format.is_compressed = true;
        b.transforms = las::Vector {
            x: las::Transform { scale: 0.001, offset: e0.floor() },
            y: las::Transform { scale: 0.001, offset: n0.floor() },
            z: las::Transform { scale: 0.001, offset: 0.0 },
        };
        let mut w = las::Writer::from_path(&laz, b.into_header()?)?;
        for (i, p) in cloud.pos.iter().enumerate() {
            w.write_point(las::Point {
                x: e0 + p[0] as f64,
                y: n0 - p[2] as f64,
                z: z0 + p[1] as f64,
                intensity: cloud.intensity[i],
                classification: las::point::Classification::new(cloud.class[i])?,
                gps_time: Some(i as f64 * 1e-5),
                ..Default::default()
            })?;
        }
        w.close()?;
    }
    let l = lidar::load(std::slice::from_ref(&laz), Some(epsg))?;
    let rec = reconstruct::reconstruct(&l.cloud, o);
    // the LAZ frame -> the model frame, to measure
    let shift = [e0 - l.origin[0], z0 - l.origin[2], l.origin[1] - n0];
    let mut in_model = rec.mesh.clone();
    for p in in_model.pos.iter_mut() {
        for k in 0..3 {
            p[k] -= shift[k];
        }
    }
    let (m, png) = survey::compare(&original, &in_model, ground, o.min_height, 0.1);
    std::fs::write(out.join("diff.png"), png)?;
    let crs = lidar::crs(l.origin, Some(epsg), l.tm, None);
    write_buildings(&rec, None, &out.join("tileset"), "buildings", 19, crs, l.source_bytes)?;
    std::fs::write(out.join("buildings.glb"), gltf_out::write_glb(&in_model, "buildings"))?;
    std::fs::write(out.join("buildings.mpt"), encode::encode_tile(&Tile { layers: vec![Layer::Mesh(in_model.to_layer("buildings"))], engineering: None }, 19))?;
    let report = serde_json::json!({
        "model": model.file_name().and_then(|n| n.to_str()),
        "survey": {"points": cloud.pos.len(), "spacing_m": spacing, "noise_m": noise, "density_pts_m2": 1.0 / (spacing * spacing), "laz_bytes": file_size(&laz)},
        "buildings": rec.buildings,
        "metrics": m,
        "seconds": t0.elapsed().as_secs_f64(),
    });
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
    println!("{}", serde_json::to_string_pretty(&report["metrics"])?);
    eprintln!("wrote {}: scan.laz, buildings.glb, buildings.mpt, tileset/, report.json, diff.png ({:.1}s)", out.display(), t0.elapsed().as_secs_f64());
    Ok(())
}

fn info(input: &PathBuf) -> Result<()> {
    if input.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("las") || e.eq_ignore_ascii_case("laz")) {
        return las_info(input);
    }
    let bytes = std::fs::read(input)?;
    if bytes.starts_with(MAGIC) {
        let t0 = Instant::now();
        let tile = decode::decode_tile(&bytes)?;
        println!("{}: {} bytes, decoded in {:.2} ms", input.display(), bytes.len(), t0.elapsed().as_secs_f64() * 1e3);
        for l in &tile.layers {
            match l {
                Layer::Mesh(m) => println!(
                    "  mesh {:?}: {} vertices, {} triangles, {} materials, {} textures ({} bytes), {} features, quantum {:.4} m",
                    m.name,
                    m.positions.len(),
                    m.indices.len() / 3,
                    m.materials.len(),
                    m.textures.len(),
                    m.textures.iter().map(|t| t.data.len()).sum::<usize>(),
                    m.features.count,
                    m.bounds.quantum().iter().fold(0.0f64, |a, b| a.max(*b))
                ),
                Layer::Points(p) => println!("  points {:?}: {} points, quantum {:.4} m", p.name, p.positions.len(), p.bounds.quantum().iter().fold(0.0f64, |a, b| a.max(*b))),
            }
        }
        return Ok(());
    }
    let ts: Tileset = serde_json::from_slice(&bytes).context("not a tileset.json or .mpt tile")?;
    println!("{} ({}), {} tiles, {:.2} MB", ts.name, ts.kind, ts.stats.tiles, ts.stats.bytes as f64 / 1e6);
    println!("{}", serde_json::to_string_pretty(&ts.crs)?);
    let mut depth_count = 0;
    ts.root.walk(&mut |_| depth_count += 1);
    println!("{depth_count} nodes; root error {:.3} m", ts.root.error);
    Ok(())
}

/// LAS / LAZ header, CRS and a class sample (the first 2M points: for COPC that is the root
/// octree node, a uniform thinning of the whole file).
fn las_info(input: &PathBuf) -> Result<()> {
    let t0 = Instant::now();
    let mut r = las::Reader::from_path(input).with_context(|| format!("opening {}", input.display()))?;
    let h = r.header().clone();
    let vlrs = || h.vlrs().iter().chain(h.evlrs());
    let c = geo::crs_from_vlrs(vlrs().map(|v| (v.user_id.as_str(), v.record_id, v.data.as_slice())));
    let copc = vlrs().any(|v| v.user_id.trim_end_matches('\0') == "copc");
    let b = h.bounds();
    let (w, d) = (b.max.x - b.min.x, b.max.y - b.min.y);
    let n = h.number_of_points();
    println!(
        "{}: LAS {}.{}, point format {}{}, {} points, {:.1} pts/m²",
        input.display(),
        h.version().major,
        h.version().minor,
        h.point_format().to_u8().unwrap_or(0),
        if copc { " (COPC)" } else { "" },
        n,
        n as f64 / (w * d).max(1.0)
    );
    println!("  extent {w:.1} x {d:.1} m, z {:.1}..{:.1}", b.min.z, b.max.z);
    println!("  CRS EPSG {} {}", c.epsg.map_or("unknown".into(), |e| e.to_string()), c.name.unwrap_or_default());
    if let Some(tm) = c.tm {
        let (cx, cy) = ((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
        let (lat, lon) = tm.inverse(cx, cy);
        println!("  centre {lat:.6}, {lon:.6}; grid north {:+.3} deg from true north", tm.grid_north_bearing(cx, cy));
    }
    let mut hist = [0u64; 256];
    let mut seen = 0u64;
    while seen < 2_000_000 {
        let chunk = r.read_points(500_000)?;
        if chunk.is_empty() {
            break;
        }
        for p in chunk.points() {
            hist[u8::from(p?.classification) as usize] += 1;
            seen += 1;
        }
    }
    let names = |c: usize| match c {
        0 => "never classified",
        1 => "unclassified",
        2 => "ground",
        3 => "low veg",
        4 => "medium veg",
        5 => "high veg",
        6 => "building",
        7 => "low noise",
        9 => "water",
        17 => "bridge deck",
        18 => "high noise",
        _ => "other",
    };
    println!("  classes in the first {seen} points:");
    for (c, &k) in hist.iter().enumerate().filter(|(_, &k)| k > 0) {
        println!("    {c:>3} {:<16} {:>6.2}%", names(c), 100.0 * k as f64 / seen.max(1) as f64);
    }
    println!("  read in {:.2} s", t0.elapsed().as_secs_f64());
    Ok(())
}

/// `mpt validate`: extracted buildings against reference outlines or labels.
fn validate_cmd(buildings: &std::path::Path, reference: Option<&std::path::Path>, labels: Option<&std::path::Path>, out: &std::path::Path) -> Result<()> {
    let read = |p: &std::path::Path| -> Result<serde_json::Value> { Ok(serde_json::from_slice(&std::fs::read(p).with_context(|| format!("reading {}", p.display()))?)?) };
    let tested_fc = read(buildings)?;
    let frame = validate::Frame::for_collection(&tested_fc);
    let tested = validate::from_geojson(&tested_fc, &frame);
    std::fs::create_dir_all(out)?;
    let mut md = String::from("# mpt validate

");
    let mut all = serde_json::Map::new();
    for (kind, path) in [("reference", reference), ("labels", labels)] {
        let Some(path) = path else { continue };
        let fc = read(path)?;
        let mut refs = validate::from_geojson(&fc, &frame);
        let flags: std::collections::HashMap<String, (bool, bool)> = fc["features"].as_array().into_iter().flatten().filter_map(|f| {
            let p = &f["properties"];
            let id = match &p["id"] { serde_json::Value::String(s) => s.clone(), serde_json::Value::Null => return None, v => v.to_string() };
            Some((id, (p["not_building"].as_bool().unwrap_or(false), p["footprint_wrong"].as_bool().unwrap_or(false))))
        }).collect();
        let rep = if kind == "labels" {
            // not-a-building labels are false positives: no reference for them
            refs.retain(|b| !flags.get(&b.id).is_some_and(|f| f.0));
            // only labelled buildings are scored: an unlabelled one is not a false positive
            let labelled: Vec<_> = tested.iter().filter(|b| flags.contains_key(&b.id)).cloned().collect();
            let mut rep = validate::validate_by_id(&refs, &labelled);
            // a footprint marked wrong scores as missed for the footprint metrics
            for r in rep.rows.iter_mut().filter(|r| flags.get(&r.reference).is_some_and(|f| f.1)) {
                r.iou = Some(0.0);
            }
            rep
        } else {
            let dropped = validate::clip_to_extent(&mut refs, &tested);
            if dropped > 0 {
                eprintln!("reference: {dropped} buildings outside the extracted extent left out");
                md += &format!("{dropped} reference buildings lie outside the extracted extent and are left out.

");
            }
            validate::validate(&refs, &tested)
        };
        let s = &rep.summary;
        eprintln!("{kind}: {} reference, {} extracted, completeness {:.3}, correctness {:.3}, IoU median {:.3}, shape accuracy {:.3} ({})", s.reference, s.tested, s.completeness, s.correctness, s.iou_median, s.shape_accuracy, s.shape_compared);
        md += &validate::markdown(&format!("against {} ({kind})", path.display()), s);
        md += "
";
        std::fs::write(out.join(format!("validation_{kind}.geojson")), serde_json::to_vec(&validate::error_layer(&refs, &tested, &rep, &frame))?)?;
        all.insert(kind.into(), serde_json::to_value(&rep)?);
    }
    if all.is_empty() {
        anyhow::bail!("give --reference and/or --labels");
    }
    std::fs::write(out.join("validation.json"), serde_json::to_vec_pretty(&all)?)?;
    std::fs::write(out.join("validation.md"), md)?;
    eprintln!("wrote {}", out.display());
    Ok(())
}
