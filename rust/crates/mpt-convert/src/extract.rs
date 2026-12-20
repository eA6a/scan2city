//! LiDAR -> GIS features (`mpt extract`): GeoJSON layers in WGS84 that QGIS / ArcGIS / web maps open
//! directly, a summary and a preview image.
//!
//! - **buildings**  footprint polygons of the reconstructed models (the roof faces projected and
//!   traced), with height, ground elevation, roof type, roof planes, orientation and floors (est.);
//! - **trees**      one point per detected tree: height, crown diameter, crown base, type;
//! - **roads**      paved surfaces from the ground returns: at the scanner's 1064 nm asphalt returns
//!   little energy and grass a lot, so dark, smooth ground that is not water, roof or low vegetation
//!   is pavement (ASPRS class 11 "road surface" is taken as is). Cleaned morphologically (road
//!   markings and parked cars closed, thin strips opened), then split by shape: long narrow parts
//!   are roads (centre lines from the skeleton, width from the distance to the edge), compact parts
//!   paved areas (car parks, yards);
//! - **water**      class-9 returns rasterised, closed and filled: water bodies with surface level;
//! - **bridges**    class-17 deck returns: decks with height, length and width.
//!
//! Classes are as the data supplier delivered them; nothing here re-classifies points.

use crate::geo;
use crate::lidar::{self, Cloud, Raster};
use crate::reconstruct::{self, Reconstruction};
use crate::trees::{self, Tree};
use anyhow::Result;
use rayon::prelude::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct ExtractOptions {
    pub inputs: Vec<PathBuf>,
    pub epsg: Option<u32>,
    pub origin_latlon: Option<(f64, f64)>,
    pub name: String,
}

// ---------------------------------------------------------------------------------------------
// Georeference

/// Local frame (x east, z south, metres around `origin`) -> output coordinates.
pub struct Georef {
    origin: [f64; 3],
    tm: Option<geo::Tm>,
    latlon: Option<(f64, f64)>,
    epsg: Option<u32>,
}

impl Georef {
    fn wgs84(&self) -> bool {
        self.latlon.is_some() || self.tm.is_some()
    }

    /// [lon, lat] in WGS84 (or easting, northing in the source grid when there is no georeference).
    fn coord(&self, x: f64, z: f64) -> [f64; 2] {
        let (e, n) = (self.origin[0] + x, self.origin[1] - z);
        let r = |v: f64, k: f64| (v * k).round() / k;
        match (self.latlon, &self.tm) {
            (Some((lat0, lon0)), _) => {
                let lat = lat0 - z / 111_320.0;
                let lon = lon0 + x / (111_320.0 * lat0.to_radians().cos());
                [r(lon, 1e7), r(lat, 1e7)]
            }
            (None, Some(tm)) => {
                let (lat, lon) = tm.inverse(e, n);
                [r(lon, 1e7), r(lat, 1e7)]
            }
            _ => [r(e, 100.0), r(n, 100.0)],
        }
    }

    fn ring(&self, pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = pts.iter().map(|p| self.coord(p[0], p[1])).collect();
        if let Some(&f) = out.first() {
            out.push(f);
        }
        out
    }

    fn collection(&self, name: &str, features: Vec<Value>) -> Value {
        let mut fc = json!({ "type": "FeatureCollection", "name": name, "features": features });
        if !self.wgs84() {
            // legacy GeoJSON CRS member: the coordinates are in the source grid
            if let Some(e) = self.epsg {
                fc["crs"] = json!({ "type": "name", "properties": { "name": format!("urn:ogc:def:crs:EPSG::{e}") } });
            }
        }
        fc
    }
}

// ---------------------------------------------------------------------------------------------
// Grids, morphology, tracing

#[derive(Clone, Copy, Debug)]
struct Grid {
    x0: f64,
    z0: f64,
    cell: f64,
    w: usize,
    h: usize,
}

impl Grid {
    fn idx(&self, x: f64, z: f64) -> Option<usize> {
        let i = ((x - self.x0) / self.cell).floor();
        let j = ((z - self.z0) / self.cell).floor();
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h).then(|| j as usize * self.w + i as usize)
    }
    fn len(&self) -> usize {
        self.w * self.h
    }
    /// local-frame position of a lattice corner (i, j)
    fn corner(&self, i: f64, j: f64) -> [f64; 2] {
        [self.x0 + i * self.cell, self.z0 + j * self.cell]
    }
}

/// Square dilation by `r` cells (separable running counts).
pub(crate) fn dilate(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    if r == 0 {
        return m.to_vec();
    }
    let mut tmp = vec![false; w * h];
    tmp.par_chunks_mut(w).enumerate().for_each(|(j, row)| {
        let src = &m[j * w..(j + 1) * w];
        let mut cnt = 0i32;
        for i in 0..w.min(r) {
            cnt += src[i] as i32;
        }
        for i in 0..w {
            if i + r < w {
                cnt += src[i + r] as i32;
            }
            if i > r {
                cnt -= src[i - r - 1] as i32;
            }
            row[i] = cnt > 0;
        }
    });
    let mut out = vec![false; w * h];
    let cols: Vec<Vec<bool>> = (0..w)
        .into_par_iter()
        .map(|i| {
            let mut col = vec![false; h];
            let mut cnt = 0i32;
            for j in 0..h.min(r) {
                cnt += tmp[j * w + i] as i32;
            }
            for j in 0..h {
                if j + r < h {
                    cnt += tmp[(j + r) * w + i] as i32;
                }
                if j > r {
                    cnt -= tmp[(j - r - 1) * w + i] as i32;
                }
                col[j] = cnt > 0;
            }
            col
        })
        .collect();
    for (i, col) in cols.iter().enumerate() {
        for j in 0..h {
            out[j * w + i] = col[j];
        }
    }
    out
}

fn not(m: &[bool]) -> Vec<bool> {
    m.iter().map(|v| !v).collect()
}
fn erode(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    not(&dilate(&not(m), w, h, r))
}
fn close(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    erode(&dilate(m, w, h, r), w, h, r)
}
fn open(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    dilate(&erode(m, w, h, r), w, h, r)
}

/// Fill holes smaller than `max_cells` (background components not touching the border).
fn fill_holes(m: &mut [bool], w: usize, h: usize, max_cells: usize) {
    let (comp, n) = reconstruct::components(&not(m), w, h);
    let mut size = vec![0usize; n];
    let mut border = vec![false; n];
    for (k, &c) in comp.iter().enumerate() {
        if c != u32::MAX {
            size[c as usize] += 1;
            let (x, z) = (k % w, k / w);
            if x == 0 || z == 0 || x + 1 == w || z + 1 == h {
                border[c as usize] = true;
            }
        }
    }
    for (k, &c) in comp.iter().enumerate() {
        if c != u32::MAX && !border[c as usize] && size[c as usize] <= max_cells {
            m[k] = true;
        }
    }
}

/// Closed boundary rings of the set cells on the cell-corner lattice, in (i, j) lattice units.
/// Outer rings come out with positive shoelace area in (i, j) (clockwise on screen = counter-
/// clockwise in lon/lat, as RFC 7946 wants), holes negative.
pub(crate) fn trace(m: &[bool], w: usize, h: usize) -> Vec<Vec<[i32; 2]>> {
    use std::collections::HashMap;
    let set = |i: i64, j: i64| i >= 0 && j >= 0 && (i as usize) < w && (j as usize) < h && m[j as usize * w + i as usize];
    let mut next: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for j in 0..h as i64 {
        for i in 0..w as i64 {
            if !set(i, j) {
                continue;
            }
            let (a, b, c, d) = ((i as i32, j as i32), (i as i32 + 1, j as i32), (i as i32 + 1, j as i32 + 1), (i as i32, j as i32 + 1));
            let mut add = |s: (i32, i32), e: (i32, i32)| {
                next.entry(s).or_default().push(e);
            };
            if !set(i, j - 1) {
                add(a, b)
            }
            if !set(i + 1, j) {
                add(b, c)
            }
            if !set(i, j + 1) {
                add(c, d)
            }
            if !set(i - 1, j) {
                add(d, a)
            }
        }
    }
    let mut rings = vec![];
    let mut starts: Vec<(i32, i32)> = next.keys().copied().collect();
    starts.sort();
    for s in starts {
        while next.get(&s).is_some_and(|v| !v.is_empty()) {
            let mut ring = vec![[s.0, s.1]];
            let mut cur = s;
            let mut prev_dir = (0, 0);
            loop {
                let outs = next.get_mut(&cur).unwrap();
                // at a saddle prefer the right turn (keeps diagonal neighbours apart)
                let pick = if outs.len() > 1 && prev_dir != (0, 0) {
                    let right = (-prev_dir.1, prev_dir.0);
                    outs.iter().position(|e| (e.0 - cur.0, e.1 - cur.1) == right).unwrap_or(0)
                } else {
                    0
                };
                let e = outs.swap_remove(pick);
                prev_dir = (e.0 - cur.0, e.1 - cur.1);
                cur = e;
                if cur == s {
                    break;
                }
                ring.push([cur.0, cur.1]);
            }
            rings.push(ring);
        }
    }
    rings
}

fn area(r: &[[f64; 2]]) -> f64 {
    let n = r.len();
    (0..n).map(|k| r[k][0] * r[(k + 1) % n][1] - r[(k + 1) % n][0] * r[k][1]).sum::<f64>() / 2.0
}

pub(crate) fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)).sqrt()
}

/// Douglas-Peucker on an open polyline.
fn simplify(pts: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (mut best, mut at) = (0.0, 0);
        for k in a + 1..b {
            let d = seg_dist(pts[k], pts[a], pts[b]);
            if d > best {
                best = d;
                at = k;
            }
        }
        if best > tol {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Douglas-Peucker on a closed ring (split at the vertex farthest from the first).
pub(crate) fn simplify_ring(r: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if r.len() < 4 {
        return r.to_vec();
    }
    let far = (1..r.len()).max_by(|&a, &b| {
        let d = |k: usize| (r[k][0] - r[0][0]).powi(2) + (r[k][1] - r[0][1]).powi(2);
        d(a).total_cmp(&d(b))
    });
    let far = far.unwrap();
    let mut a = simplify(&r[..=far], tol);
    let mut tail: Vec<[f64; 2]> = r[far..].to_vec();
    tail.push(r[0]);
    let b = simplify(&tail, tol);
    a.pop();
    a.extend(&b[..b.len() - 1]);
    a
}

pub(crate) fn inside(p: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let mut c = false;
    let n = ring.len();
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
    }
    c
}

/// Polygons (outer ring + holes, local-frame metres) of a mask, simplified within `tol` metres;
/// parts and holes smaller than `min_m2` are dropped.
fn polygons(m: &[bool], g: Grid, tol: f64, min_m2: f64) -> Vec<Vec<Vec<[f64; 2]>>> {
    let mut outers: Vec<(Vec<[f64; 2]>, f64)> = vec![];
    let mut holes: Vec<Vec<[f64; 2]>> = vec![];
    for r in trace(m, g.w, g.h) {
        let pts: Vec<[f64; 2]> = r.iter().map(|p| g.corner(p[0] as f64, p[1] as f64)).collect();
        let a = area(&pts);
        if a.abs() < min_m2 {
            continue;
        }
        let s = simplify_ring(&pts, tol);
        if s.len() < 3 {
            continue;
        }
        if a > 0.0 {
            outers.push((s, a));
        } else {
            holes.push(s);
        }
    }
    let mut polys: Vec<Vec<Vec<[f64; 2]>>> = outers.iter().map(|(o, _)| vec![o.clone()]).collect();
    for hole in holes {
        // the smallest outer ring holding it
        let owner = outers.iter().enumerate().filter(|(_, (o, _))| inside(hole[0], o)).min_by(|a, b| a.1 .1.total_cmp(&b.1 .1)).map(|(k, _)| k);
        if let Some(k) = owner {
            polys[k].push(hole);
        }
    }
    polys
}

fn polygon_geometry(geo: &Georef, poly: &[Vec<[f64; 2]>]) -> Value {
    json!({ "type": "Polygon", "coordinates": poly.iter().map(|r| geo.ring(r)).collect::<Vec<_>>() })
}

/// Chamfer (3-4) distance to the nearest unset cell, in cells.
fn distance(m: &[bool], w: usize, h: usize) -> Vec<f32> {
    let mut d: Vec<f32> = m.iter().map(|&v| if v { f32::INFINITY } else { 0.0 }).collect();
    let (a, b) = (1.0f32, std::f32::consts::SQRT_2);
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            if d[k] == 0.0 {
                continue;
            }
            let mut v = d[k];
            if i > 0 {
                v = v.min(d[k - 1] + a)
            }
            if j > 0 {
                v = v.min(d[k - w] + a);
                if i > 0 {
                    v = v.min(d[k - w - 1] + b)
                }
                if i + 1 < w {
                    v = v.min(d[k - w + 1] + b)
                }
            }
            if i == 0 || j == 0 || i + 1 == w {
                v = v.min(1.0)
            }
            d[k] = v;
        }
    }
    for j in (0..h).rev() {
        for i in (0..w).rev() {
            let k = j * w + i;
            if d[k] == 0.0 {
                continue;
            }
            let mut v = d[k];
            if i + 1 < w {
                v = v.min(d[k + 1] + a)
            }
            if j + 1 < h {
                v = v.min(d[k + w] + a);
                if i + 1 < w {
                    v = v.min(d[k + w + 1] + b)
                }
                if i > 0 {
                    v = v.min(d[k + w - 1] + b)
                }
            } else {
                v = v.min(1.0)
            }
            d[k] = v;
        }
    }
    d
}

