//! A building's triangles as roof, wall and floor faces: the step between a scanned mesh and a
//! BIM or city model.

use crate::import::{cross, dot, sub};
use std::collections::HashMap;

type P = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Roof,
    Wall,
    Floor,
}

/// Neighbouring triangles in one plane.
#[derive(Debug, Clone)]
pub struct Face {
    pub kind: Kind,
    /// Unit, outward.
    pub normal: P,
    pub center: P,
    pub area: f64,
    /// Outer ring counter-clockwise seen from outside, then holes; indices of `Solid::points`.
    /// Several when the region touches itself in a point.
    pub polygons: Vec<Vec<Vec<u32>>>,
    pub triangles: Vec<[u32; 3]>,
    /// Largest distance of a vertex from the plane, metres.
    pub flatness: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Solid {
    pub points: Vec<P>,
    pub faces: Vec<Face>,
    /// Every edge is shared by two triangles in opposite directions.
    pub closed: bool,
    /// Enclosed volume, m³; only meaningful when closed.
    pub volume: f64,
}

/// Vertices farther than this from a face's plane start a new face: the reconstruction simplifies
/// within 5 cm.
const PLANE: f64 = 0.06;
/// cos 8°
const ANGLE: f64 = 0.990;
/// Triangles lower than this have no usable normal, metres.
const SLIVER: f64 = 0.02;

fn unit(v: P) -> P {
    let l = dot(v, v).sqrt().max(f64::MIN_POSITIVE);
    v.map(|c| c / l)
}

/// Two axes that make a right-handed frame with `n`; the first is horizontal.
pub fn axes(n: P) -> (P, P) {
    let x = if n[0].hypot(n[1]) < 1e-9 { [1.0, 0.0, 0.0] } else { unit([-n[1], n[0], 0.0]) };
    (x, cross(n, x))
}

impl Solid {
    /// Points equal to the millimetre become one.
    pub fn new(points: &[P], triangles: &[[u32; 3]]) -> Solid {
        let mut s = Solid::default();
        let mut ids: HashMap<[i64; 3], u32> = HashMap::new();
        let mut tris: Vec<[u32; 3]> = Vec::with_capacity(triangles.len());
        for t in triangles {
            let t = t.map(|i| {
                let p = points[i as usize];
                *ids.entry(p.map(|v| (v * 1000.0).round() as i64)).or_insert_with(|| {
                    s.points.push(p);
                    s.points.len() as u32 - 1
                })
            });
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                tris.push(t);
            }
        }
        let mut edges: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            for k in 0..3 {
                edges.entry((t[k], t[(k + 1) % 3])).or_default().push(i as u32);
            }
        }
        s.closed = !tris.is_empty() && edges.iter().all(|((a, b), v)| v.len() == edges.get(&(*b, *a)).map_or(0, Vec::len));
        let p = |i: u32| s.points[i as usize];
        s.volume = tris.iter().map(|t| dot(p(t[0]), cross(p(t[1]), p(t[2])))).sum::<f64>() / 6.0;
        let info: Vec<(P, f64, bool)> = tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(p);
                let n = cross(sub(b, a), sub(c, a));
                let l = dot(n, n).sqrt();
                let longest = [sub(b, a), sub(c, b), sub(a, c)].iter().map(|e| dot(*e, *e).sqrt()).fold(0.0, f64::max);
                (unit(n), l / 2.0, l / longest < SLIVER)
            })
            .collect();
        let kind = |n: P| match n[2] {
            z if z > 0.25 => Kind::Roof,
            z if z < -0.25 => Kind::Floor,
            _ => Kind::Wall,
        };

        // grow faces from the largest triangles; slivers join whatever reaches them
        let mut order: Vec<usize> = (0..tris.len()).collect();
        order.sort_by(|&a, &b| info[a].2.cmp(&info[b].2).then(info[b].1.total_cmp(&info[a].1)).then(a.cmp(&b)));
        let mut region = vec![usize::MAX; tris.len()];
        let mut regions: Vec<(Kind, Vec<usize>)> = Vec::new();
        for seed in order {
            if region[seed] != usize::MAX {
                continue;
            }
            let (id, n, k) = (regions.len(), info[seed].0, kind(info[seed].0));
            let d = dot(n, p(tris[seed][0]));
            region[seed] = id;
            let mut list = vec![seed];
            let mut at = 0;
            while at < list.len() {
                let t = tris[list[at]];
                at += 1;
                for e in 0..3 {
                    for &j in edges.get(&(t[(e + 1) % 3], t[e])).map_or(&[][..], |v| v) {
                        let j = j as usize;
                        if region[j] != usize::MAX || tris[j].iter().any(|&i| (dot(n, p(i)) - d).abs() > PLANE) {
                            continue;
                        }
                        if info[j].2 || (dot(n, info[j].0) > ANGLE && kind(info[j].0) == k) {
                            region[j] = id;
                            list.push(j);
                        }
                    }
                }
            }
            regions.push((k, list));
        }
        s.faces = regions.into_iter().map(|(kind, list)| face(&s.points, kind, list.iter().map(|&i| tris[i]).collect())).collect();
        s
    }

    pub fn area(&self, kind: Kind) -> f64 {
        self.faces.iter().filter(|f| f.kind == kind).map(|f| f.area).sum()
    }

    /// The outline of the floor in plan, as polygons with holes, counter-clockwise.
    pub fn footprint(&self) -> Vec<Vec<Vec<[f64; 2]>>> {
        let t: Vec<[u32; 3]> = self.faces.iter().filter(|f| f.kind == Kind::Floor).flat_map(|f| &f.triangles).map(|t| [t[0], t[2], t[1]]).collect();
        let plan = |&i: &u32| [self.points[i as usize][0], self.points[i as usize][1]];
        outline(&self.points, &t, [0.0, 0.0, 1.0]).iter().map(|p| p.iter().map(|r| r.iter().map(plan).collect()).collect()).collect()
    }
}

