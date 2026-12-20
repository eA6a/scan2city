//! Airborne LiDAR -> 3D building models ("reverse engineering" buildings from point clouds).
//!
//! Per building (connected class-6 region):
//! 1. orientation from the minimum-area rectangle of its points; everything below works in a grid
//!    rotated to it, so rectilinear walls follow grid lines instead of stair-stepping;
//! 2. footprint mask: occupied cells, morphological closing, small holes filled, sub-cell wall
//!    positions estimated from the outermost points of each wall line;
//! 3. roof planes by sequential RANSAC + least squares, a plane label per cell (majority vote,
//!    gap filling, mode filter, tiny regions merged);
//! 4. plane adjacency: neighbouring planes that meet at a ridge (convex: lower envelope) or a
//!    valley (concave: upper envelope) are joined exactly at their intersection; the others are
//!    separated by vertical step walls;
//! 5. a closed mesh - roof, step walls, outer walls down to the local ground, floor - simplified
//!    without moving vertices (planar regions collapse to a few triangles) and flat shaded.
//! Like any airborne survey this sees roofs and ground, not what is under overhangs (2.5D).

use crate::lidar::{rasterize, Cloud, Raster};
use crate::mesh::MeshData;
use mpt_format::*;
use std::collections::{HashMap, VecDeque};

/// How far the walls reach below the terrain (m): hides the seam where the terrain mesh, simplified
/// within its own tolerance, rises or dips against a wall.
const FOOTING: f64 = 0.4;

#[derive(Debug, Clone)]
pub struct ReconOptions {
    /// Grid cell in metres (0 = from the point spacing).
    pub cell: f64,
    /// RANSAC inlier distance in metres (about 3x the vertical noise).
    pub tolerance: f64,
    /// Smallest building footprint kept, m².
    pub min_area: f64,
    /// Height jump between neighbouring roof planes that becomes a vertical wall, metres.
    pub step: f64,
    /// Minimum height above ground of building points, metres.
    pub min_height: f64,
    /// One line per building on stderr.
    pub verbose: bool,
}

impl Default for ReconOptions {
    fn default() -> Self {
        ReconOptions { cell: 0.0, tolerance: 0.15, min_area: 10.0, step: 0.5, min_height: 2.0, verbose: false }
    }
}

/// What was reconstructed for one building (feature `id` of the mesh).
#[derive(Debug, Clone, serde::Serialize)]
pub struct BuildingInfo {
    pub id: u32,
    pub points: usize,
    /// ground level at the footprint, local frame metres
    pub base: f64,
    /// highest roof point above `base`
    pub height: f64,
    pub footprint_m2: f64,
    pub roof_planes: usize,
    pub roof_type: String,
    /// rotation of the building grid from east, degrees
    pub orientation_deg: f64,
    pub center: [f64; 2],
    pub cell: f64,
    pub triangles: usize,
    /// the fitted roof planes, largest first by area (input to `lod2_fit`)
    pub planes: Vec<RoofPlane>,
    /// adjacent planes that meet without a step: (plane, plane, ridge (convex) or valley)
    pub joins: Vec<(usize, usize, bool)>,
}

/// One fitted roof plane, summarised over the cells labelled with it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RoofPlane {
    pub slope_deg: f64,
    /// azimuth the plane faces (downhill), degrees clockwise from north
    pub aspect_deg: f64,
    pub area_m2: f64,
    /// lowest and highest point of the plane over its cells, above `base`
    pub low: f64,
    pub high: f64,
    /// RMS distance (vertical) of its points from the plane, m
    pub rmse: f64,
    pub points: usize,
}

#[derive(Default)]
pub struct Reconstruction {
    /// material 0 walls, 1 roofs; feature id per building
    pub mesh: MeshData,
    pub buildings: Vec<BuildingInfo>,
}

pub fn materials() -> Vec<Material> {
    vec![
        Material { name: "walls".into(), base_color: [0.93, 0.89, 0.83, 1.0], roughness: 0.9, ..Default::default() },
        Material { name: "roofs".into(), base_color: [0.74, 0.62, 0.55, 1.0], roughness: 0.8, ..Default::default() },
    ]
}

/// ASPRS classes that are never building points when a cloud has no class 6.
fn never_building(c: u8) -> bool {
    matches!(c, 2 | 3 | 4 | 5 | 7 | 9 | 18)
}

