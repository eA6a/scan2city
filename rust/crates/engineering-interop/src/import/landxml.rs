//! LandXML: TIN surfaces, points, parcels, plan lines, alignments with profiles, pipe networks.
//! The file orders coordinates northing, easting, elevation.

use super::xml::{self, Node};
use super::{numbers, Collector, Mesh};
use crate::error::{InteropError, InteropResult};
use crate::primitives::*;
use std::collections::HashMap;
use std::f64::consts::TAU;

fn length_unit(name: &str) -> InteropResult<f64> {
    Ok(match name.to_ascii_lowercase().as_str() {
        "meter" => 1.0,
        "millimeter" => 0.001,
        "centimeter" => 0.01,
        "kilometer" => 1000.0,
        "foot" => 0.3048,
        "ussurveyfoot" => 1200.0 / 3937.0,
        "inch" => 0.0254,
        "mile" => 1609.344,
        _ => return Err(InteropError::InvalidAttribute(format!("unit {name}"))),
    })
}

struct Reader<'a> {
    /// metres per file unit, and metres per pipe diameter unit
    unit: f64,
    diameter: f64,
    /// named points as easting, northing, height in metres
    named: HashMap<&'a str, [f64; 3]>,
}

/// One plan element: stations from its start, points and bearings (clockwise from north).
struct Piece {
    kind: &'static str,
    length: f64,
    radius: Option<f64>,
    run: Vec<(f64, [f64; 2], f64)>,
}

impl Piece {
    /// Area between an arc and the chords drawn for it; positive on a left turn.
    fn beyond_chords(&self) -> f64 {
        let Some(r) = self.radius else { return 0.0 };
        let (first, second) = (self.run[0].2, self.run[1].2);
        let left = (first - second).rem_euclid(TAU) < TAU / 2.0;
        let n = (self.run.len() - 1) as f64;
        let step = self.length / r / n;
        let area = n * r * r / 2.0 * (step - step.sin());
        if left { area } else { -area }
    }
}

pub(crate) fn read(text: &str, c: &mut Collector) -> InteropResult<()> {
    let root = xml::parse(text)?;
    if root.name != "LandXML" {
        return Err(InteropError::MissingElement(format!("LandXML, found {}", root.name)));
    }
    let units = root.child("Units").and_then(|u| u.children.first()).ok_or_else(|| InteropError::MissingElement("Units".into()))?;
    let unit = length_unit(units.attr("linearUnit").ok_or_else(|| InteropError::MissingAttribute("linearUnit".into()))?)?;
    if units.attr("elevationUnit").is_some_and(|e| length_unit(e).ok() != Some(unit)) {
        return Err(InteropError::UnsupportedFeature("elevations in another unit than plan coordinates".into()));
    }
    let diameter = units.attr("diameterUnit").map_or(Ok(unit), length_unit)?;
    if let Some(code) = root.child("CoordinateSystem").and_then(|n| n.attr("epsgCode")).and_then(|v| v.parse().ok()) {
        c.crs = Some(CrsRef::new("EPSG".into(), code));
    }
    let mut r = Reader { unit, diameter, named: HashMap::new() };

    let mut points = Vec::new();
    for group in root.descendants("CgPoints") {
        points.extend(group.all("CgPoint"));
    }
    for p in &points {
        // points without coordinates refer to another one
        let Some((at, has_height)) = r.point(p) else { continue };
        if let Some(name) = p.attr("name") {
            r.named.insert(name, at);
        }
        let mut props = vec![("has_height", has_height.into())];
        for k in ["code", "desc"] {
            if let Some(v) = p.attr(k) {
                props.push((k, v.into()));
            }
        }
        c.add(InteropFeatureType::Point, p.attr("name").unwrap_or_default(), InteropGeometry::Point(Point3D::new(at[0], at[1], at[2])), &props);
    }
    for s in root.descendants("Surface") {
        r.surface(s, c)?;
    }
    for p in root.descendants("Parcel") {
        r.parcel(p, c);
    }
    for f in root.descendants("PlanFeature") {
        for g in f.all("CoordGeom") {
            let pieces = r.coord_geom(g, c);
            // unconnected lines are separate features
            let mut line: Vec<Point3D> = Vec::new();
            for p in pieces {
                if line.last().is_some_and(|l| (l.x - p.run[0].1[0]).hypot(l.y - p.run[0].1[1]) > 1e-3) {
                    let done = std::mem::take(&mut line);
                    c.add(InteropFeatureType::LineString, f.attr("name").unwrap_or_default(), InteropGeometry::LineString(done), &[]);
                }
                let skip = usize::from(!line.is_empty());
                line.extend(p.run.iter().skip(skip).map(|(_, q, _)| Point3D::new(q[0], q[1], 0.0)));
            }
            if line.len() > 1 {
                c.add(InteropFeatureType::LineString, f.attr("name").unwrap_or_default(), InteropGeometry::LineString(line), &[]);
            }
        }
    }
    for a in root.descendants("Alignment") {
        r.alignment(a, c);
    }
    for n in root.descendants("PipeNetwork") {
        r.pipes(n, c);
    }
    for name in ["Roadway", "GradeModel", "Survey", "Watershed"] {
        for _ in root.descendants(name) {
            c.warn(format!("{name} not read"));
        }
    }
    Ok(())
}