/// Zhang-Suen thinning to a one-cell skeleton.
fn thin(m: &[bool], w: usize, h: usize) -> Vec<bool> {
    let mut s = m.to_vec();
    for k in 0..w {
        s[k] = false;
        s[(h - 1) * w + k] = false;
    }
    for j in 0..h {
        s[j * w] = false;
        s[j * w + w - 1] = false;
    }
    loop {
        let mut changed = false;
        for pass in 0..2 {
            let del: Vec<usize> = (1..h - 1)
                .into_par_iter()
                .flat_map_iter(|j| {
                    let s = &s;
                    (1..w - 1).filter_map(move |i| {
                        let k = j * w + i;
                        if !s[k] {
                            return None;
                        }
                        // p2..p9 clockwise from north
                        let p = [s[k - w], s[k - w + 1], s[k + 1], s[k + w + 1], s[k + w], s[k + w - 1], s[k - 1], s[k - w - 1]];
                        let b = p.iter().filter(|v| **v).count();
                        if !(2..=6).contains(&b) {
                            return None;
                        }
                        let a = (0..8).filter(|&q| !p[q] && p[(q + 1) % 8]).count();
                        if a != 1 {
                            return None;
                        }
                        let ok = if pass == 0 { !(p[0] && p[2] && p[4]) && !(p[2] && p[4] && p[6]) } else { !(p[0] && p[2] && p[6]) && !(p[0] && p[4] && p[6]) };
                        ok.then_some(k)
                    })
                })
                .collect();
            if !del.is_empty() {
                changed = true;
                for k in del {
                    s[k] = false;
                }
            }
        }
        if !changed {
            return s;
        }
    }
}

const N8: [(i64, i64); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];

/// outlines left as traced (not rectilinear, area moved, far corner), straightened edge by edge, and rebuilt rectilinear (MPT_DEBUG)
static REG: [std::sync::atomic::AtomicUsize; 5] =
    [const { std::sync::atomic::AtomicUsize::new(0) }; 5];

/// Straighten a building outline. A footprint traced on a raster comes out stepped; most
/// buildings are made of right angles, so edges within 20° of the outline's two main axes are
/// snapped to them, near-collinear steps merged, and the corners recomputed. Edges off the axes
/// (a splayed corner) keep their direction. Falls back to the input when the outline is not
/// mostly rectilinear or the area moves by more than 12%.
fn regularize(ring: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = ring.len();
    if n < 4 {
        return ring.to_vec();
    }
    let (mut sc, mut ss, mut total) = (0.0, 0.0, 0.0);
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + 1) % n]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let (l, t) = ((dx * dx + dz * dz).sqrt(), dz.atan2(dx));
        sc += l * (4.0 * t).cos();
        ss += l * (4.0 * t).sin();
        total += l;
    }
    let axis = ss.atan2(sc) / 4.0;
    let (ca, sa) = (axis.cos(), axis.sin());
    let rot = |p: [f64; 2]| [p[0] * ca + p[1] * sa, -p[0] * sa + p[1] * ca];
    let unrot = |p: [f64; 2]| [p[0] * ca - p[1] * sa, p[0] * sa + p[1] * ca];
    let r: Vec<[f64; 2]> = ring.iter().map(|&p| rot(p)).collect();
    // kind 0: along x (z = c), 1: along z (x = c), 2: oblique
    #[derive(Clone, Copy)]
    struct E {
        kind: u8,
        c: f64,
        a: [f64; 2],
        b: [f64; 2],
        len: f64,
    }
    let tan = 20f64.to_radians().tan();
    let mut es: Vec<E> = (0..n)
        .map(|k| {
            let (a, b) = (r[k], r[(k + 1) % n]);
            let (dx, dz) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
            let len = (dx * dx + dz * dz).sqrt();
            if dz <= tan * dx {
                E {
                    kind: 0,
                    c: (a[1] + b[1]) / 2.0,
                    a,
                    b,
                    len,
                }
            } else if dx <= tan * dz {
                E {
                    kind: 1,
                    c: (a[0] + b[0]) / 2.0,
                    a,
                    b,
                    len,
                }
            } else {
                E {
                    kind: 2,
                    c: 0.0,
                    a,
                    b,
                    len,
                }
            }
        })
        .collect();
    let on_axes: f64 = es.iter().filter(|e| e.kind < 2).map(|e| e.len).sum();
    if on_axes < 0.7 * total {
        REG[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return ring.to_vec();
    }
    // clean up the raster stairs: merge neighbours on the same axis that are nearly in line, and
    // drop short edges between two axis edges, shortest first (under 1 m, or under 3 m when
    // oblique: the reconstructed roofs cut their corners): a step between two parallel edges goes
    // (they merge), a cut corner between perpendicular ones goes (the corner is recomputed)
    let merge = |es: &mut Vec<E>| {
        let mut k = 0;
        while es.len() > 4 && k < es.len() {
            let j = (k + 1) % es.len();
            let (e, f) = (es[k], es[j]);
            if e.kind < 2 && e.kind == f.kind && (e.c - f.c).abs() < 0.8 {
                let len = e.len + f.len;
                es[k] = E {
                    kind: e.kind,
                    c: (e.c * e.len + f.c * f.len) / len,
                    a: e.a,
                    b: f.b,
                    len,
                };
                es.remove(j);
                k = 0;
            } else {
                k += 1;
            }
        }
    };
    merge(&mut es);
    loop {
        if es.len() <= 4 {
            break;
        }
        let m = es.len();
        let mut order: Vec<usize> = (0..m)
            .filter(|&k| es[k].len < 1.0 || (es[k].kind == 2 && es[k].len < 3.0))
            .collect();
        order.sort_by(|&a, &b| es[a].len.total_cmp(&es[b].len));
        let pick = order.into_iter().find(|&k| {
            let (p, f) = (es[(k + m - 1) % m], es[(k + 1) % m]);
            p.kind < 2 && f.kind < 2
        });
        let Some(k) = pick else { break };
        es.remove(k);
        merge(&mut es);
    }
    let line = |e: &E| -> ([f64; 2], [f64; 2]) {
        match e.kind {
            0 => ([0.0, e.c], [1.0, 0.0]),
            1 => ([e.c, 0.0], [0.0, 1.0]),
            _ => (e.a, [e.b[0] - e.a[0], e.b[1] - e.a[1]]),
        }
    };
    let mut out = vec![];
    for k in 0..es.len() {
        let (e, f) = (&es[k], &es[(k + 1) % es.len()]);
        let ((p, d), (q, g)) = (line(e), line(f));
        let cross = d[0] * g[1] - d[1] * g[0];
        if cross.abs() > 1e-9 {
            let t = ((q[0] - p[0]) * g[1] - (q[1] - p[1]) * g[0]) / cross;
            out.push([p[0] + t * d[0], p[1] + t * d[1]]);
        } else if e.kind < 2 && e.kind == f.kind {
            // parallel step on the same axis: a short connector at the old joint
            let j = [(e.b[0] + f.a[0]) / 2.0, (e.b[1] + f.a[1]) / 2.0];
            if e.kind == 0 {
                out.push([j[0], e.c]);
                out.push([j[0], f.c]);
            } else {
                out.push([e.c, j[1]]);
                out.push([f.c, j[1]]);
            }
        } else {
            out.push(e.b);
        }
    }
    let out: Vec<[f64; 2]> = out.into_iter().map(unrot).collect();
    let (a0, a1) = (area(ring), area(&out));
    if out.len() < 4 || a0.signum() != a1.signum() || ((a1 / a0) - 1.0).abs() > 0.12 {
        REG[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return ring.to_vec();
    }
    // no far-flung corner (an intersection of nearly parallel lines)
    let far = out.iter().any(|p| {
        ring.iter()
            .map(|q| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2))
            .fold(f64::MAX, f64::min)
            > 4.0
    });
    if far {
        REG[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return ring.to_vec();
    }
    REG[3].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    out
}

/// Triangles (x, z) filled into a mask of `cell`-sized cells with a two-cell margin.
fn raster_tris(tris: &[[[f64; 2]; 3]], cell: f64) -> (Grid, Vec<bool>) {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for t in tris {
        for p in t {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
    }
    let g = Grid {
        x0: lo[0] - 2.0 * cell,
        z0: lo[1] - 2.0 * cell,
        cell,
        w: ((hi[0] - lo[0]) / cell) as usize + 5,
        h: ((hi[1] - lo[1]) / cell) as usize + 5,
    };
    let mut m = vec![false; g.len()];
    for &[a, b, c] in tris {
        let d = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
        if d.abs() < 1e-12 {
            continue;
        }
        let (i0, i1) = (
            ((a[0].min(b[0]).min(c[0]) - g.x0) / cell) as usize,
            ((a[0].max(b[0]).max(c[0]) - g.x0) / cell) as usize,
        );
        let (j0, j1) = (
            ((a[1].min(b[1]).min(c[1]) - g.z0) / cell) as usize,
            ((a[1].max(b[1]).max(c[1]) - g.z0) / cell) as usize,
        );
        for j in j0..=j1.min(g.h - 1) {
            for i in i0..=i1.min(g.w - 1) {
                let p = [
                    g.x0 + (i as f64 + 0.5) * cell,
                    g.z0 + (j as f64 + 0.5) * cell,
                ];
                let l1 = ((b[1] - c[1]) * (p[0] - c[0]) + (c[0] - b[0]) * (p[1] - c[1])) / d;
                let l2 = ((c[1] - a[1]) * (p[0] - c[0]) + (a[0] - c[0]) * (p[1] - c[1])) / d;
                if l1 >= -1e-9 && l2 >= -1e-9 && l1 + l2 <= 1.0 + 1e-9 {
                    m[j * g.w + i] = true;
                }
            }
        }
    }
    (g, m)
}

/// Dominant wall direction of an outline (radians, modulo 90°): the peak of a length-weighted
/// histogram of edge directions, refined by the mean of the edges near it. A peak is not pulled
/// off by a splayed corner the way a mean over all edges is.
fn main_axis(r: &[[f64; 2]]) -> f64 {
    let n = r.len();
    let mut hist = [0.0f64; 90];
    let mut edges = vec![];
    for k in 0..n {
        let (a, b) = (r[k], r[(k + 1) % n]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dz * dz).sqrt();
        let t = dz.atan2(dx).to_degrees().rem_euclid(90.0);
        hist[(t as usize).min(89)] += l;
        edges.push((t, l));
    }
    let smooth = |k: usize| (0..5).map(|d| hist[(k + 90 + d - 2) % 90]).sum::<f64>();
    let peak = (0..90)
        .max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))
        .unwrap_or(0) as f64
        + 0.5;
    let (mut s, mut w) = (0.0, 0.0);
    for (t, l) in edges {
        let d = (t - peak + 45.0).rem_euclid(90.0) - 45.0;
        if d.abs() <= 6.0 {
            s += d * l;
            w += l;
        }
    }
    (peak + if w > 0.0 { s / w } else { 0.0 }).to_radians()
}