pub fn reconstruct(cloud: &Cloud, o: &ReconOptions) -> Reconstruction {
    let mut rec = Reconstruction { mesh: MeshData { materials: materials(), ..Default::default() }, buildings: vec![] };
    if cloud.pos.is_empty() {
        return rec;
    }
    let ground = rasterize(cloud, 1.0);
    let has6 = cloud.class.iter().any(|&c| c == 6);
    let cand: Vec<u32> = (0..cloud.pos.len() as u32)
        .filter(|&i| {
            let (p, c) = (cloud.pos[i as usize], cloud.class[i as usize]);
            (if has6 { c == 6 } else { !never_building(c) }) && p[1] as f64 > ground.ground_at(p[0] as f64, p[2] as f64) + o.min_height
        })
        .collect();
    if cand.is_empty() {
        return rec;
    }
    // returns near the ground: evidence that a gap in a roof is open (a tree over a roof is not)
    let is_cand = {
        let mut v = vec![false; cloud.pos.len()];
        for &i in &cand {
            v[i as usize] = true;
        }
        v
    };
    // (indices: a city has tens of millions of them)
    let others: Vec<u32> = (0..cloud.pos.len())
        .filter(|&i| !is_cand[i] && (cloud.pos[i][1] as f64) < ground.ground_at(cloud.pos[i][0] as f64, cloud.pos[i][2] as f64) + o.min_height)
        .map(|i| i as u32)
        .collect();
    drop(is_cand);
    let at_f64 = |i: u32| cloud.pos[i as usize].map(|v| v as f64);

    // point spacing -> grid cell
    let occupied: std::collections::HashSet<(i64, i64)> = cand.iter().map(|&i| (cloud.pos[i as usize][0].floor() as i64, cloud.pos[i as usize][2].floor() as i64)).collect();
    let spacing = (occupied.len() as f64 / cand.len() as f64).sqrt();
    let cell = if o.cell > 0.0 { o.cell } else { (spacing * 1.5).clamp(0.25, 2.0) };

    // world-aligned mask -> connected buildings
    let (mut x0, mut z0, mut x1, mut z1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &i in &cand {
        let p = cloud.pos[i as usize];
        x0 = x0.min(p[0] as f64);
        z0 = z0.min(p[2] as f64);
        x1 = x1.max(p[0] as f64);
        z1 = z1.max(p[2] as f64);
    }
    let (gx, gz) = (x0 - 2.0 * cell, z0 - 2.0 * cell);
    let w = ((x1 - gx) / cell).ceil() as usize + 3;
    let h = ((z1 - gz) / cell).ceil() as usize + 3;
    let cell_of = |p: [f32; 3]| ((p[2] as f64 - gz) / cell) as usize * w + ((p[0] as f64 - gx) / cell) as usize;
    let mut mask = vec![false; w * h];
    for &i in &cand {
        mask[cell_of(cloud.pos[i as usize])] = true;
    }
    let mut other = vec![false; w * h];
    for p in others.iter().map(|&i| at_f64(i)) {
        let (x, z) = ((p[0] - gx) / cell, (p[2] - gz) / cell);
        if x >= 0.0 && z >= 0.0 && (x as usize) < w && (z as usize) < h {
            other[z as usize * w + x as usize] = true;
        }
    }
    let mask = footprint(&mask, &other, w, h);
    let (comp, n) = components(&mask, w, h);
    let mut members: Vec<Vec<u32>> = vec![vec![]; n];
    for &i in &cand {
        let c = comp[cell_of(cloud.pos[i as usize])];
        if c != u32::MAX {
            members[c as usize].push(i);
        }
    }
    // near-ground returns bucketed on a coarse grid, so each building reads only its own area
    const BUCKET: f64 = 16.0;
    let (bw, bh) = (((w as f64 * cell) / BUCKET).ceil() as usize + 1, ((h as f64 * cell) / BUCKET).ceil() as usize + 1);
    let bucket_of = |x: f64, z: f64| -> Option<usize> {
        let (bx, bz) = ((x - gx) / BUCKET, (z - gz) / BUCKET);
        (bx >= 0.0 && bz >= 0.0 && (bx as usize) < bw && (bz as usize) < bh).then(|| bz as usize * bw + bx as usize)
    };
    let mut buckets: Vec<Vec<u32>> = vec![vec![]; bw * bh];
    for &i in &others {
        let p = cloud.pos[i as usize];
        if let Some(b) = bucket_of(p[0] as f64, p[2] as f64) {
            buckets[b].push(i);
        }
    }
    let mut order: Vec<usize> = (0..n).filter(|&c| (members[c].len() as f64) * spacing * spacing >= o.min_area * 0.5).collect();
    order.sort_by_key(|&c| std::cmp::Reverse(members[c].len()));
    use rayon::prelude::*;
    let built: Vec<_> = order
        .par_iter()
        .flat_map_iter(|&c| {
            let pts: Vec<[f64; 3]> = members[c].iter().map(|&i| cloud.pos[i as usize].map(|v| v as f64)).collect();
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in &pts {
                lo = [lo[0].min(p[0]), lo[1].min(p[2])];
                hi = [hi[0].max(p[0]), hi[1].max(p[2])];
            }
            let pad = 2.0 * cell;
            let (b0, b1) = (bucket_of(lo[0] - pad, lo[1] - pad).unwrap_or(0), bucket_of(hi[0] + pad, hi[1] + pad).unwrap_or(bw * bh - 1));
            let mut near = vec![];
            for bz in b0 / bw..=b1 / bw {
                for bx in b0 % bw..=b1 % bw {
                    near.extend(buckets[bz * bw + bx].iter().map(|&i| at_f64(i)));
                }
            }
            // the component index seeds RANSAC, so the result does not depend on thread timing
            let (mut parts, mut done) = (vec![pts], vec![]);
            while let Some(pts) = parts.pop() {
                done.extend(building(&pts, &near, &ground, cell, o, c as u32, &mut parts));
            }
            done
        })
        .collect();
    for (pos, idx, mut info) in built {
        let id = rec.buildings.len() as u32;
        info.id = id;
        if o.verbose {
            eprintln!(
                "building {id}: {} points, {:.0} m², {:.1} m tall, {} roof planes ({}), {} triangles",
                info.points, info.footprint_m2, info.height, info.roof_planes, info.roof_type, info.triangles
            );
        }
        let nrm = flat_normals(&pos, &idx);
        // roofs: faces that look up
        let (mut walls, mut roofs) = (vec![], vec![]);
        for t in idx.chunks_exact(3) {
            if nrm[t[0] as usize][1] > 0.25 {
                roofs.extend_from_slice(t)
            } else {
                walls.extend_from_slice(t)
            }
        }
        rec.mesh.push(0, &pos, Some(&nrm), None, None, Some(id), &walls);
        rec.mesh.push(1, &[], None, None, None, Some(id), &[]);
        // push() offsets indices by the vertices already there: add roofs against the same vertices
        let base = (rec.mesh.pos.len() - pos.len()) as u32;
        let g = rec.mesh.groups.iter_mut().find(|(m, _)| *m == 1).unwrap();
        g.1.extend(roofs.iter().map(|i| i + base));
        rec.buildings.push(info);
    }
    rec.mesh.groups.retain(|(_, g)| !g.is_empty());
    rec.mesh.features = feature_table(&rec.buildings);
    rec
}

pub fn feature_table(b: &[BuildingInfo]) -> FeatureTable {
    FeatureTable {
        count: b.len(),
        columns: vec![
            Column { name: "class".into(), values: ColumnValues::Str(vec![Some("building".into()); b.len()]) },
            Column { name: "height".into(), values: ColumnValues::F64(b.iter().map(|b| Some((b.height * 100.0).round() / 100.0)).collect()) },
            Column { name: "footprint_m2".into(), values: ColumnValues::F64(b.iter().map(|b| Some(b.footprint_m2.round())).collect()) },
            Column { name: "roof_type".into(), values: ColumnValues::Str(b.iter().map(|b| Some(b.roof_type.clone())).collect()) },
            Column { name: "roof_planes".into(), values: ColumnValues::I64(b.iter().map(|b| Some(b.roof_planes as i64)).collect()) },
            Column { name: "lidar_points".into(), values: ColumnValues::I64(b.iter().map(|b| Some(b.points as i64)).collect()) },
        ],
    }
}

// ---------------------------------------------------------------------------------------------
// Grid helpers

/// Morphological closing with a 3x3 square (fills one-cell gaps between scan lines).
fn close(mask: &[bool], w: usize, h: usize) -> Vec<bool> {
    let dil: Vec<bool> = (0..w * h)
        .map(|k| {
            let (x, z) = ((k % w) as i64, (k / w) as i64);
            (-1..=1).any(|dz| (-1..=1).any(|dx| at(mask, w, h, x + dx, z + dz)))
        })
        .collect();
    (0..w * h)
        .map(|k| {
            let (x, z) = ((k % w) as i64, (k / w) as i64);
            // outside the grid counts as set, so the border does not erode
            (-1..=1).all(|dz| (-1..=1).all(|dx| x + dx < 0 || z + dz < 0 || x + dx >= w as i64 || z + dz >= h as i64 || dil[((z + dz) as usize) * w + (x + dx) as usize]))
        })
        .collect()
}

/// Building cells from cells with building returns: closing bridges cells the pulses missed (but
/// not cells where the ground was measured, such as pergola gaps), opening removes thin walls.
fn footprint(occupied: &[bool], ground_seen: &[bool], w: usize, h: usize) -> Vec<bool> {
    let closed: Vec<bool> = close(occupied, w, h).iter().enumerate().map(|(k, &c)| c && (occupied[k] || !ground_seen[k])).collect();
    open(&closed, w, h)
}

/// Morphological opening (3x3): removes parts narrower than three cells, such as garden and
/// compound walls, which are not buildings but would join neighbouring buildings into one.
fn open(mask: &[bool], w: usize, h: usize) -> Vec<bool> {
    let ero: Vec<bool> = (0..w * h)
        .map(|k| {
            let (x, z) = ((k % w) as i64, (k / w) as i64);
            (-1..=1).all(|dz| (-1..=1).all(|dx| at(mask, w, h, x + dx, z + dz)))
        })
        .collect();
    (0..w * h)
        .map(|k| {
            let (x, z) = ((k % w) as i64, (k / w) as i64);
            mask[k] && (-1..=1).any(|dz| (-1..=1).any(|dx| at(&ero, w, h, x + dx, z + dz)))
        })
        .collect()
}

fn at(mask: &[bool], w: usize, h: usize, x: i64, z: i64) -> bool {
    x >= 0 && z >= 0 && (x as usize) < w && (z as usize) < h && mask[z as usize * w + x as usize]
}

/// 4-connected components of the set cells: (component per cell or u32::MAX, count).
pub(crate) fn components(mask: &[bool], w: usize, h: usize) -> (Vec<u32>, usize) {
    let mut comp = vec![u32::MAX; w * h];
    let mut n = 0u32;
    let mut q = VecDeque::new();
    for s in 0..w * h {
        if !mask[s] || comp[s] != u32::MAX {
            continue;
        }
        comp[s] = n;
        q.push_back(s);
        while let Some(k) = q.pop_front() {
            let (x, z) = (k % w, k / w);
            let mut go = |nk: usize| {
                if mask[nk] && comp[nk] == u32::MAX {
                    comp[nk] = n;
                    q.push_back(nk);
                }
            };
            if x > 0 {
                go(k - 1)
            }
            if x + 1 < w {
                go(k + 1)
            }
            if z > 0 {
                go(k - w)
            }
            if z + 1 < h {
                go(k + w)
            }
        }
        n += 1;
    }
    (comp, n as usize)
}

// ---------------------------------------------------------------------------------------------
// Planes

/// Roof plane `y = a u + b v + d` in the building's rotated frame.
#[derive(Debug, Clone, Copy)]
struct Plane {
    a: f64,
    b: f64,
    d: f64,
}

impl Plane {
    fn at(&self, u: f64, v: f64) -> f64 {
        self.a * u + self.b * v + self.d
    }
    fn slope_deg(&self) -> f64 {
        (self.a * self.a + self.b * self.b).sqrt().atan().to_degrees()
    }
}

/// Least-squares plane through points (u, y, v) (relative to `c` for conditioning).
fn fit(pts: &[[f64; 3]], idx: &[u32], c: [f64; 3]) -> Option<Plane> {
    let mut m = [[0f64; 3]; 3];
    let mut r = [0f64; 3];
    for &i in idx {
        let p = pts[i as usize];
        let (u, y, v) = (p[0] - c[0], p[1] - c[1], p[2] - c[2]);
        let row = [u, v, 1.0];
        for a in 0..3 {
            for b in 0..3 {
                m[a][b] += row[a] * row[b];
            }
            r[a] += row[a] * y;
        }
    }
    let s = solve3(m, r)?;
    Some(Plane { a: s[0], b: s[1], d: s[2] + c[1] - s[0] * c[0] - s[1] * c[2] })
}

fn solve3(m: [[f64; 3]; 3], r: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: &[[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(&m);
    if d.abs() < 1e-12 {
        return None;
    }
    let mut out = [0f64; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let mut mk = m;
        for row in 0..3 {
            mk[row][k] = r[row];
        }
        *o = det(&mk) / d;
    }
    Some(out)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Sequential RANSAC: planes ordered by support.
fn find_planes(pts: &[[f64; 3]], tol: f64, min_support: usize, seed: u64) -> Vec<Plane> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
    let mut rest: Vec<u32> = (0..pts.len() as u32).collect();
    let mut planes = vec![];
    while rest.len() >= min_support.max(3) && planes.len() < 16 {
        // score on a subsample, refine on everything
        let sample: Vec<u32> = if rest.len() > 3000 { (0..3000).map(|_| rest[rng.below(rest.len())]).collect() } else { rest.clone() };
        let mut best: Option<(usize, Plane)> = None;
        for _ in 0..400 {
            let [a, b, c] = [rest[rng.below(rest.len())], rest[rng.below(rest.len())], rest[rng.below(rest.len())]];
            if a == b || b == c || a == c {
                continue;
            }
            let Some(p) = fit(pts, &[a, b, c], pts[a as usize]) else {
                continue;
            };
            if p.slope_deg() > 70.0 {
                continue; // walls and noise, not roofs
            }
            let score = sample.iter().filter(|&&i| (pts[i as usize][1] - p.at(pts[i as usize][0], pts[i as usize][2])).abs() < tol).count();
            if best.as_ref().map_or(true, |(s, _)| score > *s) {
                best = Some((score, p));
            }
        }
        let Some((_, mut p)) = best else { break };
        let mut inl: Vec<u32> = vec![];
        for _ in 0..3 {
            inl = rest.iter().copied().filter(|&i| (pts[i as usize][1] - p.at(pts[i as usize][0], pts[i as usize][2])).abs() < tol).collect();
            if inl.len() < 3 {
                break;
            }
            let c = pts[inl[0] as usize];
            match fit(pts, &inl, c) {
                Some(q) if q.slope_deg() <= 70.0 => p = q,
                _ => break,
            }
        }
        if inl.len() < min_support {
            break;
        }
        let keep: std::collections::HashSet<u32> = inl.into_iter().collect();
        rest.retain(|i| !keep.contains(i));
        planes.push(p);
    }
    planes
}

/// Orientation (radians, [0, π/2)) of the minimum-area rectangle around the points (x, z).
fn orientation(pts: &[[f64; 3]]) -> f64 {
    let mut p: Vec<[f64; 2]> = pts.iter().map(|q| [q[0], q[2]]).collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return 0.0;
    }
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut hull: Vec<[f64; 2]> = vec![];
    for pass in 0..2 {
        let start = hull.len();
        let it: Box<dyn Iterator<Item = &[f64; 2]>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &q in it {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], q) <= 0.0 {
                hull.pop();
            }
            hull.push(q);
        }
        hull.pop();
    }
    let mut best = (f64::MAX, 0.0);
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let t = (b[1] - a[1]).atan2(b[0] - a[0]).rem_euclid(std::f64::consts::FRAC_PI_2);
        let (c, s) = (t.cos(), t.sin());
        let (mut u0, mut u1, mut v0, mut v1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for q in &hull {
            let (u, v) = (q[0] * c + q[1] * s, -q[0] * s + q[1] * c);
            u0 = u0.min(u);
            u1 = u1.max(u);
            v0 = v0.min(v);
            v1 = v1.max(v);
        }
        let area = (u1 - u0) * (v1 - v0);
        if area < best.0 - 1e-9 {
            best = (area, t);
        }
    }
    best.1
}

// ---------------------------------------------------------------------------------------------
// One building

#[derive(Clone, Copy, PartialEq)]
enum Join {
    Ridge,  // convex: lower envelope
    Valley, // concave: upper envelope
}

