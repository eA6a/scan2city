//! LiDAR (LAS / LAZ) -> MPT3D: a quadtree of point tiles with voxel-thinned overviews (refine =
//! add, so nothing is stored twice), plus optional terrain and building meshes derived from the
//! classified points (ground = class 2, building = class 6).

use crate::appearance::{self, Look, Ortho};
use crate::geo;
use crate::mesh::{normalize, MeshData};
use crate::out::{file_size, Output};
use anyhow::{bail, Context, Result};
use mpt_format::tileset::*;
use mpt_format::*;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;

pub struct LidarOptions {
    pub inputs: Vec<PathBuf>,
    pub epsg: Option<u32>,
    pub origin_latlon: Option<(f64, f64)>,
    pub max_points: usize,
    pub points: bool,
    /// Terrain / building raster cell in metres (0 = no meshes).
    /// None: 1 m, or 0.25 m for a scan from the street.
    pub mesh_cell: Option<f64>,
    pub buildings: bool,
    /// Leaf terrain tolerance in metres (adaptive TIN).
    /// None: 0.15 m (0.35 m for phones), or 0.04 m for a scan from the street (kerbs).
    pub terrain_error: Option<f64>,
    /// Phone profile: coarser defaults.
    pub mobile: bool,
    /// colour the terrain and buildings from the intensity (pseudo-orthophoto, roof colours)
    pub textured: bool,
    /// individual tree models from the vegetation returns
    pub trees: bool,
    /// true-colour orthophoto (WebP COG, or JPEG / PNG with a world file, in the points' grid) for the terrain and roof colours
    pub imagery: Vec<PathBuf>,
    /// Building outlines with heights (GeoJSON in the points' grid) for a street scan's facades.
    pub city: Option<PathBuf>,
    /// The city's roof model (CityGML in the points' grid) for those buildings.
    pub roofs: Vec<PathBuf>,
    /// Oriented photos of the scanning car, for the facades.
    pub photos: Option<PathBuf>,
    pub name: String,
    /// Largest terrain texture per tile, texels a side (1024 web, 512 phones).
    pub texture_px: usize,
}

/// Points in the local frame (f32 metres around the origin keeps millimetre precision over 10 km).
#[derive(Default)]
pub struct Cloud {
    pub pos: Vec<[f32; 3]>,
    pub class: Vec<u8>,
    pub intensity: Vec<u16>,
    pub rgb: Option<Vec<[u8; 3]>>,
}

/// Points of one or more LAS / LAZ files in the local frame, and where that frame sits.
pub struct Loaded {
    pub cloud: Cloud,
    /// Source-CRS coordinates (easting, northing, height) of the local origin.
    pub origin: [f64; 3],
    pub epsg: Option<u32>,
    /// The projection of the source coordinates (Transverse Mercator), when known.
    pub tm: Option<geo::Tm>,
    pub source_bytes: u64,
    /// Scanned from the street (mobile mapping): no roofs, and a gap beside the road is not ground.
    pub street: bool,
}

pub fn load(inputs: &[PathBuf], epsg: Option<u32>) -> Result<Loaded> {
    if inputs.is_empty() {
        bail!("no LiDAR input files");
    }
    // pass 1: headers -> extent, CRS and origin
    let mut ext = Bounds::EMPTY;
    let mut file_crs = geo::FileCrs { epsg, tm: epsg.and_then(geo::Tm::for_epsg), name: None };
    let mut total = 0u64;
    for p in inputs {
        let r = las::Reader::from_path(p).with_context(|| format!("opening {}", p.display()))?;
        let h = r.header();
        let b = h.bounds();
        ext.add([b.min.x, b.min.y, b.min.z]);
        ext.add([b.max.x, b.max.y, b.max.z]);
        total += h.number_of_points();
        if file_crs.epsg.is_none() && file_crs.tm.is_none() {
            file_crs = geo::crs_from_vlrs(h.vlrs().iter().chain(h.evlrs()).map(|v| (v.user_id.as_str(), v.record_id, v.data.as_slice())));
        }
    }
    let origin = [((ext.min[0] + ext.max[0]) / 2.0).floor(), ((ext.min[1] + ext.max[1]) / 2.0).floor(), ext.min[2].floor()];
    let geo::FileCrs { epsg, tm, name } = file_crs;
    eprintln!(
        "lidar: {total} points in {} file(s), extent {:.0} x {:.0} m, EPSG {}{}{}",
        inputs.len(),
        ext.max[0] - ext.min[0],
        ext.max[1] - ext.min[1],
        epsg.map_or("unknown".into(), |e| e.to_string()),
        name.map_or(String::new(), |n| format!(" ({n})")),
        if tm.is_some() { ", Transverse Mercator" } else { "" }
    );

    // pass 2: points -> local frame (x east, y up, z south)
    let mut cloud = Cloud::default();
    cloud.pos.reserve(total as usize);
    cloud.class.reserve(total as usize);
    cloud.intensity.reserve(total as usize);
    let mut any_rgb = false;
    for p in inputs {
        let mut r = las::Reader::from_path(p)?;
        let mut deep = None;
        loop {
            let chunk = r.read_points(1_000_000)?;
            if chunk.is_empty() {
                break;
            }
            // LAS colours are 16-bit; some writers only fill the low byte. A file does one or the
            // other: a dark point of a 16-bit file also has values under 256
            if deep.is_none() {
                deep = Some(chunk.points().filter_map(|p| p.ok()?.color).any(|c| c.red.max(c.green).max(c.blue) > 255));
            }
            for pt in chunk.points() {
                let pt = pt?;
                if pt.is_withheld {
                    continue;
                }
                cloud.pos.push([(pt.x - origin[0]) as f32, (pt.z - origin[2]) as f32, -(pt.y - origin[1]) as f32]);
                cloud.class.push(u8::from(pt.classification));
                cloud.intensity.push(pt.intensity);
                if let Some(c) = pt.color {
                    if !any_rgb {
                        any_rgb = true;
                        let mut rgb = Vec::with_capacity(total as usize);
                        rgb.resize(cloud.pos.len() - 1, [0; 3]);
                        cloud.rgb = Some(rgb);
                    }
                    let s = |v: u16| if deep == Some(true) { (v >> 8) as u8 } else { v.min(255) as u8 };
                    cloud.rgb.as_mut().unwrap().push([s(c.red), s(c.green), s(c.blue)]);
                } else if let Some(rgb) = cloud.rgb.as_mut() {
                    rgb.push([0; 3]);
                }
            }
        }
    }
    let source_bytes = inputs.iter().map(|p| file_size(p)).sum();
    let mut hist = [0u64; 256];
    for &c in &cloud.class {
        hist[c as usize] += 1;
    }
    let classes: Vec<String> = hist.iter().enumerate().filter(|(_, &n)| n > 0).map(|(c, n)| format!("{c}:{n}")).collect();
    eprintln!("lidar: classes {}", classes.join(" "));
    let unclassified = hist[2] == 0 && hist[11] == 0;
    if unclassified {
        let n = crate::ground::classify(&mut cloud);
        eprintln!("lidar: no ground class in the file: {n} points found to be ground ({:.0}%)", 100.0 * n as f64 / cloud.pos.len().max(1) as f64);
    }
    let street = hist[6] == 0 && crate::ground::from_street(&cloud);
    if street && unclassified {
        let n = crate::ground::keep_connected(&mut cloud);
        eprintln!("lidar: {n} of them lie apart from the street surface and are not ground");
    }
    if street {
        eprintln!("lidar: scanned from the street: it shows facades, not roofs, so facades are modelled, not whole buildings");
    }
    Ok(Loaded { cloud, origin, epsg, tm, source_bytes, street })
}

