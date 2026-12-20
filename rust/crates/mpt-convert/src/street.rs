//! Facades, poles and trees from a scan taken from the street (mobile mapping).
//!
//! Facades: plan cells with points at many heights, grown into straight lines; the plane is then
//! refitted to the points themselves. A facade is one vertical rectangle per roof height. An
//! opening is a rectangle without points on the plane that has points *behind* it (window frames,
//! reveals, rooms): what a parked car or a tree merely hides has none and stays wall.
//!
//! Poles and trees: upright runs of slices with points in a narrow core and nothing around it.
//! With a crown above it is a tree, else a pole (street lights, signs, masts).

use crate::lidar::{Cloud, Raster};
use crate::city::{House, Houses};
use crate::mesh::MeshData;
use crate::photos::{Atlas, Obstacles, Panel, Photo, View};
use crate::out::Output;
use crate::trees::Tree;
use anyhow::Result;
use mpt_format::tileset::*;
use mpt_format::*;
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Plan cell for the search, metres, and the height of one bit of its mask.
const CELL: f64 = 0.1;
const STOREY: f64 = 0.4;
/// Heights a cell must show to be part of something upright.
const UPRIGHT: u32 = 5;
/// Points lower than this over the ground are not looked at.
const FOOT: f64 = 0.3;
const MIN_LENGTH: f64 = 3.0;
/// Longest stretch of a wall without points that is still one wall, metres.
const GAP: f64 = 1.5;
/// Lower planes are kept only when they are longer than a lorry.
const LOW: f64 = 3.0;
const LORRY: f64 = 9.0;
/// Least share of the points within 0.3 m of a wall's plane that lie on it: foliage has 0.2 to 0.45.
const FLAT: f64 = 0.5;
/// Texels of a photo along one of its picture for the distance.
const COARSE: usize = 5;
/// Cell of the facade's own raster, metres.
const PIXEL: f64 = 0.1;
/// Points this close to a facade belong to it (balconies, reveals): class 6.
const BELONGS: f64 = 0.5;

#[derive(Clone, Debug)]
pub struct Opening {
    /// Along the facade and above the local origin, metres.
    pub u: [f64; 2],
    pub y: [f64; 2],
    /// How far behind the facade its points lie, metres.
    pub depth: f64,
    pub door: bool,
}

#[derive(Clone, Debug)]
pub struct Facade {
    /// Left and right foot as seen from the street: x, y (ground), z.
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub top: f64,
    pub openings: Vec<Opening>,
    pub points: usize,
    /// Of the points on the plane, metres.
    pub rmse: f64,
    /// Share of the rectangle with points on or behind the plane.
    pub seen: f64,
    /// Share of the points within 0.3 m of the plane that lie on it: foliage has few.
    pub flat: f64,
    pub colour: [u8; 3],
}

impl Facade {
    pub fn length(&self) -> f64 {
        (self.b[0] - self.a[0]).hypot(self.b[2] - self.a[2])
    }
    pub fn height(&self) -> f64 {
        self.top - self.a[1].min(self.b[1])
    }
    /// Unit vector along it, x and z.
    pub(crate) fn along(&self) -> [f64; 2] {
        let l = self.length();
        [(self.b[0] - self.a[0]) / l, (self.b[2] - self.a[2]) / l]
    }
    /// Towards the street, x and z.
    fn outward(&self) -> [f64; 2] {
        let d = self.along();
        [-d[1], d[0]]
    }
    pub fn kind(&self) -> &'static str {
        if self.height() >= 4.5 || self.openings.len() > 1 {
            "facade"
        } else {
            "wall"
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pole {
    pub x: f64,
    pub z: f64,
    pub ground: f64,
    pub height: f64,
    pub diameter: f64,
}

#[derive(Default)]
pub struct Street {
    pub facades: Vec<Facade>,
    pub poles: Vec<Pole>,
    pub trees: Vec<Tree>,
    /// Trunk diameters of `trees`, metres.
    pub trunks: Vec<f64>,
}

/// Points by plan cell, only for the cells asked for.
struct Bins {
    x0: f64,
    z0: f64,
    w: usize,
    h: usize,
    start: Vec<u32>,
    idx: Vec<u32>,
}

impl Bins {
    const SIZE: f64 = 1.0;
    fn new(cloud: &Cloud, r: &Raster, wanted: impl Fn(usize, usize) -> bool + Sync) -> Bins {
        let (w, h) = ((r.w as f64 * r.cell / Self::SIZE) as usize + 2, (r.h as f64 * r.cell / Self::SIZE) as usize + 2);
        let want: Vec<bool> = (0..w * h).into_par_iter().map(|k| wanted(k % w, k / w)).collect();
        let at = |p: &[f32; 3]| ((p[2] as f64 - r.z0) / Self::SIZE) as usize * w + ((p[0] as f64 - r.x0) / Self::SIZE) as usize;
        let mut start = vec![0u32; w * h + 1];
        for (p, _) in cloud.pos.iter().zip(&cloud.class).filter(|(_, c)| **c != 2) {
            let k = at(p);
            if want[k] {
                start[k + 1] += 1;
            }
        }
        for k in 0..w * h {
            start[k + 1] += start[k];
        }
        let mut idx = vec![0u32; start[w * h] as usize];
        let mut next = start.clone();
        for (i, (p, _)) in cloud.pos.iter().zip(&cloud.class).enumerate().filter(|(_, (_, c))| **c != 2) {
            let k = at(p);
            if want[k] {
                idx[next[k] as usize] = i as u32;
                next[k] += 1;
            }
        }
        Bins { x0: r.x0, z0: r.z0, w, h, start, idx }
    }

    /// Points in the cells within `reach` of the segment from `a` to `b` (x, z).
    fn near(&self, a: [f64; 2], b: [f64; 2], reach: f64) -> impl Iterator<Item = u32> + '_ {
        let cell = |v: f64, o: f64, n: usize| ((v - o) / Self::SIZE).floor().clamp(0.0, n as f64 - 1.0) as usize;
        let (i0, i1) = (cell(a[0].min(b[0]) - reach, self.x0, self.w), cell(a[0].max(b[0]) + reach, self.x0, self.w));
        let (j0, j1) = (cell(a[1].min(b[1]) - reach, self.z0, self.h), cell(a[1].max(b[1]) + reach, self.z0, self.h));
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
        let d = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        let far = reach + 0.75 * Self::SIZE;
        let (x0, z0, w) = (self.x0, self.z0, self.w);
        (j0..=j1)
            .flat_map(move |j| (i0..=i1).map(move |i| (i, j)))
            .filter(move |&(i, j)| {
                let q = [x0 + (i as f64 + 0.5) * Self::SIZE - a[0], z0 + (j as f64 + 0.5) * Self::SIZE - a[1]];
                let t = (q[0] * d[0] + q[1] * d[1]).clamp(0.0, l);
                (q[0] - t * d[0]).hypot(q[1] - t * d[1]) <= far
            })
            .flat_map(move |(i, j)| {
                let k = j * w + i;
                self.idx[self.start[k] as usize..self.start[k + 1] as usize].iter().copied()
            })
    }
}

/// An upright plan cell: where its points are, how many heights it shows, the direction of the
/// line it lies on (zero: none).
#[derive(Clone)]
struct Upright {
    p: [f64; 2],
    n: f64,
    dir: [f64; 2],
}

struct Plan {
    w: usize,
    h: usize,
    /// Index of the cell in `cells`, or MAX.
    of: Vec<u32>,
    cells: Vec<Upright>,
}

impl Plan {
    fn new(cloud: &Cloud, r: &Raster) -> Plan {
        let (w, h) = ((r.w as f64 * r.cell / CELL) as usize + 1, (r.h as f64 * r.cell / CELL) as usize + 1);
        let at = |p: &[f32; 3]| (((p[2] as f64 - r.z0) / CELL) as usize).min(h - 1) * w + (((p[0] as f64 - r.x0) / CELL) as usize).min(w - 1);
        let mut mask = vec![0u64; w * h];
        for (p, _) in cloud.pos.iter().zip(&cloud.class).filter(|(_, c)| **c != 2) {
            let y = p[1] as f64 - r.ground_bilinear(p[0] as f64, p[2] as f64) - FOOT;
            if y >= 0.0 {
                mask[at(p)] |= 1 << ((y / STOREY) as u32).min(63);
            }
        }
        let mut of = vec![u32::MAX; w * h];
        let mut cells = vec![];
        for (k, m) in mask.iter().enumerate().filter(|(_, m)| m.count_ones() >= UPRIGHT) {
            of[k] = cells.len() as u32;
            cells.push(Upright { p: [0.0; 2], n: m.count_ones() as f64, dir: [0.0; 2] });
        }
        drop(mask);
        let mut count = vec![0u32; cells.len()];
        for (p, _) in cloud.pos.iter().zip(&cloud.class).filter(|(_, c)| **c != 2) {
            let c = of[at(p)] as usize;
            if c < cells.len() {
                cells[c].p[0] += p[0] as f64;
                cells[c].p[1] += p[2] as f64;
                count[c] += 1;
            }
        }
        for (c, n) in cells.iter_mut().zip(count) {
            c.p = c.p.map(|v| v / n.max(1) as f64);
        }
        let mut plan = Plan { w, h, of, cells };
        let dirs: Vec<[f64; 2]> = plan.cells.par_iter().map(|c| plan.direction(c, r)).collect();
        for (c, d) in plan.cells.iter_mut().zip(dirs) {
            c.dir = d;
        }
        plan
    }

