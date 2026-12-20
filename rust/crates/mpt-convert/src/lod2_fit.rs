//! LoD2 roof parameters from the fitted roof planes of a reconstructed building: the OSM Simple 3D
//! Buildings attributes (`roof:shape`, `roof:height`, `roof:direction`, `roof:angle`) that the
//! renderers (`mpt-lod2`) turn back into a roof.
//!
//! The planes that matter (sloped, ≥ 3 % of the roof) are grouped by the way they face:
//! - none: flat; one: skillion facing its aspect;
//! - two facing apart, meeting at a ridge: gabled, ridge across their aspect;
//! - two steep-and-shallow tiers facing the same ways: mansard;
//! - a main opposite pair plus end planes: hipped; small high ends: half-hipped; four equal: pyramidal;
//! - several wings, axis-aligned with similar pitch: gabled or hipped by whether planes face all four ways;
//! - anything else: `complex` (rendered from the mesh / as flat).

use crate::reconstruct::{BuildingInfo, RoofPlane};
use mpt_lod2::RoofShape;

/// A fitted LoD2 roof.
#[derive(Debug, Clone, PartialEq)]
pub struct Lod2 {
    /// `None`: no simple shape fits (`roof:shape=complex`)
    pub shape: Option<RoofShape>,
    /// top above the ground, m
    pub height: f64,
    /// ridge or apex above the eaves, m
    pub roof_height: f64,
    /// gable/hip: ridge azimuth in [0, 180); skillion: the azimuth it faces; degrees from north
    pub direction: Option<f64>,
    /// mean pitch of the sloped planes, degrees
    pub angle: f64,
    /// area-weighted RMS of the points about their planes, m
    pub rmse: f64,
}

impl Lod2 {
    pub fn shape_name(&self) -> &'static str {
        self.shape.map_or("complex", |s| s.name())
    }

    /// The `mpt-lod2` roof, for building this one.
    pub fn roof(&self) -> mpt_lod2::Roof {
        mpt_lod2::Roof {
            shape: self.shape.unwrap_or(RoofShape::Flat),
            height: self.height,
            min_height: 0.0,
            roof_height: self.roof_height,
            direction: self.direction,
            angle: Some(self.angle),
            across: false,
        }
    }
}

const SLOPED_DEG: f64 = 5.0;

/// Angle between two azimuths, 0..180.
fn az_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Circular mean of axial angles (period 180), area-weighted.
fn axial_mean(v: &[(f64, f64)]) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for &(a, w) in v {
        s += w * (2.0 * a).to_radians().sin();
        c += w * (2.0 * a).to_radians().cos();
    }
    (s.atan2(c).to_degrees() / 2.0).rem_euclid(180.0)
}

fn weighted_median(mut v: Vec<(f64, f64)>) -> f64 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = v.iter().map(|x| x.1).sum();
    let mut acc = 0.0;
    for (x, w) in &v {
        acc += w;
        if acc >= total / 2.0 {
            return *x;
        }
    }
    v.last().map_or(0.0, |x| x.0)
}

