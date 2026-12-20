//! Roof shapes for the closed buildings of `city.rs`, from a city's roof model (CityGML LOD2).
//!
//! A city's outlines and its roof model are two data sets, so their edges agree only roughly.
//! Each part of a building is divided along the edges of the roof faces above it, after those
//! within a hand's breadth of its outline were laid onto it, and every piece takes the plane of
//! the face over it. Where the model has no roof, the city's one height stays.

use crate::city::{dot, edges, fill, length, on_edge, ring_area, sub, Part, Vertices, V2, WELD};
use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

/// Roof edges closer than this to the outline lie on it, metres.
const SNAP: f64 = 0.15;
/// Pieces narrower than this are what is left between two data sets: their neighbour takes them, metres.
const NARROW: f64 = 0.2;
/// Planes that differ by less are one, metres.
const SAME: f64 = 0.03;

type Edge = (usize, usize);

/// Height over the plan: `a + b x + c z`.
#[derive(Clone, Copy, Debug)]
pub struct Plane(pub [f64; 3]);

impl Plane {
    pub fn at(&self, p: V2) -> f64 {
        self.0[0] + self.0[1] * p[0] + self.0[2] * p[1]
    }
}

struct Face {
    rings: Vec<Vec<V2>>,
    plane: Plane,
    lo: V2,
    hi: V2,
}

#[derive(Default)]
pub struct Roofs {
    faces: Vec<Face>,
}

fn inside(rings: &[Vec<V2>], p: V2) -> bool {
    let mut odd = false;
    for r in rings {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                odd = !odd;
            }
        }
    }
    odd
}

fn bounds<'a>(p: impl Iterator<Item = &'a V2>) -> (V2, V2) {
    p.fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]))
}

impl Roofs {
    /// Reads CityGML files in the scan's grid.
    pub fn read(paths: &[PathBuf], origin: [f64; 3], epsg: Option<u32>) -> Result<Roofs> {
        let mut out = Roofs::default();
        for path in paths {
            let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
            let (code, shells) = engineering_interop::import::citygml::building_shells(&String::from_utf8_lossy(&bytes)).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
            if let (Some(a), Some(b)) = (code, epsg) {
                if a != b {
                    bail!("{}: in EPSG:{a}, the scan is in EPSG:{b}", path.display());
                }
            }
            for s in &shells {
                let local = |q: &[f64; 3]| [q[0] - origin[0], q[2] - origin[2], origin[1] - q[1]];
                let low = s.polygons.iter().flatten().flatten().map(|q| q[2]).fold(f64::MAX, f64::min) - origin[2];
                for p in &s.polygons {
                    out.add(p.iter().map(|r| r.iter().map(local).collect()).collect(), low);
                }
            }
        }
        if out.faces.is_empty() {
            bail!("the roof model has no roofs");
        }
        Ok(out)
    }

    /// Adds a polygon (x, height, z) when it is a roof: looks up, and is not the floor.
    fn add(&mut self, rings: Vec<Vec<[f64; 3]>>, low: f64) {
        let r = &rings[0];
        let (mut n, mut mid) = ([0.0; 3], [0.0; 3]);
        for i in 0..r.len() {
            let c = crate::mesh::cross(crate::mesh::sub(r[i], r[0]), crate::mesh::sub(r[(i + 1) % r.len()], r[0]));
            for k in 0..3 {
                n[k] += c[k];
                mid[k] += r[i][k] / r.len() as f64;
            }
        }
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        // steeper than 84 degrees is a wall
        if l < 1e-6 || n[1] / l < 0.1 || r.iter().all(|q| q[1] < low + 0.3) {
            return;
        }
        let (b, c) = (-n[0] / n[1], -n[2] / n[1]);
        let rings: Vec<Vec<V2>> = rings.iter().map(|r| r.iter().map(|q| [q[0], q[2]]).collect()).collect();
        let (lo, hi) = bounds(rings[0].iter());
        self.faces.push(Face { rings, plane: Plane([mid[1] - b * mid[0] - c * mid[2], b, c]), lo, hi });
    }

    #[cfg(test)]
    pub fn of(faces: &[&[[f64; 3]]]) -> Roofs {
        let mut out = Roofs::default();
        faces.iter().for_each(|f| out.add(vec![f.to_vec()], -100.0));
        out
    }

