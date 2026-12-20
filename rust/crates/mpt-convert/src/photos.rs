//! Facade photos from the cameras of a mobile mapping car.
//!
//! Input: oriented perspective photos as the City of Vienna publishes them ("Kappazunder"):
//! `image_meta.txt` (position and rotation of every photo), `interior_orientation.txt` (focal
//! length and pixel size of every camera) and the photos, at any scale, in `<camera>/<name>`.
//!
//! Every wall is a flat panel divided into blocks. A block takes its picture from the photo that
//! sees it best of those with a free line of sight: the scan's own points (cars, trees, poles) and
//! the walls of the other buildings stand in the way. What passes by is in few photos, so a photo
//! that is far from the median of the others costs more, as does one that differs from the
//! neighbouring blocks. Blocks that no photo sees are filled from their neighbours.
//!
//! The photos are laid on the relief of the wall (see relief.rs), not on its plane: a cornice or a
//! window pane is then in the same place in all of them, and what the wall hides of itself is
//! taken from another photo.
//!
//! A wall that was not measured may not be there any more, or never was as high: photos then show
//! the sky or what is behind. Such a wall takes photos only near scan points on its plane.

use crate::lidar::Cloud;
use crate::relief::{Points, Relief};
use anyhow::{bail, Context, Result};
use mpt_format::Texture;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Texel, metres.
pub const PX: f64 = 0.02;
/// Texels and samples along a block's side.
const BLOCK: usize = 24;
const SUB: usize = 4;
/// Photos compared per block.
const VIEWS: usize = 10;
/// Farthest and nearest camera in front of a wall, metres.
const FAR: f64 = 30.0;
const CLOSE: f64 = 1.0;
/// Cell of the grid of obstacles, and the zone in front of a wall that hides nothing (reveals,
/// balconies, the errors of both), metres.
const CELL: f64 = 0.25;
const CLEAR: f64 = 0.7;
/// Least share of a wall that photos must show.
const SHOWN: f64 = 0.3;
/// Least cosine between the line of sight and the wall's normal.
const SLANT: f64 = 0.2;
/// Least share of an unmeasured wall's seen blocks with scan points on them, and how far from
/// those a photo is trusted, blocks.
const FOUND: f64 = 0.25;
const REACH: usize = 3;
/// Least brightness of the sky.
const SKY: f32 = 175.0;
/// Decoded photos kept.
const KEPT: usize = 120;

/// The same for the ground: how far a camera sees it, how low the sight may be, and how high above
/// it things begin to stand in the way.
const GROUND_FAR: f64 = 14.0;
const GROUND_SLANT: f64 = 0.15;
const GROUND_CLEAR: f64 = 0.3;
/// How far from a car the middle of a block has to be, metres.
const BESIDE: f64 = 0.8;
/// Fewer scanned ground points than this in a cell: something stood on it all the time.
const UNDER: u8 = 3;
/// Blocks along a patch of ground, and how far it reaches under its neighbours on every side.
const PATCH: usize = 34;
const OVERLAP: usize = 2;
/// Blocks from seen ground within which unseen ground is made up from it.
const MADE_UP: usize = 7;

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub struct View {
    path: PathBuf,
    sensor: String,
    at: V3,
    /// Local directions of the photo's right, down and forward.
    axes: [V3; 3],
    /// Focal length over the photo's width.
    focal: f64,
}

/// A flat upright piece of wall: `a` + u `d`, between the heights `y`, seen from its outside.
#[derive(Clone, Debug, Default)]
pub struct Panel {
    pub a: [f64; 2],
    pub d: [f64; 2],
    pub length: f64,
    pub y: [f64; 2],
    /// Parts that are wall, and openings in them: u0, u1, y0, y1.
    pub cover: Vec<[f64; 4]>,
    pub holes: Vec<[f64; 4]>,
    /// Its outline as triangles (u, y); empty: the whole rectangle.
    pub shape: Vec<[[f64; 2]; 3]>,
    /// How high the scan measured it; None: it is only known from a map.
    pub measured: Option<f64>,
}

impl Panel {
    pub fn outward(&self) -> [f64; 2] {
        [-self.d[1], self.d[0]]
    }
    fn point(&self, u: f64, y: f64) -> V3 {
        [self.a[0] + u * self.d[0], y, self.a[1] + u * self.d[1]]
    }
}

pub struct Photo {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[u8; 3]>,
    /// Median of the wall beside its openings.
    pub colour: [u8; 3],
    /// Share of the wall that a photo showed.
    pub shown: f64,
    /// The wall's surface: places and triangles.
    pub surface: (Vec<[f64; 3]>, Vec<u32>),
    /// Distances of scan points from it.
    pub misses: Vec<f32>,
}

impl Photo {
    /// The part between these texels (left, right, top, bottom).
    pub fn part(&self, x: [usize; 2], y: [usize; 2]) -> Photo {
        let (x, y) = ([x[0].min(self.w - 1), x[1].min(self.w)], [y[0].min(self.h - 1), y[1].min(self.h)]);
        let rgb: Vec<[u8; 3]> = (y[0]..y[1]).flat_map(|j| self.rgb[j * self.w + x[0]..j * self.w + x[1]].iter().copied()).collect();
        Photo { w: x[1] - x[0], h: y[1] - y[0], rgb, colour: self.colour, shown: self.shown, surface: Default::default(), misses: vec![] }
    }
}

/// Columns of a text table with a header, by name.
fn table(path: &Path) -> Result<Vec<HashMap<String, String>>> {
    let t = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut lines = t.lines();
    let head: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
    Ok(lines.filter(|l| !l.trim().is_empty()).map(|l| head.iter().map(|h| h.to_string()).zip(l.split_whitespace().map(String::from)).collect()).collect())
}

/// The photos in `dir` (that exist), placed in the local frame with this origin.
pub fn read(dir: &Path, origin: V3) -> Result<Vec<View>> {
    let find = |name: &str| [dir.join(name), dir.join("Bild-Meta").join(name)].into_iter().find(|p| p.exists()).with_context(|| format!("no {name} in {}", dir.display()));
    let number = |r: &HashMap<String, String>, k: &str| -> Result<f64> { r.get(k).and_then(|v| v.parse().ok()).with_context(|| format!("photo table: no number in column {k}")) };
    let mut focal = HashMap::new();
    for r in table(&find("interior_orientation.txt")?)? {
        if r.get("type_projection").is_some_and(|t| t == "p") {
            focal.insert(r.get("sensorid").cloned().unwrap_or_default(), number(&r, "c_mm")? / (number(&r, "psu_mm")? * number(&r, "pix_u")?));
        }
    }
    let (mut views, mut missing) = (vec![], 0);
    for r in table(&find("image_meta.txt")?)? {
        let (Some(sensor), Some(name)) = (r.get("sensorid"), r.get("image_name")) else { bail!("photo table: no sensorid or image_name") };
        let Some(&focal) = focal.get(sensor) else { continue };
        let drive = r.get("trajectoryid").map_or("", |t| t);
        let place = [dir.join(sensor).join(name), dir.join(format!("Sensor_{sensor}")).join(name), dir.join(format!("Bild-Rohdaten/Trajektorie_{drive}/Sensor_{sensor}")).join(name)];
        let Some(path) = place.into_iter().find(|p| p.exists()) else {
            missing += 1;
            continue;
        };
        // yaw runs from north to east; pitch lifts the camera from looking at the zenith
        let ((s, c), (sp, cp)) = ((-number(&r, "rz_rad")?).sin_cos(), number(&r, "rx_rad")?.sin_cos());
        if number(&r, "ry_rad")?.abs() > 1e-6 {
            bail!("photo table: cameras with a roll angle are not supported");
        }
        let local = |v: V3| [v[0], v[2], -v[1]];
        views.push(View {
            path,
            sensor: sensor.clone(),
            at: [number(&r, "x_m")? - origin[0], number(&r, "z_m")? - origin[2], origin[1] - number(&r, "y_m")?],
            axes: [local([c, s, 0.0]), local([-s * cp, c * cp, sp]), local([s * sp, -c * sp, cp])],
            focal,
        });
    }
    if views.is_empty() {
        bail!("none of the photos of the table is in {}", dir.display());
    }
    eprintln!("photos: {} oriented photos{}", views.len(), if missing > 0 { format!(", {missing} of the table are not there") } else { String::new() });
    Ok(views)
}