/// Georeference of a local frame whose origin is `origin` in the source grid: WGS84 position of
/// the origin, and the grid convergence there as `rotation` (the frame's -z is grid north).
pub fn crs(origin: [f64; 3], epsg: Option<u32>, tm: Option<geo::Tm>, origin_latlon: Option<(f64, f64)>) -> Crs {
    let (latlon, rotation) = match (origin_latlon, tm) {
        (Some(ll), _) => (Some(ll), 0.0),
        (None, Some(tm)) => (Some(tm.inverse(origin[0], origin[1])), tm.grid_north_bearing(origin[0], origin[1])),
        _ => (None, 0.0),
    };
    if latlon.is_none() {
        eprintln!("warning: no georeference (the CRS is not Transverse Mercator: pass --epsg or --origin LAT,LON) - the tileset will not line up with map sites");
    }
    Crs { origin: latlon.map(|(lat, lon)| GeoOrigin { lat, lon, h: origin[2] }), projected: epsg.map(|e| Projected { epsg: e, origin }), rotation }
}

pub fn run(opts: &LidarOptions, out: Output) -> Result<Tileset> {
    TERRAIN_TEXTURE.store(opts.texture_px.clamp(64, 4096), std::sync::atomic::Ordering::Relaxed);
    let Loaded { mut cloud, origin, epsg, tm, source_bytes, street } = load(&opts.inputs, opts.epsg)?;
    let mesh_cell = opts.mesh_cell.unwrap_or(if street { 0.25 } else { 1.0 });
    let terrain_error = opts.terrain_error.unwrap_or(if street { 0.04 } else if opts.mobile { 0.35 } else { 0.15 });

    let mut children = Vec::new();
    // facades, poles and trees first: they give their points a class
    let mut raster = None;
    let mut found = crate::street::Street::default();
    if street && mesh_cell > 0.0 {
        let mut r = rasterize(&cloud, mesh_cell);
        r.keep_near_ground(&cloud, STREET_REACH);
        found = crate::street::find(&mut cloud, &r);
        raster = Some(r);
    }
    if opts.points && !cloud.pos.is_empty() {
        let mut b = Bounds::EMPTY;
        for p in &cloud.pos {
            b.add(p.map(|v| v as f64));
        }
        let all: Vec<u32> = (0..cloud.pos.len() as u32).collect();
        let square = square_xz(&b);
        let mut points = point_node(&cloud, all, square, "p", opts.max_points, 0, &out)?;
        if street {
            // the points are the scene here, with no models under them: refine until they lie
            // a few pixels apart, not the 16 a model may be off
            fn finer(n: &mut TileNode) {
                n.error *= 4.0;
                n.children.iter_mut().for_each(finer);
            }
            finer(&mut points);
        }
        children.push(points);
    }
    if mesh_cell > 0.0 && !cloud.pos.is_empty() {
        let r = raster.unwrap_or_else(|| rasterize(&cloud, mesh_cell));
        // appearance from the points themselves: pseudo-orthophoto + roof intensity
        let mut look = opts.textured.then(|| appearance::look(&cloud, &r, ORTHO_PX));
        if let (Some(l), false) = (look.as_mut(), opts.imagery.is_empty()) {
            let (xb, zb) = (r.x0 + r.w as f64 * r.cell, r.z0 + r.h as f64 * r.cell);
            let mut photo = crate::imagery::load_all(&opts.imagery, origin, r.x0, r.z0, xb, zb)?;
            photo.fill_from(&l.ortho); // outside the photo: the pseudo-orthophoto
            l.roofs.set_photo(&photo);
            l.ortho = photo;
        } else if let (Some(l), true) = (look.as_mut(), street) {
            // the colours of the ground points themselves
            if let Some(mut photo) = Ortho::from_ground(&cloud, &r, STREET_PX) {
                photo.fill_from(&l.ortho);
                l.ortho = photo;
            }
        }
        let views = match &opts.photos {
            Some(dir) if street => crate::photos::read(dir, origin)?,
            Some(_) => bail!("--photos colours the facades of a scan from the street; this one was taken from the air"),
            None => vec![],
        };
        if opts.buildings && !street {
            // planar-roof models (RANSAC + regularised outlines) in an LOD quadtree, not raster blocks
            let rec = crate::reconstruct::reconstruct(&cloud, &Default::default());
            eprintln!("lidar: {} buildings reconstructed", rec.buildings.len());
            if !rec.buildings.is_empty() {
                children.push(crate::tiling::building_tree(&rec, look.as_ref().map(|l| &l.roofs), &out, "b")?);
            }
        }
        let mut obstacles = None;
        if opts.buildings {
            let mut houses = match &opts.city {
                Some(p) if street => {
                    let roofs = if opts.roofs.is_empty() { None } else { Some(crate::roofs::Roofs::read(&opts.roofs, origin, epsg)?) };
                    crate::city::fuse(p, roofs.as_ref(), origin, &found)?
                }
                Some(_) => bail!("--city completes the facades of a scan from the street; this one was taken from the air"),
                None => Default::default(),
            };
            if let (Some([xa, za, xb, zb]), false, true) = (houses.extent(), opts.imagery.is_empty(), opts.textured) {
                houses.paint(crate::imagery::load_all(&opts.imagery, origin, xa, za, xb, zb)?);
            }
            let mut skin = Default::default();
            if !views.is_empty() {
                let o = crate::photos::Obstacles::new(&cloud, &houses.wall_triangles());
                skin = crate::street::skin(&views, &found, &mut houses, &cloud, &o);
                obstacles = Some(o);
            }
            children.extend(crate::street::tiles(&found, &houses, &skin, &out)?);
        }
        if let (Some(l), false) = (look.as_mut(), views.is_empty()) {
            let o = obstacles.unwrap_or_else(|| crate::photos::Obstacles::new(&cloud, &[]));
            let extent = [r.x0, r.z0, r.x0 + r.w as f64 * r.cell, r.z0 + r.h as f64 * r.cell];
            let known = |x: f64, z: f64| x >= extent[0] && z >= extent[1] && x < extent[2] && z < extent[3] && r.is_known(((x - r.x0) / r.cell) as usize, ((z - r.z0) / r.cell) as usize);
            let photo = crate::photos::ground(&views, extent, known, |x, z| r.ground_bilinear(x, z), &cloud, &o);
            photo.adapt(&mut l.ortho);
            l.ortho.near = Some(photo);
        }
        children.push(meshes(&cloud, &r, look.as_ref(), terrain_error, &out)?);
        if opts.trees {
            let trees = if street { found.trees } else { crate::trees::detect(&cloud, &r) };
            eprintln!("lidar: {} trees", trees.len());
            if !trees.is_empty() {
                children.push(crate::trees::tree_tree(&trees, &out, "v")?);
            }
        }
    }
    let mut bounds = Bounds::EMPTY;
    for c in &children {
        bounds.union(&c.bounds);
    }
    let root = TileNode { bounds, error: children.iter().map(|c| c.error).fold(0.0, f64::max) * 2.0, refine: Refine::Add, content: None, children };

    let crs = crs(origin, epsg, tm, opts.origin_latlon);
    out.finish(&opts.name, "lidar", crs, root, source_bytes)
}

