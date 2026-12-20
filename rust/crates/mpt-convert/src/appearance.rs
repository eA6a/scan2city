//! Realistic appearance from the LiDAR itself, with no imagery:
//!
//! - **Ground**: a pseudo-orthophoto. At the scanner's 1064 nm wavelength asphalt returns little
//!   energy, concrete and soil more, and grass a lot, so the ground-return intensity separates
//!   roads, paving and lawns. The vegetation classes and water class are blended in. Ambient
//!   occlusion from the surface model (sky-view factor over ground, buildings and trees) darkens
//!   ground near walls and under canopy, the way it looks in real light.
//! - **Buildings**: roof colour per building from the intensity of its own roof returns (dark
//!   painted iron returns little, light roofs a lot), drawn from a palette of real roofing
//!   colours. Roofs get ribbed long-run sheeting running down the slope, flat roofs a membrane,
//!   walls weatherboard with a window per 3 m bay and floor. Small sheds get no windows.
//!
//! The colours are synthesised: LiDAR measures no hue. Brightness, layout and every edge are
//! measured.

use crate::lidar::{Cloud, Raster};
use crate::mesh::MeshData;
use mpt_format::{Material, Texture};
use rayon::prelude::*;

/// A colour image over the local frame: pixel (i, j) covers x0 + i*px .. +px, z0 + j*px .. +px.
pub struct Ortho {
    pub x0: f64,
    pub z0: f64,
    pub px: f64,
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[f32; 3]>,
    /// The ground as photos from the street show it, finer.
    pub near: Option<crate::photos::Mosaic>,
}

/// Roof-return intensity per 1 m cell, normalised 0..1 over all roofs (NaN = no roof return).
pub struct RoofIntensity {
    x0: f64,
    z0: f64,
    cell: f64,
    w: usize,
    h: usize,
    v: Vec<f32>,
    /// mean aerial-photo colour per roof cell (empty without imagery)
    photo: Vec<[f32; 3]>,
}

impl RoofIntensity {
    /// Takes each roof cell's colour from a true-colour orthophoto.
    pub fn set_photo(&mut self, o: &Ortho) {
        self.photo = (0..self.w * self.h)
            .into_par_iter()
            .map(|g| {
                if self.v[g].is_nan() {
                    return [f32::NAN; 3];
                }
                let (x, z) = (self.x0 + (g % self.w) as f64 * self.cell, self.z0 + (g / self.w) as f64 * self.cell);
                o.mean(x, z, x + self.cell, z + self.cell)
            })
            .collect();
    }

    /// Per-channel median of the photo colour of the roof cells under `pts` (None without imagery
    /// or when nothing was hit). The median ignores the edge cells a leaning or slightly shifted
    /// photo fills with ground or shadow.
    pub fn photo_under(&self, pts: impl Iterator<Item = [f64; 3]>) -> Option<[f32; 3]> {
        if self.photo.is_empty() {
            return None;
        }
        let mut ch: [Vec<f32>; 3] = Default::default();
        for p in pts {
            let i = ((p[0] - self.x0) / self.cell).floor();
            let j = ((p[2] - self.z0) / self.cell).floor();
            if i < 0.0 || j < 0.0 || i as usize >= self.w || j as usize >= self.h {
                continue;
            }
            let c = self.photo[j as usize * self.w + i as usize];
            if !c[0].is_nan() {
                for k in 0..3 {
                    ch[k].push(c[k]);
                }
            }
        }
        if ch[0].is_empty() {
            return None;
        }
        Some(ch.map(|mut v| {
            v.sort_by(f32::total_cmp);
            v[v.len() / 2]
        }))
    }

    /// Mean normalised roof intensity under a set of xz positions (None when nothing was hit).
    pub fn mean_under(&self, pts: impl Iterator<Item = [f64; 3]>) -> Option<f32> {
        let (mut s, mut n) = (0f32, 0f32);
        for p in pts {
            let i = ((p[0] - self.x0) / self.cell).floor();
            let j = ((p[2] - self.z0) / self.cell).floor();
            if i < 0.0 || j < 0.0 || i as usize >= self.w || j as usize >= self.h {
                continue;
            }
            let v = self.v[j as usize * self.w + i as usize];
            if !v.is_nan() {
                s += v;
                n += 1.0;
            }
        }
        (n > 0.0).then(|| s / n)
    }
}