/// Fit the LoD2 roof of one building.
pub fn fit(b: &BuildingInfo) -> Lod2 {
    let planes = &b.planes;
    let total: f64 = planes.iter().map(|p| p.area_m2).sum::<f64>().max(1e-9);
    let rmse = (planes.iter().map(|p| p.rmse * p.rmse * p.area_m2).sum::<f64>() / total).sqrt();
    let main: Vec<usize> = (0..planes.len()).filter(|&i| planes[i].slope_deg > SLOPED_DEG && planes[i].area_m2 >= (0.03 * total).max(2.0)).collect();
    let flat_area: f64 = planes.iter().filter(|p| p.slope_deg <= SLOPED_DEG).map(|p| p.area_m2).sum();
    let sloped_area: f64 = main.iter().map(|&i| planes[i].area_m2).sum();
    let mut out = Lod2 { shape: Some(RoofShape::Flat), height: b.height, roof_height: 0.0, direction: None, angle: 0.0, rmse };
    if main.is_empty() || flat_area > 2.0 * sloped_area {
        return out;
    }
    let p = |i: usize| &planes[i];
    let eave = weighted_median(main.iter().map(|&i| (p(i).low, p(i).area_m2)).collect()).max(0.0);
    let top = main.iter().map(|&i| p(i).high).fold(f64::MIN, f64::max).min(b.height);
    out.roof_height = (top - eave).max(0.0);
    out.angle = main.iter().map(|&i| p(i).slope_deg * p(i).area_m2).sum::<f64>() / sloped_area;
    let joined = |a: usize, c: usize| b.joins.iter().find(|j| (j.0 == a && j.1 == c) || (j.0 == c && j.1 == a)).map(|j| j.2);
    let valleys = main.iter().any(|&a| main.iter().any(|&c| a < c && joined(a, c) == Some(false)));
    // a large flat part next to the slopes: a mixed roof
    if flat_area > 0.3 * total {
        out.shape = None;
        return out;
    }
    let opposite = |a: usize, c: usize| az_diff(p(a).aspect_deg, p(c).aspect_deg) > 155.0;
    let n = main.len();

    // mansard: steep lower tier and shallow upper tier, facing the same directions
    let steep: Vec<usize> = main.iter().copied().filter(|&i| p(i).slope_deg >= 50.0).collect();
    let shallow: Vec<usize> = main.iter().copied().filter(|&i| p(i).slope_deg < 40.0).collect();
    if steep.len() >= 2 && shallow.len() >= 1 && steep.len() + shallow.len() == n {
        let mean = |v: &[usize], f: &dyn Fn(&RoofPlane) -> f64| v.iter().map(|&i| f(p(i))).sum::<f64>() / v.len() as f64;
        // every upper plane continues a lower one facing the same way, and the lower tier starts lower
        let paired = shallow.iter().all(|&t| steep.iter().any(|&s| az_diff(p(s).aspect_deg, p(t).aspect_deg) < 25.0));
        if paired && mean(&steep, &|q| q.low) < mean(&shallow, &|q| q.low) - 0.5 {
            out.shape = Some(RoofShape::Mansard);
            return out;
        }
    }
    if n == 1 {
        out.shape = Some(RoofShape::Skillion);
        out.direction = Some(p(main[0]).aspect_deg);
        return out;
    }
    // the main opposite pair: the two largest planes facing apart
    let pair = main.iter().flat_map(|&a| main.iter().map(move |&c| (a, c))).filter(|&(a, c)| a < c && opposite(a, c)).max_by(|x, y| (p(x.0).area_m2 + p(x.1).area_m2).total_cmp(&(p(y.0).area_m2 + p(y.1).area_m2)));
    let ridge_dir = |a: usize, c: usize| (axial_mean(&[(p(a).aspect_deg, p(a).area_m2), ((p(c).aspect_deg + 180.0) % 360.0, p(c).area_m2)]) + 90.0).rem_euclid(180.0);
    if n == 2 {
        if let Some((a, c)) = pair {
            if joined(a, c) != Some(false) {
                out.shape = Some(RoofShape::Gable);
                out.direction = Some(ridge_dir(a, c));
                return out;
            }
        }
        out.shape = None;
        return out;
    }
    let Some((a, c)) = pair else {
        out.shape = None;
        return out;
    };
    let axis = (p(a).aspect_deg + 90.0).rem_euclid(180.0);
    let ends: Vec<usize> = main.iter().copied().filter(|&i| i != a && i != c && (az_diff(p(i).aspect_deg, axis) < 25.0 || az_diff(p(i).aspect_deg, axis + 180.0) < 25.0)).collect();
    if (n == 3 || n == 4) && ends.len() + 2 == n && !valleys {
        let side = (p(a).area_m2 + p(c).area_m2) / 2.0;
        let end = ends.iter().map(|&i| p(i).area_m2).sum::<f64>() / ends.len() as f64;
        let end_low = ends.iter().map(|&i| p(i).low).sum::<f64>() / ends.len() as f64;
        out.direction = Some(ridge_dir(a, c));
        out.shape = Some(if end < 0.35 * side && end_low > eave + 0.3 * out.roof_height {
            RoofShape::HalfHipped
        } else if n == 4 && end > 0.8 * side {
            out.direction = None;
            RoofShape::Pyramidal
        } else {
            RoofShape::Hipped
        });
        return out;
    }
    // several wings: every plane faces along a building axis with a similar pitch
    let ref_az = p(main[0]).aspect_deg;
    let aligned = main.iter().all(|&i| {
        let d = (p(i).aspect_deg - ref_az).rem_euclid(90.0);
        d.min(90.0 - d) < 15.0
    });
    let mean = out.angle;
    let similar = main.iter().all(|&i| (p(i).slope_deg - mean).abs() < 10.0);
    if aligned && similar {
        // facing all four ways: hips (or crossing gables, which the hipped skeleton follows closely)
        let ways = |az: f64| main.iter().any(|&i| az_diff(p(i).aspect_deg, az) < 25.0);
        let four = ways(p(a).aspect_deg) && ways(p(c).aspect_deg) && ways(axis) && ways(axis + 180.0);
        out.shape = Some(if four { RoofShape::Hipped } else { RoofShape::Gable });
        out.direction = if four { None } else { Some(ridge_dir(a, c)) };
        return out;
    }
    out.shape = None;
    out
}

