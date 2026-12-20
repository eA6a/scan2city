//! Roof and wall generator: footprint rings + roof attributes → triangles.
//!
//! Local plan frame: x east, y north (metres); z up from the ground. Attribute names follow OSM
//! Simple 3D Buildings: `height`, `min_height`, `roof:shape`, `roof:height`, `roof:direction`,
//! `roof:angle`, `roof:orientation`.

use crate::mesh::{emit_welded, Mesh, P3, ROOF, WALL};
use crate::skeleton::{sweep, Quad, Sweep, SweepOptions, P2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoofShape {
    Flat,
    Skillion,
    Gable,
    Hipped,
    Pyramidal,
    HalfHipped,
    Mansard,
}

impl RoofShape {
    /// OSM names, plus the names `mpt extract` used before (`shed`, `hip`, `complex`, `mixed`).
    pub fn parse(s: &str) -> RoofShape {
        match s.trim().to_ascii_lowercase().as_str() {
            "skillion" | "shed" | "lean_to" => RoofShape::Skillion,
            "gabled" | "gable" | "saltbox" => RoofShape::Gable,
            "hipped" | "hip" => RoofShape::Hipped,
            "pyramidal" | "pyramid" => RoofShape::Pyramidal,
            "half-hipped" | "half_hipped" | "gambrel" => RoofShape::HalfHipped,
            "mansard" => RoofShape::Mansard,
            _ => RoofShape::Flat,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            RoofShape::Flat => "flat",
            RoofShape::Skillion => "skillion",
            RoofShape::Gable => "gabled",
            RoofShape::Hipped => "hipped",
            RoofShape::Pyramidal => "pyramidal",
            RoofShape::HalfHipped => "half-hipped",
            RoofShape::Mansard => "mansard",
        }
    }
    pub const ALL: [RoofShape; 7] = [RoofShape::Flat, RoofShape::Skillion, RoofShape::Gable, RoofShape::Hipped, RoofShape::Pyramidal, RoofShape::HalfHipped, RoofShape::Mansard];
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roof {
    pub shape: RoofShape,
    /// top of the building above the ground, m
    pub height: f64,
    /// bottom of the walls above the ground, m (building parts on top of others)
    pub min_height: f64,
    /// ridge or apex above the eaves, m (0: from `angle`, else 30°)
    pub roof_height: f64,
    /// gable/hip: ridge azimuth; skillion: azimuth the slope faces (downhill); degrees clockwise from north
    pub direction: Option<f64>,
    /// pitch, degrees (used when `roof_height` is 0)
    pub angle: Option<f64>,
    /// gable/hip without `direction`: ridge across the longest side instead of along it
    pub across: bool,
}

impl Default for Roof {
    fn default() -> Self {
        Roof { shape: RoofShape::Flat, height: 6.0, min_height: 0.0, roof_height: 0.0, direction: None, angle: None, across: false }
    }
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: P2) -> f64 {
    dot(a, a).sqrt()
}
pub fn signed_area(r: &[P2]) -> f64 {
    (0..r.len()).map(|k| cross(r[k], r[(k + 1) % r.len()])).sum::<f64>() / 2.0
}

/// Drop the closing point, repeated and collinear points; orient outer CCW and holes CW.
pub fn clean(rings: &[Vec<P2>]) -> Vec<Vec<P2>> {
    let mut out = Vec::new();
    for (i, ring) in rings.iter().enumerate() {
        let mut r: Vec<P2> = Vec::with_capacity(ring.len());
        for &p in ring {
            if r.last().is_none_or(|q: &P2| len(sub(p, *q)) > 0.01) {
                r.push(p);
            }
        }
        while r.len() > 1 && len(sub(r[0], *r.last().unwrap())) <= 0.01 {
            r.pop();
        }
        // collinear (and spike) points, until stable
        let mut changed = true;
        while changed && r.len() >= 3 {
            changed = false;
            for k in 0..r.len() {
                let n = r.len();
                let (a, b, c) = (r[(k + n - 1) % n], r[k], r[(k + 1) % n]);
                let (u, v) = (sub(b, a), sub(c, b));
                // within 5 cm of the line through its neighbours (or a spike): the roof sweep
                // would otherwise run a nearly straight vertex at high speed
                let w = sub(c, a);
                let off = if len(w) > 1e-9 { cross(w, sub(b, a)).abs() / len(w) } else { 0.0 };
                if off <= 0.05 || dot(u, v) < 0.0 && cross(u, v).abs() <= 0.01 * len(u) * len(v) || len(u) < 0.01 {
                    r.remove(k);
                    changed = true;
                    break;
                }
            }
        }
        if r.len() < 3 || signed_area(&r).abs() < 0.05 {
            if i == 0 {
                return Vec::new();
            }
            continue;
        }
        let ccw = signed_area(&r) > 0.0;
        if (i == 0) != ccw {
            r.reverse();
        }
        out.push(r);
    }
    out
}

fn azimuth_dir(az_deg: f64) -> P2 {
    let a = az_deg.to_radians();
    [a.sin(), a.cos()]
}

/// Edges of the outer ring that stay put in a gable roof: the wing ends.
fn gable_ends(r: &[P2], ridge: Option<P2>) -> Vec<bool> {
    let n = r.len();
    let edge = |k: usize| sub(r[(k + 1) % n], r[k]);
    let mut ends = vec![false; n];
    if n == 4 {
        let pick_odd = match ridge {
            // the ends are the edges most perpendicular to the ridge
            Some(d) => (dot(edge(1), d) / len(edge(1))).abs() < (dot(edge(0), d) / len(edge(0))).abs(),
            None => len(edge(1)) + len(edge(3)) < len(edge(0)) + len(edge(2)),
        };
        for (k, e) in ends.iter_mut().enumerate() {
            *e = (k % 2 == 1) == pick_odd;
        }
        return ends;
    }
    // either winding: a convex corner turns the same way as the ring
    let area2: f64 = (0..n).map(|k| cross(r[k], r[(k + 1) % n])).sum();
    let convex = |k: usize| cross(edge((k + n - 1) % n), edge(k)) * area2 > 0.0;
    for k in 0..n {
        let l = len(edge(k));
        let (lp, ln) = (len(edge((k + n - 1) % n)), len(edge((k + 1) % n)));
        // a wing's cap: two convex corners, the wing's sides run back from it (antiparallel), and
        // it is shorter than the longer side (else it is the side of a wider block)
        let (ep, en) = (edge((k + n - 1) % n), edge((k + 1) % n));
        let antiparallel = dot(ep, en) < -0.9 * lp * ln;
        ends[k] = convex(k) && convex((k + 1) % n) && antiparallel && l < 0.999 * lp.max(ln);
        if let Some(d) = ridge {
            // with a ridge direction, an end must also be across it
            ends[k] &= (dot(edge(k), d) / l).abs() < 0.5;
        }
    }
    // never two neighbouring ends
    for k in 0..n {
        if ends[k] && ends[(k + 1) % n] {
            ends[(k + 1) % n] = false;
        }
    }
    ends
}

/// A piecewise-linear height map of sweep time.
struct Profile {
    knots: Vec<(f64, f64)>, // (t, z), increasing t
}

impl Profile {
    fn z(&self, t: f64) -> f64 {
        let k = &self.knots;
        if t <= k[0].0 {
            return k[0].1;
        }
        for w in k.windows(2) {
            if t <= w[1].0 {
                let f = (t - w[0].0) / (w[1].0 - w[0].0).max(1e-12);
                return w[0].1 + f * (w[1].1 - w[0].1);
            }
        }
        let n = k.len();
        let (a, b) = (k[n - 2], k[n - 1]);
        b.1 + (t - b.0) * (b.1 - a.1) / (b.0 - a.0).max(1e-12)
    }
}

fn lerp(a: P2, b: P2, f: f64) -> P2 {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
}

fn roof_pieces(quads: &[Quad], prof: &Profile, vertical: &dyn Fn(&Quad) -> bool, pieces: &mut Vec<(Vec<P3>, u8)>) {
    let cuts: Vec<f64> = prof.knots.iter().map(|k| k.0).collect();
    for q in quads {
        // split at the profile's knots so every piece is planar
        let mut ts = vec![q.t0];
        ts.extend(cuts.iter().copied().filter(|&c| c > q.t0 + 1e-9 && c < q.t1 - 1e-9));
        ts.push(q.t1);
        let surf = if vertical(q) { WALL } else { ROOF };
        for w in ts.windows(2) {
            let f0 = (w[0] - q.t0) / (q.t1 - q.t0);
            let f1 = (w[1] - q.t0) / (q.t1 - q.t0);
            let (a0, b0, a1, b1) = (lerp(q.a0, q.a1, f0), lerp(q.b0, q.b1, f0), lerp(q.a0, q.a1, f1), lerp(q.b0, q.b1, f1));
            let (z0, z1) = (prof.z(w[0]), prof.z(w[1]));
            pieces.push((vec![[a0[0], a0[1], z0], [b0[0], b0[1], z0], [b1[0], b1[1], z1], [a1[0], a1[1], z1]], surf));
        }
    }
}

fn cap(rings: &[Vec<P2>], z: &dyn Fn(P2) -> f64, surface: u8, feature: u32, out: &mut Mesh) {
    let mut flat = Vec::new();
    let mut holes = Vec::new();
    for (i, r) in rings.iter().enumerate() {
        if i > 0 {
            holes.push(flat.len() / 2);
        }
        for p in r {
            flat.push(p[0]);
            flat.push(p[1]);
        }
    }
    let Ok(idx) = earcutr::earcut(&flat, &holes, 2) else { return };
    let pts: Vec<P3> = flat.chunks_exact(2).map(|p| [p[0], p[1], z([p[0], p[1]])]).collect();
    out.cap(&pts, &idx, surface, feature);
}

fn wall_pieces(rings: &[Vec<P2>], bottom: f64, top: &dyn Fn(P2) -> f64, pieces: &mut Vec<(Vec<P3>, u8)>) {
    for r in rings {
        let n = r.len();
        for k in 0..n {
            let (a, b) = (r[k], r[(k + 1) % n]);
            let (za, zb) = (top(a), top(b));
            if za <= bottom + 1e-6 && zb <= bottom + 1e-6 {
                continue;
            }
            // outward faces: walk the edge, then up
            let mut q = vec![[a[0], a[1], bottom], [b[0], b[1], bottom]];
            if zb > bottom + 1e-6 {
                q.push([b[0], b[1], zb]);
            }
            if za > bottom + 1e-6 {
                q.push([a[0], a[1], za]);
            }
            pieces.push((q, WALL));
        }
    }
}

fn walls(rings: &[Vec<P2>], bottom: f64, top: &dyn Fn(P2) -> f64, feature: u32, out: &mut Mesh) {
    let mut pieces = Vec::new();
    wall_pieces(rings, bottom, top, &mut pieces);
    for (p, s) in &pieces {
        out.polygon(p, *s, feature);
    }
}

/// Which precision level of the graded skeleton produced a roof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SkeletonLevel {
    /// No skeleton needed (flat, skillion, pyramidal) or the footprint was unusable.
    NotNeeded,
    /// Normalised f64 pass with adaptive epsilons validated first time.
    Direct,
    /// Succeeded after snapping near-collinear / micro edges at escalation step 1..=3.
    Snapped(u8),
    /// Every level failed: the building was built with a flat roof.
    Fallback,
}

impl SkeletonLevel {
    /// Index for stats arrays: 0 not needed, 1 direct, 2..=4 snapped, 5 fallback.
    pub fn index(self) -> usize {
        match self {
            SkeletonLevel::NotNeeded => 0,
            SkeletonLevel::Direct => 1,
            SkeletonLevel::Snapped(k) => 1 + k.clamp(1, 3) as usize,
            SkeletonLevel::Fallback => 5,
        }
    }
}

/// Snap tolerances of the escalation steps: (metres, degrees).
const SNAP_LEVELS: [(f64, f64); 3] = [(0.10, 3.0), (0.25, 6.0), (0.5, 10.0)];
/// Sweep epsilon multipliers of the escalation steps (coarser merging of wavefront vertices).
const SNAP_EPS: [f64; 3] = [1e2, 1e3, 1e4];

/// Build one building (or building part) into `out`. Returns the shape actually built (flat when
/// the requested one failed), or None if the footprint was unusable.
pub fn build(rings: &[Vec<P2>], roof: &Roof, feature: u32, out: &mut Mesh) -> Option<RoofShape> {
    build_graded(rings, roof, feature, out, true).0
}

fn needs_skeleton(s: RoofShape) -> bool {
    !matches!(s, RoofShape::Flat | RoofShape::Skillion)
}

/// `build` that also reports the skeleton level. `graded: false` runs the legacy single pass
/// (fixed epsilons, world frame, no validation, no snapping) for comparison.
pub fn build_graded(rings: &[Vec<P2>], roof: &Roof, feature: u32, out: &mut Mesh, graded: bool) -> (Option<RoofShape>, SkeletonLevel) {
    let rings = clean(rings);
    if rings.is_empty() || roof.height <= roof.min_height {
        return (None, SkeletonLevel::NotNeeded);
    }
    let mark = out.mark();
    let ok_level = if needs_skeleton(roof.shape) { SkeletonLevel::Direct } else { SkeletonLevel::NotNeeded };
    if build_shape(&rings, roof, roof.shape, feature, out, graded.then_some(1.0)) {
        if graded && !out.closed_since(mark) {
            out.mend_t_junctions(mark);
        }
        return (Some(roof.shape), ok_level);
    }
    out.rollback(mark);
    if graded {
        let area0: f64 = rings.iter().map(|r| signed_area(r)).sum();
        for (k, &(tol, deg)) in SNAP_LEVELS.iter().enumerate() {
            let snapped = snap(&rings, tol, deg);
            if snapped.is_empty() {
                continue;
            }
            let area: f64 = snapped.iter().map(|r| signed_area(r)).sum();
            if (area - area0).abs() > 0.05 * area0.abs() {
                continue;
            }
            if build_shape(&snapped, roof, roof.shape, feature, out, Some(SNAP_EPS[k])) {
                return (Some(roof.shape), SkeletonLevel::Snapped(k as u8 + 1));
            }
            out.rollback(mark);
        }
        // last escalation: tiny holes (light wells, tracing noise < 8 m²) are roofed over
        let kept: Vec<Vec<P2>> = rings.iter().enumerate().filter(|(i, r)| *i == 0 || signed_area(r).abs() >= 8.0).map(|(_, r)| r.clone()).collect();
        if kept.len() < rings.len() {
            for (k, &(tol, deg)) in SNAP_LEVELS.iter().enumerate() {
                let snapped = if k == 0 { kept.clone() } else { snap(&kept, tol, deg) };
                if snapped.is_empty() {
                    continue;
                }
                if build_shape(&snapped, roof, roof.shape, feature, out, Some(SNAP_EPS[k])) && out.seal_level_gaps(mark, ROOF, feature) {
                    return (Some(roof.shape), SkeletonLevel::Snapped(SNAP_LEVELS.len() as u8));
                }
                out.rollback(mark);
            }
        }
    }
    build_shape(&rings, roof, RoofShape::Flat, feature, out, None);
    (Some(RoofShape::Flat), SkeletonLevel::Fallback)
}

/// Merge vertices closer than `tol`, drop vertices within `tol` of their neighbours' line or
/// turning by less than `deg`, until stable; orientation as `clean`.
fn snap(rings: &[Vec<P2>], tol: f64, deg: f64) -> Vec<Vec<P2>> {
    let sin_min = deg.to_radians().sin();
    let mut out = Vec::new();
    for (i, ring) in rings.iter().enumerate() {
        let mut r = ring.clone();
        let mut changed = true;
        while changed && r.len() >= 3 {
            changed = false;
            for k in 0..r.len() {
                let n = r.len();
                let (a, b, c) = (r[(k + n - 1) % n], r[k], r[(k + 1) % n]);
                let (u, v) = (sub(b, a), sub(c, b));
                if len(v) < tol {
                    // micro edge b→c: replace both ends by the midpoint
                    r[k] = lerp(b, c, 0.5);
                    r.remove((k + 1) % n);
                    changed = true;
                    break;
                }
                let w = sub(c, a);
                let off = if len(w) > 1e-12 { cross(w, u).abs() / len(w) } else { 0.0 };
                let turn = cross(u, v).abs() / (len(u) * len(v)).max(1e-18);
                if off <= tol || turn < sin_min && dot(u, v) > 0.0 {
                    r.remove(k);
                    changed = true;
                    break;
                }
            }
        }
        if r.len() < 3 || signed_area(&r).abs() < 0.05 {
            if i == 0 {
                return Vec::new();
            }
            continue;
        }
        if (i == 0) != (signed_area(&r) > 0.0) {
            r.reverse();
        }
        out.push(r);
    }
    out
}

/// Feature size: the shortest edge and the smallest vertex-to-(non-adjacent)-edge distance.
fn feature_size(rings: &[Vec<P2>]) -> f64 {
    let mut f = f64::MAX;
    let edges: Vec<(usize, P2, P2)> = rings.iter().enumerate().flat_map(|(ri, r)| (0..r.len()).map(move |k| (ri, r[k], r[(k + 1) % r.len()]))).collect();
    for &(_, a, b) in &edges {
        f = f.min(len(sub(b, a)));
    }
    if edges.len() > 400 {
        return f;
    }
    for r in rings {
        for &p in r {
            for &(_, a, b) in &edges {
                if p == a || p == b {
                    continue;
                }
                let ab = sub(b, a);
                let s = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-300)).clamp(0.0, 1.0);
                f = f.min(len(sub(p, lerp(a, b, s))));
            }
        }
    }
    f
}

