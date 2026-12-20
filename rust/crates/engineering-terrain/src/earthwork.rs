//! Exact cut and fill between two triangulated surfaces, and sampling a surface on a raster.
//!
//! Every pair of triangles that overlap in plan is clipped to its common polygon. The height
//! difference is linear there, so its volume has a closed form: no grid, no approximation.

use thiserror::Error;

type P2 = [f64; 2];
type P3 = [f64; 3];

/// Triangles over plan coordinates (x, y) with height z.
#[derive(Debug, Clone, Copy)]
pub struct Triangles<'a> {
    pub points: &'a [P3],
    pub faces: &'a [[u32; 3]],
}

#[derive(Debug, Error, PartialEq)]
pub enum EarthworkError {
    #[error("{0} surface has no triangles with a plan area")]
    Empty(&'static str),
    #[error("the design surface lies over itself in plan (a solid or a wall?); cut and fill need one height per place")]
    Overlapping,
    #[error("the surfaces do not overlap in plan")]
    Apart,
    #[error("invalid surface or cell size")]
    Invalid,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CutFill {
    /// Ground above the design, m³.
    pub cut: f64,
    /// Design above the ground, m³.
    pub fill: f64,
    /// Plan areas, m².
    pub cut_area: f64,
    pub fill_area: f64,
    pub max_cut: f64,
    pub max_fill: f64,
    /// Plan area of the design, and the part of it over the ground surface.
    pub design_area: f64,
    pub compared_area: f64,
}

fn cross(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

const fn xy(p: P3) -> P2 {
    [p[0], p[1]]
}

/// Counter-clockwise triangles; faces without plan area (walls) are left out.
fn triangles(t: &Triangles) -> Result<Vec<[P3; 3]>, EarthworkError> {
    let mut out = Vec::with_capacity(t.faces.len());
    for f in t.faces {
        let Some([a, b, c]) = f.iter().map(|&i| t.points.get(i as usize).copied()).collect::<Option<Vec<_>>>().and_then(|v| <[P3; 3]>::try_from(v).ok()) else {
            return Err(EarthworkError::Invalid);
        };
        if ![a, b, c].iter().flatten().all(|v| v.is_finite()) {
            return Err(EarthworkError::Invalid);
        }
        let area = cross(xy(a), xy(b), xy(c));
        if area.abs() > 1e-9 {
            out.push(if area > 0.0 { [a, b, c] } else { [a, c, b] });
        }
    }
    Ok(out)
}

fn height(t: &[P3; 3], p: P2) -> f64 {
    let [a, b, c] = t.map(xy);
    let area = cross(a, b, c);
    let (u, v) = (cross(b, c, p) / area, cross(c, a, p) / area);
    let z = u * t[0][2] + v * t[1][2] + (1.0 - u - v) * t[2][2];
    // round-off in slivers must not leave the triangle
    z.clamp(t[0][2].min(t[1][2]).min(t[2][2]), t[0][2].max(t[1][2]).max(t[2][2]))
}

/// The part of a convex polygon inside a counter-clockwise triangle.
fn clip(mut poly: Vec<P2>, t: &[P3; 3]) -> Vec<P2> {
    for k in 0..3 {
        let (a, b) = (xy(t[k]), xy(t[(k + 1) % 3]));
        let mut out = Vec::with_capacity(poly.len() + 1);
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let (dp, dq) = (cross(a, b, p), cross(a, b, q));
            if dp >= 0.0 {
                out.push(p);
            }
            if (dp > 0.0 && dq < 0.0) || (dp < 0.0 && dq > 0.0) {
                let s = dp / (dp - dq);
                out.push([p[0] + s * (q[0] - p[0]), p[1] + s * (q[1] - p[1])]);
            }
        }
        poly = out;
        if poly.len() < 3 {
            return Vec::new();
        }
    }
    poly
}

/// Volume and area of the positive part of a linear function over a triangle.
fn positive_part(area: f64, mut d: [f64; 3]) -> (f64, f64) {
    d.sort_by(f64::total_cmp);
    let [a, b, c] = d;
    if a >= 0.0 {
        return if c > 0.0 { (area * (a + b + c) / 3.0, area) } else { (0.0, 0.0) };
    }
    if c <= 0.0 {
        return (0.0, 0.0);
    }
    if b <= 0.0 {
        // only the corner at c
        let part = area * c * c / ((c - a) * (c - b));
        return (part * c / 3.0, part);
    }
    // everything but the corner at a
    let part = area * a * a / ((a - b) * (a - c));
    (area * (a + b + c) / 3.0 - part * a / 3.0, area - part)
}

/// Triangles by plan cell.
struct Index {
    min: P2,
    cell: f64,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<u32>>,
}

impl Index {
    fn new(t: &[[P3; 3]]) -> Self {
        let (min, max) = extent(t);
        let (w, h) = (max[0] - min[0], max[1] - min[1]);
        let cell = (w * h / t.len() as f64).sqrt().max(w.max(h) / 2000.0) * 1.5;
        let (nx, ny) = ((w / cell) as usize + 1, (h / cell) as usize + 1);
        let mut s = Self { min, cell, nx, ny, cells: vec![Vec::new(); nx * ny] };
        for (i, tri) in t.iter().enumerate() {
            let (a, b) = extent(std::slice::from_ref(tri));
            if let Some([x0, y0, x1, y1]) = s.range(a, b) {
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        s.cells[y * nx + x].push(i as u32);
                    }
                }
            }
        }
        s
    }