    /// The highest of some faces over a point.
    fn over(&self, near: &[usize], p: V2) -> Option<usize> {
        near.iter().copied().filter(|&i| inside(&self.faces[i].rings, p)).max_by(|&a, &b| self.faces[a].plane.at(p).total_cmp(&self.faces[b].plane.at(p)))
    }

    /// A part divided along the roof faces over it; None: nothing there, or not possible.
    /// `shift`: how far each vertex moves to the scan; new ones on the outline move with it.
    pub(crate) fn divide(&self, v: &mut Vertices, shift: &mut Vec<V2>, part: &Part) -> Option<Vec<Part>> {
        let (lo, hi) = bounds(part.rings[0].iter().map(|i| &v.p[*i]));
        let near: Vec<usize> = (0..self.faces.len()).filter(|&i| (0..2).all(|k| self.faces[i].lo[k] < hi[k] + SNAP && self.faces[i].hi[k] > lo[k] - SNAP)).collect();
        if near.is_empty() {
            return None;
        }
        let ring: Vec<Edge> = part.rings.iter().flat_map(|r| edges(r)).collect();
        let shape: Vec<Vec<V2>> = part.rings.iter().map(|r| r.iter().map(|i| v.p[*i]).collect()).collect();
        // from, to, whether it is the outline (its inside is on the right in x, z)
        let mut segs: Vec<(usize, usize, bool)> = ring.iter().map(|e| (e.0, e.1, true)).collect();
        for &i in &near {
            for r in &self.faces[i].rings {
                let ids: Vec<usize> = r.iter().map(|q| place(v, shift, &ring, *q)).collect();
                for (a, b) in edges(&ids) {
                    let (l, h) = bounds([v.p[a], v.p[b]].iter());
                    if a != b && (0..2).all(|k| l[k] < hi[k] && h[k] > lo[k]) {
                        segs.push((a, b, false));
                    }
                }
            }
        }
        let segs = arrange(v, shift, segs)?;
        let outline: BTreeSet<Edge> = segs.iter().filter(|s| s.2).map(|s| (s.0, s.1)).collect();
        let mut inner: BTreeSet<Edge> = segs
            .iter()
            .filter(|s| !s.2 && inside(&shape, [(v.p[s.0][0] + v.p[s.1][0]) / 2.0, (v.p[s.0][1] + v.p[s.1][1]) / 2.0]))
            .map(|s| (s.0.min(s.1), s.0.max(s.1)))
            .filter(|(a, b)| !outline.contains(&(*a, *b)) && !outline.contains(&(*b, *a)))
            .collect();
        let p = &v.p;

        // edges that divide nothing go until none is left
        let pieces = loop {
            loop {
                let mut degree: HashMap<usize, u32> = HashMap::new();
                for (a, b) in outline.iter().chain(&inner) {
                    *degree.entry(*a).or_default() += 1;
                    *degree.entry(*b).or_default() += 1;
                }
                let n = inner.len();
                inner.retain(|(a, b)| degree[a] > 1 && degree[b] > 1);
                if inner.len() == n {
                    break;
                }
            }
            let t = trace(p, &outline, &inner)?;
            let n = inner.len();
            inner.retain(|(a, b)| t.of[&(*a, *b)] != t.of[&(*b, *a)]);
            if inner.len() == n {
                break t;
            }
        };
        // the roof face over most of each piece
        let mut plane: Vec<Option<Plane>> = vec![];
        for rings in &pieces.rings {
            let mut votes: BTreeMap<Option<usize>, f64> = BTreeMap::new();
            for t in fill(p, rings)? {
                let c = [0, 1].map(|k| t.iter().map(|i| p[*i][k]).sum::<f64>() / 3.0);
                *votes.entry(self.over(&near, c)).or_default() += ring_area(p, &t).abs();
            }
            plane.push(votes.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0.map(|i| self.faces[i].plane));
        }
        // what lies lower than the part itself starts is something else
        let start = part.under.unwrap_or(part.ground) + 0.5;
        for (q, rings) in plane.iter_mut().zip(&pieces.rings) {
            if q.is_some_and(|q| rings[0].iter().any(|i| q.at(p[*i]) < start)) {
                *q = None;
            }
        }
        // the longest neighbour takes a strip
        let width = |r: &Vec<Vec<usize>>| 2.0 * r.iter().map(|r| ring_area(p, r)).sum::<f64>().abs() / edges(&r[0]).map(|(a, b)| length(p[a], p[b])).sum::<f64>();
        let narrow: Vec<bool> = pieces.rings.iter().map(|r| width(r) < NARROW).collect();
        let mut beside: BTreeMap<Edge, f64> = BTreeMap::new();
        for &(a, b) in &inner {
            let (i, j) = (pieces.of[&(a, b)], pieces.of[&(b, a)]);
            *beside.entry((i, j)).or_default() += length(p[a], p[b]);
            *beside.entry((j, i)).or_default() += length(p[a], p[b]);
        }
        let known = plane.clone();
        for i in (0..plane.len()).filter(|i| narrow[*i]) {
            if let Some((&(_, j), _)) = beside.iter().filter(|((a, b), _)| *a == i && !narrow[*b]).max_by(|a, b| a.1.total_cmp(b.1)) {
                plane[i] = known[j];
            }
        }
        if plane.iter().all(Option::is_none) {
            return None;
        }
        let same = |a: usize, b: usize, i: usize, j: usize| match (plane[i], plane[j]) {
            (None, None) => true,
            (Some(q), Some(r)) => [a, b].iter().all(|v| (q.at(p[*v]) - r.at(p[*v])).abs() < SAME) && (q.0[1] - r.0[1]).hypot(q.0[2] - r.0[2]) < 0.02,
            _ => false,
        };
        inner.retain(|&(a, b)| !same(a, b, pieces.of[&(a, b)], pieces.of[&(b, a)]));
        let joined = trace(p, &outline, &inner)?;
        let part_of = |rings: Vec<Vec<usize>>| {
            let roof = edges(&rings[0]).next().and_then(|e| plane[pieces.of[&e]]);
            let top = roof.map_or(part.top, |q| rings[0].iter().map(|i| q.at(p[*i])).fold(f64::MIN, f64::max));
            Part { building: part.building.clone(), rings, under: part.under, ground: part.ground, top, roof }
        };
        Some(joined.rings.into_iter().map(part_of).collect())
    }
}