impl Ortho {
    /// The mean colour of the ground points per pixel; gaps under cars take their surroundings'
    /// (None: the cloud has no colours).
    pub(crate) fn from_ground(cloud: &Cloud, r: &Raster, px: f64) -> Option<Ortho> {
        let colours = cloud.rgb.as_ref()?;
        let (w, h) = ((r.w as f64 * r.cell / px).ceil() as usize, (r.h as f64 * r.cell / px).ceil() as usize);
        let mut sum = vec![[0f32; 4]; w * h];
        for ((p, c), rgb) in cloud.pos.iter().zip(&cloud.class).zip(colours) {
            if *c != 2 {
                continue;
            }
            let (i, j) = (((p[0] as f64 - r.x0) / px) as usize, ((p[2] as f64 - r.z0) / px) as usize);
            if i < w && j < h {
                let s = &mut sum[j * w + i];
                for k in 0..3 {
                    s[k] += rgb[k] as f32 / 255.0;
                }
                s[3] += 1.0;
            }
        }
        let mut rgb: Vec<[f32; 3]> = sum.iter().map(|s| if s[3] > 0.0 { [s[0] / s[3], s[1] / s[3], s[2] / s[3]] } else { [f32::NAN; 3] }).collect();
        drop(sum);
        for _ in 0..(1.5 / px) as usize {
            let prev = rgb.clone();
            rgb.par_iter_mut().enumerate().filter(|(_, v)| v[0].is_nan()).for_each(|(q, v)| {
                let (i, j) = (q % w, q / w);
                let (mut s, mut n) = ([0f32; 3], 0f32);
                for b in j.saturating_sub(1)..=(j + 1).min(h - 1) {
                    for a in i.saturating_sub(1)..=(i + 1).min(w - 1) {
                        let c = prev[b * w + a];
                        if !c[0].is_nan() {
                            s = [s[0] + c[0], s[1] + c[1], s[2] + c[2]];
                            n += 1.0;
                        }
                    }
                }
                if n > 0.0 {
                    *v = s.map(|x| x / n);
                }
            });
        }
        Some(Ortho { x0: r.x0, z0: r.z0, px, w, h, rgb, near: None })
    }

    /// Mean colour over [xa, xb] x [za, zb] (NaN where nothing is known).
    pub fn mean(&self, xa: f64, za: f64, xb: f64, zb: f64) -> [f32; 3] {
        let i0 = ((xa - self.x0) / self.px).floor().max(0.0) as usize;
        let j0 = ((za - self.z0) / self.px).floor().max(0.0) as usize;
        let i1 = (((xb - self.x0) / self.px).ceil().max(0.0) as usize).min(self.w);
        let j1 = (((zb - self.z0) / self.px).ceil().max(0.0) as usize).min(self.h);
        let (mut s, mut n) = ([0f32; 3], 0f32);
        for j in j0..j1 {
            for i in i0..i1 {
                let p = self.rgb[j * self.w + i];
                if !p[0].is_nan() {
                    s = [s[0] + p[0], s[1] + p[1], s[2] + p[2]];
                    n += 1.0;
                }
            }
        }
        if n == 0.0 { [f32::NAN; 3] } else { s.map(|v| v / n) }
    }

    /// Fills the pixels this image does not know (NaN) from `other`.
    pub fn fill_from(&mut self, other: &Ortho) {
        let (x0, z0, px, w) = (self.x0, self.z0, self.px, self.w);
        self.rgb.par_iter_mut().enumerate().filter(|(_, p)| p[0].is_nan()).for_each(|(k, p)| {
            let (x, z) = (x0 + (k % w) as f64 * px, z0 + (k / w) as f64 * px);
            let c = other.mean(x, z, x + px, z + px);
            *p = if c[0].is_nan() { [0.4, 0.42, 0.35] } else { c };
        });
    }
}

pub struct Look {
    pub ortho: Ortho,
    pub roofs: RoofIntensity,
}