fn building(world: &[[f64; 3]], others: &[[f64; 3]], ground: &Raster, cell: f64, o: &ReconOptions, id: u32, rest: &mut Vec<Vec<[f64; 3]>>) -> Option<(Vec<[f64; 3]>, Vec<u32>, BuildingInfo)> {
    let theta = orientation(world);
    let (cs, sn) = (theta.cos(), theta.sin());
    let to_world = |u: f64, v: f64| (u * cs - v * sn, u * sn + v * cs);
    // (u, y, v): rotated frame
    let pts: Vec<[f64; 3]> = world.iter().map(|p| [p[0] * cs + p[2] * sn, p[1], -p[0] * sn + p[2] * cs]).collect();
    let (mut u_min, mut v_min, mut u_max, mut v_max) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &pts {
        u_min = u_min.min(p[0]);
        u_max = u_max.max(p[0]);
        v_min = v_min.min(p[2]);
        v_max = v_max.max(p[2]);
    }
    let (u0, v0) = (u_min - 2.0 * cell, v_min - 2.0 * cell);
    let w = ((u_max - u0) / cell).ceil() as usize + 3;
    let h = ((v_max - v0) / cell).ceil() as usize + 3;
    let mut cells: Vec<Vec<u32>> = vec![vec![]; w * h];
    for (i, p) in pts.iter().enumerate() {
        let (x, z) = (((p[0] - u0) / cell) as usize, ((p[2] - v0) / cell) as usize);
        cells[z * w + x].push(i as u32);
    }

    // returns of other classes per cell (rotated frame)
    let mut other = vec![false; w * h];
    let (mut wb0, mut wb1) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in world {
        wb0 = [wb0[0].min(p[0]), wb0[1].min(p[2])];
        wb1 = [wb1[0].max(p[0]), wb1[1].max(p[2])];
    }
    let pad = 2.0 * cell;
    for p in others {
        if p[0] < wb0[0] - pad || p[0] > wb1[0] + pad || p[2] < wb0[1] - pad || p[2] > wb1[1] + pad {
            continue;
        }
        let (u, v) = (p[0] * cs + p[2] * sn, -p[0] * sn + p[2] * cs);
        if u >= u0 && v >= v0 {
            let (x, z) = (((u - u0) / cell) as usize, ((v - v0) / cell) as usize);
            if x < w && z < h {
                other[z * w + x] = true;
            }
        }
    }

    // footprint: closing, thin parts opened, holes without other returns filled, largest part (the
    // others go to `rest`)
    let occupied: Vec<bool> = cells.iter().map(|c| !c.is_empty()).collect();
    let mut mask = footprint(&occupied, &other, w, h);
    {
        let holes: Vec<bool> = mask.iter().map(|m| !m).collect();
        let (hc, hn) = components(&holes, w, h);
        let mut size = vec![0usize; hn];
        let mut seen = vec![0usize; hn];
        let mut border = vec![false; hn];
        for k in 0..w * h {
            if hc[k] != u32::MAX {
                size[hc[k] as usize] += 1;
                seen[hc[k] as usize] += other[k] as usize;
                let (x, z) = (k % w, k / w);
                if x == 0 || z == 0 || x == w - 1 || z == h - 1 {
                    border[hc[k] as usize] = true;
                }
            }
        }
        for k in 0..w * h {
            // a hole nothing was measured in is a scan gap (dark or wet roofing, no return);
            // with ground or vegetation returns it is open (courtyard, light well, pergola)
            let c = hc[k] as usize;
            if hc[k] != u32::MAX && !border[c] && (size[c] as f64) * cell * cell < 16.0 && seen[c] * 4 < size[c] {
                mask[k] = true;
            }
        }
        let (mc, mn) = components(&mask, w, h);
        let mut msize = vec![0usize; mn];
        for &c in &mc {
            if c != u32::MAX {
                msize[c as usize] += 1;
            }
        }
        let big = (0..mn).max_by_key(|&c| msize[c])? as u32;
        // what the opening cut off is a building of its own
        for c in (0..mn as u32).filter(|&c| c != big && (msize[c as usize] as f64) * cell * cell >= o.min_area) {
            rest.push((0..w * h).filter(|&k| mc[k] == c).flat_map(|k| &cells[k]).map(|&i| world[i as usize]).collect());
        }
        for k in 0..w * h {
            mask[k] = mc[k] == big;
        }
    }
    let area_cells = mask.iter().filter(|&&m| m).count();
    if (area_cells as f64) * cell * cell < o.min_area {
        return None;
    }
    let inside: Vec<u32> = (0..w * h).filter(|&k| mask[k]).flat_map(|k| cells[k].iter().copied()).collect();
    if inside.len() < 10 {
        return None;
    }
    let spacing = ((occupied.iter().zip(&mask).filter(|(o, m)| **o && **m).count() as f64) * cell * cell / inside.len() as f64).sqrt();

    // roof planes on the footprint's points
    let sub: Vec<[f64; 3]> = inside.iter().map(|&i| pts[i as usize]).collect();
    let min_support = ((2.0 / (spacing * spacing)) as usize).max(12).max(sub.len() / 100);
    let mut planes = find_planes(&sub, o.tolerance, min_support, id as u64 + 1);
    if planes.is_empty() {
        let mut ys: Vec<f64> = sub.iter().map(|p| p[1]).collect();
        ys.sort_by(f64::total_cmp);
        planes.push(Plane { a: 0.0, b: 0.0, d: ys[ys.len() / 2] });
    }

    // label per cell: majority of its points' nearest planes
    const NONE: u16 = u16::MAX;
    let label_cells = |planes: &[Plane]| -> Vec<u16> {
        let mut lab = vec![NONE; w * h];
        for k in 0..w * h {
            if !mask[k] || cells[k].is_empty() {
                continue;
            }
            let mut votes = vec![0usize; planes.len()];
            for &i in &cells[k] {
                let p = pts[i as usize];
                let (bi, br) = planes.iter().enumerate().map(|(j, pl)| (j, (p[1] - pl.at(p[0], p[2])).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
                if br < 2.0 * o.tolerance {
                    votes[bi] += 1;
                }
            }
            if let Some((j, &n)) = votes.iter().enumerate().max_by_key(|(_, n)| **n) {
                if n > 0 {
                    lab[k] = j as u16;
                }
            }
        }
        lab
    };
    let fill = |lab: &mut Vec<u16>| {
        let mut q: VecDeque<usize> = (0..w * h).filter(|&k| lab[k] != NONE).collect();
        while let Some(k) = q.pop_front() {
            let (x, z) = (k % w, k / w);
            for nk in [
                if x > 0 { Some(k - 1) } else { None },
                if x + 1 < w { Some(k + 1) } else { None },
                if z > 0 { Some(k - w) } else { None },
                if z + 1 < h { Some(k + w) } else { None },
            ]
            .into_iter()
            .flatten()
            {
                if mask[nk] && lab[nk] == NONE {
                    lab[nk] = lab[k];
                    q.push_back(nk);
                }
            }
        }
    };
    let mode_filter = |lab: &Vec<u16>| -> Vec<u16> {
        let mut out = lab.clone();
        for k in 0..w * h {
            if !mask[k] {
                continue;
            }
            let (x, z) = ((k % w) as i64, (k / w) as i64);
            let mut count: HashMap<u16, usize> = HashMap::new();
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if at(&mask, w, h, x + dx, z + dz) {
                        *count.entry(lab[((z + dz) as usize) * w + (x + dx) as usize]).or_default() += 1;
                    }
                }
            }
            let own = count.get(&lab[k]).copied().unwrap_or(0);
            if let Some((&l, &n)) = count.iter().max_by_key(|(l, n)| (**n, std::cmp::Reverse(**l))) {
                if n > own && n >= 5 {
                    out[k] = l;
                }
            }
        }
        out
    };
    let mut lab = label_cells(&planes);
    fill(&mut lab);
    for _ in 0..2 {
        lab = mode_filter(&lab);
    }
    // drop planes that own too few cells, refit the rest on the points of their cells
    for _ in 0..2 {
        let mut count = vec![0usize; planes.len()];
        for k in 0..w * h {
            if mask[k] && lab[k] != NONE {
                count[lab[k] as usize] += 1;
            }
        }
        let min_cells = ((1.5 / (cell * cell)) as usize).max(3);
        let keep: Vec<usize> = (0..planes.len()).filter(|&j| count[j] >= min_cells).collect();
        if keep.is_empty() {
            break;
        }
        let mut refit = vec![];
        for &j in &keep {
            let idx: Vec<u32> = (0..w * h)
                .filter(|&k| mask[k] && lab[k] == j as u16)
                .flat_map(|k| cells[k].iter().copied())
                .filter(|&i| (pts[i as usize][1] - planes[j].at(pts[i as usize][0], pts[i as usize][2])).abs() < 2.0 * o.tolerance)
                .collect();
            refit.push(if idx.len() >= 3 { fit(&pts, &idx, pts[idx[0] as usize]).filter(|p| p.slope_deg() <= 70.0).unwrap_or(planes[j]) } else { planes[j] });
        }
        planes = refit;
        lab = label_cells(&planes);
        fill(&mut lab);
        lab = mode_filter(&lab);
    }
    for k in 0..w * h {
        if mask[k] && lab[k] == NONE {
            lab[k] = 0;
        }
    }
    // islands of a plane smaller than 2.5 m² (gutters, eaves caught by a neighbouring plane,
    // aerials, pulse noise along a step) join the label most of their border touches: they
    // would stand as teeth of wall above the roof or as notches in it
    {
        let min_cells = ((2.5 / (cell * cell)) as usize).max(3);
        for _ in 0..4 {
            let mut seen = vec![false; w * h];
            let mut changed = false;
            for s in 0..w * h {
                if !mask[s] || seen[s] {
                    continue;
                }
                let l = lab[s];
                let mut comp = vec![s];
                seen[s] = true;
                let mut border: HashMap<u16, usize> = HashMap::new();
                let mut q = 0;
                while q < comp.len() {
                    let k = comp[q];
                    q += 1;
                    let (x, z) = ((k % w) as i64, (k / w) as i64);
                    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        if !at(&mask, w, h, x + dx, z + dz) {
                            continue;
                        }
                        let nk = (z + dz) as usize * w + (x + dx) as usize;
                        if lab[nk] == l {
                            if !seen[nk] {
                                seen[nk] = true;
                                comp.push(nk);
                            }
                        } else {
                            *border.entry(lab[nk]).or_default() += 1;
                        }
                    }
                }
                if comp.len() < min_cells {
                    if let Some((&nl, _)) = border.iter().max_by_key(|(l, n)| (**n, std::cmp::Reverse(**l))) {
                        for &k in &comp {
                            lab[k] = nl;
                        }
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    // grid lines, nudged to the walls' sub-cell positions (estimated from the outermost points)
    let mut du = line_offsets(&mask, &cells, &pts, w, h, cell, spacing, u0, true);
    let mut dv = line_offsets(&mask, &cells, &pts, w, h, cell, spacing, v0, false);
    // a wall that falls just past a grid line leaves a sliver band, partly filled by the
    // jittered pulses: it would notch the outline. Drop the sliver and re-estimate the wall.
    let thin = |d: &[f64], i: usize| cell + d[i + 1] - d[i] < 0.4 * cell;
    let mut drop = vec![];
    for z in 0..h {
        for x in 0..w {
            let (xi, zi) = (x as i64, z as i64);
            let edge_u = !at(&mask, w, h, xi - 1, zi) || !at(&mask, w, h, xi + 1, zi);
            let edge_v = !at(&mask, w, h, xi, zi - 1) || !at(&mask, w, h, xi, zi + 1);
            if mask[z * w + x] && ((edge_u && thin(&du, x)) || (edge_v && thin(&dv, z))) {
                drop.push(z * w + x);
            }
        }
    }
    let dropped = !drop.is_empty();
    for k in drop {
        mask[k] = false;
    }
    if dropped {
        du = line_offsets(&mask, &cells, &pts, w, h, cell, spacing, u0, true);
        dv = line_offsets(&mask, &cells, &pts, w, h, cell, spacing, v0, false);
    }
    let gu = |i: usize| u0 + i as f64 * cell + du[i];
    let gv = |j: usize| v0 + j as f64 * cell + dv[j];

    // the outer walls on the regularised footprint (extract::building_outline: right angles, slanted
    // walls straight): grid corners on the outside of the mask move to the nearest point of the
    // outline within SNAP, so a wall off the grid axes is one straight wall, not a staircase, and
    // single-cell notches and bumps of the pulse pattern close up
    const SNAP: f64 = 1.2;
    let mut snapped: HashMap<(usize, usize), (f64, f64)> = HashMap::new();
    // the outline segment that each of them lies on, in the building frame
    let mut on_outline: HashMap<(usize, usize), [[f64; 2]; 2]> = HashMap::new();
    {
        let cell_world = |x: usize, z: usize| {
            let c = [to_world(gu(x), gv(z)), to_world(gu(x + 1), gv(z)), to_world(gu(x + 1), gv(z + 1)), to_world(gu(x), gv(z + 1))].map(|(a, b)| [a, b]);
            [[c[0], c[1], c[2]], [c[0], c[2], c[3]]]
        };
        let tri2: Vec<[[f64; 2]; 3]> = (0..w * h).filter(|&k| mask[k]).flat_map(|k| cell_world(k % w, k / w)).collect();
        if let Some(poly) = crate::extract::building_outline(&tri2, theta.to_degrees()) {
            let ring = &poly[0];
            // the cells follow the outline first: those just outside it go and the missing ones
            // just inside come in with a neighbour's label. Corners then move about a cell at most;
            // a tooth of the raster pressed flat against the outline would fold
            let mut fitted = mask.clone();
            let mut added = vec![];
            for k in 0..w * h {
                let (x, z) = (k % w, k / w);
                let (cx, cz) = to_world((gu(x) + gu(x + 1)) / 2.0, (gv(z) + gv(z + 1)) / 2.0);
                let d = (0..ring.len()).map(|i| crate::extract::seg_dist([cx, cz], ring[i], ring[(i + 1) % ring.len()])).fold(f64::MAX, f64::min);
                if d > SNAP {
                    continue;
                }
                let within = crate::extract::inside([cx, cz], ring);
                if mask[k] && !within {
                    fitted[k] = false;
                } else if !mask[k] && within && x > 0 && z > 0 && x + 1 < w && z + 1 < h && !poly[1..].iter().any(|hole| crate::extract::inside([cx, cz], hole)) {
                    fitted[k] = true;
                    added.push(k);
                }
            }
            if components(&fitted, w, h).1 == 1 {
                for &k in &added {
                    lab[k] = NONE;
                }
                mask = fitted;
                let mut q: VecDeque<usize> = (0..w * h).filter(|&k| mask[k] && lab[k] != NONE).collect();
                while let Some(k) = q.pop_front() {
                    for nk in [k - 1, k + 1, k - w, k + w] {
                        if mask[nk] && lab[nk] == NONE {
                            lab[nk] = lab[k];
                            q.push_back(nk);
                        }
                    }
                }
            }
            // background connected to the grid border: the outside (not a courtyard)
            let bg: Vec<bool> = mask.iter().map(|m| !m).collect();
            let (bc, bn) = components(&bg, w, h);
            let mut border = vec![false; bn];
            for k in 0..w * h {
                let (x, z) = (k % w, k / w);
                if bc[k] != u32::MAX && (x == 0 || z == 0 || x == w - 1 || z == h - 1) {
                    border[bc[k] as usize] = true;
                }
            }
            let outside = |x: i64, z: i64| x < 0 || z < 0 || x >= w as i64 || z >= h as i64 || (bc[z as usize * w + x as usize] != u32::MAX && border[bc[z as usize * w + x as usize] as usize]);
            let near = |p: [f64; 2]| -> Option<([f64; 2], usize)> {
                let n = ring.len();
                let mut best: Option<([f64; 2], f64, usize)> = None;
                for k in 0..n {
                    let (a, b) = (ring[k], ring[(k + 1) % n]);
                    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                    let l2 = dx * dx + dz * dz;
                    let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / l2).clamp(0.0, 1.0) } else { 0.0 };
                    let q = [a[0] + t * dx, a[1] + t * dz];
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    if best.map_or(true, |b| d < b.1) {
                        best = Some((q, d, k));
                    }
                }
                best.filter(|b| b.1 <= SNAP).map(|b| (b.0, b.2))
            };
            for j in 0..=h {
                for i in 0..=w {
                    let (ii, jj) = (i as i64, j as i64);
                    let cells = [(ii - 1, jj - 1), (ii, jj - 1), (ii - 1, jj), (ii, jj)];
                    if !cells.iter().any(|&(x, z)| at(&mask, w, h, x, z)) || !cells.iter().any(|&(x, z)| outside(x, z)) {
                        continue;
                    }
                    let (x, z) = to_world(gu(i), gv(j));
                    if let Some((q, k)) = near([x, z]) {
                        // back to the building frame
                        let local = |q: [f64; 2]| [q[0] * cs + q[1] * sn, -q[0] * sn + q[1] * cs];
                        snapped.insert((i, j), local(q).into());
                        on_outline.insert((i, j), [local(ring[k]), local(ring[(k + 1) % ring.len()])]);
                    }
                }
            }
        }
    }

    // how adjacent planes meet
    let np = planes.len();
    let mut acc: HashMap<(u16, u16), (f64, f64, usize)> = HashMap::new();
    for z in 0..h {
        for x in 0..w {
            let k = z * w + x;
            if !mask[k] {
                continue;
            }
            for (nx, nz) in [(x + 1, z), (x, z + 1)] {
                if nx >= w || nz >= h || !mask[nz * w + nx] || lab[nz * w + nx] == lab[k] {
                    continue;
                }
                let (a, b) = (lab[k], lab[nz * w + nx]);
                let (pa, pb) = (planes[a as usize], planes[b as usize]);
                // midpoint of the shared edge, and the two cell centres
                let (mu, mv) = if nx > x { (gu(x + 1), (gv(z) + gv(z + 1)) / 2.0) } else { ((gu(x) + gu(x + 1)) / 2.0, gv(z + 1)) };
                let (cu_a, cv_a) = ((gu(x) + gu(x + 1)) / 2.0, (gv(z) + gv(z + 1)) / 2.0);
                let (cu_b, cv_b) = ((gu(nx) + gu(nx + 1)) / 2.0, (gv(nz) + gv(nz + 1)) / 2.0);
                let gap = (pa.at(mu, mv) - pb.at(mu, mv)).abs();
                let convex = (pb.at(cu_a, cv_a) - pa.at(cu_a, cv_a)) + (pa.at(cu_b, cv_b) - pb.at(cu_b, cv_b));
                let key = (a.min(b), a.max(b));
                let e = acc.entry(key).or_insert((0.0, 0.0, 0));
                e.0 += gap;
                e.1 += convex;
                e.2 += 1;
            }
        }
    }
    let mut join: HashMap<(u16, u16), Join> = HashMap::new();
    for (&(a, b), &(gap, convex, n)) in &acc {
        if gap / n as f64 <= o.step {
            join.insert((a, b), if convex >= 0.0 { Join::Ridge } else { Join::Valley });
        }
    }
    let joined = |a: u16, b: u16| join.get(&(a.min(b), a.max(b))).copied();
    // whether joined planes really meet near (u, v): a pair is joined by its mean gap, and where the
    // labels part far from the crease there is still a step
    let meet = |a: u16, b: u16, u: f64, v: f64| {
        let (p, q) = (planes[a as usize], planes[b as usize]);
        let g = (p.a - q.a).hypot(p.b - q.b);
        joined(a, b).is_some() && g > 0.05 && (p.at(u, v) - q.at(u, v)).abs() <= 1.5 * cell * g
    };

    // roof height of cell label `l` at (u, v), joined exactly with continuous neighbours
    let lab_at = |x: i64, z: i64| {
        if at(&mask, w, h, x, z) {
            Some(lab[z as usize * w + x as usize])
        } else {
            None
        }
    };
    let roof_height = |l: u16, u: f64, v: f64, ci: i64, cj: i64| -> f64 {
        let mut hgt = planes[l as usize].at(u, v);
        let mut seen = [false; 64];
        for dz in -2..=1 {
            for dx in -2..=1 {
                if let Some(b) = lab_at(ci + dx, cj + dz) {
                    if b == l || (b as usize) < 64 && seen[b as usize] {
                        continue;
                    }
                    if (b as usize) < 64 {
                        seen[b as usize] = true;
                    }
                    if (planes[b as usize].at(u, v) - planes[l as usize].at(u, v)).abs() > o.tolerance {
                        continue; // a step here, though the planes meet elsewhere
                    }
                    match joined(l, b) {
                        Some(Join::Ridge) => hgt = hgt.min(planes[b as usize].at(u, v)),
                        Some(Join::Valley) => hgt = hgt.max(planes[b as usize].at(u, v)),
                        None => {}
                    }
                }
            }
        }
        hgt
    };

    // steps between roof parts that are not joined (a higher wing beside a lower one) are
    // straightened the same way: corners on such a step move onto the outline of the higher part,
    // simplified within 0.4 m, so a step off the grid axes is one straight wall
    {
        const STEP_SNAP: f64 = 1.0;
        let mut rings_of: HashMap<u16, Vec<Vec<[f64; 2]>>> = HashMap::new();
        for j in 1..h {
            for i in 1..w {
                if snapped.contains_key(&(i, j)) {
                    continue;
                }
                let ks = [(j - 1) * w + i - 1, (j - 1) * w + i, j * w + i - 1, j * w + i];
                if !ks.iter().all(|&k| mask[k]) {
                    continue;
                }
                let mut ls: Vec<u16> = ks.iter().map(|&k| lab[k]).collect();
                ls.sort();
                ls.dedup();
                let (u, v) = (gu(i), gv(j));
                let mut follow: Option<u16> = None;
                for &a in &ls {
                    for &b in &ls {
                        if a != b && !meet(a, b, u, v) {
                            let hi = if planes[a as usize].at(u, v) >= planes[b as usize].at(u, v) { a } else { b };
                            if follow.map_or(true, |f| planes[hi as usize].at(u, v) > planes[f as usize].at(u, v)) {
                                follow = Some(hi);
                            }
                        }
                    }
                }
                let Some(l) = follow else { continue };
                let rings = rings_of.entry(l).or_insert_with(|| {
                    let region: Vec<bool> = (0..w * h).map(|k| mask[k] && lab[k] == l).collect();
                    crate::extract::trace(&region, w, h)
                        .into_iter()
                        .map(|r| crate::extract::simplify_ring(&r.iter().map(|q| [gu(q[0] as usize), gv(q[1] as usize)]).collect::<Vec<_>>(), 0.4))
                        .collect()
                });
                let mut best: Option<([f64; 2], f64)> = None;
                for r in rings.iter() {
                    let n = r.len();
                    for k in 0..n {
                        let (a, b) = (r[k], r[(k + 1) % n]);
                        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                        let l2 = dx * dx + dz * dz;
                        let t = if l2 > 0.0 { (((u - a[0]) * dx + (v - a[1]) * dz) / l2).clamp(0.0, 1.0) } else { 0.0 };
                        let q = [a[0] + t * dx, a[1] + t * dz];
                        let d = (q[0] - u).hypot(q[1] - v);
                        if best.map_or(true, |b| d < b.1) {
                            best = Some((q, d));
                        }
                    }
                }
                if let Some((q, d)) = best {
                    if d <= STEP_SNAP {
                        snapped.insert((i, j), (q[0], q[1]));
                    }
                }
            }
        }
    }
    // ridges, hips and valleys: corners between two planes that meet move onto the line where they
    // meet (to the point where three do), and along the outline where that line leaves the roof.
    // The creases are then straight edges of the mesh instead of teeth of the grid.
    {
        let reach = 1.5 * cell;
        // a u + b v + d = 0 along the crease
        let crease = |a: u16, b: u16| {
            let (p, q) = (planes[a as usize], planes[b as usize]);
            [p.a - q.a, p.b - q.b, p.d - q.d]
        };
        for j in 1..h {
            for i in 1..w {
                let mut ls: Vec<u16> = [(j - 1) * w + i - 1, (j - 1) * w + i, j * w + i - 1, j * w + i].iter().filter(|&&k| mask[k]).map(|&k| lab[k]).collect();
                ls.sort_unstable();
                ls.dedup();
                let pairs: Vec<[f64; 3]> = (0..ls.len()).flat_map(|x| (x + 1..ls.len()).map(move |y| (x, y))).filter(|&(x, y)| joined(ls[x], ls[y]).is_some()).map(|(x, y)| crease(ls[x], ls[y])).filter(|c| c[0].hypot(c[1]) > 0.05).collect();
                let (Some(c), from) = (pairs.first(), snapped.get(&(i, j)).copied().unwrap_or((gu(i), gv(j)))) else { continue };
                let value = |q: (f64, f64)| c[0] * q.0 + c[1] * q.1 + c[2];
                let to = if let Some([a, b]) = on_outline.get(&(i, j)) {
                    let (fa, fb) = (value((a[0], a[1])), value((b[0], b[1])));
                    if fa * fb >= 0.0 {
                        continue;
                    }
                    let t = fa / (fa - fb);
                    (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]))
                } else if snapped.contains_key(&(i, j)) {
                    continue; // on a step
                } else {
                    let g = c[0] * c[0] + c[1] * c[1];
                    let f = value(from) / g;
                    let line = (from.0 - f * c[0], from.1 - f * c[1]);
                    pairs
                        .get(1)
                        .and_then(|d| {
                            let det = c[0] * d[1] - c[1] * d[0];
                            (det.abs() > 0.02).then(|| ((c[1] * d[2] - d[1] * c[2]) / det, (d[0] * c[2] - c[0] * d[2]) / det))
                        })
                        .filter(|q| (q.0 - from.0).hypot(q.1 - from.1) <= reach)
                        .unwrap_or(line)
                };
                if (to.0 - from.0).hypot(to.1 - from.1) <= reach {
                    snapped.insert((i, j), to);
                }
            }
        }
    }
    let uv = untangle(&mask, w, h, &gu, &gv, &snapped, &|i, j| on_outline.contains_key(&(i, j)));
    let corner_uv = |i: usize, j: usize| uv[j * (w + 1) + i];
    // grid corners that moved to the same place are one corner
    let place: Vec<usize> = {
        let mut first: HashMap<[i64; 2], usize> = HashMap::new();
        uv.iter().enumerate().map(|(c, p)| *first.entry([p.0, p.1].map(|v| (v * 1000.0).round() as i64)).or_insert(c)).collect()
    };
    let place_of = |i: usize, j: usize| place[j * (w + 1) + i];

    // base: the ground around the footprint
    let mut ring = vec![];
    for z in 0..h {
        for x in 0..w {
            if mask[z * w + x] {
                continue;
            }
            let near = (-1..=1).any(|dz| (-1..=1).any(|dx| at(&mask, w, h, x as i64 + dx, z as i64 + dz)));
            if near {
                let (wx, wz) = to_world((gu(x) + gu(x + 1)) / 2.0, (gv(z) + gv(z + 1)) / 2.0);
                ring.push(ground.ground_at(wx, wz));
            }
        }
    }
    ring.sort_by(f64::total_cmp);
    let mut base = if ring.is_empty() { 0.0 } else { ring[ring.len() / 2] };

    // vertices: roof corners per (place, height cluster); base corners
    let mut pos: Vec<[f64; 3]> = vec![];
    let mut vid: HashMap<(usize, i64), u32> = HashMap::new();
    // wall feet (tag -1) follow the terrain at each corner, sunk by a footing: on a slope the walls
    // neither float on the downhill side nor vanish into the hill, whatever the median base
    let mut vertex = |i: usize, j: usize, y: f64, tag: i64, pos: &mut Vec<[f64; 3]>| -> u32 {
        *vid.entry((place_of(i, j), tag)).or_insert_with(|| {
            let (cu, cv) = corner_uv(i, j);
            let (x, z) = to_world(cu, cv);
            let y = if tag == -1 { (ground.ground_bilinear(x, z) - FOOTING).min(y + 0.5) } else { y };
            pos.push([x, y, z]);
            (pos.len() - 1) as u32
        })
    };
    // corner heights of each cell (index: cell * 4 + corner 0:(i,j) 1:(i+1,j) 2:(i+1,j+1) 3:(i,j+1))
    let corner_ij = |x: usize, z: usize, c: usize| [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)][c];
    let mut ch = vec![f64::NAN; w * h * 4];
    let mut top = f64::MIN;
    for z in 0..h {
        for x in 0..w {
            let k = z * w + x;
            if !mask[k] {
                continue;
            }
            for c in 0..4 {
                let (i, j) = corner_ij(x, z, c);
                let (cu, cv) = corner_uv(i, j);
                let y = roof_height(lab[k], cu, cv, i as i64, j as i64);
                ch[k * 4 + c] = y;
                top = top.max(y);
            }
        }
    }
    base = base.min(top - 1.0);
    // weld corners whose heights agree (ridges, valleys, coplanar neighbours)
    let mut cv = vec![u32::MAX; w * h * 4];
    let mut corner_verts: HashMap<usize, Vec<u32>> = HashMap::new();
    {
        let mut at_corner: HashMap<usize, Vec<(usize, f64)>> = HashMap::new();
        for k in 0..w * h {
            if mask[k] {
                for c in 0..4 {
                    let (i, j) = corner_ij(k % w, k / w, c);
                    at_corner.entry(place_of(i, j)).or_default().push((k * 4 + c, ch[k * 4 + c]));
                }
            }
        }
        let mut keys: Vec<_> = at_corner.keys().copied().collect();
        keys.sort();
        for key in keys {
            let mut list = at_corner.remove(&key).unwrap();
            list.sort_by(|a, b| a.1.total_cmp(&b.1));
            let mut cluster = 0i64;
            let mut start = 0;
            for n in 1..=list.len() {
                if n == list.len() || list[n].1 - list[n - 1].1 > 0.02 {
                    let mean = list[start..n].iter().map(|e| e.1).sum::<f64>() / (n - start) as f64;
                    let v = vertex(key % (w + 1), key / (w + 1), mean, cluster, &mut pos);
                    corner_verts.entry(key).or_default().push(v);
                    for e in &list[start..n] {
                        cv[e.0] = v;
                    }
                    cluster += 1;
                    start = n;
                }
            }
        }
    }
    let mut idx: Vec<u32> = vec![];
    // Orientation comes from the grid, never from the geometry, and no triangle is dropped for being
    // flat: each edge then has its reverse, so the mesh is closed whatever the corners moved to.
    let tri = |idx: &mut Vec<u32>, t: [u32; 3]| {
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            idx.extend(t);
        }
    };
    // the vertices on the vertical line at corner (i, j) from `lo` up to `hi` (inclusive), so walls
    // meeting there share every vertex (no T-junctions where step walls meet outer walls)
    let chain = |pos: &[[f64; 3]], i: usize, j: usize, from: u32, to: u32| -> Vec<u32> {
        let y = |m: u32| pos[m as usize][1];
        let (lo, hi) = (y(from).min(y(to)), y(from).max(y(to)));
        let mut c: Vec<u32> = corner_verts.get(&place_of(i, j)).map(|v| v.iter().copied().filter(|&m| m != from && m != to && y(m) > lo && y(m) < hi).collect()).unwrap_or_default();
        c.sort_by(|a, b| y(*a).total_cmp(&y(*b)));
        if y(from) > y(to) {
            c.reverse();
        }
        if from != to {
            c.insert(0, from);
        }
        c.push(to);
        c
    };
    // vertical wall between two chains (bottom to top), zipped by height; `flip` when its top edge
    // runs from `r` to `l`
    let wall = |idx: &mut Vec<u32>, pos: &[[f64; 3]], l: &[u32], r: &[u32], flip: bool| {
        let (mut a, mut b) = (0, 0);
        while a + 1 < l.len() || b + 1 < r.len() {
            let up_l = b + 1 >= r.len() || (a + 1 < l.len() && pos[l[a + 1] as usize][1] <= pos[r[b + 1] as usize][1]);
            let mut t = if up_l { [l[a], l[a + 1], r[b]] } else { [r[b + 1], r[b], l[a]] };
            if flip {
                t.swap(0, 1);
            }
            tri(idx, t);
            if up_l {
                a += 1;
            } else {
                b += 1;
            }
        }
    };
    for z in 0..h {
        for x in 0..w {
            let k = z * w + x;
            if !mask[k] {
                continue;
            }
            let v = [cv[k * 4], cv[k * 4 + 1], cv[k * 4 + 2], cv[k * 4 + 3]];
            // roof: split along the diagonal that does not fold, then the one closer to the joined
            // height at the centre. Corners 0-1-2-3 run clockwise seen from above.
            let (cu, cvv) = ((gu(x) + gu(x + 1)) / 2.0, (gv(z) + gv(z + 1)) / 2.0);
            let hc = roof_height(lab[k], cu, cvv, x as i64, z as i64);
            let y = |c: usize| pos[v[c] as usize][1];
            let off = |a: usize, b: usize| ((y(a) + y(b)) / 2.0 - hc).abs();
            let q = [0, 1, 2, 3].map(|c| {
                let (i, j) = corner_ij(x, z, c);
                corner_uv(i, j)
            });
            let [first, second] = diagonals(q);
            if (first > 0.0) == (second > 0.0) && off(0, 2) <= off(1, 3) || first > 0.0 && second <= 0.0 {
                tri(&mut idx, [v[0], v[2], v[1]]);
                tri(&mut idx, [v[0], v[3], v[2]]);
            } else {
                tri(&mut idx, [v[0], v[3], v[1]]);
                tri(&mut idx, [v[1], v[3], v[2]]);
            }
            // floor
            let b: Vec<u32> = (0..4)
                .map(|c| {
                    let (i, j) = corner_ij(x, z, c);
                    vertex(i, j, base, -1, &mut pos)
                })
                .collect();
            if first >= second {
                tri(&mut idx, [b[0], b[1], b[2]]);
                tri(&mut idx, [b[0], b[2], b[3]]);
            } else {
                tri(&mut idx, [b[0], b[1], b[3]]);
                tri(&mut idx, [b[1], b[2], b[3]]);
            }
            // walls on the four edges: (corner p, corner q, neighbour offset, its p, its q, flip)
            for (p, q, dx, dz, np_, nq, flip) in [(1usize, 2usize, 1i64, 0i64, 0usize, 3usize, false), (3, 2, 0, 1, 0, 1, true), (0, 3, -1, 0, 1, 2, true), (0, 1, 0, -1, 3, 2, false)] {
                let (nx, nz) = (x as i64 + dx, z as i64 + dz);
                if at(&mask, w, h, nx, nz) {
                    // inner edge: a step wall, emitted once from the higher side
                    let nk = nz as usize * w + nx as usize;
                    let (a0, a1, b0, b1) = (cv[k * 4 + p], cv[k * 4 + q], cv[nk * 4 + np_], cv[nk * 4 + nq]);
                    if a0 == b0 && a1 == b1 {
                        continue;
                    }
                    // level ends (a bow tie) count as higher on the first cell
                    let rise = pos[a0 as usize][1] + pos[a1 as usize][1] - pos[b0 as usize][1] - pos[b1 as usize][1];
                    if rise < 0.0 || rise == 0.0 && nk < k {
                        continue;
                    }
                    let (i0, j0) = corner_ij(x, z, p);
                    let (i1, j1) = corner_ij(x, z, q);
                    let (l, r) = (chain(&pos, i0, j0, b0, a0), chain(&pos, i1, j1, b1, a1));
                    wall(&mut idx, &pos, &l, &r, flip);
                } else {
                    let (a0, a1) = (cv[k * 4 + p], cv[k * 4 + q]);
                    let (i0, j0) = corner_ij(x, z, p);
                    let (i1, j1) = corner_ij(x, z, q);
                    let (b0, b1) = (vertex(i0, j0, base, -1, &mut pos), vertex(i1, j1, base, -1, &mut pos));
                    let (l, r) = (chain(&pos, i0, j0, b0, a0), chain(&pos, i1, j1, b1, a1));
                    wall(&mut idx, &pos, &l, &r, flip);
                }
            }
        }
    }

    // simplify: collapse planar regions (5 cm: below the vertical accuracy of airborne LiDAR)
    let verts: Vec<[f32; 3]> = pos.iter().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    let scale = meshopt::simplify_scale_decoder(&verts) as f64;
    // a few passes: one pass stalls on large regular grids
    for _ in 0..4 {
        let simplified = meshopt::simplify_decoder(&idx, &verts, 0, (0.05 / scale.max(1e-9)) as f32, meshopt::SimplifyOptions::None, None);
        if simplified.is_empty() || simplified.len() == idx.len() {
            break;
        }
        idx = simplified;
    }
    remove_slivers(&mut pos, &mut idx);

    // flat shading: one vertex per corner of each face
    let mut fpos = Vec::with_capacity(idx.len());
    let mut fidx = Vec::with_capacity(idx.len());
    for t in idx.chunks_exact(3) {
        for &i in t {
            fidx.push(fpos.len() as u32);
            fpos.push(pos[i as usize]);
        }
    }

    // plane summaries over their cells (heights at the cell corners: the plane's extent)
    let mut summary: Vec<RoofPlane> = planes
        .iter()
        .map(|pl| {
            // gradient in (x, z): x east, z south; downhill in (east, north) = (-gx, gz)
            let (gx, gz) = (pl.a * cs - pl.b * sn, pl.a * sn + pl.b * cs);
            let aspect = if gx.hypot(gz) < 1e-9 { 0.0 } else { (-gx).atan2(gz).to_degrees().rem_euclid(360.0) };
            RoofPlane { slope_deg: pl.slope_deg(), aspect_deg: aspect, area_m2: 0.0, low: f64::MAX, high: f64::MIN, rmse: 0.0, points: 0 }
        })
        .collect();
    for z in 0..h {
        for x in 0..w {
            let k = z * w + x;
            if !mask[k] || lab[k] as usize >= np {
                continue;
            }
            let (l, pl) = (lab[k] as usize, planes[lab[k] as usize]);
            let sm = &mut summary[l];
            sm.area_m2 += (gu(x + 1) - gu(x)) * (gv(z + 1) - gv(z));
            for (cu, cvv) in [(gu(x), gv(z)), (gu(x + 1), gv(z)), (gu(x + 1), gv(z + 1)), (gu(x), gv(z + 1))] {
                let y = pl.at(cu, cvv) - base;
                sm.low = sm.low.min(y);
                sm.high = sm.high.max(y);
            }
            for &i in &cells[k] {
                let p = pts[i as usize];
                let r = p[1] - pl.at(p[0], p[2]);
                if r.abs() < 2.0 * o.tolerance {
                    sm.rmse += r * r;
                    sm.points += 1;
                }
            }
        }
    }
    for sm in &mut summary {
        sm.rmse = if sm.points > 0 { (sm.rmse / sm.points as f64).sqrt() } else { 0.0 };
        if sm.area_m2 == 0.0 {
            sm.low = 0.0;
            sm.high = 0.0;
        }
    }
    let mut order: Vec<usize> = (0..np).collect();
    order.sort_by(|&a, &b| summary[b].area_m2.total_cmp(&summary[a].area_m2));
    let rank: Vec<usize> = {
        let mut r = vec![0; np];
        for (i, &j) in order.iter().enumerate() {
            r[j] = i;
        }
        r
    };
    let mut joins: Vec<(usize, usize, bool)> = join.iter().filter(|e| (e.0 .0 as usize) < np && (e.0 .1 as usize) < np).map(|(&(a, b), &j)| (rank[a as usize], rank[b as usize], j == Join::Ridge)).collect();
    joins.sort_by_key(|j| (j.0.min(j.1), j.0.max(j.1)));
    let plane_info: Vec<RoofPlane> = order.iter().filter(|&&j| summary[j].area_m2 > 0.0).map(|&j| summary[j].clone()).collect();

    let sloped: Vec<usize> = (0..np).filter(|&j| planes[j].slope_deg() > 5.0).collect();
    let roof_type = match (sloped.len(), np - sloped.len()) {
        (0, _) => "flat",
        (1, 0) => "shed",
        (2, 0) if joined(sloped[0] as u16, sloped[1] as u16) == Some(Join::Ridge) => "gable",
        (n, 0) if n >= 3 && sloped.iter().all(|&a| sloped.iter().all(|&b| a == b || joined(a as u16, b as u16) != Some(Join::Valley))) => "hip",
        (_, 0) => "complex",
        _ => "mixed",
    }
    .to_string();
    let (mut cx, mut cz) = (0.0, 0.0);
    for p in world {
        cx += p[0];
        cz += p[2];
    }
    let info = BuildingInfo {
        id,
        points: inside.len(),
        base,
        height: top - base,
        footprint_m2: footprint_area(&mask, w, h, &gu, &gv),
        roof_planes: np,
        roof_type,
        orientation_deg: theta.to_degrees(),
        center: [cx / world.len() as f64, cz / world.len() as f64],
        cell,
        triangles: fidx.len() / 3,
        planes: plane_info,
        joins,
    };
    Some((fpos, fidx, info))
}

