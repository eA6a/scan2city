//! Ground for clouds whose points carry no classes (most mobile-mapping and drone scans), and
//! whether a cloud was scanned from the street or from the air.
//!
//! Ground: the lowest supported height per cell, then openings with growing windows (the simple
//! morphological filter of Pingel et al. 2013): what stands out by more than the slope allows is
//! an object. Points within `TOLERANCE` of the surface left over become class 2.

use crate::lidar::Cloud;
use rayon::prelude::*;

const CELL: f64 = 0.5;
/// Steepest ground (rise over run).
const SLOPE: f64 = 0.15;
/// Half the widest object that can be told from ground, metres.
const RADIUS: f64 = 18.0;
const TOLERANCE: f32 = 0.12;
/// How many cells the surface is carried beyond ground cells; no point further out is ground.
const REACH: usize = 4;

struct Grid {
    x0: f32,
    z0: f32,
    w: usize,
    h: usize,
}

impl Grid {
    fn over(cloud: &Cloud) -> Grid {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &cloud.pos {
            lo = [lo[0].min(p[0]), lo[1].min(p[2])];
            hi = [hi[0].max(p[0]), hi[1].max(p[2])];
        }
        let n = |k: usize| ((hi[k] - lo[k]) as f64 / CELL) as usize + 1;
        Grid { x0: lo[0], z0: lo[1], w: n(0), h: n(1) }
    }
    fn at(&self, p: [f32; 3]) -> usize {
        let i = (((p[0] - self.x0) as f64 / CELL) as usize).min(self.w - 1);
        let j = (((p[2] - self.z0) as f64 / CELL) as usize).min(self.h - 1);
        j * self.w + i
    }
}

/// Sets class 2 on the ground points of a cloud without classes; returns how many.
pub fn classify(cloud: &mut Cloud) -> usize {
    const K: usize = 5;
    if cloud.pos.is_empty() {
        return 0;
    }
    let g = Grid::over(cloud);
    let n = g.w * g.h;
    // the K lowest heights per cell: one reflection below the road must not become the road
    let mut low = vec![[f32::INFINITY; K]; n];
    for p in &cloud.pos {
        let c = &mut low[g.at(*p)];
        if p[1] < c[K - 1] {
            c[K - 1] = p[1];
            let mut i = K - 1;
            while i > 0 && c[i] < c[i - 1] {
                c.swap(i, i - 1);
                i -= 1;
            }
        }
    }
    let mut z: Vec<f32> = low
        .par_iter()
        .map(|c| match c.iter().filter(|v| v.is_finite()).count() {
            0 => f32::NAN,
            K => (0..K - 2).find(|&i| c[i + 2] - c[i] < 0.2).map_or(c[0], |i| c[i]),
            _ => c[0],
        })
        .collect();
    drop(low);
    // pits: well below the middle of the cells around them
    let pits: Vec<usize> = (0..n)
        .into_par_iter()
        .filter(|&k| !z[k].is_nan())
        .filter(|&k| {
            let mut near: Vec<f32> = around(k, 3, g.w, g.h).map(|q| z[q]).filter(|v| !v.is_nan()).collect();
            let m = near.len() / 2;
            near.len() > 8 && *near.select_nth_unstable_by(m, f32::total_cmp).1 - z[k] > 0.6
        })
        .collect();
    for k in pits {
        z[k] = f32::NAN;
    }

    let mut object = vec![false; n];
    let mut last = z.clone();
    let most = (RADIUS / CELL) as usize;
    let mut r = 1usize;
    loop {
        let opened = slide(&slide(&last, g.w, g.h, r, false), g.w, g.h, r, true);
        let rise = (SLOPE * CELL * r as f64).max(0.1) as f32;
        object.par_iter_mut().enumerate().for_each(|(k, o)| *o |= last[k] - opened[k] > rise);
        last.par_iter_mut().zip(&opened).filter(|(l, _)| !l.is_nan()).for_each(|(l, o)| *l = *o);
        if r >= most {
            break;
        }
        r = (r + (r / 4).max(1)).min(most);
    }
    for k in 0..n {
        if object[k] {
            z[k] = f32::NAN;
        }
    }
    // the surface between ground cells, a few cells out: under cars and at the foot of walls
    for _ in 0..REACH {
        let prev = z.clone();
        z.par_iter_mut().enumerate().filter(|(_, v)| v.is_nan()).for_each(|(k, v)| {
            let (s, c) = around(k, 1, g.w, g.h).map(|q| prev[q]).filter(|v| !v.is_nan()).fold((0.0f32, 0.0f32), |(s, c), v| (s + v, c + 1.0));
            if c > 0.0 {
                *v = s / c;
            }
        });
    }
    // a cell's height is its lowest point: the tolerance grows with the slope across the cell
    let tol: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|k| {
            let d = around(k, 1, g.w, g.h).map(|q| (z[q] - z[k]).abs()).filter(|d| *d < 0.5).fold((0.0f32, 0.0f32), |(s, c), d| (s + d, c + 1.0));
            TOLERANCE + if d.1 > 0.0 { d.0 / d.1 } else { 0.0 }
        })
        .collect();
    cloud
        .class
        .par_iter_mut()
        .zip(&cloud.pos)
        .map(|(c, p)| {
            let k = g.at(*p);
            let d = p[1] - z[k];
            let ground = d <= tol[k] && d >= -0.3; // false where z is unknown
            if ground {
                *c = 2;
            }
            ground as usize
        })
        .sum()
}