fn square_xz(b: &Bounds) -> Bounds {
    let s = (b.max[0] - b.min[0]).max(b.max[2] - b.min[2]).max(1.0);
    Bounds { min: [b.min[0], b.min[1], b.min[2]], max: [b.min[0] + s, b.max[1], b.min[2] + s] }
}

fn morton3(q: [u16; 3]) -> u64 {
    fn spread(v: u16) -> u64 {
        let mut x = v as u64;
        x = (x | (x << 32)) & 0x1f00000000ffff;
        x = (x | (x << 16)) & 0x1f0000ff0000ff;
        x = (x | (x << 8)) & 0x100f00f00f00f00f;
        x = (x | (x << 4)) & 0x10c30c30c30c30c3;
        x = (x | (x << 2)) & 0x1249249249249249;
        x
    }
    spread(q[0]) | (spread(q[1]) << 1) | (spread(q[2]) << 2)
}

/// Point layer for a set of points, Morton-ordered for small deltas.
pub fn point_layer(cloud: &Cloud, idx: &[u32], name: &str) -> PointLayer {
    let mut b = Bounds::EMPTY;
    for &i in idx {
        b.add(cloud.pos[i as usize].map(|v| v as f64));
    }
    let mut q: Vec<(u64, [u16; 3], u32)> = idx
        .iter()
        .map(|&i| {
            let p = b.quantize(cloud.pos[i as usize].map(|v| v as f64));
            (morton3(p), p, i)
        })
        .collect();
    q.sort_unstable_by_key(|t| t.0);
    PointLayer {
        name: name.into(),
        bounds: b,
        positions: q.iter().map(|t| t.1).collect(),
        classification: Some(q.iter().map(|t| cloud.class[t.2 as usize]).collect()),
        intensity: Some(q.iter().map(|t| cloud.intensity[t.2 as usize]).collect()),
        colors: cloud.rgb.as_ref().map(|c| q.iter().map(|t| c[t.2 as usize]).collect()),
    }
}