fn face(points: &[P], kind: Kind, triangles: Vec<[u32; 3]>) -> Face {
    let p = |i: u32| points[i as usize];
    let (mut n, mut c, mut area) = ([0.0; 3], [0.0; 3], 0.0);
    for t in &triangles {
        let [a, b, d] = t.map(p);
        let m = cross(sub(b, a), sub(d, a));
        let w = dot(m, m).sqrt() / 2.0;
        area += w;
        for k in 0..3 {
            n[k] += m[k];
            c[k] += w * (a[k] + b[k] + d[k]) / 3.0;
        }
    }
    let normal = unit(n);
    let center = if area > 0.0 { c.map(|v| v / area) } else { p(triangles[0][0]) };
    let flatness = triangles.iter().flatten().map(|&i| dot(normal, sub(p(i), center)).abs()).fold(0.0, f64::max);
    Face { kind, normal, center, area, polygons: outline(points, &triangles, normal), triangles, flatness }
}

/// The boundary of some triangles: outer rings with their holes.
fn outline(points: &[P], triangles: &[[u32; 3]], n: P) -> Vec<Vec<Vec<u32>>> {
    let (x, y) = axes(n);
    let q = |i: u32| [dot(points[i as usize], x), dot(points[i as usize], y)];
    let mut count: HashMap<(u32, u32), i32> = HashMap::new();
    for t in triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            // an edge and its reverse cancel
            let reverse = count.entry((b, a)).or_default();
            if *reverse > 0 {
                *reverse -= 1;
            } else {
                *count.entry((a, b)).or_default() += 1;
            }
        }
    }
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut edges: Vec<(u32, u32)> = count.into_iter().flat_map(|(e, n)| std::iter::repeat(e).take(n.max(0) as usize)).collect();
    edges.sort_unstable();
    for &(a, b) in &edges {
        next.entry(a).or_default().push(b);
    }
    let mut rings: Vec<Vec<u32>> = Vec::new();
    for (start, _) in edges {
        while let Some(first) = next.get_mut(&start).and_then(Vec::pop) {
            let (mut ring, mut from, mut at) = (vec![start], start, first);
            while at != start {
                ring.push(at);
                let Some(out) = next.get_mut(&at).filter(|v| !v.is_empty()) else { break };
                // where rings touch, the sharpest left turn keeps them apart
                let (a, b) = (q(from), q(at));
                let turn = |&c: &u32| {
                    let c = q(c);
                    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
                    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
                };
                let k = (0..out.len()).max_by(|&i, &j| turn(&out[i]).total_cmp(&turn(&out[j]))).unwrap();
                (from, at) = (at, out.swap_remove(k));
            }
            if at == start && ring.len() > 2 {
                rings.push(ring);
            }
        }
    }
    let flat = |r: &[u32]| r.iter().map(|&i| q(i)).collect::<Vec<_>>();
    let (outer, holes): (Vec<_>, Vec<_>) = rings.into_iter().partition(|r| ring_area(&flat(r)) > 0.0);
    let mut out: Vec<Vec<Vec<u32>>> = outer.into_iter().map(|r| vec![r]).collect();
    for h in holes {
        let ring = flat(&h);
        if ring_area(&ring) > -1e-6 {
            continue;
        }
        let m = ring.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / h.len() as f64, a[1] + p[1] / h.len() as f64]);
        // the smallest ring around it
        let around = (0..out.len())
            .filter(|&i| inside(&flat(&out[i][0]), m))
            .min_by(|&a, &b| ring_area(&flat(&out[a][0])).total_cmp(&ring_area(&flat(&out[b][0]))))
            .or(if out.len() == 1 { Some(0) } else { None });
        if let Some(i) = around {
            out[i].push(h);
        }
    }
    out
}

