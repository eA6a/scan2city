//! IFC 2x3, 4 and 4.3 in STEP form: the body geometry of each product as triangles.
//!
//! Read: tessellated and faceted bodies, extrusions of common profiles, mapped items, placements,
//! units and the map conversion. Boolean results, sweeps and curved faces are reported as not
//! read, and openings are not cut out of the walls that hold them.

use super::{cross, dot, Collector, Mesh};
use crate::error::{InteropError, InteropResult};
use crate::primitives::*;
use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

type V3 = [f64; 3];

#[derive(Debug, Clone)]
enum Arg {
    Null,
    Num(f64),
    Str(String),
    Enum(String),
    Ref(u64),
    List(Vec<Arg>),
    Typed(String, Vec<Arg>),
}

impl Arg {
    fn num(&self) -> Option<f64> {
        match self {
            Arg::Num(v) => Some(*v),
            Arg::Typed(_, a) => a.first()?.num(),
            _ => None,
        }
    }
    fn id(&self) -> Option<u64> {
        if let Arg::Ref(i) = self { Some(*i) } else { None }
    }
    fn list(&self) -> &[Arg] {
        if let Arg::List(l) = self { l } else { &[] }
    }
    fn text(&self) -> &str {
        match self {
            Arg::Str(s) | Arg::Enum(s) => s,
            _ => "",
        }
    }
    fn nums(&self) -> Vec<f64> {
        self.list().iter().filter_map(Arg::num).collect()
    }
}

// ---------------------------------------------------------------- STEP text

struct Step<'a> {
    s: &'a [u8],
    i: usize,
}

impl Step<'_> {
    fn space(&mut self) {
        loop {
            while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
                self.i += 1;
            }
            if !self.s[self.i.min(self.s.len())..].starts_with(b"/*") {
                return;
            }
            while self.i < self.s.len() && !self.s[self.i..].starts_with(b"*/") {
                self.i += 1;
            }
            self.i += 2;
        }
    }

    fn peek(&mut self) -> u8 {
        self.space();
        self.s.get(self.i).copied().unwrap_or(0)
    }

    fn take(&mut self, ch: u8) -> Option<()> {
        (self.peek() == ch).then(|| self.i += 1)
    }

    fn word(&mut self) -> String {
        let a = self.i;
        while self.s.get(self.i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_') {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[a..self.i]).to_ascii_uppercase()
    }

    /// "(a, b, ...)"
    fn args(&mut self, depth: u32) -> Option<Vec<Arg>> {
        if depth > 64 {
            return None;
        }
        self.take(b'(')?;
        let mut out = Vec::new();
        if self.take(b')').is_some() {
            return Some(out);
        }
        loop {
            out.push(self.arg(depth)?);
            if self.take(b')').is_some() {
                return Some(out);
            }
            self.take(b',')?;
        }
    }

    fn arg(&mut self, depth: u32) -> Option<Arg> {
        Some(match self.peek() {
            b'$' | b'*' => {
                self.i += 1;
                Arg::Null
            }
            b'(' => Arg::List(self.args(depth + 1)?),
            b'#' => {
                self.i += 1;
                Arg::Ref(self.word().parse().ok()?)
            }
            b'.' => {
                self.i += 1;
                let w = self.word();
                self.take(b'.')?;
                Arg::Enum(w)
            }
            b'\'' => Arg::Str(self.string()?),
            b'"' => {
                let end = self.s[self.i + 1..].iter().position(|b| *b == b'"')?;
                self.i += end + 2;
                Arg::Null
            }
            b if b.is_ascii_alphabetic() => {
                let w = self.word();
                Arg::Typed(w, self.args(depth + 1)?)
            }
            _ => {
                let a = self.i;
                while self.s.get(self.i).is_some_and(|b| b"+-.0123456789eE".contains(b)) {
                    self.i += 1;
                }
                Arg::Num(std::str::from_utf8(&self.s[a..self.i]).ok()?.parse().ok()?)
            }
        })
    }

    fn string(&mut self) -> Option<String> {
        self.i += 1;
        let mut raw = Vec::new();
        loop {
            match *self.s.get(self.i)? {
                b'\'' if self.s.get(self.i + 1) == Some(&b'\'') => {
                    raw.push(b'\'');
                    self.i += 2;
                }
                b'\'' => {
                    self.i += 1;
                    return Some(decode(&String::from_utf8_lossy(&raw)));
                }
                b => {
                    raw.push(b);
                    self.i += 1;
                }
            }
        }
    }
}