/// What stands between cameras and walls.
pub struct Obstacles {
    min: V3,
    n: [usize; 3],
    /// Per cell: 1 or 2 (and more) points, `WALL` in a building's wall.
    cells: Vec<u8>,
}

impl Obstacles {
    const WALL: u8 = 4;

    pub fn new(cloud: &Cloud, walls: &[[V3; 3]]) -> Obstacles {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in cloud.pos.iter().map(|p| p.map(|v| v as f64)).chain(walls.iter().flatten().copied()) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] - lo[k]).max(0.0) / CELL) as usize + 1);
        let mut o = Obstacles { min: lo, n, cells: vec![0; n.iter().product()] };
        for (p, class) in cloud.pos.iter().zip(&cloud.class) {
            if let (Some(i), true) = (o.cell(p.map(|v| v as f64)), *class != 2) {
                o.cells[i] = (o.cells[i] + 1).min(2);
            }
        }
        for [a, b, c] in walls {
            let side = |p: &V3, q: &V3| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
            let m = (side(a, b).max(side(a, c)).max(side(b, c)) / (0.7 * CELL)) as usize + 1;
            for i in 0..=m {
                for j in 0..=m - i {
                    let (s, t) = (i as f64 / m as f64, j as f64 / m as f64);
                    if let Some(i) = o.cell(std::array::from_fn(|k| a[k] + s * (b[k] - a[k]) + t * (c[k] - a[k]))) {
                        o.cells[i] |= Obstacles::WALL;
                    }
                }
            }
        }
        o
    }

    fn cell(&self, p: V3) -> Option<usize> {
        let i: [f64; 3] = std::array::from_fn(|k| (p[k] - self.min[k]) / CELL);
        (0..3).all(|k| i[k] >= 0.0 && (i[k] as usize) < self.n[k]).then(|| (i[0] as usize * self.n[1] + i[1] as usize) * self.n[2] + i[2] as usize)
    }

    /// The scan has points on the wall's plane at `p`.
    fn solid(&self, p: V3, outward: [f64; 2]) -> bool {
        (-1..=2).any(|k| {
            let t = k as f64 * CELL;
            self.cell([p[0] + t * outward[0], p[1], p[2] + t * outward[1]]).is_some_and(|i| self.cells[i] % Obstacles::WALL > 1)
        })
    }

    /// Nothing but single points from `p` on a wall with this `outward` side to the camera.
    fn free(&self, p: V3, outward: V3, clear: f64, camera: V3) -> bool {
        let v: V3 = std::array::from_fn(|k| camera[k] - p[k]);
        let l = v.iter().map(|v| v * v).sum::<f64>().sqrt();
        let off = dot(v, outward);
        let (mut t, step) = (clear / off, 0.8 * CELL / l);
        let mut hits = 0;
        while t * l < l - 1.5 {
            match self.cell(std::array::from_fn(|k| p[k] + t * v[k])).map_or(0, |i| self.cells[i]) {
                v if v >= Obstacles::WALL => return false,
                2 => hits += 1,
                _ => {}
            }
            if hits > 1 {
                return false;
            }
            t += step;
        }
        true
    }
}

/// A photo and its halves, quarters and eighths.
struct Picture(Vec<(usize, usize, Vec<[u8; 3]>)>);

impl Picture {
    fn load(path: &Path) -> Result<Picture> {
        let im = image::open(path).with_context(|| format!("reading {}", path.display()))?.into_rgb8();
        let (w, h) = (im.width() as usize, im.height() as usize);
        let mut all = vec![(w, h, im.into_raw().chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>())];
        for _ in 0..3 {
            let (w, h, p) = all.last().unwrap();
            let (w2, h2) = ((w / 2).max(1), (h / 2).max(1));
            let mut q = Vec::with_capacity(w2 * h2);
            for j in 0..h2 {
                for i in 0..w2 {
                    let (i1, j1) = ((2 * i + 1).min(w - 1), (2 * j + 1).min(h - 1));
                    let four = [p[2 * j * w + 2 * i], p[2 * j * w + i1], p[j1 * w + 2 * i], p[j1 * w + i1]];
                    q.push(std::array::from_fn(|k| (four.iter().map(|c| c[k] as u32).sum::<u32>() / 4) as u8));
                }
            }
            all.push((w2, h2, q));
        }
        Ok(Picture(all))
    }

    /// Bilinear, at a place given as shares of the width and the height.
    fn at(&self, level: usize, x: f64, y: f64) -> [f32; 3] {
        let (w, h, p) = &self.0[level];
        let (x, y) = ((x * *w as f64 - 0.5).clamp(0.0, *w as f64 - 1.001) as f32, (y * *h as f64 - 0.5).clamp(0.0, *h as f64 - 1.001) as f32);
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let k = j * w + i;
        let (a, b, c, d) = (p[k], p[k + 1], p[k + w], p[k + w + 1]);
        std::array::from_fn(|k| (a[k] as f32 * (1.0 - fx) + b[k] as f32 * fx) * (1.0 - fy) + (c[k] as f32 * (1.0 - fx) + d[k] as f32 * fx) * fy)
    }
}

type Slot = Arc<OnceLock<Option<Picture>>>;

/// The photos decoded last.
#[derive(Default)]
struct Album(Mutex<(u64, HashMap<usize, (u64, Slot)>)>);

impl Album {
    fn get(&self, i: usize, v: &View) -> Slot {
        let slot = {
            let mut g = self.0.lock().unwrap();
            g.0 += 1;
            let now = g.0;
            if !g.1.contains_key(&i) && g.1.len() >= KEPT {
                let old = g.1.iter().min_by_key(|(_, s)| s.0).map(|(k, _)| *k).unwrap();
                g.1.remove(&old);
            }
            let s = g.1.entry(i).or_default();
            s.0 = now;
            s.1.clone()
        };
        slot.get_or_init(|| Picture::load(&v.path).map_err(|e| eprintln!("warning: {e:#}")).ok());
        slot
    }
}

/// A photo laid on the blocks of a panel that it is a candidate for.
struct Laid {
    /// First and past-the-last block, across and down.
    i: [usize; 2],
    j: [usize; 2],
    rgb: Vec<[u8; 3]>,
    gain: [f32; 3],
}

/// The picture of every panel; None where the photos show too little of it.
pub fn lay(views: &[View], panels: &[Panel], obstacles: &Obstacles, cloud: &Cloud) -> Vec<Option<Photo>> {
    let album = Album::default();
    let points = Points::new(cloud);
    // neighbours share photos
    let mut order: Vec<usize> = (0..panels.len()).collect();
    order.sort_by_key(|&i| {
        let c = panels[i].point(panels[i].length / 2.0, 0.0);
        ((c[0] / 25.0).floor() as i64, (c[2] / 25.0).floor() as i64)
    });
    let mut out: Vec<Option<Photo>> = panels.iter().map(|_| None).collect();
    for part in order.chunks(8) {
        let done: Vec<_> = part.par_iter().map(|&i| (i, panel(views, &panels[i], obstacles, &points, &album))).collect();
        for (i, p) in done {
            out[i] = p;
        }
    }
    out
}

fn median(v: &mut [f32]) -> f32 {
    let m = v.len() / 2;
    *v.select_nth_unstable_by(m, f32::total_cmp).1
}

/// A flat piece, in blocks: its top left corner, the ways to the right and down, and its outside.
struct Face {
    at: V3,
    right: V3,
    down: V3,
    out: V3,
    size: [usize; 2],
    far: f64,
    slant: f64,
    clear: f64,
}

impl Face {
    fn point(&self, u: f64, v: f64, e: f64) -> V3 {
        std::array::from_fn(|k| self.at[k] + u * self.right[k] + v * self.down[k] + e * self.out[k])
    }
    /// A place as metres to the right, down and in front.
    fn local(&self, p: V3) -> V3 {
        let r = std::array::from_fn(|k| p[k] - self.at[k]);
        [dot(r, self.right), dot(r, self.down), dot(r, self.out)]
    }
}

