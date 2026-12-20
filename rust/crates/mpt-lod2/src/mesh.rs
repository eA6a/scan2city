//! GPU-ready interleaved output: one 20-byte vertex (position f32×3, normal snorm8×3, surface u8,
//! feature index u32) and u32 indices. The same bytes go to WebGL, Vulkan, GL ES and Metal.

pub const WALL: u8 = 0;
pub const ROOF: u8 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// normal (snorm8 x, y, z) and surface (0 wall, 1 roof) in the 4th byte
    pub nrm: [i8; 4],
    pub feature: u32,
}

impl Vertex {
    pub fn surface(&self) -> u8 {
        self.nrm[3] as u8
    }
}

pub const VERTEX_BYTES: usize = std::mem::size_of::<Vertex>();

#[derive(Debug, Default, Clone)]
pub struct Mesh {
    pub verts: Vec<Vertex>,
    pub idx: Vec<u32>,
}

pub type P3 = [f64; 3];

/// Weld tolerances (m). Where the wavefront degenerates (two parallel walls meeting along a whole
/// wing), separate wavefront vertices trace the same ridge to within a few millimetres; faces are
/// joined across that, and the zero-width faces between them are dropped. Sliver ≤ T-junction.
const WELD_T: f64 = 0.006;
const WELD_SLIVER: f64 = 0.0025;