    fn around<'a>(&'a self, p: [f64; 2], reach: f64, r: &Raster) -> impl Iterator<Item = u32> + 'a {
        let (i, j) = (((p[0] - r.x0) / CELL) as isize, ((p[1] - r.z0) / CELL) as isize);
        let k = (reach / CELL).ceil() as isize;
        let clamp = |v: isize, n: usize| v.clamp(0, n as isize - 1) as usize;
        let (i0, i1, j0, j1) = (clamp(i - k, self.w), clamp(i + k, self.w), clamp(j - k, self.h), clamp(j + k, self.h));
        (j0..=j1).flat_map(move |j| self.of[j * self.w + i0..=j * self.w + i1].iter().copied()).filter(|c| *c != u32::MAX)
    }

    fn direction(&self, c: &Upright, r: &Raster) -> [f64; 2] {
        const R: f64 = 0.5;
        let near: Vec<([f64; 2], f64)> = self.around(c.p, R, r).map(|i| &self.cells[i as usize]).filter(|q| (q.p[0] - c.p[0]).hypot(q.p[1] - c.p[1]) <= R).map(|q| (q.p, q.n)).collect();
        match line(&near) {
            Some((_, d, long, thin)) if long > 0.18 && thin < 0.07 => d,
            _ => [0.0; 2],
        }
    }
}

/// Weighted line through points: centre, direction, spread along and across it.
fn line(p: &[([f64; 2], f64)]) -> Option<([f64; 2], [f64; 2], f64, f64)> {
    let w: f64 = p.iter().map(|q| q.1).sum();
    if p.len() < 3 || w <= 0.0 {
        return None;
    }
    let c = p.iter().fold([0.0; 2], |a, (q, n)| [a[0] + q[0] * n / w, a[1] + q[1] * n / w]);
    let (mut xx, mut xz, mut zz) = (0.0, 0.0, 0.0);
    for (q, n) in p {
        let d = [q[0] - c[0], q[1] - c[1]];
        xx += d[0] * d[0] * n / w;
        xz += d[0] * d[1] * n / w;
        zz += d[1] * d[1] * n / w;
    }
    let (m, k) = ((xx + zz) / 2.0, ((xx - zz) / 2.0).hypot(xz));
    let a = 0.5 * (2.0 * xz).atan2(xx - zz);
    Some((c, [a.cos(), a.sin()], (m + k).sqrt(), (m - k).max(0.0).sqrt()))
}

/// A straight wall in plan: a point on it, its direction, and its stretch along that.
#[derive(Clone, Copy, Debug)]
struct Line {
    c: [f64; 2],
    d: [f64; 2],
    t: [f64; 2],
}

impl Line {
    fn at(&self, t: f64) -> [f64; 2] {
        [self.c[0] + t * self.d[0], self.c[1] + t * self.d[1]]
    }
    /// Along it and across it (positive to the side of `[-d.z, d.x]`).
    fn local(&self, p: [f64; 2]) -> (f64, f64) {
        let q = [p[0] - self.c[0], p[1] - self.c[1]];
        (q[0] * self.d[0] + q[1] * self.d[1], q[1] * self.d[0] - q[0] * self.d[1])
    }
}

fn lines(plan: &Plan, r: &Raster) -> Vec<Line> {
    let mut order: Vec<u32> = (0..plan.cells.len() as u32).filter(|&i| plan.cells[i as usize].dir != [0.0; 2]).collect();
    order.sort_by(|a, b| plan.cells[*b as usize].n.total_cmp(&plan.cells[*a as usize].n).then(a.cmp(b)));
    let mut used = vec![false; plan.cells.len()];
    let mut out = vec![];
    for s in order {
        if used[s as usize] {
            continue;
        }
        used[s as usize] = true;
        let seed = &plan.cells[s as usize];
        let mut l = Line { c: seed.p, d: seed.dir, t: [0.0; 2] };
        let mut found: Vec<(u32, f64)> = vec![];
        for limit in [2.0, 8.0, 30.0, 1e4, 1e4] {
            found.clear();
            let mut seen = std::collections::BTreeSet::new();
            for way in [1.0, -1.0] {
                let (mut t, mut last) = (0.0, 0.0);
                while t - last <= GAP && t <= limit {
                    let p = l.at(way * t);
                    for i in plan.around(p, 0.2, r) {
                        let q = &plan.cells[i as usize];
                        let (u, v) = l.local(q.p);
                        // corners and reveals have another direction; they lie on the line all the same
                        let turned = (q.dir[0] * l.d[1] - q.dir[1] * l.d[0]).abs();
                        if v.abs() <= 0.12 && turned < 0.26 && !used[i as usize] | (i == s) && seen.insert(i) {
                            found.push((i, u));
                            last = f64::max(last, way * u);
                        }
                    }
                    t += CELL;
                }
            }
            let p: Vec<([f64; 2], f64)> = found.iter().map(|(i, _)| (plan.cells[*i as usize].p, plan.cells[*i as usize].n)).collect();
            let Some((c, d, ..)) = line(&p) else { break };
            l = Line { c, d, t: [0.0; 2] };
        }
        if found.len() < (MIN_LENGTH / CELL / 2.0) as usize {
            continue;
        }
        let u: Vec<f64> = found.iter().map(|(i, _)| l.local(plan.cells[*i as usize].p).0).collect();
        l.t = [u.iter().copied().fold(f64::MAX, f64::min), u.iter().copied().fold(f64::MIN, f64::max)];
        let length = l.t[1] - l.t[0];
        // cells along it that hold something
        let mut hit = vec![false; (length / CELL) as usize + 1];
        for v in &u {
            hit[((v - l.t[0]) / CELL) as usize] = true;
        }
        if length < MIN_LENGTH || (hit.iter().filter(|h| **h).count() as f64) < 0.5 * hit.len() as f64 {
            continue;
        }
        let mut t = l.t[0];
        while t <= l.t[1] {
            for i in plan.around(l.at(t), 0.4, r) {
                if l.local(plan.cells[i as usize].p).1.abs() < 0.3 {
                    used[i as usize] = true;
                }
            }
            t += 2.0 * CELL;
        }
        out.push(l);
    }
    out
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let k = v.len() / 2;
    *v.select_nth_unstable_by(k, f64::total_cmp).1
}

/// The line through the points of the wall's outermost dense plane, and their spread about it.
fn refit(cloud: &Cloud, bins: &Bins, r: &Raster, l: Line) -> Option<(Line, f64)> {
    let pts: Vec<([f64; 2], f64, f64)> = bins
        .near(l.at(l.t[0]), l.at(l.t[1]), 0.4)
        .filter_map(|i| {
            let p = cloud.pos[i as usize].map(|v| v as f64);
            let q = [p[0], p[2]];
            let (u, v) = l.local(q);
            (u >= l.t[0] && u <= l.t[1] && v.abs() < 0.3 && p[1] - r.ground_bilinear(p[0], p[2]) > FOOT).then_some((q, u, v))
        })
        .collect();
    if pts.len() < 200 {
        return None;
    }
    let mut hist = [0usize; 61];
    for (_, _, v) in &pts {
        hist[((v + 0.3) / 0.01).round() as usize] += 1;
    }
    let top = (2..59).max_by_key(|&k| hist[k - 2..=k + 2].iter().sum::<usize>())?;
    let mut offset = top as f64 * 0.01 - 0.3;
    let mut m = l;
    m.c = [l.c[0] - offset * l.d[1], l.c[1] + offset * l.d[0]];
    let mut rmse = 0.0;
    for reach in [0.08, 0.05, 0.05] {
        // equal weight for every half metre: the near end has most of the points
        let mut sums: BTreeMap<i64, ([f64; 2], f64)> = BTreeMap::new();
        let (mut s2, mut n) = (0.0, 0usize);
        for (q, ..) in &pts {
            let (u, v) = m.local(*q);
            if v.abs() <= reach {
                let e = sums.entry((u * 2.0).floor() as i64).or_insert(([0.0; 2], 0.0));
                e.0 = [e.0[0] + q[0], e.0[1] + q[1]];
                e.1 += 1.0;
                s2 += v * v;
                n += 1;
            }
        }
        if n < 100 {
            return None;
        }
        rmse = (s2 / n as f64).sqrt();
        let p: Vec<([f64; 2], f64)> = sums.values().filter(|s| s.1 >= 5.0).map(|s| (s.0.map(|v| v / s.1), 1.0)).collect();
        let Some((c, d, ..)) = line(&p) else { return None };
        let d = if d[0] * m.d[0] + d[1] * m.d[1] < 0.0 { [-d[0], -d[1]] } else { d };
        m = Line { c, d, t: m.t };
    }
    offset = m.local(l.at(0.0)).0;
    m.t = [l.t[0] + offset, l.t[1] + offset];
    Some((m, rmse))
}

/// Heights per step along a wall as stretches of one height each: least squares with a price per
/// step, none shorter than `least`.
fn levels(top: &[f64], price: f64, least: usize) -> Vec<(usize, usize)> {
    let n = top.len();
    let (mut s, mut q) = (vec![0.0; n + 1], vec![0.0; n + 1]);
    for i in 0..n {
        s[i + 1] = s[i] + top[i];
        q[i + 1] = q[i] + top[i] * top[i];
    }
    let cost = |a: usize, b: usize| (q[b] - q[a]) - (s[b] - s[a]).powi(2) / (b - a) as f64;
    let mut best = vec![(f64::INFINITY, 0usize); n + 1];
    best[0] = (0.0, 0);
    for b in 1..=n {
        for a in 0..b {
            if b - a < least && !(a == 0 && b == n) {
                continue;
            }
            let c = best[a].0 + cost(a, b) + price;
            if c < best[b].0 {
                best[b] = (c, a);
            }
        }
    }
    let mut out = vec![];
    let mut b = n;
    while b > 0 {
        out.push((best[b].1, b));
        b = best[b].1;
    }
    out.reverse();
    out
}