impl<'a> Reader<'a> {
    /// A point from its text or its reference; the flag tells whether it has a height.
    fn point(&self, n: &Node) -> Option<([f64; 3], bool)> {
        if let Some(p) = n.attr("pntRef").and_then(|name| self.named.get(name)) {
            return Some((*p, true));
        }
        let v = numbers(&n.text);
        let u = self.unit;
        (v.len() >= 2).then(|| ([v[1] * u, v[0] * u, v.get(2).map_or(0.0, |z| z * u)], v.len() > 2))
    }

    fn plan(&self, n: &Node, child: &str) -> Option<[f64; 2]> {
        self.point(n.child(child)?).map(|(p, _)| [p[0], p[1]])
    }

    fn surface(&self, s: &Node, c: &mut Collector) -> InteropResult<()> {
        let name = s.attr("name").unwrap_or_default();
        let Some(def) = s.child("Definition") else {
            c.warn("surface without a definition");
            return Ok(());
        };
        let mut ids = HashMap::new();
        for p in def.all("Pnts").flat_map(|g| g.all("P")) {
            if let (Some(id), Some((at, true))) = (p.attr("id"), self.point(p)) {
                ids.insert(id, at);
            }
        }
        let mut mesh = Mesh::default();
        for f in def.all("Faces").flat_map(|g| g.all("F")) {
            if f.attr("i") == Some("1") {
                continue; // an invisible face
            }
            let corners: Option<Vec<[f64; 3]>> = f.text.split_ascii_whitespace().map(|id| ids.get(id).copied()).collect();
            let Some(corners) = corners else {
                c.warn(format!("surface {name}: face with an unknown point left out"));
                continue;
            };
            match corners[..] {
                [a, b, d] => mesh.triangle([a, b, d]),
                [a, b, d, e] => {
                    mesh.triangle([a, b, d]);
                    mesh.triangle([a, d, e]);
                }
                _ => c.warn(format!("surface {name}: face without 3 or 4 corners")),
            }
        }
        if mesh.is_empty() {
            c.warn(format!("surface {name} has no faces"));
            return Ok(());
        }
        // all faces up
        for f in &mut mesh.faces {
            let [a, b, d] = f.map(|i| mesh.points[i]);
            if super::cross(super::sub(b, a), super::sub(d, a))[2] < 0.0 {
                f.swap(1, 2);
            }
        }
        let mut props = Vec::new();
        for (key, attr) in [("stated_area_2d", "area2DSurf"), ("stated_area_3d", "area3DSurf")] {
            if let Some(v) = def.num(attr) {
                props.push((key, (v * self.unit * self.unit).into()));
            }
        }
        let mut geometry = mesh.surface("TIN");
        if let InteropGeometry::Surface(t) = &mut geometry {
            for list in s.descendants("Breakline").iter().flat_map(|b| b.all("PntList3D")) {
                let v = numbers(&list.text);
                t.breaklines.push(v.chunks_exact(3).map(|p| Point3D::new(p[1] * self.unit, p[0] * self.unit, p[2] * self.unit)).collect());
            }
        }
        c.add(InteropFeatureType::Terrain, name, geometry, &props);
        Ok(())
    }

