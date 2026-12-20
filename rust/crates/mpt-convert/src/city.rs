//! Closed buildings from two sources: a city model's footprints and heights, and the facades that
//! a scan from the street measured.
//!
//! The scan sees a street front only; the city knows the whole outline, less exactly. Outline
//! edges that run along a measured facade are moved onto it (a corner goes where its two facades
//! meet), each part is raised to the city's height, and walls stand only where the parts of a
//! building differ in height. With the city's roof model its parts take their roofs' planes
//! (`roofs.rs`). Every wall keeps where it came from.
//!
//! In plan (x east, z south) the inside is to the left of an outline edge seen from above, and
//! distances from an edge are positive towards the outside.

use crate::appearance::Ortho;
use crate::mesh::MeshData;
use crate::roofs::{Plane, Roofs};
use crate::photos::{Atlas, Panel};
use crate::street::{Skin, Facade, Street};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

/// Farthest that an outline edge is from its facade, metres.
const NEAR: f64 = 0.6;
/// Largest difference in height between scan and city before the building counts as changed, metres.
pub const CHANGED: f64 = 1.5;
/// Vertices closer than this are one, metres.
pub(crate) const WELD: f64 = 0.01;
/// Heights closer than this at one corner are one, metres.
const LEVEL: f64 = 0.03;

pub(crate) type V2 = [f64; 2];

/// A part of a building under one plane: rings of vertex numbers.
#[derive(Clone)]
pub(crate) struct Part {
    pub building: String,
    pub rings: Vec<Vec<usize>>,
    /// Underside of an overhang; None: it stands on the ground.
    pub under: Option<f64>,
    pub ground: f64,
    /// Its highest point.
    pub top: f64,
    /// None: level at `top`.
    pub roof: Option<Plane>,
}

/// An outline edge on a measured facade, after moving.
#[derive(Clone, Debug)]
pub struct Measured {
    pub a: V2,
    pub b: V2,
    /// How far the city's edge was moved.
    pub offset: f64,
    pub rmse: f64,
}

/// An opening on a wall: its lower corners and its heights.
#[derive(Clone, Debug)]
pub struct Cut {
    pub a: V2,
    pub b: V2,
    pub y: V2,
    pub door: bool,
    /// The facade it was measured on.
    facade: usize,
}

pub struct House {
    pub id: String,
    pub pos: Vec<[f64; 3]>,
    pub walls: Vec<[u32; 3]>,
    /// Roofs and floors.
    pub flats: Vec<[u32; 3]>,
    /// The roof plane that each of `flats` belongs to; None: a floor.
    planes: Vec<Option<usize>>,
    /// Colour of each roof plane, from an aerial photo.
    roof_colours: HashMap<usize, [u8; 3]>,
    /// Share of its footprint whose roof shape is known; the rest is drawn level.
    pub roof_share: f64,
    /// The facade that each wall triangle was measured on.
    from: Vec<Option<usize>>,
    /// The photo panel that each wall triangle lies on.
    panel: Vec<Option<usize>>,
    pub base: f64,
    pub top: f64,
    pub measured: Vec<Measured>,
    /// Of the length of its walls.
    pub measured_share: f64,
    pub cuts: Vec<Cut>,
    /// Top of the scanned facades less the city's height there.
    pub top_difference: f64,
    /// Its outline was moved onto the facades; false: it stayed as the city has it.
    pub fitted: bool,
}

#[derive(Default)]
pub struct Houses {
    pub houses: Vec<House>,
    /// Facades that are now part of a house.
    pub used: HashSet<usize>,
    /// Colour of every facade.
    pub colours: Vec<[u8; 3]>,
    /// A roof model was used; a photo gave the roofs' colours.
    pub roofs: bool,
    pub painted: bool,
    /// That photo.
    pub aerial: Option<Ortho>,
}

/// Panels joined into others: pieces of one plane with a gap that a bay fills, and the bays
/// themselves. A bay is often round, and a wall of it then 30 cm wide: together with its facade
/// the scan shows its shape and one photo all of it.
fn join_panels(all: &mut [Panel], mine: &[usize]) -> HashMap<usize, usize> {
    const GAP: f64 = 8.0;
    const DEPTH: [f64; 2] = [-0.3, 1.4];
    let mut into: HashMap<usize, usize> = HashMap::new();
    let mut order = mine.to_vec();
    order.sort_by(|a, b| all[*b].length.total_cmp(&all[*a].length));
    for pass in 0..2 {
        for &k in &order {
            if all[k].measured.is_none() || all[k].length < 2.0 || into.contains_key(&k) {
                continue;
            }
            // again and again: a piece that joined can bridge the gap to the next
            loop {
                let found = order.iter().copied().find(|&i| {
                    if i == k || into.contains_key(&i) || into.values().any(|v| *v == i) {
                        return false;
                    }
                    let (q, p) = (&all[k], &all[i]);
                    let out = q.outward();
                    let ends = [0.0, p.length].map(|u| {
                        let r = [p.a[0] + u * p.d[0] - q.a[0], p.a[1] + u * p.d[1] - q.a[1]];
                        (dot(r, q.d), dot(r, out))
                    });
                    let (lo, hi) = (ends[0].0.min(ends[1].0), ends[0].0.max(ends[1].0));
                    if pass == 0 {
                        p.measured.is_some() && dot(p.d, q.d) > 0.9995 && ends.iter().all(|e| e.1.abs() < 0.12) && lo < q.length + GAP && hi > 0.0 - GAP
                    } else {
                        dot(p.d, q.d) > -0.1 && ends.iter().all(|e| e.1 > DEPTH[0] && e.1 < DEPTH[1]) && lo > -0.05 && hi < q.length + 0.05
                    }
                });
                let Some(i) = found else { break };
                let p = std::mem::take(&mut all[i]);
                let q = &mut all[k];
                let place = |u: f64| dot([p.a[0] + u * p.d[0] - q.a[0], p.a[1] + u * p.d[1] - q.a[1]], q.d);
                let across = |c: &[f64; 4]| [place(c[0]).min(place(c[1])), place(c[0]).max(place(c[1])), c[2], c[3]];
                let cover: Vec<_> = p.cover.iter().map(across).filter(|c| c[1] - c[0] > 0.01).collect();
                let holes: Vec<_> = p.holes.iter().map(across).collect();
                let shape: Vec<_> = p.shape.iter().map(|t| t.map(|v| [place(v[0]), v[1]])).collect();
                q.cover.extend(cover);
                q.holes.extend(holes);
                q.shape.extend(shape);
                q.y = [q.y[0].min(p.y[0]), q.y[1].max(p.y[1])];
                q.measured = q.measured.into_iter().chain(p.measured).reduce(f64::max);
                let start = q.cover.iter().map(|c| c[0]).fold(0.0, f64::min);
                q.length = q.cover.iter().map(|c| c[1]).fold(q.length, f64::max) - start;
                q.a = [q.a[0] + start * q.d[0], q.a[1] + start * q.d[1]];
                q.shape.iter_mut().flatten().for_each(|v| v[0] -= start);
                for c in q.cover.iter_mut().chain(&mut q.holes) {
                    c[0] -= start;
                    c[1] -= start;
                }
                into.insert(i, k);
            }
        }
    }
    into
}