/// The facades of one wall line: one per roof height.
fn facades(cloud: &Cloud, bins: &Bins, r: &Raster, ground_points: &BTreeMap<(i32, i32), u32>, l: Line) -> Vec<Facade> {
    let Some((mut l, rmse)) = refit(cloud, bins, r, l) else { return vec![] };
    // the street is on the side with more measured ground
    let side = |s: f64| -> u64 {
        let mut n = 0u64;
        let mut t = l.t[0];
        while t <= l.t[1] {
            let p = l.at(t);
            for k in 1..=8 {
                let o = s * k as f64 * 0.5;
                let q = [p[0] - o * l.d[1], p[1] + o * l.d[0]];
                n += ground_points.get(&((q[0] * 2.0).floor() as i32, (q[1] * 2.0).floor() as i32)).copied().unwrap_or(0) as u64;
            }
            t += 0.5;
        }
        n
    };
    if side(-1.0) > side(1.0) {
        l.d = [-l.d[0], -l.d[1]];
        l.t = [-l.t[1], -l.t[0]];
    }
    let length = l.t[1] - l.t[0];
    // ground along the foot, a little in front of the wall
    let foot: Vec<([f64; 2], f64)> = (0..=(length as usize).max(4))
        .map(|k| {
            let t = length * k as f64 / (length as usize).max(4) as f64;
            let p = l.at(l.t[0] + t);
            ([t, r.ground_bilinear(p[0] - 0.4 * l.d[1], p[1] + 0.4 * l.d[0])], 1.0)
        })
        .collect();
    let (c, d, ..) = line(&foot).unwrap();
    let ground = |t: f64| if d[0].abs() > 0.5 { c[1] + (t - c[0]) * d[1] / d[0] } else { c[1] };
    let low = ground(0.0).min(ground(length)) - 0.5;

    let on = (3.0 * rmse).clamp(0.05, 0.09);
    let (w, h) = ((length / PIXEL).ceil() as usize, (40.0 / PIXEL) as usize);
    let mut plane = vec![0u16; w * h];
    let mut behind = vec![0u16; w * h];
    let mut front = vec![0u16; w * h];
    let mut near = vec![0u16; w * h];
    let mut depth = vec![0f32; w * h];
    let mut colour = [0f64; 4];
    for i in bins.near(l.at(l.t[0]), l.at(l.t[1]), 1.6) {
        let p = cloud.pos[i as usize].map(|v| v as f64);
        let (u, v) = l.local([p[0], p[2]]);
        let (a, b) = ((u - l.t[0]) / PIXEL, (p[1] - low) / PIXEL);
        if a < 0.0 || b < 0.0 || a >= w as f64 || b >= h as f64 {
            continue;
        }
        let k = b as usize * w + a as usize;
        if v.abs() <= 0.3 {
            near[k] = near[k].saturating_add(1);
        }
        if v.abs() <= on {
            plane[k] = plane[k].saturating_add(1);
            if let Some(c) = &cloud.rgb {
                let c = c[i as usize];
                for j in 0..3 {
                    colour[j] += c[j] as f64;
                }
                colour[3] += 1.0;
            }
        } else if v < -on && v > -1.5 {
            behind[k] = behind[k].saturating_add(1);
            depth[k] -= v as f32;
        } else if v > on && v < 0.7 {
            front[k] = front[k].saturating_add(1);
        }
    }
    let colour = if colour[3] > 0.0 { std::array::from_fn(|j| (colour[j] / colour[3]) as u8) } else { [200, 195, 185] };

    // top of the wall per quarter metre, gaps up to 2 m high allowed (windows, sun blinds)
    const STEP: usize = 3;
    let n = w.div_ceil(STEP);
    let mut top: Vec<f64> = (0..n)
        .map(|s| {
            let row = |j: usize| (s * STEP..((s + 1) * STEP).min(w)).map(|i| plane[j * w + i] as u32).sum::<u32>();
            let floor = ((ground(s as f64 * STEP as f64 * PIXEL) - low) / PIXEL) as usize;
            let mut last = floor;
            for j in floor..h {
                if row(j) >= 2 {
                    last = j;
                } else if j - last > (2.0 / PIXEL) as usize {
                    break;
                }
            }
            // a cornice or gutter stands out from the plane
            let eaves = |j: usize| (s * STEP..((s + 1) * STEP).min(w)).map(|i| front[j * w + i] as u32).sum::<u32>();
            let wall = last;
            for j in wall + 1..(wall + 13).min(h) {
                if row(j) + eaves(j) >= 2 {
                    last = j;
                } else if j - last > 2 {
                    break;
                }
            }
            low + (last + 1) as f64 * PIXEL
        })
        .collect();
    let raw = top.clone();
    for (s, t) in top.iter_mut().enumerate() {
        *t = median(&mut raw[s.saturating_sub(3)..(s + 4).min(n)].to_vec());
    }

    let mut out = vec![];
    for (s0, s1) in levels(&top, 5.0, (MIN_LENGTH / (STEP as f64 * PIXEL)) as usize) {
        let y1 = median(&mut raw[s0..s1].to_vec());
        let (i0, i1) = (s0 * STEP, (s1 * STEP).min(w));
        let (u0, u1) = (i0 as f64 * PIXEL, (i1 as f64 * PIXEL).min(length));
        let (g0, g1) = (ground(u0), ground(u1));
        let (wide, high) = (u1 - u0, y1 - g0.min(g1));
        if wide < MIN_LENGTH - 0.3 || high < 2.0 || high < LOW && length < LORRY {
            continue;
        }
        let j1 = (((y1 - low) / PIXEL) as usize).min(h);
        let j0 = |i: usize| ((ground(i as f64 * PIXEL) - low) / PIXEL) as usize;
        let (mut points, mut close, mut seen, mut all) = (0usize, 0usize, 0usize, 0usize);
        for i in i0..i1 {
            for j in j0(i)..j1 {
                let k = j * w + i;
                points += plane[k] as usize;
                close += near[k] as usize;
                seen += (plane[k] > 0 || behind[k] > 0) as usize;
                all += 1;
            }
        }
        // a hedge or a fence of posts is not a wall; neither is a plane hardly seen
        if points < 500 || (seen as f64) < 0.35 * all as f64 || (points as f64) < FLAT * close as f64 {
            continue;
        }
        let openings = openings(&plane, &behind, &depth, w, [i0, i1], j0, j1)
            .into_iter()
            .map(|o| {
                let bottom = low + o.j[0] as f64 * PIXEL;
                let foot = ground(0.5 * (o.i[0] + o.i[1]) as f64 * PIXEL);
                let top = low + o.j[1] as f64 * PIXEL;
                // lower ones are cellar windows and vents
                let door = bottom - foot < 0.35 && top - foot >= 1.8;
                Opening {
                    u: [o.i[0] as f64 * PIXEL - u0, o.i[1] as f64 * PIXEL - u0],
                    y: [if door { foot } else { bottom.max(foot + 0.1) }, top],
                    depth: o.depth,
                    door,
                }
            })
            .collect();
        let (p, q) = (l.at(l.t[0] + u0), l.at(l.t[0] + u1));
        out.push(Facade { a: [p[0], g0, p[1]], b: [q[0], g1, q[1]], top: y1, openings, points, rmse, seen: seen as f64 / all.max(1) as f64, flat: points as f64 / close.max(1) as f64, colour });
    }
    out
}

struct Hole {
    i: [usize; 2],
    j: [usize; 2],
    depth: f64,
}