    /// The elements of a `CoordGeom`; what cannot be read is reported and left out.
    fn coord_geom(&self, g: &Node, c: &mut Collector) -> Vec<Piece> {
        let mut out = Vec::new();
        for e in &g.children {
            let piece = match e.name.as_str() {
                "Line" => self.line(e),
                "Curve" => self.curve(e),
                "Spiral" => self.spiral(e, c),
                "IrregularLine" => self.irregular(e),
                "Feature" | "PointFeature" => continue,
                other => {
                    c.warn(format!("plan element {other} not read"));
                    continue;
                }
            };
            match piece {
                Some(p) => out.push(p),
                None => c.warn(format!("{} without usable points", e.name)),
            }
        }
        out
    }

    fn line(&self, e: &Node) -> Option<Piece> {
        polyline("Line", &[self.plan(e, "Start")?, self.plan(e, "End")?])
    }

    fn irregular(&self, e: &Node) -> Option<Piece> {
        let (list, step) = e.child("PntList2D").map(|l| (l, 2)).or_else(|| e.child("PntList3D").map(|l| (l, 3)))?;
        let points: Vec<[f64; 2]> = numbers(&list.text).chunks_exact(step).map(|p| [p[1] * self.unit, p[0] * self.unit]).collect();
        polyline("IrregularLine", &points)
    }

    /// A circular arc through its start and end about its centre.
    fn curve(&self, e: &Node) -> Option<Piece> {
        let (s, t, o) = (self.plan(e, "Start")?, self.plan(e, "End")?, self.plan(e, "Center")?);
        let right = e.attr("rot")? == "cw";
        let sign = if right { 1.0 } else { -1.0 };
        let radius = (s[0] - o[0]).hypot(s[1] - o[1]);
        // bearings from the centre
        let az = |p: [f64; 2]| (p[0] - o[0]).atan2(p[1] - o[1]);
        let sweep = (sign * (az(t) - az(s))).rem_euclid(TAU);
        if !(radius > 0.0 && sweep > 0.0) {
            return None;
        }
        let n = (sweep / 0.0175).ceil().max(2.0) as usize; // a degree a step
        let run = (0..=n)
            .map(|i| {
                let a = sweep * i as f64 / n as f64;
                let h = az(s) + sign * a;
                let p = match i {
                    0 => s,
                    i if i == n => t,
                    _ => [o[0] + radius * h.sin(), o[1] + radius * h.cos()],
                };
                (radius * a, p, (h + sign * TAU / 4.0).rem_euclid(TAU))
            })
            .collect();
        Some(Piece { kind: "Curve", length: radius * sweep, radius: Some(radius), run })
    }

    /// A clothoid from its start, along the tangent to its PI.
    fn spiral(&self, e: &Node, c: &mut Collector) -> Option<Piece> {
        let (s, t, pi) = (self.plan(e, "Start")?, self.plan(e, "End")?, self.plan(e, "PI")?);
        let length = e.num("length")? * self.unit;
        let sign = if e.attr("rot")? == "cw" { 1.0 } else { -1.0 };
        if e.attr("spiType").is_some_and(|k| k != "clothoid") {
            c.warn(format!("{} spiral read as a clothoid", e.attr("spiType").unwrap()));
        }
        let curvature = |k: &str| match e.attr(k)?.trim() {
            "INF" => Some(0.0),
            v => v.parse::<f64>().ok().filter(|r| *r > 0.0).map(|r| 1.0 / (r * self.unit)),
        };
        let (k0, k1) = (curvature("radiusStart")?, curvature("radiusEnd")?);
        if !(length > 0.0) {
            return None;
        }
        let h0 = (pi[0] - s[0]).atan2(pi[1] - s[1]);
        let heading = |u: f64| h0 + sign * (k0 * u + (k1 - k0) * u * u / (2.0 * length));
        let n = 64;
        let d = length / n as f64;
        let mut p = s;
        let mut run = vec![(0.0, s, h0.rem_euclid(TAU))];
        for i in 0..n {
            let u = d * i as f64;
            // Simpson over the step
            for (w, v) in [(1.0, u), (4.0, u + d / 2.0), (1.0, u + d)] {
                p[0] += w * d / 6.0 * heading(v).sin();
                p[1] += w * d / 6.0 * heading(v).cos();
            }
            run.push((u + d, p, heading(u + d).rem_euclid(TAU)));
        }
        let gap = (p[0] - t[0]).hypot(p[1] - t[1]);
        if gap > 0.01 {
            c.warn(format!("a spiral ends {gap:.3} m from the end point the file gives"));
        }
        run.last_mut().unwrap().1 = t;
        Some(Piece { kind: "Spiral", length, radius: None, run })
    }