fn percentile(mut v: Vec<u16>, q: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let k = ((v.len() - 1) as f64 * q) as usize;
    *v.select_nth_unstable(k).1 as f32
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Integer hash -> 0..1 (stable across runs).
pub fn hash01(mut x: u64) -> f32 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^= x >> 33;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

// sRGB albedos of real surfaces (measured reflectances, roughly)
const ASPHALT: [f32; 3] = [0.24, 0.24, 0.25];
const CONCRETE: [f32; 3] = [0.66, 0.64, 0.60];
const SOIL: [f32; 3] = [0.52, 0.45, 0.35];
const GRASS_DRY: [f32; 3] = [0.52, 0.56, 0.33];
const GRASS: [f32; 3] = [0.33, 0.47, 0.20];
const LITTER: [f32; 3] = [0.30, 0.31, 0.19];
const WATER: [f32; 3] = [0.20, 0.30, 0.34];

/// Pseudo-orthophoto at `px` metres per pixel plus the roof-intensity grid, from one pass over
/// the points. `ground` is the terrain raster (heights for the occlusion).
pub fn look(cloud: &Cloud, ground: &Raster, px: f64) -> Look {
    let (x0, z0) = (ground.x0, ground.z0);
    let w = ((ground.w as f64 * ground.cell) / px).ceil() as usize;
    let h = ((ground.h as f64 * ground.cell) / px).ceil() as usize;
    let n = w * h;

    // intensity scale from the ground returns: 2nd..98th percentile -> 0..1
    let gi: Vec<u16> = cloud.intensity.iter().zip(&cloud.class).filter(|(_, c)| **c == 2).map(|(i, _)| *i).step_by(7).collect();
    let (lo, hi) = (percentile(gi.clone(), 0.02), percentile(gi, 0.98).max(1.0));
    let ri: Vec<u16> = cloud.intensity.iter().zip(&cloud.class).filter(|(_, c)| **c == 6).map(|(i, _)| *i).step_by(3).collect();
    let (rlo, rhi) = (percentile(ri.clone(), 0.02), percentile(ri, 0.98).max(1.0));
    eprintln!("appearance: ground intensity {lo}..{hi}, roof intensity {rlo}..{rhi}");

    // per pixel: ground intensity sum / count, low-vegetation, canopy, water and all-return counts
    let mut gsum = vec![0f32; n];
    let mut gcnt = vec![0u16; n];
    let mut low = vec![0u16; n];
    let mut canopy = vec![0u16; n];
    let mut water = vec![0u16; n];
    let mut all = vec![0u16; n];
    // DSM at the terrain cell (max of ground, building and tree returns) for the occlusion
    let mut dsm: Vec<f32> = ground.ground.clone();
    let mut rsum = vec![0f32; ground.w * ground.h];
    let mut rcnt = vec![0u16; ground.w * ground.h];
    for (k, p) in cloud.pos.iter().enumerate() {
        let (x, z) = (p[0] as f64, p[2] as f64);
        let i = ((x - x0) / px) as usize;
        let j = ((z - z0) / px) as usize;
        if i >= w || j >= h {
            continue;
        }
        let q = j * w + i;
        let c = cloud.class[k];
        all[q] = all[q].saturating_add(1);
        match c {
            2 => {
                gsum[q] += ((cloud.intensity[k] as f32 - lo) / (hi - lo)).clamp(0.0, 1.0);
                gcnt[q] += 1;
            }
            3 => low[q] = low[q].saturating_add(1),
            4 | 5 => canopy[q] = canopy[q].saturating_add(1),
            9 => water[q] = water[q].saturating_add(1),
            _ => {}
        }
        let gi = ((x - x0) / ground.cell) as usize;
        let gj = ((z - z0) / ground.cell) as usize;
        if gi < ground.w && gj < ground.h {
            let g = gj * ground.w + gi;
            if matches!(c, 2 | 4 | 5 | 6) && p[1] > dsm[g] {
                dsm[g] = p[1];
            }
            if c == 6 {
                rsum[g] += ((cloud.intensity[k] as f32 - rlo) / (rhi - rlo)).clamp(0.0, 1.0);
                rcnt[g] += 1;
            }
        }
    }

    // ground intensity where no ground was hit (under roofs and dense trees): spread from the
    // nearest measured pixels, a few dilation passes then the median
    let mut t: Vec<f32> = (0..n).map(|q| if gcnt[q] > 0 { gsum[q] / gcnt[q] as f32 } else { f32::NAN }).collect();
    for _ in 0..12 {
        let prev = t.clone();
        t.par_iter_mut().enumerate().filter(|(_, v)| v.is_nan()).for_each(|(q, v)| {
            let (i, j) = (q % w, q / w);
            let (mut s, mut c) = (0f32, 0f32);
            for (di, dj) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                let (a, b) = (i as i64 + di, j as i64 + dj);
                if a >= 0 && b >= 0 && (a as usize) < w && (b as usize) < h {
                    let u = prev[b as usize * w + a as usize];
                    if !u.is_nan() {
                        s += u;
                        c += 1.0;
                    }
                }
            }
            if c > 0.0 {
                *v = s / c;
            }
        });
    }
    let med = {
        let mut m: Vec<f32> = t.iter().copied().filter(|v| !v.is_nan()).step_by(17).collect();
        m.sort_by(|a, b| a.total_cmp(b));
        m.get(m.len() / 2).copied().unwrap_or(0.5)
    };
    // light 3x3 blur of the intensity: one pixel of laser footprint noise is not texture
    let raw = t.clone();
    t.par_iter_mut().enumerate().for_each(|(q, v)| {
        let (i, j) = ((q % w) as i64, (q / w) as i64);
        let (mut s, mut c) = (0f32, 0f32);
        for dj in -1..=1i64 {
            for di in -1..=1i64 {
                let (a, b) = (i + di, j + dj);
                if a >= 0 && b >= 0 && (a as usize) < w && (b as usize) < h {
                    let u = raw[b as usize * w + a as usize];
                    if !u.is_nan() {
                        let k = if di == 0 && dj == 0 { 4.0 } else { 1.0 };
                        s += u * k;
                        c += k;
                    }
                }
            }
        }
        *v = if c > 0.0 { s / c } else { med };
    });

    let ao = sky_view(&dsm, ground);
    // class fractions over ~2.5 m (one pixel's handful of returns is noise, not a hedge)
    let frac = |c: &[u16]| -> Vec<f32> {
        let f: Vec<f32> = (0..n).map(|q| c[q] as f32 / all[q].max(1) as f32).collect();
        box_blur(&f, w, h, 2)
    };
    let (low, canopy, water) = (frac(&low), frac(&canopy), frac(&water));

    let rgb: Vec<[f32; 3]> = (0..n)
        .into_par_iter()
        .map(|q| {
            let (i, j) = (q % w, q / w);
            let ti = t[q];
            // paved: asphalt (dark) -> concrete (light); soil in between when moderately bright
            let paved = mix(ASPHALT, CONCRETE, smoothstep(0.12, 0.55, ti));
            let paved = mix(paved, SOIL, 0.25 * smoothstep(0.3, 0.5, ti) * (1.0 - smoothstep(0.5, 0.7, ti)));
            // grass: bright in NIR; low-vegetation returns confirm it
            // low-vegetation returns mean grass, unless the surface is as dark as asphalt and they are
            // few (a verge or a parked trailer's edge); dense low returns are grass even when dark
            // (wet pasture reflects little at 1064 nm)
            let g_w = smoothstep(0.42, 0.62, ti).max((low[q] * 2.0).min(1.0) * smoothstep(0.1, 0.25, ti).max(smoothstep(0.5, 0.8, low[q])));
            // under canopy the beam reaching the ground is weak (energy split over returns), so a
            // low intensity there means shade, not asphalt: trust the vegetation instead
            let g_w = g_w.max((canopy[q] * 1.6).min(1.0));
            let (wx, wz) = (x0 + i as f64 * px, z0 + j as f64 * px);
            let grass = mix(GRASS, GRASS_DRY, (value_noise(wx / 9.0, wz / 9.0, 1) * 0.45 + smoothstep(0.75, 1.0, ti) * 0.4).min(1.0));
            let mut c = mix(paved, grass, g_w);
            // under canopy: leaf litter and shade
            c = mix(c, LITTER, canopy[q].min(1.0) * 0.5);
            if water[q] > 0.3 {
                c = WATER;
            }
            // occlusion, sampled bilinearly from the terrain-cell grid
            let fx = ((x0 + (i as f64 + 0.5) * px - ground.x0) / ground.cell - 0.5).clamp(0.0, (ground.w - 1) as f64);
            let fz = ((z0 + (j as f64 + 0.5) * px - ground.z0) / ground.cell - 0.5).clamp(0.0, (ground.h - 1) as f64);
            let (gi, gj) = ((fx as usize).min(ground.w.saturating_sub(2)), (fz as usize).min(ground.h.saturating_sub(2)));
            let (u, v) = ((fx - gi as f64) as f32, (fz - gj as f64) as f32);
            let s = |a: usize, b: usize| ao[b * ground.w + a];
            let occ = (s(gi, gj) * (1.0 - u) + s(gi + 1, gj) * u) * (1.0 - v) + (s(gi, gj + 1) * (1.0 - u) + s(gi + 1, gj + 1) * u) * v;
            // fine grain so large lawns and car parks are not flat colour
            let grain = 0.9 + 0.12 * value_noise(wx / 3.0, wz / 3.0, 2) + 0.05 * hash01(q as u64);
            c.map(|x| (x * occ * grain).clamp(0.0, 1.0))
        })
        .collect();

    let v: Vec<f32> = (0..ground.w * ground.h).map(|g| if rcnt[g] > 0 { rsum[g] / rcnt[g] as f32 } else { f32::NAN }).collect();
    Look { ortho: Ortho { x0, z0, px, w, h, rgb, near: None }, roofs: RoofIntensity { x0: ground.x0, z0: ground.z0, cell: ground.cell, w: ground.w, h: ground.h, v, photo: vec![] } }
}