pub(crate) fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(crate) fn length(a: V2, b: V2) -> f64 {
    dot(sub(a, b), sub(a, b)).sqrt()
}
pub(crate) fn ring_area(p: &[V2], r: &[usize]) -> f64 {
    let o = p[r[0]];
    (0..r.len()).map(|i| (sub(p[r[i]], o), sub(p[r[(i + 1) % r.len()]], o))).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>() / 2.0
}
pub(crate) fn edges(r: &[usize]) -> impl Iterator<Item = (usize, usize)> + '_ {
    (0..r.len()).map(|k| (r[k], r[(k + 1) % r.len()]))
}
fn tidy(r: &mut Vec<usize>) {
    r.dedup();
    while r.len() > 1 && r[0] == r[r.len() - 1] {
        r.pop();
    }
}
/// Position along an edge and distance from it.
pub(crate) fn on_edge(a: V2, b: V2, p: V2) -> (f64, f64) {
    let (d, q) = (sub(b, a), sub(p, a));
    let l = dot(d, d).sqrt().max(1e-9);
    (dot(d, q) / l, (d[0] * q[1] - d[1] * q[0]) / l)
}

#[derive(Default)]
pub(crate) struct Vertices {
    pub p: Vec<V2>,
    at: HashMap<[i64; 2], Vec<usize>>,
}

impl Vertices {
    pub fn add(&mut self, v: V2) -> usize {
        let k = v.map(|c| (c / WELD).floor() as i64);
        for i in -1..=1 {
            for j in -1..=1 {
                for &n in self.at.get(&[k[0] + i, k[1] + j]).into_iter().flatten() {
                    if sub(self.p[n], v).iter().all(|d| d.abs() <= WELD) {
                        return n;
                    }
                }
            }
        }
        self.p.push(v);
        self.at.entry(k).or_default().push(self.p.len() - 1);
        self.p.len() - 1
    }
}

/// Vertices that lie on an edge of the rings divide it.
fn divide<'a>(p: &[V2], rings: impl Iterator<Item = &'a mut Vec<usize>>, used: &[usize]) {
    let mut by_x: Vec<usize> = used.to_vec();
    by_x.sort_by(|a, b| p[*a][0].total_cmp(&p[*b][0]));
    for r in rings {
        let mut out = Vec::with_capacity(r.len());
        for (a, b) in edges(r) {
            let (lo, hi) = (p[a][0].min(p[b][0]) - 0.02, p[a][0].max(p[b][0]) + 0.02);
            let (i, j) = (by_x.partition_point(|v| p[*v][0] < lo), by_x.partition_point(|v| p[*v][0] <= hi));
            let l = length(p[a], p[b]);
            let mut on: Vec<(f64, usize)> = by_x[i..j]
                .iter()
                .filter(|v| **v != a && **v != b)
                .map(|v| (on_edge(p[a], p[b], p[*v]), *v))
                .filter(|((t, d), _)| *t > 0.0 && *t < l && d.abs() < 1.2 * WELD)
                .map(|((t, _), v)| (t, v))
                .collect();
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            out.push(a);
            out.extend(on.into_iter().map(|o| o.1));
        }
        *r = out;
    }
}

fn read(path: &Path, origin: [f64; 3]) -> Result<(Vertices, Vec<Part>)> {
    // city exports are not always valid UTF-8; names do not matter here
    let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
    let v: Value = serde_json::from_str(&String::from_utf8_lossy(&bytes)).context("city model: GeoJSON expected")?;
    let mut all = Vertices::default();
    let mut parts = vec![];
    for (n, f) in v["features"].as_array().context("city model: no features")?.iter().enumerate() {
        let p = &f["properties"];
        let number = |names: [&str; 2]| names.iter().find_map(|k| p[*k].as_f64());
        let (Some(top), Some(ground)) = (number(["top", "O_KOTE"]), number(["ground", "T_KOTE"])) else { continue };
        let id = ["building_id", "BW_GEB_ID"].iter().find_map(|k| p[*k].as_i64().map(|v| v.to_string()).or(p[*k].as_str().map(String::from)));
        let building = id.unwrap_or_else(|| format!("part {n}"));
        let polygons = match f["geometry"]["type"].as_str() {
            Some("Polygon") => vec![&f["geometry"]["coordinates"]],
            Some("MultiPolygon") => f["geometry"]["coordinates"].as_array().into_iter().flatten().collect(),
            _ => continue,
        };
        for polygon in polygons {
            let mut rings = vec![];
            for (i, ring) in polygon.as_array().into_iter().flatten().enumerate() {
                let mut r: Vec<usize> = vec![];
                for c in ring.as_array().into_iter().flatten() {
                    let (Some(e), Some(n)) = (c[0].as_f64(), c[1].as_f64()) else { bail!("city model: coordinates") };
                    if e.abs() <= 180.0 && n.abs() <= 90.0 && origin[0].hypot(origin[1]) > 1000.0 {
                        bail!("city model: longitude and latitude; save it in the scan's own grid");
                    }
                    r.push(all.add([e - origin[0], origin[1] - n]));
                }
                tidy(&mut r);
                if r.len() < 3 {
                    if i == 0 {
                        break;
                    }
                    continue;
                }
                if (ring_area(&all.p, &r) < 0.0) != (i == 0) {
                    r.reverse();
                }
                rings.push(r);
            }
            if !rings.is_empty() && top - ground > 0.5 {
                let under = number(["bottom", "U_KOTE"]).filter(|u| *u < top - 0.1).map(|u| u - origin[2]);
                parts.push(Part { building: building.clone(), rings, under, ground: ground - origin[2], top: top - origin[2], roof: None });
            }
        }
    }
    Ok((all, parts))
}

/// The facade that an outline edge between two heights runs along: its number and distance.
fn facade_of(facades: &[Facade], a: V2, b: V2, y: V2) -> Option<(usize, f64)> {
    let l = length(a, b);
    if l < 0.3 {
        return None;
    }
    let d = sub(b, a).map(|v| v / l);
    let mut best = None::<(f64, usize, f64)>;
    for (i, f) in facades.iter().enumerate() {
        let (p, q, fl) = ([f.a[0], f.a[2]], [f.b[0], f.b[2]], f.length());
        let fd = sub(q, p).map(|v| v / fl);
        // both run with the street on the same side
        if dot(d, fd) < 0.995 {
            continue;
        }
        let (t0, t1) = (on_edge(p, q, a).0.max(0.0), on_edge(p, q, b).0.min(fl));
        let tall = y[1].min(f.top) - y[0].max(f.a[1].min(f.b[1]));
        if t1 - t0 < 0.5 * l.min(fl) || t1 - t0 < 0.25 || tall < 1.0 {
            continue;
        }
        // the facade's plane where the two overlap
        let t = (t0 + t1) / 2.0;
        let (_, off) = on_edge(a, b, [p[0] + t * fd[0], p[1] + t * fd[1]]);
        let score = (t1 - t0) - 2.0 * off.abs();
        if off.abs() <= NEAR && best.is_none_or(|b| score > b.0) {
            best = Some((score, i, off));
        }
    }
    best.map(|b| (b.1, b.2))
}