    fn range(&self, a: P2, b: P2) -> Option<[usize; 4]> {
        let at = |v: f64, k: usize| ((v - self.min[k]) / self.cell).floor();
        let (x0, y0, x1, y1) = (at(a[0], 0), at(a[1], 1), at(b[0], 0), at(b[1], 1));
        if x1 < 0.0 || y1 < 0.0 || x0 >= self.nx as f64 || y0 >= self.ny as f64 {
            return None;
        }
        Some([x0.max(0.0) as usize, y0.max(0.0) as usize, (x1 as usize).min(self.nx - 1), (y1 as usize).min(self.ny - 1)])
    }
}

fn extent(t: &[[P3; 3]]) -> (P2, P2) {
    t.iter().flatten().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(a, b), p| ([a[0].min(p[0]), a[1].min(p[1])], [b[0].max(p[0]), b[1].max(p[1])]))
}

/// Cut and fill to get from `ground` to `design`, over the plan area they share.
pub fn cut_fill(ground: &Triangles, design: &Triangles) -> Result<CutFill, EarthworkError> {
    let (g, d) = (triangles(ground)?, triangles(design)?);
    if g.is_empty() {
        return Err(EarthworkError::Empty("ground"));
    }
    if d.is_empty() {
        return Err(EarthworkError::Empty("design"));
    }
    let (min, max) = extent(&d);
    let probe = (max[0] - min[0]).max(max[1] - min[1]) / 500.0;
    let r = Raster::sample(design, probe)?;
    if r.covered_twice * 1000 > r.z.len() {
        return Err(EarthworkError::Overlapping);
    }

    let index = Index::new(&g);
    let mut seen = vec![u32::MAX; g.len()];
    let mut out = CutFill::default();
    for (i, t) in d.iter().enumerate() {
        let plan = t.map(xy);
        out.design_area += 0.5 * cross(plan[0], plan[1], plan[2]);
        let (a, b) = extent(std::slice::from_ref(t));
        let Some([x0, y0, x1, y1]) = index.range(a, b) else { continue };
        for k in (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))).flat_map(|(x, y)| &index.cells[y * index.nx + x]) {
            if std::mem::replace(&mut seen[*k as usize], i as u32) == i as u32 {
                continue;
            }
            let u = &g[*k as usize];
            let poly = clip(plan.to_vec(), u);
            let dz: Vec<f64> = poly.iter().map(|p| height(t, *p) - height(u, *p)).collect();
            for j in 1..poly.len().saturating_sub(1) {
                let area = 0.5 * cross(poly[0], poly[j], poly[j + 1]);
                if !(area > 0.0) {
                    continue;
                }
                let v = [dz[0], dz[j], dz[j + 1]];
                let (fill, fill_area) = positive_part(area, v);
                let (cut, cut_area) = positive_part(area, v.map(|z| -z));
                out.fill += fill;
                out.fill_area += fill_area;
                out.cut += cut;
                out.cut_area += cut_area;
                out.compared_area += area;
                for z in v {
                    out.max_fill = out.max_fill.max(z);
                    out.max_cut = out.max_cut.max(-z);
                }
            }
        }
    }
    if out.compared_area <= 0.0 {
        return Err(EarthworkError::Apart);
    }
    Ok(out)
}

/// Heights at cell centres; rows run from north to south. NaN where there is no surface.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    /// West and north edge.
    pub west: f64,
    pub north: f64,
    pub cell: f64,
    pub columns: usize,
    pub rows: usize,
    pub z: Vec<f64>,
    /// Cells that more than one triangle covers.
    pub covered_twice: usize,
}