/// What lies on a face: the relief of a wall is measured once it is known that photos show it.
enum Ground<'a> {
    Wall(&'a Points<'a>, &'a Panel),
    Known(Relief, &'a HashMap<String, Own>),
}

struct Composed {
    rgb: Vec<[u8; 3]>,
    /// The photo each block was taken from.
    label: Vec<Option<usize>>,
    shown: f64,
    relief: Relief,
}

fn panel(views: &[View], p: &Panel, obstacles: &Obstacles, points: &Points, album: &Album) -> Option<Photo> {
    let side = BLOCK as f64 * PX;
    let (bw, bh) = ((p.length / side).ceil().max(1.0) as usize, ((p.y[1] - p.y[0]) / side).ceil().max(1.0) as usize);
    let w = bw * BLOCK;
    let h = bh * BLOCK;
    let out = p.outward();
    let face = Face { at: p.point(0.0, p.y[1]), right: [p.d[0], 0.0, p.d[1]], down: [0.0, -1.0, 0.0], out: [out[0], 0.0, out[1]], size: [bw, bh], far: FAR, slant: SLANT, clear: CLEAR };
    let covered: Vec<bool> = (0..bw * bh)
        .map(|b| {
            let (u, y) = ((b % bw) as f64 * side, p.y[1] - (b / bw) as f64 * side);
            p.cover.iter().any(|c| c[0] < u + side - 0.01 && c[1] > u + 0.01 && c[2] < y - 0.01 && c[3] > y - side + 0.01)
        })
        .collect();
    let all = covered.iter().filter(|c| **c).count();
    if all == 0 {
        return None;
    }
    let centre = |b: usize| p.point(((b % bw) as f64 + 0.5) * side, p.y[1] - ((b / bw) as f64 + 0.5) * side);
    let found: Vec<bool> = (0..bw * bh).map(|b| covered[b] && (p.measured.is_some() || obstacles.solid(centre(b), out))).collect();
    if (found.iter().filter(|f| **f).count() as f64) < FOUND * SHOWN * all as f64 {
        return None;
    }
    let near = |b: usize| {
        let (i, j) = (b % bw, b / bw);
        (j.saturating_sub(REACH)..(j + REACH + 1).min(bh)).any(|j| (i.saturating_sub(REACH)..(i + REACH + 1).min(bw)).any(|i| found[j * bw + i]))
    };
    let open: Vec<bool> = (0..bw * bh).map(|b| covered[b] && near(b)).collect();
    let Composed { rgb, label, shown, mut relief } = compose(views, &face, Ground::Wall(points, p), [&covered, &found, &open], obstacles, album)?;

    let mut wall: [Vec<f32>; 3] = Default::default();
    for y in (1..h).step_by(3) {
        for x in (1..w).step_by(3) {
            let (u, t) = ((x as f64 + 0.5) * PX, p.y[1] - (y as f64 + 0.5) * PX);
            let b = y / BLOCK * bw + x / BLOCK;
            if covered[b] && label[b].is_some() && !p.holes.iter().any(|o| u > o[0] - 0.1 && u < o[1] + 0.1 && t > o[2] - 0.1 && t < o[3] + 0.1) {
                (0..3).for_each(|k| wall[k].push(rgb[y * w + x][k] as f32));
            }
        }
    }
    if wall[0].is_empty() {
        return None;
    }
    let surface = relief.mesh(p);
    Some(Photo { w, h, rgb, colour: wall.map(|mut v| median(&mut v).round() as u8), shown, surface, misses: std::mem::take(&mut relief.misses) })
}

/// The photos that show a face best, block by block, as one picture. `covered`: blocks that are
/// part of it; `found`: those known to be there; `open`: those that photos may be laid on.
fn compose(views: &[View], face: &Face, ground: Ground, [covered, found, open]: [&[bool]; 3], obstacles: &Obstacles, album: &Album) -> Option<Composed> {
    let side = BLOCK as f64 * PX;
    let [bw, bh] = face.size;
    let (w, h) = (bw * BLOCK, bh * BLOCK);
    let all = covered.iter().filter(|c| **c).count();
    let middle_of = |b: usize| [((b % bw) as f64 + 0.5) * side, ((b / bw) as f64 + 0.5) * side];
    let lift = |u: f64, v: f64| match &ground {
        Ground::Wall(..) => 0.0,
        Ground::Known(r, _) => r.at(((u / PX) as usize).min(w - 1), ((v / PX) as usize).min(h - 1)),
    };
    let centre = |b: usize| {
        let [u, v] = middle_of(b);
        face.point(u, v, lift(u, v))
    };
    // the corners of a block are free of what the car shows of itself
    let clean = |v: &View, b: usize| match &ground {
        Ground::Wall(..) => true,
        Ground::Known(_, own) => own.get(&v.sensor).is_none_or(|own| {
            let [x, y] = middle_of(b);
            [[-1.0, -1.0], [1.0, -1.0], [0.0, 0.0], [-1.0, 1.0], [1.0, 1.0]].iter().all(|d| {
                let c = face.point(x + d[0] * 0.5 * side, y + d[1] * 0.5 * side, lift(x, y));
                let q: V3 = std::array::from_fn(|k| c[k] - v.at[k]);
                let z = dot(v.axes[2], q);
                z > 0.1 && !own.shows(0.5 + v.focal * dot(v.axes[0], q) / z, 0.5 + v.focal * dot(v.axes[1], q) / z)
            })
        }),
    };
    // how well each photo sees each block: texels of the photo per area of wall
    let mut sees: Vec<(usize, Vec<f32>)> = vec![];
    for (n, v) in views.iter().enumerate() {
        let [along, down, off] = face.local(v.at);
        if off < CLOSE || off > FAR || along < -face.far || along > bw as f64 * side + face.far || down < -FAR || down > bh as f64 * side + FAR {
            continue;
        }
        let mut any = false;
        let good: Vec<f32> = (0..bw * bh)
            .map(|b| {
                let c = centre(b);
                let q: V3 = std::array::from_fn(|k| c[k] - v.at[k]);
                let on = v.axes.map(|a| a[0] * q[0] + a[1] * q[1] + a[2] * q[2]);
                if !open[b] || -dot(q, face.out) < face.slant * dot(q, q).sqrt() || on[2] < 0.5 || (on[0] / on[2] * v.focal).abs() > 0.49 || (on[1] / on[2] * v.focal).abs() > 0.49 || !clean(v, b) || !obstacles.free(c, face.out, face.clear, v.at) {
                    return 0.0;
                }
                any = true;
                (-dot(q, face.out) / dot(q, q).powf(1.5)) as f32
            })
            .collect();
        if any {
            sees.push((n, good));
        }
    }
    let best: Vec<Vec<(usize, f32)>> = (0..bw * bh)
        .map(|b| {
            let mut l: Vec<(usize, f32)> = sees.iter().enumerate().filter(|(_, s)| s.1[b] > 0.0).map(|(k, s)| (k, s.1[b])).collect();
            l.sort_by(|a, b| b.1.total_cmp(&a.1));
            l.truncate(VIEWS);
            l
        })
        .collect();
    let visible = best.iter().filter(|l| !l.is_empty()).count() as f64;
    let solid = best.iter().zip(found).filter(|(l, f)| !l.is_empty() && **f).count() as f64;
    let (least, top) = match &ground {
        Ground::Wall(_, p) => (SHOWN, p.measured),
        Ground::Known(..) => (0.0, None),
    };
    if visible == 0.0 || visible < least * all as f64 || solid < FOUND * visible {
        return None;
    }
    let relief = match ground {
        Ground::Wall(points, p) => Relief::measure(points, p, w, h),
        Ground::Known(r, _) => r,
    };
    let centre = |b: usize| face.point(middle_of(b)[0], middle_of(b)[1], 0.0);
    let mut laid: Vec<Option<Laid>> = (0..sees.len())
        .into_par_iter()
        .map(|k| {
            let (mut i, mut j, mut near) = ([usize::MAX, 0], [usize::MAX, 0], f32::MAX);
            for (b, s) in best.iter().enumerate().filter_map(|(b, l)| l.iter().find(|s| s.0 == k).map(|s| (b, s.1))) {
                i = [i[0].min(b % bw), i[1].max(b % bw + 1)];
                j = [j[0].min(b / bw), j[1].max(b / bw + 1)];
                near = near.min(s);
            }
            if i[1] == 0 {
                return None;
            }
            let v = &views[sees[k].0];
            let slot = album.get(sees[k].0, v);
            let im = slot.get()?.as_ref()?;
            // texels of the photo per texel of the panel, where it sees it worst
            let finest = (near as f64).sqrt() * v.focal * im.0[0].0 as f64 * PX;
            let level = (finest.log2().round().max(0.0) as usize).min(im.0.len() - 1);
            let mut rgb = Vec::with_capacity((i[1] - i[0]) * (j[1] - j[0]) * BLOCK * BLOCK);
            for y in j[0] * BLOCK..j[1] * BLOCK {
                for x in i[0] * BLOCK..i[1] * BLOCK {
                    let c = face.point((x as f64 + 0.5) * PX, (y as f64 + 0.5) * PX, relief.at(x, y));
                    let q: V3 = std::array::from_fn(|k| c[k] - v.at[k]);
                    let on = v.axes.map(|a| a[0] * q[0] + a[1] * q[1] + a[2] * q[2]);
                    let z = on[2].max(0.05);
                    rgb.push(im.at(level, 0.5 + v.focal * on[0] / z, 0.5 + v.focal * on[1] / z).map(|c| c.round() as u8));
                }
            }
            Some(Laid { i, j, rgb, gain: [1.0; 3] })
        })
        .collect();

    // means of the candidates' samples, per block
    const S: usize = SUB * SUB;
    let samples = |l: &Laid, b: usize| -> ([[f32; 3]; S], bool) {
        let (x0, y0, wide) = ((b % bw - l.i[0]) * BLOCK, (b / bw - l.j[0]) * BLOCK, (l.i[1] - l.i[0]) * BLOCK);
        let mut m = [[0.0; 3]; S];
        let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
        for y in 0..BLOCK {
            for x in 0..BLOCK {
                let c = l.rgb[(y0 + y) * wide + x0 + x];
                let s = &mut m[y * SUB / BLOCK * SUB + x * SUB / BLOCK];
                for k in 0..3 {
                    s[k] += c[k] as f32 * S as f32 / (BLOCK * BLOCK) as f32;
                    lo[k] = lo[k].min(c[k]);
                    hi[k] = hi[k].max(c[k]);
                }
            }
        }
        // masked by the publisher, or burnt out
        (m, (0..3).all(|k| hi[k] - lo[k] <= 4))
    };
    struct Candidate {
        view: usize,
        good: f32,
        blank: bool,
        s: [[f32; 3]; S],
    }
    let mut seen: Vec<Vec<Candidate>> = best
        .par_iter()
        .enumerate()
        .map(|(b, l)| {
            l.iter()
                .filter_map(|&(view, good)| {
                    let (s, blank) = samples(laid[view].as_ref()?, b);
                    Some(Candidate { view, good, blank, s })
                })
                .collect()
        })
        .collect();
    let middle = |l: &[Candidate]| -> [[f32; 3]; S] {
        std::array::from_fn(|s| {
            std::array::from_fn(|k| {
                let mut v: Vec<f32> = l.iter().filter(|c| !c.blank).map(|c| c.s[s][k]).collect();
                if v.is_empty() {
                    v = l.iter().map(|c| c.s[s][k]).collect();
                }
                median(&mut v)
            })
        })
    };
    // one exposure: every photo is brought to the median of all
    let mut ratio: Vec<[Vec<f32>; 3]> = laid.iter().map(|_| Default::default()).collect();
    for l in seen.iter().filter(|l| l.len() > 2) {
        let m = middle(l);
        for c in l.iter().filter(|c| !c.blank) {
            for s in 0..S {
                (0..3).for_each(|k| ratio[c.view][k].push((m[s][k] + 1.0) / (c.s[s][k] + 1.0)));
            }
        }
    }
    for (l, r) in laid.iter_mut().zip(&mut ratio) {
        if let (Some(l), true) = (l, r[0].len() > 20) {
            l.gain = std::array::from_fn(|k| median(&mut r[k]).clamp(0.7, 1.4));
        }
    }
    for c in seen.iter_mut().flatten() {
        let g = laid[c.view].as_ref().unwrap().gain;
        c.s.iter_mut().for_each(|s| (0..3).for_each(|k| s[k] *= g[k]));
    }
    let cost: Vec<Vec<(usize, f32)>> = seen
        .iter()
        .map(|l| {
            if l.is_empty() {
                return vec![];
            }
            let m = middle(l);
            let top = l.iter().map(|c| c.good).fold(0.0, f32::max);
            l.iter()
                .map(|c| {
                    let e = (0..S).map(|s| (0..3).map(|k| (c.s[s][k] - m[s][k]).abs()).sum::<f32>() / 3.0).sum::<f32>() / S as f32;
                    (c.view, (e / 40.0).min(2.0) + 0.35 * (1.0 - c.good / top) + if c.blank { 1.5 } else { 0.0 })
                })
                .collect()
        })
        .collect();
    let choose = |label: Option<&Vec<Option<usize>>>| -> Vec<Option<usize>> {
        (0..bw * bh)
            .map(|b| {
                let (i, j) = (b % bw, b / bw);
                let beside = [(i > 0).then(|| b - 1), (i + 1 < bw).then(|| b + 1), (j > 0).then(|| b - bw), (j + 1 < bh).then(|| b + bw)];
                let same = |v: usize| label.map_or(0, |l| beside.iter().flatten().filter(|n| l[**n] == Some(v)).count());
                cost[b].iter().map(|&(v, c)| (v, c - 0.12 * same(v) as f32)).min_by(|a, b| a.1.total_cmp(&b.1)).map(|c| c.0)
            })
            .collect()
    };
    let mut label = choose(None);
    for _ in 0..6 {
        label = choose(Some(&label));
    }

    // above what was measured the wall may be gone (a fence is left): then most of it is sky
    if let Some(top) = top {
        let above: Vec<(usize, bool)> = (0..bw * bh)
            .filter(|&b| centre(b)[1] > top + 1.0)
            .filter_map(|b| {
                let c = seen[b].iter().find(|c| Some(c.view) == label[b])?;
                let m: [f32; 3] = std::array::from_fn(|k| c.s.iter().map(|s| s[k]).sum::<f32>() / S as f32);
                Some((b, m[2] >= m[0] && m.iter().sum::<f32>() > 3.0 * SKY))
            })
            .collect();
        if above.iter().filter(|a| a.1).count() * 2 > above.len() {
            above.iter().for_each(|a| label[a.0] = None);
        }
    }
    // nothing but burnt out sky or a mask
    for b in 0..bw * bh {
        if label[b].is_some_and(|v| seen[b].iter().any(|c| c.view == v && c.blank)) {
            label[b] = None;
        }
    }
    let shown = label.iter().filter(|l| l.is_some()).count() as f64 / all as f64;
    if shown < least.max(1e-9) {
        return None;
    }

    // unseen blocks: the mean colour of their neighbours, spreading outwards
    let mut mean: Vec<Option<[f32; 3]>> = (0..bw * bh)
        .map(|b| label[b].map(|v| seen[b].iter().find(|c| c.view == v).unwrap()).map(|c| std::array::from_fn(|k| c.s.iter().map(|s| s[k]).sum::<f32>() / S as f32)))
        .collect();
    while mean.iter().any(Option::is_none) {
        let next: Vec<_> = (0..bw * bh)
            .map(|b| {
                mean[b].or_else(|| {
                    let (mut sum, mut n) = ([0.0; 3], 0.0);
                    for (di, dj) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                        let (i, j) = ((b % bw) as i64 + di, (b / bw) as i64 + dj);
                        if i >= 0 && j >= 0 && i < bw as i64 && j < bh as i64 {
                            if let Some(c) = mean[j as usize * bw + i as usize] {
                                (0..3).for_each(|k| sum[k] += c[k]);
                                n += 1.0;
                            }
                        }
                    }
                    (n > 0.0).then(|| sum.map(|v| v / n))
                })
            })
            .collect();
        mean = next;
    }
    // where each photo was taken from, as texels of the panel and metres in front of it
    let eye: Vec<[f64; 3]> = sees
        .iter()
        .map(|s| {
            let [u, v, off] = face.local(views[s.0].at);
            [u / PX, v / PX, off]
        })
        .collect();
    // a photo reaches into the blocks beside its own only where it was laid there
    let from = |v: usize, x: usize, y: usize| -> Option<[f32; 3]> {
        let l = laid[v].as_ref()?;
        if !(l.i[0] * BLOCK..l.i[1] * BLOCK).contains(&x) || !(l.j[0] * BLOCK..l.j[1] * BLOCK).contains(&y) || relief.hides(x, y, eye[v][0], eye[v][1], eye[v][2]) {
            return None;
        }
        let c = l.rgb[(y - l.j[0] * BLOCK) * (l.i[1] - l.i[0]) * BLOCK + x - l.i[0] * BLOCK];
        Some(std::array::from_fn(|k| c[k] as f32 * l.gain[k]))
    };
    // blocks fade into one another
    let mut rgb = vec![[0u8; 3]; w * h];
    let mut missing = vec![false; w * h];
    rgb.par_chunks_mut(w).zip(missing.par_chunks_mut(w)).enumerate().for_each(|(y, (row, gone))| {
        let fy = (y as f32 + 0.5) / BLOCK as f32 - 0.5;
        for (x, o) in row.iter_mut().enumerate() {
            let fx = (x as f32 + 0.5) / BLOCK as f32 - 0.5;
            let (i, j) = (fx.floor(), fy.floor());
            let here = y / BLOCK * bw + x / BLOCK;
            let (mut sum, mut all) = ([0.0; 3], 0.0);
            // the same photo is often that of all four
            let mut last: Option<(usize, Option<[f32; 3]>)> = None;
            for (di, dj) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let part = (1.0 - (fx - i - di).abs()) * (1.0 - (fy - j - dj).abs());
                let at = |v: f32, n: usize| v.clamp(0.0, n as f32 - 1.0) as usize;
                let b = at(j + dj, bh) * bw + at(i + di, bw);
                let c = match label[b] {
                    Some(v) => match last {
                        Some((u, c)) if u == v => c,
                        _ => {
                            let c = from(v, x, y);
                            last = Some((v, c));
                            c
                        }
                    },
                    None => mean[b],
                };
                if let Some(c) = c {
                    (0..3).for_each(|k| sum[k] += part * c[k]);
                    all += part;
                }
            }
            if all > 0.02 {
                *o = sum.map(|v| (v / all).clamp(0.0, 255.0).round() as u8);
            } else if let Some(c) = best[here].iter().find_map(|b| from(b.0, x, y)) {
                // hidden from those by the wall's own relief
                *o = c.map(|v| v.clamp(0.0, 255.0).round() as u8);
            } else {
                gone[x] = true;
            }
        }
    });
    crate::relief::spread_colours(&mut rgb, &missing, w, h);

    Some(Composed { rgb, label, shown, relief })
}