/// Triangles of a polygon that use every vertex of its rings, or None when that fails.
pub(crate) fn fill(p: &[V2], rings: &[Vec<usize>]) -> Option<Vec<[usize; 3]>> {
    let ids: Vec<usize> = rings.iter().flatten().copied().collect();
    let flat: Vec<f64> = ids.iter().flat_map(|i| p[*i]).collect();
    let mut holes = vec![];
    let mut n = 0;
    for r in &rings[..rings.len() - 1] {
        n += r.len();
        holes.push(n);
    }
    let want: f64 = rings.iter().map(|r| ring_area(p, r)).sum();
    let mut tris: Vec<[usize; 3]> = earcutr::earcut(&flat, &holes, 2).ok()?.chunks_exact(3).map(|t| [ids[t[0]], ids[t[1]], ids[t[2]]]).collect();
    let mut sum = 0.0;
    for t in &mut tris {
        let a = ring_area(p, t);
        // as the outer ring runs
        if a * want < 0.0 {
            t.swap(1, 2);
        }
        sum += a.abs();
    }
    if (sum - want.abs()).abs() > 0.01 + 0.001 * want.abs() {
        return None;
    }
    // the triangulation leaves out vertices on a straight line: split where they lie
    for _ in 0..4 * ids.len() {
        let have: HashSet<(usize, usize)> = tris.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
        let Some((a, b)) = rings.iter().flat_map(|r| edges(r)).find(|e| !have.contains(e)) else { return Some(tris) };
        let mut split = None;
        'search: for (i, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (q, r, s) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let v = match () {
                    _ if q == a && r != b => b,
                    _ if r == b && q != a => a,
                    _ => continue,
                };
                let (along, d) = on_edge(p[q], p[r], p[v]);
                if v != s && d.abs() < 1e-4 && along > 0.0 && along < length(p[q], p[r]) {
                    split = Some((i, [q, v, s], [v, r, s]));
                    break 'search;
                }
            }
        }
        let (i, t, u) = split?;
        tris[i] = t;
        tris.push(u);
    }
    None
}

struct Solid {
    pos: Vec<[f64; 3]>,
    walls: Vec<[u32; 3]>,
    /// Plan edge of each wall triangle.
    wall_edge: Vec<(usize, usize)>,
    flats: Vec<[u32; 3]>,
    /// The part whose roof each of them is.
    planes: Vec<Option<usize>>,
    /// Plan edge of each wall and its bottom and top at both ends.
    faces: Vec<(usize, usize, [V2; 2])>,
    /// The vertices: those given, and where roofs cross.
    plan: Vec<V2>,
}