pub(super) fn ring_area(r: &[[f64; 2]]) -> f64 {
    // from the first point: exact far from the origin too
    let o = r.first().copied().unwrap_or_default();
    (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).map(|(a, b)| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])).sum::<f64>() / 2.0
}

fn inside(r: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut odd = false;
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            odd = !odd;
        }
    }
    odd
}

/// 10 × 6 m gabled house, eaves at 3 m, ridge at 5 m along x.
#[cfg(test)]
pub(crate) fn house() -> (Vec<P>, Vec<[u32; 3]>) {
    let p = vec![[0., 0., 0.], [10., 0., 0.], [10., 6., 0.], [0., 6., 0.], [0., 0., 3.], [10., 0., 3.], [10., 6., 3.], [0., 6., 3.], [0., 3., 5.], [10., 3., 5.]];
    let quad = |a, b, c, d| [[a, b, c], [a, c, d]];
    let mut t: Vec<[u32; 3]> = Vec::new();
    t.extend(quad(0, 3, 2, 1));
    t.extend(quad(0, 1, 5, 4));
    t.extend(quad(2, 3, 7, 6));
    t.extend(quad(4, 5, 9, 8));
    t.extend(quad(6, 7, 8, 9));
    t.extend(quad(1, 2, 6, 5));
    t.push([5, 6, 9]);
    t.extend(quad(3, 0, 4, 7));
    t.push([7, 4, 8]);
    (p, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_house_has_two_roofs_four_walls_and_a_floor() {
        let (p, t) = house();
        let s = Solid::new(&p, &t);
        assert!(s.closed);
        assert!((s.volume - 240.0).abs() < 1e-9);
        let count = |k| s.faces.iter().filter(|f| f.kind == k).count();
        assert_eq!((count(Kind::Roof), count(Kind::Wall), count(Kind::Floor)), (2, 4, 1));
        assert!((s.area(Kind::Wall) - (60.0 + 48.0)).abs() < 1e-9);
        assert!((s.area(Kind::Roof) - 20.0 * 13f64.sqrt()).abs() < 1e-9);
        // a gable wall is one polygon of five corners
        assert!(s.faces.iter().any(|f| f.polygons.len() == 1 && f.polygons[0][0].len() == 5));
        let plan = s.footprint();
        assert!((ring_area(&plan[0][0]) - 60.0).abs() < 1e-9);
        // without its floor it is open
        assert!(!Solid::new(&p, &t[2..]).closed);
    }

    #[test]
    fn holes_and_touching_corners() {
        // a 3 x 3 grid of squares: without the middle one, and two that touch in a corner
        let p: Vec<P> = (0..16).map(|i| [(i % 4) as f64, (i / 4) as f64, 0.0]).collect();
        let cell = |c: u32, r: u32| {
            let a = r * 4 + c;
            [[a, a + 1, a + 5], [a, a + 5, a + 4]]
        };
        let ring: Vec<_> = (0..9).filter(|i| *i != 4).flat_map(|i| cell(i % 3, i / 3)).collect();
        let o = outline(&p, &ring, [0.0, 0.0, 1.0]);
        assert_eq!((o.len(), o[0].len(), o[0][1].len()), (1, 2, 4));
        let two: Vec<_> = cell(0, 0).into_iter().chain(cell(1, 1)).collect();
        assert_eq!(outline(&p, &two, [0.0, 0.0, 1.0]).len(), 2);
    }
}