/// 25 million cells.
pub const MAX_CELLS: f64 = 25e6;

impl Raster {
    /// Sample a surface on cells whose edges are multiples of `cell`.
    pub fn sample(surface: &Triangles, cell: f64) -> Result<Self, EarthworkError> {
        let t = triangles(surface)?;
        if t.is_empty() {
            return Err(EarthworkError::Empty("the"));
        }
        let (min, max) = extent(&t);
        if !(cell > 0.0 && cell.is_finite()) {
            return Err(EarthworkError::Invalid);
        }
        let (west, north) = ((min[0] / cell).floor() * cell, (max[1] / cell).ceil() * cell);
        let (w, h) = (((max[0] - west) / cell).ceil().max(1.0), ((north - min[1]) / cell).ceil().max(1.0));
        if w * h > MAX_CELLS {
            return Err(EarthworkError::Invalid);
        }
        let mut r = Self { west, north, cell, columns: w as usize, rows: h as usize, z: vec![f64::NAN; (w * h) as usize], covered_twice: 0 };
        for tri in &t {
            let (a, b) = extent(std::slice::from_ref(tri));
            let first = |v: f64| (v / cell - 0.5).ceil().max(0.0) as usize;
            let (c0, r0) = (first(a[0] - west), first(north - b[1]));
            let c1 = (((b[0] - west) / cell - 0.5).floor() + 1.0).clamp(0.0, w) as usize;
            let r1 = (((north - a[1]) / cell - 0.5).floor() + 1.0).clamp(0.0, h) as usize;
            let plan = tri.map(xy);
            for row in r0..r1 {
                for column in c0..c1 {
                    let p = r.centre(column, row);
                    // an edge belongs to the triangle on one side of it only
                    let inside = (0..3).all(|k| {
                        let (a, b) = (plan[k], plan[(k + 1) % 3]);
                        let s = cross(a, b, p);
                        s > 0.0 || (s == 0.0 && (b[1] < a[1] || (b[1] == a[1] && b[0] < a[0])))
                    });
                    if inside {
                        let z = &mut r.z[row * r.columns + column];
                        r.covered_twice += !z.is_nan() as usize;
                        *z = height(tri, p);
                    }
                }
            }
        }
        Ok(r)
    }

    pub fn centre(&self, column: usize, row: usize) -> P2 {
        [self.west + (column as f64 + 0.5) * self.cell, self.north - (row as f64 + 0.5) * self.cell]
    }