/// Rectangles without points on the plane and with points behind it.
fn openings(plane: &[u16], behind: &[u16], depth: &[f32], w: usize, [i0, i1]: [usize; 2], j0: impl Fn(usize) -> usize, j1: usize) -> Vec<Hole> {
    let n = i1 - i0;
    let low = (i0..i1).map(&j0).min().unwrap_or(0);
    if j1 <= low || n < 3 {
        return vec![];
    }
    let m = j1 - low;
    let at = |i: usize, j: usize| (j + low) * w + i + i0;
    // open: hardly any points on the plane around the cell, compared with the wall at that height
    let usual: Vec<f64> = (0..m)
        .map(|j| {
            let mut v: Vec<f64> = (0..n).flat_map(|i| (j.saturating_sub(2)..(j + 3).min(m)).map(move |j| (i, j))).map(|(i, j)| plane[at(i, j)] as f64).filter(|v| *v > 0.0).collect();
            median(&mut v)
        })
        .collect();
    let mut open = vec![false; n * m];
    for j in 0..m {
        for i in 0..n {
            let (mut s, mut b) = (0.0, 0.0);
            for q in j.saturating_sub(1)..(j + 2).min(m) {
                for p in i.saturating_sub(1)..(i + 2).min(n) {
                    s += plane[at(p, q)] as f64;
                    b += behind[at(p, q)] as f64;
                }
            }
            let few = (plane[at(i, j)] as f64) < 0.2 * usual[j] && s / 9.0 < 0.4 * usual[j];
            open[j * n + i] = j + low >= j0(i + i0) && (few || b > 2.0 * s && b >= 4.0);
        }
    }
    // frames and glazing bars thinner than a cell or two join, specks go
    let open = crate::extract::dilate(&open, n, m, 1);
    let shut: Vec<bool> = open.iter().map(|o| !o).collect();
    let shut = crate::extract::dilate(&shut, n, m, 2);
    let open: Vec<bool> = shut.iter().map(|o| !o).collect();
    let mut seen = vec![false; n * m];
    let mut out: Vec<Hole> = vec![];
    for s in 0..n * m {
        if !open[s] || seen[s] {
            continue;
        }
        seen[s] = true;
        let mut part = vec![s];
        let mut k = 0;
        while k < part.len() {
            let (i, j) = (part[k] % n, part[k] / n);
            k += 1;
            for q in [(i > 0).then(|| j * n + i - 1), (i + 1 < n).then(|| j * n + i + 1), (j > 0).then(|| (j - 1) * n + i), (j + 1 < m).then(|| (j + 1) * n + i)].into_iter().flatten() {
                if open[q] && !seen[q] {
                    seen[q] = true;
                    part.push(q);
                }
            }
        }
        if part.len() < 12 {
            continue;
        }
        // rows and columns that are mostly open bound the rectangle
        let (mut rows, mut cols) = (vec![0usize; m], vec![0usize; n]);
        for p in &part {
            cols[p % n] += 1;
            rows[p / n] += 1;
        }
        let range = |v: &[usize]| {
            let half = v.iter().max().unwrap() / 2;
            [v.iter().position(|c| *c > half).unwrap(), v.iter().rposition(|c| *c > half).unwrap() + 1]
        };
        let (a, b) = (range(&cols), range(&rows));
        // the mask was shrunk by one cell
        let (a, b) = ([a[0].saturating_sub(1), (a[1] + 1).min(n)], [b[0].saturating_sub(1), (b[1] + 1).min(m)]);
        let size = [(a[1] - a[0]) as f64 * PIXEL, (b[1] - b[0]) as f64 * PIXEL];
        if size[0] < 0.4 || size[1] < 0.4 || size[0] > 25.0 || size[1] > 4.5 || a[0] == 0 || a[1] == n || b[1] == m {
            continue;
        }
        let cells = (a[1] - a[0]) * (b[1] - b[0]);
        let inside = part.iter().filter(|p| (a[0]..a[1]).contains(&(*p % n)) && (b[0]..b[1]).contains(&(*p / n))).count();
        if (inside as f64) < 0.55 * cells as f64 {
            continue;
        }
        let (mut deep, mut hits, mut sum) = (0usize, 0u64, 0f64);
        for j in b[0]..b[1] {
            for i in a[0]..a[1] {
                let k = at(i, j);
                if behind[k] > 0 {
                    deep += 1;
                    hits += behind[k] as u64;
                    sum += depth[k] as f64;
                }
            }
        }
        // clear glass sends little back: higher than a car can hide, a clean rectangle will do
        let foot = j0((a[0] + a[1]) / 2 + i0);
        let clean = inside as f64 > 0.75 * cells as f64 && size[0] < 3.5 && size[1] < 3.5 && b[0] + low > foot + (2.5 / PIXEL) as usize;
        if (deep as f64) < if clean { 0.04 } else { 0.2 } * cells as f64 {
            continue;
        }
        // an opening at the ground wider than a gate is what stands in front of the wall
        if b[0] + low < foot + 4 && size[0] > 4.5 {
            continue;
        }
        out.push(Hole { i: [a[0] + i0, a[1] + i0], j: [b[0] + low, b[1] + low], depth: sum / hits as f64 });
    }
    // none over another
    out.sort_by_key(|o| std::cmp::Reverse((o.i[1] - o.i[0]) * (o.j[1] - o.j[0])));
    let mut kept: Vec<Hole> = vec![];
    for o in out {
        if kept.iter().all(|k| o.i[0] > k.i[1] || o.i[1] < k.i[0] || o.j[0] > k.j[1] || o.j[1] < k.j[0]) {
            kept.push(o);
        }
    }
    kept
}

struct Upper {
    x: f64,
    z: f64,
    ground: f64,
    height: f64,
    /// Where the clear run ends, above the ground.
    clear: f64,
    diameter: f64,
}

/// An upright, slim thing at a plan cell.
fn upright(cloud: &Cloud, bins: &Bins, r: &Raster, p: [f64; 2]) -> Option<Upper> {
    const SLICE: f64 = 0.25;
    const N: usize = 100;
    const CORE: f64 = 0.28;
    let g = r.ground_bilinear(p[0], p[1]);
    let pts: Vec<[f64; 3]> = bins
        .near(p, p, 1.2)
        .map(|i| cloud.pos[i as usize].map(|v| v as f64))
        .filter(|q| (q[0] - p[0]).hypot(q[2] - p[1]) < 1.1 && q[1] > g + 0.2)
        .collect();
    let mut slice: Vec<Vec<[f64; 2]>> = vec![vec![]; N];
    for q in &pts {
        let k = ((q[1] - g) / SLICE) as usize;
        if k < N {
            slice[k].push([q[0], q[2]]);
        }
    }
    // follow the core upwards and downwards from chest height: trunks lean
    let mut c = p;
    let mut good = [false; N];
    let mut filled = [false; N];
    let mut centre = [[0.0; 2]; N];
    for k in 1..N {
        let mean = |c: [f64; 2]| {
            let v: Vec<&[f64; 2]> = slice[k].iter().filter(|q| (q[0] - c[0]).hypot(q[1] - c[1]) < CORE).collect();
            let n = v.len().max(1) as f64;
            (v.len(), v.iter().fold([0.0; 2], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]))
        };
        let (n, m) = mean(c);
        centre[k] = c;
        if n < 3 {
            continue;
        }
        filled[k] = true;
        let ring = slice[k].iter().filter(|q| (0.36..0.8).contains(&(q[0] - m[0]).hypot(q[1] - m[1]))).count();
        if ring as f64 <= 0.2 * n as f64 {
            good[k] = true;
            c = [0.7 * c[0] + 0.3 * m[0], 0.7 * c[1] + 0.3 * m[1]];
            centre[k] = m;
        }
    }
    // the longest clear run, two unclear slices allowed
    let (mut best, mut from, mut last) = ((0usize, 0usize), None::<usize>, 0usize);
    for k in 1..N {
        if !good[k] {
            continue;
        }
        let start = match from {
            Some(s) if k - last <= 3 => s,
            _ => k,
        };
        from = Some(start);
        last = k;
        if k + 1 - start > best.1 - best.0 {
            best = (start, k + 1);
        }
    }
    let clear = (best.0..best.1).filter(|k| good[*k]).count();
    if clear < 7 || best.0 as f64 * SLICE > 2.2 {
        return None;
    }
    // slim: the points of the run stay near its own axis
    let mut axis: Vec<[f64; 2]> = (best.0..best.1).filter(|k| good[*k]).map(|k| centre[k]).collect();
    let n = axis.len();
    let base = axis[..n.min(8)].iter().fold([0.0; 2], |a, q| [a[0] + q[0] / n.min(8) as f64, a[1] + q[1] / n.min(8) as f64]);
    let lean = (axis[n - 1][0] - axis[0][0]).hypot(axis[n - 1][1] - axis[0][1]) / (n as f64 * SLICE);
    if lean > 0.2 {
        return None;
    }
    axis.clear();
    let mut top = best.1;
    let mut gap = 0;
    for k in best.1..N {
        if filled[k] {
            top = k + 1;
            gap = 0;
        } else {
            gap += 1;
            if gap > 3 {
                break;
            }
        }
    }
    // only the side towards the scanner shows: a circle through it, per slice
    let circles: Vec<([f64; 2], f64)> = (best.0..best.1.min(best.0 + 12))
        .filter(|k| good[*k])
        .filter_map(|k| circle(&slice[k].iter().copied().filter(|q| (q[0] - centre[k][0]).hypot(q[1] - centre[k][1]) < 0.45).collect::<Vec<_>>()))
        .filter(|(c, _)| (c[0] - base[0]).hypot(c[1] - base[1]) < 0.4)
        .collect();
    let mid = |f: fn(&([f64; 2], f64)) -> f64| median(&mut circles.iter().map(f).collect::<Vec<_>>());
    let (x, z, diameter) = if circles.is_empty() { (base[0], base[1], 0.1) } else { (mid(|c| c.0[0]), mid(|c| c.0[1]), 2.0 * mid(|c| c.1)) };
    Some(Upper { x, z, ground: g, height: top as f64 * SLICE, clear: best.1 as f64 * SLICE, diameter })
}

/// Centre and radius of the circle through points (Kasa), when they show enough of one.
fn circle(p: &[[f64; 2]]) -> Option<([f64; 2], f64)> {
    if p.len() < 6 {
        return None;
    }
    let n = p.len() as f64;
    let c = p.iter().fold([0.0; 2], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]);
    let (mut xx, mut xz, mut zz, mut xr, mut zr, mut rr) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for q in p {
        let (x, z) = (q[0] - c[0], q[1] - c[1]);
        let s = x * x + z * z;
        xx += x * x;
        xz += x * z;
        zz += z * z;
        xr += x * s;
        zr += z * s;
        rr += s;
    }
    let det = xx * zz - xz * xz;
    if det.abs() < 1e-12 {
        return None;
    }
    let (a, b) = ((xr * zz - zr * xz) / det / 2.0, (zr * xx - xr * xz) / det / 2.0);
    let radius = (a * a + b * b + rr / n).sqrt();
    (0.02..0.6).contains(&radius).then_some(([c[0] + a, c[1] + b], radius))
}

