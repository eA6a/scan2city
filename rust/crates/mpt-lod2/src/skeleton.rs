//! Weighted straight skeleton by wavefront simulation.
//!
//! Every footprint edge moves inward at its own speed (its weight; 0 keeps a gable end in
//! place). Instead of building the skeleton graph and then its faces, the sweep emits the
//! surface directly: each wavefront edge traces a trapezoid between the last time one of its two
//! end vertices changed and now. Vertices move linearly between events, so the trapezoids are
//! exact, and the trapezoids of one origin edge are coplanar. Time is horizontal distance at unit
//! weight; the caller maps it to height.
//!
//! Rings: outer counter-clockwise, holes clockwise (interior always on the left).

pub type P2 = [f64; 2];

/// One trapezoid swept by a wavefront edge: `a0 → b0` at `t0`, `b1 → a1` at `t1`.
#[derive(Debug, Clone, Copy)]
pub struct Quad {
    pub origin: usize,
    pub a0: P2,
    pub b0: P2,
    pub b1: P2,
    pub a1: P2,
    pub t0: f64,
    pub t1: f64,
}

#[derive(Debug, Clone, Copy)]
struct Edge {
    d: P2, // unit direction
    n: P2, // inward unit normal (left of d)
    w: f64,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    p0: P2,
    t0: f64,
    v: P2,
    out: usize, // origin edge of the edge leaving this node
    open: f64,  // when the trapezoid of the leaving edge was opened
    /// where the node ends at the event being processed: nodes that merge share one point exactly
    end: Option<P2>,
}

impl Node {
    fn at(&self, t: f64) -> P2 {
        [self.p0[0] + self.v[0] * (t - self.t0), self.p0[1] + self.v[1] * (t - self.t0)]
    }
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len(a: P2) -> f64 {
    dot(a, a).sqrt()
}

/// Options of one sweep.
#[derive(Debug, Clone, Default)]
pub struct SweepOptions {
    /// Stop at this time; the wavefront left then is returned (flat top of a mansard or a capped roof).
    pub stop: Option<f64>,
    /// At this time every edge's weight becomes the given one (half-hipped: gable ends start moving).
    pub reweight: Option<(f64, Vec<f64>)>,
    /// Length tolerance for merging wavefront vertices and dropping collapsed rings (0: 1e-7, the
    /// fixed default; the graded builder passes one scaled to the footprint's feature size).
    pub eps: f64,
}

#[derive(Debug, Default)]
pub struct Sweep {
    pub quads: Vec<Quad>,
    /// Largest time reached (the ridge or apex at unit slope).
    pub t_max: f64,
    /// Rings still alive at `stop`.
    pub top: Vec<Vec<P2>>,
}

#[derive(Debug, PartialEq)]
pub enum SkeletonError {
    Degenerate,
    NoProgress,
}

const EPS: f64 = 1e-9;

struct State {
    edges: Vec<Edge>,
    rings: Vec<Vec<Node>>,
    out: Sweep,
    eps: f64,
}

impl State {
    /// Velocity of a vertex between the lines of edges `i` (in) and `o` (out); None for a spike.
    fn velocity(&self, i: usize, o: usize) -> Option<P2> {
        let (a, b) = (self.edges[i], self.edges[o]);
        let det = cross(a.n, b.n);
        if det.abs() < 1e-9 {
            return if dot(a.n, b.n) > 0.0 { Some([a.n[0] * a.w.max(b.w), a.n[1] * a.w.max(b.w)]) } else { None };
        }
        let v = [(a.w * b.n[1] - b.w * a.n[1]) / det, (a.n[0] * b.w - b.n[0] * a.w) / det];
        // nearly parallel lines with different speeds: the vertex would fly off
        if len(v) > 1e4 {
            return Some([a.n[0] * a.w.max(b.w), a.n[1] * a.w.max(b.w)]);
        }
        Some(v)
    }

    fn node(&self, p: P2, t: f64, inn: usize, out: usize) -> Node {
        let v = self.velocity(inn, out).unwrap_or([0.0, 0.0]);
        Node { p0: p, t0: t, v, out, open: t, end: None }
    }