/// One building's parts as a closed solid; `at`: where all vertices are, `city`: where the city has
/// them, which is where the roofs' heights are taken. None when the outline does not allow it.
fn solid(at: &[V2], city: &[V2], parts: &[&Part]) -> Option<Solid> {
    let lowest = |standing: bool| parts.iter().filter(|q| !standing || q.under.is_none()).map(|q| q.ground).fold(f64::MAX, f64::min);
    let base = if lowest(true) < f64::MAX { lowest(true) } else { lowest(false) };
    let mm = |y: f64| (y * 1000.0).round() / 1000.0;
    let mut p = at.to_vec();
    // vertices may have met after moving; tiles keep a few millimetres
    let mut same: BTreeMap<[i64; 2], usize> = BTreeMap::new();
    let (mut rings, mut low, mut of) = (vec![], vec![], vec![]);
    for (n, q) in parts.iter().enumerate() {
        let mut rs: Vec<Vec<usize>> = vec![];
        for (i, r) in q.rings.iter().enumerate() {
            let mut r: Vec<usize> = r.iter().map(|v| *same.entry(p[*v].map(|c| (c * 250.0).round() as i64)).or_insert(*v)).collect();
            tidy(&mut r);
            if r.len() >= 3 && ring_area(&p, &r).abs() >= 0.02 {
                rs.push(r);
            } else if i == 0 {
                break;
            }
        }
        if !rs.is_empty() {
            rings.push(rs);
            low.push(mm(q.under.unwrap_or(base)));
            of.push(n);
        }
    }
    if rings.is_empty() || of.iter().zip(&low).any(|(n, l)| parts[*n].top - l < 0.1) {
        return None;
    }
    let used: Vec<usize> = rings.iter().flatten().flatten().copied().collect::<BTreeSet<_>>().into_iter().collect();
    divide(&p, rings.iter_mut().flatten(), &used);

    // each part's height at its corners; small differences between parts at one corner go
    let mut high: HashMap<(usize, usize), f64> = HashMap::new();
    let mut here: BTreeMap<usize, Vec<(f64, usize)>> = BTreeMap::new();
    for (i, rs) in rings.iter().enumerate() {
        let q = parts[of[i]];
        for &v in rs.iter().flatten() {
            here.entry(v).or_default().push((q.roof.map_or(q.top, |r| r.at(city[v])).max(low[i] + 0.1), i));
        }
    }
    for (v, mut l) in here {
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut level = f64::MIN;
        for (y, i) in l {
            if y - level > LEVEL {
                level = mm(y);
            }
            high.insert((i, v), level);
        }
    }
    let own = |rings: &[Vec<Vec<usize>>]| {
        let mut owner: HashMap<(usize, usize), usize> = HashMap::new();
        for (i, rs) in rings.iter().enumerate() {
            for e in rs.iter().flat_map(|r| edges(r)) {
                if owner.insert(e, i).is_some() {
                    return None;
                }
            }
        }
        Some(owner)
    };
    // where the roof of one crosses a level of the other beside it, their edge is divided
    let owner = own(&rings)?;
    let mut crossed: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    let mut shared: Vec<(usize, usize, usize, usize)> = owner.iter().filter(|((a, b), _)| a < b).filter_map(|(&(a, b), &i)| owner.get(&(b, a)).map(|&j| (a, b, i, j))).collect();
    shared.sort_unstable();
    for (a, b, i, j) in shared {
        let levels = |i: usize| [[low[i]; 2], [high[&(i, a)], high[&(i, b)]]];
        let mut ts: Vec<f64> = vec![];
        for x in levels(i) {
            for y in levels(j) {
                let (d, e) = (x[0] - y[0], x[1] - y[1]);
                if d * e < 0.0 {
                    ts.push(d / (d - e));
                }
            }
        }
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let mut new = vec![];
        for t in ts {
            let v = p.len();
            p.push([0, 1].map(|k| p[a][k] + t * (p[b][k] - p[a][k])));
            let y = |i: usize| mm(high[&(i, a)] + t * (high[&(i, b)] - high[&(i, a)]));
            let (mut y, z) = (y(i), y(j));
            if (y - z).abs() < 0.0015 {
                y = z;
            }
            high.insert((i, v), y);
            high.insert((j, v), z);
            new.push(v);
        }
        if !new.is_empty() {
            crossed.insert((b, a), new.iter().rev().copied().collect());
            crossed.insert((a, b), new);
        }
    }
    if !crossed.is_empty() {
        for r in rings.iter_mut().flatten() {
            *r = edges(r).flat_map(|e| std::iter::once(e.0).chain(crossed.get(&e).into_iter().flatten().copied())).collect();
        }
    }
    let owner = own(&rings)?;
    let mut levels: HashMap<usize, Vec<f64>> = HashMap::new();
    for (i, rs) in rings.iter().enumerate() {
        for v in rs.iter().flatten() {
            levels.entry(*v).or_default().extend([low[i], high[&(i, *v)]]);
        }
    }
    for l in levels.values_mut() {
        l.sort_by(f64::total_cmp);
        l.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    }
    let mut s = Solid { pos: vec![], walls: vec![], wall_edge: vec![], flats: vec![], planes: vec![], faces: vec![], plan: vec![] };
    let mut ids: HashMap<(usize, i64), u32> = HashMap::new();
    let mut at = |pos: &mut Vec<[f64; 3]>, v: usize, y: f64| {
        *ids.entry((v, (y * 1000.0).round() as i64)).or_insert_with(|| {
            pos.push([p[v][0], y, p[v][1]]);
            pos.len() as u32 - 1
        })
    };
    for (i, rs) in rings.iter().enumerate() {
        for [a, b, c] in fill(&p, rs)? {
            let roof = [a, b, c].map(|v| at(&mut s.pos, v, high[&(i, v)]));
            let floor = [a, c, b].map(|v| at(&mut s.pos, v, low[i]));
            s.flats.extend([roof, floor]);
            s.planes.extend([Some(of[i]), None]);
        }
        for (a, b) in rs.iter().flat_map(|r| edges(r)) {
            let span = |i: usize| [a, b].map(|v| [low[i], high[&(i, v)]]);
            let own = span(i);
            // what the neighbour does not cover, at both ends
            let open = match owner.get(&(b, a)).map(|j| span(*j)) {
                Some(o) => vec![[0, 1].map(|k| [own[k][0], own[k][1].min(o[k][0])]), [0, 1].map(|k| [own[k][0].max(o[k][1]), own[k][1]])],
                None => vec![own],
            };
            for y in open.into_iter().filter(|y| y.iter().any(|y| y[1] - y[0] > 1e-6)) {
                let y = y.map(|[l, h]| [l, h.max(l)]);
                let side = |v: usize, y: V2| levels[&v].iter().copied().filter(|l| *l > y[0] - 1e-6 && *l < y[1] + 1e-6).collect::<Vec<_>>();
                let (l, m) = (side(a, y[0]), side(b, y[1]));
                if l.is_empty() || m.is_empty() {
                    return None;
                }
                let (mut u, mut v) = (0, 0);
                while u + 1 < l.len() || v + 1 < m.len() {
                    let (low_a, low_b) = (at(&mut s.pos, a, l[u]), at(&mut s.pos, b, m[v]));
                    let next = if v + 1 == m.len() || u + 1 < l.len() && l[u + 1] <= m[v + 1] {
                        u += 1;
                        at(&mut s.pos, a, l[u])
                    } else {
                        v += 1;
                        at(&mut s.pos, b, m[v])
                    };
                    s.walls.push([low_a, low_b, next]);
                    s.wall_edge.push((a, b));
                }
                s.faces.push((a, b, y));
            }
        }
    }
    let mut count: HashMap<(u32, u32), i32> = HashMap::new();
    for t in s.walls.iter().chain(&s.flats) {
        for k in 0..3 {
            *count.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    s.plan = p;
    count.iter().all(|((a, b), n)| count.get(&(*b, *a)) == Some(n)).then_some(s)
}

/// The buildings of the city model `path` (GeoJSON in the scan's grid) that the scan saw.
pub fn fuse(path: &Path, roofs: Option<&Roofs>, origin: [f64; 3], street: &Street) -> Result<Houses> {
    let (v, parts) = read(path, origin)?;
    Ok(join(v, parts, roofs, street))
}

/// Where the facades move the outlines' vertices to.
fn moved(p: &[V2], pull: &HashMap<usize, Vec<(V2, f64, f64)>>) -> Vec<V2> {
    p.iter()
        .enumerate()
        .map(|(v, q)| {
            let Some(c) = pull.get(&v) else { return *q };
            let n = c.iter().max_by(|a, b| a.2.total_cmp(&b.2)).unwrap().0;
            // edges in one line share a distance, weighted by length
            let shared = |n: V2| {
                let s = c.iter().filter(|e| dot(e.0, n) > 0.97).fold((0.0, 0.0), |s, e| (s.0 + e.1 * e.2, s.1 + e.2));
                s.0 / s.1
            };
            let o = shared(n);
            if let Some((m, ..)) = c.iter().find(|e| dot(e.0, n).abs() < 0.8) {
                let (w, det) = (shared(*m), n[0] * m[1] - n[1] * m[0]);
                let d = [(o * m[1] - w * n[1]) / det, (n[0] * w - m[0] * o) / det];
                if d[0].hypot(d[1]) <= 1.5 * NEAR {
                    return [q[0] + d[0], q[1] + d[1]];
                }
            }
            [q[0] + n[0] * o, q[1] + n[1] * o]
        })
        .collect()
}

fn join(mut v: Vertices, mut parts: Vec<Part>, roofs: Option<&Roofs>, street: &Street) -> Houses {
    let facades = &street.facades;
    let p = &v.p[..];
    // before anything moves: a neighbour's corner on an edge moves with it
    let used: Vec<usize> = (0..p.len()).collect();
    divide(p, parts.iter_mut().flat_map(|q| &mut q.rings), &used);
    let standing: HashSet<(usize, usize, &str)> = parts.iter().filter(|q| q.under.is_none()).flat_map(|q| q.rings.iter().flat_map(|r| edges(r)).map(|(a, b)| (a, b, q.building.as_str()))).collect();
    let mut matched: BTreeMap<(usize, usize), (usize, f64)> = BTreeMap::new();
    let mut pull: HashMap<usize, Vec<(V2, f64, f64)>> = HashMap::new();
    let mut touched: HashSet<&str> = HashSet::new();
    for q in &parts {
        for (a, b) in q.rings.iter().flat_map(|r| edges(r)) {
            if standing.contains(&(b, a, q.building.as_str())) {
                continue; // between two parts of one building
            }
            let Some((f, off)) = facade_of(facades, p[a], p[b], [q.under.unwrap_or(q.ground), q.top]) else { continue };
            let l = length(p[a], p[b]);
            let d = sub(p[b], p[a]);
            matched.insert((a, b), (f, off));
            for v in [a, b] {
                pull.entry(v).or_default().push(([-d[1] / l, d[0] / l], off, l));
            }
            if l > 1.5 {
                touched.insert(&q.building);
            }
        }
    }
    let mut shift: Vec<V2> = moved(p, &pull).iter().zip(p).map(|(a, b)| sub(*a, *b)).collect();

    let mut groups: BTreeMap<&str, Vec<&Part>> = BTreeMap::new();
    for q in parts.iter().filter(|q| touched.contains(q.building.as_str())) {
        groups.entry(&q.building).or_default().push(q);
    }
    let mut shaped: BTreeMap<&str, Vec<Part>> = BTreeMap::new();
    if let Some(r) = roofs {
        for (id, group) in &groups {
            let parts: Vec<Part> = group.iter().flat_map(|q| r.divide(&mut v, &mut shift, q).unwrap_or_else(|| vec![(*q).clone()])).collect();
            if parts.iter().any(|q| q.roof.is_some()) {
                shaped.insert(id, parts);
            }
        }
    }
    let p = &v.p[..];
    let moved: Vec<V2> = p.iter().zip(&shift).map(|(a, d)| [a[0] + d[0], a[1] + d[1]]).collect();
    let mut out = Houses { colours: facades.iter().map(|f| f.colour).collect(), roofs: roofs.is_some(), ..Default::default() };
    let mut on_house: HashMap<usize, f64> = HashMap::new();
    let (mut unmoved, mut failed, mut level) = (0, 0, 0);
    for (id, group) in groups {
        // measured walls matter most, then roofs
        let shaped: Option<Vec<&Part>> = shaped.get(id).map(|s| s.iter().collect());
        let tries = [(shaped.as_ref(), &moved[..], true), (Some(&group), &moved[..], true), (shaped.as_ref(), p, false), (Some(&group), p, false)];
        let Some((parts, fitted, s)) = tries.into_iter().find_map(|(g, at, fitted)| g.and_then(|g| solid(at, p, g).map(|s| (g, fitted, s)))) else {
            failed += 1;
            continue;
        };
        unmoved += !fitted as usize;
        level += (shaped.is_some() && parts.iter().all(|q| q.roof.is_none())) as usize;
        // where the city's own edges are now
        let base = if fitted { &moved[..] } else { p };
        let at = &s.plan[..];
        let (mut under_roof, mut plan) = (0.0, 0.0);
        for q in parts {
            let a: f64 = q.rings.iter().map(|r| ring_area(base, r)).sum();
            plan += a;
            under_roof += if q.roof.is_some() { a } else { 0.0 };
        }
        // edges may have been divided or welded since: look their facades up again
        let mut of: HashMap<(usize, usize), (usize, f64)> = HashMap::new();
        for &(a, b, y) in &s.faces {
            let l = length(at[a], at[b]);
            let mid = [(at[a][0] + at[b][0]) / 2.0, (at[a][1] + at[b][1]) / 2.0];
            let hit = matched.iter().find(|((c, d), _)| {
                let (t, off) = on_edge(base[*c], base[*d], mid);
                let m = length(base[*c], base[*d]);
                off.abs() < 0.03 && t > 0.0 && t < m && dot(sub(base[*d], base[*c]), sub(at[b], at[a])) > 0.99 * l * m
            });
            if let Some((_, h)) = hit {
                let f = &facades[h.0];
                if y[0][0].min(y[1][0]) < f.top && y[0][1].max(y[1][1]) > f.a[1].min(f.b[1]) + 0.5 {
                    of.insert((a, b), *h);
                }
            }
        }
        let range = |k: fn(f64, f64) -> f64, start: f64| s.pos.iter().map(|q| q[1]).fold(start, k);
        let mut h = House {
            id: id.into(),
            base: range(f64::min, f64::MAX),
            top: range(f64::max, f64::MIN),
            from: s.wall_edge.iter().map(|e| of.get(e).map(|f| f.0)).collect(),
            panel: vec![],
            pos: s.pos.clone(),
            walls: s.walls.clone(),
            flats: s.flats.clone(),
            planes: s.planes.clone(),
            roof_colours: HashMap::new(),
            roof_share: under_roof / plan,
            measured: vec![],
            measured_share: 0.0,
            cuts: vec![],
            top_difference: 0.0,
            fitted,
        };
        let (mut all, mut seen) = (0.0, 0.0);
        let mut tops: Vec<(f64, f64)> = vec![];
        let mut done: HashSet<(usize, usize)> = HashSet::new();
        for &(a, b, _) in &s.faces {
            if !done.insert((a, b)) {
                continue;
            }
            let l = length(at[a], at[b]);
            all += l;
            let Some(&(f, off)) = of.get(&(a, b)) else { continue };
            *on_house.entry(f).or_default() += l;
            if fitted {
                seen += l;
                h.measured.push(Measured { a: at[a], b: at[b], offset: off, rmse: facades[f].rmse });
            }
            let city = s.faces.iter().filter(|w| (w.0, w.1) == (a, b)).map(|w| w.2[0][1].max(w.2[1][1])).fold(f64::MIN, f64::max);
            tops.push((facades[f].top - city, l));
        }
        h.measured_share = seen / f64::max(all, 1e-9);
        tops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = tops.iter().map(|t| t.1).sum::<f64>() / 2.0;
        let mut sum = 0.0;
        for (t, l) in tops {
            sum += l;
            h.top_difference = t;
            if sum >= half {
                break;
            }
        }
        // the openings, on the wall that holds their middle
        for &(a, b, y) in &s.faces {
            let Some(&(number, _)) = of.get(&(a, b)) else { continue };
            let f = &facades[number];
            let fl = f.length();
            let d = [(f.b[0] - f.a[0]) / fl, (f.b[2] - f.a[2]) / fl];
            let l = length(at[a], at[b]);
            let e = sub(at[b], at[a]).map(|v| v / l);
            for o in &f.openings {
                let place = |u: f64| on_edge(at[a], at[b], [f.a[0] + u * d[0], f.a[2] + u * d[1]]).0;
                let (t0, t1) = (place(o.u[0]), place(o.u[1]));
                let (mid, high) = ((t0 + t1) / 2.0, (o.y[0] + o.y[1]) / 2.0);
                let here = |t: f64, k: usize| y[0][k] + (t / l).clamp(0.0, 1.0) * (y[1][k] - y[0][k]);
                if mid < 0.0 || mid >= l || high < here(mid, 0) || high >= here(mid, 1) {
                    continue;
                }
                let on = |t: f64| [at[a][0] + t * e[0], at[a][1] + t * e[1]];
                // inside the wall by a little where the two sources differ in height
                let y = [o.y[0].max(here(t0, 0).max(here(t1, 0)) + 0.02), o.y[1].min(here(t0, 1).min(here(t1, 1)) - 0.02)];
                if y[1] - y[0] > 0.3 {
                    h.cuts.push(Cut { a: on(t0), b: on(t1), y, door: o.door, facade: number });
                }
            }
        }
        out.houses.push(h);
    }
    if out.roofs {
        let (known, all) = out.houses.iter().fold((0, 0.0), |s, h| (s.0 + (h.roof_share > 0.0) as usize, s.1 + h.roof_share));
        eprintln!("city: {known} buildings have roof shapes from the roof model, over {:.0} % of a footprint on average; {level} kept level tops although it has them", 100.0 * all / out.houses.len().max(1) as f64);
    }
    out.used = on_house.iter().filter(|(f, l)| **l > 0.5 * facades[**f].length()).map(|(f, _)| *f).collect();
    let cuts: usize = out.houses.iter().map(|h| h.cuts.len()).sum();
    let count = |sign: f64| out.houses.iter().filter(|h| h.top_difference * sign > CHANGED).count();
    let (higher, lower) = (count(1.0), count(-1.0));
    eprintln!(
        "city: {} closed buildings take {} of {} facades and walls, {cuts} openings; {unmoved} kept the city's outline, {failed} left out (outline not usable); {higher} were scanned over {CHANGED} m higher than the city has them, {lower} lower (often hidden in the scan)",
        out.houses.len(),
        out.used.len(),
        facades.len()
    );
    out
}

/// Window panes and door leaves in front of the closed walls, for display; a photo shows its own.
pub fn panes(houses: &[&House], skin: &Skin) -> Option<MeshData> {
    let mut m = MeshData { materials: vec![crate::street::plain("opening", [1.0; 3])], ..Default::default() };
    let bare = |h: &House, c: &Cut| !h.from.iter().zip(&h.panel).any(|(f, p)| *f == Some(c.facade) && p.is_some_and(|p| skin.photos[p].is_some()));
    for c in houses.iter().flat_map(|h| h.cuts.iter().filter(|c| bare(h, c))) {
        let d = sub(c.b, c.a);
        let l = dot(d, d).sqrt().max(1e-9);
        let n = [-d[1] / l, d[0] / l];
        let q = |p: V2, y: f64| [p[0] + 0.03 * n[0], y, p[1] + 0.03 * n[1]];
        let colour = if c.door { [52, 34, 24, 255] } else { [40, 66, 92, 255] };
        m.push(0, &[q(c.a, c.y[0]), q(c.b, c.y[0]), q(c.b, c.y[1]), q(c.a, c.y[1])], Some(&[[n[0] as f32, 0.0, n[1] as f32]; 4]), None, Some(&[colour; 4]), None, &[0, 1, 2, 0, 2, 3]);
    }
    (!m.pos.is_empty()).then_some(m)
}

impl Houses {
    /// Plan extent of the houses: min x, min z, max x, max z.
    pub fn extent(&self) -> Option<[f64; 4]> {
        let p = || self.houses.iter().flat_map(|h| &h.pos);
        p().next()?;
        Some(p().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |e, q| [e[0].min(q[0]), e[1].min(q[2]), e[2].max(q[0]), e[3].max(q[2])]))
    }

    /// Divides the walls into flat panels that photos can be laid on.
    pub fn panels(&mut self, street: &Street) -> Vec<Panel> {
        let mut all: Vec<Panel> = vec![];
        for h in &mut self.houses {
            // the plane of each panel of this house: its facade, or else its direction and distance
            let mut mine: Vec<(Option<usize>, V2, f64, usize)> = vec![];
            h.panel = h.walls.iter().zip(&h.from).map(|(t, from)| {
                let p = t.map(|i| h.pos[i as usize]);
                let n = crate::mesh::cross(crate::mesh::sub(p[1], p[0]), crate::mesh::sub(p[2], p[0]));
                let l = n[0].hypot(n[2]);
                if l < 1e-6 {
                    return None;
                }
                let (d, at) = match from {
                    Some(f) => (street.facades[*f].along(), [street.facades[*f].a[0], street.facades[*f].a[2]]),
                    None => ([n[2] / l, -n[0] / l], [p[0][0], p[0][2]]),
                };
                let off = dot(at, [-d[1], d[0]]);
                let known = mine.iter().find(|m| m.0 == *from && (from.is_some() || dot(m.1, d) > 0.9998 && (dot(at, [-m.1[1], m.1[0]]) - m.2).abs() < 0.03)).map(|m| m.3);
                let k = known.unwrap_or_else(|| {
                    mine.push((*from, d, off, all.len()));
                    all.push(Panel { a: at, d, y: [f64::MAX, f64::MIN], measured: from.map(|f| street.facades[f].top), ..Default::default() });
                    all.len() - 1
                });
                let q = &mut all[k];
                let u = p.map(|v| dot(sub([v[0], v[2]], q.a), q.d));
                let range = |v: [f64; 3]| [v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2])];
                q.shape.push(std::array::from_fn(|i| [u[i], p[i][1]]));
                let (u, y) = (range(u), range(p.map(|v| v[1])));
                q.cover.push([u[0], u[1], y[0], y[1]]);
                q.y = [q.y[0].min(y[0]), q.y[1].max(y[1])];
                Some(k)
            }).collect();
            for (from, _, _, k) in &mine {
                let (from, k) = (*from, *k);
                let q = &mut all[k];
                q.holes = from.map_or(vec![], |f| street.facades[f].openings.iter().map(|o| [o.u[0], o.u[1], o.y[0], o.y[1]]).collect());
                let start = q.cover.iter().map(|c| c[0]).fold(f64::MAX, f64::min);
                q.length = q.cover.iter().map(|c| c[1]).fold(f64::MIN, f64::max) - start;
                q.shape.iter_mut().flatten().for_each(|v| v[0] -= start);
                q.a = [q.a[0] + start * q.d[0], q.a[1] + start * q.d[1]];
                for c in q.cover.iter_mut().chain(&mut q.holes) {
                    c[0] -= start;
                    c[1] -= start;
                }
            }
            let into = join_panels(&mut all, &mine.iter().map(|m| m.3).collect::<Vec<_>>());
            h.panel.iter_mut().flatten().for_each(|k| *k = into.get(k).copied().unwrap_or(*k));
        }
        all
    }

    /// Triangles of all walls.
    pub fn wall_triangles(&self) -> Vec<[[f64; 3]; 3]> {
        self.houses.iter().flat_map(|h| h.walls.iter().map(|t| t.map(|i| h.pos[i as usize]))).collect()
    }

    /// Gives every roof plane the median colour of an aerial photo under it.
    pub fn paint(&mut self, photo: Ortho) {
        for h in &mut self.houses {
            let mut seen: BTreeMap<usize, [Vec<f32>; 3]> = BTreeMap::new();
            for (t, n) in h.flats.iter().zip(&h.planes).filter_map(|(t, n)| n.map(|n| (t, n))) {
                let q = t.map(|i| [h.pos[i as usize][0], h.pos[i as usize][2]]);
                let range = |k: usize, start: f64, size: usize| {
                    let (lo, hi) = (q[0][k].min(q[1][k]).min(q[2][k]), q[0][k].max(q[1][k]).max(q[2][k]));
                    (((lo - start) / photo.px).max(0.0) as usize, (((hi - start) / photo.px).max(0.0) as usize + 1).min(size))
                };
                let ((i0, i1), (j0, j1)) = (range(0, photo.x0, photo.w), range(1, photo.z0, photo.h));
                let c = seen.entry(n).or_default();
                for j in j0..j1 {
                    for i in i0..i1 {
                        let m = [photo.x0 + (i as f64 + 0.5) * photo.px, photo.z0 + (j as f64 + 0.5) * photo.px];
                        let rgb = photo.rgb[j * photo.w + i];
                        if !rgb[0].is_nan() && (0..3).all(|k| on_edge(q[k], q[(k + 1) % 3], m).1 <= 0.0) {
                            (0..3).for_each(|k| c[k].push(rgb[k]));
                        }
                    }
                }
            }
            for (n, c) in seen.into_iter().filter(|(_, c)| !c[0].is_empty()) {
                let rgb = c.map(|mut v| {
                    let m = v.len() / 2;
                    (*v.select_nth_unstable_by(m, f32::total_cmp).1 * 255.0).round() as u8
                });
                h.roof_colours.insert(n, rgb);
            }
        }
        self.painted = true;
        self.aerial = Some(photo);
    }
}