/// Separable box blur of radius `r` pixels.
fn box_blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0f32; v.len()];
    tmp.par_chunks_mut(w).enumerate().for_each(|(j, row)| {
        for (i, o) in row.iter_mut().enumerate() {
            let (a, b) = (i.saturating_sub(r), (i + r).min(w - 1));
            *o = v[j * w + a..=j * w + b].iter().sum::<f32>() / (b - a + 1) as f32;
        }
    });
    let mut out = vec![0f32; v.len()];
    out.par_chunks_mut(w).enumerate().for_each(|(j, row)| {
        let (a, b) = (j.saturating_sub(r), (j + r).min(h - 1));
        for (i, o) in row.iter_mut().enumerate() {
            *o = (a..=b).map(|jj| tmp[jj * w + i]).sum::<f32>() / (b - a + 1) as f32;
        }
    });
    out
}

/// Smooth value noise 0..1 on a unit lattice (bilinear with smoothstep).
fn value_noise(x: f64, z: f64, seed: u64) -> f32 {
    let (xi, zi) = (x.floor(), z.floor());
    let (u, v) = (smoothstep(0.0, 1.0, (x - xi) as f32), smoothstep(0.0, 1.0, (z - zi) as f32));
    let hsh = |a: f64, b: f64| hash01((a as i64 as u64).wrapping_mul(73856093) ^ (b as i64 as u64).wrapping_mul(19349663) ^ seed.wrapping_mul(83492791));
    let (a, b, c, d) = (hsh(xi, zi), hsh(xi + 1.0, zi), hsh(xi, zi + 1.0), hsh(xi + 1.0, zi + 1.0));
    (a * (1.0 - u) + b * u) * (1.0 - v) + (c * (1.0 - u) + d * u) * v
}

/// Sky-view factor of the ground per terrain cell from the surface model: 8 directions, horizon
/// angle searched out to 24 m. Returns a light factor 0.5 (deep shade) .. 1 (open sky).
fn sky_view(dsm: &[f32], r: &Raster) -> Vec<f32> {
    let (w, h) = (r.w as i64, r.h as i64);
    let dirs: Vec<(f64, f64)> = (0..8).map(|k| (k as f64 * std::f64::consts::FRAC_PI_4).sin_cos()).collect();
    (0..r.w * r.h)
        .into_par_iter()
        .map(|k| {
            let (x, z) = ((k % r.w) as i64, (k / r.w) as i64);
            let here = r.ground[k] + 0.3;
            let mut sky = 0f64;
            for &(s, c) in &dirs {
                let mut tan_max = 0f64;
                for step in 1..=16 {
                    let d = step as f64 * 1.5;
                    let (a, b) = (x + (c * d / r.cell).round() as i64, z + (s * d / r.cell).round() as i64);
                    if a < 0 || b < 0 || a >= w || b >= h {
                        break;
                    }
                    let t = (dsm[(b * w + a) as usize] - here) as f64 / d;
                    tan_max = tan_max.max(t);
                }
                sky += 1.0 - (tan_max.atan()).sin();
            }
            (0.5 + 0.5 * (sky / 8.0)) as f32
        })
        .collect()
}