    /// Emit the trapezoid of edge `k` of ring `r` up to `t` and reopen it.
    fn close(&mut self, r: usize, k: usize, t: f64) {
        let ring = &self.rings[r];
        let n = ring.len();
        let (a, b) = (ring[k], ring[(k + 1) % n]);
        if t - a.open > EPS {
            let (a1, b1) = (a.end.unwrap_or_else(|| a.at(t)), b.end.unwrap_or_else(|| b.at(t)));
            self.out.quads.push(Quad { origin: a.out, a0: a.at(a.open), b0: b.at(a.open), b1, a1, t0: a.open, t1: t });
        }
        self.rings[r][k].open = t;
    }

    fn close_ring(&mut self, r: usize, t: f64) {
        for k in 0..self.rings[r].len() {
            self.close(r, k, t);
        }
    }

    /// Re-derive node `k` of ring `r` at time `t` from its current neighbours' origins.
    fn refresh(&mut self, r: usize, k: usize, t: f64) {
        let n = self.rings[r].len();
        let prev = (k + n - 1) % n;
        self.close(r, prev, t);
        self.close(r, k, t);
        let inn = self.rings[r][prev].out;
        let nd = self.rings[r][k];
        self.rings[r][k] = self.node(nd.at(t), t, inn, nd.out);
    }