impl House {
    /// Adds it to a tile's mesh, flat shaded: material 1 for the walls that `atlas` shows.
    pub fn add_to(&self, m: &mut MeshData, row: u32, colours: &[[u8; 3]], skin: &Skin, atlas: Option<&Atlas>, roofs: u32) {
        const WALL: [u8; 3] = [196, 190, 180];
        const ROOF: [u8; 3] = [132, 92, 78];
        let (mut pos, mut nrm, mut col) = (vec![], vec![], vec![]);
        let shown = |i: usize| self.panel.get(i).copied().flatten().filter(|p| atlas.is_some_and(|a| a.at.contains_key(p)));
        let flats = self.flats.iter().zip(&self.planes).map(|(t, n)| (t, n.and_then(|n| self.roof_colours.get(&n)).copied().unwrap_or(ROOF)));
        let walls = self.walls.iter().zip(&self.from).enumerate().filter(|(i, _)| shown(*i).is_none()).map(|(_, (t, f))| (t, f.map_or(WALL, |f| colours[f])));
        let first = walls.clone().count() as u32 * 3;
        for (t, c) in walls.chain(flats) {
            let [a, b, d] = t.map(|i| self.pos[i as usize]);
            let n = crate::mesh::normalize(crate::mesh::cross(crate::mesh::sub(b, a), crate::mesh::sub(d, a)));
            for v in [a, b, d] {
                pos.push(v);
                nrm.push(n);
                col.push([c[0], c[1], c[2], 255]);
            }
        }
        let (walls, flats) = (first as usize, pos.len());
        let part = |m: &mut MeshData, material: u32, r: std::ops::Range<usize>| {
            let idx: Vec<u32> = (0..r.len() as u32).collect();
            if !idx.is_empty() {
                m.push(material, &pos[r.clone()], Some(&nrm[r.clone()]), None, Some(&col[r]), Some(row), &idx);
            }
        };
        part(m, 0, 0..walls);
        part(m, roofs, walls..flats);
        let Some(atlas) = atlas else { return };
        let (mut pos, mut nrm, mut uv) = (vec![], vec![], vec![]);
        for (i, t) in self.walls.iter().enumerate() {
            let Some(k) = shown(i) else { continue };
            let [a, b, d] = t.map(|i| self.pos[i as usize]);
            let n = crate::mesh::normalize(crate::mesh::cross(crate::mesh::sub(b, a), crate::mesh::sub(d, a)));
            for v in [a, b, d] {
                pos.push(v);
                nrm.push(n);
                uv.push(skin.uv(atlas, k, v));
            }
        }
        let idx: Vec<u32> = (0..pos.len() as u32).collect();
        if !idx.is_empty() {
            m.push(1, &pos, Some(&nrm), Some(&uv), Some(&vec![[255; 4]; pos.len()]), Some(row), &idx);
        }
    }