/// Recursive quadtree: an inner node keeps one point per voxel (cell = node size / 128), its
/// children hold the rest. Error = voxel size: drawing the node alone misses detail below it.
fn point_node(cloud: &Cloud, idx: Vec<u32>, square: Bounds, id: &str, max_points: usize, depth: usize, out: &Output) -> Result<TileNode> {
    let mut b = Bounds::EMPTY;
    for &i in &idx {
        b.add(cloud.pos[i as usize].map(|v| v as f64));
    }
    let bounds = Bounds { min: [square.min[0], b.min[1], square.min[2]], max: [square.max[0], b.max[1], square.max[2]] };
    if idx.len() <= max_points || depth >= 18 {
        let content = out.write(id, &Tile { layers: vec![Layer::Points(point_layer(cloud, &idx, "lidar"))], engineering: None })?;
        return Ok(TileNode { bounds, error: 0.0, refine: Refine::Add, content: Some(content), children: vec![] });
    }
    let size = square.max[0] - square.min[0];
    let cell = size / 128.0;
    let mut seen: HashMap<(i32, i32, i32), ()> = HashMap::with_capacity(max_points);
    let mut keep = Vec::new();
    let mut quads: [Vec<u32>; 4] = Default::default();
    let half = [square.min[0] + size / 2.0, square.min[2] + size / 2.0];
    for i in idx {
        let p = cloud.pos[i as usize];
        let key = (((p[0] as f64 - square.min[0]) / cell) as i32, ((p[1] as f64 - b.min[1]) / cell) as i32, ((p[2] as f64 - square.min[2]) / cell) as i32);
        if seen.insert(key, ()).is_none() {
            keep.push(i);
        } else {
            let q = (p[0] as f64 >= half[0]) as usize + 2 * (p[2] as f64 >= half[1]) as usize;
            quads[q].push(i);
        }
    }
    let content = out.write(id, &Tile { layers: vec![Layer::Points(point_layer(cloud, &keep, "lidar"))], engineering: None })?;
    // the four quadrants are independent: build them in parallel (order kept by the indexed collect)
    let children = quads
        .into_par_iter()
        .enumerate()
        .filter(|(_, pts)| !pts.is_empty())
        .map(|(q, pts)| {
            let (x0, z0) = (if q & 1 == 1 { half[0] } else { square.min[0] }, if q & 2 == 2 { half[1] } else { square.min[2] });
            let sq = Bounds { min: [x0, square.min[1], z0], max: [x0 + size / 2.0, square.max[1], z0 + size / 2.0] };
            point_node(cloud, pts, sq, &format!("{id}{q}"), max_points, depth + 1, out)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(TileNode { bounds, error: cell, refine: Refine::Add, content: Some(content), children })
}

// ---------------------------------------------------------------------------------------------
// Terrain and buildings from classified points

pub(crate) struct Raster {
    pub x0: f64,
    pub z0: f64,
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    /// ground height per cell (measured or filled from the nearest measured cell)
    pub ground: Vec<f32>,
    /// cells near measured ground; None: all of them
    pub known: Option<Vec<bool>>,
}

/// Half the widest gap in measured ground that the terrain of a street scan closes, metres (under
/// parked cars).
const STREET_REACH: f64 = 1.5;
/// The scan's ground ends a little before the walls it meets, metres.
const FOOT_REACH: f64 = 0.75;
/// Pixel of the ground texture made from a street scan's own colours, metres.
const STREET_PX: f64 = 0.08;

impl Raster {
    /// Keeps the terrain to the measured ground and the gaps up to twice `reach` metres wide in it.
    pub fn keep_near_ground(&mut self, cloud: &Cloud, reach: f64) {
        let (w, h) = (self.w, self.h);
        let mut hit = vec![false; w * h];
        for (p, _) in cloud.pos.iter().zip(&cloud.class).filter(|(_, c)| **c == 2) {
            let i = (((p[0] as f64 - self.x0) / self.cell) as usize).min(w - 1);
            let j = (((p[2] as f64 - self.z0) / self.cell) as usize).min(h - 1);
            hit[j * w + i] = true;
        }
        let r = (reach / self.cell).round() as usize;
        let open: Vec<bool> = crate::extract::dilate(&hit, w, h, r).into_iter().map(|m| !m).collect();
        let closed = crate::extract::dilate(&open, w, h, r).into_iter().zip(hit).map(|(m, hit)| !m || hit);
        // and up to the feet of the walls
        let closed: Vec<bool> = closed.collect();
        self.known = Some(crate::extract::dilate(&closed, w, h, (FOOT_REACH / self.cell).round() as usize));
    }
    fn is_known(&self, x: usize, z: usize) -> bool {
        self.known.as_ref().is_none_or(|k| k[z.min(self.h - 1) * self.w + x.min(self.w - 1)])
    }

    /// Ground height under a local-frame position (clamped to the raster).
    pub fn ground_at(&self, x: f64, z: f64) -> f64 {
        let i = ((x - self.x0) / self.cell).floor().clamp(0.0, (self.w - 1) as f64) as usize;
        let j = ((z - self.z0) / self.cell).floor().clamp(0.0, (self.h - 1) as f64) as usize;
        self.ground[j * self.w + i] as f64
    }
}

impl Raster {
    /// Ground height by bilinear interpolation between cell centres (a cell's value is the mean of
    /// its points, so it belongs at the centre; the terrain mesh puts its vertices there too).
    pub fn ground_bilinear(&self, x: f64, z: f64) -> f64 {
        let fx = ((x - self.x0) / self.cell - 0.5).clamp(0.0, (self.w - 1) as f64);
        let fz = ((z - self.z0) / self.cell - 0.5).clamp(0.0, (self.h - 1) as f64);
        let (i, j) = ((fx as usize).min(self.w - 2), (fz as usize).min(self.h - 2));
        let (u, v) = (fx - i as f64, fz - j as f64);
        let g = |a: usize, b: usize| self.ground[b * self.w + a] as f64;
        (g(i, j) * (1.0 - u) + g(i + 1, j) * u) * (1.0 - v) + (g(i, j + 1) * (1.0 - u) + g(i + 1, j + 1) * u) * v
    }
}

pub(crate) fn rasterize(cloud: &Cloud, cell: f64) -> Raster {
    let mut b = Bounds::EMPTY;
    for p in &cloud.pos {
        b.add(p.map(|v| v as f64));
    }
    let w = ((b.max[0] - b.min[0]) / cell).ceil() as usize + 1;
    let h = ((b.max[2] - b.min[2]) / cell).ceil() as usize + 1;
    let has_ground = cloud.class.iter().any(|&c| c == 2);
    let mut sum = vec![0f64; w * h];
    let mut cnt = vec![0u32; w * h];
    let mut low = vec![f32::INFINITY; w * h];
    for (i, p) in cloud.pos.iter().enumerate() {
        let x = ((p[0] as f64 - b.min[0]) / cell) as usize;
        let z = ((p[2] as f64 - b.min[2]) / cell) as usize;
        let k = z.min(h - 1) * w + x.min(w - 1);
        let c = cloud.class[i];
        if c == 2 {
            sum[k] += p[1] as f64;
            cnt[k] += 1;
        }
        low[k] = low[k].min(p[1]);
    }
    let mut ground: Vec<f32> = (0..w * h)
        .map(|k| {
            if has_ground {
                if cnt[k] > 0 {
                    (sum[k] / cnt[k] as f64) as f32
                } else {
                    f32::NAN
                }
            } else if low[k].is_finite() {
                low[k]
            } else {
                f32::NAN
            }
        })
        .collect();
    // cells without a ground return (under buildings, dense canopy): seed from the nearest measured
    // cell (BFS), then relax to a harmonic membrane so the fill is smooth instead of terraced
    let measured: Vec<bool> = ground.iter().map(|v| !v.is_nan()).collect();
    let mut queue: std::collections::VecDeque<usize> = (0..w * h).filter(|&k| measured[k]).collect();
    while let Some(k) = queue.pop_front() {
        let (x, z) = (k % w, k / w);
        let v = ground[k];
        for nk in [(x > 0).then(|| k - 1), (x + 1 < w).then(|| k + 1), (z > 0).then(|| k - w), (z + 1 < h).then(|| k + w)].into_iter().flatten() {
            if ground[nk].is_nan() {
                ground[nk] = v;
                queue.push_back(nk);
            }
        }
    }
    let fallback = ground.iter().copied().filter(|v| !v.is_nan()).fold(f32::INFINITY, f32::min);
    for g in ground.iter_mut() {
        if g.is_nan() {
            *g = if fallback.is_finite() { fallback } else { 0.0 };
        }
    }
    let holes = measured.iter().filter(|m| !**m).count();
    if holes > 0 {
        for _ in 0..HOLE_RELAX {
            let prev = ground.clone();
            ground.par_iter_mut().enumerate().filter(|(k, _)| !measured[*k]).for_each(|(k, v)| *v = mean4(&prev, w, h, k, f32::INFINITY));
        }
    }
    // measured cells: one edge-preserving smoothing pass (neighbours within NOISE only) removes the
    // centimetre noise that would otherwise pin TIN vertices, while kerbs and banks stay sharp
    let prev = ground.clone();
    ground.par_iter_mut().enumerate().filter(|(k, _)| measured[*k]).for_each(|(k, v)| *v = mean4(&prev, w, h, k, if cell < 0.5 { FINE_NOISE } else { NOISE }));
    Raster { x0: b.min[0], z0: b.min[2], cell, w, h, ground, known: None }
}

const TERRAIN_TILE: usize = 256;
/// The same under photos from the street, and the pixels of error on screen that count for one of a
/// tile's texels: without them a flat street would never need its sharpest picture.
const STREET_TILE: usize = 128;
const BLUR: f64 = 10.0;
/// Orthophoto pixel (m) and the largest terrain texture per tile (texels a side).
const ORTHO_PX: f64 = 0.5;
/// Set from `LidarOptions::texture_px` at the start of a run.
static TERRAIN_TEXTURE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1024);
/// Jacobi iterations that smooth filled holes (enough for a 20 m footprint to lose its steps).
const HOLE_RELAX: usize = 64;
/// Ground noise in metres: differences below this are smoothed, above it are real relief.
const NOISE: f32 = 0.15;
/// The same on a fine raster, which shows kerbs.
const FINE_NOISE: f32 = 0.04;

/// Mean of a cell and its 8 neighbours that lie within `tol` of it.
fn mean4(g: &[f32], w: usize, h: usize, k: usize, tol: f32) -> f32 {
    let (x, z) = ((k % w) as i64, (k / w) as i64);
    let c = g[k];
    let (mut s, mut n) = (0f32, 0f32);
    for dz in -1..=1i64 {
        for dx in -1..=1i64 {
            let (nx, nz) = (x + dx, z + dz);
            if nx < 0 || nz < 0 || nx >= w as i64 || nz >= h as i64 || (tol.is_infinite() && dx == 0 && dz == 0) {
                continue;
            }
            let v = g[nz as usize * w + nx as usize];
            if (v - c).abs() <= tol {
                s += v;
                n += 1.0;
            }
        }
    }
    if n > 0.0 { s / n } else { c }
}

/// Terrain for cells x0..=x1, z0..=z1 sampled every `step` cells, then simplified with meshopt
/// within `error` metres (an adaptive TIN: flat fields collapse to a few triangles, kerbs and
/// banks keep their vertices). The border is locked so neighbouring tiles meet without cracks.
#[allow(clippy::too_many_arguments)]
fn terrain_mesh(r: &Raster, x0: usize, z0: usize, x1: usize, z1: usize, step: usize, error: f64, skirt: f64, mats: &[Material], ortho: Option<&Ortho>) -> MeshData {
    let xs: Vec<usize> = (x0..=x1).step_by(step).chain(if (x1 - x0) % step != 0 { Some(x1) } else { None }).collect();
    let zs: Vec<usize> = (z0..=z1).step_by(step).chain(if (z1 - z0) % step != 0 { Some(z1) } else { None }).collect();
    let g = |x: usize, z: usize| r.ground[z.min(r.h - 1) * r.w + x.min(r.w - 1)] as f64;
    let mut pos = Vec::with_capacity(xs.len() * zs.len());
    let mut nrm = Vec::with_capacity(xs.len() * zs.len());
    for &z in &zs {
        for &x in &xs {
            pos.push([r.x0 + (x as f64 + 0.5) * r.cell, g(x, z), r.z0 + (z as f64 + 0.5) * r.cell]);
            let dx = g(x + 1, z) - g(x.saturating_sub(1), z);
            let dz = g(x, z + 1) - g(x, z.saturating_sub(1));
            nrm.push(normalize([-dx, 2.0 * r.cell, -dz]));
        }
    }
    let w = xs.len() as u32;
    let mut idx = Vec::new();
    for j in 0..zs.len() as u32 - 1 {
        for i in 0..w - 1 {
            let a = j * w + i;
            let (p, q) = ([xs[i as usize], xs[i as usize + 1]], [zs[j as usize], zs[j as usize + 1]]);
            if !p.iter().all(|&x| q.iter().all(|&z| r.is_known(x, z))) {
                continue;
            }
            idx.extend_from_slice(&[a, a + w, a + 1, a + 1, a + w, a + w + 1]);
        }
    }
    if idx.is_empty() {
        return MeshData::default();
    }
    let (pos, nrm, idx) = if error > 0.0 { simplify_terrain(&pos, &nrm, &idx, error) } else { (pos, nrm, idx) };
    let (pos, nrm, idx) = if skirt > 0.0 { add_skirt(pos, nrm, idx, skirt) } else { (pos, nrm, idx) };
    let mut m = MeshData { materials: mats.to_vec(), ..Default::default() };
    match ortho {
        Some(o) => {
            // the tile's own orthophoto, spanning exactly its vertex extent (cell centres)
            let (xa, za) = (r.x0 + (x0 as f64 + 0.5) * r.cell, r.z0 + (z0 as f64 + 0.5) * r.cell);
            let (xb, zb) = (r.x0 + (x1 as f64 + 0.5) * r.cell, r.z0 + (z1 as f64 + 0.5) * r.cell);
            let uv = appearance::ortho_uvs(&pos, xa, za, xb, zb);
            let photo = o.near.as_ref().is_some_and(|n| n.covers(xa, za, xb, zb));
            m.materials = vec![if photo { crate::street::photo_material() } else { appearance::terrain_material() }];
            m.textures = vec![appearance::ortho_texture(o, xa, za, xb, zb, texture_side(o))];
            m.push(0, &pos, Some(&nrm), Some(&uv), None, None, &idx);
        }
        None => m.push(0, &pos, Some(&nrm), None, None, None, &idx),
    }
    m
}

/// Largest terrain texture: a tile of a photographed street shows all its photos do.
fn texture_side(o: &Ortho) -> usize {
    let n = TERRAIN_TEXTURE.load(std::sync::atomic::Ordering::Relaxed);
    if o.near.is_some() { n * 25 / 16 } else { n }
}

/// A vertical curtain `depth` metres deep under every open edge: hides the gaps between tiles
/// drawn at different levels of detail (the gap is never larger than the coarser tile's error).
fn add_skirt(mut pos: Vec<[f64; 3]>, mut nrm: Vec<[f32; 3]>, mut idx: Vec<u32>, depth: f64) -> (Vec<[f64; 3]>, Vec<[f32; 3]>, Vec<u32>) {
    let mut edges: HashMap<(u32, u32), u32> = HashMap::with_capacity(idx.len());
    for t in idx.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut below: HashMap<u32, u32> = HashMap::new();
    let tris = idx.len() / 3;
    for ti in 0..tris {
        let t = [idx[3 * ti], idx[3 * ti + 1], idx[3 * ti + 2]];
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if edges[&(a.min(b), a.max(b))] != 1 {
                continue;
            }
            let mut low = |v: u32| {
                *below.entry(v).or_insert_with(|| {
                    let p = pos[v as usize];
                    pos.push([p[0], p[1] - depth, p[2]]);
                    nrm.push(nrm[v as usize]);
                    pos.len() as u32 - 1
                })
            };
            let (la, lb) = (low(a), low(b));
            // same winding as the edge's triangle, so the curtain faces outwards
            idx.extend_from_slice(&[b, a, la, b, la, lb]);
        }
    }
    (pos, nrm, idx)
}