/// Where the photos of a camera show the car that carries it, or a mask: cells of a grid.
struct Own(Vec<bool>);

impl Own {
    const N: usize = 128;
    /// Rows where that is looked for, as a share of the height: the ground right beside the car.
    const FROM: f64 = 0.7;

    fn shows(&self, x: f64, y: f64) -> bool {
        let at = |v: f64| ((v * Own::N as f64).max(0.0) as usize).min(Own::N - 1);
        self.0[at(y) * Own::N + at(x)]
    }

    /// What stays while the car drives on is its own: a mask has no change at all, and the car
    /// differs from the mean ground. Of a camera that sees it only the part above it is used.
    fn find(views: &[View]) -> HashMap<String, Own> {
        const N: usize = Own::N;
        let mut sensors: HashMap<&str, Vec<&View>> = HashMap::new();
        views.iter().filter(|v| v.axes[2][1].abs() < 0.5).for_each(|v| sensors.entry(&v.sensor).or_default().push(v));
        let seen: Vec<(&str, Vec<[f32; 3]>, Vec<bool>)> = sensors
            .into_iter()
            .filter(|(_, l)| l.len() >= 12)
            .map(|(s, l)| {
                let small: Vec<Vec<[u8; 3]>> = l
                    .par_iter()
                    .step_by(l.len().div_ceil(40))
                    .filter_map(|v| image::open(&v.path).ok())
                    .map(|im| image::imageops::thumbnail(&im.into_rgb8(), N as u32, N as u32).pixels().map(|p| p.0).collect())
                    .collect();
                if small.is_empty() {
                    return (s, vec![[0.0; 3]; N * N], vec![false; N * N]);
                }
                let mid = |c: usize, k: usize| median(&mut small.iter().map(|p| p[c][k] as f32).collect::<Vec<_>>());
                let m: Vec<[f32; 3]> = (0..N * N).map(|c| std::array::from_fn(|k| mid(c, k))).collect();
                let still = (0..N * N).map(|c| median(&mut small.iter().map(|p| (0..3).map(|k| (p[c][k] as f32 - m[c][k]).abs()).sum::<f32>()).collect::<Vec<_>>()) < 4.0).collect();
                (s, m, still)
            })
            .collect();
        let low = (Own::FROM * N as f64) as usize * N..N * N;
        let mut all: [Vec<f32>; 3] = Default::default();
        seen.iter().flat_map(|s| &s.1[low.clone()]).for_each(|c| (0..3).for_each(|k| all[k].push(c[k])));
        if all[0].is_empty() {
            return HashMap::new();
        }
        let ground = all.map(|mut v| median(&mut v));
        seen.into_iter()
            .map(|(s, m, still)| {
                let odd: Vec<usize> = low.clone().filter(|&c| (0..3).map(|k| (m[c][k] - ground[k]).abs()).sum::<f32>() > 120.0).collect();
                let from = if odd.len() * 50 > low.len() { (odd[0] / N).saturating_sub(4) } else { N };
                let near = |c: usize| (-2i64..=2).any(|j| (-2i64..=2).any(|i| {
                    let (x, y) = ((c % N) as i64 + i, (c / N) as i64 + j);
                    (0..N as i64).contains(&x) && (0..N as i64).contains(&y) && still[y as usize * N + x as usize]
                }));
                let own: Vec<bool> = (0..N * N).map(|c| c >= low.start && (c / N >= from || near(c))).collect();
                eprintln!("photos: camera {s}: the car or a mask takes {:.0} % of the picture", 100.0 * own.iter().filter(|o| **o).count() as f64 / (N * N) as f64);
                (s.to_string(), Own(own))
            })
            .collect()
    }
}