/// Facades, poles and trees of a street scan. Points at a facade become class 6, tree crowns 5.
pub fn find(cloud: &mut Cloud, r: &Raster) -> Street {
    let plan = Plan::new(cloud, r);
    let lines = lines(&plan, r);
    let mut coarse = vec![false; 0];
    let (cw, ch) = ((r.w as f64 * r.cell) as usize + 2, (r.h as f64 * r.cell) as usize + 2);
    coarse.resize(cw * ch, false);
    for c in &plan.cells {
        coarse[(c.p[1] - r.z0) as usize * cw + (c.p[0] - r.x0) as usize] = true;
    }
    let coarse = crate::extract::dilate(&coarse, cw, ch, 2);
    let bins = Bins::new(cloud, r, |i, j| i < cw && j < ch && coarse[j * cw + i]);
    let mut ground_points: BTreeMap<(i32, i32), u32> = BTreeMap::new();
    for (p, _) in cloud.pos.iter().zip(&cloud.class).filter(|(_, c)| **c == 2) {
        *ground_points.entry(((p[0] as f64 * 2.0).floor() as i32, (p[2] as f64 * 2.0).floor() as i32)).or_default() += 1;
    }
    let mut facades: Vec<Facade> = lines.par_iter().flat_map_iter(|l| facades(cloud, &bins, r, &ground_points, *l)).collect();
    facades.sort_by(|a, b| a.a[2].total_cmp(&b.a[2]).then(a.a[0].total_cmp(&b.a[0])));

    // the points of the facades
    let mark: Vec<u32> = facades
        .par_iter()
        .flat_map_iter(|f| {
            let l = Line { c: [f.a[0], f.a[2]], d: f.along(), t: [0.0, f.length()] };
            let cloud = &*cloud;
            let base = f.a[1].min(f.b[1]) + 0.2;
            bins.near(l.at(0.0), l.at(l.t[1]), BELONGS).filter(move |i| {
                let p = cloud.pos[*i as usize].map(|v| v as f64);
                let (u, v) = l.local([p[0], p[2]]);
                u >= -0.1 && u <= l.t[1] + 0.1 && v.abs() <= BELONGS && p[1] > base && p[1] <= f.top + 0.3
            })
        })
        .collect();
    for i in mark {
        cloud.class[i as usize] = 6;
    }

    // poles and trunks: upright cells that are not facade, the best of each half metre
    let beside = |p: [f64; 2]| {
        facades.iter().any(|f| {
            let l = Line { c: [f.a[0], f.a[2]], d: f.along(), t: [0.0, f.length()] };
            let (u, v) = l.local(p);
            u > -0.3 && u < l.t[1] + 0.3 && v < 0.3 && v > -3.0
        })
    };
    let mut found: Vec<(f64, Upper)> = plan.cells.par_iter().filter(|c| !beside(c.p)).filter_map(|c| upright(cloud, &bins, r, c.p).map(|u| (c.n, u))).collect();
    found.sort_by(|a, b| b.1.height.total_cmp(&a.1.height).then(b.0.total_cmp(&a.0)).then(a.1.x.total_cmp(&b.1.x)));
    let mut kept: Vec<Upper> = vec![];
    for (_, u) in found {
        if u.height >= 2.2 && !beside([u.x, u.z]) && kept.iter().all(|k| (k.x - u.x).hypot(k.z - u.z) > 0.7) {
            kept.push(u);
        }
    }
    // crowns: half-metre voxels around each, to the nearest
    const CROWN: f64 = 5.0;
    let mut owner: BTreeMap<[i32; 3], (u32, f64)> = BTreeMap::new();
    let mut of: Vec<(u32, u32)> = vec![];
    for (k, u) in kept.iter().enumerate() {
        for i in bins.near([u.x, u.z], [u.x, u.z], CROWN) {
            let p = cloud.pos[i as usize].map(|v| v as f64);
            let d = (p[0] - u.x).hypot(p[2] - u.z);
            if cloud.class[i as usize] == 6 || d > CROWN || p[1] < u.ground + 2.2 {
                continue;
            }
            let e = owner.entry(p.map(|v| (v * 2.0).floor() as i32)).or_insert((k as u32, f64::MAX));
            if d < e.1 {
                *e = (k as u32, d);
            }
            of.push((i, 0));
        }
    }
    let mut crowns: Vec<Vec<(f64, f64, usize, bool)>> = vec![vec![]; kept.len()];
    for (v, (k, _)) in &owner {
        let u = &kept[*k as usize];
        let c = v.map(|v| (v as f64 + 0.5) / 2.0);
        crowns[*k as usize].push(((c[0] - u.x).hypot(c[2] - u.z), c[1] - u.ground, ((c[2] - u.z).atan2(c[0] - u.x) / std::f64::consts::FRAC_PI_4 + 8.0) as usize % 8, plan.around([c[0], c[2]], 0.15, r).any(|i| plan.cells[i as usize].dir != [0.0; 2])));
    }
    let mut s = Street { facades, ..Default::default() };
    let mut is_tree = vec![false; kept.len()];
    for (k, u) in kept.iter().enumerate() {
        // voxels well off the axis: a crown has many, an arm or a sign a few
        let crown = &mut crowns[k];
        let wide = crown.iter().filter(|c| c.0 > 0.7).count();
        // and all round: a house wall behind a sign is on one side
        let sides = (0..8).filter(|k| crown.iter().filter(|c| c.2 == *k && (0.7..3.0).contains(&c.0)).count() >= 3).count();
        // a thin post clear to lamp height stands beside the tree, not under it
        let post = u.clear >= 5.0 && u.diameter < 0.14;
        if wide >= 60 && sides >= 6 && !post {
            // the corner of a house that was not modelled: its points lie on lines in plan
            let walls = crown.iter().filter(|c| c.3).count();
            if walls * 100 > crown.len() * 35 {
                continue;
            }
            is_tree[k] = true;
            crown.sort_by(|a, b| a.0.total_cmp(&b.0));
            let radius = crown[crown.len() * 85 / 100].0.max(0.8);
            let mut y: Vec<f64> = crown.iter().map(|c| c.1).collect();
            y.sort_by(f64::total_cmp);
            let height = y[(y.len() * 98 / 100).min(y.len() - 1)] + 0.25;
            s.trees.push(Tree { x: u.x, z: u.z, ground: u.ground, height, crown_radius: radius, crown_base: y[y.len() / 20].min(height * 0.7), conifer: false });
            s.trunks.push(u.diameter);
        } else {
            s.poles.push(Pole { x: u.x, z: u.z, ground: u.ground, height: u.height, diameter: u.diameter });
        }
    }
    for (i, _) in of {
        let v = cloud.pos[i as usize].map(|v| (v as f64 * 2.0).floor() as i32);
        if is_tree[owner[&v].0 as usize] {
            cloud.class[i as usize] = 5;
        }
    }
    let openings: usize = s.facades.iter().map(|f| f.openings.len()).sum();
    let length: f64 = s.facades.iter().map(Facade::length).sum();
    eprintln!("street: {} facades and walls, {length:.0} m long, {openings} openings; {} poles, {} trees", s.facades.len(), s.poles.len(), s.trees.len());
    s
}

// ---------------------------------------------------------------------------------------------
// Models

/// The front of a facade as triangles, openings left out: positions and indices.
fn front(f: &Facade) -> (Vec<[f64; 3]>, Vec<u32>) {
    let (d, l) = (f.along(), f.length());
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    let mut us = vec![0.0, round(l)];
    let mut ys = vec![round(f.top)];
    for o in &f.openings {
        us.extend(o.u.map(round));
        ys.push(round(o.y[1]));
        if !o.door {
            ys.push(round(o.y[0]));
        }
    }
    for v in [&mut us, &mut ys] {
        v.sort_by(f64::total_cmp);
        v.dedup();
    }
    let foot = |u: f64| f.a[1] + (f.b[1] - f.a[1]) * u / l;
    // row 0 follows the ground
    let rows = ys.len() + 1;
    let mut pos = vec![];
    for u in &us {
        for j in 0..rows {
            pos.push([f.a[0] + u * d[0], if j == 0 { foot(*u) } else { ys[j - 1] }, f.a[2] + u * d[1]]);
        }
    }
    let mut idx = vec![];
    for i in 0..us.len() - 1 {
        for j in 0..rows - 1 {
            let u = (us[i] + us[i + 1]) / 2.0;
            let y = if j == 0 { ys[0] - 0.01 } else { (ys[j - 1] + ys[j]) / 2.0 };
            let open = |o: &Opening| u > o.u[0] && u < o.u[1] && y < o.y[1] && (o.door || y > o.y[0]);
            if f.openings.iter().any(open) {
                continue;
            }
            let k = |i: usize, j: usize| (i * rows + j) as u32;
            idx.extend([k(i, j), k(i + 1, j), k(i + 1, j + 1), k(i, j), k(i + 1, j + 1), k(i, j + 1)]);
        }
    }
    (pos, idx)
}