/// meshopt edge collapse in a local f32 frame with the border locked, then drop unused vertices.
fn simplify_terrain(pos: &[[f64; 3]], nrm: &[[f32; 3]], idx: &[u32], error: f64) -> (Vec<[f64; 3]>, Vec<[f32; 3]>, Vec<u32>) {
    let c = pos[0];
    let local: Vec<[f32; 3]> = pos.iter().map(|p| [(p[0] - c[0]) as f32, (p[1] - c[1]) as f32, (p[2] - c[2]) as f32]).collect();
    let scale = meshopt::simplify_scale_decoder(&local).max(1e-6);
    let s = meshopt::simplify_decoder(idx, &local, 0, error as f32 / scale, meshopt::SimplifyOptions::LockBorder, None);
    let mut remap = vec![u32::MAX; pos.len()];
    let (mut p2, mut n2) = (Vec::new(), Vec::new());
    let i2: Vec<u32> = s
        .iter()
        .map(|&i| {
            let r = &mut remap[i as usize];
            if *r == u32::MAX {
                *r = p2.len() as u32;
                p2.push(pos[i as usize]);
                n2.push(nrm[i as usize]);
            }
            *r
        })
        .collect();
    (p2, n2, i2)
}

fn meshes(cloud: &Cloud, r: &Raster, look: Option<&Look>, terrain_error: f64, out: &Output) -> Result<TileNode> {
    // accuracy of the ground surface against the class-2 points themselves (bilinear in the raster)
    let res: Vec<f64> = cloud.pos.par_iter().zip(cloud.class.par_iter()).filter(|(_, c)| **c == 2).map(|(p, _)| (r.ground_bilinear(p[0] as f64, p[2] as f64) - p[1] as f64).abs()).collect();
    let rmse = (res.iter().map(|d| d * d).sum::<f64>() / res.len().max(1) as f64).sqrt();
    let within = res.iter().filter(|d| **d <= terrain_error.max(0.1)).count() as f64 / res.len().max(1) as f64;
    eprintln!(
        "lidar: terrain raster {} x {} cells of {} m; vs {} ground points RMSE {:.3} m, {:.1}% within {:.2} m (TIN adds at most {:.2} m)",
        r.w, r.h, r.cell, res.len(), rmse, within * 100.0, terrain_error.max(0.1), terrain_error
    );
    let ground_mat = vec![Material { name: "terrain".into(), base_color: [0.86, 0.80, 0.70, 1.0], roughness: 1.0, ..Default::default() }];
    let ortho = look.map(|l| &l.ortho);
    terrain_node(&r, 0, 0, r.w - 1, r.h - 1, terrain_error, &ground_mat, ortho, "t", out)
}

