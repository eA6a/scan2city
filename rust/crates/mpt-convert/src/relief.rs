//! The relief of a wall: how far each texel of its photo lies in front of or behind its plane.
//!
//! What a photogrammetry pipeline (camera poses, depth by stereo, a mesh, a texture) has to work
//! out is mostly known here: the poses come with the photos and the laser measured the depth. So
//! the laser gives the surface, and only what it has no points on is worked out: the glass of a
//! window lies with its frame, a gap takes the median of what surrounds it. The edges of windows
//! are drawn straight. The surface becomes a light mesh that fits the outline of the wall exactly.

use crate::lidar::Cloud;
use crate::photos::{Panel, PX};
use std::collections::HashMap;

/// Zone around the plane that belongs to the wall, metres.
const BEHIND: f32 = 0.6;
const BEFORE: f32 = 1.5;
/// Largest distance of the mesh from the relief, metres.
const ERROR: f32 = 0.012;
/// Side of a cell of the index of points, metres.
const CELL: f64 = 1.0;

/// The scan's points that can lie on walls, by place.
pub struct Points<'a> {
    cloud: &'a Cloud,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

impl<'a> Points<'a> {
    pub fn new(cloud: &'a Cloud) -> Points<'a> {
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, (p, class)) in cloud.pos.iter().zip(&cloud.class).enumerate() {
            if !(2..=5).contains(class) {
                cells.entry(((p[0] as f64 / CELL).floor() as i32, (p[2] as f64 / CELL).floor() as i32)).or_default().push(i as u32);
            }
        }
        Points { cloud, cells }
    }

    /// Points on a panel of `w` x `h` texels: texel and distance in front of the plane.
    fn on(&self, p: &Panel, w: usize, h: usize) -> Vec<(u32, f32)> {
        let out = p.outward();
        let mut near = std::collections::BTreeSet::new();
        for i in 0..=(p.length / 0.5) as usize + 1 {
            let u = (i as f64 * 0.5).min(p.length);
            for k in [-0.6, 0.0, 0.5, 1.0, 1.5] {
                let c = [p.a[0] + u * p.d[0] + k * out[0], p.a[1] + u * p.d[1] + k * out[1]];
                let c = c.map(|v| (v / CELL).floor() as i32);
                (-1..=1).for_each(|a| (-1..=1).for_each(|b| _ = near.insert((c[0] + a, c[1] + b))));
            }
        }
        let mut found = vec![];
        for &i in near.iter().filter_map(|c| self.cells.get(c)).flatten() {
            let q = self.cloud.pos[i as usize].map(|v| v as f64);
            let r = [q[0] - p.a[0], q[2] - p.a[1]];
            let (u, e) = (r[0] * p.d[0] + r[1] * p.d[1], (r[0] * out[0] + r[1] * out[1]) as f32);
            let (x, y) = (u / PX, (p.y[1] - q[1]) / PX);
            if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h && e > -BEHIND && e < BEFORE {
                found.push(((y as usize * w + x as usize) as u32, e));
            }
        }
        found
    }
}

pub struct Relief {
    w: usize,
    h: usize,
    /// Metres in front of the plane.
    e: Vec<f32>,
    /// Distances of the scan's points from it, every 20th.
    pub misses: Vec<f32>,
}

fn middle(v: &mut [f32]) -> f32 {
    let m = v.len() / 2;
    *v.select_nth_unstable_by(m, f32::total_cmp).1
}

