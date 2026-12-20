//! `mpt tiles`: GeoJSON layers (WGS84) -> MapLibre Tiles (MLT) `z/x/y.mlt` plus a TileJSON
//! `metadata.json` with `encoding: "mlt"`.
//!
//! Streaming and chunking, built for LoD2 renderers that draw while tiles arrive:
//! - **Whole footprints**: a feature is written, unclipped and with a stable id, into every
//!   tile its box (plus a buffer) touches, so a roof is never cut at a tile edge; renderers
//!   de-duplicate by id.
//! - **Importance + Hilbert order**: inside a tile, features run by importance tier
//!   (footprint area x height, in factors of 4) and then along a Hilbert curve, so any prefix
//!   of a tile is spatially coherent and shows the big buildings first. The encoder's own sorts
//!   are off to keep that order.
//! - **Adaptive density**: below the max zoom a tile keeps at most `max_features` features and
//!   `max_vertices` vertices, most important first; the max zoom always has everything. Dense
//!   towns thin at low zoom, empty farmland costs nothing; `metadata.json` lists the thinned
//!   tiles so a renderer knows where to zoom in for detail.
//! - **Parallel streaming writes**: tiles are binned per zoom, encoded on all cores and written
//!   one by one; a tile's bytes live only while it is written.

use anyhow::{bail, Context, Result};
use mlt_core::encoder::{EncoderConfig, Network, Profile, Tessellation};
use mlt_core::geo_types::Coord;
use mlt_core::{GeometryType, LayerWriter, PropKind};
use rayon::prelude::*;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct TileOptions {
    pub minzoom: u8,
    pub maxzoom: u8,
    pub extent: u32,
    /// buffer around a tile, in tile units, for choosing which tiles a feature goes into
    pub buffer: u32,
    pub max_features: usize,
    pub max_vertices: usize,
    pub profile: Profile,
}

impl Default for TileOptions {
    fn default() -> Self {
        TileOptions { minzoom: 13, maxzoom: 16, extent: 8192, buffer: 64, max_features: 2000, max_vertices: 60_000, profile: Profile::Web(Network::Cellular4G) }
    }
}

/// A property value, typed for its column.
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    Bool(bool),
    Num(f64),
    Str(String),
}

/// One feature in Web Mercator unit coordinates (0..1, y down).
#[derive(Debug, Clone)]
pub struct Feature {
    pub id: u64,
    /// polygons -> rings -> points
    pub polygons: Vec<Vec<Vec<[f64; 2]>>>,
    pub props: Vec<Option<Prop>>,
    pub importance: f64,
    bbox: [f64; 4],
    centre: [f64; 2],
    vertices: usize,
}

/// A layer: its features and its property columns.
#[derive(Debug, Clone)]
pub struct Layer {
    pub name: String,
    pub columns: Vec<(String, PropKind)>,
    pub features: Vec<Feature>,
}

pub fn mercator(lon: f64, lat: f64) -> [f64; 2] {
    let lat = lat.clamp(-85.051_128_78, 85.051_128_78).to_radians();
    [(lon + 180.0) / 360.0, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0]
}

pub fn unmercator(p: [f64; 2]) -> [f64; 2] {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * p[1])).sinh().atan().to_degrees();
    [p[0] * 360.0 - 180.0, lat]
}

/// Metres per Mercator unit at the latitude of `y`.
fn metres_per_unit(y: f64) -> f64 {
    let lat = unmercator([0.0, y])[1].to_radians();
    40_075_016.686 * lat.cos()
}

fn ring_area(r: &[[f64; 2]]) -> f64 {
    let n = r.len();
    (0..n).map(|k| r[k][0] * r[(k + 1) % n][1] - r[(k + 1) % n][0] * r[k][1]).sum::<f64>() / 2.0
}

fn lonlat_ring(v: &Value) -> Vec<[f64; 2]> {
    let mut r: Vec<[f64; 2]> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some(mercator(p.get(0)?.as_f64()?, p.get(1)?.as_f64()?)))
        .collect();
    if r.len() > 1 && r.first() == r.last() {
        r.pop();
    }
    r
}