/// Twice the smaller triangle of a grid cell split along 0-2, and along 1-3; not positive = folded.
fn diagonals(q: [(f64, f64); 4]) -> [f64; 2] {
    let area = |a: usize, b: usize, c: usize| (q[b].0 - q[a].0) * (q[c].1 - q[a].1) - (q[b].1 - q[a].1) * (q[c].0 - q[a].0);
    [area(0, 1, 2).min(area(0, 2, 3)), area(0, 1, 3).min(area(1, 2, 3))]
}

/// Corner positions of the grid, (w + 1) × (h + 1), after moving the `snapped` corners. A corner
/// that moves past its neighbours folds the cells there; the corners inside give way, and where
/// that is not enough the snapped ones stay where they were.
fn untangle(mask: &[bool], w: usize, h: usize, gu: &dyn Fn(usize) -> f64, gv: &dyn Fn(usize) -> f64, snapped: &HashMap<(usize, usize), (f64, f64)>, outline: &dyn Fn(usize, usize) -> bool) -> Vec<(f64, f64)> {
    let n = w + 1;
    let grid = |c: usize| (gu(c % n), gv(c / n));
    let mut uv: Vec<(f64, f64)> = (0..n * (h + 1)).map(|c| snapped.get(&(c % n, c / n)).copied().unwrap_or_else(|| grid(c))).collect();
    let inside = |c: usize| {
        let (i, j) = ((c % n) as i64, (c / n) as i64);
        [(i - 1, j - 1), (i, j - 1), (i - 1, j), (i, j)].iter().all(|&(x, z)| at(mask, w, h, x, z))
    };
    let mut fixed: Vec<bool> = (0..uv.len()).map(|c| snapped.contains_key(&(c % n, c / n)) || !inside(c)).collect();
    let mut returned = vec![false; uv.len()];
    let mut back = vec![0f64; uv.len()];
    let corners = |k: usize| {
        let c = k / w * n + k % w;
        [c, c + 1, c + 1 + n, c + n]
    };
    let cells: Vec<usize> = (0..w * h).filter(|&k| mask[k]).collect();
    let folded = |uv: &[(f64, f64)]| -> Vec<usize> { cells.iter().copied().filter(|&k| diagonals(corners(k).map(|c| uv[c])).iter().all(|a| *a < -1e-9)).collect() };
    for round in 0..100 {
        let bad = folded(&uv);
        if bad.is_empty() {
            break;
        }
        let mut near: Vec<usize> = bad.iter().flat_map(|&k| corners(k)).collect();
        near.sort_unstable();
        near.dedup();
        let free: Vec<usize> = near.iter().copied().filter(|&c| !fixed[c]).collect();
        // ten rounds of smoothing, then the snapped corners of the folded cells go back
        if round % 10 == 9 || free.is_empty() {
            // creases and steps first: a corner of the outline that goes back leaves a notch
            let inner: Vec<usize> = near.iter().copied().filter(|&c| !outline(c % n, c / n) && !returned[c] && snapped.contains_key(&(c % n, c / n))).collect();
            if inner.is_empty() {
                for &c in &near {
                    let g = grid(c);
                    // a quarter of the way at a time: often that is enough
                    back[c] = (back[c] + 0.25).min(1.0);
                    let from = if outline(c % n, c / n) { snapped[&(c % n, c / n)] } else { g };
                    uv[c] = (from.0 + back[c] * (g.0 - from.0), from.1 + back[c] * (g.1 - from.1));
                }
            } else {
                // free to move with their neighbours from now on
                for c in inner {
                    uv[c] = grid(c);
                    returned[c] = true;
                    fixed[c] = !inside(c);
                }
            }
            continue;
        }
        for c in free {
            let around = [uv[c - 1], uv[c + 1], uv[c - n], uv[c + n]];
            uv[c] = (around.iter().map(|p| p.0).sum::<f64>() / 4.0, around.iter().map(|p| p.1).sum::<f64>() / 4.0);
        }
    }
    uv
}