/// `\X2\0627\X0\` holds UTF-16, `\X\E9` one Latin-1 character.
fn decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some((hex, after)) = tail.strip_prefix("\\X2\\").and_then(|t| t.split_once("\\X0\\")) {
            let units: Vec<u16> = hex.as_bytes().chunks_exact(4).filter_map(|h| u16::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()).collect();
            out.push_str(&String::from_utf16_lossy(&units));
            rest = after;
        } else if let Some((b, after)) = tail.strip_prefix("\\X\\").and_then(|t| Some((u8::from_str_radix(t.get(..2)?, 16).ok()?, &t[2..]))) {
            out.push(b as char);
            rest = after;
        } else {
            out.push('\\');
            rest = &tail[1..];
        }
    }
    out + rest
}

type Entities = HashMap<u64, (String, Vec<Arg>)>;

fn parse(text: &str) -> InteropResult<Entities> {
    let mut p = Step { s: text.trim_start_matches('\u{feff}').as_bytes(), i: 0 };
    if !p.s.trim_ascii_start().starts_with(b"ISO-10303-21") {
        return Err(InteropError::MissingElement("ISO-10303-21 header (only the STEP form of IFC is read)".into()));
    }
    let bad = |i: usize| InteropError::InvalidGeometry(format!("STEP syntax near byte {i}"));
    let data = text.find("DATA;").ok_or_else(|| InteropError::MissingElement("DATA section".into()))?;
    p.i = data - (text.len() - p.s.len()) + 5;
    let mut out = HashMap::new();
    while p.peek() == b'#' {
        let at = p.i;
        let mut one = || {
            p.i += 1;
            let id = p.word().parse().ok()?;
            p.take(b'=')?;
            let entity = if p.peek() == b'(' {
                // several types in one instance: "( A() B(...) )"
                p.i += 1;
                let mut parts = Vec::new();
                while p.take(b')').is_none() {
                    parts.push(p.arg(0)?);
                }
                (String::new(), parts)
            } else {
                (p.word(), p.args(0)?)
            };
            p.take(b';')?;
            Some((id, entity))
        };
        let (id, entity) = one().ok_or_else(|| bad(at))?;
        out.insert(id, entity);
    }
    if !p.s[p.i.min(p.s.len())..].starts_with(b"ENDSEC") {
        return Err(bad(p.i));
    }
    Ok(out)
}

// ---------------------------------------------------------------- placements

/// Columns x, y, z and the origin.
#[derive(Debug, Clone, Copy)]
struct Frame([V3; 4]);

const IDENTITY: Frame = Frame([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]]);

impl Frame {
    fn vector(&self, v: V3) -> V3 {
        std::array::from_fn(|k| self.0[0][k] * v[0] + self.0[1][k] * v[1] + self.0[2][k] * v[2])
    }
    fn apply(&self, p: V3) -> V3 {
        let v = self.vector(p);
        std::array::from_fn(|k| v[k] + self.0[3][k])
    }
    fn then(&self, inner: &Frame) -> Frame {
        Frame([self.vector(inner.0[0]), self.vector(inner.0[1]), self.vector(inner.0[2]), self.apply(inner.0[3])])
    }
    /// Inverse of a frame without scale.
    fn inverse(&self) -> Frame {
        let m = &self.0;
        let rows: [V3; 3] = std::array::from_fn(|r| std::array::from_fn(|k| m[k][r]));
        Frame([rows[0], rows[1], rows[2], [-dot(m[0], m[3]), -dot(m[1], m[3]), -dot(m[2], m[3])]])
    }
}