/// Terrain quadtree over cells x0..=x1, z0..=z1. A node samples its area every `step` cells
/// (at most TERRAIN_TILE x TERRAIN_TILE vertices), simplifies that within a tolerance that grows
/// with the step, and records as its geometric error what it really loses: the largest gap
/// between the full raster and the sampled surface, plus the simplification tolerance. Children
/// split on TERRAIN_TILE boundaries; leaves are full resolution within `leaf_error`. Every tile
/// gets a skirt as deep as its error, so neighbours drawn at different levels show no cracks.
#[allow(clippy::too_many_arguments)]
fn terrain_node(r: &Raster, x0: usize, z0: usize, x1: usize, z1: usize, leaf_error: f64, mats: &[Material], ortho: Option<&Ortho>, id: &str, out: &Output) -> Result<TileNode> {
    let size = (x1 - x0).max(z1 - z0);
    let tile = if ortho.is_some_and(|o| o.near.is_some()) { STREET_TILE } else { TERRAIN_TILE };
    let step = size.div_ceil(TERRAIN_TILE).max(1);
    let (tolerance, error) = if step == 1 { (leaf_error, 0.0) } else {
        let tol = leaf_error.max(0.25 * step as f64 * r.cell);
        (tol, sampling_error(r, x0, z0, x1, z1, step) + tol)
    };
    let mesh = terrain_mesh(r, x0, z0, x1, z1, step, tolerance, error.max(leaf_error).max(0.3), mats, ortho);
    let content = if mesh.pos.is_empty() { None } else { Some(out.write(id, &Tile { layers: vec![Layer::Mesh(mesh.to_layer("terrain"))], engineering: None })?) };
    let mut bounds = Bounds::EMPTY;
    for z in z0..=z1 {
        for x in x0..=x1 {
            bounds.add([r.x0 + (x as f64 + 0.5) * r.cell, r.ground[z * r.w + x] as f64, r.z0 + (z as f64 + 0.5) * r.cell]);
        }
    }
    let error = match ortho {
        Some(o) if size > tile && o.near.as_ref().is_some_and(|n| n.covers(bounds.min[0], bounds.min[2], bounds.max[0], bounds.max[2])) => error.max(BLUR * size as f64 * r.cell / texture_side(o) as f64),
        _ => error,
    };
    let mut children = vec![];
    if size > tile {
        // halve on TERRAIN_TILE boundaries (an axis already within one tile stays whole)
        let mid = |lo: usize, hi: usize| {
            let tiles = (hi - lo).div_ceil(tile);
            (tiles > 1).then(|| lo + tiles.div_ceil(2) * tile)
        };
        let xs: Vec<(usize, usize)> = match mid(x0, x1) { Some(m) => vec![(x0, m), (m, x1)], None => vec![(x0, x1)] };
        let zs: Vec<(usize, usize)> = match mid(z0, z1) { Some(m) => vec![(z0, m), (m, z1)], None => vec![(z0, z1)] };
        let quads: Vec<(usize, (usize, usize), (usize, usize))> = zs.iter().flat_map(|&zr| xs.iter().map(move |&xr| (xr, zr))).enumerate().map(|(q, (xr, zr))| (q, xr, zr)).collect();
        children = quads.into_par_iter().map(|(q, (ax, bx), (az, bz))| terrain_node(r, ax, az, bx, bz, leaf_error, mats, ortho, &format!("{id}{q}"), out)).collect::<Result<Vec<_>>>()?;
    }
    Ok(TileNode { bounds, error, refine: Refine::Replace, content, children })
}