fn add(v: &mut Vertices, shift: &mut Vec<V2>, q: V2, by: V2) -> usize {
    let i = v.add(q);
    if i == shift.len() {
        shift.push(by);
    }
    i
}

/// How far a point on an edge moves.
fn along(v: &Vertices, shift: &[V2], (a, b): Edge, q: V2) -> V2 {
    let t = (on_edge(v.p[a], v.p[b], q).0 / length(v.p[a], v.p[b]).max(1e-9)).clamp(0.0, 1.0);
    [0, 1].map(|k| shift[a][k] + t * (shift[b][k] - shift[a][k]))
}

/// A roof's corner as a vertex: the outline's corner or edge where one is near.
fn place(v: &mut Vertices, shift: &mut Vec<V2>, ring: &[Edge], q: V2) -> usize {
    if let Some((i, _)) = ring.iter().map(|e| (e.0, length(v.p[e.0], q))).filter(|e| e.1 < SNAP).min_by(|a, b| a.1.total_cmp(&b.1)) {
        return i;
    }
    let edge = ring
        .iter()
        .map(|e| (*e, on_edge(v.p[e.0], v.p[e.1], q)))
        .filter(|(e, (t, d))| d.abs() < SNAP && *t > 0.0 && *t < length(v.p[e.0], v.p[e.1]))
        .min_by(|a, b| a.1 .1.abs().total_cmp(&b.1 .1.abs()));
    let Some((e, (t, _))) = edge else { return add(v, shift, q, [0.0; 2]) };
    let (a, b) = (v.p[e.0], v.p[e.1]);
    let l = length(a, b);
    let q = [a[0] + t / l * (b[0] - a[0]), a[1] + t / l * (b[1] - a[1])];
    let by = along(v, shift, e, q);
    add(v, shift, q, by)
}