fn unit(v: V3) -> Option<V3> {
    let l = dot(v, v).sqrt();
    (l > 1e-12).then(|| v.map(|c| c / l))
}

struct Model<'a> {
    e: &'a Entities,
    skipped: Vec<String>,
}

impl<'a> Model<'a> {
    fn get(&self, a: &Arg) -> Option<(&'a str, &'a [Arg])> {
        self.e.get(&a.id()?).map(|(t, a)| (t.as_str(), a.as_slice()))
    }

    fn skip(&mut self, what: impl Into<String>) {
        self.skipped.push(what.into());
    }

    /// A point or direction; two-dimensional ones get z = 0.
    fn xyz(&self, a: &Arg) -> Option<V3> {
        let v = self.get(a)?.1.first()?.nums();
        (v.len() >= 2).then(|| [v[0], v[1], v.get(2).copied().unwrap_or(0.0)])
    }

    fn axes(&self, a: &Arg) -> Frame {
        let Some((kind, args)) = self.get(a) else { return IDENTITY };
        let at = |i: usize| args.get(i).and_then(|a| self.xyz(a));
        let origin = at(0).unwrap_or([0.0; 3]);
        let (z, x) = if kind == "IFCAXIS2PLACEMENT2D" { (None, at(1)) } else { (at(1), at(2)) };
        let z = z.and_then(unit).unwrap_or([0.0, 0.0, 1.0]);
        let x = x.unwrap_or([1.0, 0.0, 0.0]);
        // the part of x square to z
        let square = |x: V3| unit(std::array::from_fn(|k| x[k] - dot(x, z) * z[k]));
        let x = square(x).or_else(|| square([0.0, 1.0, 0.0])).unwrap_or([1.0, 0.0, 0.0]);
        Frame([x, cross(z, x), z, origin])
    }

    fn placement(&self, a: &Arg, depth: u32) -> Frame {
        match self.get(a) {
            Some(("IFCLOCALPLACEMENT", [parent, relative, ..])) if depth < 100 => self.placement(parent, depth + 1).then(&self.axes(relative)),
            // the position along a curve also comes as plain coordinates
            Some(("IFCLINEARPLACEMENT", [_, _, cartesian, ..])) => self.axes(cartesian),
            _ => IDENTITY,
        }
    }

    // ------------------------------------------------------------ shapes