/// The ground from above, as the car's photos show it, where they do.
pub struct Mosaic {
    x0: f64,
    z0: f64,
    /// Squares of `SIDE` texels; black is unknown.
    tiles: HashMap<[i64; 2], Vec<[u8; 3]>>,
}

impl Mosaic {
    const SIDE: usize = PATCH * BLOCK;

    /// Mean of the known texels in [xa, xb] x [za, zb], 0..1; None when that is less than half.
    pub fn mean(&self, xa: f64, za: f64, xb: f64, zb: f64) -> Option<[f32; 3]> {
        let range = |a: f64, b: f64, o: f64| {
            let i = ((a - o) / PX + 0.01).floor() as i64;
            i..(((b - o) / PX - 0.01).ceil() as i64).max(i + 1)
        };
        let (mut s, mut n, mut all) = ([0u32; 3], 0, 0);
        let side = Mosaic::SIDE as i64;
        let mut last: Option<([i64; 2], Option<&Vec<[u8; 3]>>)> = None;
        for j in range(za, zb, self.z0) {
            for i in range(xa, xb, self.x0) {
                let key = [i.div_euclid(side), j.div_euclid(side)];
                let t = match last {
                    Some((k, t)) if k == key => t,
                    _ => self.tiles.get(&key),
                };
                last = Some((key, t));
                all += 1;
                if let Some(c) = t.map(|t| t[(j.rem_euclid(side) * side + i.rem_euclid(side)) as usize]).filter(|c| *c != [0; 3]) {
                    (0..3).for_each(|k| s[k] += c[k] as u32);
                    n += 1;
                }
            }
        }
        (2 * n >= all).then(|| s.map(|v| v as f32 / (255 * n) as f32))
    }

    /// Photos show something of [xa, xb] x [za, zb].
    pub fn covers(&self, xa: f64, za: f64, xb: f64, zb: f64) -> bool {
        let side = Mosaic::SIDE as f64 * PX;
        self.tiles.keys().any(|k| {
            let (x, z) = (self.x0 + k[0] as f64 * side, self.z0 + k[1] as f64 * side);
            x < xb && x + side > xa && z < zb && z + side > za
        })
    }