/// Normalised graded sweep: rings moved to their bbox centre and scaled to unit size, epsilons
/// scaled to the feature size, the result validated and mapped back to the world frame.
fn graded_sweep(rings: &[Vec<P2>], weights: &[f64], reweight_at: Option<f64>, eps_scale: f64) -> Option<Sweep> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in rings.iter().flatten() {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let s = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    if !(s > 0.0 && s.is_finite()) {
        return None;
    }
    let unit: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| [(p[0] - c[0]) / s, (p[1] - c[1]) / s]).collect()).collect();
    let eps = ((feature_size(&unit) * 1e-4).clamp(1e-12, 1e-6) * eps_scale).min(1e-3);
    let n_edges = weights.len();
    let o = SweepOptions { eps, ..Default::default() };
    let sw = match reweight_at {
        Some(f) => {
            let g = sweep(&unit, weights, &o).ok()?;
            sweep(&unit, weights, &SweepOptions { reweight: Some((f * g.t_max, vec![1.0; n_edges])), ..o })
        }
        None => sweep(&unit, weights, &o),
    }
    .ok()?;
    if !validate(&unit, &sw, eps, 0.005 / s) {
        return None;
    }
    let w = |p: P2| [p[0] * s + c[0], p[1] * s + c[1]];
    let quads = sw.quads.iter().map(|q| Quad { origin: q.origin, a0: w(q.a0), b0: w(q.b0), b1: w(q.b1), a1: w(q.a1), t0: q.t0 * s, t1: q.t1 * s }).collect();
    Some(Sweep { quads, t_max: sw.t_max * s, top: sw.top.iter().map(|r| r.iter().map(|&p| w(p)).collect()).collect() })
}

