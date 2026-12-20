//! Individual trees from the vegetation returns (classes 4 and 5).
//!
//! 1. Canopy height model (CHM): highest vegetation return per 0.5 m pixel minus the ground,
//!    smoothed 3x3 (a crown is one hill, not a cluster of leaf spikes).
//! 2. Tree tops: local maxima whose search radius grows with height (tall trees have wide
//!    crowns, so a nearby lower bump is a branch of the same tree, not a second tree).
//! 3. Crown: radius from the distance along 8 directions to where the canopy falls below 55% of
//!    the top or starts rising towards a neighbour (the valley between crowns). Crown base from
//!    the crown shape, conifer if the crown is narrow for its height.
//! 4. Mesh: an irregular ellipsoid (icosphere, jittered per tree) or a cone for conifers, a
//!    trunk, per-vertex colour with hue variation and darker lower leaves. Tiled in a quadtree:
//!    leaves full detail, parents one octahedron per crown.

use crate::lidar::{Cloud, Raster};
use crate::mesh::MeshData;
use crate::out::Output;
use anyhow::Result;
use mpt_format::tileset::*;
use mpt_format::*;
use rayon::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Tree {
    pub x: f64,
    pub z: f64,
    /// ground level, local frame
    pub ground: f64,
    pub height: f64,
    pub crown_radius: f64,
    pub crown_base: f64,
    pub conifer: bool,
}

const PX: f64 = 0.5;
const MIN_HEIGHT: f32 = 3.0;

pub fn detect(cloud: &Cloud, ground: &Raster) -> Vec<Tree> {
    let (x0, z0) = (ground.x0, ground.z0);
    let w = ((ground.w as f64 * ground.cell) / PX).ceil() as usize;
    let h = ((ground.h as f64 * ground.cell) / PX).ceil() as usize;
    let mut chm = vec![0f32; w * h];
    for (k, p) in cloud.pos.iter().enumerate() {
        if !matches!(cloud.class[k], 4 | 5) {
            continue;
        }
        let i = ((p[0] as f64 - x0) / PX) as usize;
        let j = ((p[2] as f64 - z0) / PX) as usize;
        if i >= w || j >= h {
            continue;
        }
        let above = p[1] - ground.ground_bilinear(p[0] as f64, p[2] as f64) as f32;
        if above > chm[j * w + i] && above < 60.0 {
            chm[j * w + i] = above;
        }
    }
    // smooth (and close one-pixel gaps between returns)
    let raw = chm.clone();
    chm.par_iter_mut().enumerate().for_each(|(q, v)| {
        let (i, j) = ((q % w) as i64, (q / w) as i64);
        let (mut s, mut c) = (0f32, 0f32);
        for dj in -1..=1i64 {
            for di in -1..=1i64 {
                let (a, b) = (i + di, j + dj);
                if a >= 0 && b >= 0 && (a as usize) < w && (b as usize) < h {
                    let u = raw[b as usize * w + a as usize];
                    if u > 0.0 {
                        let k = if di == 0 && dj == 0 { 2.0 } else { 1.0 };
                        s += u * k;
                        c += k;
                    }
                }
            }
        }
        *v = if c >= 3.0 { s / c } else { 0.0 };
    });
    let at = |i: i64, j: i64| -> f32 {
        if i < 0 || j < 0 || i as usize >= w || j as usize >= h {
            0.0
        } else {
            chm[j as usize * w + i as usize]
        }
    };
    let dirs: Vec<(f64, f64)> = (0..8).map(|k| (k as f64 * std::f64::consts::FRAC_PI_4).sin_cos()).collect();
    let mut trees: Vec<Tree> = (0..w * h)
        .into_par_iter()
        .filter_map(|q| {
            let top = chm[q];
            if top < MIN_HEIGHT {
                return None;
            }
            let (i, j) = ((q % w) as i64, (q / w) as i64);
            // local maximum within a height-dependent radius (ties broken by index)
            let r = ((1.0 + 0.09 * top as f64).min(4.5) / PX).round() as i64;
            for dj in -r..=r {
                for di in -r..=r {
                    if (di == 0 && dj == 0) || di * di + dj * dj > r * r {
                        continue;
                    }
                    let v = at(i + di, j + dj);
                    let nq = (j + dj) * w as i64 + (i + di);
                    if v > top || (v == top && nq < q as i64) {
                        return None;
                    }
                }
            }
            // crown extent along 8 directions
            let mut radii = 0f64;
            for &(s, c) in &dirs {
                let mut last = top;
                let mut d = PX;
                while d < 9.0 {
                    let v = at(i + (c * d / PX).round() as i64, j + (s * d / PX).round() as i64);
                    if v < 0.55 * top || v > last + 0.4 {
                        break;
                    }
                    last = last.min(v);
                    d += PX;
                }
                radii += d;
            }
            let radius = (radii / 8.0).max(0.8);
            let (x, z) = (x0 + (i as f64 + 0.5) * PX, z0 + (j as f64 + 0.5) * PX);
            let height = top as f64;
            let conifer = radius < 0.17 * height && height > 8.0;
            let crown_base = if conifer { 0.12 * height } else { (height - 2.2 * radius).clamp(0.2 * height, 0.45 * height) };
            Some(Tree { x, z, ground: ground.ground_bilinear(x, z), height, crown_radius: radius, crown_base, conifer })
        })
        .collect();
    trees.sort_by(|a, b| a.z.total_cmp(&b.z).then(a.x.total_cmp(&b.x)));
    trees
}