/// Heights of a roof surface on a grid over a footprint: top of the triangles at each cell centre.
pub struct Surface {
    x0: f64,
    y0: f64,
    res: f64,
    w: usize,
    h: usize,
    pub z: Vec<f32>,
}

impl Surface {
    /// An empty grid over the rings' box, at most ~4000 cells, at least 0.25 m.
    pub fn over(rings: &[Vec<[f64; 2]>]) -> Surface {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in rings.iter().flatten() {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        let res = (((b[2] - b[0]) * (b[3] - b[1]) / 4000.0).sqrt()).max(0.25);
        let (w, h) = (((b[2] - b[0]) / res).ceil().max(1.0) as usize, ((b[3] - b[1]) / res).ceil().max(1.0) as usize);
        Surface { x0: b[0], y0: b[1], res, w, h, z: vec![f32::NAN; w * h] }
    }
    /// The roof as the points inside the rings see it (plan x, y; z up, above the ground): per
    /// cell, the mean of the points within 0.3 m of the cell's highest, so wall and eave returns
    /// under the roof edge do not drag it down.
    pub fn from_points(rings: &[Vec<[f64; 2]>], pts: impl Iterator<Item = [f64; 3]>) -> Surface {
        let mut s = Surface::over(rings);
        let mut cells: Vec<(usize, f64)> = Vec::new();
        let mut top = vec![f64::MIN; s.z.len()];
        for p in pts {
            let (i, j) = (((p[0] - s.x0) / s.res).floor(), ((p[1] - s.y0) / s.res).floor());
            if i < 0.0 || j < 0.0 || i as usize >= s.w || j as usize >= s.h || !inside(rings, [p[0], p[1]]) {
                continue;
            }
            let k = j as usize * s.w + i as usize;
            top[k] = top[k].max(p[2]);
            cells.push((k, p[2]));
        }
        let mut n = vec![0u32; s.z.len()];
        let mut sum = vec![0.0f64; s.z.len()];
        for (k, z) in cells {
            if z >= top[k] - 0.3 {
                n[k] += 1;
                sum[k] += z;
            }
        }
        for k in 0..s.z.len() {
            if n[k] > 0 {
                s.z[k] = (sum[k] / n[k] as f64) as f32;
            }
        }
        s
    }
    pub fn empty_like(&self) -> Surface {
        Surface { z: vec![f32::NAN; self.w * self.h], ..*self }
    }
    /// Raster triangles (plan x, y; z up) from above.
    pub fn add(&mut self, t: [[f64; 3]; 3]) {
        let [a, b, c] = t;
        let det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if det.abs() < 1e-9 {
            return;
        }
        let cell = |v: f64, o: f64, n: usize| (((v - o) / self.res).floor().max(0.0) as usize).min(n.saturating_sub(1));
        let (i0, i1) = (cell(a[0].min(b[0]).min(c[0]), self.x0, self.w), cell(a[0].max(b[0]).max(c[0]), self.x0, self.w));
        let (j0, j1) = (cell(a[1].min(b[1]).min(c[1]), self.y0, self.h), cell(a[1].max(b[1]).max(c[1]), self.y0, self.h));
        for j in j0..=j1 {
            for i in i0..=i1 {
                let (px, py) = (self.x0 + (i as f64 + 0.5) * self.res, self.y0 + (j as f64 + 0.5) * self.res);
                let l1 = ((b[0] - px) * (c[1] - py) - (c[0] - px) * (b[1] - py)) / det;
                let l2 = ((c[0] - px) * (a[1] - py) - (a[0] - px) * (c[1] - py)) / det;
                let l3 = 1.0 - l1 - l2;
                if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
                    continue;
                }
                let z = (l1 * a[2] + l2 * b[2] + l3 * c[2]) as f32;
                let k = j * self.w + i;
                if self.z[k].is_nan() || z > self.z[k] {
                    self.z[k] = z;
                }
            }
        }
    }
    /// RMS height difference over the cells both surfaces cover (and the covered fraction).
    pub fn rmse(&self, o: &Surface) -> (f64, f64) {
        let (mut s, mut n, mut any) = (0.0, 0usize, 0usize);
        for (a, b) in self.z.iter().zip(&o.z) {
            if !a.is_nan() {
                any += 1;
                if !b.is_nan() {
                    s += ((a - b) as f64).powi(2);
                    n += 1;
                }
            }
        }
        if n == 0 {
            (f64::INFINITY, 0.0)
        } else {
            ((s / n as f64).sqrt(), n as f64 / any.max(1) as f64)
        }
    }
}