/// Divides segments wherever they meet. None: no end to it.
fn arrange(v: &mut Vertices, shift: &mut Vec<V2>, mut segs: Vec<(usize, usize, bool)>) -> Option<Vec<(usize, usize, bool)>> {
    for _ in 0..8 {
        // one of each; the outline's before others
        segs.sort_by_key(|s| (s.0.min(s.1), s.0.max(s.1), !s.2));
        segs.dedup_by_key(|s| (s.0.min(s.1), s.0.max(s.1)));
        let mut cuts: Vec<Vec<(f64, usize)>> = vec![vec![]; segs.len()];
        let boxes: Vec<(V2, V2)> = segs.iter().map(|s| bounds([v.p[s.0], v.p[s.1]].iter())).collect();
        let mut any = false;
        for i in 0..segs.len() {
            for j in i + 1..segs.len() {
                if (0..2).any(|k| boxes[i].0[k] > boxes[j].1[k] + 0.02 || boxes[j].0[k] > boxes[i].1[k] + 0.02) {
                    continue;
                }
                let (s, t) = (segs[i], segs[j]);
                let mut touch = false;
                for (n, s, ends) in [(i, s, [t.0, t.1]), (j, t, [s.0, s.1])] {
                    for w in ends.into_iter().filter(|w| *w != s.0 && *w != s.1) {
                        let (at, d) = on_edge(v.p[s.0], v.p[s.1], v.p[w]);
                        if d.abs() < 1.2 * WELD && at > 0.0 && at < length(v.p[s.0], v.p[s.1]) {
                            cuts[n].push((at, w));
                            touch = true;
                        }
                    }
                }
                if touch || s.0 == t.0 || s.0 == t.1 || s.1 == t.0 || s.1 == t.1 {
                    any |= touch;
                    continue;
                }
                let (a, b, c, d) = (v.p[s.0], v.p[s.1], v.p[t.0], v.p[t.1]);
                let (e, f, g) = (sub(b, a), sub(d, c), sub(c, a));
                let det = e[0] * f[1] - e[1] * f[0];
                if det.abs() < 1e-9 {
                    continue;
                }
                let (x, y) = ((g[0] * f[1] - g[1] * f[0]) / det, (g[0] * e[1] - g[1] * e[0]) / det);
                if x <= 0.0 || x >= 1.0 || y <= 0.0 || y >= 1.0 {
                    continue;
                }
                let q = [a[0] + x * e[0], a[1] + x * e[1]];
                let by = match (s.2, t.2) {
                    (true, _) => along(v, shift, (s.0, s.1), q),
                    (_, true) => along(v, shift, (t.0, t.1), q),
                    _ => [0.0; 2],
                };
                let w = add(v, shift, q, by);
                cuts[i].push((x * length(a, b), w));
                cuts[j].push((y * length(c, d), w));
                any = true;
            }
        }
        if !any {
            return Some(segs);
        }
        let mut next = vec![];
        for (s, mut c) in segs.iter().zip(cuts) {
            c.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut from = s.0;
            for w in c.into_iter().map(|c| c.1).chain([s.1]) {
                if w != from {
                    next.push((from, w, s.2));
                    from = w;
                }
            }
        }
        segs = next;
    }
    None
}

struct Pieces {
    /// Outer ring and holes of each, the inside on the right in x, z.
    rings: Vec<Vec<Vec<usize>>>,
    /// The piece to the right of each directed edge.
    of: HashMap<Edge, usize>,
}