/// A GeoJSON FeatureCollection (WGS84) as a layer: Polygon and MultiPolygon features; property
/// columns typed from the values (numbers F32 when they all fit, else F64; strings; booleans).
pub fn layer_from_geojson(name: &str, fc: &Value) -> Result<Layer> {
    let feats = fc.get("features").and_then(Value::as_array).context("not a FeatureCollection")?;
    // column kinds, in first-seen order
    let mut order: Vec<String> = Vec::new();
    let mut kinds: HashMap<String, PropKind> = HashMap::new();
    for f in feats {
        for (k, v) in f.get("properties").and_then(Value::as_object).into_iter().flatten() {
            let kind = match v {
                Value::Bool(_) => PropKind::Bool,
                Value::Number(n) => {
                    let x = n.as_f64().unwrap_or(0.0);
                    if (x as f32) as f64 == x || (x.abs() < 1e6 && ((x as f32) as f64 - x).abs() < 1e-3) { PropKind::F32 } else { PropKind::F64 }
                }
                Value::String(_) => PropKind::Str,
                _ => continue,
            };
            match kinds.get(k) {
                None => {
                    order.push(k.clone());
                    kinds.insert(k.clone(), kind);
                }
                Some(&old) if old != kind => {
                    let merged = match (old, kind) {
                        (PropKind::F32, PropKind::F64) | (PropKind::F64, PropKind::F32) => PropKind::F64,
                        _ => PropKind::Str,
                    };
                    kinds.insert(k.clone(), merged);
                }
                _ => {}
            }
        }
    }
    let columns: Vec<(String, PropKind)> = order.iter().map(|k| (k.clone(), kinds[k])).collect();
    let mut features = Vec::with_capacity(feats.len());
    for (i, f) in feats.iter().enumerate() {
        let g = &f["geometry"];
        let polys: Vec<Vec<Vec<[f64; 2]>>> = match g["type"].as_str() {
            Some("Polygon") => vec![g["coordinates"].as_array().into_iter().flatten().map(lonlat_ring).collect()],
            Some("MultiPolygon") => g["coordinates"].as_array().into_iter().flatten().map(|p| p.as_array().into_iter().flatten().map(lonlat_ring).collect()).collect(),
            _ => continue,
        };
        let polygons: Vec<Vec<Vec<[f64; 2]>>> = polys.into_iter().map(|p: Vec<Vec<[f64; 2]>>| p.into_iter().filter(|r| r.len() >= 3).collect::<Vec<_>>()).filter(|p: &Vec<Vec<[f64; 2]>>| !p.is_empty()).collect();
        if polygons.is_empty() {
            continue;
        }
        let props_obj = f.get("properties").and_then(Value::as_object);
        let props: Vec<Option<Prop>> = columns
            .iter()
            .map(|(k, kind)| {
                let v = props_obj?.get(k)?;
                match (kind, v) {
                    (PropKind::Bool, Value::Bool(b)) => Some(Prop::Bool(*b)),
                    (PropKind::F32 | PropKind::F64, Value::Number(n)) => n.as_f64().map(Prop::Num),
                    (PropKind::Str, Value::String(s)) => Some(Prop::Str(s.clone())),
                    (PropKind::Str, Value::Null) | (_, Value::Null) => None,
                    (PropKind::Str, v) => Some(Prop::Str(v.to_string())),
                    _ => None,
                }
            })
            .collect();
        let id = f.get("id").and_then(Value::as_u64).or_else(|| props_obj.and_then(|p| p.get("id")).and_then(Value::as_u64)).unwrap_or(i as u64);
        let height = props_obj.and_then(|p| p.get("height").or(p.get("height_m"))).and_then(Value::as_f64).unwrap_or(3.0).max(3.0);
        let mut bbox = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut vertices = 0;
        for p in polygons.iter().flatten().flatten() {
            bbox = [bbox[0].min(p[0]), bbox[1].min(p[1]), bbox[2].max(p[0]), bbox[3].max(p[1])];
            vertices += 1;
        }
        let m = metres_per_unit((bbox[1] + bbox[3]) / 2.0);
        let area_m2: f64 = polygons.iter().map(|p| p.iter().map(|r| ring_area(r)).sum::<f64>().abs()).sum::<f64>() * m * m;
        features.push(Feature { id, polygons, props, importance: area_m2 * height, bbox, centre: [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0], vertices });
    }
    Ok(Layer { name: name.to_string(), columns, features })
}