/// Join vertices closer than 2 cm and turn away triangles thinner than 1 cm, without opening the
/// mesh: a join drops both sides of an edge, and a thin triangle hands its long edge to the
/// neighbour behind it, which is split at the middle vertex.
fn remove_slivers(pos: &mut [[f64; 3]], idx: &mut Vec<u32>) {
    const JOIN: f64 = 0.02;
    const THIN: f64 = 0.01;
    let length = |a: [f64; 3], b: [f64; 3]| {
        let d = crate::mesh::sub(a, b);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    for _ in 0..8 {
        let mut to: Vec<u32> = (0..pos.len() as u32).collect();
        let mut moved = vec![false; pos.len()];
        let mut joined = false;
        for t in idx.chunks_exact(3) {
            for k in 0..3 {
                let (a, b) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
                // one join per vertex and pass, so that chains of short edges do not creep
                if !moved[a as usize] && !moved[b as usize] && length(pos[a as usize], pos[b as usize]) < JOIN {
                    to[b as usize] = a;
                    (moved[a as usize], moved[b as usize]) = (true, true);
                    joined = true;
                }
            }
        }
        let mut tris: Vec<[u32; 3]> = idx.chunks_exact(3).map(|t| [0, 1, 2].map(|k| to[t[k] as usize])).filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).collect();

        let mut owner: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            for k in 0..3 {
                owner.entry((t[k], t[(k + 1) % 3])).or_default().push(i);
            }
        }
        let mut busy = vec![false; tris.len()];
        let mut flipped = false;
        for i in 0..tris.len() {
            let t = tris[i];
            let p = t.map(|v| pos[v as usize]);
            let n = crate::mesh::cross(crate::mesh::sub(p[1], p[0]), crate::mesh::sub(p[2], p[0]));
            // the longest edge a -> c, opposite b
            let k = (0..3).max_by(|&j, &l| length(p[j], p[(j + 1) % 3]).total_cmp(&length(p[l], p[(l + 1) % 3]))).unwrap();
            let (a, c, b) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            if busy[i] || length(n, [0.0; 3]) > THIN * length(p[k], p[(k + 1) % 3]) {
                continue;
            }
            let (Some([_]), Some([j])) = (owner.get(&(a, c)).map(|v| &v[..]), owner.get(&(c, a)).map(|v| &v[..])) else { continue };
            let j = *j;
            let Some(&d) = tris[j].iter().find(|v| **v != a && **v != c) else { continue };
            if busy[j] || j == i || d == b {
                continue;
            }
            // each side of the new edge b - d keeps a real triangle
            let height = |x: u32, y: u32, z: u32| {
                let q = [x, y, z].map(|v| pos[v as usize]);
                let m = crate::mesh::cross(crate::mesh::sub(q[1], q[0]), crate::mesh::sub(q[2], q[0]));
                length(m, [0.0; 3]) / length(q[0], q[1]).max(length(q[1], q[2])).max(length(q[2], q[0])).max(1e-9)
            };
            if owner.contains_key(&(b, d)) || owner.contains_key(&(d, b)) || height(a, d, b).min(height(d, c, b)) <= height(a, c, b) {
                continue;
            }
            (tris[i], tris[j]) = ([a, d, b], [d, c, b]);
            // the neighbours' records are stale until the next pass
            for v in [a, b, c, d] {
                for u in [a, b, c, d] {
                    for &m in owner.get(&(v, u)).map_or(&[][..], |v| v) {
                        busy[m] = true;
                    }
                }
            }
            (busy[i], busy[j]) = (true, true);
            flipped = true;
        }
        *idx = tris.into_iter().flatten().collect();
        if !joined && !flipped {
            break;
        }
    }
}