    fn parcel(&self, p: &Node, c: &mut Collector) {
        let name = p.attr("name").unwrap_or_default();
        if p.child("CoordGeom").is_none() {
            c.warn(if p.child("Parcels").is_some() { "parcel made of other parcels: only those are read" } else { "parcel without geometry" });
        }
        for g in p.all("CoordGeom") {
            let mut ring: Vec<Point3D> = Vec::new();
            let mut gap: f64 = 0.0;
            let mut arcs = 0.0;
            for piece in self.coord_geom(g, c) {
                arcs += piece.beyond_chords();
                if let Some(l) = ring.last() {
                    gap = gap.max((l.x - piece.run[0].1[0]).hypot(l.y - piece.run[0].1[1]));
                }
                let skip = usize::from(!ring.is_empty());
                ring.extend(piece.run.iter().skip(skip).map(|(_, q, _)| Point3D::new(q[0], q[1], 0.0)));
            }
            let [Some(a), Some(b)] = [ring.first(), ring.last()] else { continue };
            gap = gap.max((a.x - b.x).hypot(a.y - b.y));
            if gap > 0.01 || ring.len() < 4 {
                c.warn(format!("parcel {name} does not close ({gap:.3} m)"));
                continue;
            }
            let o = ring[0].clone();
            let area = 0.5 * ring.windows(2).map(|w| (w[0].x - o.x) * (w[1].y - o.y) - (w[1].x - o.x) * (w[0].y - o.y)).sum::<f64>() + arcs;
            let stated = p.num("area").map(|a| a * self.unit * self.unit);
            let data = ParcelData {
                parcel_id: name.into(),
                boundary: ring,
                holes: vec![],
                area: area.abs(),
                parcel_type: p.attr("class").or(p.attr("parcelType")).unwrap_or_default().into(),
                zoning: String::new(),
            };
            let props: Vec<(&str, serde_json::Value)> = stated.map(|a| ("stated_area", a.into())).into_iter().collect();
            c.add(InteropFeatureType::Parcel, name, InteropGeometry::Parcel(data), &props);
        }
    }

    fn alignment(&self, a: &Node, c: &mut Collector) {
        let name = a.attr("name").unwrap_or_default();
        let pieces: Vec<Piece> = a.all("CoordGeom").flat_map(|g| self.coord_geom(g, c)).collect();
        if pieces.is_empty() {
            c.warn(format!("alignment {name} without plan geometry"));
            return;
        }
        for _ in a.all("StaEquation") {
            c.warn(format!("alignment {name}: station equations ignored"));
        }
        // the design profile; further ones are named
        let profiles: Vec<&Node> = a.all("Profile").flat_map(|p| p.all("ProfAlign")).collect();
        for p in profiles.iter().skip(1) {
            c.warn(format!("alignment {name}: further profile {} not read", p.attr("name").unwrap_or_default()));
        }
        let vertical = profiles.first().map(|p| self.profile(p, name, c)).unwrap_or_default();

        let mut station = a.num("staStart").unwrap_or(0.0) * self.unit;
        let mut horizontal = Vec::new();
        let mut stations: Vec<StationPoint> = Vec::new();
        let mut gap: f64 = 0.0;
        for p in &pieces {
            if let Some(l) = stations.last() {
                gap = gap.max((l.point.x - p.run[0].1[0]).hypot(l.point.y - p.run[0].1[1]));
            }
            let at = |(s, q, h): &(f64, [f64; 2], f64)| {
                let s = station + s;
                StationPoint { station: s, point: Point3D::new(q[0], q[1], elevation(&vertical, s).unwrap_or(0.0)), direction: *h }
            };
            let run: Vec<StationPoint> = p.run.iter().map(at).collect();
            horizontal.push(AlignmentElement {
                element_type: p.kind.into(),
                start_station: station,
                length: p.length,
                geometry: run.iter().map(|s| s.point.clone()).collect(),
                parameters: p.radius.map(|r| ("radius".to_string(), r)).into_iter().collect(),
            });
            let skip = usize::from(!stations.is_empty());
            stations.extend(run.into_iter().skip(skip));
            station += p.length;
        }
        if gap > 0.01 {
            c.warn(format!("alignment {name}: elements up to {gap:.3} m apart"));
        }
        let mut props = vec![("has_profile", (!vertical.is_empty()).into())];
        if let Some(l) = a.num("length") {
            props.push(("stated_length", (l * self.unit).into()));
        }
        let data = AlignmentData { name: name.into(), horizontal, vertical, stations };
        c.add(InteropFeatureType::Alignment, name, InteropGeometry::Alignment(data), &props);
    }