/// Gaps (NaN) filled smoothly from around them.
fn spread(e: &[f32], w: usize, h: usize) -> Vec<f32> {
    if e.iter().all(|v| !v.is_nan()) || w.max(h) < 2 {
        return e.iter().map(|v| if v.is_nan() { 0.0 } else { *v }).collect();
    }
    let (w2, h2) = (w.div_ceil(2), h.div_ceil(2));
    let small: Vec<f32> = (0..w2 * h2)
        .map(|k| {
            let (x, y) = (k % w2 * 2, k / w2 * 2);
            let (mut s, mut n) = (0.0, 0.0);
            for v in [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].into_iter().filter(|c| c.0 < w && c.1 < h).map(|c| e[c.1 * w + c.0]).filter(|v| !v.is_nan()) {
                s += v;
                n += 1.0;
            }
            s / n // 0/0 is NaN: still a gap
        })
        .collect();
    let small = spread(&small, w2, h2);
    (0..w * h)
        .map(|k| {
            if !e[k].is_nan() {
                return e[k];
            }
            let at = |v: usize, n: usize| (((v as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, n as f32 - 1.0), n);
            let ((x, nx), (y, ny)) = (at(k % w, w2), at(k / w, h2));
            let (i, j) = (x as usize, y as usize);
            let (i1, j1, fx, fy) = ((i + 1).min(nx - 1), (j + 1).min(ny - 1), x - i as f32, y - j as f32);
            (small[j * w2 + i] * (1.0 - fx) + small[j * w2 + i1] * fx) * (1.0 - fy) + (small[j1 * w2 + i] * (1.0 - fx) + small[j1 * w2 + i1] * fx) * fy
        })
        .collect()
}

/// Colours of the texels without one, from around them.
pub fn spread_colours(rgb: &mut [[u8; 3]], missing: &[bool], w: usize, h: usize) {
    if !missing.contains(&true) {
        return;
    }
    for k in 0..3 {
        let one: Vec<f32> = rgb.iter().zip(missing).map(|(c, m)| if *m { f32::NAN } else { c[k] as f32 }).collect();
        for ((c, v), _) in rgb.iter_mut().zip(spread(&one, w, h)).zip(missing).filter(|(_, m)| **m) {
            c[k] = v.round() as u8;
        }
    }
}

/// Median of the 5 x 5 texels around each; with `gaps`, only of the known ones, and only for gaps.
fn median5(e: &[f32], w: usize, h: usize, gaps: bool) -> Vec<f32> {
    let mut near = Vec::with_capacity(25);
    (0..w * h)
        .map(|k| {
            if gaps && !e[k].is_nan() {
                return e[k];
            }
            let (x, y) = (k % w, k / w);
            near.clear();
            for j in y.saturating_sub(2)..(y + 3).min(h) {
                near.extend(e[j * w + x.saturating_sub(2)..j * w + (x + 3).min(w)].iter().filter(|v| !v.is_nan()));
            }
            if near.len() < if gaps { 4 } else { 1 } {
                return f32::NAN;
            }
            middle(&mut near)
        })
        .collect()
}

/// Gaps that are left and have an edge, like a dark or glass surface: as deep as the deeper part
/// of what surrounds them.
fn fill_gaps(e: &mut [f32], w: usize, h: usize) {
    let mut seen = vec![false; w * h];
    let most = (6.0 / (PX * PX)) as usize;
    for start in 0..w * h {
        if seen[start] || !e[start].is_nan() {
            continue;
        }
        let (mut gap, mut ring, mut next) = (vec![start], vec![], 0);
        seen[start] = true;
        while next < gap.len() {
            let k = gap[next];
            next += 1;
            let (x, y) = (k % w, k / w);
            for n in [(x > 0).then(|| k - 1), (x + 1 < w).then(|| k + 1), (y > 0).then(|| k - w), (y + 1 < h).then(|| k + w)].into_iter().flatten() {
                if !e[n].is_nan() {
                    ring.push(e[n]);
                } else if !seen[n] {
                    seen[n] = true;
                    gap.push(n);
                }
            }
        }
        if gap.len() < most && ring.len() > 8 {
            let m = ring.len() / 4;
            let v = *ring.select_nth_unstable_by(m, f32::total_cmp).1;
            gap.iter().for_each(|&k| e[k] = v);
        }
    }
}

/// Drops what stands in front of the wall and has no surface, like twigs: there the distances of
/// neighbouring texels have little to do with one another.
fn drop_foliage(e: &mut [f32], w: usize, h: usize) {
    const SIDE: usize = 15;
    const OUT: f32 = 0.25;
    let (bw, bh) = (w.div_ceil(SIDE), h.div_ceil(SIDE));
    // texels in front, and those of them that a step divides from the next one along a row
    let mut count = vec![[0u32; 2]; bw * bh];
    for y in 0..h {
        let mut last: Option<(usize, f32)> = None;
        for x in 0..w {
            let v = e[y * w + x];
            if v.is_nan() {
                continue;
            }
            if let (true, Some((_, u))) = (v > OUT, last.filter(|l| x - l.0 < 6)) {
                let c = &mut count[y / SIDE * bw + x / SIDE];
                c[0] += 1;
                c[1] += ((v - u).abs() > 0.06) as u32;
            }
            last = Some((x, v));
        }
    }
    for b in (0..bw * bh).filter(|&b| count[b][0] > 5) {
        // with its neighbours: a ledge is a step too, but only on one line
        let (i, j) = (b % bw, b / bw);
        let (mut all, mut steps) = (0, 0);
        for j in j.saturating_sub(1)..(j + 2).min(bh) {
            for i in i.saturating_sub(1)..(i + 2).min(bw) {
                all += count[j * bw + i][0];
                steps += count[j * bw + i][1];
            }
        }
        if steps * 3 > all {
            for y in j * SIDE..((j + 1) * SIDE).min(h) {
                e[y * w + i * SIDE..y * w + ((i + 1) * SIDE).min(w)].iter_mut().filter(|v| **v > OUT).for_each(|v| *v = f32::NAN);
            }
        }
    }
}

/// Draws an opening with straight edges and its glass as one plane. `o`: left, right, top, bottom
/// as texels.
fn straighten(e: &mut [f32], full: &[f32], w: usize, h: usize, o: [i64; 4]) {
    const MOVE: i64 = 14;
    let within = |x: i64, y: i64| x >= 0 && y >= 0 && x < w as i64 && y < h as i64;
    let at = |x: i64, y: i64| full[y as usize * w + x as usize];
    if o[1] - o[0] < 15 || o[3] - o[2] < 15 {
        return;
    }
    let (mut inner, mut ring) = (vec![], vec![]);
    for y in o[2] - 20..o[3] + 20 {
        for x in o[0] - 20..o[1] + 20 {
            if !within(x, y) {
                continue;
            }
            let v = e[y as usize * w + x as usize];
            if v.is_nan() {
                continue;
            }
            if x >= o[0] + 5 && x < o[1] - 5 && y >= o[2] + 5 && y < o[3] - 5 {
                inner.push(v);
            } else if x < o[0] - 5 || x >= o[1] + 5 || y < o[2] - 5 || y >= o[3] + 5 {
                ring.push(v);
            }
        }
    }
    if inner.len() < 30 || ring.len() < 30 {
        return;
    }
    let (deep, wall) = (middle(&mut inner), middle(&mut ring));
    if wall - deep < 0.05 {
        return;
    }
    let limit = (wall + deep) / 2.0;
    // each side goes where most of what is deep is inside and most of what is not is outside
    let (cx, cy) = ((o[0] + o[1]) / 2, (o[2] + o[3]) / 2);
    let best = |side: i64, inwards: i64, span: [i64; 2], place: &dyn Fn(i64, i64) -> (i64, i64)| {
        let mut sum = 0.0;
        let mut top = (f32::MIN, side);
        // from the inside out
        for s in -MOVE..=MOVE {
            let line = side - inwards * s;
            let (mut d, mut n) = (0.0, 0.0);
            for t in span[0] + 4..span[1] - 4 {
                let (x, y) = place(line, t);
                if within(x, y) {
                    n += 1.0;
                    d += (at(x, y) < limit) as u8 as f32;
                }
            }
            if n == 0.0 {
                break;
            }
            sum += d / n - 0.5;
            if sum > top.0 {
                top = (sum, line);
            }
        }
        top.1
    };
    let across = |x, t| (x, t);
    let down = |y, t| (t, y);
    let l = best(o[0].min(cx - 1), 1, [o[2], o[3]], &across);
    let r = best((o[1] - 1).max(cx + 1), -1, [o[2], o[3]], &across) + 1;
    let t = best(o[2].min(cy - 1), 1, [o[0], o[1]], &down);
    let b = best((o[3] - 1).max(cy + 1), -1, [o[0], o[1]], &down) + 1;
    if r - l < 15 || b - t < 15 {
        return;
    }
    let cells = || (t..b).flat_map(move |y| (l..r).map(move |x| (x, y))).filter(|c| within(c.0, c.1));
    let (all, hit) = cells().fold((0, 0), |a, c| (a.0 + 1, a.1 + (at(c.0, c.1) < limit) as usize));
    if hit * 5 < all * 4 {
        return; // not a rectangle
    }
    for (x, y) in cells() {
        let v = &mut e[y as usize * w + x as usize];
        let edge = (x - l).min(r - 1 - x).min(y - t).min(b - 1 - y) < 4;
        if v.is_nan() || edge || (*v - deep).abs() < 0.12 {
            *v = deep;
        }
    }
    for y in t - 5..b + 5 {
        for x in l - 5..r + 5 {
            if within(x, y) && !(x >= l && x < r && y >= t && y < b) && at(x, y) < limit {
                e[y as usize * w + x as usize] = f32::NAN;
            }
        }
    }
}

impl Relief {
    /// Of heights measured already.
    pub fn known(w: usize, h: usize, e: Vec<f32>) -> Relief {
        Relief { w, h, e, misses: vec![] }
    }

    pub fn flat(w: usize, h: usize) -> Relief {
        Relief { w, h, e: vec![0.0; w * h], misses: vec![] }
    }

    /// From the scan; flat where it has too few points.
    pub fn measure(points: &Points, p: &Panel, w: usize, h: usize) -> Relief {
        let mut on = points.on(p, w, h);
        let area: f64 = p.cover.iter().map(|c| (c[1] - c[0]) * (c[3] - c[2])).sum();
        on.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut e = vec![f32::NAN; w * h];
        let mut cells = 0;
        for c in on.chunk_by(|a, b| a.0 == b.0) {
            e[c[0].0 as usize] = c[c.len() / 2].1;
            cells += 1;
        }
        if (cells as f64) < 0.05 * area / (PX * PX) {
            return Relief::flat(w, h);
        }
        // blocks far from any point are not known to have a relief
        let block = 25;
        let (bw, bh) = (w.div_ceil(block), h.div_ceil(block));
        let mut some = vec![0u32; bw * bh];
        e.iter().enumerate().filter(|(_, v)| !v.is_nan()).for_each(|(k, _)| some[k / w / block * bw + k % w / block] += 1);
        let around = |i: usize, j: usize| (j.saturating_sub(2)..(j + 3).min(bh)).any(|j| (i.saturating_sub(2)..(i + 3).min(bw)).any(|i| some[j * bw + i] > 20));
        let unknown: Vec<bool> = (0..bw * bh).map(|b| !around(b % bw, b / bw)).collect();
        e.iter_mut().enumerate().filter(|(k, _)| unknown[k / w / block * bw + k % w / block]).for_each(|(_, v)| *v = 0.0);

        drop_foliage(&mut e, w, h);
        let smooth = median5(&spread(&e, w, h), w, h, false);
        e.iter_mut().zip(&smooth).filter(|(v, m)| (**v - **m).abs() > 0.1).for_each(|(v, _)| *v = f32::NAN);
        for _ in 0..3 {
            e = median5(&e, w, h, true);
        }
        for o in &p.holes {
            let t = |v: f64| (v / PX).round() as i64;
            straighten(&mut e, &smooth, w, h, [t(o[0]), t(o[1]), t(p.y[1] - o[3]), t(p.y[1] - o[2])]);
        }
        for _ in 0..3 {
            e = median5(&e, w, h, true);
        }
        fill_gaps(&mut e, w, h);
        e = median5(&spread(&e, w, h), w, h, false);
        for _ in 0..2 {
            e = flatten(&e, w, h);
        }
        let misses = on.iter().step_by(20).map(|(k, v)| (v - e[*k as usize]).abs()).collect();
        Relief { w, h, e, misses }
    }

    /// At a texel.
    pub fn at(&self, x: usize, y: usize) -> f64 {
        self.e[y * self.w + x] as f64
    }

    /// Something of the wall itself stands between the texel and a camera `off` in front of the
    /// plane, opposite the texel (`cx`, `cy`).
    pub fn hides(&self, x: usize, y: usize, cx: f64, cy: f64, off: f64) -> bool {
        let e = self.at(x, y);
        let (dx, dy) = ((cx - x as f64) / (off - e), (cy - y as f64) / (off - e));
        for s in [0.02, 0.04, 0.07, 0.1, 0.15, 0.2, 0.3, 0.45, 0.7, 1.0] {
            let (i, j) = (x as f64 + s * dx, y as f64 + s * dy);
            if i < 0.0 || j < 0.0 || i >= self.w as f64 || j >= self.h as f64 {
                return false;
            }
            if self.at(i as usize, j as usize) > e + s + 0.025 {
                return true;
            }
        }
        false
    }

    /// As triangles that cover the wall's outline, seen from outside.
    pub fn mesh(&self, p: &Panel) -> (Vec<[f64; 3]>, Vec<u32>) {
        // one texel more than the wall on every side, cut to the outline afterwards
        let (w, h) = (self.w + 2, self.h + 2);
        let grid: Vec<[f32; 3]> = (0..w * h)
            .map(|k| {
                let (x, y) = (k % w, k / w);
                [(x as f32 - 0.5) * PX as f32, -((y as f32 - 0.5) * PX as f32), self.e[y.clamp(1, self.h) * self.w - self.w + x.clamp(1, self.w) - 1]]
            })
            .collect();
        let mut idx = Vec::with_capacity((w - 1) * (h - 1) * 6);
        for j in 0..h - 1 {
            for i in 0..w - 1 {
                let k = (j * w + i) as u32;
                let n = w as u32;
                idx.extend([k, k + n, k + 1, k + 1, k + n, k + n + 1]);
            }
        }
        let idx = meshopt::simplify_decoder(&idx, &grid, 0, ERROR, meshopt::SimplifyOptions::ErrorAbsolute, None);

        let shape: Vec<[[f64; 2]; 3]> = if p.shape.is_empty() {
            let c = [[0.0, p.y[0]], [p.length, p.y[0]], [p.length, p.y[1]], [0.0, p.y[1]]];
            vec![[c[0], c[1], c[2]], [c[0], c[2], c[3]]]
        } else {
            p.shape.clone()
        };
        let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        // counterclockwise
        let shape: Vec<[[f64; 2]; 3]> = shape.into_iter().map(|t| if cross(t[0], t[1], t[2]) < 0.0 { [t[0], t[2], t[1]] } else { t }).filter(|t| cross(t[0], t[1], t[2]) > 1e-6).collect();
        let covered = |q: [f64; 2]| shape.iter().any(|t| (0..3).all(|k| cross(t[k], t[(k + 1) % 3], q) >= 0.0));
        let out = p.outward();
        let mut pos: Vec<[f64; 3]> = vec![];
        let mut known: HashMap<[i32; 3], u32> = HashMap::new();
        let mut add = |v: [f64; 3]| {
            *known.entry(v.map(|c| (c * 2000.0).round() as i32)).or_insert_with(|| {
                pos.push([p.a[0] + v[0] * p.d[0] + v[2] * out[0], v[1], p.a[1] + v[0] * p.d[1] + v[2] * out[1]]);
                pos.len() as u32 - 1
            })
        };
        let mut tri = vec![];
        for t in idx.chunks_exact(3) {
            let t: [[f64; 3]; 3] = std::array::from_fn(|k| {
                let v = grid[t[k] as usize].map(|v| v as f64);
                [v[0], p.y[1] + v[1], v[2]]
            });
            let range = |k: usize| [t[0][k].min(t[1][k]).min(t[2][k]), t[0][k].max(t[1][k]).max(t[2][k])];
            let (u, y) = (range(0), range(1));
            for s in &shape {
                if (0..3).all(|k| s[k][0] <= u[0]) || (0..3).all(|k| s[k][0] >= u[1]) || (0..3).all(|k| s[k][1] <= y[0]) || (0..3).all(|k| s[k][1] >= y[1]) {
                    continue;
                }
                let mut part = t.to_vec();
                let mut cut = false;
                for k in 0..3 {
                    let side = |v: &[f64; 3]| cross(s[k], s[(k + 1) % 3], [v[0], v[1]]);
                    if part.iter().all(|v| side(v) >= 0.0) {
                        continue;
                    }
                    cut = true;
                    let mut kept = vec![];
                    for i in 0..part.len() {
                        let (a, b) = (part[i], part[(i + 1) % part.len()]);
                        let (da, db) = (side(&a), side(&b));
                        if da >= 0.0 {
                            kept.push(a);
                        }
                        if (da >= 0.0) != (db >= 0.0) {
                            let f = da / (da - db);
                            kept.push(std::array::from_fn(|c| a[c] + f * (b[c] - a[c])));
                        }
                    }
                    part = kept;
                }
                if part.len() < 3 {
                    continue;
                }
                let at: Vec<u32> = part.iter().map(|v| add(*v)).collect();
                for k in 1..at.len() - 1 {
                    if at[0] != at[k] && at[k] != at[k + 1] && at[0] != at[k + 1] {
                        tri.extend([at[0], at[k], at[k + 1]]);
                    }
                }
                if !cut {
                    continue;
                }
                // along the outline, a strip back to the plane
                for k in 0..part.len() {
                    let (a, b) = (part[k], part[(k + 1) % part.len()]);
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let l = d[0].hypot(d[1]);
                    if l < 1e-3 || a[2].abs().max(b[2].abs()) < 0.004 {
                        continue;
                    }
                    let beside = [(a[0] + b[0]) / 2.0 + 0.002 * d[1] / l, (a[1] + b[1]) / 2.0 - 0.002 * d[0] / l];
                    let on_outline = (0..3).any(|i| [a, b].iter().all(|v| (cross(s[i], s[(i + 1) % 3], [v[0], v[1]]) / (s[(i + 1) % 3][0] - s[i][0]).hypot(s[(i + 1) % 3][1] - s[i][1])).abs() < 1e-4));
                    if on_outline && !covered(beside) {
                        let (a0, b0) = (add([a[0], a[1], 0.0]), add([b[0], b[1], 0.0]));
                        for t in [[at[k], a0, at[(k + 1) % at.len()]], [at[(k + 1) % at.len()], a0, b0]] {
                            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                                tri.extend(t);
                            }
                        }
                    }
                }
            }
        }
        (pos, tri)
    }
}