    /// The same cells of another surface; NaN outside it.
    pub fn sample_like(&self, surface: &Triangles) -> Result<Vec<f64>, EarthworkError> {
        let t = triangles(surface)?;
        if t.is_empty() {
            return Err(EarthworkError::Empty("ground"));
        }
        let index = Index::new(&t);
        Ok((0..self.rows)
            .flat_map(|row| (0..self.columns).map(move |column| (column, row)))
            .map(|(column, row)| {
                let p = self.centre(column, row);
                let Some([x, y, ..]) = index.range(p, p) else { return f64::NAN };
                index.cells[y * index.nx + x]
                    .iter()
                    .map(|&i| &t[i as usize])
                    .find(|t| (0..3).all(|k| cross(xy(t[k]), xy(t[(k + 1) % 3]), p) >= 0.0))
                    .map_or(f64::NAN, |t| height(t, p))
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of side `n` cells of `s` metres with height f(x, y).
    fn grid(x0: f64, y0: f64, n: u32, s: f64, f: impl Fn(f64, f64) -> f64) -> (Vec<P3>, Vec<[u32; 3]>) {
        let points = (0..=n).flat_map(|j| (0..=n).map(move |i| (x0 + i as f64 * s, y0 + j as f64 * s))).map(|(x, y)| [x, y, f(x, y)]).collect();
        let at = |i, j| j * (n + 1) + i;
        let faces = (0..n).flat_map(|j| (0..n).flat_map(move |i| [[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]])).collect();
        (points, faces)
    }
    fn t(m: &(Vec<P3>, Vec<[u32; 3]>)) -> Triangles<'_> {
        Triangles { points: &m.0, faces: &m.1 }
    }
    #[track_caller]
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-7 * b.abs().max(1.0), "{a} is not {b}");
    }

    #[test]
    fn a_flat_pad_on_flat_ground() {
        let ground = grid(-50.0, -50.0, 7, 100.0 / 7.0, |_, _| 10.0);
        let pad = grid(-3.0, 4.0, 3, 5.0, |_, _| 12.5);
        let r = cut_fill(&t(&ground), &t(&pad)).unwrap();
        near(r.fill, 225.0 * 2.5);
        near(r.fill_area, 225.0);
        assert_eq!((r.cut, r.cut_area), (0.0, 0.0));
        let back = cut_fill(&t(&pad), &t(&grid(-3.0, 4.0, 2, 7.5, |_, _| 10.0))).unwrap();
        near(back.cut, 562.5);
        near(back.max_cut, 2.5);
    }

    #[test]
    fn a_level_platform_on_a_slope_balances() {
        // ground rises 1 in 10 across the platform: half a wedge each side, 20 x 10 x 1 / 2
        let ground = grid(-30.0, -30.0, 11, 60.0 / 11.0, |x, _| 5.0 + 0.1 * x);
        let pad = grid(-10.0, -10.0, 4, 5.0, |_, _| 5.0);
        let r = cut_fill(&t(&ground), &t(&pad)).unwrap();
        near(r.cut, 100.0);
        near(r.fill, 100.0);
        near(r.cut_area, 200.0);
        near(r.fill_area, 200.0);
        near(r.max_cut, 1.0);
        near(r.compared_area, 400.0);
    }

    #[test]
    fn a_pyramid_and_an_overhang() {
        // apex 6 m above a 10 m square: base x height / 3
        let peak = (vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0], [5.0, 5.0, 6.0]], vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]);
        near(cut_fill(&t(&grid(-20.0, -20.0, 5, 10.0, |_, _| 0.0)), &t(&peak)).unwrap().fill, 200.0);
        // the ground ends at x = 5: half of the design has nothing to compare with
        let r = cut_fill(&t(&grid(-15.0, -5.0, 4, 5.0, |_, _| 0.0)), &t(&peak)).unwrap();
        near(r.compared_area, 50.0);
        near(r.design_area, 100.0);
        near(r.fill, 100.0);
    }

    #[test]
    fn refuses_solids_and_distant_surfaces() {
        let ground = grid(0.0, 0.0, 3, 10.0, |_, _| 0.0);
        let mut slab = grid(5.0, 5.0, 2, 5.0, |_, _| 1.0);
        let n = slab.0.len() as u32;
        let top: Vec<P3> = slab.0.iter().map(|p| [p[0], p[1], 2.0]).collect();
        slab.0.extend(top);
        let up: Vec<_> = slab.1.iter().map(|f| f.map(|i| i + n)).collect();
        slab.1.extend(up);
        assert_eq!(cut_fill(&t(&ground), &t(&slab)), Err(EarthworkError::Overlapping));
        assert_eq!(cut_fill(&t(&ground), &t(&grid(500.0, 0.0, 1, 5.0, |_, _| 0.0))), Err(EarthworkError::Apart));
        assert_eq!(cut_fill(&t(&ground), &t(&(vec![[0.0; 3]], vec![[0, 0, 0]]))), Err(EarthworkError::Empty("design")));
        assert_eq!(cut_fill(&t(&ground), &t(&(vec![[0.0; 3]], vec![[0, 0, 9]]))), Err(EarthworkError::Invalid));
    }

    #[test]
    fn rasters_sample_the_plane_once_per_cell() {
        let m = grid(0.0, 0.0, 6, 5.0, |x, y| 2.0 * x - y);
        let r = Raster::sample(&t(&m), 2.0).unwrap();
        assert_eq!((r.columns, r.rows, r.west, r.north, r.covered_twice), (15, 15, 0.0, 30.0, 0));
        for row in 0..15 {
            for column in 0..15 {
                let [x, y] = r.centre(column, row);
                near(r.z[row * 15 + column], 2.0 * x - y);
            }
        }
        let other = r.sample_like(&t(&grid(0.0, 0.0, 1, 14.0, |_, _| 7.0))).unwrap();
        assert_eq!(other.iter().filter(|z| !z.is_nan()).count(), 49);
        assert!(Raster::sample(&t(&m), 0.0).is_err() && Raster::sample(&t(&m), 1e-4).is_err());
        // cells whose centres fall on shared edges are counted once
        assert_eq!(Raster::sample(&t(&grid(-0.5, -0.5, 8, 1.0, |_, _| 0.0)), 1.0).unwrap().covered_twice, 0);
    }
}