    /// Brings `o` to the light of the photos: the medians of both where both know the ground.
    pub fn adapt(&self, o: &mut crate::appearance::Ortho) {
        let pairs: Vec<([f32; 3], [f32; 3])> = (0..o.rgb.len())
            .into_par_iter()
            .step_by(5)
            .filter_map(|k| {
                let (x, z) = (o.x0 + (k % o.w) as f64 * o.px, o.z0 + (k / o.w) as f64 * o.px);
                Some((self.mean(x, z, x + 0.1, z + 0.1)?, o.rgb[k])).filter(|p| !p.1[0].is_nan())
            })
            .collect();
        if pairs.len() < 100 {
            return;
        }
        let mid = |f: &dyn Fn(&([f32; 3], [f32; 3])) -> f32| median(&mut pairs.iter().map(f).collect::<Vec<_>>());
        let gain: [f32; 3] = std::array::from_fn(|k| (mid(&|p| p.0[k]) / mid(&|p| p.1[k]).max(0.02)).clamp(0.5, 1.6));
        eprintln!("ground: the aerial photo is brought to the light of the car's photos, x {:.2} {:.2} {:.2}", gain[0], gain[1], gain[2]);
        o.rgb.par_iter_mut().for_each(|c| (0..3).for_each(|k| c[k] = (c[k] * gain[k]).min(1.0)));
    }
}

/// Lays the photos on the ground: `known` at the cells that have been scanned, `height` anywhere.
pub fn ground(views: &[View], extent: [f64; 4], known: impl Fn(f64, f64) -> bool + Sync, height: impl Fn(f64, f64) -> f64 + Sync, cloud: &Cloud, obstacles: &Obstacles) -> Mosaic {
    let side = BLOCK as f64 * PX;
    let [x0, z0, x1, z1] = extent;
    let core = PATCH as f64 * side;
    let own = Own::find(views);
    // around parked cars photos show their sides, their wheels and the dark below them
    let (pw, ph) = (((x1 - x0) / CELL).ceil() as usize + 1, ((z1 - z0) / CELL).ceil() as usize + 1);
    // a car that drove by stood there a moment only: the scan saw the ground under it too
    let mut stands = vec![0u8; pw * ph];
    let mut floor = vec![0u8; pw * ph];
    for (p, c) in cloud.pos.iter().zip(&cloud.class).filter(|(_, c)| **c <= 2) {
        let (x, y, z) = (p[0] as f64, p[1] as f64, p[2] as f64);
        if x >= x0 && z >= z0 && x < x1 && z < z1 {
            let k = ((z - z0) / CELL) as usize * pw + ((x - x0) / CELL) as usize;
            if *c == 2 {
                floor[k] = floor[k].saturating_add(1);
            } else if stands[k] < 8 && (0.25..2.2).contains(&(y - height(x, z))) {
                stands[k] += 1;
            }
        }
    }
    let parked: Vec<bool> = (0..pw * ph).map(|k| stands[k] >= 8 && floor[k] < UNDER).collect();
    let beside = |x: f64, z: f64| {
        let reach = |v: f64, o: f64, n: usize| ((v - BESIDE - o) / CELL).max(0.0) as usize..(((v + BESIDE - o) / CELL).max(0.0) as usize + 1).min(n);
        reach(z, z0, ph).any(|j| reach(x, x0, pw).any(|i| parked[j * pw + i]))
    };
    let album = Album::default();
    let (nx, nz) = (((x1 - x0) / core).ceil() as i64, ((z1 - z0) / core).ceil() as i64);
    let wide = PATCH + 2 * OVERLAP;
    let corner = |q: [i64; 2]| [x0 + (q[0] * PATCH as i64 - OVERLAP as i64) as f64 * side, z0 + (q[1] * PATCH as i64 - OVERLAP as i64) as f64 * side];
    let mut patches: HashMap<[i64; 2], Vec<[u8; 3]>> = HashMap::new();
    let (mut seen, mut total, mut made) = (0, 0, 0);
    // in the order of the street, so that neighbours share photos
    let order: Vec<[i64; 2]> = (0..nz).flat_map(|j| (0..nx).map(move |i| [i, j])).collect();
    let reach = core + GROUND_FAR;
    let order: Vec<[i64; 2]> = order.into_iter().filter(|q| {
        let c = corner(*q);
        views.iter().any(|v| v.at[0] > c[0] - GROUND_FAR && v.at[0] < c[0] + reach + 2.0 && v.at[2] > c[1] - GROUND_FAR && v.at[2] < c[1] + reach + 2.0)
    }).collect();
    for part in order.chunks(8) {
        let done: Vec<_> = part
            .par_iter()
            .filter_map(|&q| {
                let [x, z] = corner(q);
                let covered: Vec<bool> = (0..wide * wide).map(|b| known(x + ((b % wide) as f64 + 0.5) * side, z + ((b / wide) as f64 + 0.5) * side)).collect();
                if !covered.contains(&true) {
                    return None;
                }
                let open: Vec<bool> = (0..wide * wide).map(|b| covered[b] && !beside(x + ((b % wide) as f64 + 0.5) * side, z + ((b / wide) as f64 + 0.5) * side)).collect();
                let at = |k: usize| [x + ((k % (wide * BLOCK)) as f64 + 0.5) * PX, z + ((k / (wide * BLOCK)) as f64 + 0.5) * PX];
                let y: Vec<f32> = (0..(wide * BLOCK).pow(2)).map(|k| height(at(k)[0], at(k)[1]) as f32).collect();
                let base = y.iter().copied().fold(f32::MAX, f32::min);
                let relief = Relief::known(wide * BLOCK, wide * BLOCK, y.into_iter().map(|v| v - base).collect());
                let face = Face { at: [x, base as f64, z], right: [1.0, 0.0, 0.0], down: [0.0, 0.0, 1.0], out: [0.0, 1.0, 0.0], size: [wide; 2], far: GROUND_FAR, slant: GROUND_SLANT, clear: GROUND_CLEAR };
                let mut c = compose(views, &face, Ground::Known(relief, &own), [&covered, &covered, &open], obstacles, &album)?;
                let made = make_up(&mut c.rgb, &c.label, &covered, wide);
                Some((q, c.rgb, [c.label.iter().flatten().count(), covered.iter().filter(|c| **c).count(), made]))
            })
            .collect();
        for (q, rgb, n) in done {
            (seen, total, made) = (seen + n[0], total + n[1], made + n[2]);
            patches.insert(q, rgb);
        }
    }
    // patches fade into one another where they overlap
    let (w, o) = (wide * BLOCK, OVERLAP * BLOCK);
    let tiles: HashMap<[i64; 2], Vec<[u8; 3]>> = patches
        .par_iter()
        .map(|(q, _)| {
            let near: Vec<(i64, i64, &Vec<[u8; 3]>)> = (-1..=1).flat_map(|j| (-1..=1).map(move |i| (i, j))).filter_map(|(i, j)| Some((i, j, patches.get(&[q[0] + i, q[1] + j])?))).collect();
            let rgb = (0..Mosaic::SIDE * Mosaic::SIDE)
                .map(|k| {
                    let (x, y) = ((k % Mosaic::SIDE + o) as i64, (k / Mosaic::SIDE + o) as i64);
                    let (mut s, mut n) = ([0.0f32; 3], 0.0);
                    for (i, j, p) in &near {
                        let (x, y) = (x - i * Mosaic::SIDE as i64, y - j * Mosaic::SIDE as i64);
                        if x < 0 || y < 0 || x >= w as i64 || y >= w as i64 {
                            continue;
                        }
                        let c = p[y as usize * w + x as usize];
                        if c != [0; 3] {
                            let ramp = |v: i64| ((v.min(w as i64 - 1 - v) as f32 + 0.5) / (2 * o) as f32).min(1.0);
                            let t = ramp(x) * ramp(y);
                            (0..3).for_each(|k| s[k] += t * c[k] as f32);
                            n += t;
                        }
                    }
                    if n > 0.0 { s.map(|v| (v / n).round() as u8) } else { [0; 3] }
                })
                .collect();
            (*q, rgb)
        })
        .collect();
    eprintln!(
        "ground: the car's photos show {:.0} % of {:.0} m² of scanned ground; {:.0} % more is made up from beside it",
        100.0 * seen as f64 / total.max(1) as f64,
        total as f64 * side * side * (PATCH as f64 / wide as f64).powi(2),
        100.0 * made as f64 / total.max(1) as f64
    );
    Mosaic { x0, z0, tiles }
}