const ICO_FACES: [[u32; 3]; 20] = [
    [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
    [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
];

/// Icosphere (subdivided once): 42 vertices, 80 triangles, unit radius.
fn icosphere() -> (Vec<[f64; 3]>, Vec<u32>) {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let mut v: Vec<[f64; 3]> = vec![[-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0], [0.0, -1.0, t], [0.0, 1.0, t], [0.0, -1.0, -t], [0.0, 1.0, -t], [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0]];
    let f: [[u32; 3]; 20] = ICO_FACES;
    let mut mid = std::collections::HashMap::new();
    let mut idx = Vec::with_capacity(240);
    let mut m = |a: u32, b: u32, v: &mut Vec<[f64; 3]>| -> u32 {
        *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
            let (p, q) = (v[a as usize], v[b as usize]);
            v.push([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0, (p[2] + q[2]) / 2.0]);
            v.len() as u32 - 1
        })
    };
    for [a, b, c] in f {
        let (ab, bc, ca) = (m(a, b, &mut v), m(b, c, &mut v), m(c, a, &mut v));
        idx.extend_from_slice(&[a, ab, ca, b, bc, ab, c, ca, bc, ab, bc, ca]);
    }
    for p in v.iter_mut() {
        let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        *p = p.map(|x| x / l);
    }
    (v, idx)
}

/// Icosahedron: 12 vertices, 20 triangles, unit radius.
fn icosahedron() -> (Vec<[f64; 3]>, Vec<u32>) {
    // the subdivided sphere keeps the 12 original (normalised) vertices first
    let (v, _) = icosphere();
    (v[..12].to_vec(), ICO_FACES.iter().flatten().copied().collect())
}

