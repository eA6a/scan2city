//! Round-trip validation of the building reconstruction: fly a simulated airborne LiDAR survey
//! over a known 3D model, reconstruct from the points, and measure the result against the model.
//! Airborne scanners see the top surface only, so the comparison is 2.5D: footprint overlap,
//! roof height error and volume.

use crate::lidar::{Cloud, Raster};
use crate::mesh::MeshData;

#[derive(Debug, Clone)]
pub struct SurveyOptions {
    /// Ground distance between pulses, metres.
    pub spacing: f64,
    /// Vertical noise (1 sigma), metres.
    pub noise: f64,
    /// Ground scanned around the model, metres.
    pub margin: f64,
    pub seed: u64,
}

impl Default for SurveyOptions {
    fn default() -> Self {
        SurveyOptions { spacing: 0.25, noise: 0.03, margin: 8.0, seed: 1 }
    }
}

/// What a LiDAR classifier would call the surface of a material, by its name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Built,
    Vegetation,
    Vehicle,
}

pub fn kind(material: &str) -> Kind {
    let n = material.to_ascii_lowercase();
    const VEG: [&str; 14] = ["bark", "frond", "shrub", "bougain", "athl", "grass", "turf", "tree", "leaf", "palm", "foliage", "hedge", "plant", "veg"];
    const CAR: [&str; 6] = ["car", "tyre", "tire", "vehicle", "truck", "bus"];
    if VEG.iter().any(|v| n.contains(v)) {
        Kind::Vegetation
    } else if CAR.iter().any(|v| n.starts_with(v)) {
        Kind::Vehicle
    } else {
        Kind::Built
    }
}