fn footprint_area(mask: &[bool], w: usize, h: usize, gu: &dyn Fn(usize) -> f64, gv: &dyn Fn(usize) -> f64) -> f64 {
    let mut a = 0.0;
    for z in 0..h {
        for x in 0..w {
            if mask[z * w + x] {
                a += (gu(x + 1) - gu(x)) * (gv(z + 1) - gv(z));
            }
        }
    }
    a
}

/// Per grid line (u lines when `along_u`), the shift that puts it on the wall it carries:
/// outermost point of the boundary cells + half the point spacing.
#[allow(clippy::too_many_arguments)]
fn line_offsets(mask: &[bool], cells: &[Vec<u32>], pts: &[[f64; 3]], w: usize, h: usize, cell: f64, spacing: f64, origin: f64, along_u: bool) -> Vec<f64> {
    let lines = if along_u { w + 1 } else { h + 1 };
    let mut sum = vec![0f64; lines];
    let mut cnt = vec![0usize; lines];
    let m = |x: i64, z: i64| at(mask, w, h, x, z);
    let axis = if along_u { 0 } else { 2 };
    for z in 0..h as i64 {
        for x in 0..w as i64 {
            if !m(x, z) {
                continue;
            }
            // the low and high walls of this cell along the axis
            let (lo_out, hi_out) = if along_u { (!m(x - 1, z), !m(x + 1, z)) } else { (!m(x, z - 1), !m(x, z + 1)) };
            let k = z as usize * w + x as usize;
            if cells[k].is_empty() || !(lo_out || hi_out) {
                continue;
            }
            let line = if along_u { x as usize } else { z as usize };
            let coords = cells[k].iter().map(|&i| pts[i as usize][axis]);
            if lo_out {
                let est = coords.clone().fold(f64::MAX, f64::min) - spacing / 2.0;
                sum[line] += est - (origin + line as f64 * cell);
                cnt[line] += 1;
            }
            if hi_out {
                let est = coords.fold(f64::MIN, f64::max) + spacing / 2.0;
                sum[line + 1] += est - (origin + (line + 1) as f64 * cell);
                cnt[line + 1] += 1;
            }
        }
    }
    let mut d: Vec<f64> = (0..lines).map(|i| if cnt[i] > 0 { (sum[i] / cnt[i] as f64).clamp(-0.9 * cell, 0.9 * cell) } else { 0.0 }).collect();
    // keep lines ordered with at least a fifth of a cell between them
    for i in 1..lines {
        let min = d[i - 1] - 0.8 * cell;
        if d[i] < min {
            d[i] = min;
        }
    }
    d
}