fn pole_mesh(p: &Pole) -> (Vec<[f64; 3]>, Vec<[f32; 3]>, Vec<u32>) {
    const N: u32 = 10;
    let r = p.diameter / 2.0;
    let (mut pos, mut nrm, mut idx) = (vec![], vec![], vec![]);
    for k in 0..N {
        let (s, c) = (k as f64 * std::f64::consts::TAU / N as f64).sin_cos();
        for y in [p.ground, p.ground + p.height] {
            pos.push([p.x + r * c, y, p.z + r * s]);
            nrm.push([c as f32, 0.0, s as f32]);
        }
        let (a, b) = (2 * k, 2 * ((k + 1) % N));
        idx.extend([a, a + 1, b, b, a + 1, b + 1]);
    }
    let top = pos.len() as u32;
    pos.push([p.x, p.ground + p.height, p.z]);
    nrm.push([0.0, 1.0, 0.0]);
    for k in 0..N {
        idx.extend([top, 2 * ((k + 1) % N) + 1, 2 * k + 1]);
    }
    (pos, nrm, idx)
}

fn text(name: &str, v: Vec<String>) -> Column {
    Column { name: name.into(), values: ColumnValues::Str(v.into_iter().map(Some).collect()) }
}
fn number(name: &str, v: impl Iterator<Item = f64>) -> Column {
    Column { name: name.into(), values: ColumnValues::F64(v.map(|v| Some((v * 1000.0).round() / 1000.0)).collect()) }
}
fn whole(name: &str, v: impl Iterator<Item = i64>) -> Column {
    Column { name: name.into(), values: ColumnValues::I64(v.map(Some).collect()) }
}

pub(crate) fn plain(name: &str, c: [f32; 3]) -> Material {
    Material { name: name.into(), base_color: [c[0], c[1], c[2], 1.0], metallic: 0.0, roughness: 0.9, emissive: [0.0; 3], alpha_mode: AlphaMode::Opaque, alpha_cutoff: 0.5, double_sided: true, base_color_tex: None, normal_tex: None, metal_rough_tex: None, emissive_tex: None }
}

/// The photos on the walls of the houses and on the facades that stand alone.
#[derive(Default)]
pub struct Skin {
    pub panels: Vec<Panel>,
    pub photos: Vec<Option<Photo>>,
    /// Panel of each facade that stands alone.
    alone: BTreeMap<usize, usize>,
}

impl Skin {
    /// Place in the atlas of a point on a panel.
    pub fn uv(&self, atlas: &Atlas, k: usize, p: [f64; 3]) -> [f32; 2] {
        let (q, f) = (&self.panels[k], self.photos[k].as_ref().unwrap());
        let u = (p[0] - q.a[0]) * q.d[0] + (p[2] - q.a[1]) * q.d[1];
        let px = crate::photos::PX;
        atlas.uv(k, (u / px).clamp(0.0, f.w as f64), ((q.y[1] - p[1]) / px).clamp(0.0, f.h as f64))
    }
}

pub fn skin(views: &[View], s: &Street, city: &mut Houses, cloud: &Cloud, obstacles: &Obstacles) -> Skin {
    let mut panels = city.panels(s);
    let mut alone = BTreeMap::new();
    for (i, f) in s.facades.iter().enumerate().filter(|(i, _)| !city.used.contains(i)) {
        alone.insert(i, panels.len());
        let y = [f.a[1].min(f.b[1]), f.top];
        let holes = f.openings.iter().map(|o| [o.u[0], o.u[1], o.y[0], o.y[1]]).collect();
        panels.push(Panel { a: [f.a[0], f.a[2]], d: f.along(), length: f.length(), y, cover: vec![[0.0, f.length(), y[0], y[1]]], holes, shape: vec![[[0.0, f.a[1]], [f.length(), f.b[1]], [f.length(), f.top]], [[0.0, f.a[1]], [f.length(), f.top], [0.0, f.top]]], measured: Some(f.top) });
    }
    let photos = crate::photos::lay(views, &panels, obstacles, cloud);
    let area = |k: usize| panels[k].cover.iter().map(|c| (c[1] - c[0]) * (c[3] - c[2])).sum::<f64>();
    let shown: Vec<(usize, &Photo)> = photos.iter().enumerate().filter_map(|(k, p)| p.as_ref().map(|p| (k, p))).collect();
    let total: f64 = shown.iter().map(|(k, _)| area(*k)).sum();
    eprintln!(
        "photos: laid on {} of {} walls, {} of {} facades that stand alone; {:.0} % of their area is seen, the rest is filled from beside it; {:.0} million texels",
        shown.iter().filter(|(k, _)| *k < panels.len() - alone.len()).count(),
        panels.len() - alone.len(),
        shown.iter().filter(|(k, _)| *k >= panels.len() - alone.len()).count(),
        alone.len(),
        100.0 * shown.iter().map(|(k, p)| area(*k) * p.shown).sum::<f64>() / total.max(1e-9),
        shown.iter().map(|(_, p)| p.w * p.h).sum::<usize>() as f64 / 1e6
    );
    let mut misses: Vec<f32> = shown.iter().flat_map(|(_, p)| p.misses.iter().copied()).collect();
    if !misses.is_empty() {
        misses.sort_unstable_by(f32::total_cmp);
        let at = |q: f64| misses[((misses.len() - 1) as f64 * q) as usize];
        eprintln!(
            "relief: {:.2} million triangles; scan points from it: median {:.3} m, 90 % within {:.3} m, {:.0} % within 5 cm",
            shown.iter().map(|(_, p)| p.surface.1.len() / 3).sum::<usize>() as f64 / 1e6,
            at(0.5),
            at(0.9),
            100.0 * misses.partition_point(|v| *v < 0.05) as f64 / misses.len() as f64
        );
    }
    Skin { panels, photos, alone }
}

/// The photo's material, drawn as it is: it has the daylight in it already.
pub(crate) fn photo_material() -> Material {
    Material { base_color_tex: Some(0), ..plain("photo", [1.0; 3]) }
}

/// Of walls that are there but not drawn: viewers drop what is below the cutoff.
fn hidden() -> Material {
    Material { base_color: [1.0, 1.0, 1.0, 0.0], alpha_mode: AlphaMode::Mask, ..plain("hidden", [1.0; 3]) }
}