/// The pieces between the edges: the outline one way round, the inner ones both ways.
fn trace(p: &[V2], outline: &BTreeSet<Edge>, inner: &BTreeSet<Edge>) -> Option<Pieces> {
    let all: BTreeSet<Edge> = outline.iter().copied().chain(inner.iter().flat_map(|e| [*e, (e.1, e.0)])).collect();
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    for e in &all {
        out.entry(e.0).or_default().push(e.1);
    }
    let mut done: BTreeSet<Edge> = BTreeSet::new();
    let (mut faces, mut holes): (Vec<Vec<usize>>, Vec<Vec<usize>>) = (vec![], vec![]);
    for &start in &all {
        if done.contains(&start) {
            continue;
        }
        let (mut e, mut ring) = (start, vec![]);
        loop {
            if !done.insert(e) {
                return None;
            }
            ring.push(e.0);
            let u = sub(p[e.1], p[e.0]);
            // the sharpest right turn, back only when there is no other
            let turn = |c: usize| {
                let w = sub(p[c], p[e.1]);
                if c == e.0 {
                    4.0
                } else {
                    (u[0] * w[1] - u[1] * w[0]).atan2(dot(u, w))
                }
            };
            let c = *out.get(&e.1)?.iter().min_by(|a, b| turn(**a).total_cmp(&turn(**b)))?;
            e = (e.1, c);
            if e == start {
                break;
            }
        }
        if ring_area(p, &ring) < 0.0 {
            faces.push(ring);
        } else {
            holes.push(ring);
        }
    }
    let mut of: HashMap<Edge, usize> = HashMap::new();
    for (i, r) in faces.iter().enumerate() {
        of.extend(edges(r).map(|e| (e, i)));
    }
    let flat: Vec<[Vec<V2>; 1]> = faces.iter().map(|r| [r.iter().map(|i| p[*i]).collect()]).collect();
    let mut rings: Vec<Vec<Vec<usize>>> = faces.iter().map(|r| vec![r.clone()]).collect();
    for h in holes {
        // a point just inside the piece, beside the hole's longest edge
        let (a, b) = edges(&h).max_by(|a, b| length(p[a.0], p[a.1]).total_cmp(&length(p[b.0], p[b.1])))?;
        let (d, l) = (sub(p[b], p[a]), length(p[a], p[b]).max(1e-9));
        let q = [(p[a][0] + p[b][0]) / 2.0 + 1e-3 * d[1] / l, (p[a][1] + p[b][1]) / 2.0 - 1e-3 * d[0] / l];
        let i = (0..faces.len()).filter(|&i| inside(&flat[i], q)).min_by(|&i, &j| ring_area(p, &faces[j]).total_cmp(&ring_area(p, &faces[i])))?;
        of.extend(edges(&h).map(|e| (e, i)));
        rings[i].push(h);
    }
    Some(Pieces { rings, of })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10 x 8 m part under a gable that lies 5 cm beside its outline; a dormer stands on one side.
    #[test]
    fn a_part_is_divided_along_ridge_and_dormer() {
        let mut v = Vertices::default();
        let ring: Vec<usize> = [[0.0, 0.0], [0.0, 8.0], [10.0, 8.0], [10.0, 0.0]].iter().map(|q| v.add(*q)).collect();
        assert!(ring_area(&v.p, &ring) < 0.0);
        let mut shift = vec![[0.0, 0.0], [0.0, 0.4], [0.0, 0.4], [0.0, 0.0]];
        let part = Part { building: "1".into(), rings: vec![ring], under: None, ground: 0.0, top: 6.0, roof: None };
        let roofs = Roofs::of(&[
            &[[0.05, 6.0, 8.05], [10.05, 6.0, 8.05], [10.05, 9.0, 4.0], [0.05, 9.0, 4.0]],
            &[[0.05, 9.0, 4.0], [10.05, 9.0, 4.0], [10.05, 6.0, 0.0], [0.05, 6.0, 0.0]],
            &[[4.0, 8.9, 7.0], [6.0, 8.9, 7.0], [6.0, 8.9, 5.0], [4.0, 8.9, 5.0]],
        ]);
        let parts = roofs.divide(&mut v, &mut shift, &part).unwrap();
        assert_eq!(parts.len(), 3, "{:?}", parts.iter().map(|p| &p.rings).collect::<Vec<_>>());
        assert_eq!(parts.iter().filter(|p| p.rings.len() == 2).count(), 1, "the dormer is a hole in the south side");
        let area: f64 = parts.iter().map(|q| q.rings.iter().map(|r| ring_area(&v.p, r)).sum::<f64>()).sum();
        assert!((area + 80.0).abs() < 1e-9, "{area}");
        // the ridge ends on the gable walls, which move at their southern end only
        let ridge = v.p.iter().position(|q| q[0] == 0.0 && (q[1] - 4.0).abs() < 1e-9).unwrap();
        assert!((shift[ridge][1] - 0.2).abs() < 1e-9 && shift.len() == v.p.len());
        assert!(parts.iter().all(|q| (q.top - 9.0).abs() < 0.15 && q.roof.is_some()));
        // nothing above it
        let far = Roofs::of(&[&[[50.0, 6.0, 8.0], [60.0, 6.0, 8.0], [60.0, 6.0, 0.0]]]);
        assert!(far.divide(&mut v, &mut shift, &part).is_none());
    }
}