fn sub3(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross3(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Newell normal (area-weighted, unnormalised ×2) of a planar polygon.
pub fn newell(p: &[P3]) -> P3 {
    let mut n = [0.0; 3];
    for k in 0..p.len() {
        let (a, b) = (p[k], p[(k + 1) % p.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

fn snorm(n: P3) -> [i8; 3] {
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
    n.map(|c| ((c / l) * 127.0).round().clamp(-127.0, 127.0) as i8)
}

impl Mesh {
    pub fn mark(&self) -> (usize, usize) {
        (self.verts.len(), self.idx.len())
    }
    pub fn rollback(&mut self, m: (usize, usize)) {
        self.verts.truncate(m.0);
        self.idx.truncate(m.1);
    }
    pub fn clear(&mut self) {
        self.verts.clear();
        self.idx.clear();
    }

    /// A planar polygon (collinear points allowed), ear-clipped, flat-shaded.
    pub fn polygon(&mut self, p: &[P3], surface: u8, feature: u32) {
        let n = newell(p);
        let area2 = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if p.len() < 3 || area2 < 1e-9 {
            return;
        }
        let s = snorm(n);
        let base = self.verts.len() as u32;
        for q in p {
            self.verts.push(Vertex { pos: [q[0] as f32, q[1] as f32, q[2] as f32], nrm: [s[0], s[1], s[2], surface as i8], feature });
        }
        self.idx.extend(ear_clip(p, n).into_iter().map(|i| base + i));
    }

    pub fn quad(&mut self, q: [P3; 4], surface: u8, feature: u32) {
        self.polygon(&q, surface, feature);
    }

    /// Triangles of one flat (or planar-sloped) cap sharing vertices; `up` orients them to +z.
    pub fn cap(&mut self, pts: &[P3], tris: &[usize], surface: u8, feature: u32) {
        let n = newell(pts);
        let s = snorm(if n[2] < 0.0 { [-n[0], -n[1], -n[2]] } else { n });
        let base = self.verts.len() as u32;
        for q in pts {
            self.verts.push(Vertex { pos: [q[0] as f32, q[1] as f32, q[2] as f32], nrm: [s[0], s[1], s[2], surface as i8], feature });
        }
        for t in tris.chunks_exact(3) {
            let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
            let cz = cross3(sub3(b, a), sub3(c, a))[2];
            if cz.abs() < 1e-12 {
                continue;
            }
            if cz > 0.0 {
                self.idx.extend_from_slice(&[base + t[0] as u32, base + t[1] as u32, base + t[2] as u32]);
            } else {
                self.idx.extend_from_slice(&[base + t[0] as u32, base + t[2] as u32, base + t[1] as u32]);
            }
        }
    }

    pub fn tri(&mut self, t: [P3; 3], surface: u8, feature: u32, _up: bool) {
        self.polygon(&t, surface, feature);
    }

    pub fn triangles(&self) -> usize {
        self.idx.len() / 3
    }

    /// Area of the triangles of one surface projected on the ground (upward-facing counts +).
    pub fn plan_area(&self, surface: u8) -> f64 {
        let mut s = 0.0;
        for t in self.idx.chunks_exact(3) {
            let v = [t[0], t[1], t[2]].map(|i| self.verts[i as usize]);
            if v[0].surface() != surface {
                continue;
            }
            let p = v.map(|v| [v.pos[0] as f64, v.pos[1] as f64]);
            s += ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1])) / 2.0;
        }
        s
    }

    /// Watertight except for the open bottom: every directed edge (positions welded at 1 mm) is
    /// matched by its reverse, ignoring edges that lie on the lowest level.
    pub fn closed(&self) -> bool {
        self.open_edges().is_empty()
    }

    /// The unmatched directed edges (see `closed`).
    pub fn open_edges(&self) -> Vec<(P3, P3)> {
        self.open_edges_since((0, 0))
    }

    /// `closed` for what was added after `mark` (one building inside a shared batch mesh).
    pub fn closed_since(&self, m: (usize, usize)) -> bool {
        self.open_edges_since(m).is_empty()
    }

    /// Close what was added after `mark` when its only holes are level loops (a hairline strip the
    /// skeleton left at the ridge): each loop gets a flat polygon. False (and nothing added) otherwise.
    pub fn seal_level_gaps(&mut self, m: (usize, usize), surface: u8, feature: u32) -> bool {
        let open = self.open_edges_since(m);
        if open.is_empty() {
            return true;
        }
        let z0 = open[0].0[2];
        if open.iter().any(|(a, b)| (a[2] - z0).abs() > 2e-3 || (b[2] - z0).abs() > 2e-3) || open.len() > 64 {
            return false;
        }
        let key = |p: &P3| [(p[0] * 1000.0).round() as i64, (p[1] * 1000.0).round() as i64];
        let mut next: std::collections::HashMap<[i64; 2], P3> = open.iter().map(|(a, b)| (key(a), *b)).collect();
        if next.len() != open.len() {
            return false;
        }
        let mark = self.mark();
        while let Some((&k0, _)) = next.iter().next() {
            let mut ring = Vec::new();
            let mut k = k0;
            while let Some(b) = next.remove(&k) {
                ring.push(b);
                k = key(&b);
            }
            if k != k0 || ring.len() < 3 {
                self.rollback(mark);
                return false;
            }
            ring.reverse();
            self.polygon(&ring, surface, feature);
        }
        self.closed_since(m)
    }

    /// Mend T-junctions the weld missed (a vertex up to 1.5 cm off a neighbour's long edge): the
    /// triangle owning the unmatched long edge a→c is split at each open vertex b lying on it.
    /// Only touches what was added after `mark`; true when that part is closed afterwards.
    pub fn mend_t_junctions(&mut self, m: (usize, usize)) -> bool {
        const TOL: f64 = 0.015;
        let key = |p: [f32; 3]| p.map(|c| (c as f64 * 1000.0).round() as i64);
        for _ in 0..8 {
            let open = self.open_edges_since(m);
            if open.is_empty() {
                return true;
            }
            let pts: Vec<P3> = open.iter().flat_map(|(a, b)| [*a, *b]).collect();
            let mut changed = false;
            'edge: for (a, c) in &open {
                let ac = sub3(*c, *a);
                let l2 = ac[0] * ac[0] + ac[1] * ac[1] + ac[2] * ac[2];
                if l2 < 1e-8 {
                    continue;
                }
                for b in &pts {
                    let ab = sub3(*b, *a);
                    let t = (ab[0] * ac[0] + ab[1] * ac[1] + ab[2] * ac[2]) / l2;
                    if t <= 0.01 || t >= 0.99 {
                        continue;
                    }
                    let x = cross3(ab, ac);
                    if (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() / l2.sqrt() > TOL {
                        continue;
                    }
                    let (ka, kc) = (a.map(|v| (v * 1000.0).round() as i64), c.map(|v| (v * 1000.0).round() as i64));
                    for ti in (m.1..self.idx.len()).step_by(3) {
                        for r in 0..3 {
                            let (i0, i1, i2) = (self.idx[ti + r], self.idx[ti + (r + 1) % 3], self.idx[ti + (r + 2) % 3]);
                            if key(self.verts[i0 as usize].pos) == ka && key(self.verts[i1 as usize].pos) == kc {
                                let mut v = self.verts[i0 as usize];
                                v.pos = b.map(|c| c as f32);
                                let ib = self.verts.len() as u32;
                                self.verts.push(v);
                                self.idx[ti] = i0;
                                self.idx[ti + 1] = ib;
                                self.idx[ti + 2] = i2;
                                self.idx.extend([ib, i1, i2]);
                                changed = true;
                                break 'edge;
                            }
                        }
                    }
                }
            }
            if !changed {
                return false;
            }
        }
        self.closed_since(m)
    }

    fn open_edges_since(&self, m: (usize, usize)) -> Vec<(P3, P3)> {
        use std::collections::HashMap;
        let zmin = self.verts[m.0..].iter().map(|v| v.pos[2]).fold(f32::MAX, f32::min);
        let key = |v: &Vertex| v.pos.map(|c| (c as f64 * 1000.0).round() as i64);
        let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
        for t in self.idx[m.1..].chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (va, vb) = (&self.verts[a as usize], &self.verts[b as usize]);
                if (va.pos[2] - zmin).abs() < 1e-4 && (vb.pos[2] - zmin).abs() < 1e-4 {
                    continue;
                }
                let (ka, kb) = (key(va), key(vb));
                *edges.entry((ka, kb)).or_default() += 1;
                *edges.entry((kb, ka)).or_default() -= 1;
            }
        }
        edges.iter().filter(|e| *e.1 > 0).map(|e| (e.0 .0.map(|c| c as f64 / 1000.0), e.0 .1.map(|c| c as f64 / 1000.0))).collect()
    }

    /// The vertex bytes as uploaded to a GPU buffer.
    pub fn vertex_bytes(&self) -> &[u8] {
        // SAFETY: Vertex is repr(C), 20 bytes, no padding, plain data
        unsafe { std::slice::from_raw_parts(self.verts.as_ptr() as *const u8, self.verts.len() * VERTEX_BYTES) }
    }
}

/// Ear clipping of a planar polygon in its own plane, keeping every boundary vertex (collinear
/// T-junction points included) as a triangle corner, so neighbouring faces share edges exactly.
fn ear_clip(p: &[P3], n: P3) -> Vec<u32> {
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    let w = [n[0] / l, n[1] / l, n[2] / l];
    let t = if w[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = cross3(t, w);
    let ul = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
    let u = [u[0] / ul, u[1] / ul, u[2] / ul];
    let v = cross3(w, u);
    let q: Vec<[f64; 2]> = p.iter().map(|a| [a[0] * u[0] + a[1] * u[1] + a[2] * u[2], a[0] * v[0] + a[1] * v[1] + a[2] * v[2]]).collect();
    let cr = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut rem: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::with_capacity(3 * p.len());
    while rem.len() > 3 {
        let m = rem.len();
        let mut best: Option<(usize, f64)> = None;
        for k in 0..m {
            let (a, b, c) = (q[rem[(k + m - 1) % m]], q[rem[k]], q[rem[(k + 1) % m]]);
            let area = cr(a, b, c);
            if area <= 1e-12 {
                continue;
            }
            // no other vertex inside or on the ear (a point on the diagonal would be a T-junction)
            let inside = (0..m).filter(|&j| j != k && j != (k + m - 1) % m && j != (k + 1) % m).any(|j| {
                let x = q[rem[j]];
                cr(a, b, x) >= -1e-12 && cr(b, c, x) >= -1e-12 && cr(c, a, x) >= -1e-12
            });
            if inside {
                continue;
            }
            // prefer fat ears: smallest angle as large as possible (area over longest side²)
            let l2 = |x: [f64; 2], y: [f64; 2]| (x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2);
            let score = area / l2(a, b).max(l2(b, c)).max(l2(c, a));
            if best.is_none_or(|b| score > b.1) {
                best = Some((k, score));
            }
        }
        let Some((k, _)) = best else {
            // numerically stuck: the rest is (nearly) degenerate, fan it
            for j in 1..rem.len() - 1 {
                if cr(q[rem[0]], q[rem[j]], q[rem[j + 1]]) > 0.0 {
                    out.extend_from_slice(&[rem[0] as u32, rem[j] as u32, rem[j + 1] as u32]);
                }
            }
            return out;
        };
        let m = rem.len();
        out.extend_from_slice(&[rem[(k + m - 1) % m] as u32, rem[k] as u32, rem[(k + 1) % m] as u32]);
        rem.remove(k);
    }
    if rem.len() == 3 && cr(q[rem[0]], q[rem[1]], q[rem[2]]) > 0.0 {
        out.extend_from_slice(&[rem[0] as u32, rem[1] as u32, rem[2] as u32]);
    }
    out
}

/// Insert into each planar polygon the vertices of the others that lie on its edges, so faces that
/// meet along a hip or ridge share vertices (no T-junction cracks), then emit them.
pub fn emit_welded(pieces: &[(Vec<P3>, u8)], feature: u32, out: &mut Mesh) {
    // snap points within 5 mm together: an edge event merges two wavefront vertices that met only
    // to within floating-point error, and the faces on either side must still share the corner
    const SNAP: f64 = 0.01;
    let mut grid: std::collections::HashMap<[i64; 3], Vec<P3>> = std::collections::HashMap::new();
    let cell = |p: P3| p.map(|c| (c / (2.0 * SNAP)).floor() as i64);
    let mut snap = |p: P3| -> P3 {
        let c = cell(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(v) = grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) {
                        for q in v {
                            let d = sub3(p, *q);
                            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= SNAP * SNAP {
                                return *q;
                            }
                        }
                    }
                }
            }
        }
        grid.entry(c).or_default().push(p);
        p
    };
    let pieces: Vec<(Vec<P3>, u8)> = pieces.iter().map(|(p, s)| (p.iter().map(|&q| snap(q)).collect(), *s)).collect();
    let all: Vec<P3> = pieces.iter().flat_map(|(p, _)| p.iter().copied()).collect();
    let start = out.mark();
    for (poly, surf) in &pieces {
        let n = poly.len();
        // a zero-width face (a fold along a ridge): its neighbours meet directly
        let nw = newell(poly);
        let area2 = (nw[0] * nw[0] + nw[1] * nw[1] + nw[2] * nw[2]).sqrt();
        let mut extent: f64 = 0.0;
        for i in 0..n {
            for j in i + 1..n {
                let d = sub3(poly[i], poly[j]);
                extent = extent.max(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
            }
        }
        if area2 <= 2.0 * WELD_SLIVER * extent.sqrt().max(1e-9) {
            continue;
        }
        let mut ring: Vec<P3> = Vec::with_capacity(n + 4);
        for k in 0..n {
            let (a, b) = (poly[k], poly[(k + 1) % n]);
            ring.push(a);
            let ab = sub3(b, a);
            let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
            if l2 < 1e-12 {
                continue;
            }
            let (lo, hi) = ([a[0].min(b[0]) - WELD_T, a[1].min(b[1]) - WELD_T, a[2].min(b[2]) - WELD_T], [a[0].max(b[0]) + WELD_T, a[1].max(b[1]) + WELD_T, a[2].max(b[2]) + WELD_T]);
            let mut on: Vec<(f64, P3)> = Vec::new();
            for &p in &all {
                if p[0] < lo[0] || p[1] < lo[1] || p[2] < lo[2] || p[0] > hi[0] || p[1] > hi[1] || p[2] > hi[2] {
                    continue;
                }
                let ap = sub3(p, a);
                let s = (ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / l2;
                if s * s * l2 <= 1e-6 || (1.0 - s) * (1.0 - s) * l2 <= 1e-6 || s <= 0.0 || s >= 1.0 {
                    continue;
                }
                let c = cross3(ap, ab);
                if (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]) / l2 < WELD_T * WELD_T && !on.iter().any(|q| (q.0 - s).abs() < 1e-7) {
                    on.push((s, p));
                }
            }
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            ring.extend(on.into_iter().map(|q| q.1));
        }
        // drop duplicates (collapsed trapezoid corners)
        let mut r: Vec<P3> = Vec::with_capacity(ring.len());
        for p in ring {
            if r.last().is_none_or(|q: &P3| {
                let d = sub3(p, *q);
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > 1e-12
            }) {
                r.push(p);
            }
        }
        while r.len() > 1 && {
            let d = sub3(r[0], *r.last().unwrap());
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= 1e-12
        } {
            r.pop();
        }
        // fan from a corner that is not on a straight run, so no fan triangle is a sliver hole
        if r.len() >= 3 {
            let m = r.len();
            let start = (0..m)
                .max_by(|&i, &j| {
                    let ci = cross3(sub3(r[i], r[(i + m - 1) % m]), sub3(r[(i + 1) % m], r[i]));
                    let cj = cross3(sub3(r[j], r[(j + m - 1) % m]), sub3(r[(j + 1) % m], r[j]));
                    (ci[0] * ci[0] + ci[1] * ci[1] + ci[2] * ci[2]).total_cmp(&(cj[0] * cj[0] + cj[1] * cj[1] + cj[2] * cj[2]))
                })
                .unwrap();
            r.rotate_left(start);
            out.polygon(&r, *surf, feature);
        }
    }
    drop_isolated(out, start);
    fill_cracks(out, start);
}