/// Tiles of the facades (layer "buildings", so that everything that handles scanned buildings
/// handles them) and the poles (layer "poles"), one per 64 m.
///
/// Facades that became part of a closed building (`city`) are left to it.
///
/// Where photos lie on them, a tile shows the walls with their relief (layer "relief"). The flat
/// walls stay in "buildings", undrawn, for everything that works with closed buildings. Its parent,
/// for the distance, draws those, with pictures five times coarser.
pub fn tiles(s: &Street, city: &Houses, skin: &Skin, out: &Output) -> Result<Vec<TileNode>> {
    const SIZE: f64 = 64.0;
    let mut squares: std::collections::BTreeMap<(i32, i32), [Vec<usize>; 3]> = Default::default();
    let square = |x: f64, z: f64| ((x / SIZE).floor() as i32, (z / SIZE).floor() as i32);
    for (i, f) in s.facades.iter().enumerate().filter(|(i, _)| !city.used.contains(i)) {
        squares.entry(square((f.a[0] + f.b[0]) / 2.0, (f.a[2] + f.b[2]) / 2.0)).or_default()[0].push(i);
    }
    for (i, p) in s.poles.iter().enumerate() {
        squares.entry(square(p.x, p.z)).or_default()[1].push(i);
    }
    for (i, h) in city.houses.iter().enumerate() {
        let k = h.pos.len() as f64;
        let c = h.pos.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / k, a[1] + p[2] / k]);
        squares.entry(square(c[0], c[1])).or_default()[2].push(i);
    }
    let mut nodes = vec![];
    for (n, [fs, ps, hs]) in squares.values().enumerate() {
        let mut layers = vec![];
        let mut bounds = Bounds::EMPTY;
        let shown = |k: &usize| skin.photos.get(*k).is_some_and(Option::is_some);
        let atlas = |mut which: Vec<usize>| {
            which.sort_unstable();
            which.dedup();
            (!which.is_empty()).then(|| Atlas::new(&skin.photos, &which))
        };
        let of_houses = atlas(hs.iter().flat_map(|&i| city.houses[i].panels_used()).filter(shown).collect());
        let alone = |i: &usize| skin.alone.get(i).copied().filter(shown);
        let of_facades = atlas(fs.iter().filter_map(alone).collect());
        if !hs.is_empty() {
            let hs: Vec<&House> = hs.iter().map(|&i| &city.houses[i]).collect();
            let m = houses_mesh(&hs, city, skin, of_houses.as_ref());
            bounds.union(&m.bounds());
            layers.push(Layer::Mesh(m.to_layer("buildings")));
            if let Some(m) = crate::city::panes(&hs, skin) {
                bounds.union(&m.bounds());
                layers.push(Layer::Mesh(m.to_layer("openings")));
            }
            if let Some(m) = city.aerial.as_ref().and_then(|photo| roofs(&hs, photo)) {
                layers.push(Layer::Mesh(m.to_layer("relief")));
            }
        }
        if !fs.is_empty() {
            let mut m = MeshData { materials: vec![plain("facade", [1.0; 3])], ..Default::default() };
            if let Some(a) = &of_facades {
                m.materials.push(photo_material());
                m.textures = vec![a.texture(1)];
            }
            for (row, &i) in fs.iter().enumerate() {
                let f = &s.facades[i];
                let o = f.outward();
                if let (Some(k), Some(a)) = (alone(&i), &of_facades) {
                    let (pos, idx) = front(f);
                    let uv: Vec<[f32; 2]> = pos.iter().map(|p| skin.uv(a, k, *p)).collect();
                    m.push(1, &pos, Some(&vec![[o[0] as f32, 0.0, o[1] as f32]; pos.len()]), Some(&uv), Some(&vec![[255; 4]; pos.len()]), Some(row as u32), &idx);
                    continue;
                }
                let (pos, idx) = front(f);
                // 255: plain, no painted windows
                let c = [f.colour[0], f.colour[1], f.colour[2], 255];
                m.push(0, &pos, Some(&vec![[o[0] as f32, 0.0, o[1] as f32]; pos.len()]), None, Some(&vec![c; pos.len()]), Some(row as u32), &idx);
            }
            let each = || fs.iter().map(|&i| &s.facades[i]);
            m.features = FeatureTable {
                count: fs.len(),
                columns: vec![
                    whole("building_id", fs.iter().map(|&i| i as i64)),
                    text("class", each().map(|f| f.kind().into()).collect()),
                    number("height", each().map(Facade::height)),
                    number("length", each().map(Facade::length)),
                    whole("windows", each().map(|f| f.openings.iter().filter(|o| !o.door).count() as i64)),
                    whole("doors", each().map(|f| f.openings.iter().filter(|o| o.door).count() as i64)),
                    number("seen_share", each().map(|f| f.seen)),
                    number("plane_rmse_m", each().map(|f| f.rmse)),
                    text("photo_walls", fs.iter().map(|i| alone(i).map_or("[]".into(), |k| {
                        let (f, c) = (&s.facades[*i], skin.photos[k].as_ref().unwrap().colour);
                        json!([[f.a[0], f.a[2], f.b[0], f.b[2], c[0] as f64, c[1] as f64, c[2] as f64]]).to_string()
                    })).collect()),
                    number("photo_share", fs.iter().map(|i| alone(i).map_or(0.0, |k| skin.photos[k].as_ref().unwrap().shown))),
                ],
            };
            let l = m.to_layer("buildings");
            bounds.union(&m.bounds());
            layers.push(Layer::Mesh(l));
            let shown: Vec<(&Facade, usize)> = fs.iter().filter_map(|i| alone(i).map(|k| (&s.facades[*i], k))).collect();
            if let Some(m) = windows(&shown, skin) {
                layers.push(Layer::Mesh(m.to_layer("openings")));
            }
        }
        if !ps.is_empty() {
            let mut m = MeshData { materials: vec![plain("pole", [0.42, 0.44, 0.46])], ..Default::default() };
            for (row, &i) in ps.iter().enumerate() {
                let (pos, nrm, idx) = pole_mesh(&s.poles[i]);
                m.push(0, &pos, Some(&nrm), None, None, Some(row as u32), &idx);
            }
            let each = || ps.iter().map(|&i| &s.poles[i]);
            m.features = FeatureTable {
                count: ps.len(),
                columns: vec![
                    whole("pole_id", ps.iter().map(|&i| i as i64)),
                    text("class", ps.iter().map(|_| "pole".into()).collect()),
                    number("height", each().map(|p| p.height)),
                    number("diameter", each().map(|p| p.diameter)),
                    number("x", each().map(|p| p.x)),
                    number("ground", each().map(|p| p.ground)),
                    number("z", each().map(|p| p.z)),
                ],
            };
            let l = m.to_layer("poles");
            bounds.union(&m.bounds());
            layers.push(Layer::Mesh(l));
        }
        let pictures: Vec<Option<Atlas>> = [(of_houses, hs.is_empty()), (of_facades, fs.is_empty())].into_iter().filter(|p| !p.1).map(|p| p.0).collect();
        let coarse = pictures.iter().any(Option::is_some).then(|| {
            let mut coarse = layers.clone();
            let mut mine = pictures.iter();
            for l in &mut coarse {
                if let Layer::Mesh(m) = l {
                    if m.name == "buildings" {
                        if let Some(Some(a)) = mine.next() {
                            m.textures = vec![a.texture(COARSE)];
                        }
                    }
                }
            }
            // close by: the relief instead of the flat photo walls and the panes in them
            layers.retain(|l| !matches!(l, Layer::Mesh(m) if m.name == "openings" && m.materials[0].name == "photo"));
            for l in &mut layers {
                if let Layer::Mesh(m) = l {
                    if m.name == "buildings" {
                        m.materials.iter_mut().filter(|m| m.name == "photo").for_each(|m| *m = hidden());
                        m.textures.clear();
                    }
                }
            }
            for a in pictures.iter().flatten() {
                let mut which: Vec<usize> = a.at.keys().copied().collect();
                which.sort_unstable();
                let mut m = MeshData { materials: vec![photo_material()], textures: vec![a.texture(1)], ..Default::default() };
                for k in which {
                    let (pos, idx) = &skin.photos[k].as_ref().unwrap().surface;
                    let o = skin.panels[k].outward();
                    let uv: Vec<[f32; 2]> = pos.iter().map(|p| skin.uv(a, k, *p)).collect();
                    m.push(0, pos, Some(&vec![[o[0] as f32, 0.0, o[1] as f32]; pos.len()]), Some(&uv), None, None, idx);
                }
                bounds.union(&m.bounds());
                layers.push(Layer::Mesh(m.to_layer("relief")));
            }
            coarse
        });
        let content = out.write(&format!("f{n}"), &Tile { layers, engineering: None })?;
        let mut node = TileNode { bounds, error: 0.0, refine: Refine::Replace, content: Some(content), children: vec![] };
        if let Some(layers) = coarse {
            let content = out.write(&format!("f{n}far"), &Tile { layers, engineering: None })?;
            // viewers refine at 16 pixels of error: here when a texel is about one
            node = TileNode { bounds, error: 16.0 * COARSE as f64 * crate::photos::PX, refine: Refine::Replace, content: Some(content), children: vec![node] };
        }
        nodes.push(node);
    }
    Ok(nodes)
}

/// What the photos show in the openings of facades that stand alone: the facades have holes there.
fn windows(facades: &[(&Facade, usize)], skin: &Skin) -> Option<MeshData> {
    let px = crate::photos::PX;
    let (mut parts, mut quads) = (vec![], vec![]);
    for (f, k) in facades {
        let (q, p) = (&skin.panels[*k], skin.photos[*k].as_ref().unwrap());
        for o in &f.openings {
            let foot = f.a[1] + (f.b[1] - f.a[1]) * (o.u[0] + o.u[1]) / 2.0 / f.length();
            let y = [if o.door { foot } else { o.y[0] }, o.y[1]];
            let at = |v: f64| (v / px).round().max(0.0) as usize;
            let (x, t) = ([at(o.u[0]), at(o.u[1])], [at(q.y[1] - y[1]), at(q.y[1] - y[0])]);
            if x[1] > x[0] && t[1] > t[0] && x[0] < p.w && t[0] < p.h {
                parts.push(Some(p.part(x, t)));
                let d = f.along();
                let on = |u: f64, y: f64| [f.a[0] + u * d[0], y, f.a[2] + u * d[1]];
                quads.push((f.outward(), [on(o.u[0], y[0]), on(o.u[1], y[0]), on(o.u[1], y[1]), on(o.u[0], y[1])]));
            }
        }
    }
    if parts.is_empty() {
        return None;
    }
    let atlas = Atlas::new(&parts, &(0..parts.len()).collect::<Vec<_>>());
    let mut m = MeshData { materials: vec![photo_material()], textures: vec![atlas.texture(1)], ..Default::default() };
    for (i, (n, at)) in quads.iter().enumerate() {
        let (w, h) = parts[i].as_ref().map(|p| (p.w as f64, p.h as f64)).unwrap();
        let uv = [[0.0, h], [w, h], [w, 0.0], [0.0, 0.0]].map(|c| atlas.uv(i, c[0], c[1]));
        m.push(0, at, Some(&[[n[0] as f32, 0.0, n[1] as f32]; 4]), Some(&uv), Some(&[[255; 4]; 4]), None, &[0, 1, 2, 0, 2, 3]);
    }
    Some(m)
}

/// The roofs of houses as an aerial photo shows them.
fn roofs(hs: &[&House], photo: &crate::appearance::Ortho) -> Option<MeshData> {
    let mut b = Bounds::EMPTY;
    hs.iter().flat_map(|h| &h.pos).for_each(|p| b.add(*p));
    let range = |lo: f64, hi: f64, start: f64, size: usize| {
        let at = |v: f64| ((v - start) / photo.px).max(0.0) as usize;
        (at(lo - 1.0).min(size), (at(hi + 1.0) + 1).min(size))
    };
    let ((i0, i1), (j0, j1)) = (range(b.min[0], b.max[0], photo.x0, photo.w), range(b.min[2], b.max[2], photo.z0, photo.h));
    if i1 <= i0 || j1 <= j0 {
        return None;
    }
    let rgb: Vec<u8> = (j0..j1).flat_map(|j| &photo.rgb[j * photo.w + i0..j * photo.w + i1]).flat_map(|c| if c[0].is_nan() { [132, 92, 78] } else { c.map(|v| (v * 255.0).round() as u8) }).collect();
    let (w, h) = (i1 - i0, j1 - j0);
    let mut m = MeshData { materials: vec![photo_material()], textures: vec![crate::appearance::jpeg(&rgb, w, h, 85, 33071)], ..Default::default() };
    let at = [photo.x0 + i0 as f64 * photo.px, photo.z0 + j0 as f64 * photo.px, w as f64 * photo.px, h as f64 * photo.px];
    hs.iter().for_each(|h| h.add_roof(&mut m, at));
    (!m.pos.is_empty()).then_some(m)
}

