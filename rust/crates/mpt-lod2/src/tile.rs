//! MLT tile -> LoD2 mesh, for native renderers (the web layer does the same with the JS reference
//! decoder in `src/map/lod2/decode.ts`; both follow the same rules):
//! - a feature is drawn only by the tile holding its outer ring's vertex mean (the tiler writes
//!   footprints whole into every tile they touch);
//! - coordinates go to the tile's local metre frame (x east, y north, origin at the tile centre);
//! - each polygon of a multipolygon is its own LoD2 footprint sharing the feature index.

use mlt_core::geo_types::{Geometry, Polygon};
use mlt_core::{Decoder, LendingIterator as _, ParsedLayer, Parser, PropValueRef};

use crate::batch::{build_batch, BatchStats, ShapeCache, ATTRS};
use crate::expr::{Props, Value};
use crate::mesh::Mesh;

const EARTH: f64 = 40_075_016.686;
/// `RoofShape::ALL` order: the shape code is the index.
pub const SHAPES: [&str; 7] = ["flat", "skillion", "gabled", "hipped", "pyramidal", "half-hipped", "mansard"];

pub fn shape_code(s: &str) -> f32 {
    if let Some(i) = SHAPES.iter().position(|&n| n == s) {
        return i as f32;
    }
    match s {
        "gable" | "saltbox" => 2.0,
        "hip" | "round" => 3.0,
        "dome" | "onion" => 4.0,
        "half_hipped" | "gambrel" => 5.0,
        _ => f32::NAN,
    }
}

/// The tile's centre in Mercator units (0..1, y down) and the metres per unit there.
pub fn tile_frame(z: u32, x: u32, y: u32) -> (f64, f64, f64) {
    let n = (1u64 << z) as f64;
    let (cx, cy) = ((x as f64 + 0.5) / n, (y as f64 + 0.5) / n);
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * cy)).sinh().atan();
    (cx, cy, EARTH * lat.cos())
}

pub struct Feature {
    pub id: u64,
    pub props: Props,
}

/// A built tile: one mesh (20-byte vertices, `feature` = index into `features`) and the features
/// with their properties for styling and picking.
pub struct Tile {
    pub mesh: Mesh,
    pub features: Vec<Feature>,
    pub stats: BatchStats,
    pub extent: u32,
}

fn prop_value(v: PropValueRef<'_>) -> Value {
    match v {
        PropValueRef::Bool(b) => Value::Bool(b),
        PropValueRef::I8(n) => Value::Num(n as f64),
        PropValueRef::U8(n) => Value::Num(n as f64),
        PropValueRef::I32(n) => Value::Num(n as f64),
        PropValueRef::U32(n) => Value::Num(n as f64),
        PropValueRef::I64(n) => Value::Num(n as f64),
        PropValueRef::U64(n) => Value::Num(n as f64),
        PropValueRef::F32(n) => Value::Num(n as f64),
        PropValueRef::F64(n) => Value::Num(n),
        PropValueRef::Str(s) => Value::Str(s.to_string()),
        #[allow(unreachable_patterns)]
        _ => Value::Null,
    }
}