/// JPEG of the orthophoto over [xa, xb] x [za, zb], at most `max_px` pixels a side.
pub fn ortho_texture(o: &Ortho, xa: f64, za: f64, xb: f64, zb: f64, max_px: usize) -> Texture {
    let span = (xb - xa).max(zb - za);
    let near = o.near.as_ref().filter(|n| n.covers(xa, za, xb, zb));
    let size = ((span / if near.is_some() { crate::photos::PX } else { o.px }).round() as usize).clamp(8, max_px);
    let (tw, th) = (((xb - xa) / span * size as f64).ceil().max(4.0) as usize, ((zb - za) / span * size as f64).ceil().max(4.0) as usize);
    let (sx, sz) = ((xb - xa) / tw as f64, (zb - za) / th as f64);
    // box filter over the source pixels each texel covers (antialiased downsampling)
    let mut buf = vec![0u8; tw * th * 3];
    buf.par_chunks_mut(tw * 3).enumerate().for_each(|(j, row)| {
        for i in 0..tw {
            let (ax, az) = (xa + i as f64 * sx, za + j as f64 * sz);
            if let Some(c) = near.and_then(|n| n.mean(ax, az, ax + sx, az + sz)) {
                row[i * 3..i * 3 + 3].copy_from_slice(&c.map(|v| (v * 255.0).round() as u8));
                continue;
            }
            let i0 = (((ax - o.x0) / o.px).floor().max(0.0) as usize).min(o.w - 1);
            let j0 = (((az - o.z0) / o.px).floor().max(0.0) as usize).min(o.h - 1);
            let i1 = (((ax + sx - o.x0) / o.px).ceil() as usize).clamp(i0 + 1, o.w);
            let j1 = (((az + sz - o.z0) / o.px).ceil() as usize).clamp(j0 + 1, o.h);
            let mut s = [0f32; 3];
            let mut c = 0f32;
            for jj in j0..j1 {
                for ii in i0..i1 {
                    let p = o.rgb[jj * o.w + ii];
                    s = [s[0] + p[0], s[1] + p[1], s[2] + p[2]];
                    c += 1.0;
                }
            }
            for ch in 0..3 {
                row[i * 3 + ch] = ((s[ch] / c.max(1.0)) * 255.0).round() as u8;
            }
        }
    });
    jpeg(&buf, tw, th, 84, 33071)
}

pub(crate) fn jpeg(rgb: &[u8], w: usize, h: usize, quality: u8, wrap: u16) -> Texture {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8).expect("jpeg encode");
    Texture { mime: "image/jpeg".into(), data: out, wrap: [wrap, wrap] }
}

/// UVs for terrain vertices: the tile's orthophoto spans exactly [xa, xb] x [za, zb].
pub fn ortho_uvs(pos: &[[f64; 3]], xa: f64, za: f64, xb: f64, zb: f64) -> Vec<[f32; 2]> {
    pos.iter().map(|p| [((p[0] - xa) / (xb - xa)) as f32, ((p[2] - za) / (zb - za)) as f32]).collect()
}

pub fn terrain_material() -> Material {
    Material { name: "terrain".into(), base_color: [1.0, 1.0, 1.0, 1.0], roughness: 0.95, base_color_tex: Some(0), ..Default::default() }
}

// ---------------------------------------------------------------------------------------------
// Buildings

/// One facade bay: 3 m wide, 3 m tall (u, v in bays), weatherboard with a window.
const BAY: f64 = 3.0;
/// Roof sheeting repeat: 4 ribs over 1.2 m.
const SHEET: f64 = 1.2;

pub fn building_materials() -> (Vec<Material>, Vec<Texture>) {
    let mats = vec![
        Material { name: "walls".into(), base_color: [1.0, 1.0, 1.0, 1.0], roughness: 0.85, base_color_tex: Some(0), ..Default::default() },
        Material { name: "roofs".into(), base_color: [1.0, 1.0, 1.0, 1.0], roughness: 0.55, metallic: 0.15, base_color_tex: Some(1), ..Default::default() },
    ];
    (mats, vec![facade_texture(), roof_texture()])
}