/// Share of cells covered by both the ring and the mask over those covered by either.
fn iou(ring: &[[f64; 2]], m: &[bool], g: Grid) -> f64 {
    let (mut both, mut either) = (0usize, 0usize);
    for j in 0..g.h {
        for i in 0..g.w {
            let p = [
                g.x0 + (i as f64 + 0.5) * g.cell,
                g.z0 + (j as f64 + 0.5) * g.cell,
            ];
            let (a, b) = (inside(p, ring), m[j * g.w + i]);
            both += (a && b) as usize;
            either += (a || b) as usize;
        }
    }
    if either == 0 {
        0.0
    } else {
        both as f64 / either as f64
    }
}

/// A wall line in the turned frame of `rectilinear`: along x (z = c), along z (x = c), or oblique
/// through two points.
#[derive(Clone, Copy, Debug)]
enum Wall {
    X(f64),
    Z(f64),
    O([f64; 2], [f64; 2]),
}

impl Wall {
    fn line(&self) -> ([f64; 2], [f64; 2]) {
        match *self {
            Wall::X(c) => ([0.0, c], [1.0, 0.0]),
            Wall::Z(c) => ([c, 0.0], [0.0, 1.0]),
            Wall::O(a, b) => {
                let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                let l = (dx * dx + dz * dz).sqrt().max(1e-12);
                (a, [dx / l, dz / l])
            }
        }
    }
    /// Where two walls meet; None when (nearly) parallel.
    fn meet(&self, o: &Wall) -> Option<[f64; 2]> {
        let ((p, d), (q, g)) = (self.line(), o.line());
        let cross = d[0] * g[1] - d[1] * g[0];
        if cross.abs() < 0.08 {
            return None;
        }
        let t = ((q[0] - p[0]) * g[1] - (q[1] - p[1]) * g[0]) / cross;
        Some([p[0] + t * d[0], p[1] + t * d[1]])
    }
}

/// A rectilinear footprint along `axis`: the roof triangles rasterised on a grid turned to the
/// building, so the traced outline only has walls along its two axes, and thin slivers opened away.
/// In a second variant, runs of short steps that follow a straight line (a wall off the axes, traced
/// as a staircase) become that line first, when every piece of it is at least 3 m long and 15° off
/// both axes (shorter or flatter pieces are steps of the outline, not a slanted wall). Then, for
/// each variant and each of `steps`, edges shorter than the step are removed, shortest first: walls
/// either side that are parallel merge (weighted by length), otherwise they are extended to meet.
fn rectilinear(tris: &[[[f64; 2]; 3]], axis: f64, steps: &[f64]) -> Vec<Vec<[f64; 2]>> {
    const CELL: f64 = 0.25;
    let (ca, sa) = (axis.cos(), axis.sin());
    let rot = |p: [f64; 2]| [p[0] * ca + p[1] * sa, -p[0] * sa + p[1] * ca];
    let unrot = |p: [f64; 2]| [p[0] * ca - p[1] * sa, p[0] * sa + p[1] * ca];
    let rt: Vec<[[f64; 2]; 3]> = tris.iter().map(|t| t.map(rot)).collect();
    let (g, m) = raster_tris(&rt, CELL);
    let mut m = open(&close(&m, g.w, g.h, 1), g.w, g.h, 2);
    fill_holes(&mut m, g.w, g.h, 64);
    let Some(ring) = trace(&m, g.w, g.h).into_iter().max_by_key(|r| {
        let n = r.len();
        (0..n)
            .map(|k| {
                r[k][0] as i64 * r[(k + 1) % n][1] as i64
                    - r[(k + 1) % n][0] as i64 * r[k][1] as i64
            })
            .sum::<i64>()
    }) else {
        return vec![];
    };
    // corners only
    let n = ring.len();
    let pts: Vec<[f64; 2]> = (0..n)
        .filter(|&k| {
            let (a, b, c) = (ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]);
            (a[0] - b[0]) * (c[1] - b[1]) - (a[1] - b[1]) * (c[0] - b[0]) != 0
        })
        .map(|k| g.corner(ring[k][0] as f64, ring[k][1] as f64))
        .collect();
    let n = pts.len();
    if n < 4 {
        return vec![];
    }
    let dist = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    // staircases: six or more steps of at most 0.75 m in a row, simplified within 0.3 m
    let short: Vec<bool> = (0..n)
        .map(|k| dist(pts[k], pts[(k + 1) % n]) <= 0.75 + 1e-9)
        .collect();
    // a slanted wall: on an axis, or at least 3 m long and 15° off both axes
    let slant = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dz) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
        dx < 1e-9 || dz < 1e-9 || (dist(a, b) >= 3.0 && dx.min(dz) >= dx.max(dz) * 15f64.to_radians().tan())
    };
    let walls_ok = |q: &[[f64; 2]], closed: bool| {
        let e = if closed { q.len() } else { q.len() - 1 };
        (0..e).all(|k| slant(q[k], q[(k + 1) % q.len()]))
    };
    let mut p: Vec<[f64; 2]> = vec![];
    match (0..n).find(|&k| !short[k]) {
        None => {
            let q = simplify_ring(&pts, 0.3);
            p = if walls_ok(&q, true) { q } else { pts.clone() };
        }
        Some(s) => {
            // start just after a long edge, so no run wraps round
            let w: Vec<[f64; 2]> = (0..=n).map(|j| pts[(s + 1 + j) % n]).collect();
            let sh: Vec<bool> = (0..n).map(|j| short[(s + 1 + j) % n]).collect();
            p.push(w[0]);
            let mut j = 0;
            while j < n {
                if sh[j] {
                    let mut u = j;
                    while u < n && sh[u] {
                        u += 1;
                    }
                    let q = simplify(&w[j..=u], 0.3);
                    if u - j >= 6 && walls_ok(&q, false) {
                        p.extend_from_slice(&q[1..]);
                    } else {
                        p.extend_from_slice(&w[j + 1..=u]);
                    }
                    j = u;
                } else {
                    p.push(w[j + 1]);
                    j += 1;
                }
            }
            p.pop(); // w[n] is w[0]
        }
    }
    let mut found = vec![];
    for p in [pts.clone(), p] {
        if !found.is_empty() && p.len() == n {
            break; // no staircase was straightened: the same as the plain variant
        }
        // walls, consecutive collinear ones merged
        let mut walls0: Vec<Wall> = vec![];
        for k in 0..p.len() {
            let (a, b) = (p[k], p[(k + 1) % p.len()]);
            let wall = if (a[1] - b[1]).abs() < 1e-9 {
                Wall::X(a[1])
            } else if (a[0] - b[0]).abs() < 1e-9 {
                Wall::Z(a[0])
            } else {
                Wall::O(a, b)
            };
            match (walls0.last(), wall) {
                (Some(Wall::X(c)), Wall::X(d)) | (Some(Wall::Z(c)), Wall::Z(d))
                    if (c - d).abs() < 1e-9 => {}
                _ => walls0.push(wall),
            }
        }
        if walls0.len() >= 2 {
            let (f, l) = (walls0[0], walls0[walls0.len() - 1]);
            if matches!((f, l), (Wall::X(c), Wall::X(d)) | (Wall::Z(c), Wall::Z(d)) if (c - d).abs() < 1e-9)
            {
                walls0.pop();
            }
        }
        // vertex k: where wall k-1 meets wall k (an oblique wall's own end when they are parallel)
        let verts = |ws: &[Wall]| -> Vec<[f64; 2]> {
            let m = ws.len();
            (0..m)
                .map(|k| {
                    let (e, f) = (ws[(k + m - 1) % m], ws[k]);
                    e.meet(&f).unwrap_or(match (e, f) {
                        (Wall::O(_, b), _) => b,
                        (_, Wall::O(a, _)) => a,
                        _ => [f64::NAN; 2],
                    })
                })
                .collect()
        };
        for &step in steps {
            let mut ws = walls0.clone();
            'clean: loop {
                let m = ws.len();
                if m <= 4 {
                    break;
                }
                let v = verts(&ws);
                let len = |k: usize| dist(v[k], v[(k + 1) % m]);
                let mut order: Vec<(usize, f64)> =
                    (0..m).map(|k| (k, len(k))).filter(|e| e.1 < step).collect();
                order.sort_by(|a, b| a.1.total_cmp(&b.1));
                for (k, _) in order {
                    let (pi, fi) = ((k + m - 1) % m, (k + 1) % m);
                    let (pw, fw) = (ws[pi], ws[fi]);
                    let merged = match (pw, fw) {
                        (Wall::X(c), Wall::X(d)) | (Wall::Z(c), Wall::Z(d)) => {
                            let (lp, lf) = (len(pi), len(fi));
                            let w = if lp + lf > 0.0 {
                                (c * lp + d * lf) / (lp + lf)
                            } else {
                                c
                            };
                            Some(if matches!(pw, Wall::X(_)) {
                                Wall::X(w)
                            } else {
                                Wall::Z(w)
                            })
                        }
                        _ => None,
                    };
                    if let Some(w) = merged {
                        ws[pi] = w;
                        let (hi, lo) = (k.max(fi), k.min(fi));
                        ws.remove(hi);
                        ws.remove(lo);
                        continue 'clean;
                    }
                    // extend the neighbours to meet, if they meet near the removed edge
                    if let Some(q) = pw.meet(&fw) {
                        if dist(q, v[k]) < 2.0 * step.max(1.0) {
                            ws.remove(k);
                            continue 'clean;
                        }
                    }
                }
                break;
            }
            let out: Vec<[f64; 2]> = verts(&ws).into_iter().map(unrot).collect();
            if out.len() >= 4 && out.iter().all(|q| q[0].is_finite()) && area(&out) > 2.0 {
                found.push(out);
            }
        }
    }
    found
}

/// The footprint of one building: a rectilinear outline along the walls' main direction (or the
/// reconstruction's orientation), the one with the fewest corners among those within 0.03 of the
/// best fit, when it matches the roof's own outline (IoU at least 0.85, and within 0.06 of the
/// edge-by-edge outline), else the traced outline straightened edge by edge (regularize),
/// or for round and many-sided buildings the traced outline simplified within 0.6 m.
fn footprint_outline(
    tris: &[[[f64; 2]; 3]],
    traced: &[[f64; 2]],
    mask: &[bool],
    g: Grid,
    orientation_deg: f64,
) -> Vec<[f64; 2]> {
    // an outline that is not rectilinear keeps its own shape, with the raster wobble smoothed out
    let reg = regularize(traced);
    let fallback = if reg == traced {
        simplify_ring(traced, 0.6)
    } else {
        reg
    };
    let base = iou(&fallback, mask, g);
    // every axis, variant and step size; the fewest corners within 0.03 of the best fit wins
    let mut cands: Vec<(f64, Vec<[f64; 2]>)> = vec![];
    for axis in [main_axis(traced), orientation_deg.to_radians()] {
        for r in rectilinear(tris, axis, &[1.0, 1.5, 2.0]) {
            cands.push((iou(&r, mask, g), r));
        }
    }
    let top = cands.iter().map(|c| c.0).fold(0.0, f64::max);
    let best = cands
        .into_iter()
        .filter(|c| c.0 >= top - 0.03)
        .min_by(|a, b| a.1.len().cmp(&b.1.len()).then(b.0.total_cmp(&a.0)));
    match best {
        // a staircase along a wing off the main axis has many more corners than the outline
        // straightened edge by edge: it must then fit at least as well
        Some((s, r)) if s >= 0.85 && s >= base - 0.06 && (r.len() <= fallback.len() + 4 || s >= base) => {
            REG[4].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            r
        }
        _ => fallback,
    }
}

/// Chaikin corner cutting on a closed ring (`iter` rounds): softens the stairs of a raster outline
/// for natural shapes (roads, water).
fn chaikin(r: &[[f64; 2]], iter: usize) -> Vec<[f64; 2]> {
    let mut p = r.to_vec();
    for _ in 0..iter {
        if p.len() < 3 {
            break;
        }
        let n = p.len();
        p = (0..n)
            .flat_map(|k| {
                let (a, b) = (p[k], p[(k + 1) % n]);
                [[0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]], [0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]]
            })
            .collect();
    }
    p
}