/// In a scan from the street, ground is what the street leads to without a step: patches apart
/// from it (eaves, wall tops, floors seen through windows) go back to class 1. Returns how many
/// points did.
pub fn keep_connected(cloud: &mut Cloud) -> usize {
    /// Gaps the surface may run across, cells (a parked car's shadow is wider, but not all round).
    const GAP: usize = 3;
    let g = Grid::over(cloud);
    let n = g.w * g.h;
    let (mut sum, mut count) = (vec![0f64; n], vec![0u32; n]);
    for (p, _) in cloud.pos.iter().zip(&cloud.class).filter(|(_, c)| **c == 2) {
        let k = g.at(*p);
        sum[k] += p[1] as f64;
        count[k] += 1;
    }
    let z = |k: usize| sum[k] / count[k] as f64;
    // surfaces: cells reached from one another with at most a kerb's step or a ramp's slope
    let mut part = vec![u32::MAX; n];
    let mut weight: Vec<u64> = vec![];
    for s in 0..n {
        if count[s] == 0 || part[s] != u32::MAX {
            continue;
        }
        let id = weight.len() as u32;
        weight.push(0);
        part[s] = id;
        let mut stack = vec![s];
        while let Some(k) = stack.pop() {
            weight[id as usize] += count[k] as u64;
            for q in around(k, GAP, g.w, g.h) {
                if count[q] > 0 && part[q] == u32::MAX {
                    let d = ((q % g.w) as f64 - (k % g.w) as f64).hypot((q / g.w) as f64 - (k / g.w) as f64) * CELL;
                    if (z(q) - z(k)).abs() <= 0.08 + SLOPE * d {
                        part[q] = id;
                        stack.push(q);
                    }
                }
            }
        }
    }
    // several streets can be in one cloud: every surface with a fair share of the densest one
    let most = weight.iter().copied().max().unwrap_or(0);
    let keep: Vec<bool> = weight.iter().map(|w| *w * 20 >= most).collect();
    cloud
        .class
        .par_iter_mut()
        .zip(&cloud.pos)
        .filter(|(c, _)| **c == 2)
        .map(|(c, p)| {
            let apart = !keep[part[g.at(*p)] as usize];
            if apart {
                *c = 1;
            }
            apart as usize
        })
        .sum()
}

fn around(k: usize, r: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (k % w, k / w);
    (y.saturating_sub(r)..=(y + r).min(h - 1)).flat_map(move |j| (x.saturating_sub(r)..=(x + r).min(w - 1)).map(move |i| j * w + i))
}

/// Smallest (or largest) value in the square window of radius `r`; empty cells do not count.
fn slide(v: &[f32], w: usize, h: usize, r: usize, max: bool) -> Vec<f32> {
    let line = |src: &dyn Fn(usize) -> f32, out: &mut [f32]| {
        let n = out.len();
        let mut q: std::collections::VecDeque<(usize, f32)> = Default::default();
        let better = |a: f32, b: f32| if max { a >= b } else { a <= b };
        let mut next = 0;
        for (i, o) in out.iter_mut().enumerate() {
            while next < n && next <= i + r {
                let a = src(next);
                if !a.is_nan() {
                    while q.back().is_some_and(|b| better(a, b.1)) {
                        q.pop_back();
                    }
                    q.push_back((next, a));
                }
                next += 1;
            }
            while q.front().is_some_and(|f| f.0 + r < i) {
                q.pop_front();
            }
            *o = q.front().map_or(f32::NAN, |f| f.1);
        }
    };
    let mut rows = vec![f32::NAN; w * h];
    rows.par_chunks_mut(w).enumerate().for_each(|(j, o)| line(&|i| v[j * w + i], o));
    let mut cols = vec![f32::NAN; w * h];
    cols.par_chunks_mut(h).enumerate().for_each(|(i, o)| line(&|j| rows[j * w + i], o));
    let mut out = vec![f32::NAN; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(j, o)| {
        for (i, x) in o.iter_mut().enumerate() {
            *x = cols[i * h + j];
        }
    });
    out
}