    /// Grades between the points of vertical intersection, with their curves.
    fn profile(&self, p: &Node, name: &str, c: &mut Collector) -> Vec<VerticalElement> {
        enum Curve {
            None,
            /// Lengths before and after the point.
            Parabola(f64, f64),
            Circle(f64),
        }
        let mut pvi = Vec::new();
        for n in &p.children {
            let v = numbers(&n.text);
            if v.len() < 2 {
                continue;
            }
            let len = |k: &str| n.num(k).map(|l| l * self.unit);
            let curve = match n.name.as_str() {
                "PVI" => Some(Curve::None),
                "ParaCurve" => len("length").map(|l| Curve::Parabola(l / 2.0, l / 2.0)),
                "UnsymParaCurve" => len("lengthIn").zip(len("lengthOut")).map(|(a, b)| Curve::Parabola(a, b)),
                "CircCurve" => len("radius").map(|r| Curve::Circle(r.abs())),
                _ => continue,
            };
            let Some(curve) = curve else {
                c.warn(format!("alignment {name}: {} without its size", n.name));
                return vec![];
            };
            pvi.push((v[0] * self.unit, v[1] * self.unit, curve));
        }
        if pvi.len() < 2 || pvi.windows(2).any(|w| w[1].0 <= w[0].0) {
            c.warn(format!("alignment {name}: profile points missing or out of order"));
            return vec![];
        }
        let grades: Vec<f64> = pvi.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
        let mut out = Vec::new();
        let element = |kind: &str, start: f64, length: f64, z: f64, g1: f64, g2: Option<f64>| VerticalElement {
            element_type: kind.into(),
            start_station: start,
            length,
            start_elevation: z,
            start_grade: g1,
            end_grade: g2,
            k_value: g2.filter(|g| *g != g1).map(|g| length / (g - g1).abs()),
        };
        // end of the last element
        let mut at = pvi[0].0;
        for (i, &g1) in grades.iter().enumerate() {
            let (s0, z0) = (pvi[i].0, pvi[i].1);
            let (s, z, curve) = &pvi[i + 1];
            let g2 = grades.get(i + 1).copied();
            let (before, after) = match (curve, g2) {
                (Curve::Parabola(a, b), Some(_)) => (*a, *b),
                (Curve::Circle(r), Some(g2)) => {
                    let (t1, t2) = (g1.atan(), g2.atan());
                    let t = r * ((t2 - t1).abs() / 2.0).tan();
                    (t * t1.cos(), t * t2.cos())
                }
                _ => (0.0, 0.0),
            };
            let begin = s - before;
            if begin < at - 1e-3 {
                c.warn(format!("alignment {name}: vertical curves overlap"));
                return vec![];
            }
            if begin > at + 1e-9 {
                out.push(element("Tangent", at, begin - at, z0 + g1 * (at - s0), g1, None));
            }
            at = s + after;
            let Some(g2) = g2.filter(|_| before > 0.0) else { continue };
            if matches!(curve, Curve::Circle(_)) {
                out.push(element("CircularCurve", begin, before + after, z - g1 * before, g1, Some(g2)));
            } else {
                // two parabolas meeting under the point with a common grade
                let mid = g1 + (g2 - g1) * after / (before + after);
                let z1 = z - g1 * before;
                if before == after {
                    out.push(element("ParabolicCurve", begin, before + after, z1, g1, Some(g2)));
                } else {
                    out.push(element("ParabolicCurve", begin, before, z1, g1, Some(mid)));
                    out.push(element("ParabolicCurve", *s, after, z1 + (g1 + mid) / 2.0 * before, mid, Some(g2)));
                }
            }
        }
        out
    }