fn quad_area(q: &Quad) -> f64 {
    (cross(sub(q.b0, q.a0), sub(q.b1, q.a0)) + cross(sub(q.b1, q.a0), sub(q.a1, q.a0))) / 2.0
}

/// Unit-frame checks: finite, heights monotone, every trapezoid planar and not folded over
/// (self-intersection), inside the footprint's bbox, and together covering the footprint area.
fn validate(rings: &[Vec<P2>], sw: &Sweep, eps: f64, weld: f64) -> bool {
    let area: f64 = rings.iter().map(|r| signed_area(r)).sum();
    if sw.quads.is_empty() || !(sw.t_max > 0.0) || area <= 0.0 {
        return false;
    }
    let tol = (100.0 * eps).clamp(1e-6, 1e-3);
    let mut plan = 0.0;
    for q in &sw.quads {
        let pts = [q.a0, q.b0, q.b1, q.a1];
        if !pts.iter().flatten().all(|v| v.is_finite() && v.abs() <= 0.5 + tol) || !(q.t1.is_finite() && q.t1 >= q.t0 - tol && q.t0 >= -tol && q.t1 <= sw.t_max + tol) {
            return false;
        }
        // planar: the edge at t0 and at t1 are parallel (or one has collapsed)
        let (e0, e1) = (sub(q.b0, q.a0), sub(q.b1, q.a1));
        // (the far corner's offset from the plane of the other three stays under half the mesh's
        // 1 cm weld, 5 mm, expressed in the unit frame)
        let (l0, l1) = (len(e0), len(e1));
        if cross(e0, e1).abs() / l0.max(l1).max(1e-12) > weld.max(1e-6) {
            return false;
        }
        let a = quad_area(q);
        if a < -1e-4 * area - tol * tol {
            return false;
        }
        plan += a;
    }
    (plan - area).abs() <= 2e-3 * area + tol
}