fn octahedron() -> (Vec<[f64; 3]>, Vec<u32>) {
    let v = vec![[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
    let idx = vec![2, 4, 0, 2, 1, 4, 2, 5, 1, 2, 0, 5, 3, 0, 4, 3, 4, 1, 3, 1, 5, 3, 5, 0];
    (v, idx)
}

fn foliage_colour(id: u64, conifer: bool) -> [f32; 3] {
    let h = crate::appearance::hash01(id * 2654435761 + 11);
    let base = if conifer { [0.14, 0.24, 0.13] } else { [0.24, 0.36, 0.14] };
    let warm = [0.36, 0.40, 0.17];
    let k = 0.8 + 0.4 * crate::appearance::hash01(id * 97 + 3);
    let t = if conifer { 0.0 } else { h * 0.6 };
    [0, 1, 2].map(|c| ((base[c] + (warm[c] - base[c]) * t) * k).min(1.0))
}

/// Mesh for a set of trees: full = icosphere crowns with trunks, else octahedron crowns only.
fn trees_mesh(trees: &[Tree], ids: &[usize], full: bool) -> MeshData {
    let mats = vec![
        Material { name: "foliage".into(), base_color: [1.0, 1.0, 1.0, 1.0], roughness: 0.9, ..Default::default() },
        Material { name: "bark".into(), base_color: [1.0, 1.0, 1.0, 1.0], roughness: 0.95, ..Default::default() },
    ];
    let mut m = MeshData { materials: mats, ..Default::default() };
    let (sphere, sidx) = icosphere();
    let (ico, iidx) = icosahedron();
    let (oct, oidx) = octahedron();
    let to8 = |c: [f32; 3]| [(c[0].clamp(0.0, 1.0) * 255.0) as u8, (c[1].clamp(0.0, 1.0) * 255.0) as u8, (c[2].clamp(0.0, 1.0) * 255.0) as u8, 255];
    let hash = crate::appearance::hash01;
    for (local, &ti) in ids.iter().enumerate() {
        let t = &trees[ti];
        let seed = ((t.x * 100.0) as i64 as u64).wrapping_mul(31) ^ ((t.z * 100.0) as i64 as u64);
        let ry = ((t.height - t.crown_base) / 2.0).max(0.6);
        let cy = t.ground + t.crown_base + ry;
        let rx = t.crown_radius;
        let col = foliage_colour(seed, t.conifer);
        // crown = blobs (centre, horizontal radius, vertical radius); a broadleaf crown is a
        // cluster of leaf masses, which breaks the silhouette the way real crowns look
        let blobs: Vec<([f64; 3], f64, f64)> = if !full || t.conifer {
            vec![([t.x, cy, t.z], rx, ry)]
        } else {
            let n = (3.0 + rx).clamp(4.0, 7.0) as usize;
            let mut v = vec![([t.x, cy + 0.1 * ry, t.z], 0.68 * rx, 0.72 * ry)];
            let a0 = hash(seed) as f64 * std::f64::consts::TAU;
            for k in 1..n {
                let h = |s: u64| hash(seed.wrapping_add(k as u64 * 1013 + s)) as f64;
                let a = a0 + k as f64 * std::f64::consts::TAU / (n - 1) as f64 + 0.5 * (h(1) - 0.5);
                let d = rx * (0.38 + 0.18 * h(2));
                let r = rx * (0.48 + 0.14 * h(3));
                let y = cy + ry * (0.5 * (h(4) - 0.5) - 0.1);
                v.push(([t.x + d * a.cos(), y, t.z + d * a.sin()], r, (r / rx) * ry * 1.05));
            }
            v
        };
        for (bi, &(c, bx, by)) in blobs.iter().enumerate() {
            let (unit, uidx) = if !full { (&oct, &oidx) } else if t.conifer { (&sphere, &sidx) } else { (&ico, &iidx) };
            let bseed = seed.wrapping_add(bi as u64 * 7907);
            let tone = 0.86 + 0.24 * hash(bseed + 5);
            let mut pos = Vec::with_capacity(unit.len());
            let mut nrm = Vec::with_capacity(unit.len());
            let mut cols = Vec::with_capacity(unit.len());
            for (k, u) in unit.iter().enumerate() {
                // per-vertex jitter: lumpy leaf masses, every tree different
                let j = if full { 0.86 + 0.26 * hash(bseed.wrapping_add(k as u64 * 7919)) as f64 } else { 1.0 };
                let mut sx = bx * j;
                if t.conifer {
                    // cone: radius shrinks linearly to the top
                    sx *= (1.0 - (u[1] + 1.0) / 2.0) * 1.15 + 0.05;
                }
                let p = [c[0] + u[0] * sx, c[1] + u[1] * by * j, c[2] + u[2] * sx];
                pos.push(p);
                // normals of the whole crown (radial from its centre): soft, rounded light
                nrm.push(crate::mesh::normalize([(p[0] - t.x) / rx, (p[1] - cy) / ry, (p[2] - t.z) / rx]).map(|v| v as f32));
                // lower and inner leaves darker (self-shadowing), the top catches the sky
                let up = ((p[1] - (cy - ry)) / (2.0 * ry)).clamp(0.0, 1.0) as f32;
                let shade = (0.55 + 0.55 * up) * tone * (0.92 + 0.16 * hash(bseed.wrapping_add(k as u64 * 31)));
                cols.push(to8(col.map(|c| c * shade)));
            }
            m.push(0, &pos, Some(&nrm), None, Some(&cols), Some(local as u32), uidx);
        }
        if full {
            // five-sided trunk from the ground into the crown
            let r = 0.1 + 0.015 * t.height;
            let top = cy - ry * 0.3;
            let mut tp = Vec::new();
            for k in 0..5 {
                let a = k as f64 * std::f64::consts::TAU / 5.0;
                tp.push([t.x + r * a.cos(), t.ground - 0.2, t.z + r * a.sin()]);
                tp.push([t.x + r * 0.6 * a.cos(), top, t.z + r * 0.6 * a.sin()]);
            }
            let mut ti = Vec::new();
            for k in 0..5u32 {
                let (a, b, c, d) = (2 * k, 2 * k + 1, (2 * k + 2) % 10, (2 * k + 3) % 10);
                ti.extend_from_slice(&[a, b, c, c, b, d]);
            }
            let bark = [to8([0.30, 0.24, 0.18]); 10];
            m.push(1, &tp, None, None, Some(&bark), Some(local as u32), &ti);
        }
    }
    m.features = FeatureTable {
        count: ids.len(),
        columns: vec![
            Column { name: "class".into(), values: ColumnValues::Str(ids.iter().map(|_| Some("tree".into())).collect()) },
            Column { name: "height".into(), values: ColumnValues::F64(ids.iter().map(|&i| Some((trees[i].height * 10.0).round() / 10.0)).collect()) },
            Column { name: "crown_diameter".into(), values: ColumnValues::F64(ids.iter().map(|&i| Some((trees[i].crown_radius * 20.0).round() / 10.0)).collect()) },
            Column { name: "conifer".into(), values: ColumnValues::Bool(ids.iter().map(|&i| Some(trees[i].conifer)).collect()) },
        ],
    };
    m
}

const LEAF_TREES: usize = 2500;
const PARENT_TREES: usize = 30_000;

pub fn tree_tree(trees: &[Tree], out: &Output, name: &str) -> Result<TileNode> {
    let ids: Vec<usize> = (0..trees.len()).collect();
    node(trees, ids, out, name)
}

fn node(trees: &[Tree], ids: Vec<usize>, out: &Output, id: &str) -> Result<TileNode> {
    let mut bounds = Bounds::EMPTY;
    for &i in &ids {
        let t = &trees[i];
        bounds.add([t.x - t.crown_radius * 1.15, t.ground - 0.2, t.z - t.crown_radius * 1.15]);
        bounds.add([t.x + t.crown_radius * 1.15, t.ground + t.height * 1.1, t.z + t.crown_radius * 1.15]);
    }
    let size = (bounds.max[0] - bounds.min[0]).max(bounds.max[2] - bounds.min[2]);
    if ids.len() <= LEAF_TREES || size < 40.0 {
        let m = trees_mesh(trees, &ids, true);
        let content = out.write(id, &Tile { layers: vec![Layer::Mesh(m.to_layer("trees"))], engineering: None })?;
        return Ok(TileNode { bounds, error: 0.0, refine: Refine::Replace, content: Some(content), children: vec![] });
    }
    // parent: the biggest crowns as octahedra
    let mut by_size = ids.clone();
    by_size.sort_by(|a, b| trees[*b].crown_radius.total_cmp(&trees[*a].crown_radius));
    by_size.truncate(PARENT_TREES);
    let dropped = if ids.len() > PARENT_TREES { trees[by_size[by_size.len() - 1]].crown_radius * 2.0 } else { 0.0 };
    let max_r = trees[by_size[0]].crown_radius;
    let m = trees_mesh(trees, &by_size, false);
    let content = out.write(id, &Tile { layers: vec![Layer::Mesh(m.to_layer("trees"))], engineering: None })?;
    let (cx, cz) = ((bounds.min[0] + bounds.max[0]) / 2.0, (bounds.min[2] + bounds.max[2]) / 2.0);
    let mut quads: [Vec<usize>; 4] = Default::default();
    for i in ids {
        quads[(trees[i].x >= cx) as usize + 2 * (trees[i].z >= cz) as usize].push(i);
    }
    let children = quads.into_par_iter().enumerate().filter(|(_, q)| !q.is_empty()).map(|(q, v)| node(trees, v, out, &format!("{id}{q}"))).collect::<Result<Vec<_>>>()?;
    let child_err = children.iter().map(|c| c.error).fold(0.0, f64::max);
    Ok(TileNode { bounds, error: (0.45 * max_r).max(dropped).max(child_err * 2.0), refine: Refine::Replace, content: Some(content), children })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field with three gaussian crowns of known size: each found once, near its real height.
    #[test]
    fn finds_each_crown_once() {
        let mut c = Cloud::default();
        let crowns = [(20.0f32, 20.0f32, 12.0f32, 4.0f32), (40.0, 22.0, 8.0, 3.0), (30.0, 45.0, 15.0, 5.0)];
        for zi in 0..240 {
            for xi in 0..240 {
                let (x, z) = (xi as f32 * 0.25, zi as f32 * 0.25);
                c.pos.push([x, 0.0, z]);
                c.class.push(2);
                c.intensity.push(100);
                for (cx, cz, h, r) in crowns {
                    let d2 = (x - cx).powi(2) + (z - cz).powi(2);
                    if d2 < r * r {
                        c.pos.push([x, h * (1.0 - 0.5 * d2 / (r * r)), z]);
                        c.class.push(5);
                        c.intensity.push(100);
                    }
                }
            }
        }
        let g = crate::lidar::rasterize(&c, 1.0);
        let t = detect(&c, &g);
        assert_eq!(t.len(), 3, "{t:?}");
        for (cx, cz, h, r) in crowns {
            let f = t.iter().find(|t| ((t.x - cx as f64).powi(2) + (t.z - cz as f64).powi(2)).sqrt() < 1.0).expect("crown found");
            assert!((f.height - h as f64).abs() < 0.8, "height {} vs {h}", f.height);
            assert!((f.crown_radius - r as f64).abs() < 1.5, "radius {} vs {r}", f.crown_radius);
        }
        let m = trees_mesh(&t, &[0, 1, 2], true);
        assert_eq!(m.features.count, 3);
        assert!(m.triangles() > 3 * 60);
    }
}