/// Largest vertical gap between the raster and its bilinear resampling every `step` cells.
fn sampling_error(r: &Raster, x0: usize, z0: usize, x1: usize, z1: usize, step: usize) -> f64 {
    let g = |x: usize, z: usize| r.ground[z * r.w + x] as f64;
    let knot = |v: usize, lo: usize, hi: usize| -> (usize, usize, f64) {
        let a = (lo + (v - lo) / step * step).min(hi);
        let b = (a + step).min(hi);
        (a, b, if b > a { (v - a) as f64 / (b - a) as f64 } else { 0.0 })
    };
    (z0..=z1)
        .into_par_iter()
        .map(|z| {
            let (za, zb, v) = knot(z, z0, z1);
            let mut m = 0f64;
            for x in x0..=x1 {
                let (xa, xb, u) = knot(x, x0, x1);
                let s = (g(xa, za) * (1.0 - u) + g(xb, za) * u) * (1.0 - v) + (g(xa, zb) * (1.0 - u) + g(xb, zb) * u) * v;
                if r.is_known(x, z) {
                    m = m.max((s - g(x, z)).abs());
                }
            }
            m
        })
        .reduce(|| 0.0, f64::max)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Synthetic survey: flat ground with a 10 m tall 20 x 20 m building.
    pub fn synthetic() -> Cloud {
        let mut c = Cloud::default();
        for z in 0..200 {
            for x in 0..200 {
                let (px, pz) = (x as f32 * 0.5, z as f32 * 0.5);
                let inside = (40.0..60.0).contains(&px) && (40.0..60.0).contains(&pz);
                c.pos.push([px, if inside { 10.0 } else { 0.1 * (px * 0.1).sin() }, pz]);
                c.class.push(if inside { 6 } else { 2 });
                c.intensity.push((x * z) as u16);
            }
        }
        c
    }

    #[test]
    fn morton_orders_by_space() {
        assert!(morton3([0, 0, 0]) < morton3([1, 0, 0]));
        assert!(morton3([1, 1, 1]) < morton3([2, 0, 0]));
    }

    #[test]
    fn raster_fills_ground_under_the_building() {
        let r = rasterize(&synthetic(), 1.0);
        let k = 50 * r.w + 50;
        assert!(r.ground[k].abs() < 1.0, "ground under building {}", r.ground[k]);
    }

    /// Height of the mesh surface above (x, z), by barycentric lookup in the XZ plane.
    fn height_at(m: &MeshData, x: f64, z: f64) -> Option<f64> {
        for t in m.groups.iter().flat_map(|g| g.1.chunks_exact(3)) {
            let [a, b, c] = [m.pos[t[0] as usize], m.pos[t[1] as usize], m.pos[t[2] as usize]];
            let d = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
            if d.abs() < 1e-12 {
                continue;
            }
            let l1 = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / d;
            let l2 = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / d;
            let l3 = 1.0 - l1 - l2;
            if l1 >= -1e-9 && l2 >= -1e-9 && l3 >= -1e-9 {
                return Some(l1 * a[1] + l2 * b[1] + l3 * c[1]);
            }
        }
        None
    }

    #[test]
    fn adaptive_terrain_drops_flat_triangles_and_keeps_the_border() {
        let r = rasterize(&synthetic(), 1.0);
        let (w, h) = (r.w - 1, r.h - 1);
        let full = terrain_mesh(&r, 0, 0, w, h, 1, 0.0, 0.0, &[Material::default()], None);
        let tin = terrain_mesh(&r, 0, 0, w, h, 1, 0.1, 0.0, &[Material::default()], None);
        assert!(tin.triangles() * 4 < full.triangles(), "{} vs {}", tin.triangles(), full.triangles());
        // border vertices are locked: every grid point on the edge survives, so tiles meet
        let on_edge = |m: &MeshData| m.pos.iter().filter(|p| p[0] == r.x0 + 0.5 * r.cell || p[2] == r.z0 + 0.5 * r.cell).count();
        assert_eq!(on_edge(&tin), on_edge(&full));
        // the TIN stays within tolerance of the ground raster at every grid point
        for z in (0..h).step_by(7) {
            for x in (0..w).step_by(7) {
                let (px, pz) = (r.x0 + x as f64 + 0.5, r.z0 + z as f64 + 0.5);
                let y = height_at(&tin, px, pz).expect("point covered by the TIN");
                assert!((y - r.ground_at(px, pz)).abs() < 0.3, "at {px},{pz}: {y} vs {}", r.ground_at(px, pz));
            }
        }
    }

    /// Whole pipeline on a real LAZ file: write -> read (las crate) -> tiles -> decode.
    #[test]
    fn converts_a_laz_file_end_to_end() {
        let dir = std::env::temp_dir().join(format!("mpt-lidar-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("scan.laz");
        {
            let mut b = las::Builder::from((1, 4));
            b.point_format = las::point::Format::new(3).unwrap();
            b.point_format.is_compressed = true;
            b.transforms = las::Vector {
                x: las::Transform { scale: 0.001, offset: 670000.0 },
                y: las::Transform { scale: 0.001, offset: 2747000.0 },
                z: las::Transform { scale: 0.001, offset: 0.0 },
            };
            let mut w = las::Writer::from_path(&file, b.into_header().unwrap()).unwrap();
            for (i, p) in synthetic().pos.iter().enumerate() {
                let building = p[1] > 5.0;
                w.write_point(las::Point {
                    x: 670000.0 + p[0] as f64,
                    y: 2747000.0 - p[2] as f64,
                    z: 612.0 + p[1] as f64,
                    intensity: (i % 4000) as u16,
                    classification: las::point::Classification::new(if building { 6 } else { 2 }).unwrap(),
                    color: Some(las::Color::new(40000, 30000, 20000)),
                    gps_time: Some(i as f64),
                    ..Default::default()
                })
                .unwrap();
            }
            w.close().unwrap();
        }
        let opts = LidarOptions {
            inputs: vec![file],
            epsg: Some(32638),
            origin_latlon: None,
            max_points: 1000,
            points: true,
            mesh_cell: Some(1.0),
            buildings: true,
            terrain_error: Some(0.15),
            mobile: false,
            textured: true,
            imagery: vec![],
            city: None,
            roofs: vec![],
            photos: None,
            trees: true,
            texture_px: 1024,
            name: "t".into(),
        };
        let ts = run(&opts, Output::new(&dir.join("out"), 3).unwrap()).unwrap();
        let n = synthetic().pos.len() as u64;
        assert_eq!(ts.kind, "lidar");
        assert!(ts.stats.points >= n, "every point is in some tile ({} of {n})", ts.stats.points);
        assert!(ts.stats.triangles > 0, "terrain / building meshes");
        let origin = ts.crs.origin.unwrap();
        assert!((origin.lat - 24.83).abs() < 0.05 && (origin.lon - 46.7).abs() < 0.1, "{origin:?}");
        assert_eq!(ts.crs.projected.as_ref().unwrap().epsg, 32638);
        // every tile on disk decodes, with colour and classes kept
        let mut tiles = 0;
        ts.root.walk(&mut |node| {
            if let Some(c) = &node.content {
                let t = mpt_format::decode::decode_tile(&std::fs::read(dir.join("out").join(c)).unwrap()).unwrap();
                for l in &t.layers {
                    if let Layer::Points(p) = l {
                        assert!(p.classification.is_some() && p.colors.is_some() && p.intensity.is_some());
                        assert_eq!(p.colors.as_ref().unwrap()[0], [156, 117, 78]);
                    }
                }
                tiles += 1;
            }
        });
        assert_eq!(tiles, ts.stats.tiles);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Test loading the real Waikato LiDAR data files
    #[test]
    fn test_load_waikato_lidar_data() {
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data-test-LiDAR/extracted");
        
        let laz_files = [
            "CL2_BC31_2024_1000_1943.copc.laz",
            "CL2_BC31_2024_1000_1944.copc.laz",
            "CL2_BC31_2024_1000_1945.copc.laz",
            "CL2_BC31_2024_1000_2042.copc.laz",
            "CL2_BC31_2024_1000_2043.copc.laz",
            "CL2_BC31_2024_1000_2044.copc.laz",
        ];
        
        for filename in &laz_files {
            let laz_file = data_dir.join(filename);
            
            if !laz_file.exists() {
                eprintln!("LAZ file not found: {:?}, skipping", laz_file);
                continue;
            }
            
            // Load with small point limit for quick testing
            let opts = LidarOptions {
                inputs: vec![laz_file.clone()],
                epsg: None, // Will be read from file
                origin_latlon: None,
                max_points: 10_000,
                points: true,
                mesh_cell: Some(0.0), // No meshes for quick test
                buildings: false,
                terrain_error: Some(0.0),
            mobile: false,
                textured: false,
                imagery: vec![],
            city: None,
            roofs: vec![],
            photos: None,
                trees: false,
                texture_px: 1024,
                name: "test".into(),
            };
            
            let loaded = load(&[laz_file], None).unwrap();
            
            println!("Loaded {}: {} points, classes: {:?}", 
                filename, 
                loaded.cloud.pos.len(),
                {
                    let mut classes = std::collections::HashMap::new();
                    for &c in &loaded.cloud.class {
                        *classes.entry(c).or_insert(0) += 1;
                    }
                    classes
                }
            );
            
            assert!(!loaded.cloud.pos.is_empty(), "Should load points from {}", filename);
            assert!(!loaded.cloud.class.is_empty(), "Should load classes from {}", filename);
            
            // Verify coordinate system info
            println!("  Origin: {:?}, EPSG: {:?}", loaded.origin, loaded.epsg);
        }
    }

    /// Full scene generation test: terrain + buildings + point cloud
    #[test]
    fn test_full_scene_generation() {
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data-test-LiDAR/extracted");
        
        // Use a single tile for full scene test
        let laz_file = data_dir.join("CL2_BC31_2024_1000_1943.copc.laz");
        
        if !laz_file.exists() {
            eprintln!("LAZ file not found: {:?}, skipping test", laz_file);
            return;
        }
        
        let dir = std::env::temp_dir().join(format!("mpt-full-scene-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        
        let opts = LidarOptions {
            inputs: vec![laz_file.clone()],
            epsg: None, // Will be read from file (NZTM2000)
            origin_latlon: None,
            max_points: 500_000, // Larger limit for full scene
            points: true,
            mesh_cell: Some(1.0), // 1m terrain mesh
            buildings: true,
            terrain_error: Some(0.15),
            mobile: false,
            textured: true,
            imagery: vec![],
            city: None,
            roofs: vec![],
            photos: None,
            trees: false,
            texture_px: 1024,
            name: "waikato-scene".into(),
        };
        
        let out_dir = dir.join("out");
        let ts = run(&opts, Output::new(&out_dir, 3).unwrap()).unwrap();
        
        println!("Scene generated:");
        println!("  Kind: {}", ts.kind);
        println!("  Points: {}", ts.stats.points);
        println!("  Triangles: {}", ts.stats.triangles);
        println!("  Tiles: {}", ts.stats.tiles);
        
        // Verify output files exist
        let tileset_path = out_dir.join("tileset.json");
        assert!(tileset_path.exists(), "tileset.json should exist");
        
        // Read and verify tileset
        let tileset_json = std::fs::read_to_string(&tileset_path).unwrap();
        let tileset: serde_json::Value = serde_json::from_str(&tileset_json).unwrap();
        
        println!("Tileset root geometricError: {}", tileset["geometricError"]);
        println!("Tileset root boundingVolume: {}", tileset["root"]["boundingVolume"]);
        
        // Count layers
        let mut total_layers = 0;
        let mut point_layers = 0;
        let mut triangle_layers = 0;
        
        fn count_layers(node: &serde_json::Value, point_layers: &mut usize, triangle_layers: &mut usize, total_layers: &mut usize) {
            if let Some(content) = node.get("content") {
                if let Some(url) = content.as_str() {
                    *total_layers += 1;
                }
            }
            if let Some(children) = node.get("children") {
                if let Some(arr) = children.as_array() {
                    for child in arr {
                        count_layers(child, point_layers, triangle_layers, total_layers);
                    }
                }
            }
        }
        
        // We'd need to read individual tile contents to count point vs triangle layers
        // For now just verify the scene was generated
        
        assert!(ts.stats.points > 0, "Should have points");
        assert!(ts.stats.triangles > 0, "Should have triangles (terrain/buildings)");
        
        println!("Full scene generation test passed!");
    }
}