pub fn flat_normals(pos: &[[f64; 3]], idx: &[u32]) -> Vec<[f32; 3]> {
    let mut n = vec![[0f32, 1.0, 0.0]; pos.len()];
    for t in idx.chunks_exact(3) {
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let f = crate::mesh::normalize(crate::mesh::cross(crate::mesh::sub(b, a), crate::mesh::sub(c, a)));
        for &i in t {
            n[i as usize] = f;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matched(pos: &[[f64; 3]], idx: &[u32]) -> bool {
        let key = |i: u32| pos[i as usize].map(|v| (v * 1000.0).round() as i64);
        let mut n: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
        for t in idx.chunks_exact(3) {
            for k in 0..3 {
                let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                *n.entry((a, b)).or_default() += 1;
                *n.entry((b, a)).or_default() -= 1;
            }
        }
        n.values().all(|v| *v == 0)
    }

    #[test]
    fn slivers_go_without_opening_the_mesh() {
        // a box whose top front edge has a vertex in the middle: the roof holds a flat triangle there
        let mut pos: Vec<[f64; 3]> = (0..8).map(|i| [4.0 * (i & 1) as f64, 3.0 * (i >> 2) as f64, 4.0 * (i >> 1 & 1) as f64]).collect();
        pos.extend([[2.0, 3.0, 0.0], [4.0, 3.0, 0.01]]);
        let quads = [[0, 1, 3, 2], [2, 3, 7, 6], [0, 2, 6, 4]];
        let mut idx: Vec<u32> = quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
        idx.extend([1, 5, 9, 1, 9, 3, 3, 9, 7]);
        idx.extend([0, 4, 8, 0, 8, 1, 1, 8, 5]);
        // roof: thin triangle 4-5-8 (flat), 4-5-9-7-6
        idx.extend([4, 5, 8, 4, 9, 5, 4, 7, 9, 4, 6, 7]);
        assert!(matched(&pos, &idx));
        let before = idx.len();
        remove_slivers(&mut pos, &mut idx);
        assert!(matched(&pos, &idx) && idx.len() < before);
        for t in idx.chunks_exact(3) {
            let p = [0, 1, 2].map(|k| pos[t[k] as usize]);
            let n = crate::mesh::cross(crate::mesh::sub(p[1], p[0]), crate::mesh::sub(p[2], p[0]));
            assert!(n.iter().map(|v| v * v).sum::<f64>().sqrt() > 0.1, "{p:?}");
        }
    }

    #[test]
    fn corners_inside_give_way_to_the_outline() {
        // 4 x 4 cells of 1 m; the left side moves in by 1.3 m
        let mask = vec![true; 16];
        let g = |i: usize| i as f64;
        let mut snapped: HashMap<_, _> = (0..5).map(|j| ((0, j), (1.3, j as f64))).collect();
        snapped.extend([((1, 0), (1.3, 0.0)), ((1, 4), (1.3, 4.0))]);
        let uv = untangle(&mask, 4, 4, &g, &g, &snapped, &|i, _| i == 0);
        for k in 0..16 {
            let c = k / 4 * 5 + k % 4;
            assert!(diagonals([c, c + 1, c + 6, c + 5].map(|c| uv[c])).iter().any(|a| *a > -1e-9), "{k}");
        }
        assert_eq!(uv[5], (1.3, 1.0));
    }
    use crate::survey::{compare, simulate, SurveyOptions};

    /// Roof-only test buildings (vertical walls are invisible to an airborne survey anyway).
    fn quads(qs: &[[[f64; 3]; 4]], tris: &[[[f64; 3]; 3]]) -> MeshData {
        let mut m = MeshData::default();
        for q in qs {
            m.push(0, q, None, None, None, None, &[0, 1, 2, 0, 2, 3]);
        }
        for t in tris {
            m.push(0, t, None, None, None, None, &[0, 1, 2]);
        }
        m
    }
    fn flat(x0: f64, z0: f64, x1: f64, z1: f64, y: f64) -> [[f64; 3]; 4] {
        [[x0, y, z0], [x0, y, z1], [x1, y, z1], [x1, y, z0]]
    }
    fn gable(l: f64, w: f64, eave: f64, ridge: f64) -> MeshData {
        quads(&[[[0.0, eave, 0.0], [0.0, ridge, w / 2.0], [l, ridge, w / 2.0], [l, eave, 0.0]], [[0.0, ridge, w / 2.0], [0.0, eave, w], [l, eave, w], [l, ridge, w / 2.0]]], &[])
    }
    fn hip(l: f64, w: f64, eave: f64, ridge: f64) -> MeshData {
        let (a, b) = ([w / 2.0, ridge, w / 2.0], [l - w / 2.0, ridge, w / 2.0]);
        let (p00, p10, p11, p01) = ([0.0, eave, 0.0], [l, eave, 0.0], [l, eave, w], [0.0, eave, w]);
        quads(&[[p00, a, b, p10], [p01, p11, b, a]], &[[p00, p01, a], [p10, b, p11]])
    }
    fn rotated(mut m: MeshData, deg: f64) -> MeshData {
        let (s, c) = deg.to_radians().sin_cos();
        for p in m.pos.iter_mut() {
            *p = [p[0] * c - p[2] * s, p[1], p[0] * s + p[2] * c];
        }
        m
    }

    fn run(m: &MeshData) -> (Reconstruction, crate::survey::Metrics) {
        let cloud = simulate(m, &SurveyOptions::default());
        let rec = reconstruct(&cloud, &ReconOptions::default());
        let (metrics, png) = compare(m, &rec.mesh, m.bounds().min[1], 2.0, 0.1);
        assert_eq!(&png[1..4], b"PNG");
        eprintln!("{metrics:?}");
        (rec, metrics)
    }

    /// Every edge of the (position-welded) mesh is shared by exactly two triangles.
    fn closed(m: &MeshData) -> bool {
        let key = |p: [f64; 3]| p.map(|v| (v * 1000.0).round() as i64);
        let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
        for (_, g) in &m.groups {
            for t in g.chunks_exact(3) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let (ka, kb) = (key(m.pos[a as usize]), key(m.pos[b as usize]));
                    // directed: a closed, consistently wound mesh has each edge once each way
                    *edges.entry((ka, kb)).or_default() += 1;
                    *edges.entry((kb, ka)).or_default() -= 1;
                }
            }
        }
        edges.values().all(|&n| n == 0)
    }

    // the ground of these test scenes is at y = eave height's base: put them on y = 0
    fn grounded(mut m: MeshData) -> MeshData {
        let mut g = quads(&[], &[]);
        std::mem::swap(&mut g, &mut m);
        let b = g.bounds();
        // a 0.01 m thick ground skirt at y = 0 under the footprint keeps `simulate` honest
        let mut out = quads(&[flat(b.min[0] - 0.01, b.min[2] - 0.01, b.min[0], b.min[2], 0.0)], &[]);
        for (_, idx) in &g.groups {
            out.push(0, &g.pos, None, None, None, None, idx);
        }
        out
    }

    #[test]
    fn flat_box_is_exact() {
        let (rec, m) = run(&grounded(quads(&[flat(0.0, 0.0, 24.0, 14.0, 9.0)], &[])));
        assert_eq!(rec.buildings.len(), 1);
        assert_eq!(rec.buildings[0].roof_type, "flat");
        assert!(m.footprint_iou > 0.95, "{m:?}");
        assert!(m.height_rmse_m < 0.1, "{m:?}");
        assert!((rec.buildings[0].height - 9.0).abs() < 0.15);
        assert!(closed(&rec.mesh), "watertight");
        assert!(rec.mesh.triangles() <= 24, "a box needs few triangles: {}", rec.mesh.triangles());
    }

    #[test]
    fn gable_roof() {
        let (rec, m) = run(&grounded(gable(20.0, 12.0, 6.0, 10.0)));
        assert_eq!(rec.buildings[0].roof_type, "gable");
        assert_eq!(rec.buildings[0].roof_planes, 2);
        assert!(m.footprint_iou > 0.93, "{m:?}");
        assert!(m.height_rmse_m < 0.2, "{m:?}");
        assert!(closed(&rec.mesh));
    }

    #[test]
    fn hip_roof() {
        let (rec, m) = run(&grounded(hip(22.0, 12.0, 5.0, 9.0)));
        assert_eq!(rec.buildings[0].roof_type, "hip");
        assert_eq!(rec.buildings[0].roof_planes, 4);
        assert!(m.footprint_iou > 0.93, "{m:?}");
        assert!(m.height_rmse_m < 0.25, "{m:?}");
        assert!(closed(&rec.mesh));
    }

    #[test]
    fn rotated_gable_keeps_straight_walls() {
        let (rec, m) = run(&grounded(rotated(gable(20.0, 12.0, 6.0, 10.0), 30.0)));
        assert!((rec.buildings[0].orientation_deg - 30.0).abs() < 2.0 || (rec.buildings[0].orientation_deg - 60.0).abs() < 2.0, "{}", rec.buildings[0].orientation_deg);
        assert!(m.footprint_iou > 0.92, "{m:?}");
        assert!(m.height_rmse_m < 0.25, "{m:?}");
        assert!(rec.mesh.triangles() < 200, "{}", rec.mesh.triangles());
    }

    #[test]
    fn l_shape_and_step() {
        // L-shaped flat roof with a taller wing: a step wall between 7 m and 13 m
        let m = grounded(quads(&[flat(0.0, 0.0, 20.0, 9.0, 7.0), flat(0.0, 9.0, 9.0, 22.0, 13.0)], &[]));
        let (rec, mt) = run(&m);
        assert_eq!(rec.buildings.len(), 1);
        assert_eq!(rec.buildings[0].roof_planes, 2);
        assert!(mt.footprint_iou > 0.93, "{mt:?}");
        assert!(mt.within_50cm > 0.95, "{mt:?}");
        assert!(closed(&rec.mesh));
    }

    #[test]
    fn a_step_that_runs_out_stays_a_step() {
        // the planes meet at x = 0 and stand 0.9 m apart at x = 24: joined by their mean gap, not there
        let m = grounded(quads(&[flat(0.0, 0.0, 24.0, 10.0, 7.0), [[0.0, 7.0, 10.0], [0.0, 7.0, 20.0], [24.0, 7.9, 20.0], [24.0, 7.9, 10.0]]], &[]));
        let (rec, mt) = run(&m);
        assert_eq!(rec.buildings[0].roof_planes, 2);
        assert!(mt.height_rmse_m < 0.07, "{mt:?}");
        assert!(closed(&rec.mesh));
    }

    #[test]
    fn separate_buildings_get_their_own_features() {
        let m = grounded(quads(&[flat(0.0, 0.0, 10.0, 10.0, 6.0), flat(20.0, 0.0, 32.0, 8.0, 12.0)], &[]));
        let (rec, _) = run(&m);
        assert_eq!(rec.buildings.len(), 2);
        assert_eq!(rec.mesh.features.count, 2);
        let fids: std::collections::HashSet<u32> = rec.mesh.fid.as_ref().unwrap().iter().copied().collect();
        assert_eq!(fids.len(), 2);
    }

    #[test]
    fn glb_round_trips() {
        let (rec, _) = run(&grounded(gable(20.0, 12.0, 6.0, 10.0)));
        let glb = crate::gltf_out::write_glb(&rec.mesh, "b");
        let back = crate::gltf_in::parse(&glb, None).unwrap().to_mesh().unwrap();
        assert_eq!(back.triangles(), rec.mesh.triangles());
        let layer = rec.mesh.to_layer("b");
        let bytes = mpt_format::encode::encode_tile(&Tile { layers: vec![Layer::Mesh(layer)], engineering: None }, 3);
        let t = mpt_format::decode::decode_tile(&bytes).unwrap();
        let Layer::Mesh(ml) = &t.layers[0] else { panic!() };
        assert_eq!(ml.indices.len() / 3, rec.mesh.triangles());
        assert_eq!(ml.features.count, 1);
    }
}