/// A centre line through skeleton cells: points in cell units (cell centres at +0.5), the cells.
struct Chain {
    pts: Vec<[f64; 2]>,
    cells: Vec<usize>,
}

/// Skeleton -> network of centre lines. Touching junction / end cells form one vertex (a staircase
/// corner of a thinned line is not a junction); dead-end branches shorter than `spur` cells are
/// pruned; edges meeting at a vertex of degree two are merged; isolated pieces shorter than
/// `min_len` cells are dropped.
fn centre_chains(s: &[bool], w: usize, h: usize, spur: f64, min_len: f64) -> Vec<Chain> {
    let nb = |k: usize| -> Vec<usize> {
        let (i, j) = ((k % w) as i64, (k / w) as i64);
        N8.iter()
            .filter_map(|(di, dj)| {
                let (x, z) = (i + di, j + dj);
                (x >= 0 && z >= 0 && (x as usize) < w && (z as usize) < h && s[z as usize * w + x as usize]).then(|| z as usize * w + x as usize)
            })
            .collect()
    };
    let at = |k: usize| [(k % w) as f64 + 0.5, (k / w) as f64 + 0.5];
    let node: Vec<bool> = (0..w * h).map(|k| s[k] && nb(k).len() != 2).collect();
    // vertices: 8-connected clusters of node cells
    let mut vid = vec![u32::MAX; w * h];
    let mut vpos: Vec<[f64; 2]> = vec![];
    for k in 0..w * h {
        if !node[k] || vid[k] != u32::MAX {
            continue;
        }
        let v = vpos.len() as u32;
        let (mut stack, mut sum, mut cnt) = (vec![k], [0.0; 2], 0.0);
        vid[k] = v;
        while let Some(c) = stack.pop() {
            let p = at(c);
            sum = [sum[0] + p[0], sum[1] + p[1]];
            cnt += 1.0;
            for q in nb(c) {
                if node[q] && vid[q] == u32::MAX {
                    vid[q] = v;
                    stack.push(q);
                }
            }
        }
        vpos.push([sum[0] / cnt, sum[1] / cnt]);
    }
    // edges: runs of degree-2 cells between vertices
    struct Edge {
        a: usize,
        b: usize,
        cells: Vec<usize>,
        len: f64,
        alive: bool,
    }
    let mut edges: Vec<Edge> = vec![];
    let mut used = vec![false; w * h];
    let path_len = |a: [f64; 2], cells: &[usize], b: [f64; 2]| -> f64 {
        let mut pts = vec![a];
        pts.extend(cells.iter().map(|&c| at(c)));
        pts.push(b);
        pts.windows(2).map(|p| ((p[1][0] - p[0][0]).powi(2) + (p[1][1] - p[0][1]).powi(2)).sqrt()).sum()
    };
    let mut loops: Vec<Vec<usize>> = vec![];
    for k in 0..w * h {
        if !node[k] {
            continue;
        }
        for first in nb(k) {
            if node[first] || used[first] {
                continue;
            }
            let (mut prev, mut cur) = (k, first);
            let mut cells = vec![];
            let end = loop {
                used[cur] = true;
                cells.push(cur);
                let next = nb(cur).into_iter().find(|&q| q != prev && !(used[q] && !node[q]) && !(node[q] && vid[q] == vid[k] && cells.len() < 2 && q == k));
                match next {
                    Some(q) if node[q] => break Some(q),
                    Some(q) => {
                        prev = cur;
                        cur = q;
                    }
                    None => break None,
                }
            };
            let (a, b) = (vid[k] as usize, end.map_or(vid[k] as usize, |q| vid[q] as usize));
            let len = path_len(vpos[a], &cells, vpos[b]);
            edges.push(Edge { a, b, cells, len, alive: true });
        }
    }
    // closed rings with no vertex (a loop road)
    for k in 0..w * h {
        if s[k] && !node[k] && !used[k] {
            let (mut prev, mut cur) = (usize::MAX, k);
            let mut ring = vec![];
            loop {
                used[cur] = true;
                ring.push(cur);
                match nb(cur).into_iter().find(|&q| q != prev && !used[q]) {
                    Some(q) => {
                        prev = cur;
                        cur = q;
                    }
                    None => break,
                }
            }
            loops.push(ring);
        }
    }
    let nv = vpos.len();
    let degree = |edges: &[Edge]| -> Vec<usize> {
        let mut d = vec![0usize; nv];
        for e in edges.iter().filter(|e| e.alive) {
            d[e.a] += 1;
            d[e.b] += 1;
        }
        d
    };
    // prune spurs (a few rounds: pruning can expose new ones)
    for _ in 0..4 {
        let d = degree(&edges);
        let mut changed = false;
        for e in edges.iter_mut().filter(|e| e.alive) {
            let spur_end = (d[e.a] == 1 && d[e.b] >= 3) || (d[e.b] == 1 && d[e.a] >= 3);
            let tiny_loop = e.a == e.b && e.len < spur;
            if (spur_end && e.len < spur) || tiny_loop {
                e.alive = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // merge through degree-2 vertices
    let d = degree(&edges);
    let mut inc: Vec<Vec<usize>> = vec![vec![]; nv];
    for (i, e) in edges.iter().enumerate().filter(|(_, e)| e.alive) {
        inc[e.a].push(i);
        if e.b != e.a {
            inc[e.b].push(i);
        }
    }
    let mut taken = vec![false; edges.len()];
    let mut out = vec![];
    let follow = |start_v: usize, first: usize, taken: &mut Vec<bool>| -> (Chain, usize) {
        let (mut v, mut ei) = (start_v, first);
        let mut ch = Chain { pts: vec![vpos[v]], cells: vec![] };
        loop {
            taken[ei] = true;
            let e = &edges[ei];
            let forward = e.a == v;
            let cells: Vec<usize> = if forward { e.cells.clone() } else { e.cells.iter().rev().copied().collect() };
            ch.pts.extend(cells.iter().map(|&c| at(c)));
            ch.cells.extend(cells);
            v = if forward { e.b } else { e.a };
            ch.pts.push(vpos[v]);
            if d[v] != 2 || v == start_v {
                break;
            }
            match inc[v].iter().copied().find(|&j| !taken[j]) {
                Some(j) => ei = j,
                None => break,
            }
        }
        (ch, v)
    };
    for v in 0..nv {
        if d[v] == 2 {
            continue;
        }
        for &ei in &inc[v].clone() {
            if taken[ei] {
                continue;
            }
            let (ch, end) = follow(v, ei, &mut taken);
            let len: f64 = ch.pts.windows(2).map(|p| ((p[1][0] - p[0][0]).powi(2) + (p[1][1] - p[0][1]).powi(2)).sqrt()).sum();
            if d[v] == 1 && d[end] == 1 && len < min_len {
                continue;
            }
            out.push(ch);
        }
    }
    // cycles made only of degree-2 vertices
    for ei in 0..edges.len() {
        if edges[ei].alive && !taken[ei] {
            let (ch, _) = follow(edges[ei].a, ei, &mut taken);
            out.push(ch);
        }
    }
    for ring in loops {
        if ring.len() as f64 >= min_len {
            let mut pts: Vec<[f64; 2]> = ring.iter().map(|&c| at(c)).collect();
            pts.push(pts[0]);
            out.push(Chain { pts, cells: ring });
        }
    }
    out
}

/// Close gaps in the centre-line network where a street runs under a tree or a car: a dead end
/// (no other line within 2 m) is extended to the nearest point of another line within `max_gap`
/// metres that lies ahead of it (within 30° of its heading over the last ~6 m).
fn bridge_gaps(lines: &mut [(Vec<[f64; 2]>, f64)], max_gap: f64) {
    let d2 = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
    let mut adds: Vec<(usize, bool, [f64; 2])> = vec![];
    for (li, (pts, _)) in lines.iter().enumerate() {
        if pts.len() < 4 {
            continue;
        }
        for at_end in [false, true] {
            let ordered: Vec<[f64; 2]> = if at_end { pts.clone() } else { pts.iter().rev().copied().collect() };
            let tip = *ordered.last().unwrap();
            // a point ~6 m back along the line gives the heading
            let mut back = ordered[0];
            let mut run = 0.0;
            for w in ordered.windows(2).rev() {
                run += d2(w[0], w[1]).sqrt();
                back = w[0];
                if run >= 6.0 {
                    break;
                }
            }
            let hd = [tip[0] - back[0], tip[1] - back[1]];
            let hl = (hd[0] * hd[0] + hd[1] * hd[1]).sqrt();
            if hl < 1.0 {
                continue;
            }
            let connected = lines.iter().enumerate().any(|(lj, (q, _))| lj != li && q.iter().any(|&p| d2(p, tip) < 4.0));
            if connected {
                continue;
            }
            let mut best: Option<(f64, [f64; 2])> = None;
            for (lj, (q, _)) in lines.iter().enumerate() {
                if lj == li {
                    continue;
                }
                for &p in q {
                    let dd = d2(p, tip);
                    if dd > max_gap * max_gap || dd < 1e-6 {
                        continue;
                    }
                    let v = [p[0] - tip[0], p[1] - tip[1]];
                    let cos = (v[0] * hd[0] + v[1] * hd[1]) / (dd.sqrt() * hl);
                    if cos > 30f64.to_radians().cos() && best.map_or(true, |(b, _)| dd < b) {
                        best = Some((dd, p));
                    }
                }
            }
            if let Some((_, p)) = best {
                adds.push((li, at_end, p));
            }
        }
    }
    for (li, at_end, p) in adds {
        let pts = &mut lines[li].0;
        if at_end {
            pts.push(p);
        } else {
            pts.insert(0, p);
        }
    }
}

/// Moving average over `r` points either side; the ends stay put.
fn smooth_line(p: &[[f64; 2]], r: usize) -> Vec<[f64; 2]> {
    let n = p.len();
    if n < 3 {
        return p.to_vec();
    }
    (0..n)
        .map(|i| {
            if i == 0 || i == n - 1 {
                return p[i];
            }
            let k = r.min(i).min(n - 1 - i);
            let (a, b) = (i - k, i + k);
            let m = (b - a + 1) as f64;
            [p[a..=b].iter().map(|q| q[0]).sum::<f64>() / m, p[a..=b].iter().map(|q| q[1]).sum::<f64>() / m]
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Layers

pub struct Extracted {
    pub buildings: Value,
    /// Roof planes of the buildings whose `roof:shape` is `complex`; same ids.
    pub building_parts: Value,
    pub trees: Value,
    pub roads: Value,
    pub centerlines: Value,
    pub water: Value,
    pub bridges: Value,
    pub summary: Value,
    pub preview: Vec<u8>,
}

/// The footprint of a building from its roof triangles (x z): the largest part's outline
/// regularised by `footprint_outline`, then its holes. Also used by the reconstruction to put
/// the walls on this outline.
pub(crate) fn building_outline(tri2: &[[[f64; 2]; 3]], orientation_deg: f64) -> Option<Vec<Vec<[f64; 2]>>> {
    const CELL: f64 = 0.25;
    let (g, m) = raster_tris(tri2, CELL);
    let m = close(&m, g.w, g.h, 1);
    let mut polys = polygons(&m, g, 0.3, 2.0);
    polys.sort_by(|a, b| area(&b[0]).total_cmp(&area(&a[0])));
    let mut poly = polys.into_iter().next()?;
    poly[0] = footprint_outline(tri2, &simplify_ring(&poly[0], 0.35), &m, g, orientation_deg);
    // a courtyard beside a wall that was straightened can end up on or across it: no hole then
    let outer = poly[0].clone();
    poly.retain(|r| *r == outer || inside(r[0], &outer) && !rings_cross(r, &outer));
    Some(poly)
}

/// Whether an edge of one ring meets an edge of the other.
fn rings_cross(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    (0..a.len()).any(|i| {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        (0..b.len()).any(|j| {
            let (r, s) = (b[j], b[(j + 1) % b.len()]);
            side(p, q, r) * side(p, q, s) <= 0.0 && side(r, s, p) * side(r, s, q) <= 0.0
        })
    })
}

/// A roof that no simple shape fits, as building parts (OSM Simple 3D Buildings): every roof plane
/// of the model is a flat or skillion part with its own outline, height and direction.
fn roof_parts(mesh: &crate::mesh::MeshData, tris: &[[usize; 3]], base: f64, building: &Value, measured: &crate::lod2_fit::Surface, geo: &Georef) -> Vec<Value> {
    use engineering_interop::export::solid::{Kind, Solid};
    let points: Vec<[f64; 3]> = tris.iter().flatten().map(|&v| [mesh.pos[v][0], -mesh.pos[v][2], mesh.pos[v][1] - base]).collect();
    let faces: Vec<[u32; 3]> = (0..tris.len() as u32).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect();
    let solid = Solid::new(&points, &faces);
    let r2 = |v: f64| (v * 100.0).round() / 100.0;
    let mut drawn = measured.empty_like();
    let mut parts = Vec::new();
    for f in solid.faces.iter().filter(|f| f.kind == Kind::Roof) {
        let (n, c) = (f.normal, f.center);
        let z = |p: [f64; 3]| c[2] - (n[0] * (p[0] - c[0]) + n[1] * (p[1] - c[1])) / n[2];
        let slope = n[2].min(1.0).acos().to_degrees();
        for t in &f.triangles {
            drawn.add(t.map(|i| {
                let p = solid.points[i as usize];
                [p[0], p[1], z(p)]
            }));
        }
        for rings in &f.polygons {
            let plan: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|&i| solid.points[i as usize]).map(|p| [p[0], -p[1]]).collect()).collect();
            if area(&plan[0]).abs() < 0.1 {
                continue;
            }
            // the generator spans the outer ring and the holes, which lie inside it
            let zs = rings[0].iter().map(|&i| z(solid.points[i as usize]));
            let (lo, hi) = zs.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
            // ground inside the outline (a courtyard), not a roof: stays open
            if hi < 0.5 {
                continue;
            }
            let mut part = building.clone();
            part["geometry"] = polygon_geometry(geo, &plan);
            let p = &mut part["properties"];
            p["part"] = json!(parts.len());
            if slope < 1.0 {
                p["roof:shape"] = json!("flat");
                p["height"] = json!(r2((lo + hi) / 2.0));
                p["roof:height"] = json!(0.0);
                p["roof:direction"] = Value::Null;
                p["roof:angle"] = json!(0.0);
            } else {
                p["roof:shape"] = json!("skillion");
                p["height"] = json!(r2(hi));
                p["roof:height"] = json!(r2(hi - lo));
                p["roof:direction"] = json!((n[0].atan2(n[1]).to_degrees().rem_euclid(360.0) * 10.0).round() / 10.0);
                p["roof:angle"] = json!((slope * 10.0).round() / 10.0);
            }
            parts.push(part);
        }
    }
    let (rmse, _) = measured.rmse(&drawn);
    for p in &mut parts {
        p["properties"]["roof:fit_rmse"] = if rmse.is_finite() { json!(r2(rmse)) } else { Value::Null };
    }
    parts
}

fn buildings(rec: &Reconstruction, cloud: &Cloud, geo: &Georef, preview: &mut Canvas) -> (Value, Value, f64) {
    let mesh = &rec.mesh;
    let fid = match &mesh.fid {
        Some(f) => f,
        None => return (geo.collection("buildings", vec![]), geo.collection("building_parts", vec![]), 0.0),
    };
    let mut tris: Vec<Vec<[usize; 3]>> = vec![vec![]; rec.buildings.len()];
    for (mat, idx) in &mesh.groups {
        if *mat != 1 {
            continue;
        }
        for t in idx.chunks_exact(3) {
            let f = fid[t[0] as usize] as usize;
            if f < tris.len() {
                tris[f].push([t[0] as usize, t[1] as usize, t[2] as usize]);
            }
        }
    }
    // building points in plan (x east, y north), binned in 4 m cells: the measured roof the
    // LoD2 hypotheses are verified against
    let has6 = cloud.class.iter().any(|&c| c == 6);
    const BIN: f64 = 4.0;
    let mut bins: std::collections::HashMap<(i32, i32), Vec<u32>> = std::collections::HashMap::new();
    for (k, (p, &c)) in cloud.pos.iter().zip(&cloud.class).enumerate() {
        let keep = if has6 { c == 6 } else { !matches!(c, 2 | 3 | 4 | 5 | 7 | 9 | 18) };
        if keep {
            bins.entry(((p[0] as f64 / BIN).floor() as i32, (-p[2] as f64 / BIN).floor() as i32)).or_default().push(k as u32);
        }
    }
    let results: Vec<Option<(Value, Vec<Value>, Vec<[f64; 2]>, f64)>> = rec
        .buildings
        .par_iter()
        .map(|b| {
            let ts = &tris[b.id as usize];
            if ts.is_empty() {
                return None;
            }
            let tri2: Vec<[[f64; 2]; 3]> = ts.iter().map(|t| t.map(|v| [mesh.pos[v][0], mesh.pos[v][2]])).collect();
            let poly = building_outline(&tri2, b.orientation_deg)?;
            let footprint = area(&poly[0]) - poly[1..].iter().map(|h| -area(h)).sum::<f64>();
            let plan: Vec<Vec<[f64; 2]>> = poly.iter().map(|r| r.iter().map(|p| [p[0], -p[1]]).collect()).collect();
            let mut bb = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for p in &plan[0] {
                bb = [bb[0].min(p[0]), bb[1].min(p[1]), bb[2].max(p[0]), bb[3].max(p[1])];
            }
            let mut pts: Vec<[f64; 3]> = Vec::new();
            for i in (bb[0] / BIN).floor() as i32..=(bb[2] / BIN).floor() as i32 {
                for j in (bb[1] / BIN).floor() as i32..=(bb[3] / BIN).floor() as i32 {
                    for &k in bins.get(&(i, j)).into_iter().flatten() {
                        let q = cloud.pos[k as usize];
                        pts.push([q[0] as f64, -q[2] as f64, q[1] as f64 - b.base]);
                    }
                }
            }
            let measured = crate::lod2_fit::Surface::from_points(&plan, pts.into_iter());
            let lod2 = crate::lod2_fit::fit_verified(b, &plan, &measured);
            let r1 = |v: f64| (v * 10.0).round() / 10.0;
            let r2 = |v: f64| (v * 100.0).round() / 100.0;
            let feature = json!({
                "type": "Feature",
                "id": b.id,
                "properties": {
                    "id": b.id,
                    // OSM Simple 3D Buildings: what the LoD2 renderers build the roof from
                    "height": r2(lod2.height),
                    "min_height": 0.0,
                    "roof:shape": lod2.shape_name(),
                    "roof:height": r2(lod2.roof_height),
                    "roof:direction": lod2.direction.map(r1),
                    "roof:angle": r1(lod2.angle),
                    "roof:fit_rmse": r2(lod2.rmse),
                    "source": "lidar",
                    "height_m": (b.height * 10.0).round() / 10.0,
                    "ground_elev_m": ((b.base + geo.origin[2]) * 100.0).round() / 100.0,
                    "roof_top_elev_m": ((b.base + b.height + geo.origin[2]) * 100.0).round() / 100.0,
                    "footprint_m2": footprint.round(),
                    "roof_type": b.roof_type,
                    "roof_planes": b.roof_planes,
                    "orientation_deg": (b.orientation_deg * 10.0).round() / 10.0,
                    "floors_est": (b.height / 3.2).round().max(1.0),
                    "points": b.points,
                },
                "geometry": polygon_geometry(geo, &poly),
            });
            let parts = if lod2.shape.is_none() { roof_parts(mesh, ts, b.base, &feature, &measured, geo) } else { vec![] };
            Some((feature, parts, poly[0].clone(), footprint))
        })
        .collect();
    let (mut features, mut parts) = (vec![], vec![]);
    let mut total = 0.0;
    for (f, p, outline, a) in results.into_iter().flatten() {
        parts.extend(p);
        preview.polygon(&outline, [235, 120, 60], 0.75);
        preview.outline(&outline, [255, 200, 160]);
        features.push(f);
        total += a;
    }
    (geo.collection("buildings", features), geo.collection("building_parts", parts), total)
}

fn tree_layer(trees: &[Tree], ground: &Raster, geo: &Georef, preview: &mut Canvas) -> Value {
    let features: Vec<Value> = trees
        .iter()
        .enumerate()
        .map(|(k, t)| {
            preview.disc([t.x, t.z], t.crown_radius, [70, 190, 80], 0.55);
            json!({
                "type": "Feature",
                "id": k,
                "properties": {
                    "id": k,
                    "height_m": (t.height * 10.0).round() / 10.0,
                    "crown_diameter_m": (t.crown_radius * 20.0).round() / 10.0,
                    "crown_base_m": (t.crown_base * 10.0).round() / 10.0,
                    "type": if t.conifer { "conifer" } else { "broadleaf" },
                    "ground_elev_m": ((ground.ground_bilinear(t.x, t.z) + geo.origin[2]) * 100.0).round() / 100.0,
                },
                "geometry": { "type": "Point", "coordinates": geo.coord(t.x, t.z) },
            })
        })
        .collect();
    geo.collection("trees", features)
}

/// Otsu threshold of values in 0..1.
fn otsu(v: &[f32]) -> f32 {
    let mut hist = [0f64; 64];
    for &x in v {
        hist[((x.clamp(0.0, 0.9999)) * 64.0) as usize] += 1.0;
    }
    let total: f64 = hist.iter().sum();
    let sum: f64 = hist.iter().enumerate().map(|(i, c)| i as f64 * c).sum();
    let (mut wb, mut sb, mut best, mut at) = (0.0, 0.0, 0.0, 16);
    for (i, &c) in hist.iter().enumerate() {
        wb += c;
        if wb == 0.0 || wb == total {
            continue;
        }
        sb += i as f64 * c;
        let (mb, mf) = (sb / wb, (sum - sb) / (total - wb));
        let between = wb * (total - wb) * (mb - mf).powi(2);
        if between > best {
            best = between;
            at = i;
        }
    }
    (at as f32 + 1.0) / 64.0
}

struct Roads {
    roads: Value,
    centerlines: Value,
    road_m2: f64,
    paved_m2: f64,
    length_m: f64,
    threshold: f32,
    segments: usize,
    paved: usize,
}

fn road_layers(cloud: &Cloud, ground: &Raster, geo: &Georef, preview: &mut Canvas) -> Roads {
    const CELL: f64 = 0.5;
    let g = Grid { x0: ground.x0, z0: ground.z0, cell: CELL, w: ((ground.w as f64 * ground.cell) / CELL).ceil() as usize, h: ((ground.h as f64 * ground.cell) / CELL).ceil() as usize };
    let n = g.len();
    let mut gi: Vec<u16> = cloud.intensity.iter().zip(&cloud.class).filter(|(_, c)| **c == 2 || **c == 11).map(|(i, _)| *i).step_by(5).collect();
    let pct = |v: &mut Vec<u16>, q: f64| -> f32 {
        if v.is_empty() {
            return 0.0;
        }
        let k = ((v.len() - 1) as f64 * q) as usize;
        *v.select_nth_unstable(k).1 as f32
    };
    let (lo, hi) = (pct(&mut gi, 0.02), pct(&mut gi, 0.98).max(1.0));
    let mut isum = vec![0f32; n];
    let mut gcnt = vec![0u32; n];
    let mut hsum = vec![0f64; n];
    let mut hsq = vec![0f64; n];
    let mut lowveg = vec![0u32; n];
    let mut canopy = vec![0u32; n];
    let mut road11 = vec![0u32; n];
    let mut blocked = vec![false; n];
    let mut water = vec![false; n];
    for (k, p) in cloud.pos.iter().enumerate() {
        let Some(q) = g.idx(p[0] as f64, p[2] as f64) else { continue };
        match cloud.class[k] {
            2 | 11 => {
                isum[q] += ((cloud.intensity[k] as f32 - lo) / (hi - lo)).clamp(0.0, 1.0);
                gcnt[q] += 1;
                let y = p[1] as f64;
                hsum[q] += y;
                hsq[q] += y * y;
                if cloud.class[k] == 11 {
                    road11[q] += 1;
                }
            }
            3 => lowveg[q] += 1,
            4 | 5 => canopy[q] += 1,
            9 => {
                blocked[q] = true;
                water[q] = true;
            }
            6 | 17 => blocked[q] = true,
            _ => {}
        }
    }
    let mean: Vec<f32> = (0..n).map(|q| if gcnt[q] > 0 { isum[q] / gcnt[q] as f32 } else { f32::NAN }).collect();
    let sample: Vec<f32> = mean.iter().copied().filter(|v| v.is_finite()).step_by(3).collect();
    let threshold = otsu(&sample).clamp(0.12, 0.4);
    if std::env::var("MPT_DEBUG").is_ok() {
        let mut h = [0usize; 20];
        for v in &sample { h[((v * 20.0) as usize).min(19)] += 1; }
        eprintln!("debug: ground intensity histogram {:?} otsu {}", h, otsu(&sample));
    }
    let threshold = std::env::var("MPT_ROAD_T").ok().and_then(|v| v.parse().ok()).unwrap_or(threshold);
    let mut cand: Vec<bool> = (0..n)
        .map(|q| {
            if blocked[q] {
                return false;
            }
            if road11[q] > 0 {
                return true;
            }
            // under a canopy the pulse reaching the ground has lost energy to the leaves, so the
            // ground reads dark whatever it is
            if gcnt[q] == 0 || lowveg[q] > gcnt[q] || canopy[q] > gcnt[q] / 2 {
                return false;
            }
            let c = gcnt[q] as f64;
            let sd = if c > 1.0 { (hsq[q] / c - (hsum[q] / c).powi(2)).max(0.0).sqrt() } else { 0.0 };
            mean[q] < threshold && sd < 0.12
        })
        .collect();
    // markings and cars: close 1 m; then drop strips under ~2.5 m wide
    cand = close(&cand, g.w, g.h, 2);
    fill_holes(&mut cand, g.w, g.h, (40.0 / (CELL * CELL)) as usize);
    cand = open(&cand, g.w, g.h, 2);
    cand = not(&blocked).iter().zip(&cand).map(|(a, b)| *a && *b).collect();

    // wide open surfaces (a car park, a yard; also wet sand and mud flats, as dark as asphalt) are
    // whatever survives an opening wider than any road; the rest is the street network
    const ROAD_MAX_W: f64 = 20.0;
    let wide_r = (ROAD_MAX_W / 2.0 / CELL) as usize;
    let wide = open(&cand, g.w, g.h, wide_r);
    let wide_near = dilate(&wide, g.w, g.h, 2);
    let narrow: Vec<bool> = (0..n).map(|k| cand[k] && !wide_near[k]).collect();
    let narrow = open(&narrow, g.w, g.h, 1);
    let cell_m2 = CELL * CELL;

    let (comp, nc) = reconstruct::components(&narrow, g.w, g.h);
    let dist = distance(&narrow, g.w, g.h);
    let skel = thin(&narrow, g.w, g.h);
    // per component: area, skeleton length, half-width along the skeleton
    let mut area_c = vec![0usize; nc];
    let mut skel_c = vec![0usize; nc];
    let mut half_c = vec![0f64; nc];
    for k in 0..n {
        if comp[k] != u32::MAX {
            let c = comp[k] as usize;
            area_c[c] += 1;
            if skel[k] {
                skel_c[c] += 1;
                half_c[c] += dist[k] as f64;
            }
        }
    }
    // the shore: wet sand along water is as dark and flat as asphalt, so a strip that mostly hugs
    // the water line (within 4 m) is beach, not road
    let shore = dilate(&water, g.w, g.h, 8);
    // woodland: within 1.5 m of tall vegetation. A forest track is mostly there; a street with
    // trees along it mostly is not
    let wooded = dilate(&canopy.iter().map(|&c| c > 0).collect::<Vec<_>>(), g.w, g.h, 3);
    let mut shore_c = vec![0usize; nc];
    let mut wood_c = vec![0usize; nc];
    for k in 0..n {
        if comp[k] != u32::MAX {
            shore_c[comp[k] as usize] += shore[k] as usize;
            wood_c[comp[k] as usize] += wooded[k] as usize;
        }
    }
    // road: long and narrow; anything else small is a paved patch, dropped if under 60 m²
    let kind: Vec<u8> = (0..nc)
        .map(|c| {
            let a = area_c[c] as f64 * cell_m2;
            let len = (skel_c[c] as f64 * CELL).max(CELL);
            let width = 2.0 * CELL * half_c[c] / skel_c[c].max(1) as f64;
            if a < 60.0 || shore_c[c] * 3 > area_c[c] || wood_c[c] * 5 > area_c[c] * 3 {
                0
            } else if len >= 20.0 && (2.5..=ROAD_MAX_W).contains(&width) && len / width >= 4.0 {
                1
            } else {
                2
            }
        })
        .collect();
    let road_mask: Vec<bool> = (0..n).map(|k| comp[k] != u32::MAX && kind[comp[k] as usize] == 1).collect();
    // paved areas: the wide parts up to 2 ha (larger dark flats are sand, mud or water margins)
    let (wc, nw) = reconstruct::components(&wide, g.w, g.h);
    let mut warea = vec![0usize; nw];
    for &c in &wc {
        if c != u32::MAX {
            warea[c as usize] += 1;
        }
    }
    // a car park or yard opens onto the street network and does not run down to the water;
    // dark flats that do neither are sand, mud or shingle
    let near_road = dilate(&road_mask, g.w, g.h, 6);
    let mut wroad = vec![false; nw];
    let mut wshore = vec![false; nw];
    let mut wwood = vec![0usize; nw];
    for k in 0..n {
        if wc[k] != u32::MAX {
            wroad[wc[k] as usize] |= near_road[k];
            wshore[wc[k] as usize] |= shore[k];
            wwood[wc[k] as usize] += wooded[k] as usize;
        }
    }
    let keep_w: Vec<bool> = (0..nw).map(|c| warea[c] as f64 * cell_m2 <= 20_000.0 && wroad[c] && !wshore[c] && wwood[c] * 2 <= warea[c]).collect();
    // small paved patches (a driveway, a forecourt) open onto a street too
    let mut proad = vec![false; nc];
    for k in 0..n {
        if comp[k] != u32::MAX && near_road[k] {
            proad[comp[k] as usize] = true;
        }
    }
    let paved_mask: Vec<bool> = (0..n)
        .map(|k| (wc[k] != u32::MAX && keep_w[wc[k] as usize]) || (comp[k] != u32::MAX && kind[comp[k] as usize] == 2 && proad[comp[k] as usize]))
        .collect();
    preview.mask(&road_mask, g, [120, 120, 130], 0.85);
    preview.mask(&paved_mask, g, [170, 160, 150], 0.7);

    let mut features = vec![];
    let (mut road_m2, mut paved_m2) = (0.0, 0.0);
    let mut paved = 0;
    for (mask, kind_name) in [(&road_mask, "road"), (&paved_mask, "paved_area")] {
        for mut poly in polygons(mask, g, 0.35, 30.0) {
            for r in poly.iter_mut() {
                *r = simplify_ring(&chaikin(r, 2), 0.12);
            }
            let a = area(&poly[0]) - poly[1..].iter().map(|h| -area(h)).sum::<f64>();
            if kind_name == "road" {
                road_m2 += a
            } else {
                paved_m2 += a;
                paved += 1;
            }
            features.push(json!({
                "type": "Feature",
                "properties": { "kind": kind_name, "area_m2": a.round(), "surface": "paved" },
                "geometry": polygon_geometry(geo, &poly),
            }));
        }
    }

    // centre lines: the skeleton of the road parts as a graph, spurs pruned, chains merged and
    // smoothed, so a street is one connected line from junction to junction
    let road_skel: Vec<bool> = (0..n).map(|k| skel[k] && road_mask[k]).collect();
    let mut chains: Vec<(Vec<[f64; 2]>, f64)> = centre_chains(&road_skel, g.w, g.h, 16.0 / CELL, 15.0 / CELL)
        .into_iter()
        .map(|chain| {
            let pts: Vec<[f64; 2]> = smooth_line(&chain.pts, 3).iter().map(|p| [g.x0 + p[0] * CELL, g.z0 + p[1] * CELL]).collect();
            let width = if chain.cells.is_empty() { 0.0 } else { 2.0 * CELL * chain.cells.iter().map(|&k| dist[k] as f64).sum::<f64>() / chain.cells.len() as f64 };
            (pts, width)
        })
        .collect();
    bridge_gaps(&mut chains, 15.0);
    let mut lines = vec![];
    let mut length_m = 0.0;
    for (pts, width) in chains {
        let len: f64 = pts.windows(2).map(|p| ((p[1][0] - p[0][0]).powi(2) + (p[1][1] - p[0][1]).powi(2)).sqrt()).sum();
        if len < 3.0 {
            continue;
        }
        let s = simplify(&pts, 0.4);
        preview.line(&s, [255, 220, 60]);
        length_m += len;
        lines.push(json!({
            "type": "Feature",
            "properties": { "kind": "road_centerline", "length_m": len.round(), "width_m": (width * 10.0).round() / 10.0 },
            "geometry": { "type": "LineString", "coordinates": s.iter().map(|p| geo.coord(p[0], p[1])).collect::<Vec<_>>() },
        }));
    }
    let segments = lines.len();
    Roads { roads: geo.collection("roads", features), centerlines: geo.collection("road_centerlines", lines), road_m2, paved_m2, length_m, threshold, segments, paved }
}

/// Water bodies (class 9) or bridge decks (class 17) as polygons with their surface level.
/// Also returns the mask and, per cell, the mean height of the class returns (NaN where none).
fn class_layer(cloud: &Cloud, ground: &Raster, geo: &Georef, class: u8, name: &str, min_m2: f64, preview: &mut Canvas, colour: [u8; 3]) -> (Value, usize, f64, Vec<bool>, Vec<f32>) {
    const CELL: f64 = 1.0;
    let g = Grid { x0: ground.x0, z0: ground.z0, cell: CELL, w: ground.w, h: ground.h };
    let mut hit = vec![false; g.len()];
    let mut any = false;
    let mut ysum = vec![0f64; g.len()];
    let mut ycnt = vec![0u32; g.len()];
    for (k, p) in cloud.pos.iter().enumerate() {
        if cloud.class[k] != class {
            continue;
        }
        if let Some(q) = g.idx(p[0] as f64, p[2] as f64) {
            hit[q] = true;
            ysum[q] += p[1] as f64;
            ycnt[q] += 1;
            any = true;
        }
    }
    let cell_y: Vec<f32> = (0..g.len()).map(|q| if ycnt[q] > 0 { (ysum[q] / ycnt[q] as f64) as f32 } else { f32::NAN }).collect();
    if !any {
        return (geo.collection(name, vec![]), 0, 0.0, vec![false; g.len()], cell_y);
    }
    let r = if class == 9 { 2 } else { 1 };
    let mut m = close(&hit, g.w, g.h, r);
    fill_holes(&mut m, g.w, g.h, if class == 9 { 200 } else { 20 });
    preview.mask(&m, g, colour, 0.75);
    let mut features = vec![];
    let mut total = 0.0;
    for mut poly in polygons(&m, g, 0.6, min_m2) {
        if class == 9 {
            for r in poly.iter_mut() {
                *r = simplify_ring(&chaikin(r, 2), 0.2);
            }
        }
        // heights of the class returns inside the outer ring
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &poly[0] {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        let mut hs = vec![];
        let mut pts = vec![];
        let (i0, i1) = (((lo[0] - g.x0) / CELL) as usize, (((hi[0] - g.x0) / CELL) as usize).min(g.w - 1));
        let (j0, j1) = (((lo[1] - g.z0) / CELL) as usize, (((hi[1] - g.z0) / CELL) as usize).min(g.h - 1));
        for j in j0..=j1 {
            for i in i0..=i1 {
                let q = j * g.w + i;
                let c = [g.x0 + (i as f64 + 0.5) * CELL, g.z0 + (j as f64 + 0.5) * CELL];
                if !cell_y[q].is_nan() && inside(c, &poly[0]) {
                    hs.push(cell_y[q] as f64);
                    pts.push(c);
                }
            }
        }
        hs.sort_by(f64::total_cmp);
        let level = hs.get(hs.len() / 2).copied().unwrap_or(0.0) + geo.origin[2];
        let a = area(&poly[0]) - poly[1..].iter().map(|h| -area(h)).sum::<f64>();
        total += a;
        let mut props = json!({ "kind": name.trim_end_matches('s'), "area_m2": a.round() });
        if class == 9 {
            props["surface_elev_m"] = json!((level * 100.0).round() / 100.0);
        } else {
            // deck length / width from the principal axis of its cells
            let n = pts.len().max(1) as f64;
            let (mx, mz) = (pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n);
            let (mut sxx, mut szz, mut sxz) = (0.0, 0.0, 0.0);
            for p in &pts {
                sxx += (p[0] - mx).powi(2);
                szz += (p[1] - mz).powi(2);
                sxz += (p[0] - mx) * (p[1] - mz);
            }
            let ang = 0.5 * (2.0 * sxz).atan2(sxx - szz);
            let (c, s) = (ang.cos(), ang.sin());
            let along = pts.iter().map(|p| (p[0] - mx) * c + (p[1] - mz) * s);
            let (amin, amax) = along.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
            let length = (amax - amin + CELL).max(CELL);
            let gh = ground.ground_bilinear(mx, mz) + geo.origin[2];
            props["deck_elev_m"] = json!((level * 100.0).round() / 100.0);
            props["clearance_m"] = json!(((level - gh) * 10.0).round() / 10.0);
            props["length_m"] = json!(length.round());
            props["width_m"] = json!(((a / length) * 10.0).round() / 10.0);
        }
        features.push(json!({ "type": "Feature", "properties": props, "geometry": polygon_geometry(geo, &poly) }));
    }
    let count = features.len();
    (geo.collection(name, features), count, total, m, cell_y)
}

// ---------------------------------------------------------------------------------------------
// Preview image

struct Canvas {
    g: Grid,
    w: usize,
    h: usize,
    rgb: Vec<[f32; 3]>,
}

impl Canvas {
    fn new(ground: &Raster, ortho: Option<&crate::appearance::Ortho>) -> Canvas {
        let span = (ground.w as f64 * ground.cell).max(ground.h as f64 * ground.cell);
        let px = (span / 2048.0).max(0.5);
        let g = Grid { x0: ground.x0, z0: ground.z0, cell: px, w: ((ground.w as f64 * ground.cell) / px).ceil() as usize, h: ((ground.h as f64 * ground.cell) / px).ceil() as usize };
        let mut rgb = vec![[0.18f32, 0.18, 0.18]; g.w * g.h];
        if let Some(o) = ortho {
            for j in 0..g.h {
                for i in 0..g.w {
                    let (x, z) = (g.x0 + (i as f64 + 0.5) * px, g.z0 + (j as f64 + 0.5) * px);
                    let (oi, oj) = (((x - o.x0) / o.px) as usize, ((z - o.z0) / o.px) as usize);
                    if oi < o.w && oj < o.h {
                        let c = o.rgb[oj * o.w + oi];
                        rgb[j * g.w + i] = [c[0] * 0.55, c[1] * 0.55, c[2] * 0.55];
                    }
                }
            }
        }
        Canvas { g, w: g.w, h: g.h, rgb }
    }

    fn put(&mut self, i: i64, j: i64, c: [u8; 3], a: f32) {
        if i < 0 || j < 0 || i as usize >= self.w || j as usize >= self.h {
            return;
        }
        let p = &mut self.rgb[j as usize * self.w + i as usize];
        for k in 0..3 {
            p[k] = p[k] * (1.0 - a) + c[k] as f32 / 255.0 * a;
        }
    }

    fn px(&self, p: [f64; 2]) -> (f64, f64) {
        ((p[0] - self.g.x0) / self.g.cell, (p[1] - self.g.z0) / self.g.cell)
    }

    fn mask(&mut self, m: &[bool], g: Grid, c: [u8; 3], a: f32) {
        for j in 0..self.h {
            for i in 0..self.w {
                let (x, z) = (self.g.x0 + (i as f64 + 0.5) * self.g.cell, self.g.z0 + (j as f64 + 0.5) * self.g.cell);
                if g.idx(x, z).is_some_and(|q| m[q]) {
                    self.put(i as i64, j as i64, c, a);
                }
            }
        }
    }

    fn line(&mut self, pts: &[[f64; 2]], c: [u8; 3]) {
        for s in pts.windows(2) {
            let (a, b) = (self.px(s[0]), self.px(s[1]));
            let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) * 2.0).ceil().max(1.0) as usize;
            for t in 0..=n {
                let f = t as f64 / n as f64;
                self.put((a.0 + (b.0 - a.0) * f) as i64, (a.1 + (b.1 - a.1) * f) as i64, c, 1.0);
            }
        }
    }

    fn outline(&mut self, ring: &[[f64; 2]], c: [u8; 3]) {
        let mut r = ring.to_vec();
        r.push(ring[0]);
        self.line(&r, c);
    }

    fn polygon(&mut self, ring: &[[f64; 2]], c: [u8; 3], a: f32) {
        let pr: Vec<(f64, f64)> = ring.iter().map(|p| self.px(*p)).collect();
        let (y0, y1) = pr.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        for j in y0.floor().max(0.0) as i64..=(y1.ceil() as i64).min(self.h as i64 - 1) {
            let y = j as f64 + 0.5;
            let mut xs = vec![];
            for k in 0..pr.len() {
                let (p, q) = (pr[k], pr[(k + 1) % pr.len()]);
                if (p.1 > y) != (q.1 > y) {
                    xs.push(p.0 + (y - p.1) / (q.1 - p.1) * (q.0 - p.0));
                }
            }
            xs.sort_by(f64::total_cmp);
            for s in xs.chunks_exact(2) {
                for i in s[0].round() as i64..s[1].round() as i64 {
                    self.put(i, j, c, a);
                }
            }
        }
    }

    fn disc(&mut self, p: [f64; 2], r: f64, c: [u8; 3], a: f32) {
        let (cx, cy) = self.px(p);
        let rr = (r / self.g.cell).max(1.0);
        for j in (cy - rr) as i64..=(cy + rr) as i64 {
            for i in (cx - rr) as i64..=(cx + rr) as i64 {
                if ((i as f64 + 0.5 - cx).powi(2) + (j as f64 + 0.5 - cy).powi(2)) <= rr * rr {
                    self.put(i, j, c, a);
                }
            }
        }
    }

    fn png(&self) -> Vec<u8> {
        let mut img = image::RgbImage::new(self.w as u32, self.h as u32);
        for (k, p) in self.rgb.iter().enumerate() {
            let c = p.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
            img.put_pixel((k % self.w) as u32, (k / self.w) as u32, image::Rgb(c));
        }
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).ok();
        out.into_inner()
    }
}

// ---------------------------------------------------------------------------------------------

/// The ground model with water bodies at their surface: inside the water mask the mean height
/// of the water returns, filled across cells without one from the nearest that has one and
/// smoothed, never below the ground. A river falls along its course, so one level per water
/// body would sink its upper reach under the banks.
fn water_surface(ground: &Raster, mask: &[bool], y: &[f32]) -> Vec<f32> {
    let (w, h) = (ground.w, ground.h);
    let mut s: Vec<f32> = (0..w * h).map(|k| if mask[k] { y[k] } else { f32::NAN }).collect();
    let mut queue: std::collections::VecDeque<usize> = (0..w * h).filter(|&k| mask[k] && !s[k].is_nan()).collect();
    while let Some(k) = queue.pop_front() {
        let (x, z) = (k % w, k / w);
        for nk in [(x > 0).then(|| k - 1), (x + 1 < w).then(|| k + 1), (z > 0).then(|| k - w), (z + 1 < h).then(|| k + w)].into_iter().flatten() {
            if mask[nk] && s[nk].is_nan() {
                s[nk] = s[k];
                queue.push_back(nk);
            }
        }
    }
    // 5 x 5 mean within the mask (waves and noise)
    let mut out = ground.ground.clone();
    for k in 0..w * h {
        if !mask[k] || s[k].is_nan() {
            continue;
        }
        let (x, z) = ((k % w) as i64, (k / w) as i64);
        let (mut sum, mut cnt) = (0f64, 0f64);
        for dz in -2..=2i64 {
            for dx in -2..=2i64 {
                let (i, j) = (x + dx, z + dz);
                if i >= 0 && j >= 0 && (i as usize) < w && (j as usize) < h {
                    let q = j as usize * w + i as usize;
                    if mask[q] && !s[q].is_nan() {
                        sum += s[q] as f64;
                        cnt += 1.0;
                    }
                }
            }
        }
        out[k] = out[k].max((sum / cnt) as f32);
    }
    out
}

pub fn run(opts: &ExtractOptions, out: &Path) -> Result<Extracted> {
    let t0 = std::time::Instant::now();
    let mut l = lidar::load(&opts.inputs, opts.epsg)?;
    let street = l.street.then(|| {
        let r = lidar::rasterize(&l.cloud, 0.25);
        crate::street::find(&mut l.cloud, &r)
    });
    let geo = Georef {
        origin: l.origin,
        tm: l.tm,
        latlon: opts.origin_latlon,
        epsg: l.epsg,
    };
    if !geo.wgs84() {
        eprintln!("warning: no georeference (pass --epsg or --origin LAT,LON): coordinates are written in the source grid");
    }
    let cloud = &l.cloud;
    let ground = lidar::rasterize(cloud, 1.0);
    let look = crate::appearance::look(cloud, &ground, 0.5);
    let mut canvas = Canvas::new(&ground, Some(&look.ortho));

    let (water, n_water, water_m2, water_mask, water_y) = class_layer(
        cloud,
        &ground,
        &geo,
        9,
        "water",
        50.0,
        &mut canvas,
        [60, 140, 230],
    );
    eprintln!("extract: {n_water} water bodies, {:.0} m²", water_m2);
    let roads = road_layers(cloud, &ground, &geo, &mut canvas);
    eprintln!(
        "extract: roads {:.2} km of centre line in {} segments, {:.0} m² road surface, {} paved areas {:.0} m² (asphalt intensity < {:.2})",
        roads.length_m / 1000.0,
        roads.segments,
        roads.road_m2,
        roads.paved,
        roads.paved_m2,
        roads.threshold
    );
    let (bridges, n_bridges, _, _, _) = class_layer(
        cloud,
        &ground,
        &geo,
        17,
        "bridges",
        10.0,
        &mut canvas,
        [220, 80, 220],
    );
    eprintln!("extract: {n_bridges} bridges");
    let rec = if l.street { reconstruct::Reconstruction::default() } else { reconstruct::reconstruct(cloud, &Default::default()) };
    let (buildings, building_parts, footprint) = buildings(&rec, cloud, &geo, &mut canvas);
    eprintln!(
        "extract: {} buildings, {:.0} m² of footprint",
        rec.buildings.len(),
        footprint
    );
    if std::env::var("MPT_DEBUG").is_ok() {
        eprintln!("debug: building outlines [not rectilinear, area moved, far corner, straightened, rectilinear] {:?}", REG.iter().map(|a| a.load(std::sync::atomic::Ordering::Relaxed)).collect::<Vec<_>>());
    }
    let tree_list = street.as_ref().map_or_else(|| trees::detect(cloud, &ground), |s| s.trees.clone());
    let mut tree_fc = tree_layer(&tree_list, &ground, &geo, &mut canvas);
    if let (Some(s), Some(f)) = (&street, tree_fc["features"].as_array_mut()) {
        for (f, d) in f.iter_mut().zip(&s.trunks) {
            f["properties"]["trunk_diameter"] = json!((d * 100.0).round() / 100.0);
        }
    }
    eprintln!("extract: {} trees", tree_list.len());

    let heights: Vec<f64> = rec.buildings.iter().map(|b| b.height).collect();
    let mut roof_types = std::collections::BTreeMap::<String, usize>::new();
    for b in &rec.buildings {
        *roof_types.entry(b.roof_type.clone()).or_default() += 1;
    }
    let (ext_w, ext_h) = (ground.w as f64 * ground.cell, ground.h as f64 * ground.cell);
    // the local frame, as a tileset of the same files has it (`mpt lidar`), so viewers can lay the
    // layers over the 3D scene; and the ground model the layers drape on
    let frame = lidar::crs(l.origin, l.epsg, l.tm, opts.origin_latlon);
    let surface = water_surface(&ground, &water_mask, &water_y);
    let dem: Vec<u8> = surface
        .iter()
        .flat_map(|&v| ((v as f64 + l.origin[2]) as f32).to_le_bytes())
        .collect();
    let summary = json!({
        "format": "mpt-gis",
        "version": 1,
        "name": opts.name,
        "georeferenced": geo.wgs84(),
        "crs": if geo.wgs84() { "EPSG:4326 (WGS84 lon/lat)".to_string() } else { l.epsg.map_or("unknown grid".into(), |e| format!("EPSG:{e}")) },
        "source_epsg": l.epsg,
        "extent_m": [ext_w.round(), ext_h.round()],
        "points": cloud.pos.len(),
        "layers": {
            "buildings": { "file": "buildings.geojson", "count": rec.buildings.len(), "footprint_m2": footprint.round(),
                "height_m": { "max": (heights.iter().copied().fold(0.0, f64::max) * 10.0).round() / 10.0, "mean": if heights.is_empty() { 0.0 } else { ((heights.iter().sum::<f64>() / heights.len() as f64) * 10.0).round() / 10.0 } },
                "roof_types": roof_types },
            "building_parts": { "file": "building_parts.geojson", "count": building_parts["features"].as_array().map_or(0, Vec::len) },
            "trees": { "file": "trees.geojson", "count": tree_list.len() },
            "roads": { "file": "roads.geojson", "road_m2": roads.road_m2.round(), "paved_areas": roads.paved, "paved_m2": roads.paved_m2.round(), "asphalt_threshold": (roads.threshold as f64 * 100.0).round() / 100.0 },
            "road_centerlines": { "file": "road_centerlines.geojson", "segments": roads.segments, "length_km": (roads.length_m / 10.0).round() / 100.0 },
            "water": { "file": "water.geojson", "count": n_water, "area_m2": water_m2.round() },
            "bridges": { "file": "bridges.geojson", "count": n_bridges },
        },
        "frame": frame,
        "dem": {
            "file": "dem.f32",
            "format": "float32 little-endian, row-major, first row north; ground elevation in metres (source vertical datum), sampled at cell centres; over water, the water surface",
            "cell_m": ground.cell,
            "width": ground.w,
            "height": ground.h,
            "local_x0": ground.x0,
            "local_z0": ground.z0,
            "source_west": l.origin[0] + ground.x0,
            "source_north": l.origin[1] - ground.z0,
        },
        "preview": "preview.png",
        "notes": "Roads come from ground-return intensity and smoothness (ASPRS class 11 when present); water and bridges from the supplier's classes 9 and 17. Check before using for surveying.",
    });
    let ex = Extracted {
        buildings,
        building_parts,
        trees: tree_fc,
        roads: roads.roads,
        centerlines: roads.centerlines,
        water,
        bridges,
        summary,
        preview: canvas.png(),
    };
    std::fs::create_dir_all(out)?;
    for (name, v) in [
        ("buildings.geojson", &ex.buildings),
        ("building_parts.geojson", &ex.building_parts),
        ("trees.geojson", &ex.trees),
        ("roads.geojson", &ex.roads),
        ("road_centerlines.geojson", &ex.centerlines),
        ("water.geojson", &ex.water),
        ("bridges.geojson", &ex.bridges),
    ] {
        std::fs::write(out.join(name), serde_json::to_vec(v)?)?;
    }
    std::fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&ex.summary)?,
    )?;
    if let Some(s) = &street {
        for (name, v) in ["facades.geojson", "poles.geojson"].iter().zip(crate::street::geojson(s, |x, z| json!(geo.coord(x, z)))) {
            std::fs::write(out.join(name), serde_json::to_vec(&v)?)?;
        }
    }
    std::fs::write(out.join("preview.png"), &ex.preview)?;
    std::fs::write(out.join("dem.f32"), &dem)?;
    eprintln!(
        "extract: done in {:.1}s -> {}",
        t0.elapsed().as_secs_f64(),
        out.display()
    );
    Ok(ex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_that_meet_are_found() {
        let sq = |x: f64, y: f64, d: f64| vec![[x, y], [x + d, y], [x + d, y + d], [x, y + d]];
        let outer = sq(0.0, 0.0, 10.0);
        assert!(!rings_cross(&sq(2.0, 2.0, 3.0), &outer));
        assert!(rings_cross(&sq(8.0, 2.0, 3.0), &outer), "across a wall");
        assert!(rings_cross(&sq(0.0, 2.0, 3.0), &outer), "along a wall");
    }

    #[test]
    fn traces_square_with_hole_ccw() {
        let (w, h) = (6, 6);
        let mut m = vec![false; w * h];
        for j in 1..5 {
            for i in 1..5 {
                m[j * w + i] = !(i == 2 && j == 2 || i == 3 && j == 2 || i == 2 && j == 3 || i == 3 && j == 3);
            }
        }
        let g = Grid { x0: 0.0, z0: 0.0, cell: 1.0, w, h };
        let p = polygons(&m, g, 0.1, 0.5);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].len(), 2, "outer + hole");
        assert!((area(&p[0][0]) - 16.0).abs() < 1e-9);
        assert!((area(&p[0][1]) + 4.0).abs() < 1e-9);
        assert_eq!(p[0][0].len(), 4, "simplified to a square");
    }

    #[test]
    fn skeleton_of_a_bar_is_a_line() {
        let (w, h) = (40, 9);
        let mut m = vec![false; w * h];
        for j in 2..7 {
            for i in 2..38 {
                m[j * w + i] = true;
            }
        }
        let s = thin(&m, w, h);
        let lines = centre_chains(&s, w, h, 4.0, 4.0);
        assert_eq!(lines.len(), 1, "one line, no spurs");
        let longest = lines[0].pts.len();
        assert!(longest >= 28, "{longest}");
        let d = distance(&m, w, h);
        assert!((d[4 * w + 20] - 3.0).abs() < 0.01);
    }

    #[test]
    fn t_junction_is_three_lines_and_staircase_corners_are_not_junctions() {
        // a horizontal bar with a vertical bar off its middle, the vertical one slightly slanted
        let (w, h) = (80, 60);
        let mut m = vec![false; w * h];
        for j in 8..13 {
            for i in 4..76 {
                m[j * w + i] = true;
            }
        }
        for j in 10..56 {
            let off = j / 9;
            for i in 38 + off..43 + off {
                m[j * w + i] = true;
            }
        }
        let s = thin(&m, w, h);
        let lines = centre_chains(&s, w, h, 6.0, 6.0);
        assert_eq!(lines.len(), 3, "{:?}", lines.iter().map(|l| l.pts.len()).collect::<Vec<_>>());
        // all three meet at one point
        let ends: Vec<[f64; 2]> = lines.iter().flat_map(|l| [l.pts[0], *l.pts.last().unwrap()]).collect();
        let shared = ends.iter().filter(|e| ends.iter().filter(|f| (e[0] - f[0]).abs() < 1e-9 && (e[1] - f[1]).abs() < 1e-9).count() == 3).count();
        assert_eq!(shared, 3);
    }

    #[test]
    fn bridges_a_gap_ahead_but_not_sideways() {
        let line = |x0: f64, x1: f64, z: f64| -> Vec<[f64; 2]> { (0..=((x1 - x0) as usize)).map(|k| [x0 + k as f64, z]).collect() };
        // a street broken by 8 m, and a parallel street 10 m to the side
        let mut ls = vec![(line(0.0, 40.0, 0.0), 6.0), (line(48.0, 90.0, 0.0), 6.0), (line(0.0, 30.0, 10.0), 6.0)];
        bridge_gaps(&mut ls, 15.0);
        assert_eq!(*ls[0].0.last().unwrap(), [48.0, 0.0], "gap closed forward");
        assert_eq!(ls[2].0.len(), 31, "side street untouched");
    }

    #[test]
    fn straightens_a_stepped_rotated_rectangle() {
        // a 12 x 8 rectangle at 30°, with raster-like steps and a cut corner
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let local = [[0.0, 0.0], [5.0, 0.0], [5.0, 0.3], [11.0, 0.3], [12.0, 1.2], [12.0, 8.0], [6.0, 8.0], [6.0, 7.7], [0.0, 7.7]];
        let ring: Vec<[f64; 2]> = local.iter().map(|p: &[f64; 2]| [p[0] * c - p[1] * s, p[0] * s + p[1] * c]).collect();
        let r = regularize(&ring);
        assert_eq!(r.len(), 4, "{r:?}");
        for k in 0..4 {
            let (a, b, d) = (r[(k + 3) % 4], r[k], r[(k + 1) % 4]);
            let dot = (a[0] - b[0]) * (d[0] - b[0]) + (a[1] - b[1]) * (d[1] - b[1]);
            assert!(dot.abs() < 1e-6, "right angle at {k}");
        }
        assert!(((area(&r) / area(&ring)) - 1.0).abs() < 0.05);
        // a circle-ish outline is left alone
        let round: Vec<[f64; 2]> = (0..16).map(|k| { let t = k as f64 / 16.0 * std::f64::consts::TAU; [5.0 * t.cos(), 5.0 * t.sin()] }).collect();
        assert_eq!(regularize(&round), round);
    }

    #[test]
    fn rectilinear_footprint_of_a_rotated_l_shape() {
        // an L (12 x 6 plus 7 x 4, 100 m²) turned by 25°, as roof triangles
        let (c, s) = (25f64.to_radians().cos(), 25f64.to_radians().sin());
        let rot = |p: [f64; 2]| [p[0] * c - p[1] * s, p[0] * s + p[1] * c];
        let quad = |x0: f64, z0: f64, x1: f64, z1: f64| {
            let (a, b, cc, d) = (rot([x0, z0]), rot([x1, z0]), rot([x1, z1]), rot([x0, z1]));
            [[a, b, cc], [a, cc, d]]
        };
        let mut tris = vec![];
        tris.extend(quad(0.0, 0.0, 12.0, 6.0));
        tris.extend(quad(0.0, 6.0, 7.0, 10.0));
        let outline: Vec<[f64; 2]> = [
            [0.0, 0.0],
            [12.0, 0.0],
            [12.0, 6.0],
            [7.0, 6.0],
            [7.0, 10.0],
            [0.0, 10.0],
        ]
        .map(rot)
        .to_vec();
        let axis = main_axis(&outline);
        assert!(
            (axis - 25f64.to_radians()).abs() < 0.01,
            "{}",
            axis.to_degrees()
        );
        let found = rectilinear(&tris, axis, &[1.0, 2.0]);
        assert!(found.len() >= 2);
        for r in &found {
            assert_eq!(r.len(), 6, "{r:?}");
            assert!((area(r).abs() / 100.0 - 1.0).abs() < 0.04, "{}", area(r));
        }
    }

    #[test]
    fn a_wall_off_the_axes_stays_one_straight_edge() {
        // a 10 x 10 square with one corner cut at 45°: the cut is traced as a staircase
        let p = [
            [0.0, 0.0],
            [6.0, 0.0],
            [10.0, 4.0],
            [10.0, 10.0],
            [0.0, 10.0],
        ];
        let tris = [[p[0], p[1], p[2]], [p[0], p[2], p[3]], [p[0], p[3], p[4]]];
        let found = rectilinear(&tris, 0.0, &[1.0]);
        assert_eq!(found.len(), 2, "plain and straightened");
        let r = found.iter().min_by_key(|r| r.len()).unwrap();
        assert_eq!(r.len(), 5, "{r:?}");
        assert!((area(r).abs() / 92.0 - 1.0).abs() < 0.04, "{}", area(r));
    }

    #[test]
    fn georef_tm_round_trip() {
        let tm = geo::Tm::for_epsg(2193).unwrap();
        let (e, n) = tm.forward(-37.388, 174.727);
        let g = Georef { origin: [e, n, 0.0], tm: Some(tm), latlon: None, epsg: Some(2193) };
        let c = g.coord(100.0, -100.0);
        let (lat, lon) = tm.inverse(e + 100.0, n + 100.0);
        assert!((c[0] - lon).abs() < 1e-6 && (c[1] - lat).abs() < 1e-6);
        assert!(c[1] > -37.388, "north of the origin");
    }
}