    /// Remove degeneracies at time `t`: tiny rings, zero-length edges, straight vertices and spikes.
    fn cleanup(&mut self, t: f64) {
        let mut r = 0;
        while r < self.rings.len() {
            let mut changed = true;
            let mut guard = 0;
            while changed && guard < 1000 {
                changed = false;
                guard += 1;
                let n = self.rings[r].len();
                if n < 3 || ring_area(&self.rings[r], t).abs() < self.eps {
                    break;
                }
                for k in 0..n {
                    let n = self.rings[r].len();
                    let (kp, k1) = ((k + n - 1) % n, (k + 1) % n);
                    let a = self.rings[r][k];
                    let b = self.rings[r][k1];
                    // zero-length edge: merge its ends
                    if len(sub(b.at(t), a.at(t))) < self.eps {
                        let pm = a.at(t);
                        self.rings[r][k].end = Some(pm);
                        self.rings[r][k1].end = Some(pm);
                        self.close(r, kp, t);
                        self.close(r, k, t);
                        self.close(r, k1, t);
                        let inn = self.rings[r][kp].out;
                        let m = self.node(pm, t, inn, b.out);
                        self.rings[r][k] = m;
                        self.rings[r].remove(k1);
                        changed = true;
                        break;
                    }
                    let (ei, eo) = (self.edges[self.rings[r][kp].out], self.edges[a.out]);
                    if cross(ei.d, eo.d).abs() < 1e-9 {
                        // straight or spike vertex: drop it
                        self.close(r, kp, t);
                        self.close(r, k, t);
                        let spike = dot(ei.d, eo.d) < 0.0;
                        let p = self.rings[r][kp].at(t);
                        let q = b.at(t);
                        if spike && dot(sub(q, p), ei.d) < 0.0 {
                            self.rings[r][kp].out = a.out;
                        }
                        self.rings[r].remove(k);
                        let n = self.rings[r].len();
                        if n >= 3 {
                            let kp = if k == 0 { n - 1 } else { k - 1 };
                            self.refresh(r, kp, t);
                            let k1 = kp + 1;
                            self.refresh(r, k1 % n, t);
                        }
                        changed = true;
                        break;
                    }
                }
            }
            let n = self.rings[r].len();
            if n < 3 || ring_area(&self.rings[r], t).abs() < self.eps {
                self.close_ring(r, t);
                self.rings.remove(r);
            } else {
                r += 1;
            }
        }
    }
}

fn ring_area(ring: &[Node], t: f64) -> f64 {
    let n = ring.len();
    let mut s = 0.0;
    for k in 0..n {
        let (a, b) = (ring[k].at(t), ring[(k + 1) % n].at(t));
        s += a[0] * b[1] - b[0] * a[1];
    }
    s / 2.0
}

enum Event {
    Edge(usize, usize),
    Split(usize, usize, usize, usize),
    Reweight,
    Stop,
}

/// Sweep the wavefront of `rings` (outer CCW, holes CW, no repeated closing point) with one weight
/// per edge in ring order.
pub fn sweep(rings: &[Vec<P2>], weights: &[f64], o: &SweepOptions) -> Result<Sweep, SkeletonError> {
    let mut st = State { edges: Vec::new(), rings: Vec::new(), out: Sweep::default(), eps: if o.eps > 0.0 { o.eps } else { 1e-7 } };
    let mut wi = 0;
    for ring in rings {
        let n = ring.len();
        if n < 3 {
            return Err(SkeletonError::Degenerate);
        }
        let first = st.edges.len();
        for k in 0..n {
            let d = sub(ring[(k + 1) % n], ring[k]);
            let l = len(d);
            if l < 1e-9 {
                return Err(SkeletonError::Degenerate);
            }
            let d = [d[0] / l, d[1] / l];
            st.edges.push(Edge { d, n: [-d[1], d[0]], w: weights.get(wi).copied().unwrap_or(1.0) });
            wi += 1;
        }
        let mut nodes = Vec::with_capacity(n);
        for k in 0..n {
            let inn = first + (k + n - 1) % n;
            nodes.push(st.node(ring[k], 0.0, inn, first + k));
        }
        st.rings.push(nodes);
    }
    let mut t = 0.0;
    let mut reweight = o.reweight.clone();
    // the graded builder (eps set) escalates instead of grinding through a stuck sweep
    let budget = if o.eps > 0.0 { 8 } else { 50 } * st.edges.len() * st.edges.len() + 100;
    for _ in 0..budget {
        st.cleanup(t);
        if st.rings.is_empty() {
            st.out.t_max = t;
            return Ok(st.out);
        }
        let mut best = f64::INFINITY;
        let mut ev = Event::Stop;
        for (r, ring) in st.rings.iter().enumerate() {
            let n = ring.len();
            for k in 0..n {
                let (a, b) = (ring[k], ring[(k + 1) % n]);
                let e = st.edges[a.out];
                let l = dot(sub(b.at(t), a.at(t)), e.d);
                let rate = dot(sub(b.v, a.v), e.d);
                if rate < -1e-12 {
                    let te = t + (l / -rate).max(0.0);
                    if te < best {
                        best = te;
                        ev = Event::Edge(r, k);
                    }
                }
            }
        }
        // split events: a reflex vertex runs into an edge of any ring
        for (r, ring) in st.rings.iter().enumerate() {
            let n = ring.len();
            for k in 0..n {
                let kp = (k + n - 1) % n;
                let (ei, eo) = (st.edges[ring[kp].out], st.edges[ring[k].out]);
                if cross(ei.d, eo.d) > -1e-9 {
                    continue;
                }
                let v = ring[k];
                let pv = v.at(t);
                for (r2, ring2) in st.rings.iter().enumerate() {
                    let n2 = ring2.len();
                    for j in 0..n2 {
                        if r2 == r && (j == k || j == kp) {
                            continue;
                        }
                        let (a, b) = (ring2[j], ring2[(j + 1) % n2]);
                        let e = st.edges[a.out];
                        let d0 = dot(e.n, sub(pv, a.at(t)));
                        let denom = e.w - dot(e.n, v.v);
                        if denom <= 1e-12 || d0 < -st.eps {
                            continue;
                        }
                        let ts = t + d0.max(0.0) / denom;
                        if ts >= best {
                            continue;
                        }
                        let (h, pa, pb) = (v.at(ts), a.at(ts), b.at(ts));
                        let ab = sub(pb, pa);
                        let l2 = dot(ab, ab);
                        if l2 < 1e-14 {
                            continue;
                        }
                        let s = dot(sub(h, pa), ab) / l2;
                        if (-1e-6..=1.0 + 1e-6).contains(&s) {
                            best = ts;
                            ev = Event::Split(r, k, r2, j);
                        }
                    }
                }
            }
        }
        if let Some((tw, _)) = &reweight {
            if *tw <= best {
                best = *tw;
                ev = Event::Reweight;
            }
        }
        if let Some(ts) = o.stop {
            if ts <= best {
                best = ts;
                ev = Event::Stop;
            }
        }
        if !best.is_finite() {
            // nothing more happens: parallel edges that never meet (should not occur for closed rings)
            for r in 0..st.rings.len() {
                st.close_ring(r, t);
            }
            st.out.t_max = t;
            return Ok(st.out);
        }
        t = best.max(t);
        match ev {
            Event::Stop => {
                for r in 0..st.rings.len() {
                    st.close_ring(r, t);
                }
                st.out.top = st.rings.iter().map(|ring| ring.iter().map(|n| n.at(t)).collect()).collect();
                st.out.t_max = t;
                return Ok(st.out);
            }
            Event::Reweight => {
                let (_, w) = reweight.take().unwrap();
                for (i, e) in st.edges.iter_mut().enumerate() {
                    if let Some(&x) = w.get(i) {
                        e.w = x;
                    }
                }
                for r in 0..st.rings.len() {
                    st.close_ring(r, t);
                    let n = st.rings[r].len();
                    let olds: Vec<Node> = st.rings[r].clone();
                    for k in 0..n {
                        let inn = olds[(k + n - 1) % n].out;
                        st.rings[r][k] = st.node(olds[k].at(t), t, inn, olds[k].out);
                    }
                }
            }
            Event::Edge(r, k) => {
                let n = st.rings[r].len();
                let (kp, k1) = ((k + n - 1) % n, (k + 1) % n);
                let (a, b) = (st.rings[r][k], st.rings[r][k1]);
                let pa = a.at(t);
                let pb = b.at(t);
                let m = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
                st.rings[r][k].end = Some(m);
                st.rings[r][k1].end = Some(m);
                st.close(r, kp, t);
                st.close(r, k, t);
                st.close(r, k1, t);
                let inn = st.rings[r][kp].out;
                let node = st.node(m, t, inn, b.out);
                st.rings[r][k] = node;
                st.rings[r].remove(k1);
            }
            Event::Split(r, k, r2, j) => {
                let n = st.rings[r].len();
                let kp = (k + n - 1) % n;
                let v = st.rings[r][k];
                // the hit point, on the edge's line exactly
                let (pa, pb) = (st.rings[r2][j].at(t), st.rings[r2][(j + 1) % st.rings[r2].len()].at(t));
                let ab = sub(pb, pa);
                let f = (dot(sub(v.at(t), pa), ab) / dot(ab, ab).max(1e-18)).clamp(0.0, 1.0);
                let h = [pa[0] + ab[0] * f, pa[1] + ab[1] * f];
                st.rings[r][k].end = Some(h);
                st.close(r, kp, t);
                st.close(r, k, t);
                st.close(r2, j, t);
                let e = st.rings[r2][j].out;
                let v1 = st.node(h, t, st.rings[r][kp].out, e);
                let v2 = st.node(h, t, e, v.out);
                if r == r2 {
                    let ring = st.rings[r].clone();
                    let mut a = vec![v1];
                    let mut i = (j + 1) % n;
                    while i != k {
                        a.push(ring[i]);
                        i = (i + 1) % n;
                    }
                    let mut b = vec![v2];
                    let mut i = (k + 1) % n;
                    while i != (j + 1) % n {
                        b.push(ring[i]);
                        i = (i + 1) % n;
                    }
                    st.rings[r] = a;
                    st.rings.push(b);
                } else {
                    let (ra, rb) = (st.rings[r].clone(), st.rings[r2].clone());
                    let (n2, n1) = (rb.len(), ra.len());
                    let mut merged = vec![v1];
                    for s in 1..=n2 {
                        merged.push(rb[(j + s) % n2]);
                    }
                    merged.push(v2);
                    for s in 1..n1 {
                        merged.push(ra[(k + s) % n1]);
                    }
                    let (lo, hi) = (r.min(r2), r.max(r2));
                    st.rings.remove(hi);
                    st.rings[lo] = merged;
                }
            }
        }
    }
    Err(SkeletonError::NoProgress)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: f64, h: f64) -> Vec<P2> {
        vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
    }
    fn plan_area(s: &Sweep) -> f64 {
        s.quads.iter().map(|q| (cross(sub(q.b0, q.a0), sub(q.b1, q.a0)) + cross(sub(q.b1, q.a0), sub(q.a1, q.a0))) / 2.0).sum()
    }