    /// Its roof, with the place of every corner in the aerial photo's part `at` (x0, z0, side x, side z).
    pub fn add_roof(&self, m: &mut MeshData, at: [f64; 4]) {
        let (mut pos, mut nrm, mut uv) = (vec![], vec![], vec![]);
        for t in &self.flats {
            let [a, b, d] = t.map(|i| self.pos[i as usize]);
            let n = crate::mesh::normalize(crate::mesh::cross(crate::mesh::sub(b, a), crate::mesh::sub(d, a)));
            if n[1] < 0.05 {
                continue; // the floor
            }
            for v in [a, b, d] {
                pos.push(v);
                nrm.push(n);
                uv.push([((v[0] - at[0]) / at[2]) as f32, ((v[2] - at[1]) / at[3]) as f32]);
            }
        }
        let idx: Vec<u32> = (0..pos.len() as u32).collect();
        m.push(0, &pos, Some(&nrm), Some(&uv), None, None, &idx);
    }

    /// Walls that photos show, and their colour: `[ax, az, bx, bz, r, g, b]`.
    pub fn photos_json(&self, skin: &Skin) -> String {
        let r = |v: f64| (v * 1000.0).round() / 1000.0;
        let mine: std::collections::BTreeSet<usize> = self.panel.iter().copied().flatten().collect();
        let walls = mine.iter().filter_map(|&k| skin.photos[k].as_ref().map(|p| (&skin.panels[k], p.colour)));
        json!(walls.map(|(q, c)| [q.a[0], q.a[1], q.a[0] + q.length * q.d[0], q.a[1] + q.length * q.d[1], c[0] as f64, c[1] as f64, c[2] as f64].map(r)).collect::<Vec<_>>()).to_string()
    }