/// Evens out what is nearly flat and keeps the steps.
fn flatten(e: &[f32], w: usize, h: usize) -> Vec<f32> {
    const R: usize = 4;
    (0..w * h)
        .map(|k| {
            let (x, y) = (k % w, k / w);
            let (mut s, mut n) = (0.0, 0.0);
            for j in (y.saturating_sub(R)..(y + R + 1).min(h)).step_by(2) {
                for v in e[j * w + x.saturating_sub(R)..j * w + (x + R + 1).min(w)].iter().step_by(2) {
                    let d = (v - e[k]) / 0.03;
                    let g = 1.0 / (1.0 + d * d * d * d);
                    s += g * v;
                    n += g;
                }
            }
            if n > 0.0 { s / n } else { e[k] }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall 8 x 5 m with a window 0.2 m deep whose glass returned nothing, a ledge 0.3 m out
    /// along its top and a sloping left edge.
    #[test]
    fn a_window_and_a_ledge_stand_out_from_the_wall() {
        let window = [3.0, 4.4, 1.5, 3.1];
        let mut cloud = Cloud::default();
        let mut n = 7u32;
        let mut noise = || {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            (n >> 8) as f64 / (1u32 << 24) as f64 - 0.5
        };
        for i in 0..400 {
            for j in 0..250 {
                let (u, y) = ((i as f64 + 0.5) * 0.02, (j as f64 + 0.5) * 0.02);
                let frame = u > window[0] && u < window[1] && y > window[2] && y < window[3];
                let glass = u > window[0] + 0.1 && u < window[1] - 0.1 && y > window[2] + 0.1 && y < window[3] - 0.1;
                if glass || noise() > 0.2 {
                    continue;
                }
                let e = if frame { -0.2 } else if y > 4.6 { 0.3 } else { 0.0 } + 0.01 * noise();
                cloud.pos.push([u as f32, y as f32, e as f32]);
                cloud.class.push(1);
            }
        }
        // twigs before the wall
        for _ in 0..6000 {
            let q = [6.5 + noise(), 2.0 + 1.5 * noise(), 0.8 + noise()];
            cloud.pos.push(q.map(|v| v as f32));
            cloud.class.push(1);
        }
        let p = Panel {
            a: [0.0, 0.0],
            d: [1.0, 0.0],
            length: 8.0,
            y: [0.0, 5.0],
            cover: vec![[0.0, 8.0, 0.0, 5.0]],
            // as a raster of 10 cm finds it
            holes: vec![[2.9, 4.5, 1.55, 3.2]],
            shape: vec![[[0.0, 0.0], [8.0, 0.0], [8.0, 5.0]], [[0.0, 0.0], [8.0, 5.0], [1.0, 5.0]]],
            measured: Some(5.0),
        };
        let r = Relief::measure(&Points::new(&cloud), &p, 400, 250);
        let at = |u: f64, y: f64| r.at((u / PX) as usize, ((5.0 - y) / PX) as usize);
        for (u, y, e) in [(1.0, 1.0, 0.0), (3.7, 2.3, -0.2), (3.05, 1.55, -0.2), (4.35, 3.05, -0.2), (2.93, 2.3, 0.0), (4.47, 2.3, 0.0), (3.7, 3.17, 0.0), (6.0, 4.8, 0.3), (6.5, 2.0, 0.0), (6.3, 2.4, 0.0), (6.0, 4.5, 0.0)] {
            assert!((at(u, y) - e).abs() < 0.02, "at {u} {y}: {} instead of {e}", at(u, y));
        }
        // cameras 5 m away
        let (x, eye) = (300, 5.0 / PX);
        assert!(r.hides(195, ((5.0 - 2.3) / PX) as usize, (3.7 + 40.0) / PX, 2.7 / PX, 5.0), "the reveal hides the pane from far along the street");
        assert!(!r.hides(x, ((5.0 - 2.0) / PX) as usize, 6.0 / PX, eye, 5.0));

        let (pos, idx) = r.mesh(&p);
        assert!(idx.len() / 3 < 20_000, "{}", idx.len() / 3);
        // seen from the front it covers the outline once
        let area: f64 = idx.chunks_exact(3).map(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| pos[t[k] as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
        }).sum();
        assert!((area - 37.5).abs() < 0.02, "{area}");
        assert!(pos.iter().all(|v| v[0] > v[1] / 5.0 - 0.001 && v[0] < 8.001 && v[1] > -0.001 && v[1] < 5.001));
        // the top of the ledge is closed back to the plane
        assert!(pos.iter().any(|v| v[1] > 4.999 && v[2].abs() < 0.001) && pos.iter().any(|v| v[1] > 4.999 && v[2] > 0.28));
    }
}