/// Closed buildings with what was measured of them and what the city says.
fn houses_mesh(hs: &[&House], city: &Houses, skin: &Skin, atlas: Option<&Atlas>) -> MeshData {
    let mut m = MeshData { materials: vec![plain("building", [1.0; 3])], ..Default::default() };
    if let Some(a) = atlas {
        m.materials.push(photo_material());
        m.textures = vec![a.texture(1)];
    }
    // the aerial photo is drawn instead of the roofs
    let roofs = if city.aerial.is_some() { m.materials.len() as u32 } else { 0 };
    if roofs > 0 {
        m.materials.push(hidden());
    }
    for (row, h) in hs.iter().enumerate() {
        h.add_to(&mut m, row as u32, &city.colours, skin, atlas, roofs);
    }
    let each = || hs.iter();
    let moved = |h: &House| median(&mut h.measured.iter().map(|w| w.offset).collect::<Vec<_>>());
    m.features = FeatureTable {
        count: hs.len(),
        columns: vec![
            whole("building_id", each().map(|h| h.id.parse().unwrap_or(0))),
            text("class", each().map(|_| "building".into()).collect()),
            number("height", each().map(|h| h.top - h.base)),
            text("outline_source", each().map(|h| if h.fitted { "city model, moved onto the scanned facades" } else { "city model" }.into()).collect()),
            text("height_source", each().map(|h| if h.roof_share > 0.0 { "city model and its roof model" } else { "city model; roofs drawn flat" }.into()).collect()),
            number("roof_shape_share", each().map(|h| h.roof_share)),
            text("roof_colour_source", each().map(|_| if city.painted { "aerial photo, median per roof plane" } else { "none" }.into()).collect()),
            number("photo_share", each().map(|h| h.photo_share(skin))),
            number("walls_measured_share", each().map(|h| h.measured_share)),
            number("moved_from_city_m", each().map(|h| moved(h))),
            number("scan_top_minus_city_m", each().map(|h| h.top_difference)),
            whole("windows", each().map(|h| h.cuts.iter().filter(|c| !c.door).count() as i64)),
            whole("doors", each().map(|h| h.cuts.iter().filter(|c| c.door).count() as i64)),
            text("scan_walls", each().map(|h| h.walls_json()).collect()),
            text("photo_walls", each().map(|h| h.photos_json(skin)).collect()),
            text("scan_openings", each().map(|h| h.openings_json()).collect()),
        ],
    };
    m
}

/// GeoJSON features: facades as lines along their foot, poles and trees as points.
pub fn geojson(s: &Street, place: impl Fn(f64, f64) -> Value) -> [Value; 2] {
    let r = |v: f64| (v * 100.0).round() / 100.0;
    let facades: Vec<Value> = s
        .facades
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let openings: Vec<Value> = f
                .openings
                .iter()
                .map(|o| json!({ "kind": if o.door { "door" } else { "window" }, "left": r(o.u[0]), "right": r(o.u[1]), "bottom": r(o.y[0] - f.a[1]), "top": r(o.y[1] - f.a[1]), "depth": r(o.depth) }))
                .collect();
            json!({ "type": "Feature", "id": i, "geometry": { "type": "LineString", "coordinates": [place(f.a[0], f.a[2]), place(f.b[0], f.b[2])] },
                "properties": { "facade_id": i, "kind": f.kind(), "length": r(f.length()), "height": r(f.height()), "ground": r(f.a[1]), "openings": openings, "seen_share": r(f.seen), "flat_share": r(f.flat), "plane_rmse_m": (f.rmse * 1000.0).round() / 1000.0, "source": "lidar" } })
        })
        .collect();
    let poles: Vec<Value> = s
        .poles
        .iter()
        .enumerate()
        .map(|(i, p)| json!({ "type": "Feature", "id": i, "geometry": { "type": "Point", "coordinates": place(p.x, p.z) }, "properties": { "pole_id": i, "height": r(p.height), "diameter": r(p.diameter), "source": "lidar" } }))
        .collect();
    [json!({ "type": "FeatureCollection", "features": facades }), json!({ "type": "FeatureCollection", "features": poles })]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(k: usize) -> f32 {
        let x = (k as u64 ^ 0x5bd1_e995).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        ((x ^ (x >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    }

    /// A street along x: a facade 20 m long and 9 m high at z = -5 with two windows and a door,
    /// a car-sized shadow on it, a lamp post, a tree.
    fn scene() -> Cloud {
        let mut c = Cloud::default();
        let mut n = 0;
        let mut add = |p: [f32; 3], class: u8| {
            n += 1;
            c.pos.push([p[0] + 0.02 * noise(3 * n), p[1] + 0.02 * noise(3 * n + 1), p[2] + 0.02 * noise(3 * n + 2)]);
            c.class.push(class);
            c.intensity.push(0);
        };
        for i in 0..600 {
            for j in 0..250 {
                add([i as f32 * 0.05, 1.0, j as f32 * 0.04 - 5.0], 2);
            }
        }
        let holes = [(4.0, 5.2, 3.0, 4.5), (10.0, 11.5, 5.0, 6.4), (15.0, 16.0, 1.0, 3.2)];
        for i in 0..500 {
            for j in 0..225 {
                let (x, y) = (5.0 + i as f32 * 0.04, 1.0 + j as f32 * 0.04);
                let u = x - 5.0;
                if (7.0..9.5).contains(&u) && y < 2.2 {
                    continue; // hidden by a car: nothing on the wall, nothing behind it
                }
                let deep = holes.iter().any(|h| u > h.0 && u < h.1 && y > h.2 && y < h.3);
                add([x, y, if deep { -5.25 } else { -5.0 }], 1);
            }
        }
        for j in 0..300 {
            for k in 0..8 {
                let a = k as f32 * 0.5;
                add([12.0 + 0.08 * a.cos(), 1.0 + j as f32 * 0.02, 1.0 + 0.08 * a.sin()], 1);
                if j < 150 {
                    add([20.0 + 0.15 * a.cos(), 1.0 + j as f32 * 0.02, 1.0 + 0.15 * a.sin()], 1);
                }
            }
        }
        for k in 0..20000 {
            let p = [noise(5 * k), noise(5 * k + 1), noise(5 * k + 2)];
            if p.iter().map(|v| v * v).sum::<f32>() < 0.25 {
                add([20.0 + 5.0 * p[0], 5.5 + 4.0 * p[1], 1.0 + 5.0 * p[2]], 1);
            }
        }
        c
    }

    #[test]
    fn a_facade_with_its_openings_a_pole_and_a_tree() {
        let mut c = scene();
        let r = crate::lidar::rasterize(&c, 0.25);
        let s = find(&mut c, &r);
        assert_eq!((s.facades.len(), s.poles.len(), s.trees.len()), (1, 1, 1), "{:?} {:?} {:?}", s.facades, s.poles, s.trees);
        let f = &s.facades[0];
        assert!((f.length() - 20.0).abs() < 0.3 && (f.height() - 9.0).abs() < 0.2, "{} {}", f.length(), f.height());
        assert!((f.a[2] + 5.0).abs() < 0.02 && f.outward()[1] > 0.99, "towards the street: {f:?}");
        assert_eq!(f.openings.len(), 3, "two windows and a door, not the car's shadow: {:?}", f.openings);
        assert_eq!(f.openings.iter().filter(|o| o.door).count(), 1);
        let w = f.openings.iter().find(|o| !o.door && o.y[1] > 6.0).unwrap();
        // seen from the street the facade runs along +x here
        assert!((w.u[0] - 10.0).abs() < 0.2 && (w.u[1] - 11.5).abs() < 0.2 && (w.y[0] - 5.0).abs() < 0.2 && (w.y[1] - 6.4).abs() < 0.2, "{w:?}");
        assert!((w.depth - 0.25).abs() < 0.05);
        let p = &s.poles[0];
        assert!((p.x - 12.0).hypot(p.z - 1.0) < 0.1 && (p.height - 6.0).abs() < 0.3 && (p.diameter - 0.16).abs() < 0.04, "{p:?}");
        assert!((s.trees[0].x - 20.0).hypot(s.trees[0].z - 1.0) < 0.2 && (s.trunks[0] - 0.3).abs() < 0.06);
        assert!(c.class.contains(&6) && c.class.contains(&5));
        let (pos, idx) = front(f);
        let area: f64 = idx
            .chunks(3)
            .map(|t| {
                let [a, b, d] = [0, 1, 2].map(|k| pos[t[k] as usize]);
                let n = crate::mesh::cross(crate::mesh::sub(b, a), crate::mesh::sub(d, a));
                assert!(n[2] > 0.0, "faces the street");
                n[2] as f64 / 2.0
            })
            .sum();
        let open: f64 = f.openings.iter().map(|o| (o.u[1] - o.u[0]) * (o.y[1] - o.y[0])).sum();
        assert!((area - (f.length() * f.height() - open)).abs() < 0.05, "{area}");
    }

    #[test]
    fn levels_split_at_a_step_only() {
        let mut v = vec![9.0; 40];
        v.extend(vec![12.0; 30]);
        v[10] = 9.3;
        assert_eq!(levels(&v, 4.0, 7), vec![(0, 40), (40, 70)]);
    }
}