/// Unseen blocks near seen ones keep the smooth colour that has spread into them and get the grain
/// of the plainest seen block nearby; all others become unknown (black). How many were made up.
fn make_up(rgb: &mut [[u8; 3]], label: &[Option<usize>], covered: &[bool], bw: usize) -> usize {
    let w = bw * BLOCK;
    let texels = move |b: usize| (0..BLOCK * BLOCK).map(move |t| (b / bw * BLOCK + t / BLOCK) * w + b % bw * BLOCK + t % BLOCK);
    let plain: Vec<f32> = (0..label.len())
        .map(|b| {
            if label[b].is_none() {
                return f32::MAX;
            }
            let v: Vec<f32> = texels(b).map(|t| rgb[t][1] as f32).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            v.iter().map(|v| (v - m).powi(2)).sum::<f32>()
        })
        .collect();
    // what is really there is never black
    rgb.iter_mut().filter(|c| **c == [0; 3]).for_each(|c| *c = [1; 3]);
    let mut made = 0;
    let mut grain: Vec<(usize, Vec<[i16; 3]>)> = vec![];
    for b in (0..label.len()).filter(|&b| label[b].is_none()) {
        let (x, y) = (b % bw, b / bw);
        let mut near: Vec<(usize, usize)> = (y.saturating_sub(MADE_UP)..(y + MADE_UP + 1).min(bw))
            .flat_map(|j| (x.saturating_sub(MADE_UP)..(x + MADE_UP + 1).min(bw)).map(move |i| (i.abs_diff(x).max(j.abs_diff(y)), j * bw + i)))
            .filter(|n| label[n.1].is_some())
            .collect();
        if !covered[b] || near.is_empty() {
            grain.push((b, vec![]));
            continue;
        }
        near.sort_unstable();
        let first = near[0].0;
        let from = near.iter().filter(|n| n.0 <= first + 2).min_by(|a, b| plain[a.1].total_cmp(&plain[b.1])).unwrap().1;
        let mut mean = [0i32; 3];
        texels(from).for_each(|t| (0..3).for_each(|k| mean[k] += rgb[t][k] as i32));
        let mean = mean.map(|v| v / (BLOCK * BLOCK) as i32);
        // turned over, so that the copies do not repeat
        let turn = (b * 2654435761) >> 7;
        let all: Vec<usize> = texels(from).collect();
        grain.push((b, (0..BLOCK * BLOCK).map(|t| {
            let (mut i, mut j) = (t % BLOCK, t / BLOCK);
            if turn & 1 > 0 { i = BLOCK - 1 - i }
            if turn & 2 > 0 { j = BLOCK - 1 - j }
            if turn & 4 > 0 { (i, j) = (j, i) }
            let c = rgb[all[j * BLOCK + i]];
            std::array::from_fn(|k| (c[k] as i32 - mean[k]).clamp(-25, 25) as i16)
        }).collect()));
        made += 1;
    }
    for (b, g) in grain {
        for (n, t) in texels(b).enumerate() {
            rgb[t] = if g.is_empty() { [0; 3] } else { std::array::from_fn(|k| (rgb[t][k] as i16 + g[n][k]).clamp(1, 255) as u8) };
        }
    }
    made
}

/// One picture of the photos `which` of `all`, and the top left corner of each in it. `shrink`:
/// texels of a photo along one of the picture's.
pub struct Atlas {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[u8; 3]>,
    pub at: HashMap<usize, [usize; 2]>,
}

impl Atlas {
    /// Largest side of a picture that every graphics card takes.
    const LARGEST: usize = 8192;
    const EDGE: usize = 8;

    pub fn new(all: &[Option<Photo>], which: &[usize]) -> Atlas {
        let mut list: Vec<(usize, &Photo)> = which.iter().filter_map(|&i| all[i].as_ref().map(|p| (i, p))).collect();
        list.sort_by_key(|(i, p)| (std::cmp::Reverse(p.h), *i));
        let outer = |v: usize| v + 2 * Atlas::EDGE;
        let area: usize = list.iter().map(|(_, p)| outer(p.w) * outer(p.h)).sum();
        let widest = list.iter().map(|(_, p)| outer(p.w)).max().unwrap_or(16);
        let w = (((area as f64 * 1.1).sqrt() as usize).max(widest)).div_ceil(16) * 16;
        // shelves, highest first
        let (mut x, mut y, mut shelf) = (0, 0, 0);
        let mut at = HashMap::new();
        for (i, p) in &list {
            if x + outer(p.w) > w {
                (x, y, shelf) = (0, y + shelf, 0);
            }
            at.insert(*i, [x + Atlas::EDGE, y + Atlas::EDGE]);
            x += outer(p.w);
            shelf = shelf.max(outer(p.h));
        }
        let h = (y + shelf).max(16).div_ceil(16) * 16;
        let mut rgb = vec![[128u8; 3]; w * h];
        for (i, p) in &list {
            let [x0, y0] = at[i];
            for y in 0..outer(p.h) {
                for x in 0..outer(p.w) {
                    let inside = |v: usize, n: usize| v.saturating_sub(Atlas::EDGE).min(n - 1);
                    rgb[(y0 - Atlas::EDGE + y) * w + x0 - Atlas::EDGE + x] = p.rgb[inside(y, p.h) * p.w + inside(x, p.w)];
                }
            }
        }
        Atlas { w, h, rgb, at }
    }

    /// Place in the picture of a point on a panel, texels from the photo's left and top.
    pub fn uv(&self, photo: usize, x: f64, y: f64) -> [f32; 2] {
        let o = self.at[&photo];
        [((o[0] as f64 + x) / self.w as f64) as f32, ((o[1] as f64 + y) / self.h as f64) as f32]
    }