/// Weatherboard bay with one window (row 0 = floor level, so v = height / 3 m).
fn facade_texture() -> Texture {
    let n = 128usize;
    let mut buf = vec![0u8; n * n * 3];
    for y in 0..n {
        for x in 0..n {
            let (u, v) = ((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
            // boards every 0.15 m (20 per 3 m bay): a shadow line under each lap
            let board = (v * 20.0).fract();
            let mut c = [0.97f32, 0.97, 0.96].map(|k| k * (0.9 + 0.1 * smoothstep(0.0, 0.25, board)));
            // window: sill at 0.9 m, head at 2.4 m, 1.4 m wide, centred; 6 cm frame
            let (wx0, wx1, wy0, wy1) = (0.27f32, 0.73, 0.30, 0.80);
            if u > wx0 && u < wx1 && v > wy0 && v < wy1 {
                let frame = 0.02;
                if u < wx0 + frame || u > wx1 - frame || v < wy0 + frame || v > wy1 - frame || (u - 0.5).abs() < frame * 0.5 {
                    c = [0.92, 0.92, 0.90];
                } else {
                    // glass: dark with a soft sky reflection towards the top
                    let r = 0.2 + 0.3 * ((v - wy0) / (wy1 - wy0)).powf(1.5);
                    c = [r * 0.8, r * 0.92, r * 1.08];
                }
            }
            // sill shadow
            if u > wx0 && u < wx1 && v > wy0 - 0.03 && v <= wy0 {
                c = c.map(|k| k * 0.7);
            }
            for ch in 0..3 {
                buf[(y * n + x) * 3 + ch] = (c[ch].clamp(0.0, 1.0) * 255.0) as u8;
            }
        }
    }
    jpeg(&buf, n, n, 90, 10497)
}

/// Long-run roof sheeting: 4 trapezoidal ribs across u; column 0..4 is plain (flat roofs).
fn roof_texture() -> Texture {
    let n = 128usize;
    let mut buf = vec![0u8; n * n * 3];
    for y in 0..n {
        for x in 0..n {
            let u = (x as f32 + 0.5) / n as f32;
            let r = (u * 4.0).fract();
            // rib: raised 15% of the pitch, lit on one side and shaded on the other
            let k = if r < 0.06 { 1.12 } else if r < 0.15 { 0.78 } else { 0.95 + 0.04 * ((y as f32 * 0.7).sin() * 0.5 + 0.5) };
            let k = if x < 4 { 1.0 } else { k };
            for ch in 0..3 {
                buf[(y * n + x) * 3 + ch] = ((k / 1.12) * 255.0) as u8;
            }
        }
    }
    jpeg(&buf, n, n, 90, 10497)
}

// sRGB roofing colours (painted long-run iron, tiles, membranes)
const ROOFS: [[f32; 3]; 9] = [
    [0.17, 0.17, 0.18], // charcoal / ebony
    [0.28, 0.29, 0.30], // ironsand
    [0.42, 0.43, 0.44], // grey friars
    [0.46, 0.20, 0.15], // pioneer red
    [0.25, 0.33, 0.25], // karaka green
    [0.29, 0.35, 0.42], // slate blue
    [0.58, 0.34, 0.24], // terracotta tile
    [0.68, 0.64, 0.55], // sandstone
    [0.82, 0.82, 0.80], // zincalume / off-white
];
const WALLS: [[f32; 3]; 6] = [[0.93, 0.91, 0.86], [0.86, 0.87, 0.85], [0.84, 0.79, 0.70], [0.74, 0.77, 0.79], [0.90, 0.86, 0.78], [0.62, 0.62, 0.60]];

fn lum(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Roof and wall colours for one building: the roof's colour from the aerial photo when there is
/// one, else its brightness follows its measured intensity and the hue is a roofing colour of
/// that brightness picked per building.
pub fn building_colours(id: u64, intensity: Option<f32>, photo: Option<[f32; 3]>, flat: bool, footprint_m2: f64) -> ([u8; 4], [u8; 4]) {
    let roof = if let Some(c) = photo {
        // a touch of contrast: the photo's haze flattens roofs toward grey
        c.map(|v| ((v - 0.45) * 1.12 + 0.45).clamp(0.03, 0.97))
    } else if flat {
        let g = 0.38 + 0.3 * intensity.unwrap_or(0.4);
        [g, g, g * 0.98]
    } else {
        let target = 0.16 + 0.6 * intensity.unwrap_or(hash01(id * 7 + 1));
        let mut cands: Vec<[f32; 3]> = ROOFS.iter().copied().filter(|c| (lum(*c) - target).abs() < 0.12).collect();
        if cands.is_empty() {
            cands = vec![*ROOFS.iter().min_by(|a, b| (lum(**a) - target).abs().total_cmp(&(lum(**b) - target).abs())).unwrap()];
        }
        cands[(hash01(id * 13 + 5) * cands.len() as f32) as usize % cands.len()]
    };
    let wall = if footprint_m2 > 600.0 { [0.70, 0.70, 0.68] } else { WALLS[(hash01(id * 31 + 3) * WALLS.len() as f32) as usize % WALLS.len()] };
    let to = |c: [f32; 3]| [(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, 255];
    (to(roof), to(wall))
}

/// Per-building facade code a viewer reads from the wall vertex colour's alpha:
/// `kind << 6 | style << 4 | floors`. kind 0 house, 1 apartment / commercial, 2 tower;
/// style 0..3 picks one window family for the whole building; floors (0..15) is how many storeys
/// get windows, 0 on a plain face (sheds, garages, faces narrower than a bay).
pub fn facade_code(kind: u8, style: u8, floors: u8) -> u8 {
    (kind.min(3) << 6) | (style.min(3) << 4) | floors.min(15)
}

/// Building kind for `facade_code` from its measured size.
pub fn facade_kind(height: f64, footprint_m2: f64, floors: u8) -> u8 {
    if height >= 12.0 {
        2
    } else if footprint_m2 >= 600.0 || (floors >= 2 && footprint_m2 >= 250.0) {
        1
    } else {
        0
    }
}

/// UVs for one building's unwelded triangles (3 vertices each), plus one facade code per vertex
/// (see `facade_code`; 255 on roofs).
///
/// Walls are in bays from the base (v = height / 3 m). Each wall face is fitted with a whole
/// number of bays: u runs from an integer at one corner to an integer at the other, so a window
/// is never cut at a corner whatever the face's length or direction. Each face starts at its own
/// integer offset, so neighbouring faces pick different modules. Pitched roofs get the sheeting
/// running down the slope, flat roofs the plain columns.
/// `windows`: false for sheds and garages (the wall uses only the plain band under the sills).
pub fn building_uvs(pos: &[[f64; 3]], walls: &[u32], roofs: &[u32], base: f64, windows: bool, id: u64, height: f64, footprint_m2: f64) -> (Vec<[f32; 2]>, Vec<u8>) {
    let mut uv = vec![[0f32; 2]; pos.len()];
    let mut code = vec![255u8; pos.len()];
    // relative to a whole-metre corner of the building: small UV values keep 16-bit UVs exact
    let o = pos.first().map_or([0.0; 3], |p| p.map(|v| v.floor()));
    let normal = |t: &[u32]| {
        let [a, b, c] = [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]];
        crate::mesh::normalize(crate::mesh::cross(crate::mesh::sub(b, a), crate::mesh::sub(c, a)))
    };

    // group wall triangles into faces: same direction (2 degree bins) and plane (0.3 m bins)
    struct Face {
        key: (i64, i64),
        lo: f64,
        hi: f64,
        top: f64,
    }
    let mut faces: Vec<Face> = Vec::new();
    let mut tri_face = Vec::with_capacity(walls.len() / 3);
    for t in walls.chunks_exact(3) {
        let n = normal(t);
        let (tx, tz) = (-n[2] as f64, n[0] as f64);
        let ang = (n[2] as f64).atan2(n[0] as f64).to_degrees();
        let d = pos[t[0] as usize][0] * n[0] as f64 + pos[t[0] as usize][2] * n[2] as f64;
        let key = ((ang / 2.0).round() as i64, (d / 0.3).round() as i64);
        let fi = match faces.iter().position(|f| f.key == key) {
            Some(i) => i,
            None => {
                faces.push(Face { key, lo: f64::MAX, hi: f64::MIN, top: f64::MIN });
                faces.len() - 1
            }
        };
        for &i in t {
            let p = [pos[i as usize][0] - o[0], pos[i as usize][1], pos[i as usize][2] - o[2]];
            let along = p[0] * tx + p[2] * tz;
            let f = &mut faces[fi];
            f.lo = f.lo.min(along);
            f.hi = f.hi.max(along);
            f.top = f.top.max(p[1] - base);
        }
        tri_face.push(fi);
    }
    // eave: the lowest top of the long faces (gable ends reach the ridge, the sides stop at the eave)
    let eave = faces.iter().filter(|f| f.hi - f.lo >= 2.0).map(|f| f.top).fold(f64::MAX, f64::min);
    let eave = if eave == f64::MAX { height } else { eave };
    let floors = if windows { ((eave / BAY).round() as i64).clamp(1, 15) as u8 } else { 0 };
    let kind = facade_kind(height, footprint_m2, floors);
    let style = (hash01(id * 17 + 9) * 4.0) as u8 % 4;

    for (ti, t) in walls.chunks_exact(3).enumerate() {
        let n = normal(t);
        let (tx, tz) = (-n[2] as f64, n[0] as f64); // along the wall
        let f = &faces[tri_face[ti]];
        let len = f.hi - f.lo;
        let fitted = windows && len >= 2.0;
        let bays = (len / BAY).round().max(1.0);
        let offset = (hash01(id * 131 + tri_face[ti] as u64 * 7 + 3) as f64 * 8.0).floor();
        let c = facade_code(kind, style, if fitted { floors } else { 0 });
        for &i in t {
            let p = [pos[i as usize][0] - o[0], pos[i as usize][1], pos[i as usize][2] - o[2]];
            let along = p[0] * tx + p[2] * tz;
            let u = if fitted { offset + (along - f.lo) / len.max(1e-6) * bays } else { along / BAY };
            let up = if fitted { (p[1] - base) / BAY } else { 0.05 + 0.2 * ((p[1] - base) / BAY).clamp(0.0, 1.0) };
            uv[i as usize] = [u as f32, up as f32];
            code[i as usize] = c;
        }
    }
    for t in roofs.chunks_exact(3) {
        let n = normal(t);
        let horiz = ((n[0] * n[0] + n[2] * n[2]) as f64).sqrt();
        for &i in t {
            let p = [pos[i as usize][0] - o[0], pos[i as usize][1], pos[i as usize][2] - o[2]];
            uv[i as usize] = if horiz < 0.08 {
                [0.01, (p[2] / SHEET) as f32]
            } else {
                let (dx, dz) = (n[0] as f64 / horiz, n[2] as f64 / horiz); // downslope
                [((p[0] * -dz + p[2] * dx) / SHEET) as f32, ((p[0] * dx + p[2] * dz) / SHEET) as f32]
            };
        }
    }
    (uv, code)
}

/// Attach textures and the material table of `building_materials` to a mesh (in place).
pub fn dress(m: &mut MeshData) {
    let (mats, tex) = building_materials();
    m.materials = mats;
    m.textures = tex;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 7 m wall gets 2 whole bays (u from an integer to that integer + 2) and the house code;
    /// a 1.5 m wall stays plain.
    #[test]
    fn walls_get_whole_bays() {
        // two vertical quads facing -z: 7 m long and 1.5 m long, 2.7 m tall, base 0
        let quad = |x0: f64, x1: f64, z: f64| vec![[x0, 0.0, z], [x0, 2.7, z], [x1, 2.7, z], [x0, 0.0, z], [x1, 2.7, z], [x1, 0.0, z]];
        let mut pos = quad(0.0, 7.0, 0.0);
        pos.extend(quad(20.0, 21.5, 5.0));
        let walls: Vec<u32> = (0..pos.len() as u32).collect();
        let (uv, code) = building_uvs(&pos, &walls, &[], 0.0, true, 1, 4.5, 80.0);
        let us: Vec<f32> = uv[..6].iter().map(|t| t[0]).collect();
        let (lo, hi) = (us.iter().cloned().fold(f32::MAX, f32::min), us.iter().cloned().fold(f32::MIN, f32::max));
        assert!((lo - lo.round()).abs() < 1e-4 && (hi - lo - 2.0).abs() < 1e-4, "u {lo}..{hi}");
        assert_eq!(code[0] & 15, 1, "one storey of windows");
        assert_eq!(code[0] >> 6, 0, "a house");
        assert_eq!(code[6] & 15, 0, "the narrow wall is plain");
    }

    /// A road strip of dark returns through a bright lawn: the road comes out grey and darker,
    /// the lawn green; roofs get a colour whose brightness follows their intensity.
    #[test]
    fn intensity_separates_road_from_lawn() {
        let mut c = Cloud::default();
        for zi in 0..160 {
            for xi in 0..160 {
                let (x, z) = (xi as f32 * 0.25, zi as f32 * 0.25);
                let road = (16.0..22.0).contains(&x);
                c.pos.push([x, 0.0, z]);
                c.class.push(2);
                c.intensity.push(if road { 300 + (xi * 7 % 50) as u16 } else { 3000 + (zi * 13 % 400) as u16 });
            }
        }
        let g = crate::lidar::rasterize(&c, 1.0);
        let l = look(&c, &g, 0.5);
        let px = |x: f64, z: f64| l.ortho.rgb[((z - l.ortho.z0) / l.ortho.px) as usize * l.ortho.w + ((x - l.ortho.x0) / l.ortho.px) as usize];
        let (road, lawn) = (px(19.0, 20.0), px(6.0, 20.0));
        assert!(lum(road) < 0.6 * lum(lawn), "road {road:?} lawn {lawn:?}");
        assert!(lawn[1] > lawn[0] && lawn[1] > lawn[2], "lawn is green {lawn:?}");
        assert!((road[0] - road[2]).abs() < 0.05, "road is grey {road:?}");
        let (dark, _) = building_colours(1, Some(0.05), None, false, 100.0);
        let (light, _) = building_colours(1, Some(0.95), None, false, 100.0);
        assert!(lum(dark.map(|v| v as f32 / 255.0)[..3].try_into().unwrap()) < lum(light.map(|v| v as f32 / 255.0)[..3].try_into().unwrap()));
    }

    #[test]
    fn photo_colours_terrain_gaps_and_roofs() {
        // a red photo over the left half only; the pseudo-orthophoto is green
        let green = Ortho { x0: 0.0, z0: 0.0, px: 1.0, w: 10, h: 10, rgb: vec![[0.2, 0.6, 0.2]; 100], near: None };
        let mut photo = Ortho { x0: 0.0, z0: 0.0, px: 0.5, w: 20, h: 20, rgb: vec![[f32::NAN; 3]; 400], near: None };
        for j in 0..20 {
            for i in 0..10 {
                photo.rgb[j * 20 + i] = [0.7, 0.2, 0.1];
            }
        }
        photo.fill_from(&green);
        assert_eq!(photo.rgb[5 * 20 + 3], [0.7, 0.2, 0.1]);
        assert_eq!(photo.rgb[5 * 20 + 15], [0.2, 0.6, 0.2], "gap filled from the pseudo-orthophoto");
        // roof cells: everything but one corner cell on the right
        let mut roofs = RoofIntensity { x0: 0.0, z0: 0.0, cell: 1.0, w: 10, h: 10, v: vec![0.5; 100], photo: vec![] };
        roofs.v[0] = f32::NAN;
        assert!(roofs.photo_under([[2.5, 0.0, 2.5]].into_iter()).is_none(), "no photo yet");
        roofs.set_photo(&photo);
        // median over 3 red cells and 1 green: red
        let c = roofs.photo_under([[1.5, 0.0, 1.5], [2.5, 0.0, 2.5], [3.5, 0.0, 3.5], [8.5, 0.0, 8.5]].into_iter()).unwrap();
        assert!((c[0] - 0.7).abs() < 1e-6 && (c[1] - 0.2).abs() < 1e-6, "{c:?}");
        let (roof, _) = building_colours(1, Some(0.9), Some(c), false, 100.0);
        assert!(roof[0] > roof[1] * 2, "the photo wins over the intensity guess: {roof:?}");
    }
}