    fn item(&mut self, a: &Arg, f: &Frame, mesh: &mut Mesh, depth: u32) {
        let Some((kind, args)) = self.get(a) else { return };
        if depth > 32 {
            return self.skip("items nested too deep");
        }
        match (kind, args) {
            ("IFCTRIANGULATEDFACESET" | "IFCTRIANGULATEDIRREGULARNETWORK", [coords, _, _, index, rest @ ..]) => {
                let (points, remap) = (self.coordinates(coords, f), rest.first().map(Arg::nums).unwrap_or_default());
                for t in index.list() {
                    match self.corners(t, &points, &remap)[..] {
                        [a, b, c] => mesh.triangle([a, b, c]),
                        _ => self.skip("triangle with an unknown corner"),
                    }
                }
            }
            ("IFCPOLYGONALFACESET", [coords, _, faces, rest @ ..]) => {
                let (points, remap) = (self.coordinates(coords, f), rest.first().map(Arg::nums).unwrap_or_default());
                for face in faces.list() {
                    let Some((_, g)) = self.get(face) else { continue };
                    let mut rings = vec![self.corners(&g[0], &points, &remap)];
                    rings.extend(g.get(1).map(Arg::list).unwrap_or_default().iter().map(|r| self.corners(r, &points, &remap)));
                    mesh.polygon(&rings);
                }
            }
            ("IFCFACETEDBREP", [shell, ..]) => self.shell(shell, f, mesh),
            ("IFCFACETEDBREPWITHVOIDS", [shell, voids, ..]) => {
                self.shell(shell, f, mesh);
                voids.list().iter().for_each(|s| self.shell(s, f, mesh));
            }
            ("IFCSHELLBASEDSURFACEMODEL" | "IFCFACEBASEDSURFACEMODEL", [shells, ..]) => shells.list().iter().for_each(|s| self.shell(s, f, mesh)),
            ("IFCEXTRUDEDAREASOLID", [profile, position, direction, depth, ..]) => {
                let Some(rings) = self.profile(profile) else { return };
                let (Some(d), Some(length)) = (self.xyz(direction).and_then(unit), depth.num()) else { return self.skip("extrusion without a direction") };
                extrude(rings, &f.then(&self.axes(position)), d.map(|c| c * length), mesh);
            }
            ("IFCMAPPEDITEM", [source, target]) => {
                let Some((_, [origin, shape, ..])) = self.get(source) else { return };
                let f = f.then(&self.operator(target)).then(&self.axes(origin).inverse());
                if let Some((_, [_, _, _, items, ..])) = self.get(shape) {
                    items.list().iter().for_each(|i| self.item(i, &f, mesh, depth + 1));
                }
            }
            _ => self.skip(format!("{kind} not read")),
        }
    }

    fn coordinates(&self, a: &Arg, f: &Frame) -> Vec<V3> {
        let Some((_, [list, ..])) = self.get(a) else { return vec![] };
        list.list().iter().map(|p| p.nums()).filter(|p| p.len() == 3).map(|p| f.apply([p[0], p[1], p[2]])).collect()
    }

    /// Corners by their numbers, which count from 1 and may go through a second list.
    fn corners(&self, a: &Arg, points: &[V3], remap: &[f64]) -> Vec<V3> {
        let nth = |i: f64| (i as usize).checked_sub(1);
        a.nums()
            .into_iter()
            .filter_map(|i| {
                let i = if remap.is_empty() { i } else { *remap.get(nth(i)?)? };
                points.get(nth(i)?).copied()
            })
            .collect()
    }

    fn shell(&mut self, a: &Arg, f: &Frame, mesh: &mut Mesh) {
        let Some((_, [faces, ..])) = self.get(a) else { return };
        for face in faces.list() {
            let Some((kind, [bounds, ..])) = self.get(face) else { continue };
            if kind != "IFCFACE" {
                self.skip(format!("{kind} not read"));
                continue;
            }
            let mut rings = Vec::new();
            for b in bounds.list() {
                let Some((bound, [l, orientation])) = self.get(b) else { continue };
                let Some(("IFCPOLYLOOP", [points])) = self.get(l) else {
                    self.skip("face bounded by something other than straight lines");
                    continue;
                };
                let mut ring: Vec<V3> = points.list().iter().filter_map(|p| self.xyz(p)).map(|p| f.apply(p)).collect();
                if orientation.text() == "F" {
                    ring.reverse();
                }
                // the outer bound goes first
                if bound == "IFCFACEOUTERBOUND" { rings.insert(0, ring) } else { rings.push(ring) }
            }
            if !rings.is_empty() {
                mesh.polygon(&rings);
            }
        }
    }