    /// As JPEG, `shrink` times smaller (more when it would be too large).
    pub fn texture(&self, shrink: usize) -> Texture {
        let n = shrink.max(self.w.max(self.h).div_ceil(Atlas::LARGEST));
        let (w, h) = (self.w.div_ceil(n), self.h.div_ceil(n));
        let mut small = vec![0u8; w * h * 3];
        small.par_chunks_mut(w * 3).enumerate().for_each(|(j, row)| {
            for i in 0..w {
                let (mut s, mut c) = ([0u32; 3], 0);
                for y in j * n..((j + 1) * n).min(self.h) {
                    for x in i * n..((i + 1) * n).min(self.w) {
                        (0..3).for_each(|k| s[k] += self.rgb[y * self.w + x][k] as u32);
                        c += 1;
                    }
                }
                (0..3).for_each(|k| row[i * 3 + k] = ((s[k] + c / 2) / c) as u8);
            }
        });
        crate::appearance::jpeg(&small, w, h, 85, 33071)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall 6 x 4 m at z = 0 with its outside south (positive z): left half red, right half
    /// blue, a white stripe 1 m high along its top; photographed from three places 5 m away.
    /// The middle photo shows a green lorry the others do not; a tree hides the rest of nothing.
    #[test]
    fn photos_are_laid_on_the_wall_they_show() {
        let dir = std::env::temp_dir().join(format!("mpt_photos_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("7")).unwrap();
        let mut meta = String::from("trajectoryid sensorid imageid epoch_s image_name x_m y_m z_m rx_rad ry_rad rz_rad\n");
        let n = 400usize;
        let eyes = [1.0, 2.0, 3.0, 4.0, 5.0];
        for (i, x) in eyes.iter().enumerate() {
            // camera at (x, 5 m south, 2 m up) that looks north: local -z
            let mut im = image::RgbImage::new(n as u32, n as u32);
            for (u, v, p) in im.enumerate_pixels_mut() {
                let (dx, dy) = (((u as f64 + 0.5) / n as f64 - 0.5) / 0.5, ((v as f64 + 0.5) / n as f64 - 0.5) / 0.5);
                let (wx, wy) = (x + 5.0 * dx, 2.0 - 5.0 * dy);
                let noise = ((u * 7 + v * 13) % 11) as u8;
                p.0 = if i == 2 && (1.5..4.5).contains(&wx) && wy < 2.0 {
                    [10, 200 + noise, 10]
                } else if !(0.0..6.0).contains(&wx) || wy > 4.0 {
                    [90 + noise, 90, 90]
                } else if wy > 3.0 {
                    [230 + noise; 3]
                } else if wx < 3.0 {
                    [200 + noise, 20, 20]
                } else {
                    [20, 20, 200 + noise]
                };
            }
            im.save(dir.join("7").join(format!("{i}.png"))).unwrap();
            meta += &format!("1 7 {i} 0 {i}.png {} {} {} -1.570796327 0.0 0.0\n", 100.0 + x, 200.0 - 5.0, 52.0);
        }
        meta += "1 7 9 0 not_there.png 0 0 0 0 0 0\n";
        std::fs::write(dir.join("image_meta.txt"), meta).unwrap();
        std::fs::write(dir.join("interior_orientation.txt"), "sensorid type_projection c_mm psu_mm psv_mm pix_u pix_v dh_m pitch_rad\n7 p 2.0 0.01 0.01 400 400 2 0\n").unwrap();
        let views = read(&dir, [100.0, 200.0, 50.0]).unwrap();
        assert_eq!(views.len(), 5);

        let wall = Panel { a: [0.0, 0.0], d: [1.0, 0.0], length: 6.0, y: [0.0, 4.0], cover: vec![[0.0, 6.0, 0.0, 4.0]], holes: vec![[3.0, 6.0, 0.0, 4.0]], shape: vec![], measured: Some(4.0) };
        // a hedge 2 m in front of the first metre, 1.2 m high
        let mut cloud = Cloud::default();
        for k in 0..20_000 {
            cloud.pos.push([(k % 100) as f32 * 0.01 - 0.2, (k / 100 % 100) as f32 * 0.012, 2.0 + (k % 7) as f32 * 0.01]);
            cloud.class.push(1);
        }
        let away = Panel { a: [6.0, -0.3], d: [-1.0, 0.0], ..wall.clone() };
        let front = [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [6.0, 4.0, 0.0]];
        // the scan has no points of this one
        let gone = Panel { measured: None, ..wall.clone() };
        // a fence of which only the first metre was measured; the rest is the photo's blue and white
        let fence = Panel { a: [3.0, 0.0], length: 3.0, cover: vec![[0.0, 3.0, 0.0, 4.0]], holes: vec![], measured: Some(0.5), ..wall.clone() };
        let got = lay(&views, &[wall, away, gone, fence], &Obstacles::new(&cloud, &[front]), &cloud);
        assert!(got[2].is_none(), "no scan points on it");
        assert!(got[3].as_ref().is_some_and(|p| p.shown > 0.85), "dark blue is not the sky");
        std::fs::remove_dir_all(&dir).ok();
        assert!(got[1].is_none(), "its outside is turned away");
        let p = got[0].as_ref().unwrap();
        let at = |x: f64, y: f64| p.rgb[((4.0 - y) / PX) as usize * p.w + (x / PX) as usize];
        assert!(at(0.3, 2.0)[0] > 190 && at(2.8, 2.5)[0] > 190 && at(2.8, 2.5)[2] < 40, "{:?}", at(2.8, 2.5));
        assert!(at(3.2, 2.5)[2] > 190 && at(3.2, 2.5)[0] < 40 && at(5.5, 1.0)[2] > 190);
        assert!(at(2.0, 3.2)[1] > 215 && at(2.0, 2.8)[1] < 40);
        for x in [1.7, 2.5, 3.5, 4.3] {
            assert!(at(x, 1.0)[1] < 60, "the lorry at {x}: {:?}", at(x, 1.0));
        }
        assert!(p.colour[0] > 190 && p.colour[2] < 60, "{:?}", p.colour);
        assert!(p.shown > 0.85, "{}", p.shown);

        let atlas = Atlas::new(&got, &[0, 1]);
        let uv = atlas.uv(0, 10.0, 20.0);
        assert_eq!(atlas.rgb[(uv[1] * atlas.h as f32) as usize * atlas.w + (uv[0] * atlas.w as f32) as usize], p.rgb[20 * p.w + 10]);
    }

    /// Red paving with a white line, grey from 3 m east on; seen by cameras 2 m above it that look
    /// north and show a green bonnet. A car stands on it where nothing is measured; one that drove
    /// by left its points where the ground was measured as well.
    #[test]
    fn photos_are_laid_on_the_ground_without_the_car() {
        let dir = std::env::temp_dir().join(format!("mpt_ground_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("7")).unwrap();
        let n = 300usize;
        let mut meta = String::from("trajectoryid sensorid imageid epoch_s image_name x_m y_m z_m rx_rad ry_rad rz_rad\n");
        for i in 0..16 {
            let z = -(i as f64); // drives north
            let mut im = image::RgbImage::new(n as u32, n as u32);
            for (u, v, p) in im.enumerate_pixels_mut() {
                let (dx, dy) = (((u as f64 + 0.5) / n as f64 - 0.5) / 0.5, ((v as f64 + 0.5) / n as f64 - 0.5) / 0.5);
                let noise = ((u * 7 + v * 13 + i * 5) % 11) as u8;
                p.0 = if dy > 0.75 && dx.abs() < 0.6 {
                    [0, 250, 0]
                } else if dy < 0.02 {
                    [100, 100, 240]
                } else {
                    let (x, z) = (2.0 * dx / dy, z - 2.0 / dy);
                    if x > 3.0 { [120 + noise; 3] } else if (z + 12.0).abs() < 0.1 { [240 + noise; 3] } else { [150 + noise, 60, 60] }
                };
            }
            im.save(dir.join("7").join(format!("{i}.png"))).unwrap();
            meta += &format!("1 7 {i} 0 {i}.png 0 {} 2 -1.570796327 0.0 0.0\n", -z);
        }
        std::fs::write(dir.join("image_meta.txt"), meta).unwrap();
        std::fs::write(dir.join("interior_orientation.txt"), "sensorid type_projection c_mm psu_mm psv_mm pix_u pix_v dh_m pitch_rad\n7 p 1.5 0.01 0.01 300 300 2 0\n").unwrap();
        let views = read(&dir, [0.0; 3]).unwrap();
        // the car, 2 x 1.5 x 1 m, beside the way
        let mut cloud = Cloud::default();
        for k in 0..40_000 {
            cloud.pos.push([-3.0 + (k % 21) as f32 * 0.1, 0.1 + (k / 21 % 10) as f32 * 0.1, -14.0 + (k / 210 % 16) as f32 * 0.1]);
            cloud.class.push(1);
        }
        // the one that drove by, on measured ground
        for k in 0..20_000 {
            cloud.pos.push([1.5 + (k % 10) as f32 * 0.1, 0.3 + (k / 10 % 10) as f32 * 0.1, -9.0 + (k / 100 % 20) as f32 * 0.1]);
            cloud.class.push(0);
            cloud.pos.push([1.5 + (k % 10) as f32 * 0.1, 0.0, -9.0 + (k / 100 % 20) as f32 * 0.1]);
            cloud.class.push(2);
        }
        let known = |x: f64, z: f64| x.abs() < 6.0 && z < 0.0 && z > -20.0;
        let m = ground(&views, [-10.0, -30.0, 10.0, 2.0], known, |_, _| 0.0, &cloud, &Obstacles::new(&cloud, &[]));
        std::fs::remove_dir_all(&dir).ok();
        let at = |x: f64, z: f64| m.mean(x - 0.03, z - 0.03, x + 0.03, z + 0.03).map(|c| c.map(|v| (v * 255.0) as i32));
        for z in [-5.0, -8.1, -10.5, -15.2] {
            let c = at(0.3, z).unwrap();
            assert!(c[0] > 140 && c[1] < 80, "{z}: {c:?}");
        }
        assert!(at(0.3, -12.0).unwrap()[1] > 200 && at(0.3, -12.3).unwrap()[1] < 90 && at(0.3, -11.7).unwrap()[1] < 90);
        // where it passed the photos are laid
        let c = at(1.0, -8.4).unwrap();
        assert!(c[0] > 140 && c[1] < 80, "{c:?}");
        let c = at(4.0, -9.0).unwrap();
        assert!((c[0] - c[1]).abs() < 5, "{c:?}");
        // under the car: made up from the paving
        let c = at(-2.0, -13.2).unwrap();
        assert!(c[0] > 110 && c[0] > c[1] + 40, "{c:?}");
        assert!(at(8.0, -9.0).is_none());
    }
}