    #[test]
    fn hip_rectangle() {
        let s = sweep(&[rect(10.0, 6.0)], &[1.0; 4], &SweepOptions::default()).unwrap();
        assert!((s.t_max - 3.0).abs() < 1e-6, "{}", s.t_max);
        assert!((plan_area(&s) - 60.0).abs() < 1e-6, "{}", plan_area(&s));
    }

    #[test]
    fn gable_rectangle_keeps_ends_vertical() {
        let s = sweep(&[rect(10.0, 6.0)], &[1.0, 0.0, 1.0, 0.0], &SweepOptions::default()).unwrap();
        assert!((s.t_max - 3.0).abs() < 1e-6);
        assert!((plan_area(&s) - 60.0).abs() < 1e-6);
        // the gable ends sweep no plan area
        let ends: f64 = s.quads.iter().filter(|q| q.origin % 2 == 1).map(|q| (cross(sub(q.b0, q.a0), sub(q.b1, q.a0)) + cross(sub(q.b1, q.a0), sub(q.a1, q.a0))).abs()).sum();
        assert!(ends < 1e-6);
    }

    #[test]
    fn l_shape_and_u_shape() {
        let l = vec![[0.0, 0.0], [12.0, 0.0], [12.0, 6.0], [6.0, 6.0], [6.0, 14.0], [0.0, 14.0]];
        let s = sweep(&[l], &[1.0; 6], &SweepOptions::default()).unwrap();
        assert!((plan_area(&s) - (72.0 + 48.0)).abs() < 1e-6, "{}", plan_area(&s));
        assert!((s.t_max - 3.0).abs() < 1e-6);
        let u = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 12.0], [14.0, 12.0], [14.0, 5.0], [6.0, 5.0], [6.0, 12.0], [0.0, 12.0]];
        let s = sweep(&[u], &[1.0; 8], &SweepOptions::default()).unwrap();
        assert!((plan_area(&s) - (240.0 - 56.0)).abs() < 1e-6, "{}", plan_area(&s));
    }

    #[test]
    fn courtyard_hole() {
        let outer = rect(20.0, 20.0);
        let hole = vec![[6.0, 6.0], [6.0, 14.0], [14.0, 14.0], [14.0, 6.0]];
        let s = sweep(&[outer, hole], &[1.0; 8], &SweepOptions::default()).unwrap();
        assert!((plan_area(&s) - 336.0).abs() < 1e-6, "{}", plan_area(&s));
        assert!((s.t_max - 3.0).abs() < 1e-6);
    }

    #[test]
    fn stop_leaves_a_flat_top() {
        let s = sweep(&[rect(10.0, 6.0)], &[1.0; 4], &SweepOptions { stop: Some(1.0), ..Default::default() }).unwrap();
        assert_eq!(s.top.len(), 1);
        let a: f64 = {
            let r = &s.top[0];
            (0..r.len()).map(|k| cross(r[k], r[(k + 1) % r.len()])).sum::<f64>() / 2.0
        };
        assert!((a - 8.0 * 4.0).abs() < 1e-6);
        assert!((plan_area(&s) + a - 60.0).abs() < 1e-6);
    }

    #[test]
    fn irregular_polygons_cover_their_area() {
        // a slanted wall, a T and a random-ish rectilinear shape
        let shapes: Vec<Vec<P2>> = vec![
            vec![[0.0, 0.0], [10.0, 0.0], [13.0, 7.0], [0.0, 7.0]],
            vec![[0.0, 0.0], [18.0, 0.0], [18.0, 6.0], [12.0, 6.0], [12.0, 15.0], [6.0, 15.0], [6.0, 6.0], [0.0, 6.0]],
            vec![[0.0, 0.0], [9.0, 0.0], [9.0, 3.0], [11.0, 3.0], [11.0, 10.0], [4.0, 10.0], [4.0, 7.0], [0.0, 7.0]],
        ];
        for sh in shapes {
            let area = (0..sh.len()).map(|k| cross(sh[k], sh[(k + 1) % sh.len()])).sum::<f64>() / 2.0;
            let s = sweep(&[sh.clone()], &vec![1.0; sh.len()], &SweepOptions::default()).unwrap();
            assert!((plan_area(&s) - area).abs() < 1e-5, "{sh:?}: {} vs {area}", plan_area(&s));
        }
    }
}