fn roof_height(roof: &Roof, run: f64) -> f64 {
    let avail = (roof.height - roof.min_height).max(0.0);
    let h = if roof.roof_height > 0.0 { roof.roof_height } else { run * roof.angle.unwrap_or(30.0).to_radians().tan() };
    h.min(avail)
}

fn build_shape(rings: &[Vec<P2>], roof: &Roof, shape: RoofShape, feature: u32, out: &mut Mesh, grade: Option<f64>) -> bool {
    let (h, base) = (roof.height, roof.min_height);
    match shape {
        RoofShape::Flat => {
            walls(rings, base, &|_| h, feature, out);
            cap(rings, &|_| h, ROOF, feature, out);
            true
        }
        RoofShape::Skillion => {
            let d = match roof.direction {
                Some(az) => azimuth_dir(az),
                None => {
                    // slope down across the longest edge of the outer ring
                    let r = &rings[0];
                    let k = (0..r.len()).max_by(|&i, &j| len(sub(r[(i + 1) % r.len()], r[i])).total_cmp(&len(sub(r[(j + 1) % r.len()], r[j])))).unwrap();
                    let e = sub(r[(k + 1) % r.len()], r[k]);
                    let l = len(e);
                    [e[1] / l, -e[0] / l]
                }
            };
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for p in rings.iter().flatten() {
                let s = dot(*p, d);
                lo = lo.min(s);
                hi = hi.max(s);
            }
            let rh = roof_height(roof, hi - lo);
            let z = move |p: P2| h - (dot(p, d) - lo) / (hi - lo).max(1e-9) * rh;
            walls(rings, base, &z, feature, out);
            cap(rings, &z, ROOF, feature, out);
            true
        }
        RoofShape::Pyramidal => {
            let r = &rings[0];
            let n = r.len();
            let convex = (0..n).all(|k| cross(sub(r[(k + 1) % n], r[k]), sub(r[(k + 2) % n], r[(k + 1) % n])) > -1e-9);
            if rings.len() > 1 || !convex {
                return build_shape(rings, roof, RoofShape::Hipped, feature, out, grade);
            }
            let c = r.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0] / n as f64, s[1] + p[1] / n as f64]);
            let run = r.iter().map(|p| len(sub(*p, c))).fold(f64::MAX, f64::min);
            let rh = roof_height(roof, run);
            let eave = h - rh;
            walls(rings, base, &|_| eave, feature, out);
            for k in 0..n {
                let (a, b) = (r[k], r[(k + 1) % n]);
                out.tri([[a[0], a[1], eave], [b[0], b[1], eave], [c[0], c[1], h]], ROOF, feature, true);
            }
            true
        }
        RoofShape::Hipped | RoofShape::Gable | RoofShape::HalfHipped | RoofShape::Mansard => {
            let ridge = roof.direction.map(azimuth_dir).map(|d| if roof.across { [d[1], -d[0]] } else { d });
            let ridge = ridge.or_else(|| {
                if !roof.across {
                    return None;
                }
                let r = &rings[0];
                let k = (0..r.len()).max_by(|&i, &j| len(sub(r[(i + 1) % r.len()], r[i])).total_cmp(&len(sub(r[(j + 1) % r.len()], r[j])))).unwrap();
                let e = sub(r[(k + 1) % r.len()], r[k]);
                let l = len(e);
                Some([e[1] / l, -e[0] / l])
            });
            let n_edges: usize = rings.iter().map(|r| r.len()).sum();
            let mut ends = vec![false; n_edges];
            if matches!(shape, RoofShape::Gable | RoofShape::HalfHipped) {
                ends[..rings[0].len()].copy_from_slice(&gable_ends(&rings[0], ridge));
            }
            let gabled: Vec<f64> = ends.iter().map(|&e| if e { 0.0 } else { 1.0 }).collect();
            let reweight_at = (shape == RoofShape::HalfHipped).then_some(0.6);
            let sw = if let Some(eps_scale) = grade {
                graded_sweep(rings, &gabled, reweight_at, eps_scale)
            } else {
                match reweight_at {
                    Some(f) => {
                        let Ok(g) = sweep(rings, &gabled, &SweepOptions::default()) else { return false };
                        sweep(rings, &gabled, &SweepOptions { reweight: Some((f * g.t_max, vec![1.0; n_edges])), ..Default::default() }).ok()
                    }
                    None => sweep(rings, &gabled, &SweepOptions::default()).ok(),
                }
            };
            let Some(sw) = sw else { return false };
            if sw.t_max <= 1e-9 {
                return false;
            }
            let rh = roof_height(roof, sw.t_max);
            let eave = h - rh;
            let prof = match shape {
                // steep lower slopes take 70% of the height in the first quarter of the run
                RoofShape::Mansard => Profile { knots: vec![(0.0, eave), (0.25 * sw.t_max, eave + 0.7 * rh), (sw.t_max, h)] },
                _ => Profile { knots: vec![(0.0, eave), (sw.t_max, h)] },
            };
            let vertical = |q: &Quad| {
                // a gable end swept no plan area
                let a = cross(sub(q.b0, q.a0), sub(q.b1, q.a0)) + cross(sub(q.b1, q.a0), sub(q.a1, q.a0));
                a.abs() < 1e-6 * (1.0 + len(sub(q.b0, q.a0)) * (q.t1 - q.t0))
            };
            let mut pieces = Vec::new();
            wall_pieces(rings, base, &|_| eave, &mut pieces);
            roof_pieces(&sw.quads, &prof, &vertical, &mut pieces);
            emit_welded(&pieces, feature, out);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: f64, h: f64) -> Vec<P2> {
        vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
    }

    #[test]
    fn every_shape_is_closed_and_tops_out() {
        let shapes = [rect(12.0, 8.0), vec![[0.0, 0.0], [12.0, 0.0], [12.0, 6.0], [6.0, 6.0], [6.0, 14.0], [0.0, 14.0]]];
        for fp in shapes {
            for shape in RoofShape::ALL {
                let roof = Roof { shape, height: 9.0, min_height: 0.0, roof_height: 3.0, ..Default::default() };
                let mut m = Mesh::default();
                assert_eq!(build(&[fp.clone()], &roof, 7, &mut m), Some(shape));
                let zmax = m.verts.iter().map(|v| v.pos[2]).fold(f32::MIN, f32::max);
                assert!((zmax - 9.0).abs() < 1e-3, "{shape:?} top {zmax}");
                assert!(m.closed(), "{shape:?} on {fp:?} is not watertight (with a ground cap)");
                assert!(m.verts.iter().all(|v| v.feature == 7));
                // the roof covers the footprint exactly in plan
                let area = signed_area(&fp);
                let roof_plan = m.plan_area(ROOF);
                assert!((roof_plan - area).abs() < 1e-3 * area, "{shape:?}: roof plan {roof_plan} vs {area}");
            }
        }
    }

    #[test]
    fn gable_puts_the_ridge_along_the_requested_direction() {
        let mut m = Mesh::default();
        let roof = Roof { shape: RoofShape::Gable, height: 8.0, roof_height: 3.0, direction: Some(0.0), ..Default::default() };
        build(&[rect(8.0, 16.0)], &roof, 0, &mut m);
        // ridge along north: top vertices share x = 4
        for v in m.verts.iter().filter(|v| (v.pos[2] - 8.0).abs() < 1e-4) {
            assert!((v.pos[0] - 4.0).abs() < 1e-4, "{:?}", v.pos);
        }
        // gable end walls exist above the eaves
        assert!(m.verts.iter().any(|v| v.surface() == WALL && v.pos[2] > 5.5));
    }

    /// Every real footprint of the Port Waikato extract builds as hipped and gabled without falling
    /// back, watertight, covering its footprint.
    #[test]
    fn real_footprints() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../public/gis/port-waikato/buildings.geojson");
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let fc: serde_json::Value = serde_json::from_str(&text).unwrap();
        let feats = fc["features"].as_array().unwrap();
        let (mut n, mut fallback, mut leaky, mut off) = (0, Vec::new(), Vec::new(), Vec::new());
        let t0 = std::time::Instant::now();
        let mut tris = 0;
        let (mut before, mut after) = ([0usize; 6], [0usize; 6]);
        for f in feats.iter().filter(|f| std::env::var("LOD2_ID").map_or(true, |i| f["properties"]["id"].to_string() == i)) {
            let rings: Vec<Vec<P2>> = f["geometry"]["coordinates"].as_array().unwrap().iter().map(|r| r.as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect()).collect();
            let (lon0, lat0) = (rings[0][0][0], rings[0][0][1]);
            let k = 111_320.0 * lat0.to_radians().cos();
            let local: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| [(p[0] - lon0) * k, (p[1] - lat0) * 110_574.0]).collect()).collect();
            let cl = clean(&local);
            if cl.is_empty() {
                continue;
            }
            let area: f64 = cl.iter().map(|r| signed_area(r)).sum();
            for shape in [RoofShape::Hipped, RoofShape::Gable, RoofShape::Mansard, RoofShape::HalfHipped].into_iter().filter(|s| std::env::var("LOD2_SHAPE").map_or(true, |x| x == s.name())) {
                let mut m = Mesh::default();
                let roof = Roof { shape, height: 7.0, roof_height: 2.5, ..Default::default() };
                let mut legacy = Mesh::default();
                let (lg, ll) = build_graded(&local, &roof, 0, &mut legacy, false);
                before[if lg == Some(shape) { ll.index() } else { 5 }] += 1;
                let (got, level) = build_graded(&local, &roof, 0, &mut m, true);
                after[level.index()] += 1;
                n += 1;
                tris += m.triangles();
                let id = f["properties"]["id"].as_i64().unwrap_or(-1);
                if got != Some(shape) {
                    fallback.push((id, shape));
                } else if !m.closed() {
                    let open = m.open_edges();
                    let len: f64 = open.iter().map(|(a, b)| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()).sum();
                    if std::env::var("LOD2_DEBUG").is_ok() {
                        eprintln!("{id} {} open {:?}", shape.name(), open);
                    }
                    leaky.push((id, shape, open.len(), (len * 1000.0).round() / 1000.0));
                } else if (m.plan_area(ROOF) - area).abs() > 0.01 * area.abs() + 0.05 {
                    off.push((id, shape, m.plan_area(ROOF), area));
                }
            }
        }
        let dt = t0.elapsed().as_secs_f64();
        eprintln!("{n} roofs, {tris} triangles in {dt:.3}s; fallback {}, leaky {}, area off {}", fallback.len(), leaky.len(), off.len());
        eprintln!("fallback {:?}
leaky {:?}
off {:?}", &fallback[..fallback.len().min(12)], &leaky[..leaky.len().min(40)], &off[..off.len().min(6)]);
        eprintln!("levels [none, direct, snap1, snap2, snap3, fallback]: legacy {before:?}, graded {after:?}");
        assert!(after[5] <= before[5], "graded falls back more than legacy");
        assert!(fallback.is_empty(), "fallbacks: {fallback:?}");
        assert!(leaky.is_empty(), "leaky roofs: {leaky:?}");
        assert!(off.len() * 50 <= n, "roof area off");
    }
    fn degenerate_cases() -> Vec<(&'static str, Vec<Vec<P2>>)> {
        let l = vec![[0.0, 0.0], [12.0, 0.0], [12.0, 6.0], [6.0, 6.0], [6.0, 14.0], [0.0, 14.0]];
        let t = vec![[0.0, 0.0], [18.0, 0.0], [18.0, 6.0], [12.0, 6.0], [12.0, 15.0], [6.0, 15.0], [6.0, 6.0], [0.0, 6.0]];
        let u = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 12.0], [14.0, 12.0], [14.0, 5.0], [6.0, 5.0], [6.0, 12.0], [0.0, 12.0]];
        let off = |r: &Vec<P2>, d: f64| r.iter().map(|p| [p[0] + d, p[1] + d]).collect::<Vec<P2>>();
        // near-collinear: extra vertices bowed 6-9 cm (just past clean's 5 cm) along long sides
        let bowed = |r: &Vec<P2>| {
            let n = r.len();
            let mut o = Vec::new();
            for k in 0..n {
                let (a, b) = (r[k], r[(k + 1) % n]);
                o.push(a);
                let d = sub(b, a);
                let l = len(d);
                if l > 7.0 {
                    let nrm = [-d[1] / l, d[0] / l];
                    for (f, h) in [(0.3, 0.07), (0.6, -0.06), (0.8, 0.09)] {
                        o.push([a[0] + d[0] * f + nrm[0] * h, a[1] + d[1] * f + nrm[1] * h]);
                    }
                }
            }
            o
        };
        // 1-2 cm jogs: steps at every corner
        let jogged = |r: &Vec<P2>| {
            let n = r.len();
            let mut o = Vec::new();
            for k in 0..n {
                let (a, b) = (r[k], r[(k + 1) % n]);
                let d = sub(b, a);
                let l = len(d);
                let nrm = [-d[1] / l, d[0] / l];
                let m = lerp(a, b, 0.5);
                o.push(a);
                o.push(m);
                o.push([m[0] + nrm[0] * 0.015, m[1] + nrm[1] * 0.015]);
                o.push([m[0] + nrm[0] * 0.015 + d[0] / l * 0.012, m[1] + nrm[1] * 0.015 + d[1] / l * 0.012]);
            }
            o
        };
        let sliver = vec![[0.0, 0.0], [30.0, 0.0], [30.0, 0.6], [0.0, 0.65]];
        let hole_outer = rect(20.0, 20.0);
        let hole = vec![[6.0, 6.0], [6.0, 14.0], [14.0, 14.0], [14.0, 6.0]];
        let mut cases: Vec<(&str, Vec<Vec<P2>>)> = vec![];
        for (name, r) in [("L", &l), ("T", &t), ("U", &u)] {
            cases.push((name, vec![r.clone()]));
            cases.push((name, vec![off(r, 5e6)]));
            cases.push((name, vec![bowed(r)]));
            cases.push((name, vec![off(&bowed(r), 5e6)]));
            cases.push((name, vec![jogged(r)]));
            cases.push((name, vec![off(&jogged(r), 5e6)]));
        }
        cases.push(("sliver", vec![sliver.clone()]));
        cases.push(("sliver", vec![off(&sliver, 5e6)]));
        cases.push(("hole", vec![hole_outer.clone(), hole.clone()]));
        cases.push(("hole", vec![off(&hole_outer, 5e6), off(&hole, 5e6)]));
        cases.push(("hole", vec![bowed(&hole_outer), jogged(&hole)]));
        cases.push(("hole", vec![off(&bowed(&hole_outer), 5e6), off(&jogged(&hole), 5e6)]));
        cases
    }

    #[test]
    fn graded_skeleton_on_degenerate_footprints() {
        let (mut before, mut after) = ([0usize; 6], [0usize; 6]);
        let mut n = 0;
        for (name, rings) in degenerate_cases() {
            for shape in [RoofShape::Hipped, RoofShape::Gable, RoofShape::HalfHipped, RoofShape::Mansard] {
                let roof = Roof { shape, height: 7.0, roof_height: 2.5, ..Default::default() };
                let mut m0 = Mesh::default();
                let (g0, l0) = build_graded(&rings, &roof, 0, &mut m0, false);
                // the legacy path does not validate: count an unvalidated, leaky or off-area roof as a failure
                let cl = clean(&rings);
                let area: f64 = cl.iter().map(|r| signed_area(r)).sum();
                let good0 = g0 == Some(shape) && m0.closed() && (m0.plan_area(ROOF) - area).abs() <= 0.01 * area + 0.05;
                before[if good0 { l0.index() } else { 5 }] += 1;
                let mut m = Mesh::default();
                let (g, l) = build_graded(&rings, &roof, 0, &mut m, true);
                after[l.index()] += 1;
                n += 1;
                assert!(g.is_some(), "{name}");
                let far = rings[0][0][0].abs() > 1e5;
                if g == Some(shape) && !far && name != "sliver" {
                    let pa = m.plan_area(ROOF);
                    assert!((pa - area).abs() <= 0.06 * area + 0.05, "{name} {shape:?} level {l:?}: roof plan {pa} vs {area}");
                }
            }
        }
        eprintln!("{n} degenerate roofs, levels [none, direct, snap1, snap2, snap3, fallback]: legacy {before:?}, graded {after:?}");
        assert!(after[5] <= before[5], "graded fell back more often");
        assert!(after[5] * 10 <= n, "too many fallbacks: {after:?}");
    }

    #[test]
    fn levels_are_reported() {
        let mut m = Mesh::default();
        let roof = Roof { shape: RoofShape::Hipped, height: 7.0, roof_height: 2.5, ..Default::default() };
        assert_eq!(build_graded(&[rect(10.0, 6.0)], &roof, 0, &mut m, true), (Some(RoofShape::Hipped), SkeletonLevel::Direct));
        let flat = Roof { shape: RoofShape::Flat, ..roof };
        assert_eq!(build_graded(&[rect(10.0, 6.0)], &flat, 0, &mut m, true).1, SkeletonLevel::NotNeeded);
    }

    /// Port Waikato building 6: a 3 m² tracing hole that pokes through the outer wall. The roof
    /// is kept (hole roofed over) and the mesh stays closed.
    #[test]
    fn noise_hole_is_roofed_over() {
        let outer: Vec<P2> = [[0.0, 0.0], [0.11, -5.21], [5.1, -5.1], [5.24, -10.75], [13.14, -10.58], [13.28, -16.8], [8.94, -16.9], [8.99, -19.08], [5.17, -19.17], [5.3, -24.42], [0.68, -24.53], [0.87, -32.39], [-21.82, -32.93], [-22.13, -19.37], [-24.49, -19.43], [-24.45, -21.62], [-28.05, -21.7], [-28.23, -13.76], [-18.68, -13.54], [-18.93, -2.89], [-7.53, -2.63], [-7.59, -0.17]].to_vec();
        let hole: Vec<P2> = [[-24.3, -20.04], [-24.3, -20.78], [-22.54, -21.01], [-22.55, -20.51], [-21.56, -19.98], [-21.57, -19.24], [-22.58, -19.0], [-22.82, -19.5]].to_vec();
        for shape in [RoofShape::Hipped, RoofShape::Gable, RoofShape::Mansard, RoofShape::HalfHipped] {
            let roof = Roof { shape, height: 7.0, roof_height: 2.5, ..Default::default() };
            let mut m = Mesh::default();
            let (got, level) = build_graded(&[outer.clone(), hole.clone()], &roof, 0, &mut m, true);
            assert_eq!(got, Some(shape), "{}", shape.name());
            assert_ne!(level, SkeletonLevel::Fallback);
            assert!(m.closed(), "{} open {:?}", shape.name(), m.open_edges());
        }
    }
}