/// Z-buffer the mesh from above at the given sample positions: (top height, its material).
fn rasterize_top(m: &MeshData, x0: f64, z0: f64, res: f64, w: usize, h: usize, jitter: &dyn Fn(usize, usize) -> (f64, f64)) -> (Vec<f64>, Vec<u32>) {
    let mut top = vec![f64::NAN; w * h];
    let mut mat = vec![u32::MAX; w * h];
    for (mi, g) in &m.groups {
        for t in g.chunks_exact(3) {
            let [a, b, c] = [m.pos[t[0] as usize], m.pos[t[1] as usize], m.pos[t[2] as usize]];
            let det = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
            if det.abs() < 1e-12 {
                continue; // vertical: invisible from above
            }
            let (minx, maxx) = (a[0].min(b[0]).min(c[0]), a[0].max(b[0]).max(c[0]));
            let (minz, maxz) = (a[2].min(b[2]).min(c[2]), a[2].max(b[2]).max(c[2]));
            let i0 = (((minx - x0) / res).floor() as i64 - 1).max(0) as usize;
            let i1 = ((((maxx - x0) / res).ceil() as i64 + 1).max(0) as usize).min(w.saturating_sub(1));
            let j0 = (((minz - z0) / res).floor() as i64 - 1).max(0) as usize;
            let j1 = ((((maxz - z0) / res).ceil() as i64 + 1).max(0) as usize).min(h.saturating_sub(1));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let (jx, jz) = jitter(i, j);
                    let (px, pz) = (x0 + (i as f64 + 0.5) * res + jx, z0 + (j as f64 + 0.5) * res + jz);
                    let l1 = ((b[0] - px) * (c[2] - pz) - (c[0] - px) * (b[2] - pz)) / det;
                    let l2 = ((c[0] - px) * (a[2] - pz) - (a[0] - px) * (c[2] - pz)) / det;
                    let l3 = 1.0 - l1 - l2;
                    if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
                        continue;
                    }
                    let y = l1 * a[1] + l2 * b[1] + l3 * c[1];
                    let k = j * w + i;
                    if top[k].is_nan() || y > top[k] {
                        top[k] = y;
                        mat[k] = *mi;
                    }
                }
            }
        }
    }
    (top, mat)
}

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn gauss(&mut self) -> f64 {
        let (u, v) = (self.f().max(1e-12), self.f());
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

/// Simulated classified survey of `m` standing on flat ground at its lowest point, classified
/// as a production classifier would: vegetation materials 3/5 (low/high), vehicles 1, other
/// surfaces 0.3 m or more above the ground 6 (building), the rest 2 (ground).
pub fn simulate(m: &MeshData, o: &SurveyOptions) -> Cloud {
    let b = m.bounds();
    let (x0, z0) = (b.min[0] - o.margin, b.min[2] - o.margin);
    let w = ((b.max[0] + o.margin - x0) / o.spacing).ceil() as usize;
    let h = ((b.max[2] + o.margin - z0) / o.spacing).ceil() as usize;
    let mut rng = Rng(o.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    // pulses are not on a perfect grid: ±30 % jitter
    let jit: Vec<(f64, f64)> = (0..w * h).map(|_| ((rng.f() - 0.5) * 0.6 * o.spacing, (rng.f() - 0.5) * 0.6 * o.spacing)).collect();
    let jitter = |i: usize, j: usize| jit[j * w + i];
    let (top, mat) = rasterize_top(m, x0, z0, o.spacing, w, h, &jitter);
    let kinds: Vec<Kind> = m.materials.iter().map(|mt| kind(&mt.name)).collect();
    let ground = b.min[1];
    let mut c = Cloud::default();
    for j in 0..h {
        for i in 0..w {
            let (jx, jz) = jitter(i, j);
            let (x, z) = (x0 + (i as f64 + 0.5) * o.spacing + jx, z0 + (j as f64 + 0.5) * o.spacing + jz);
            let (t, mi) = (top[j * w + i], mat[j * w + i]);
            let above = !t.is_nan() && t > ground + 0.3;
            let class = match (above, kinds.get(mi as usize).copied().unwrap_or(Kind::Built)) {
                (false, _) => 2,
                (true, Kind::Vegetation) => {
                    if t > ground + 2.0 {
                        5
                    } else {
                        3
                    }
                }
                (true, Kind::Vehicle) => 1,
                (true, Kind::Built) => 6,
            };
            let y = if above { t } else { ground } + rng.gauss() * o.noise;
            c.pos.push([x as f32, y as f32, z as f32]);
            c.class.push(class);
            c.intensity.push(match class {
                6 => 900,
                5 | 3 => 250,
                _ => 400,
            });
        }
    }
    c
}

/// Reconstruction quality against the original model (2.5D, top surface).
#[derive(Debug, Clone, serde::Serialize)]
pub struct Metrics {
    /// footprint intersection over union
    pub footprint_iou: f64,
    pub footprint_m2_original: f64,
    pub footprint_m2_reconstructed: f64,
    /// roof height error inside both footprints, metres
    pub height_rmse_m: f64,
    pub height_mae_m: f64,
    pub height_p95_m: f64,
    /// share of the footprint where the roof is within 0.5 m
    pub within_50cm: f64,
    pub volume_m3_original: f64,
    pub volume_m3_reconstructed: f64,
    pub volume_error_pct: f64,
    pub triangles_original: usize,
    pub triangles_reconstructed: usize,
}

/// The original model without vegetation and vehicles: what a building reconstruction should match.
pub fn built_only(m: &MeshData) -> MeshData {
    let mut out = m.clone();
    out.groups.retain(|(mi, _)| m.materials.get(*mi as usize).map_or(true, |mt| kind(&mt.name) == Kind::Built));
    out
}

/// Compare two meshes in the same frame on a `res` grid. Footprint = surface at least `min_height`
/// above `ground`: the reconstruction's own building threshold, so planters and other low site
/// objects are left out of both sides. Vegetation and vehicles on the original are ignored.
/// Also returns a PNG map: original heights | reconstructed heights | agreement (grey: both,
/// red: missed, blue: extra, amber: roof off by more than 0.5 m), north up.
pub fn compare(original: &MeshData, rec: &MeshData, ground: f64, min_height: f64, res: f64) -> (Metrics, Vec<u8>) {
    let built = built_only(original);
    let original = &built;
    let mut b = original.bounds();
    b.union(&rec.bounds());
    let (x0, z0) = (b.min[0] - 1.0, b.min[2] - 1.0);
    let w = ((b.max[0] + 1.0 - x0) / res).ceil() as usize;
    let h = ((b.max[2] + 1.0 - z0) / res).ceil() as usize;
    let none = |_: usize, _: usize| (0.0, 0.0);
    let (ta, _) = rasterize_top(original, x0, z0, res, w, h, &none);
    let (tb, _) = rasterize_top(rec, x0, z0, res, w, h, &none);
    let inside = |t: f64| !t.is_nan() && t > ground + min_height;
    // parts narrower than a metre (compound and garden walls, posts, masts) are not buildings
    let r = (0.5 / res).round() as usize;
    let fa = open_square(&ta.iter().map(|&t| inside(t)).collect::<Vec<_>>(), w, h, r);
    let fb = open_square(&tb.iter().map(|&t| inside(t)).collect::<Vec<_>>(), w, h, r);
    let (mut ia, mut ib, mut both, mut va, mut vb) = (0usize, 0usize, 0usize, 0.0, 0.0);
    let mut errs = vec![];
    for k in 0..w * h {
        let (a, bb) = (fa[k], fb[k]);
        if a {
            ia += 1;
            va += ta[k] - ground;
        }
        if bb {
            ib += 1;
            vb += tb[k] - ground;
        }
        if a && bb {
            both += 1;
            errs.push((tb[k] - ta[k]).abs());
        }
    }
    let png = diff_png(&ta, &tb, &fa, &fb, w, h, ground, true);
    let cell = res * res;
    errs.sort_by(f64::total_cmp);
    let n = errs.len().max(1) as f64;
    (
        Metrics {
            footprint_iou: both as f64 / (ia + ib - both).max(1) as f64,
            footprint_m2_original: ia as f64 * cell,
            footprint_m2_reconstructed: ib as f64 * cell,
            height_rmse_m: (errs.iter().map(|e| e * e).sum::<f64>() / n).sqrt(),
            height_mae_m: errs.iter().sum::<f64>() / n,
            height_p95_m: errs.get((errs.len() as f64 * 0.95) as usize).copied().unwrap_or(0.0),
            within_50cm: errs.iter().filter(|&&e| e <= 0.5).count() as f64 / n,
            volume_m3_original: va * cell,
            volume_m3_reconstructed: vb * cell,
            volume_error_pct: if va > 0.0 { (vb - va) / va * 100.0 } else { 0.0 },
            triangles_original: original.triangles(),
            triangles_reconstructed: rec.triangles(),
        },
        png,
    )
}

/// A reconstruction measured against the survey it came from (no reference model): the class-6
/// returns at least `min_height` above the ground raster, gridded at `res` (mean height per
/// cell, scan-line gaps closed), against the reconstructed top surface. `footprint_iou` is then
/// the overlap with the classified building points, `*_original` is the point side, and the
/// height errors are roof-to-points. The PNG is the agreement panel only, at up to 2,400 px.
pub fn compare_cloud(cloud: &Cloud, ground: &Raster, rec: &MeshData, min_height: f64, res: f64) -> (CloudMetrics, Vec<u8>) {
    let above = |i: usize| {
        let p = cloud.pos[i];
        cloud.class[i] == 6 && p[1] as f64 > ground.ground_at(p[0] as f64, p[2] as f64) + min_height
    };
    let bld: Vec<usize> = (0..cloud.pos.len()).filter(|&i| above(i)).collect();
    let mut b = rec.bounds();
    for &i in &bld {
        b.add(cloud.pos[i].map(|v| v as f64));
    }
    let (x0, z0) = (b.min[0] - 1.0, b.min[2] - 1.0);
    let w = ((b.max[0] + 1.0 - x0) / res).ceil() as usize;
    let h = ((b.max[2] + 1.0 - z0) / res).ceil() as usize;
    let g = |k: usize| ground.ground_at(x0 + ((k % w) as f64 + 0.5) * res, z0 + ((k / w) as f64 + 0.5) * res);
    let (mut sum, mut cnt) = (vec![0.0f64; w * h], vec![0u32; w * h]);
    for &i in &bld {
        let p = cloud.pos[i];
        let k = ((p[2] as f64 - z0) / res) as usize * w + ((p[0] as f64 - x0) / res) as usize;
        sum[k] += p[1] as f64;
        cnt[k] += 1;
    }
    // heights above the local ground
    let ta: Vec<f64> = (0..w * h).map(|k| if cnt[k] > 0 { sum[k] / cnt[k] as f64 - g(k) } else { f64::NAN }).collect();
    let (tb, _) = rasterize_top(rec, x0, z0, res, w, h, &|_, _| (0.0, 0.0));
    let tb: Vec<f64> = tb.iter().enumerate().map(|(k, &t)| if t.is_nan() { t } else { t - g(k) }).collect();
    let r = (0.5 / res).round() as usize;
    let occupied: Vec<bool> = cnt.iter().map(|&c| c > 0).collect();
    // close scan-line gaps (one cell), then drop parts narrower than a metre on both sides
    let closed: Vec<bool> = open_square(&occupied.iter().map(|o| !o).collect::<Vec<_>>(), w, h, 1).iter().map(|b| !b).collect();
    let fa = open_square(&closed, w, h, r);
    let fb = open_square(&tb.iter().map(|&t| !t.is_nan() && t > min_height).collect::<Vec<_>>(), w, h, r);
    let (mut ia, mut ib, mut both, mut va, mut vb) = (0usize, 0usize, 0usize, 0.0, 0.0);
    let mut errs = vec![];
    for k in 0..w * h {
        if fa[k] {
            ia += 1;
            if !ta[k].is_nan() {
                va += ta[k];
            }
        }
        if fb[k] {
            ib += 1;
            vb += tb[k];
        }
        if fa[k] && fb[k] {
            both += 1;
            if !ta[k].is_nan() {
                errs.push((tb[k] - ta[k]).abs());
            }
        }
    }
    let png = diff_png(&ta, &tb, &fa, &fb, w, h, 0.0, false);
    let cell = res * res;
    // ISPRS-style: area completeness / correctness, also with a one-cell tolerance at the
    // boundary (a gridded reference is up to a cell off at every edge), and per object
    let near = |f: &[bool], k: usize| {
        let (x, z) = ((k % w) as i64, (k / w) as i64);
        (-1..=1).any(|dz| {
            (-1..=1).any(|dx| {
                let (xx, zz) = (x + dx, z + dz);
                xx >= 0 && zz >= 0 && (xx as usize) < w && (zz as usize) < h && f[zz as usize * w + xx as usize]
            })
        })
    };
    let (mut miss_t, mut extra_t) = (0usize, 0usize);
    for k in 0..w * h {
        if fa[k] && !fb[k] && !near(&fb, k) {
            miss_t += 1;
        }
        if fb[k] && !fa[k] && !near(&fa, k) {
            extra_t += 1;
        }
    }
    let (comp, n_obj) = crate::reconstruct::components(&fa, w, h);
    let (mut area, mut hit) = (vec![0usize; n_obj], vec![0usize; n_obj]);
    for k in 0..w * h {
        if comp[k] != u32::MAX {
            area[comp[k] as usize] += 1;
            if fb[k] {
                hit[comp[k] as usize] += 1;
            }
        }
    }
    let objects: Vec<ObjectClass> = [(5.0, 10.0), (10.0, 20.0), (20.0, 50.0), (50.0, f64::INFINITY)]
        .iter()
        .map(|&(lo, hi)| {
            let ids: Vec<usize> = (0..n_obj).filter(|&c| (lo..hi).contains(&(area[c] as f64 * cell))).collect();
            let found = ids.iter().filter(|&&c| hit[c] * 2 >= area[c]).count();
            ObjectClass { min_m2: lo, max_m2: hi, reference: ids.len(), detected: found }
        })
        .collect();
    errs.sort_by(f64::total_cmp);
    let n = errs.len().max(1) as f64;
    let extras = CloudMetrics {
        completeness: both as f64 / ia.max(1) as f64,
        correctness: both as f64 / ib.max(1) as f64,
        completeness_tolerant: 1.0 - miss_t as f64 / ia.max(1) as f64,
        correctness_tolerant: 1.0 - extra_t as f64 / ib.max(1) as f64,
        objects,
        area: Metrics {
            footprint_iou: both as f64 / (ia + ib - both).max(1) as f64,
            footprint_m2_original: ia as f64 * cell,
            footprint_m2_reconstructed: ib as f64 * cell,
            height_rmse_m: (errs.iter().map(|e| e * e).sum::<f64>() / n).sqrt(),
            height_mae_m: errs.iter().sum::<f64>() / n,
            height_p95_m: errs.get((errs.len() as f64 * 0.95) as usize).copied().unwrap_or(0.0),
            within_50cm: errs.iter().filter(|&&e| e <= 0.5).count() as f64 / n,
            volume_m3_original: va * cell,
            volume_m3_reconstructed: vb * cell,
            volume_error_pct: if va > 0.0 { (vb - va) / va * 100.0 } else { 0.0 },
            triangles_original: 0,
            triangles_reconstructed: rec.triangles(),
        },
    };
    (extras, png)
}

/// [`compare_cloud`] results: the area metrics plus ISPRS-style completeness and correctness.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CloudMetrics {
    /// share of the building-point footprint that is reconstructed
    pub completeness: f64,
    /// share of the reconstructed footprint that has building points
    pub correctness: f64,
    /// the same, not counting cells within one cell of the other side's boundary
    pub completeness_tolerant: f64,
    pub correctness_tolerant: f64,
    /// building-point objects by size, and how many are at least half reconstructed
    pub objects: Vec<ObjectClass>,
    pub area: Metrics,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ObjectClass {
    pub min_m2: f64,
    pub max_m2: f64,
    pub reference: usize,
    pub detected: usize,
}

fn diff_png(ta: &[f64], tb: &[f64], fa: &[bool], fb: &[bool], w: usize, h: usize, ground: f64, heights: bool) -> Vec<u8> {
    let panels = if heights { 3 } else { 1 };
    let step = w.div_ceil(if heights { 600 } else { 2400 }).max(1);
    let (pw, ph) = (w.div_ceil(step), h.div_ceil(step));
    let top = ta.iter().chain(tb).filter(|t| !t.is_nan()).fold(ground + 1.0, |m, &t| m.max(t)) - ground;
    let grey = |t: f64| {
        if t.is_nan() {
            [0u8; 3]
        } else {
            [((t - ground) / top * 235.0 + 20.0).clamp(0.0, 255.0) as u8; 3]
        }
    };
    let mut rgb = vec![0u8; pw * panels * ph * 3];
    for j in 0..ph {
        for i in 0..pw {
            let k = (j * step).min(h - 1) * w + (i * step).min(w - 1);
            let agree = match (fa[k], fb[k]) {
                (true, true) if (ta[k] - tb[k]).abs() > 0.5 => [255, 190, 0],
                (true, true) => [170, 170, 170],
                (true, false) => [235, 60, 60],
                (false, true) => [60, 120, 255],
                _ => [0, 0, 0],
            };
            let cs = if heights { vec![grey(ta[k]), grey(tb[k]), agree] } else { vec![agree] };
            for (panel, c) in cs.into_iter().enumerate() {
                let o = (j * pw * panels + panel * pw + i) * 3;
                rgb[o..o + 3].copy_from_slice(&c);
            }
        }
    }
    png_rgb(&rgb, pw * panels, ph)
}

/// Minimal PNG writer (8-bit RGB, stored deflate blocks): no image dependency for a debug map.
fn png_rgb(rgb: &[u8], w: usize, h: usize) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for row in rgb.chunks_exact(w * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (n, b) in blocks.iter().enumerate() {
        z.push((n + 1 == blocks.len()) as u8);
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut bsum) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        bsum = (bsum + a) % 65521;
    }
    z.extend_from_slice(&((bsum << 16) | a).to_be_bytes());
    let mut out = vec![0x89u8, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
    let mut chunk = |ty: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = ty.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc(&c).to_be_bytes());
    };
    let mut ihdr = vec![];
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

/// Morphological opening with a (2r+1)² square, in O(n) via summed-area tables.
fn open_square(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let box_sum = |m: &[bool]| {
        let mut s = vec![0u32; (w + 1) * (h + 1)];
        for z in 0..h {
            for x in 0..w {
                s[(z + 1) * (w + 1) + x + 1] = m[z * w + x] as u32 + s[z * (w + 1) + x + 1] + s[(z + 1) * (w + 1) + x] - s[z * (w + 1) + x];
            }
        }
        move |x: usize, z: usize| {
            let (x0, z0, x1, z1) = (x.saturating_sub(r), z.saturating_sub(r), (x + r + 1).min(w), (z + r + 1).min(h));
            (s[z1 * (w + 1) + x1] + s[z0 * (w + 1) + x0] - s[z0 * (w + 1) + x1] - s[z1 * (w + 1) + x0], ((x1 - x0) * (z1 - z0)) as u32)
        }
    };
    let s = box_sum(m);
    let ero: Vec<bool> = (0..w * h)
        .map(|k| {
            let (n, all) = s(k % w, k / w);
            n == all
        })
        .collect();
    let s = box_sum(&ero);
    (0..w * h).map(|k| m[k] && s(k % w, k / w).0 > 0).collect()
}