    fn pipes(&self, n: &Node, c: &mut Collector) {
        let mut places = HashMap::new();
        for s in n.descendants("Struct") {
            let name = s.attr("name").unwrap_or_default();
            let Some(center) = self.plan(s, "Center") else {
                c.warn("structure without a position");
                continue;
            };
            places.insert(name, center);
            let z = |k: &str| s.num(k).map(|v| v * self.unit);
            let inverts: Vec<f64> = s.all("Invert").filter_map(|i| i.num("elev")).map(|v| v * self.unit).collect();
            let Some(rim) = z("elevRim") else {
                c.warn(format!("structure {name} without a rim elevation"));
                continue;
            };
            let data = StructureData {
                structure_id: name.into(),
                structure_type: s.attr("desc").unwrap_or_default().into(),
                location: Point3D::new(center[0], center[1], rim),
                rim_elevation: rim,
                invert_elevations: inverts,
                diameter: s.child("CircStruct").and_then(|k| k.num("diameter")).map_or(0.0, |d| d * self.diameter),
            };
            c.add(InteropFeatureType::Structure, name, InteropGeometry::Structure(data), &[]);
        }
        for p in n.descendants("Pipe") {
            let name = p.attr("name").unwrap_or_default();
            let end = |key: &str| {
                let at = p.attr(key)?;
                let structure = n.descendants("Struct").into_iter().find(|s| s.attr("name") == Some(at))?;
                let invert = structure.all("Invert").find(|i| i.attr("refPipe") == Some(name))?.num("elev")? * self.unit;
                let q = places.get(at)?;
                Some(Point3D::new(q[0], q[1], invert))
            };
            let (Some(a), Some(b)) = (end("refStart"), end("refEnd")) else {
                c.warn("pipe without structures or inverts at both ends");
                continue;
            };
            let Some(section) = p.child("CircPipe") else {
                c.warn("pipe that is not circular not read");
                continue;
            };
            let run = (a.x - b.x).hypot(a.y - b.y);
            let data = PipeData {
                pipe_id: name.into(),
                pipe_type: "Circular".into(),
                diameter: section.num("diameter").unwrap_or(0.0) * self.diameter,
                material: section.attr("material").or(p.attr("desc")).unwrap_or_default().into(),
                start_invert: a.z,
                end_invert: b.z,
                slope: if run > 0.0 { (a.z - b.z) / run } else { 0.0 },
                start_point: a,
                end_point: b,
            };
            c.add(InteropFeatureType::Pipe, name, InteropGeometry::Pipe(data), &[]);
        }
    }
}

fn polyline(kind: &'static str, points: &[[f64; 2]]) -> Option<Piece> {
    let mut s = 0.0;
    let mut run: Vec<(f64, [f64; 2], f64)> = Vec::new();
    for w in points.windows(2) {
        let (de, dn) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let h = de.atan2(dn).rem_euclid(TAU);
        if run.is_empty() {
            run.push((0.0, w[0], h));
        }
        s += de.hypot(dn);
        run.push((s, w[1], h));
    }
    (s > 0.0).then_some(Piece { kind, length: s, radius: None, run })
}

/// Elevation of a profile at a station; None outside it.
pub fn elevation(profile: &[VerticalElement], station: f64) -> Option<f64> {
    let e = profile.iter().find(|e| station >= e.start_station - 1e-6 && station <= e.start_station + e.length + 1e-6)?;
    let (x, g1) = (station - e.start_station, e.start_grade);
    let Some(g2) = e.end_grade else { return Some(e.start_elevation + g1 * x) };
    if e.element_type == "CircularCurve" {
        let (s1, s2) = (g1.atan().sin(), g2.atan().sin());
        let sign = (s2 - s1).signum();
        let r = e.length / (s2 - s1).abs();
        let dx = x + sign * r * s1;
        return Some(e.start_elevation + sign * (r * g1.atan().cos() - (r * r - dx * dx).max(0.0).sqrt()));
    }
    Some(e.start_elevation + g1 * x + (g2 - g1) / (2.0 * e.length) * x * x)
}