/// Scanned from the street: thousands of ground points per square metre beside the scanner and a
/// few at the edge of its range. From the air the spacing is nearly even.
pub fn from_street(cloud: &Cloud) -> bool {
    if cloud.pos.is_empty() {
        return false;
    }
    let g = Grid::over(cloud);
    let mut count = vec![0u32; g.w * g.h];
    for (p, _) in cloud.pos.iter().zip(&cloud.class).filter(|(_, c)| **c == 2) {
        count[g.at(*p)] += 1;
    }
    let mut c: Vec<u32> = count.into_iter().filter(|c| *c > 0).collect();
    if c.len() < 100 {
        return false;
    }
    c.sort_unstable();
    let per_m2 = |q: f64| c[((c.len() - 1) as f64 * q) as usize] as f64 / (CELL * CELL);
    let (thin, dense) = (per_m2(0.1), per_m2(0.9));
    eprintln!("lidar: ground points per m²: {thin:.0} at the 10th percentile, {dense:.0} at the 90th");
    dense > 300.0 && dense > 15.0 * thin
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(i: usize) -> f32 {
        let mut x = (i as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A sloping street with a kerb, a parked car, a facade and reflections under the road.
    fn street() -> (Cloud, Vec<bool>) {
        let (mut c, mut truth) = (Cloud::default(), vec![]);
        let mut add = |p: [f32; 3], ground: bool| {
            c.pos.push(p);
            c.class.push(0);
            c.intensity.push(0);
            truth.push(ground);
        };
        let road = |x: f32, z: f32| 0.04 * z + if x > 5.0 { 0.12 } else { 0.0 };
        for i in 0..400_000 {
            // the density falls with the square of the distance from the scanner's path at x = 0
            let (a, z) = (hash(3 * i) * 2.0 - 1.0, hash(3 * i + 1) * 60.0);
            let x = a.signum() / (1.0 / 12.0 + a.abs() * (2.0 - 1.0 / 12.0));
            let car = (2.0..4.0).contains(&x) && (20.0..24.5).contains(&z);
            let noise = (hash(3 * i + 2) - 0.5) * 0.04;
            add([x, road(x, z) + noise + if car { 1.4 } else { 0.0 }, z], !car);
        }
        for i in 0..40_000 {
            let z = hash(5_000_000 + 2 * i) * 60.0;
            add([12.0, road(12.0, z) + 0.3 + hash(5_000_001 + 2 * i) * 12.0, z], false);
        }
        for i in 0..40 {
            let z = hash(9_000_000 + 2 * i) * 60.0;
            add([0.5, road(0.5, z) - 2.0 - hash(9_000_001 + 2 * i), z], false);
        }
        (c, truth)
    }

    #[test]
    fn finds_the_street_and_nothing_else() {
        let (mut c, truth) = street();
        classify(&mut c);
        let (mut missed, mut wrong) = (0, 0);
        for (k, &t) in truth.iter().enumerate() {
            missed += (t && c.class[k] != 2) as usize;
            wrong += (!t && c.class[k] == 2) as usize;
        }
        let ground = truth.iter().filter(|t| **t).count();
        assert!(missed * 100 < ground, "{missed} of {ground} ground points missed");
        assert!(wrong * 100 < truth.len() - ground, "{wrong} of {} others taken for ground", truth.len() - ground);
        assert!(from_street(&c));
        // a wall top behind the facade, flat and wide enough to pass for ground
        let before = c.pos.len();
        for i in 0..4000 {
            c.pos.push([14.0 + hash(7_000_000 + 2 * i) * 4.0, 4.0, 20.0 + hash(7_000_001 + 2 * i) * 20.0]);
            c.class.push(2);
            c.intensity.push(0);
        }
        let road = c.class[..before].iter().filter(|c| **c == 2).count();
        assert_eq!(keep_connected(&mut c), 4000);
        assert_eq!(c.class.iter().filter(|c| **c == 2).count(), road);
    }

    #[test]
    fn an_even_scan_is_not_from_the_street() {
        let mut c = crate::lidar::tests::synthetic();
        assert!(!from_street(&c));
        // the same scan without classes: the 20 m building is not ground
        let was = c.class.clone();
        c.class.fill(0);
        classify(&mut c);
        let differ = c.class.iter().zip(&was).filter(|(a, b)| (**a == 2) != (**b == 2)).count();
        assert!(differ < 40, "{differ}");
    }
}