/// Even-odd point in polygon.
pub fn inside(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    let mut c = false;
    for r in rings {
        for k in 0..r.len() {
            let (a, b) = (r[k], r[(k + 1) % r.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                c = !c;
            }
        }
    }
    c
}

/// The roof of `l` built by the LoD2 generator on the footprint, as a surface on `grid`.
fn rendered(l: &Lod2, rings: &[Vec<[f64; 2]>], grid: &Surface) -> Option<Surface> {
    let mut m = mpt_lod2::Mesh::default();
    let got = mpt_lod2::build(rings, &l.roof(), 0, &mut m)?;
    if Some(got) != l.shape.or(Some(RoofShape::Flat)) {
        return None;
    }
    let mut s = grid.empty_like();
    for t in m.idx.chunks_exact(3) {
        if m.verts[t[0] as usize].surface() != mpt_lod2::ROOF {
            continue;
        }
        s.add([t[0], t[1], t[2]].map(|i| m.verts[i as usize].pos.map(|c| c as f64)));
    }
    Some(s)
}

/// Least-squares eave/ridge for one shape: `unit` is the roof built with `roof_height` 1 under
/// `top`, so a roof of height `rh` under `h` stands at `h - rh * (top - unit)`. Solves for (h, rh)
/// over the cells both cover, drops cells off by more than 3 robust sigmas (trees, chimneys) and
/// solves again. Returns (h, rh, rmse, cover).
fn solve(measured: &Surface, unit: &Surface, top: f64, sloped: bool) -> Option<(f64, f64, f64, f64)> {
    let mut pts: Vec<(f64, f64)> = Vec::new();
    let mut any = 0usize;
    for (m, r) in measured.z.iter().zip(&unit.z) {
        if m.is_nan() {
            continue;
        }
        any += 1;
        if !r.is_nan() {
            pts.push((top - *r as f64, *m as f64));
        }
    }
    if pts.len() < 4 {
        return None;
    }
    let cover = pts.len() as f64 / any.max(1) as f64;
    let fit = |pts: &[(f64, f64)]| -> (f64, f64) {
        let n = pts.len() as f64;
        let (su, sm) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
        let (mu, mm) = (su / n, sm / n);
        let (mut suu, mut sum) = (0.0, 0.0);
        for &(u, m) in pts {
            suu += (u - mu) * (u - mu);
            sum += (u - mu) * (m - mm);
        }
        let rh = if sloped && suu > 1e-9 { (-sum / suu).max(0.0) } else { 0.0 };
        (mm + rh * mu, rh)
    };
    let res = |pts: &[(f64, f64)], (h, rh): (f64, f64)| -> Vec<f64> { pts.iter().map(|&(u, m)| m - (h - rh * u)).collect() };
    let mut p = fit(&pts);
    let mut r = res(&pts, p);
    let mut abs: Vec<f64> = r.iter().map(|x| x.abs()).collect();
    abs.sort_by(f64::total_cmp);
    let sigma = (1.4826 * abs[abs.len() / 2]).max(0.03);
    let kept: Vec<(f64, f64)> = pts.iter().zip(&r).filter(|(_, e)| e.abs() <= 3.0 * sigma).map(|(q, _)| *q).collect();
    if kept.len() >= 4 && kept.len() < pts.len() {
        p = fit(&kept);
        r = res(&kept, p);
    }
    let e = (r.iter().map(|x| x * x).sum::<f64>() / r.len() as f64).sqrt();
    Some((p.0, p.1, e, cover))
}

/// Fit, then verify against the measured roof surface: the proposed shape and the alternatives
/// (with their own ridge directions) are built by the LoD2 generator on the footprint (`rings`,
/// plan frame, the measured surface in the same frame with heights above the ground), each gets
/// its own least-squares eave and ridge height, and the closest to the measured roof wins. A rival
/// must beat the proposal by 15 % or 2 cm. `rmse` becomes the LoD2-to-surface RMS.
pub fn fit_verified(b: &BuildingInfo, rings: &[Vec<[f64; 2]>], measured: &Surface) -> Lod2 {
    let proposal = fit(b);
    let debug = std::env::var("LOD2_FIT_DEBUG").is_ok_and(|v| !v.is_empty());
    let dir = proposal.direction.filter(|_| proposal.shape != Some(RoofShape::Skillion));
    let mut cands: Vec<Lod2> = vec![proposal.clone()];
    let base = Lod2 { shape: None, ..proposal.clone() };
    for shape in [RoofShape::Gable, RoofShape::Hipped, RoofShape::HalfHipped, RoofShape::Mansard, RoofShape::Pyramidal] {
        let dirs: Vec<Option<f64>> = match shape {
            RoofShape::Pyramidal | RoofShape::Mansard => vec![None],
            _ => dir.map_or(vec![None], |d| vec![Some(d), None]),
        };
        for d in dirs {
            if Some(shape) != proposal.shape || d != proposal.direction {
                cands.push(Lod2 { shape: Some(shape), direction: d, ..base.clone() });
            }
        }
    }
    // a skillion falls towards a main plane's facing
    for pl in b.planes.iter().filter(|p| p.slope_deg > SLOPED_DEG).take(2) {
        cands.push(Lod2 { shape: Some(RoofShape::Skillion), direction: Some(pl.aspect_deg), ..base.clone() });
    }
    if proposal.shape != Some(RoofShape::Flat) {
        cands.push(Lod2 { shape: Some(RoofShape::Flat), roof_height: 0.0, direction: None, ..proposal.clone() });
    }
    let top = proposal.height.max(2.0) + 1.0;
    // every candidate that builds: (lod2, rmse, fitted surface)
    let mut fits: Vec<(Lod2, f64, Vec<f32>)> = Vec::new();
    for c in cands {
        let flat = c.shape == Some(RoofShape::Flat);
        let unit = Lod2 { shape: c.shape.or(Some(RoofShape::Hipped)), height: top, roof_height: if flat { 0.0 } else { 1.0 }, ..c.clone() };
        let Some(us) = rendered(&unit, rings, measured) else {
            if debug {
                eprintln!("  b{} {} dir {:?}: not built", b.id, c.shape_name(), c.direction);
            }
            continue;
        };
        let Some((h, rh, e, cover)) = solve(measured, &us, top, !flat) else { continue };
        if debug {
            eprintln!("  b{} {} dir {:?}: h {h:.2} rh {rh:.2} rmse {e:.3} cover {cover:.2}", b.id, c.shape_name(), c.direction);
        }
        if cover < 0.5 || (!flat && rh < 0.2) {
            continue;
        }
        let surf: Vec<f32> = us.z.iter().map(|&z| if z.is_nan() { f32::NAN } else { (h - rh * (top - z as f64)) as f32 }).collect();
        fits.push((Lod2 { height: h, roof_height: rh, ..c }, e, surf));
    }
    // the closest overall leads; a near rival takes over when it is clearly closer where the two
    // disagree (a half hip's small hips, a gable's ends): global RMS drowns such details in noise
    let mut order: Vec<usize> = (0..fits.len()).collect();
    order.sort_by(|&i, &j| fits[i].1.total_cmp(&fits[j].1));
    let mut best: Option<(Lod2, f64)> = None;
    if let Some(&first) = order.first() {
        // the proposal (always fits[0] when it built) leads unless clearly beaten overall; rivals
        // that build the same roof (no disagreeing cells) never take over
        let proposal_built = fits.first().is_some_and(|f| f.0.shape == proposal.shape && f.0.direction == proposal.direction);
        let mut champ = if proposal_built && fits[0].1 <= 1.15 * fits[first].1 + 0.005 { 0 } else { first };
        let lead = fits[first].1;
        for &k in &order {
            if k == champ {
                continue;
            }
            if fits[k].1 > 1.5 * lead + 0.03 {
                break;
            }
            let (a, c) = (&fits[champ].2, &fits[k].2);
            let (mut ea, mut ec, mut n) = (0.0, 0.0, 0usize);
            for ((m, x), y) in measured.z.iter().zip(a).zip(c) {
                if m.is_nan() || x.is_nan() || y.is_nan() || (x - y).abs() < 0.12 {
                    continue;
                }
                ea += ((m - x) as f64).powi(2);
                ec += ((m - y) as f64).powi(2);
                n += 1;
            }
            if debug && n > 0 {
                eprintln!("  b{} duel {} vs {}: {n} cells, {:.3} vs {:.3}", b.id, fits[champ].0.shape_name(), fits[k].0.shape_name(), (ea / n as f64).sqrt(), (ec / n as f64).sqrt());
            }
            if n >= 6 && ec < 0.5 * ea {
                champ = k;
            }
        }
        let mut l = fits[champ].0.clone();
        // a "complex" proposal is drawn hipped; when that fits, it is hipped
        if l.shape.is_none() && fits[champ].1 < 0.25 {
            l.shape = Some(RoofShape::Hipped);
        }
        best = Some((l, fits[champ].1));
    }
    match best {
        Some((mut l, e)) => {
            l.rmse = e;
            // nothing simple fits within half a metre: complex
            if e > 0.5 {
                l.shape = None;
            }
            l
        }
        None => proposal,
    }
}

/// Planes of a synthetic roof, for tests: (slope, aspect, area, low, high).
#[cfg(test)]
fn info(planes: &[(f64, f64, f64, f64, f64)], joins: &[(usize, usize, bool)], height: f64) -> BuildingInfo {
    BuildingInfo {
        id: 0,
        points: 0,
        base: 0.0,
        height,
        footprint_m2: 0.0,
        roof_planes: planes.len(),
        roof_type: String::new(),
        orientation_deg: 0.0,
        center: [0.0; 2],
        cell: 0.5,
        triangles: 0,
        planes: planes.iter().map(|&(slope_deg, aspect_deg, area_m2, low, high)| RoofPlane { slope_deg, aspect_deg, area_m2, low, high, rmse: 0.05, points: 100 }).collect(),
        joins: joins.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_from_planes() {
        let f = fit(&info(&[(0.0, 0.0, 100.0, 5.0, 5.0)], &[], 5.0));
        assert_eq!(f.shape, Some(RoofShape::Flat));
        let f = fit(&info(&[(15.0, 200.0, 100.0, 4.0, 6.5)], &[], 6.5));
        assert_eq!((f.shape, f.direction), (Some(RoofShape::Skillion), Some(200.0)));
        // gable: faces east and west, ridge north-south
        let f = fit(&info(&[(30.0, 90.0, 50.0, 4.0, 7.0), (30.0, 270.0, 50.0, 4.0, 7.0)], &[(0, 1, true)], 7.0));
        assert_eq!(f.shape, Some(RoofShape::Gable));
        assert!(az_diff(f.direction.unwrap(), 0.0) < 1.0, "{f:?}");
        assert!((f.roof_height - 3.0).abs() < 1e-9 && (f.angle - 30.0).abs() < 1e-9);
        // hipped: sides east/west, small ends north/south
        let hip = [(30.0, 90.0, 40.0, 4.0, 7.0), (30.0, 270.0, 40.0, 4.0, 7.0), (30.0, 0.0, 12.0, 4.0, 7.0), (30.0, 180.0, 12.0, 4.0, 7.0)];
        let j = [(0, 1, true), (0, 2, true), (0, 3, true), (1, 2, true), (1, 3, true)];
        let f = fit(&info(&hip, &j, 7.0));
        assert_eq!(f.shape, Some(RoofShape::Hipped));
        assert!(az_diff(f.direction.unwrap(), 0.0) < 1.0);
        // half-hipped: the ends start high
        let half = [(30.0, 90.0, 45.0, 4.0, 7.0), (30.0, 270.0, 45.0, 4.0, 7.0), (45.0, 0.0, 4.0, 6.0, 7.0), (45.0, 180.0, 4.0, 6.0, 7.0)];
        assert_eq!(fit(&info(&half, &j, 7.0)).shape, Some(RoofShape::HalfHipped));
        // pyramidal: four equal planes
        let pyr = [(30.0, 90.0, 25.0, 4.0, 7.0), (30.0, 270.0, 25.0, 4.0, 7.0), (30.0, 0.0, 25.0, 4.0, 7.0), (30.0, 180.0, 25.0, 4.0, 7.0)];
        assert_eq!(fit(&info(&pyr, &j, 7.0)).shape, Some(RoofShape::Pyramidal));
        // mansard: steep lower tier, shallow upper tier
        let man = [(70.0, 90.0, 20.0, 3.0, 5.0), (70.0, 270.0, 20.0, 3.0, 5.0), (20.0, 90.0, 30.0, 5.0, 6.0), (20.0, 270.0, 30.0, 5.0, 6.0)];
        assert_eq!(fit(&info(&man, &[], 6.0)).shape, Some(RoofShape::Mansard));
    }
}