/// Widest crack (m) closed by `fill_cracks`: far below anything visible, far above float error.
const CRACK: f64 = 0.02;

/// Close the thin holes left where two faces meet along a degenerate ridge just outside the weld
/// tolerance: chain the unmatched edges (from `start` on) into loops and triangulate each loop
/// that is a crack (area / half-perimeter ≤ `CRACK`). The open bottom and real gaps are wide and stay.
fn fill_cracks(out: &mut Mesh, start: (usize, usize)) {
    use std::collections::HashMap;
    let key = |v: &Vertex| v.pos.map(|c| (c as f64 * 1000.0).round() as i64);
    let mut count: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    let mut at: HashMap<[i64; 3], (u32, u8)> = HashMap::new();
    for t in out.idx[start.1..].chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (va, vb) = (out.verts[a as usize], out.verts[b as usize]);
            let (ka, kb) = (key(&va), key(&vb));
            at.entry(ka).or_insert((a, va.surface()));
            *count.entry((ka, kb)).or_default() += 1;
            *count.entry((kb, ka)).or_default() -= 1;
        }
    }
    // open edge a→b (a face has it, none has b→a): the filler needs b→a
    let mut next: HashMap<[i64; 3], Vec<[i64; 3]>> = HashMap::new();
    for (&(a, b), &c) in &count {
        if c > 0 {
            next.entry(a).or_default().push(b);
        }
    }
    let starts: Vec<[i64; 3]> = next.keys().copied().collect();
    for s0 in starts {
        loop {
            let Some(first) = next.get_mut(&s0).and_then(|v| v.pop()) else { break };
            let mut ring = vec![s0];
            let mut cur = first;
            while cur != s0 && ring.len() < 64 {
                ring.push(cur);
                let Some(n) = next.get_mut(&cur).and_then(|v| v.pop()) else { break };
                cur = n;
            }
            if cur != s0 || ring.len() < 3 {
                continue;
            }
            let p: Vec<P3> = ring.iter().map(|k| out.verts[at[k].0 as usize].pos.map(|c| c as f64)).collect();
            let per: f64 = (0..p.len()).map(|k| {
                let d = sub3(p[(k + 1) % p.len()], p[k]);
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            }).sum();
            let nw = newell(&p);
            let area = (nw[0] * nw[0] + nw[1] * nw[1] + nw[2] * nw[2]).sqrt() / 2.0;
            if area > CRACK * per / 2.0 {
                continue;
            }
            // reversed loop, so the filler's edges run opposite to the open ones
            let rev: Vec<u32> = ring.iter().rev().map(|k| at[k].0).collect();
            let q: Vec<P3> = rev.iter().map(|&i| out.verts[i as usize].pos.map(|c| c as f64)).collect();
            let n = newell(&q);
            let tris = if (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() > 1e-12 { ear_clip(&q, n) } else { Vec::new() };
            if tris.len() / 3 == q.len() - 2 {
                out.idx.extend(tris.into_iter().map(|i| rev[i as usize]));
            } else {
                for j in 1..rev.len() - 1 {
                    out.idx.extend_from_slice(&[rev[0], rev[j], rev[j + 1]]);
                }
            }
        }
    }
}

/// Drop triangles (from `start` on) none of whose edges is shared with another triangle: the
/// zero-width faces of a degenerate wavefront, slightly fattened by rounding.
fn drop_isolated(out: &mut Mesh, start: (usize, usize)) {
    use std::collections::HashMap;
    let key = |v: &Vertex| v.pos.map(|c| (c as f64 * 1000.0).round() as i64);
    let tris: Vec<[u32; 3]> = out.idx[start.1..].chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
    let mut edges: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::new();
    for t in &tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((key(&out.verts[a as usize]), key(&out.verts[b as usize]))).or_default() += 1;
        }
    }
    let shared = |a: u32, b: u32| edges.contains_key(&(key(&out.verts[b as usize]), key(&out.verts[a as usize])));
    let keep: Vec<u32> = tris.iter().filter(|t| shared(t[0], t[1]) || shared(t[1], t[2]) || shared(t[2], t[0])).flatten().copied().collect();
    out.idx.truncate(start.1);
    out.idx.extend(keep);
}