    fn operator(&self, a: &Arg) -> Frame {
        let Some((_, args)) = self.get(a) else { return IDENTITY };
        let at = |i: usize| args.get(i).and_then(|a| self.xyz(a));
        let scale = |i: usize, or: f64| args.get(i).and_then(Arg::num).unwrap_or(or);
        let x = at(0).and_then(unit).unwrap_or([1.0, 0.0, 0.0]);
        let z = at(4).and_then(unit).unwrap_or_else(|| at(1).and_then(|y| unit(cross(x, y))).unwrap_or([0.0, 0.0, 1.0]));
        let mut y = cross(z, x);
        // a given second axis may mirror
        if at(1).is_some_and(|given| dot(given, y) < 0.0) {
            y = y.map(|c| -c);
        }
        let s = scale(3, 1.0);
        let (sy, sz) = (scale(5, s), scale(6, s));
        Frame([x.map(|c| c * s), y.map(|c| c * sy), z.map(|c| c * sz), at(2).unwrap_or([0.0; 3])])
    }

    /// Outer ring, then holes, in the profile's plane.
    fn profile(&mut self, a: &Arg) -> Option<Vec<Vec<V3>>> {
        let (kind, args) = self.get(a)?;
        let size = |i: usize| args.get(i).and_then(Arg::num);
        let circle = |r: f64| (0..64).map(|i| (TAU * i as f64 / 64.0).sin_cos()).map(|(s, c)| [r * c, r * s, 0.0]).collect::<Vec<V3>>();
        let rectangle = |x: f64, y: f64| vec![[-x / 2.0, -y / 2.0, 0.0], [x / 2.0, -y / 2.0, 0.0], [x / 2.0, y / 2.0, 0.0], [-x / 2.0, y / 2.0, 0.0]];
        let rings = match kind {
            "IFCRECTANGLEPROFILEDEF" => vec![rectangle(size(3)?, size(4)?)],
            "IFCCIRCLEPROFILEDEF" => vec![circle(size(3)?)],
            "IFCCIRCLEHOLLOWPROFILEDEF" => vec![circle(size(3)?), circle(size(3)? - size(4)?)],
            "IFCARBITRARYCLOSEDPROFILEDEF" => return Some(vec![self.curve(&args[2])?]),
            "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
                let mut rings = vec![self.curve(&args[2])?];
                for v in args[3].list() {
                    rings.push(self.curve(v)?);
                }
                return Some(rings);
            }
            _ => {
                self.skip(format!("{kind} not read"));
                return None;
            }
        };
        let f = self.axes(&args[2]);
        Some(rings.into_iter().map(|r| r.into_iter().map(|p| f.apply(p)).collect()).collect())
    }

    fn curve(&mut self, a: &Arg) -> Option<Vec<V3>> {
        let (kind, args) = self.get(a)?;
        match (kind, args) {
            ("IFCPOLYLINE", [points]) => points.list().iter().map(|p| self.xyz(p)).collect(),
            ("IFCINDEXEDPOLYCURVE", [points, segments, ..]) => {
                let list: Vec<V3> = self.get(points)?.1.first()?.list().iter().map(|p| p.nums()).filter(|p| p.len() >= 2).map(|p| [p[0], p[1], 0.0]).collect();
                if segments.list().is_empty() {
                    return Some(list);
                }
                let mut out: Vec<V3> = Vec::new();
                for s in segments.list() {
                    let Arg::Typed(kind, index) = s else { return None };
                    let p: Vec<V3> = index.first()?.nums().iter().filter_map(|i| list.get((*i as usize).checked_sub(1)?).copied()).collect();
                    let run = if kind == "IFCARCINDEX" && p.len() == 3 { arc([p[0], p[1], p[2]]) } else { p };
                    out.extend(run.into_iter().skip(usize::from(!out.is_empty())));
                }
                Some(out)
            }
            _ => {
                self.skip(format!("{kind} not read"));
                None
            }
        }
    }
}