    pub fn panels_used(&self) -> impl Iterator<Item = usize> + '_ {
        self.panel.iter().copied().flatten()
    }

    /// Share of the area of its walls that photos show.
    pub fn photo_share(&self, skin: &Skin) -> f64 {
        let (mut all, mut seen) = (0.0, 0.0);
        for (t, k) in self.walls.iter().zip(&self.panel) {
            let [a, b, c] = t.map(|i| self.pos[i as usize]);
            let n = crate::mesh::cross(crate::mesh::sub(b, a), crate::mesh::sub(c, a));
            let s = n.iter().map(|v| v * v).sum::<f64>().sqrt();
            all += s;
            seen += s * k.and_then(|k| skin.photos[k].as_ref()).map_or(0.0, |p| p.shown);
        }
        seen / f64::max(all, 1e-9)
    }

    /// For the BIM export: `[ax, az, bx, bz, offset, rmse]` per measured wall.
    pub fn walls_json(&self) -> String {
        let r = |v: f64| (v * 1000.0).round() / 1000.0;
        json!(self.measured.iter().map(|w| [w.a[0], w.a[1], w.b[0], w.b[1], w.offset, w.rmse].map(r)).collect::<Vec<_>>()).to_string()
    }

    /// `[ax, az, bx, bz, bottom, top, 1 for a door]` per opening.
    pub fn openings_json(&self) -> String {
        let r = |v: f64| (v * 1000.0).round() / 1000.0;
        json!(self.cuts.iter().map(|c| [c.a[0], c.a[1], c.b[0], c.b[1], c.y[0], c.y[1], c.door as u8 as f64].map(r)).collect::<Vec<_>>()).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall along x with its outside to +z, 6 m, a round bay of three walls 0.9 m deep, 4 m more
    /// of the wall, then a wall around the corner.
    #[test]
    fn a_bay_belongs_to_its_facade() {
        let wall = |a: [f64; 2], b: [f64; 2], measured: bool| {
            let l = length(a, b);
            Panel { a, d: [(b[0] - a[0]) / l, (b[1] - a[1]) / l], length: l, y: [0.0, 9.0], cover: vec![[0.0, l, 0.0, 9.0]], holes: vec![], shape: vec![[[0.0, 0.0], [l, 0.0], [l, 9.0]], [[0.0, 0.0], [l, 9.0], [0.0, 9.0]]], measured: measured.then_some(9.0) }
        };
        let mut all = vec![
            wall([0.0, 0.0], [6.0, 0.0], true),
            wall([6.0, 0.0], [6.5, 0.9], false),
            wall([6.5, 0.9], [8.5, 0.9], false),
            wall([8.5, 0.9], [9.0, 0.0], false),
            wall([9.0, 0.0], [13.0, 0.02], true),
            wall([13.0, 0.0], [13.0, -8.0], false),
        ];
        let into = join_panels(&mut all, &[0, 1, 2, 3, 4, 5]);
        assert_eq!((1..5).map(|i| into.get(&i).copied()).collect::<Vec<_>>(), vec![Some(0); 4]);
        assert!(!into.contains_key(&5) && (all[5].length - 8.0).abs() < 1e-9);
        let q = &all[0];
        assert!((q.length - 13.0).abs() < 0.01 && q.shape.len() == 10, "{q:?}");
        let area: f64 = q.cover.iter().map(|c| (c[1] - c[0]) * 9.0).sum();
        assert!((area - 117.0).abs() < 0.1, "the whole width once: {area}");
    }
    use crate::street::Opening;

    fn ring(v: &mut Vertices, r: &[V2]) -> Vec<usize> {
        let mut r: Vec<usize> = r.iter().map(|q| v.add(*q)).collect();
        if ring_area(&v.p, &r) > 0.0 {
            r.reverse();
        }
        r
    }

    fn facade(a: [f64; 3], b: [f64; 3], top: f64, openings: Vec<Opening>) -> Facade {
        Facade { a, b, top, openings, points: 1000, rmse: 0.01, seen: 1.0, flat: 1.0, colour: [200; 3] }
    }

    fn volume(h: &House) -> f64 {
        let det = |[a, b, c]: [[f64; 3]; 3]| a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
        h.walls.iter().chain(&h.flats).map(|t| det(t.map(|i| h.pos[i as usize])) / 6.0).sum()
    }

    /// Two parts of one building, 6 and 9 m high, and an overhang from 3 m up; the street is south
    /// (positive z) and its facade was measured 0.2 m farther out than the city has it.
    #[test]
    fn a_closed_house_on_its_measured_front() {
        let mut v = Vertices::default();
        let part = |ring, under, top| Part { building: "7".into(), rings: vec![ring], under, ground: 0.0, top, roof: None };
        let parts = vec![
            part(ring(&mut v, &[[0.0, 0.0], [10.0, 0.0], [10.0, -8.0], [0.0, -8.0]]), None, 6.0),
            // deeper than its neighbour: its side has the neighbour's corner on it
            part(ring(&mut v, &[[10.0, 0.0], [20.0, 0.0], [20.0, -12.0], [10.0, -12.0]]), None, 9.0),
            part(ring(&mut v, &[[12.0, 0.0], [12.0, 1.0], [15.0, 1.0], [15.0, 0.0]]), Some(3.0), 9.0),
        ];
        let o = |u, y, door| Opening { u, y, depth: 0.2, door };
        let f = facade([0.1, 0.0, 0.2], [19.9, 0.0, 0.2], 8.8, vec![o([1.0, 2.0], [1.0, 2.5], false), o([17.0, 18.0], [0.0, 2.1], true), o([4.0, 5.0], [7.0, 8.0], false)]);
        let all = join(v, parts, None, &Street { facades: vec![f], ..Default::default() });
        assert_eq!((all.houses.len(), all.used.len()), (1, 1));
        let h = &all.houses[0];
        // 8.2 and 12.2 m deep now, the overhang 0.8 m
        let want = 10.0 * 8.2 * 6.0 + 10.0 * 12.2 * 9.0 + 3.0 * 0.8 * 6.0;
        assert!((volume(h) - want).abs() < 1e-6, "{} {want}", volume(h));
        assert_eq!(h.cuts.len(), 2, "the one above the low part is on no wall: {:?}", h.cuts);
        assert!(h.cuts.iter().all(|c| (c.a[1] - 0.2).abs() < 1e-9 && c.b[0] > c.a[0]));
        assert!(h.measured.iter().all(|m| (m.offset - 0.2).abs() < 1e-9) && h.measured_share > 0.2 && h.measured_share < 0.5, "{}", h.measured_share);
    }

    #[test]
    fn a_corner_goes_where_two_facades_meet() {
        let mut v = Vertices::default();
        let r = ring(&mut v, &[[0.0, 0.0], [10.0, 0.0], [10.0, -10.0], [0.0, -10.0]]);
        let parts = vec![Part { building: "1".into(), rings: vec![r], under: None, ground: 0.0, top: 5.0, roof: None }];
        // south front 0.1 out, east front 0.15 in
        let facades = vec![facade([0.0, 0.0, 0.1], [10.0, 0.0, 0.1], 5.0, vec![]), facade([9.85, 0.0, 0.0], [9.85, 0.0, -10.0], 7.0, vec![])];
        let all = join(v, parts, None, &Street { facades, ..Default::default() });
        let h = &all.houses[0];
        assert!(h.pos.iter().any(|p| (p[0] - 9.85).abs() < 1e-9 && (p[2] - 0.1).abs() < 1e-9), "{:?}", h.pos);
        assert!((volume(h) - 9.85 * 10.1 * 5.0).abs() < 1e-6);
    }

    /// A gabled house 8 x 10 m, eaves at 6 and ridge at 9 m, beside a flat part 8 m high that its
    /// slopes cross; the gable is on the street, 0.3 m farther out than the city has it.
    #[test]
    fn a_gable_beside_a_flat_part_is_closed() {
        let mut v = Vertices::default();
        let part = |ring, top| Part { building: "7".into(), rings: vec![ring], under: None, ground: 0.0, top, roof: None };
        let parts = vec![part(ring(&mut v, &[[0.0, 0.0], [8.0, 0.0], [8.0, -10.0], [0.0, -10.0]]), 6.0), part(ring(&mut v, &[[0.0, -10.0], [8.0, -10.0], [8.0, -15.0], [0.0, -15.0]]), 8.0)];
        let roofs = Roofs::of(&[
            &[[0.0, 6.0, 0.0], [4.0, 9.0, 0.0], [4.0, 9.0, -10.0], [0.0, 6.0, -10.0]],
            &[[4.0, 9.0, 0.0], [8.0, 6.0, 0.0], [8.0, 6.0, -10.0], [4.0, 9.0, -10.0]],
        ]);
        let o = |y, u| Opening { u, y, depth: 0.2, door: false };
        // one in the gable's point, one above the slope
        let f = facade([0.0, 0.0, 0.3], [8.0, 0.0, 0.3], 8.9, vec![o([6.8, 7.8], [2.5, 3.5]), o([7.5, 8.5], [0.5, 1.5])]);
        let mut all = join(v, parts, Some(&roofs), &Street { facades: vec![f], ..Default::default() });
        let h = &all.houses[0];
        let want = 8.0 * 10.3 * 7.5 + 8.0 * 5.0 * 8.0;
        assert!((volume(h) - want).abs() < 1e-3, "{} {want}", volume(h));
        assert_eq!(h.cuts.len(), 1, "{:?}", h.cuts);
        assert!((h.roof_share - 82.4 / 122.4).abs() < 1e-9 && (h.top - 9.0).abs() < 1e-9);
        // red west of the ridge, blue east of it
        let rgb = (0..20 * 20).map(|i| if i % 20 < 5 { [0.8, 0.2, 0.2] } else { [0.2, 0.2, 0.8] }).collect();
        all.paint(Ortho { x0: -1.0, z0: -18.0, px: 1.0, w: 20, h: 20, rgb, near: None });
        let h = &all.houses[0];
        let c: Vec<[u8; 3]> = h.roof_colours.values().copied().collect();
        assert!(c.len() == 3 && c.contains(&[51, 51, 204]) && c.contains(&[204, 51, 51]), "{c:?}");
    }

    #[test]
    fn a_court_stays_open() {
        let mut v = Vertices::default();
        let outer = ring(&mut v, &[[0.0, 0.0], [10.0, 0.0], [10.0, -10.0], [0.0, -10.0]]);
        let mut court = ring(&mut v, &[[4.0, -4.0], [6.0, -4.0], [6.0, -6.0], [4.0, -6.0]]);
        court.reverse();
        let parts = vec![Part { building: "1".into(), rings: vec![outer, court], under: None, ground: 0.0, top: 3.0, roof: None }];
        let all = join(v, parts, None, &Street { facades: vec![facade([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], 3.0, vec![])], ..Default::default() });
        assert!((volume(&all.houses[0]) - 288.0).abs() < 1e-6);
    }
}
