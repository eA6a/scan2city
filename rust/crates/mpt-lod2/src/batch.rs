//! Batch building for streaming renderers: many footprints in one call from flat SoA arrays (the
//! shape the WASM and C ABIs pass across), into one preallocated mesh, through a footprint-shape
//! cache.
//!
//! The cache is keyed by the footprint in a canonical frame (centred on its vertex mean, rotated
//! so its longest outer edge runs along +x, starting at that edge, quantised to 1 cm) plus the
//! roof parameters (heights in cm, the ridge direction relative to that edge). Repeated house
//! types, whatever their position and orientation, are built once (the straight skeleton is the
//! costly part) and then only rotated and moved. Misses are built from the same quantised
//! canonical rings, so a hit and a miss give the same mesh.

use crate::mesh::{Mesh, Vertex};
use crate::roof::{build_graded, Roof, RoofShape};
#[cfg(test)]
use crate::roof::build;
use crate::skeleton::P2;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Attributes per feature in `attrs` (f32 each): height, min_height, roof_height, direction
/// (NaN = none), angle (NaN = none), shape code (`RoofShape::ALL` index; NaN or out of range =
/// flat), across (0/1), reserved.
pub const ATTRS: usize = 8;

/// The roof shape code `attrs` uses: the index in `RoofShape::ALL`.
pub fn shape_code(s: RoofShape) -> f32 {
    RoofShape::ALL.iter().position(|&x| x == s).unwrap_or(0) as f32
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BatchStats {
    pub features: u32,
    pub built: u32,
    pub cache_hits: u32,
    pub failed: u32,
    /// Fresh builds per graded-skeleton level (`SkeletonLevel::index`): not needed, direct,
    /// snapped 1..=3, flat fallback. Cache hits are not counted.
    pub levels: [u32; 6],
}

/// A bounded cache of canonical meshes. When full, it is cleared (cheap, and it refills with
/// the house types of the tiles being streamed now).
pub struct ShapeCache {
    map: HashMap<u64, Mesh>,
    capacity: usize,
    pub hits: u64,
    pub misses: u64,
}

impl ShapeCache {
    pub fn new(capacity: usize) -> ShapeCache {
        ShapeCache { map: HashMap::new(), capacity, hits: 0, misses: 0 }
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// One footprint in its canonical frame.
struct Canonical {
    rings: Vec<Vec<P2>>,
    centre: P2,
    /// rotation of the canonical frame (radians, counter-clockwise from +x)
    theta: f64,
    key: u64,
}

fn canonical(rings: &[Vec<P2>], roof: &Roof) -> Option<Canonical> {
    let outer = rings.first()?;
    let n = outer.len();
    if n < 3 {
        return None;
    }
    let centre = {
        let s = outer.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0], a[1] + p[1]]);
        [s[0] / n as f64, s[1] / n as f64]
    };
    // the longest outer edge, ties to the lowest index (1 mm)
    let el = |k: usize| {
        let (a, b) = (outer[k], outer[(k + 1) % n]);
        (b[0] - a[0]).hypot(b[1] - a[1])
    };
    let mut start = 0;
    for k in 1..n {
        if el(k) > el(start) + 1e-3 {
            start = k;
        }
    }
    let (a, b) = (outer[start], outer[(start + 1) % n]);
    let theta = (b[1] - a[1]).atan2(b[0] - a[0]);
    let (c, s) = (theta.cos(), theta.sin());
    let q = |p: P2| -> P2 {
        let (dx, dy) = (p[0] - centre[0], p[1] - centre[1]);
        // rotate by -theta, quantise to 1 cm
        [((dx * c + dy * s) * 100.0).round() / 100.0, ((-dx * s + dy * c) * 100.0).round() / 100.0]
    };
    let mut out: Vec<Vec<P2>> = Vec::with_capacity(rings.len());
    out.push((0..n).map(|k| q(outer[(start + k) % n])).collect());
    for r in &rings[1..] {
        out.push(r.iter().map(|&p| q(p)).collect());
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for r in &out {
        r.len().hash(&mut h);
        for p in r {
            ((p[0] * 100.0).round() as i64).hash(&mut h);
            ((p[1] * 100.0).round() as i64).hash(&mut h);
        }
    }
    let cm = |v: f64| (v * 100.0).round() as i64;
    (roof.shape as u8).hash(&mut h);
    cm(roof.height).hash(&mut h);
    cm(roof.min_height).hash(&mut h);
    cm(roof.roof_height).hash(&mut h);
    roof.across.hash(&mut h);
    roof.angle.map(|a| (a * 10.0).round() as i64).hash(&mut h);
    // the ridge direction in the canonical frame: azimuth is clockwise from north, theta
    // counter-clockwise from east, so the canonical azimuth is azimuth + theta (mod 180 for
    // ridges, mod 360 for a skillion's fall)
    let rel = roof.direction.map(|d| {
        let m = if roof.shape == RoofShape::Skillion { 360.0 } else { 180.0 };
        ((d + theta.to_degrees()).rem_euclid(m) * 10.0).round() as i64 % (m as i64 * 10)
    });
    rel.hash(&mut h);
    Some(Canonical { rings: out, centre, theta, key: h.finish() })
}

fn canonical_roof(roof: &Roof, theta: f64) -> Roof {
    Roof { direction: roof.direction.map(|d| d + theta.to_degrees()), ..*roof }
}

/// Append `local` (canonical frame) to `out`, rotated by `theta`, moved to `centre`, with the
/// feature index set.
fn place(local: &Mesh, theta: f64, centre: P2, feature: u32, out: &mut Mesh) {
    let base = out.verts.len() as u32;
    let (c, s) = (theta.cos() as f32, theta.sin() as f32);
    let (cx, cy) = (centre[0] as f32, centre[1] as f32);
    out.verts.extend(local.verts.iter().map(|v| {
        let [x, y, z] = v.pos;
        let [nx, ny, nz, surf] = v.nrm;
        let (fx, fy) = (f32::from(nx), f32::from(ny));
        let rn = |a: f32| a.round().clamp(-127.0, 127.0) as i8;
        Vertex { pos: [cx + x * c - y * s, cy + x * s + y * c, z], nrm: [rn(fx * c - fy * s), rn(fx * s + fy * c), nz, surf], feature }
    }));
    out.idx.extend(local.idx.iter().map(|i| base + i));
}

/// Build features from SoA arrays: `coords` x, y pairs (m), `ring_lens` points per ring,
/// `feature_rings` rings per feature (outer first), `attrs` `ATTRS` per feature, `ids` the
/// feature index written into each vertex. Appends to `out`; `first_vertex` gets each feature's
/// first vertex (so renderers can draw prefixes).
#[allow(clippy::too_many_arguments)]
pub fn build_batch(coords: &[f64], ring_lens: &[u32], feature_rings: &[u32], attrs: &[f32], ids: &[u32], cache: &mut ShapeCache, out: &mut Mesh, first_vertex: &mut Vec<u32>) -> BatchStats {
    let mut st = BatchStats::default();
    let (mut c, mut r) = (0usize, 0usize);
    let nf = feature_rings.len().min(attrs.len() / ATTRS);
    // preallocate: roughly 12 vertices and 24 indices per footprint vertex
    let pts = coords.len() / 2;
    out.verts.reserve(pts * 12);
    out.idx.reserve(pts * 24);
    first_vertex.reserve(nf);
    for f in 0..nf {
        let nr = feature_rings[f] as usize;
        let mut rings: Vec<Vec<P2>> = Vec::with_capacity(nr);
        for k in 0..nr {
            let n = *ring_lens.get(r + k).unwrap_or(&0) as usize;
            let end = (c + 2 * n).min(coords.len());
            rings.push(coords[c..end].chunks_exact(2).map(|p| [p[0], p[1]]).collect());
            c = end;
        }
        r += nr;
        first_vertex.push(out.verts.len() as u32);
        st.features += 1;
        let a = &attrs[f * ATTRS..f * ATTRS + ATTRS];
        let opt = |v: f32| (!v.is_nan()).then_some(f64::from(v));
        let shape = opt(a[5]).and_then(|s| RoofShape::ALL.get(s as usize).copied()).unwrap_or(RoofShape::Flat);
        let roof = Roof { shape, height: f64::from(a[0]), min_height: f64::from(a[1]).max(0.0), roof_height: f64::from(a[2]).max(0.0), direction: opt(a[3]), angle: opt(a[4]), across: a[6] > 0.5 };
        let id = *ids.get(f).unwrap_or(&(f as u32));
        let Some(can) = canonical(&rings, &roof) else {
            st.failed += 1;
            continue;
        };
        if let Some(local) = cache.map.get(&can.key) {
            cache.hits += 1;
            st.cache_hits += 1;
            place(local, can.theta, can.centre, id, out);
            continue;
        }
        cache.misses += 1;
        let mut local = Mesh::default();
        let (got, level) = build_graded(&can.rings, &canonical_roof(&roof, can.theta), 0, &mut local, true);
        if got.is_none() {
            st.failed += 1;
            continue;
        }
        st.levels[level.index()] += 1;
        st.built += 1;
        place(&local, can.theta, can.centre, id, out);
        if cache.map.len() >= cache.capacity {
            cache.map.clear();
        }
        cache.map.insert(can.key, local);
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(cx: f64, cy: f64, w: f64, d: f64, rot: f64) -> Vec<P2> {
        [[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]].iter().map(|p| {
            let (x, y) = (p[0] - w / 2.0, p[1] - d / 2.0);
            [cx + x * rot.cos() - y * rot.sin(), cy + x * rot.sin() + y * rot.cos()]
        }).collect()
    }

    fn push(coords: &mut Vec<f64>, lens: &mut Vec<u32>, frs: &mut Vec<u32>, ring: &[P2]) {
        for p in ring {
            coords.extend(p);
        }
        lens.push(ring.len() as u32);
        frs.push(1);
    }

    fn attrs(shape: RoofShape, dir: f32) -> [f32; ATTRS] {
        [9.0, 0.0, 3.0, dir, f32::NAN, shape_code(shape), 0.0, 0.0]
    }

    #[test]
    fn cache_hits_match_fresh_builds_in_any_pose() {
        let (mut coords, mut lens, mut frs, mut at) = (vec![], vec![], vec![], vec![]);
        let poses = [(0.0, 0.0, 0.0), (40.0, 10.0, 0.7), (-30.0, 55.0, 2.1), (12.0, -40.0, -1.2)];
        for &(x, y, r) in &poses {
            push(&mut coords, &mut lens, &mut frs, &rect(x, y, 16.0, 8.0, r));
            // the ridge along the long side in every pose: azimuth of the rotated x axis
            let az = (r.cos().atan2(r.sin())).to_degrees() as f32;
            at.extend(attrs(RoofShape::Gable, az));
        }
        let ids: Vec<u32> = (0..poses.len() as u32).collect();
        let mut cache = ShapeCache::new(64);
        let mut out = Mesh::default();
        let mut first = vec![];
        let st = build_batch(&coords, &lens, &frs, &at, &ids, &mut cache, &mut out, &mut first);
        assert_eq!(st.features, 4);
        assert_eq!(st.built, 1, "{st:?}");
        assert_eq!(st.cache_hits, 3);
        // each placed copy equals a fresh build of the same footprint (to 2 cm: canonical rounding)
        for (k, &(x, y, r)) in poses.iter().enumerate() {
            let az = (r.cos().atan2(r.sin())).to_degrees();
            let mut fresh = Mesh::default();
            build(&[rect(x, y, 16.0, 8.0, r)], &Roof { shape: RoofShape::Gable, height: 9.0, roof_height: 3.0, direction: Some(az), ..Default::default() }, 0, &mut fresh);
            let end = first.get(k + 1).copied().unwrap_or(out.verts.len() as u32) as usize;
            let mine = &out.verts[first[k] as usize..end];
            let top = |vs: &[Vertex]| {
                let mut t: Vec<[i32; 3]> = vs.iter().filter(|v| v.pos[2] > 8.99).map(|v| v.pos.map(|c| (c * 20.0).round() as i32)).collect();
                t.sort();
                t.dedup();
                t
            };
            let (a, b) = (top(mine), top(&fresh.verts));
            assert_eq!(a.len(), b.len(), "pose {k}");
            for (p, q) in a.iter().zip(&b) {
                assert!((0..3).all(|i| (p[i] - q[i]).abs() <= 1), "pose {k}: {p:?} vs {q:?}");
            }
            assert!(mine.iter().all(|v| v.feature == k as u32));
        }
    }

    #[test]
    fn different_roofs_do_not_collide() {
        let (mut coords, mut lens, mut frs, mut at) = (vec![], vec![], vec![], vec![]);
        for s in RoofShape::ALL {
            push(&mut coords, &mut lens, &mut frs, &rect(0.0, 0.0, 14.0, 9.0, 0.0));
            at.extend(attrs(s, 90.0));
        }
        let mut cache = ShapeCache::new(64);
        let mut out = Mesh::default();
        let mut first = vec![];
        let st = build_batch(&coords, &lens, &frs, &at, &[], &mut cache, &mut out, &mut first);
        assert_eq!(st.built, RoofShape::ALL.len() as u32);
        assert_eq!(st.cache_hits, 0);
        assert_eq!(cache.len(), RoofShape::ALL.len());
    }
}