/// Points from the first through the second to the third.
fn arc(p: [V3; 3]) -> Vec<V3> {
    let (ax, ay, bx, by) = (p[1][0] - p[0][0], p[1][1] - p[0][1], p[2][0] - p[0][0], p[2][1] - p[0][1]);
    let d = 2.0 * (ax * by - ay * bx);
    if d.abs() < 1e-12 {
        return p.to_vec();
    }
    let (a2, b2) = (ax * ax + ay * ay, bx * bx + by * by);
    let o = [p[0][0] + (by * a2 - ay * b2) / d, p[0][1] + (ax * b2 - bx * a2) / d];
    let r = (p[0][0] - o[0]).hypot(p[0][1] - o[1]);
    let angle = |q: V3| (q[1] - o[1]).atan2(q[0] - o[0]);
    let sign = d.signum();
    let sweep = (sign * (angle(p[2]) - angle(p[0]))).rem_euclid(TAU);
    let n = (sweep / TAU * 64.0).ceil().max(2.0) as usize;
    let mut out: Vec<V3> = (0..=n).map(|i| angle(p[0]) + sign * sweep * i as f64 / n as f64).map(|t| [o[0] + r * t.cos(), o[1] + r * t.sin(), 0.0]).collect();
    (out[0], out[n]) = (p[0], p[2]);
    out
}

fn extrude(mut rings: Vec<Vec<V3>>, f: &Frame, along: V3, mesh: &mut Mesh) {
    let mirrored = dot(cross(f.0[0], f.0[1]), f.0[2]) < 0.0;
    for (i, r) in rings.iter_mut().enumerate() {
        if r.len() > 1 && r.first() == r.last() {
            r.pop();
        }
        if r.len() < 3 {
            return;
        }
        // the outer ring counter-clockwise, holes clockwise, seen against the extrusion
        let area: f64 = (0..r.len()).map(|k| { let (a, b) = (r[k], r[(k + 1) % r.len()]); a[0] * b[1] - b[0] * a[1] }).sum();
        if (area > 0.0) != ((i == 0) != ((along[2] < 0.0) != mirrored)) {
            r.reverse();
        }
    }
    let low: Vec<Vec<V3>> = rings.iter().map(|r| r.iter().map(|p| f.apply(*p)).collect()).collect();
    let high: Vec<Vec<V3>> = rings.iter().map(|r| r.iter().map(|p| f.apply(std::array::from_fn(|k| p[k] + along[k]))).collect()).collect();
    mesh.polygon(&high);
    mesh.polygon(&low.iter().map(|r| r.iter().rev().copied().collect()).collect::<Vec<_>>());
    for (l, h) in low.iter().zip(&high) {
        for k in 0..l.len() {
            let n = (k + 1) % l.len();
            mesh.triangle([l[k], l[n], h[n]]);
            mesh.triangle([l[k], h[n], h[k]]);
        }
    }
}

// ---------------------------------------------------------------- file

pub(crate) fn read(text: &str, c: &mut Collector) -> InteropResult<()> {
    let e = parse(text)?;
    let mut m = Model { e: &e, skipped: Vec::new() };
    let metres = length_unit(&m)?;
    let world = map_conversion(&m, metres, c);

    let voids: HashSet<u64> = e.values().filter(|(t, _)| t == "IFCRELVOIDSELEMENT").filter_map(|(_, a)| a.get(4)?.id()).collect();
    let mut ids: Vec<u64> = e.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let (kind, args) = &e[&id];
        // every product: GlobalId, OwnerHistory, Name, Description, ObjectType, ObjectPlacement, Representation
        if args.len() < 7 || kind == "IFCOPENINGELEMENT" {
            continue;
        }
        let Some(("IFCPRODUCTDEFINITIONSHAPE", [_, _, shapes])) = m.get(&args[6]) else { continue };
        let f = world.then(&m.placement(&args[5], 0));
        let mut mesh = Mesh::default();
        let mut body = false;
        for s in shapes.list() {
            let Some((_, [_, name, _, items])) = m.get(s) else { continue };
            // the others are axes, boxes and symbols
            if !matches!(name.text(), "Body" | "Surface" | "Facetation" | "Tessellation") {
                continue;
            }
            body = true;
            items.list().iter().for_each(|i| m.item(i, &f, &mut mesh, 0));
        }
        if voids.contains(&id) {
            m.skip("opening not cut out of its element");
        }
        if mesh.is_empty() {
            m.skip(if body { format!("{kind} without readable geometry") } else { format!("{kind} without a body") });
            continue;
        }
        use InteropFeatureType as T;
        let (feature, shape) = match kind.as_str() {
            "IFCSITE" | "IFCGEOGRAPHICELEMENT" => (T::Terrain, "TIN"),
            "IFCBUILDINGELEMENTPROXY" | "IFCCIVILELEMENT" => (T::Surface, "Mesh"),
            k if k.starts_with("IFCRAIL") && k != "IFCRAILING" => (T::Railway, "Mesh"),
            _ => (T::Structure, "Mesh"),
        };
        c.add(feature, args[2].text(), mesh.surface(shape), &[("class", kind.as_str().into()), ("global_id", args[0].text().into())]);
    }
    m.skipped.into_iter().for_each(|s| c.warn(s));
    Ok(())
}