/// Hilbert index of (x, y) on a 2^16 grid.
pub fn hilbert(mut x: u32, mut y: u32) -> u64 {
    let n: u32 = 1 << 16;
    let mut d: u64 = 0;
    let mut s = n / 2;
    while s > 0 {
        let rx = u32::from(x & s > 0);
        let ry = u32::from(y & s > 0);
        d += u64::from(s) * u64::from(s) * u64::from((3 * rx) ^ ry);
        // rotate the quadrant
        if ry == 0 {
            if rx == 1 {
                x = s.wrapping_mul(2).wrapping_sub(1).wrapping_sub(x) & (n - 1);
                y = s.wrapping_mul(2).wrapping_sub(1).wrapping_sub(y) & (n - 1);
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    d
}

/// Importance tier: factors of 4 of area x height, biggest first.
fn tier(importance: f64) -> i32 {
    -(importance.max(1.0).log(4.0).floor() as i32)
}

/// The features of one tile, in stream order (importance tier, then Hilbert), and whether the
/// budget dropped any.
pub fn tile_order(layer: &Layer, members: &[u32], z: u8, x: u32, y: u32, budget: Option<(usize, usize)>) -> (Vec<u32>, bool) {
    let scale = f64::from(1u32 << z);
    let key = |i: u32| {
        let f = &layer.features[i as usize];
        let (u, v) = ((f.centre[0] * scale - f64::from(x)).clamp(0.0, 1.0), (f.centre[1] * scale - f64::from(y)).clamp(0.0, 1.0));
        (tier(f.importance), hilbert((u * 65535.0) as u32, (v * 65535.0) as u32), f.id)
    };
    let mut order: Vec<(i32, u64, u64, u32)> = members.iter().map(|&i| {
        let (t, h, id) = key(i);
        (t, h, id, i)
    }).collect();
    order.sort_unstable();
    let mut out = Vec::with_capacity(order.len());
    let mut thinned = false;
    match budget {
        None => out.extend(order.iter().map(|o| o.3)),
        Some((max_f, max_v)) => {
            // most important first: within the budget, keep whole tiers in Hilbert order
            let mut by_importance: Vec<u32> = members.to_vec();
            by_importance.sort_unstable_by(|&a, &b| layer.features[b as usize].importance.total_cmp(&layer.features[a as usize].importance));
            let mut keep = vec![false; layer.features.len().min(usize::MAX)];
            let mut verts = 0;
            for (n, &i) in by_importance.iter().enumerate() {
                let v = layer.features[i as usize].vertices;
                if n >= max_f || verts + v > max_v {
                    thinned = true;
                    break;
                }
                verts += v;
                keep[i as usize] = true;
            }
            out.extend(order.iter().filter(|o| keep[o.3 as usize]).map(|o| o.3));
        }
    }
    (out, thinned)
}

/// Encode features of `layer` (in the given order) as one MLT layer of tile z/x/y.
pub fn encode_tile(layer: &Layer, order: &[u32], z: u8, x: u32, y: u32, o: &TileOptions) -> Result<Vec<u8>> {
    let mut w = LayerWriter::new(&layer.name, o.extent).map_err(|e| anyhow::anyhow!("{e}"))?;
    let keys: Vec<_> = layer.columns.iter().map(|(n, k)| w.add_property(n, *k)).collect::<Result<_, _>>().map_err(|e| anyhow::anyhow!("{e}"))?;
    let scale = f64::from(1u32 << z);
    let ext = f64::from(o.extent);
    let q = |p: [f64; 2]| Coord { x: ((p[0] * scale - f64::from(x)) * ext).round() as i32, y: ((p[1] * scale - f64::from(y)) * ext).round() as i32 };
    for &i in order {
        let f = &layer.features[i as usize];
        // quantise; drop repeated points and rings that collapse
        let polys: Vec<Vec<Vec<Coord<i32>>>> = f
            .polygons
            .iter()
            .map(|p| {
                p.iter()
                    .map(|r| {
                        let mut c: Vec<Coord<i32>> = r.iter().map(|&p| q(p)).collect();
                        c.dedup();
                        while c.len() > 1 && c.first() == c.last() {
                            c.pop();
                        }
                        c
                    })
                    .filter(|r| r.len() >= 3)
                    .collect::<Vec<_>>()
            })
            .filter(|p: &Vec<Vec<Coord<i32>>>| !p.is_empty())
            .collect();
        if polys.is_empty() {
            continue;
        }
        let gt = if polys.len() == 1 { GeometryType::Polygon } else { GeometryType::MultiPolygon };
        let mut fw = w.feature(gt);
        fw.id(Some(f.id));
        for p in &polys {
            // MVT/MLT winding: exterior clockwise in tile space (y down) = positive shoelace
            let fix = |r: &Vec<Coord<i32>>, outer: bool| -> Vec<Coord<i32>> {
                let a: i64 = (0..r.len()).map(|k| i64::from(r[k].x) * i64::from(r[(k + 1) % r.len()].y) - i64::from(r[(k + 1) % r.len()].x) * i64::from(r[k].y)).sum();
                let mut r = r.clone();
                if (a > 0) != outer {
                    r.reverse();
                }
                r
            };
            fw.exterior_ring(fix(&p[0], true)).map_err(|e| anyhow::anyhow!("{e}"))?;
            for h in &p[1..] {
                fw.hole(fix(h, false)).map_err(|e| anyhow::anyhow!("{e}"))?;
            }
        }
        for ((k, v), (_, kind)) in keys.iter().zip(&f.props).zip(&layer.columns) {
            let r = match (v, kind) {
                (Some(Prop::Bool(b)), _) => fw.property(*k, *b),
                (Some(Prop::Num(n)), PropKind::F32) => fw.property(*k, *n as f32),
                (Some(Prop::Num(n)), _) => fw.property(*k, *n),
                (Some(Prop::Str(s)), _) => fw.property(*k, s.as_str()),
                (None, _) => continue,
            };
            r.map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        fw.finish().map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    // keep our stream order: no encoder sorts; outlines only (renderers triangulate)
    let cfg = EncoderConfig::from_profile(o.profile)
        .with_tessellation(Tessellation::Off)
        .with_spatial_hilbert_sort(false)
        .with_spatial_morton_sort(false)
        .with_id_sort(false)
        .with_vertex_sort(false);
    w.encode(cfg).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Tiles a feature goes into at zoom z (its box plus the buffer).
fn tiles_of(f: &Feature, z: u8, o: &TileOptions) -> impl Iterator<Item = (u32, u32)> {
    let scale = f64::from(1u32 << z);
    let b = f64::from(o.buffer) / f64::from(o.extent);
    let max = (1u32 << z) - 1;
    let c = |v: f64| ((v * scale).floor().max(0.0) as u32).min(max);
    let (x0, x1) = (c(f.bbox[0] - b / scale), c(f.bbox[2] + b / scale));
    let (y0, y1) = (c(f.bbox[1] - b / scale), c(f.bbox[3] + b / scale));
    (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
}

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct ZoomStats {
    pub zoom: u8,
    pub tiles: usize,
    pub features: usize,
    pub bytes: u64,
    pub max_tile_bytes: u64,
    pub thinned: Vec<[u32; 2]>,
}

/// Tile `layers` into `out/{z}/{x}/{y}.mlt` (one MLT tile holds every layer that has features
/// there) and write `out/metadata.json`.
pub fn write_tiles(layers: &[Layer], out: &Path, o: &TileOptions) -> Result<Vec<ZoomStats>> {
    if o.minzoom > o.maxzoom || o.maxzoom > 22 {
        bail!("bad zoom range {}..{}", o.minzoom, o.maxzoom);
    }
    std::fs::create_dir_all(out)?;
    let mut stats = Vec::new();
    let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for f in layers.iter().flat_map(|l| &l.features) {
        bounds = [bounds[0].min(f.bbox[0]), bounds[1].min(f.bbox[1]), bounds[2].max(f.bbox[2]), bounds[3].max(f.bbox[3])];
    }
    for z in o.minzoom..=o.maxzoom {
        // bin: tile -> per layer member list
        let mut bins: BTreeMap<(u32, u32), Vec<Vec<u32>>> = BTreeMap::new();
        for (li, l) in layers.iter().enumerate() {
            for (i, f) in l.features.iter().enumerate() {
                for t in tiles_of(f, z, o) {
                    bins.entry(t).or_insert_with(|| vec![Vec::new(); layers.len()])[li].push(i as u32);
                }
            }
        }
        let budget = (z < o.maxzoom).then_some((o.max_features, o.max_vertices));
        let results: Vec<Result<(u32, u32, usize, u64, bool)>> = bins
            .par_iter()
            .map(|(&(x, y), members)| {
                let mut bytes = Vec::new();
                let (mut count, mut thinned) = (0, false);
                for (l, m) in layers.iter().zip(members) {
                    if m.is_empty() {
                        continue;
                    }
                    let (order, t) = tile_order(l, m, z, x, y, budget);
                    thinned |= t;
                    count += order.len();
                    // MLT tiles are layers back to back
                    bytes.extend(encode_tile(l, &order, z, x, y, o)?);
                }
                let dir = out.join(z.to_string()).join(x.to_string());
                std::fs::create_dir_all(&dir)?;
                std::fs::write(dir.join(format!("{y}.mlt")), &bytes)?;
                Ok((x, y, count, bytes.len() as u64, thinned))
            })
            .collect();
        let mut zs = ZoomStats { zoom: z, ..Default::default() };
        for r in results {
            let (x, y, n, b, t) = r?;
            zs.tiles += 1;
            zs.features += n;
            zs.bytes += b;
            zs.max_tile_bytes = zs.max_tile_bytes.max(b);
            if t {
                zs.thinned.push([x, y]);
            }
        }
        stats.push(zs);
    }
    let (sw, ne) = (unmercator([bounds[0], bounds[3]]), unmercator([bounds[2], bounds[1]]));
    let fields = |l: &Layer| -> Map<String, Value> {
        l.columns
            .iter()
            .map(|(n, k)| (n.clone(), json!(match k { PropKind::Str => "String", PropKind::Bool => "Boolean", _ => "Number" })))
            .collect()
    };
    let meta = json!({
        "tilejson": "3.0.0",
        "name": layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(","),
        "format": "mlt",
        "encoding": "mlt",
        "scheme": "xyz",
        "tiles": ["{z}/{x}/{y}.mlt"],
        "minzoom": o.minzoom,
        "maxzoom": o.maxzoom,
        "bounds": [sw[0], sw[1], ne[0], ne[1]],
        "center": [(sw[0] + ne[0]) / 2.0, (sw[1] + ne[1]) / 2.0, o.maxzoom],
        "vector_layers": layers.iter().map(|l| json!({ "id": l.name, "fields": fields(l), "minzoom": o.minzoom, "maxzoom": o.maxzoom })).collect::<Vec<_>>(),
        "mpt": {
            "extent": o.extent,
            "order": "importance-tier, hilbert",
            "whole_features": true,
            "max_features": o.max_features,
            "max_vertices": o.max_vertices,
            "zooms": stats,
        },
    });
    std::fs::write(out.join("metadata.json"), serde_json::to_vec_pretty(&meta)?)?;
    Ok(stats)
}

/// `mpt tiles`: each input GeoJSON becomes a layer named after its file stem.
/// Draw buildings by their parts: the parts replace the features with their id.
pub fn merge_parts(buildings: &mut Value, parts: &Value) -> Result<usize> {
    let parts = parts["features"].as_array().context("parts: not a FeatureCollection")?;
    let ids: std::collections::HashSet<String> = parts.iter().map(|p| p["properties"]["id"].to_string()).collect();
    let features = buildings["features"].as_array_mut().context("not a FeatureCollection")?;
    let all = features.len();
    features.retain(|f| !ids.contains(&f["properties"]["id"].to_string()));
    let replaced = all - features.len();
    features.extend(parts.iter().cloned());
    Ok(replaced)
}

/// `parts` go into the first input.
pub fn run(inputs: &[PathBuf], parts: Option<&Path>, out: &Path, o: &TileOptions) -> Result<()> {
    let t0 = std::time::Instant::now();
    let mut layers = Vec::new();
    for (i, p) in inputs.iter().enumerate() {
        let mut fc: Value = serde_json::from_slice(&std::fs::read(p).with_context(|| format!("reading {}", p.display()))?)?;
        let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("layer");
        if let Some(q) = parts.filter(|_| i == 0) {
            let n = merge_parts(&mut fc, &serde_json::from_slice(&std::fs::read(q).with_context(|| format!("reading {}", q.display()))?)?)?;
            eprintln!("tiles: {n} buildings drawn by the parts in {}", q.display());
        }
        let l = layer_from_geojson(name, &fc)?;
        eprintln!("tiles: {} features, {} columns from {}", l.features.len(), l.columns.len(), p.display());
        layers.push(l);
    }
    let stats = write_tiles(&layers, out, o)?;
    for s in &stats {
        eprintln!("tiles: z{} {} tiles, {} features, {:.1} KB (largest {:.1} KB){}", s.zoom, s.tiles, s.features, s.bytes as f64 / 1024.0, s.max_tile_bytes as f64 / 1024.0, if s.thinned.is_empty() { String::new() } else { format!(", {} thinned", s.thinned.len()) });
    }
    eprintln!("tiles: done in {:.2}s -> {}", t0.elapsed().as_secs_f64(), out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mlt_core::{Decoder, LendingIterator as _, ParsedLayer, Parser, PropValueRef};

    fn square(lon: f64, lat: f64, d: f64) -> Value {
        json!([[[lon, lat], [lon + d, lat], [lon + d, lat + d], [lon, lat + d], [lon, lat]]])
    }

    fn sample() -> Value {
        let mut feats = Vec::new();
        for i in 0..40 {
            let (lon, lat) = (174.70 + (i % 8) as f64 * 0.0004, -37.39 + (i / 8) as f64 * 0.0004);
            let d = 0.0001 * (1.0 + (i % 5) as f64);
            let shape = ["gabled", "hipped", "flat"][i % 3];
            feats.push(json!({ "type": "Feature", "id": i, "geometry": { "type": "Polygon", "coordinates": square(lon, lat, d) },
                "properties": { "height": 4.0 + i as f64 * 0.5, "roof:shape": shape, "roof:direction": if i % 3 == 2 { Value::Null } else { json!(i as f64 * 7.5) }, "source": "lidar" } }));
        }
        json!({ "type": "FeatureCollection", "features": feats })
    }

    #[test]
    fn parts_replace_their_building() {
        let mut fc = json!({ "features": [{ "properties": { "id": 1 } }, { "properties": { "id": 2 } }] });
        let parts = json!({ "features": [{ "properties": { "id": 2, "part": 0 } }, { "properties": { "id": 2, "part": 1 } }] });
        assert_eq!(merge_parts(&mut fc, &parts).unwrap(), 1);
        let left: Vec<String> = fc["features"].as_array().unwrap().iter().map(|f| f["properties"].to_string()).collect();
        assert_eq!(left, [r#"{"id":1}"#, r#"{"id":2,"part":0}"#, r#"{"id":2,"part":1}"#]);
    }

    #[test]
    fn hilbert_is_a_bijection_on_a_small_grid() {
        let mut seen = std::collections::HashSet::new();
        for x in 0..64u32 {
            for y in 0..64u32 {
                // scale the 64 grid onto the top bits of the 2^16 grid
                assert!(seen.insert(hilbert(x << 10, y << 10)));
            }
        }
        // neighbours along the curve are neighbours on the grid
        let mut pts: Vec<(u64, u32, u32)> = (0..16u32).flat_map(|x| (0..16u32).map(move |y| (hilbert(x << 12, y << 12), x, y))).collect();
        pts.sort();
        for w in pts.windows(2) {
            let d = (w[0].1 as i32 - w[1].1 as i32).abs() + (w[0].2 as i32 - w[1].2 as i32).abs();
            assert_eq!(d, 1, "{:?}", w);
        }
    }

    #[test]
    fn mlt_round_trip_keeps_order_geometry_and_properties() {
        let layer = layer_from_geojson("buildings", &sample()).unwrap();
        assert_eq!(layer.features.len(), 40);
        let o = TileOptions::default();
        let z = 16;
        let c = layer.features[0].centre;
        let (x, y) = ((c[0] * 65536.0) as u32, (c[1] * 65536.0) as u32);
        let members: Vec<u32> = (0..layer.features.len() as u32).collect();
        let (order, thinned) = tile_order(&layer, &members, z, x, y, None);
        assert!(!thinned);
        // importance tiers never increase along the stream
        let tiers: Vec<i32> = order.iter().map(|&i| tier(layer.features[i as usize].importance)).collect();
        assert!(tiers.windows(2).all(|w| w[0] <= w[1]), "{tiers:?}");
        let bytes = encode_tile(&layer, &order, z, x, y, &o).unwrap();
        let mut dec = Decoder::default();
        let mut layers = Parser::default().parse_layers(&bytes).unwrap();
        let ParsedLayer::Tag01(got) = layers.remove(0).decode_all(&mut dec).unwrap() else { panic!("v1 layer") };
        assert_eq!(got.name(), "buildings");
        let col = |n: &str| layer.columns.iter().position(|c| c.0 == n).unwrap();
        let (ch, cd) = (col("height"), col("roof:direction"));
        let mut it = got.iter_features();
        let mut k = 0;
        while let Some(f) = it.next() {
            let f = f.unwrap();
            let want = &layer.features[order[k] as usize];
            assert_eq!(f.id(), Some(want.id));
            let mlt_core::geo_types::Geometry::Polygon(p) = f.geometry() else { panic!("polygon") };
            assert_eq!(p.exterior().0.len() - 1, 4);
            let h = match f.get_property("height") {
                Some(PropValueRef::F32(v)) => v as f64,
                other => panic!("height {other:?}"),
            };
            let Some(Prop::Num(wh)) = &want.props[ch] else { panic!() };
            assert!((h - wh).abs() < 1e-4);
            match (&want.props[cd], f.get_property("roof:direction")) {
                (None, None) => {}
                (Some(Prop::Num(d)), Some(PropValueRef::F32(v))) => assert!((v as f64 - d).abs() < 1e-3),
                other => panic!("direction {other:?}"),
            }
            assert!(matches!(f.get_property("roof:shape"), Some(PropValueRef::Str(_))));
            k += 1;
        }
        assert_eq!(k, order.len());
    }

    #[test]
    fn budget_keeps_the_most_important_and_pyramid_is_written() {
        let layer = layer_from_geojson("buildings", &sample()).unwrap();
        let members: Vec<u32> = (0..40).collect();
        let (order, thinned) = tile_order(&layer, &members, 14, 0, 0, Some((10, 1000)));
        assert!(thinned);
        assert_eq!(order.len(), 10);
        let min_kept = order.iter().map(|&i| layer.features[i as usize].importance).fold(f64::MAX, f64::min);
        let max_dropped = members.iter().filter(|i| !order.contains(i)).map(|&i| layer.features[i as usize].importance).fold(0.0, f64::max);
        assert!(min_kept >= max_dropped);

        let dir = std::env::temp_dir().join(format!("mpt-tiles-test-{}", std::process::id()));
        let o = TileOptions { max_features: 10, ..Default::default() };
        let stats = write_tiles(&[layer], &dir, &o).unwrap();
        assert_eq!(stats.len(), 4);
        assert!(stats.iter().take(3).any(|s| !s.thinned.is_empty()));
        // every feature is at the max zoom
        let mut ids = std::collections::HashSet::new();
        for e in walk(&dir.join("16")) {
            let bytes = std::fs::read(&e).unwrap();
            let mut dec = Decoder::default();
            for l in Parser::default().parse_layers(&bytes).unwrap() {
                let ParsedLayer::Tag01(got) = l.decode_all(&mut dec).unwrap() else { panic!() };
                let mut it = got.iter_features();
                while let Some(f) = it.next() {
                    ids.insert(f.unwrap().id().unwrap());
                }
            }
        }
        assert_eq!(ids.len(), 40);
        let meta: Value = serde_json::from_slice(&std::fs::read(dir.join("metadata.json")).unwrap()).unwrap();
        assert_eq!(meta["encoding"], "mlt");
        assert_eq!(meta["vector_layers"][0]["fields"]["roof:shape"], "String");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn walk(d: &Path) -> Vec<PathBuf> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                v.extend(walk(&p));
            } else {
                v.push(p);
            }
        }
        v
    }
}
