//! Validation of extracted buildings against ground truth: a synthetic LoD2 town (`mpt bench`),
//! reference outlines (LINZ, OSM) or manual labels.
//!
//! - matching: one-to-one by maximum footprint IoU (Hungarian assignment per connected group of
//!   overlapping candidates, so thousands of buildings stay fast);
//! - detection: completeness, correctness, quality at IoU ≥ 0.5;
//! - footprint: IoU (exact, by scanlines), IoU after a −0.5 m inward buffer of the tested outline
//!   (imagery-traced outlines include the eaves), PoLiS, Hausdorff, corner count, orientation;
//! - roof: shape confusion, ridge azimuth (mod 180), pitch, height, eave and ridge height errors.
//!
//! All geometry is in a local plan frame in metres (x east, y north).

use serde::Serialize;
use serde_json::{json, Value};

pub type P2 = [f64; 2];

/// One building, reference or tested: footprint rings (outer first) and LoD2 attributes when known.
#[derive(Debug, Clone, Default)]
pub struct Bldg {
    pub id: String,
    pub rings: Vec<Vec<P2>>,
    pub shape: Option<String>,
    pub height: Option<f64>,
    pub roof_height: Option<f64>,
    pub direction: Option<f64>,
    pub angle: Option<f64>,
}

impl Bldg {
    fn bbox(&self) -> [f64; 4] {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in self.rings.iter().flatten() {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        b
    }
    pub fn area(&self) -> f64 {
        self.rings.first().map_or(0.0, |r| ring_area(r).abs()) - self.rings.iter().skip(1).map(|r| ring_area(r).abs()).sum::<f64>()
    }
}

fn ring_area(r: &[P2]) -> f64 {
    let n = r.len();
    (0..n).map(|k| r[k][0] * r[(k + 1) % n][1] - r[(k + 1) % n][0] * r[k][1]).sum::<f64>() / 2.0
}

/// Canonical roof shape name: OSM names, `complex` for anything without a simple shape.
pub fn canonical(shape: &str) -> String {
    match shape.trim().to_ascii_lowercase().as_str() {
        "complex" | "mixed" | "" => "complex".into(),
        s => mpt_lod2::RoofShape::parse(s).name().into(),
    }
}

// ---------------------------------------------------------------------------------------------
// Footprint geometry

/// x-intervals inside the rings (even-odd) on the horizontal line y.
fn spans(rings: &[Vec<P2>], y: f64, out: &mut Vec<f64>) {
    out.clear();
    for r in rings {
        let n = r.len();
        for k in 0..n {
            let (a, b) = (r[k], r[(k + 1) % n]);
            if (a[1] <= y) != (b[1] <= y) {
                out.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
            }
        }
    }
    out.sort_by(f64::total_cmp);
}

/// Total length of the intersection of two sorted span lists ([x0, x1, x2, x3, …] pairs).
fn overlap(a: &[f64], b: &[f64]) -> f64 {
    let (mut i, mut j, mut s) = (0, 0, 0.0);
    while i + 1 < a.len() && j + 1 < b.len() {
        let lo = a[i].max(b[j]);
        let hi = a[i + 1].min(b[j + 1]);
        if hi > lo {
            s += hi - lo;
        }
        if a[i + 1] < b[j + 1] {
            i += 2;
        } else {
            j += 2;
        }
    }
    s
}

fn len(a: &[f64]) -> f64 {
    a.chunks_exact(2).map(|p| p[1] - p[0]).sum()
}

/// Intersection, area A, area B by scanlines (exact along x, 1 cm rows): holes and either winding.
pub fn intersection(a: &[Vec<P2>], b: &[Vec<P2>]) -> (f64, f64, f64) {
    let bb = |rs: &[Vec<P2>]| rs.iter().flatten().fold([f64::MAX, f64::MIN], |m, p| [m[0].min(p[1]), m[1].max(p[1])]);
    let (ya, yb) = (bb(a), bb(b));
    let (y0, y1) = (ya[0].min(yb[0]), ya[1].max(yb[1]));
    let dy = ((y1 - y0) / 2000.0).max(0.01);
    let (mut sa, mut sb) = (Vec::new(), Vec::new());
    let (mut i, mut aa, mut ab) = (0.0, 0.0, 0.0);
    let mut y = y0 + dy / 2.0;
    while y < y1 {
        spans(a, y, &mut sa);
        spans(b, y, &mut sb);
        aa += len(&sa);
        ab += len(&sb);
        i += overlap(&sa, &sb);
        y += dy;
    }
    (i * dy, aa * dy, ab * dy)
}

pub fn iou(a: &[Vec<P2>], b: &[Vec<P2>]) -> f64 {
    let (i, aa, ab) = intersection(a, b);
    if aa + ab - i <= 0.0 {
        0.0
    } else {
        i / (aa + ab - i)
    }
}

fn seg_dist(p: P2, a: P2, b: P2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

fn boundary_dist(p: P2, rings: &[Vec<P2>]) -> f64 {
    let mut d = f64::MAX;
    for r in rings {
        for k in 0..r.len() {
            d = d.min(seg_dist(p, r[k], r[(k + 1) % r.len()]));
        }
    }
    d
}

/// PoLiS (Avbelj et al. 2015): symmetric mean distance of each polygon's vertices to the other's boundary.
pub fn polis(a: &[Vec<P2>], b: &[Vec<P2>]) -> f64 {
    let one = |x: &[Vec<P2>], y: &[Vec<P2>]| {
        let v: Vec<P2> = x.iter().flatten().copied().collect();
        v.iter().map(|&p| boundary_dist(p, y)).sum::<f64>() / v.len().max(1) as f64
    };
    (one(a, b) + one(b, a)) / 2.0
}

/// Hausdorff distance between the boundaries (sampled every 10 cm).
pub fn hausdorff(a: &[Vec<P2>], b: &[Vec<P2>]) -> f64 {
    let sample = |x: &[Vec<P2>]| -> Vec<P2> {
        let mut out = vec![];
        for r in x {
            for k in 0..r.len() {
                let (p, q) = (r[k], r[(k + 1) % r.len()]);
                let n = ((q[0] - p[0]).hypot(q[1] - p[1]) / 0.1).ceil().max(1.0) as usize;
                for s in 0..n {
                    let t = s as f64 / n as f64;
                    out.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
                }
            }
        }
        out
    };
    let one = |x: &[Vec<P2>], y: &[Vec<P2>]| sample(x).into_iter().map(|p| boundary_dist(p, y)).fold(0.0, f64::max);
    one(a, b).max(one(b, a))
}

/// Main axis of the outer ring (length-weighted edge directions mod 90), degrees.
fn axis(r: &[P2]) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for k in 0..r.len() {
        let (p, q) = (r[k], r[(k + 1) % r.len()]);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let (l, a) = (dx.hypot(dy), dy.atan2(dx));
        s += l * (4.0 * a).sin();
        c += l * (4.0 * a).cos();
    }
    (s.atan2(c).to_degrees() / 4.0).rem_euclid(90.0)
}

/// Polygon offset inward by `d` (miter joins; corners closer than the offset collapse).
pub fn inset(rings: &[Vec<P2>], d: f64) -> Vec<Vec<P2>> {
    rings
        .iter()
        .map(|r| {
            let n = r.len();
            let s = if ring_area(r) >= 0.0 { 1.0 } else { -1.0 };
            (0..n)
                .map(|k| {
                    let (p, c, q) = (r[(k + n - 1) % n], r[k], r[(k + 1) % n]);
                    let nrm = |a: P2, b: P2| {
                        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                        let l = dx.hypot(dy).max(1e-12);
                        [-dy / l * s, dx / l * s]
                    };
                    let (n1, n2) = (nrm(p, c), nrm(c, q));
                    let m = [n1[0] + n2[0], n1[1] + n2[1]];
                    let k2 = (m[0] * n1[0] + m[1] * n1[1]).max(0.2);
                    [c[0] + m[0] * d / k2, c[1] + m[1] * d / k2]
                })
                .collect()
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Matching

/// Minimum-cost assignment of rows to columns (n ≤ m), O(n² m) (Jonker-Volgenant style potentials).
fn hungarian(cost: &[Vec<f64>]) -> Vec<usize> {
    let n = cost.len();
    let m = cost.first().map_or(0, |r| r.len());
    let (mut u, mut v) = (vec![0.0; n + 1], vec![0.0; m + 1]);
    let (mut p, mut way) = (vec![0usize; m + 1], vec![0usize; m + 1]);
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0;
        let mut minv = vec![f64::INFINITY; m + 1];
        let mut used = vec![false; m + 1];
        loop {
            used[j0] = true;
            let (i0, mut delta, mut j1) = (p[j0], f64::INFINITY, 0);
            for j in 1..=m {
                if !used[j] {
                    let cur = cost[i0 - 1][j - 1] - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=m {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    let mut row = vec![usize::MAX; n];
    for j in 1..=m {
        if p[j] > 0 {
            row[p[j] - 1] = j - 1;
        }
    }
    row
}

/// One-to-one matches (reference index, tested index, IoU) with IoU > `min_iou`.
pub fn match_by_iou(reference: &[Bldg], tested: &[Bldg], min_iou: f64) -> Vec<(usize, usize, f64)> {
    // candidate pairs: overlapping boxes (grid of 50 m cells)
    let cell = 50.0;
    let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    let tb: Vec<[f64; 4]> = tested.iter().map(|b| b.bbox()).collect();
    for (j, b) in tb.iter().enumerate() {
        for gx in (b[0] / cell).floor() as i64..=(b[2] / cell).floor() as i64 {
            for gy in (b[1] / cell).floor() as i64..=(b[3] / cell).floor() as i64 {
                grid.entry((gx, gy)).or_default().push(j);
            }
        }
    }
    let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
    for (i, r) in reference.iter().enumerate() {
        let a = r.bbox();
        let mut cand: Vec<usize> = Vec::new();
        for gx in (a[0] / cell).floor() as i64..=(a[2] / cell).floor() as i64 {
            for gy in (a[1] / cell).floor() as i64..=(a[3] / cell).floor() as i64 {
                cand.extend(grid.get(&(gx, gy)).into_iter().flatten().copied());
            }
        }
        cand.sort_unstable();
        cand.dedup();
        for j in cand {
            let b = tb[j];
            if b[0] > a[2] || b[2] < a[0] || b[1] > a[3] || b[3] < a[1] {
                continue;
            }
            let v = iou(&r.rings, &tested[j].rings);
            if v > min_iou {
                pairs.push((i, j, v));
            }
        }
    }
    // connected groups (union-find over reference i and tested n_ref + j)
    let nr = reference.len();
    let mut parent: Vec<usize> = (0..nr + tested.len()).collect();
    fn find(p: &mut Vec<usize>, x: usize) -> usize {
        let mut r = x;
        while p[r] != r {
            r = p[r];
        }
        let mut y = x;
        while p[y] != r {
            let nx = p[y];
            p[y] = r;
            y = nx;
        }
        r
    }
    for &(i, j, _) in &pairs {
        let (a, b) = (find(&mut parent, i), find(&mut parent, nr + j));
        parent[a] = b;
    }
    let mut groups: std::collections::HashMap<usize, Vec<(usize, usize, f64)>> = std::collections::HashMap::new();
    for &e in &pairs {
        let g = find(&mut parent, e.0);
        groups.entry(g).or_default().push(e);
    }
    let mut out = Vec::new();
    for (_, es) in groups {
        if es.len() == 1 {
            out.push(es[0]);
            continue;
        }
        let mut rows: Vec<usize> = es.iter().map(|e| e.0).collect();
        let mut cols: Vec<usize> = es.iter().map(|e| e.1).collect();
        rows.sort_unstable();
        rows.dedup();
        cols.sort_unstable();
        cols.dedup();
        let transpose = rows.len() > cols.len();
        let (rs, cs) = if transpose { (&cols, &rows) } else { (&rows, &cols) };
        let mut cost = vec![vec![1.0; cs.len()]; rs.len()];
        for &(i, j, v) in &es {
            let (r, c) = if transpose { (j, i) } else { (i, j) };
            let (ri, ci) = (rs.binary_search(&r).unwrap(), cs.binary_search(&c).unwrap());
            cost[ri][ci] = 1.0 - v;
        }
        for (ri, ci) in hungarian(&cost).into_iter().enumerate() {
            if ci == usize::MAX || cost[ri][ci] >= 1.0 {
                continue;
            }
            let (r, c) = (rs[ri], cs[ci]);
            let (i, j) = if transpose { (c, r) } else { (r, c) };
            out.push((i, j, 1.0 - cost[ri][ci]));
        }
    }
    out.sort_by_key(|e| e.0);
    out
}

// ---------------------------------------------------------------------------------------------
// Report

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub reference: String,
    pub tested: Option<String>,
    pub iou: Option<f64>,
    pub iou_inset: Option<f64>,
    pub polis_m: Option<f64>,
    pub hausdorff_m: Option<f64>,
    pub corners: Option<(usize, usize)>,
    pub orientation_err_deg: Option<f64>,
    pub shape: Option<(String, String)>,
    pub ridge_err_deg: Option<f64>,
    pub pitch_err_deg: Option<f64>,
    pub height_err_m: Option<f64>,
    pub eave_err_m: Option<f64>,
    pub roof_height_err_m: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub reference: usize,
    pub tested: usize,
    pub matched: usize,
    pub completeness: f64,
    pub correctness: f64,
    pub quality: f64,
    pub iou_median: f64,
    pub iou_mean: f64,
    pub iou_inset_median: f64,
    pub polis_median_m: f64,
    pub hausdorff_median_m: f64,
    pub orientation_median_deg: f64,
    /// roof-shape accuracy over matched buildings with a reference shape
    pub shape_accuracy: f64,
    pub shape_compared: usize,
    pub ridge_median_deg: f64,
    pub pitch_median_deg: f64,
    pub height_median_m: f64,
    pub height_rmse_m: f64,
    pub eave_median_m: f64,
    /// confusion[reference][tested] = count
    pub confusion: std::collections::BTreeMap<String, std::collections::BTreeMap<String, usize>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub summary: Summary,
    pub rows: Vec<Row>,
    /// tested buildings that match nothing (false positives)
    pub unmatched_tested: Vec<String>,
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

fn axial_err(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d)
}

/// Compare one matched pair.
fn compare_pair(r: &Bldg, t: &Bldg, iou_v: f64) -> Row {
    let inset_t = inset(&t.rings, 0.5);
    let ra = axis(&r.rings[0]);
    let ta = axis(&t.rings[0]);
    let od = (ra - ta).rem_euclid(90.0);
    let shapes = match (&r.shape, &t.shape) {
        (Some(a), Some(b)) => Some((canonical(a), canonical(b))),
        _ => None,
    };
    let ridged = |s: &str| matches!(s, "gabled" | "hipped" | "half-hipped");
    let ridge = match (&shapes, r.direction, t.direction) {
        (Some((a, b)), Some(x), Some(y)) if ridged(a) && ridged(b) => Some(axial_err(x, y)),
        (Some((a, b)), Some(x), Some(y)) if a == "skillion" && b == "skillion" => Some({
            let d = (x - y).rem_euclid(360.0);
            d.min(360.0 - d)
        }),
        _ => None,
    };
    let sloped = |s: &Option<(String, String)>| s.as_ref().is_some_and(|(a, b)| a != "flat" && b != "flat");
    let pitch = if sloped(&shapes) { r.angle.zip(t.angle).map(|(a, b)| (b - a).abs()) } else { None };
    let eave = |b: &Bldg| b.height.map(|h| h - b.roof_height.unwrap_or(0.0));
    Row {
        reference: r.id.clone(),
        tested: Some(t.id.clone()),
        iou: Some(iou_v),
        iou_inset: Some(iou(&r.rings, &inset_t)),
        polis_m: Some(polis(&r.rings, &t.rings)),
        hausdorff_m: Some(hausdorff(&r.rings, &t.rings)),
        corners: Some((r.rings[0].len(), t.rings[0].len())),
        orientation_err_deg: Some(od.min(90.0 - od)),
        shape: shapes,
        ridge_err_deg: ridge,
        pitch_err_deg: pitch,
        height_err_m: r.height.zip(t.height).map(|(a, b)| b - a),
        eave_err_m: eave(r).zip(eave(t)).map(|(a, b)| b - a),
        roof_height_err_m: r.roof_height.zip(t.roof_height).map(|(a, b)| b - a),
    }
}

/// Validate `tested` against `reference`, matched by footprint IoU.
/// Keep only reference buildings whose centroid lies inside the tested buildings' extent: a
/// reference layer usually covers more than the survey, and buildings outside it are not misses.
/// Returns how many were dropped.
pub fn clip_to_extent(reference: &mut Vec<Bldg>, tested: &[Bldg]) -> usize {
    if tested.is_empty() {
        return 0;
    }
    let e = tested.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |e, b| {
        let b = b.bbox();
        [e[0].min(b[0]), e[1].min(b[1]), e[2].max(b[2]), e[3].max(b[3])]
    });
    let n = reference.len();
    reference.retain(|b| {
        let r = b.rings.first().map(Vec::as_slice).unwrap_or(&[]);
        if r.is_empty() {
            return false;
        }
        let (x, y) = r.iter().fold((0.0, 0.0), |a, p| (a.0 + p[0], a.1 + p[1]));
        let (x, y) = (x / r.len() as f64, y / r.len() as f64);
        x >= e[0] && x <= e[2] && y >= e[1] && y <= e[3]
    });
    n - reference.len()
}

pub fn validate(reference: &[Bldg], tested: &[Bldg]) -> Report {
    let matches = match_by_iou(reference, tested, 0.05);
    report(reference, tested, &matches)
}

/// Validate against labels that name the building they label (`id`), not by overlap.
pub fn validate_by_id(reference: &[Bldg], tested: &[Bldg]) -> Report {
    let by_id: std::collections::HashMap<&str, usize> = tested.iter().enumerate().map(|(j, b)| (b.id.as_str(), j)).collect();
    let matches: Vec<(usize, usize, f64)> = reference.iter().enumerate().filter_map(|(i, r)| by_id.get(r.id.as_str()).map(|&j| (i, j, iou(&r.rings, &tested[j].rings)))).collect();
    report(reference, tested, &matches)
}

fn report(reference: &[Bldg], tested: &[Bldg], matches: &[(usize, usize, f64)]) -> Report {
    let mut rows: Vec<Row> = Vec::with_capacity(reference.len());
    let mut hit = vec![false; tested.len()];
    let mut by_ref: Vec<Option<(usize, f64)>> = vec![None; reference.len()];
    for &(i, j, v) in matches {
        by_ref[i] = Some((j, v));
    }
    for (i, r) in reference.iter().enumerate() {
        match by_ref[i] {
            Some((j, v)) => {
                hit[j] = true;
                rows.push(compare_pair(r, &tested[j], v));
            }
            None => rows.push(Row {
                reference: r.id.clone(),
                tested: None,
                iou: None,
                iou_inset: None,
                polis_m: None,
                hausdorff_m: None,
                corners: None,
                orientation_err_deg: None,
                shape: None,
                ridge_err_deg: None,
                pitch_err_deg: None,
                height_err_m: None,
                eave_err_m: None,
                roof_height_err_m: None,
            }),
        }
    }
    let tp = rows.iter().filter(|r| r.iou.is_some_and(|v| v >= 0.5)).count();
    let col = |f: &dyn Fn(&Row) -> Option<f64>| rows.iter().filter_map(f).collect::<Vec<f64>>();
    let mut s = Summary { reference: reference.len(), tested: tested.len(), matched: tp, ..Default::default() };
    s.completeness = tp as f64 / reference.len().max(1) as f64;
    s.correctness = tp as f64 / tested.len().max(1) as f64;
    s.quality = tp as f64 / (reference.len() + tested.len() - tp).max(1) as f64;
    let ious = col(&|r| r.iou.filter(|&v| v >= 0.5));
    s.iou_mean = ious.iter().sum::<f64>() / ious.len().max(1) as f64;
    s.iou_median = median(ious);
    s.iou_inset_median = median(col(&|r| r.iou.filter(|&v| v >= 0.5).and(r.iou_inset)));
    s.polis_median_m = median(col(&|r| r.iou.filter(|&v| v >= 0.5).and(r.polis_m)));
    s.hausdorff_median_m = median(col(&|r| r.iou.filter(|&v| v >= 0.5).and(r.hausdorff_m)));
    s.orientation_median_deg = median(col(&|r| r.iou.filter(|&v| v >= 0.5).and(r.orientation_err_deg)));
    let shaped: Vec<&(String, String)> = rows.iter().filter(|r| r.iou.is_some_and(|v| v >= 0.5)).filter_map(|r| r.shape.as_ref()).collect();
    s.shape_compared = shaped.len();
    s.shape_accuracy = shaped.iter().filter(|(a, b)| a == b).count() as f64 / shaped.len().max(1) as f64;
    for (a, b) in shaped {
        *s.confusion.entry(a.clone()).or_default().entry(b.clone()).or_default() += 1;
    }
    s.ridge_median_deg = median(col(&|r| r.ridge_err_deg));
    s.pitch_median_deg = median(col(&|r| r.pitch_err_deg));
    let he = col(&|r| r.height_err_m);
    s.height_rmse_m = (he.iter().map(|e| e * e).sum::<f64>() / he.len().max(1) as f64).sqrt();
    s.height_median_m = median(he.iter().map(|e| e.abs()).collect());
    s.eave_median_m = median(col(&|r| r.eave_err_m.map(f64::abs)));
    let unmatched_tested = tested.iter().zip(&hit).filter(|(_, h)| !**h).map(|(b, _)| b.id.clone()).collect();
    Report { summary: s, rows, unmatched_tested }
}

// ---------------------------------------------------------------------------------------------
// GeoJSON in and out

/// A plan frame for lon/lat data: equirectangular about `origin` (lon, lat), metres.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub origin: P2,
    pub lonlat: bool,
}

impl Frame {
    pub fn to_local(&self, p: P2) -> P2 {
        if !self.lonlat {
            return [p[0] - self.origin[0], p[1] - self.origin[1]];
        }
        let k = 111_320.0 * self.origin[1].to_radians().cos();
        [(p[0] - self.origin[0]) * k, (p[1] - self.origin[1]) * 110_574.0]
    }
    pub fn to_world(&self, p: P2) -> P2 {
        if !self.lonlat {
            return [p[0] + self.origin[0], p[1] + self.origin[1]];
        }
        let k = 111_320.0 * self.origin[1].to_radians().cos();
        [p[0] / k + self.origin[0], p[1] / 110_574.0 + self.origin[1]]
    }
    /// A frame centred on the first coordinate of a FeatureCollection; lon/lat when it looks like degrees.
    pub fn for_collection(fc: &Value) -> Frame {
        let first = fc["features"].as_array().and_then(|f| f.iter().find_map(|f| polygons(&f["geometry"]).into_iter().next())).and_then(|p| p.first().and_then(|r| r.first().copied())).unwrap_or([0.0, 0.0]);
        Frame { origin: first, lonlat: first[0].abs() <= 180.0 && first[1].abs() <= 90.0 }
    }
}

/// Polygons of a Polygon / MultiPolygon geometry (rings without the closing point).
fn polygons(g: &Value) -> Vec<Vec<Vec<P2>>> {
    let ring = |r: &Value| -> Vec<P2> {
        let mut v: Vec<P2> = r.as_array().into_iter().flatten().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect();
        if v.len() > 1 && v.first() == v.last() {
            v.pop();
        }
        v
    };
    let poly = |p: &Value| -> Vec<Vec<P2>> { p.as_array().into_iter().flatten().map(ring).filter(|r| r.len() >= 3).collect() };
    match g["type"].as_str() {
        Some("Polygon") => vec![poly(&g["coordinates"])],
        Some("MultiPolygon") => g["coordinates"].as_array().into_iter().flatten().map(poly).collect(),
        _ => vec![],
    }
    .into_iter()
    .filter(|p| !p.is_empty())
    .collect()
}

/// Buildings of a GeoJSON FeatureCollection with Simple 3D Buildings properties (`height`,
/// `roof:shape`, …; also `height_m` / `roof_type` of older extracts and LINZ `building_id`).
/// MultiPolygons become one building per polygon.
pub fn from_geojson(fc: &Value, frame: &Frame) -> Vec<Bldg> {
    let mut out = Vec::new();
    for (k, f) in fc["features"].as_array().into_iter().flatten().enumerate() {
        let p = &f["properties"];
        let num = |keys: &[&str]| keys.iter().find_map(|key| p[*key].as_f64().or_else(|| p[*key].as_str().and_then(|s| s.trim_end_matches(" m").parse().ok())));
        let id = ["id", "building_id", "@id"].iter().find_map(|key| match &p[*key] {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            v => Some(v.to_string()),
        });
        let id = id.or_else(|| f["id"].as_i64().map(|v| v.to_string())).unwrap_or_else(|| k.to_string());
        let shape = p["roof:shape"].as_str().or_else(|| p["roof_type"].as_str()).map(String::from);
        let polys = polygons(&f["geometry"]);
        let multi = polys.len() > 1;
        for (pi, poly) in polys.into_iter().enumerate() {
            out.push(Bldg {
                id: if multi { format!("{id}#{pi}") } else { id.clone() },
                rings: poly.iter().map(|r| r.iter().map(|&q| frame.to_local(q)).collect()).collect(),
                shape: shape.clone(),
                height: num(&["height", "height_m"]),
                roof_height: num(&["roof:height"]),
                direction: num(&["roof:direction"]),
                angle: num(&["roof:angle"]),
            });
        }
    }
    out
}

/// The error layer: reference footprints with their row's errors as properties (for styling the
/// map by error), plus unmatched tested buildings as `false_positive`.
pub fn error_layer(reference: &[Bldg], tested: &[Bldg], rep: &Report, frame: &Frame) -> Value {
    let geom = |b: &Bldg| {
        let rings: Vec<Vec<P2>> = b.rings.iter().map(|r| {
            let mut v: Vec<P2> = r.iter().map(|&p| frame.to_world(p)).collect();
            if let Some(&f) = v.first() {
                v.push(f);
            }
            v
        }).collect();
        json!({ "type": "Polygon", "coordinates": rings })
    };
    let mut feats = Vec::new();
    for (b, r) in reference.iter().zip(&rep.rows) {
        let status = match r.iou {
            None => "missed",
            Some(v) if v < 0.5 => "poor",
            _ => "matched",
        };
        let mut props = serde_json::to_value(r).unwrap_or(json!({}));
        props["status"] = json!(status);
        props["shape_ok"] = json!(r.shape.as_ref().map(|(a, b)| a == b));
        feats.push(json!({ "type": "Feature", "properties": props, "geometry": geom(b) }));
    }
    let unmatched: std::collections::HashSet<&str> = rep.unmatched_tested.iter().map(|s| s.as_str()).collect();
    for b in tested.iter().filter(|b| unmatched.contains(b.id.as_str())) {
        feats.push(json!({ "type": "Feature", "properties": { "tested": b.id, "status": "false_positive" }, "geometry": geom(b) }));
    }
    json!({ "type": "FeatureCollection", "name": "validation", "features": feats })
}

/// A short Markdown summary.
pub fn markdown(title: &str, s: &Summary) -> String {
    let f = |v: f64| if v.is_nan() { "–".to_string() } else { format!("{v:.3}") };
    let mut md = format!(
        "## {title}\n\n| metric | value |\n|---|---|\n| reference / tested / matched | {} / {} / {} |\n| completeness / correctness / quality | {} / {} / {} |\n| IoU median (mean) | {} ({}) |\n| IoU median, tested inset 0.5 m | {} |\n| PoLiS / Hausdorff median, m | {} / {} |\n| orientation median, ° | {} |\n| roof shape accuracy (n) | {} ({}) |\n| ridge azimuth median, ° | {} |\n| pitch median, ° | {} |\n| height median / RMSE, m | {} / {} |\n| eave median, m | {} |\n",
        s.reference, s.tested, s.matched, f(s.completeness), f(s.correctness), f(s.quality), f(s.iou_median), f(s.iou_mean), f(s.iou_inset_median),
        f(s.polis_median_m), f(s.hausdorff_median_m), f(s.orientation_median_deg), f(s.shape_accuracy), s.shape_compared, f(s.ridge_median_deg), f(s.pitch_median_deg),
        f(s.height_median_m), f(s.height_rmse_m), f(s.eave_median_m)
    );
    if !s.confusion.is_empty() {
        let cols: std::collections::BTreeSet<&String> = s.confusion.values().flat_map(|r| r.keys()).chain(s.confusion.keys()).collect();
        md += "\nRoof shape confusion (rows: reference, columns: extracted)\n\n| |";
        for c in &cols {
            md += &format!(" {c} |");
        }
        md += "\n|---|";
        md += &"---|".repeat(cols.len());
        md += "\n";
        for (r, row) in &s.confusion {
            md += &format!("| {r} |");
            for c in &cols {
                md += &format!(" {} |", row.get(*c).copied().unwrap_or(0));
            }
            md += "\n";
        }
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec<P2>> {
        vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]]
    }

    #[test]
    fn iou_polis_hausdorff() {
        let a = rect(0.0, 0.0, 10.0, 10.0);
        assert!((iou(&a, &a) - 1.0).abs() < 1e-3);
        let b = rect(5.0, 0.0, 15.0, 10.0);
        assert!((iou(&a, &b) - 1.0 / 3.0).abs() < 1e-3);
        // a hole: 100 - 4 = 96 overlap with the full square
        let mut h = a.clone();
        h.push(vec![[4.0, 4.0], [4.0, 6.0], [6.0, 6.0], [6.0, 4.0]]);
        assert!((iou(&a, &h) - 0.96).abs() < 1e-3);
        let c = rect(0.0, 0.0, 10.0, 11.0);
        assert!((hausdorff(&a, &c) - 1.0).abs() < 1e-6);
        assert!(polis(&a, &c) > 0.2 && polis(&a, &c) < 1.0);
        let s = inset(&a, 0.5);
        assert!((iou(&s, &rect(0.5, 0.5, 9.5, 9.5)) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn matching_is_one_to_one() {
        let b = |id: &str, r: Vec<Vec<P2>>| Bldg { id: id.into(), rings: r, ..Default::default() };
        let reference = vec![b("a", rect(0.0, 0.0, 10.0, 10.0)), b("b", rect(10.5, 0.0, 20.0, 10.0)), b("c", rect(100.0, 0.0, 110.0, 10.0))];
        // one tested building straddles a and b, another sits on b
        let tested = vec![b("x", rect(1.0, 0.0, 12.0, 10.0)), b("y", rect(11.0, 0.0, 20.0, 10.0)), b("z", rect(300.0, 0.0, 310.0, 10.0))];
        let rep = validate(&reference, &tested);
        assert_eq!(rep.rows[0].tested.as_deref(), Some("x"));
        assert_eq!(rep.rows[1].tested.as_deref(), Some("y"));
        assert_eq!(rep.rows[2].tested, None);
        assert_eq!(rep.unmatched_tested, vec!["z".to_string()]);
        assert_eq!(rep.summary.matched, 2);
        assert!((rep.summary.completeness - 2.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn hungarian_finds_the_optimum() {
        let c = vec![vec![4.0, 1.0, 3.0], vec![2.0, 0.0, 5.0], vec![3.0, 2.0, 2.0]];
        let r = hungarian(&c);
        let total: f64 = r.iter().enumerate().map(|(i, &j)| c[i][j]).sum();
        assert_eq!(total, 5.0);
    }

    #[test]
    fn reference_is_clipped_to_the_tested_extent() {
        let sq = |id: &str, x: f64| Bldg { id: id.into(), rings: vec![vec![[x, 0.0], [x + 10.0, 0.0], [x + 10.0, 10.0], [x, 10.0]]], shape: None, height: None, roof_height: None, direction: None, angle: None };
        let tested = vec![sq("t0", 0.0), sq("t1", 100.0)];
        let mut refs = vec![sq("in", 50.0), sq("out", 500.0), sq("edge", 105.0)];
        assert_eq!(clip_to_extent(&mut refs, &tested), 1);
        assert_eq!(refs.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["in", "edge"]);
    }
}