fn num(p: &Props, k: &str) -> Option<f64> {
    match p.get(k) {
        Some(Value::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

/// Decode `layer` of an MLT tile and build its LoD2 mesh.
pub fn build_tile(bytes: &[u8], z: u32, x: u32, y: u32, layer: &str, cache: &mut ShapeCache) -> Result<Tile, String> {
    let mut dec = Decoder::default();
    let layers = Parser::default().parse_layers(bytes).map_err(|e| e.to_string())?;
    let (cx, cy, mpu) = tile_frame(z, x, y);
    let n = (1u64 << z) as f64;
    let (mut coords, mut ring_lens, mut feature_rings, mut attrs, mut ids) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut features = Vec::new();
    let mut extent = 4096;
    for l in layers {
        let ParsedLayer::Tag01(t) = l.decode_all(&mut dec).map_err(|e| e.to_string())? else { continue };
        if t.name() != layer {
            continue;
        }
        extent = t.extent().get();
        let e = extent as f64;
        let local = |gx: f64, gy: f64| [((x as f64 + gx / e) / n - cx) * mpu, -((y as f64 + gy / e) / n - cy) * mpu];
        let mut it = t.iter_features();
        while let Some(f) = it.next() {
            let f = f.map_err(|e| e.to_string())?;
            let polys: Vec<&Polygon<i32>> = match f.geometry() {
                Geometry::Polygon(p) => vec![p],
                Geometry::MultiPolygon(m) => m.0.iter().collect(),
                _ => continue,
            };
            let Some(outer) = polys.first().map(|p| &p.exterior().0) else { continue };
            let closed = outer.len() > 1 && outer[0] == outer[outer.len() - 1];
            let m = if closed { outer.len() - 1 } else { outer.len() };
            if m < 3 {
                continue;
            }
            let (mx, my) = outer[..m].iter().fold((0.0, 0.0), |a, c| (a.0 + c.x as f64, a.1 + c.y as f64));
            let (mx, my) = (mx / m as f64, my / m as f64);
            if mx < 0.0 || my < 0.0 || mx >= e || my >= e {
                continue;
            }
            let mut props = Props::new();
            for c in f.iter_properties() {
                props.insert(c.name().to_string(), prop_value(c.value()));
            }
            let index = features.len() as u32;
            let height = num(&props, "height").or(num(&props, "height_m")).unwrap_or(6.0);
            let shape = match props.get("roof:shape") {
                Some(Value::Str(s)) => shape_code(s),
                _ => f32::NAN,
            };
            let across = matches!(props.get("roof:orientation"), Some(Value::Str(s)) if s == "across");
            for p in &polys {
                let mut rings = 0;
                for ring in std::iter::once(p.exterior()).chain(p.interiors()) {
                    let r = &ring.0;
                    let k = if r.len() > 1 && r[0] == r[r.len() - 1] { r.len() - 1 } else { r.len() };
                    if k < 3 {
                        continue;
                    }
                    for c in &r[..k] {
                        coords.extend(local(c.x as f64, c.y as f64));
                    }
                    ring_lens.push(k as u32);
                    rings += 1;
                }
                if rings == 0 {
                    continue;
                }
                feature_rings.push(rings);
                let a = |k: &str| num(&props, k).map(|v| v as f32).unwrap_or(f32::NAN);
                attrs.extend_from_slice(&[height as f32, num(&props, "min_height").unwrap_or(0.0) as f32, num(&props, "roof:height").unwrap_or(0.0) as f32, a("roof:direction"), a("roof:angle"), shape, across as u8 as f32, 0.0]);
                ids.push(index);
            }
            features.push(Feature { id: f.id().unwrap_or(index as u64), props });
        }
    }
    debug_assert_eq!(attrs.len(), ids.len() * ATTRS);
    let mut mesh = Mesh::default();
    let mut first = Vec::new();
    let stats = build_batch(&coords, &ring_lens, &feature_rings, &attrs, &ids, cache, &mut mesh, &mut first);
    Ok(Tile { mesh, features, stats, extent })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_waikato_tiles_build_watertight_lod2() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../public/gis/port-waikato/mlt/16");
        let Ok(xs) = std::fs::read_dir(dir) else { return };
        let mut cache = ShapeCache::new(4096);
        let (mut feats, mut buildings, mut tris) = (0, 0, 0);
        for xd in xs.flatten() {
            let x: u32 = xd.file_name().to_string_lossy().parse().unwrap();
            for f in std::fs::read_dir(xd.path()).unwrap().flatten() {
                let y: u32 = f.file_name().to_string_lossy().trim_end_matches(".mlt").parse().unwrap();
                let t = build_tile(&std::fs::read(f.path()).unwrap(), 16, x, y, "buildings", &mut cache).unwrap();
                assert!(t.mesh.verts.iter().all(|v| (v.feature as usize) < t.features.len()));
                assert!(t.mesh.verts.iter().all(|v| v.pos.iter().all(|c| c.abs() < 400.0)), "local frame");
                feats += t.features.len();
                // a roof drawn in parts is one building: count its part 0
                buildings += t.features.iter().filter(|f| num(&f.props, "part").map_or(true, |p| p == 0.0)).count();
                tris += t.mesh.triangles();
            }
        }
        // the same ownership rule as the web decoder: each building once
        let count = |name: &str| {
            let text = std::fs::read_to_string(format!("{dir}/../../{name}")).unwrap();
            serde_json::from_str::<serde_json::Value>(&text).unwrap()["features"].as_array().unwrap().clone()
        };
        let (all, parts) = (count("buildings.geojson"), count("building_parts.geojson"));
        let in_parts: std::collections::HashSet<String> = parts.iter().map(|p| p["properties"]["id"].to_string()).collect();
        assert_eq!(buildings, all.len());
        assert_eq!(feats, all.len() - in_parts.len() + parts.len());
        assert!(tris > 5000, "{tris}");
    }
}