/// Metres per length unit of the file.
fn length_unit(m: &Model) -> InteropResult<f64> {
    let units = m.e.values().find(|(t, _)| t == "IFCPROJECT").and_then(|(_, a)| m.get(a.get(8)?));
    let (_, [list]) = units.ok_or_else(|| InteropError::MissingElement("IfcUnitAssignment".into()))? else {
        return Err(InteropError::MissingElement("IfcUnitAssignment".into()));
    };
    list.list().iter().find_map(|u| length(m, u)).ok_or_else(|| InteropError::MissingElement("length unit".into()))
}

fn length(m: &Model, unit: &Arg) -> Option<f64> {
    match m.get(unit)? {
        ("IFCSIUNIT", [_, kind, prefix, _]) if kind.text() == "LENGTHUNIT" => Some(match prefix.text() {
            "" => 1.0,
            "MILLI" => 1e-3,
            "CENTI" => 1e-2,
            "DECI" => 1e-1,
            "KILO" => 1e3,
            _ => return None,
        }),
        ("IFCCONVERSIONBASEDUNIT", [_, kind, _, factor, ..]) if kind.text() == "LENGTHUNIT" => {
            let (_, [value, base]) = m.get(factor)? else { return None };
            Some(value.num()? * length(m, base)?)
        }
        _ => None,
    }
}

/// From file coordinates to metres, on the map when the file says where it is.
fn map_conversion(m: &Model, metres: f64, c: &mut Collector) -> Frame {
    let scaled = |s: f64| Frame([[s, 0.0, 0.0], [0.0, s, 0.0], [0.0, 0.0, s], [0.0; 3]]);
    let Some((_, a)) = m.e.values().find(|(t, _)| t == "IFCMAPCONVERSION") else { return scaled(metres) };
    let v = |i: usize, or: f64| a.get(i).and_then(Arg::num).unwrap_or(or);
    let crs = a.get(1).and_then(|r| m.get(r)).map(|(_, a)| a).unwrap_or_default();
    if let Some(code) = crs.first().and_then(|n| n.text().to_ascii_uppercase().strip_prefix("EPSG:").and_then(|s| s.trim().parse().ok())) {
        c.crs = Some(CrsRef::new("EPSG".into(), code));
    }
    let map_unit = crs.get(6).and_then(|u| length(m, u)).unwrap_or(metres);
    let (x, y) = (v(5, 1.0), v(6, 0.0));
    let l = x.hypot(y);
    let (cos, sin) = if l > 0.0 { (x / l, y / l) } else { (1.0, 0.0) };
    let s = v(7, 1.0) * map_unit;
    Frame([[s * cos, s * sin, 0.0], [-s * sin, s * cos, 0.0], [0.0, 0.0, s], [v(2, 0.0) * map_unit, v(3, 0.0) * map_unit, v(4, 0.0) * map_unit]])
}
