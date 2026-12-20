//! IFC4: terrain, buildings as walls, roofs and floor slabs, and any other model as proxies.

use super::solid::{axes, ring_area, Face, Kind, Solid};
use super::{is_terrain, Building, Notes, Opening, Scene};
use crate::error::{InteropError, InteropResult};
use crate::import::{cross, dot, sub};
use crate::terrain_export::{real, step};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

/// Faces smaller than this are left out, m².
const SMALL: f64 = 0.05;

struct Step {
    text: String,
    last: usize,
    /// Makes GlobalIds the same each time the same model is written.
    seed: String,
}

impl Step {
    fn add(&mut self, entity: impl AsRef<str>) -> usize {
        self.last += 1;
        let _ = writeln!(self.text, "#{}={};", self.last, entity.as_ref());
        self.last
    }

    fn guid(&self, what: &str) -> String {
        const A: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
        // FNV-1a, 128 bits
        let v = format!("{}/{what}", self.seed).bytes().fold(0x6c62272e07bb014262b821756295c58d_u128, |h, b| (h ^ b as u128).wrapping_mul(0x0000000001000000000000000000013b));
        (0..22).rev().map(|i| A[((v >> (6 * i)) & 63) as usize] as char).collect()
    }

    fn point(&mut self, p: [f64; 3]) -> usize {
        self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(p[0]), real(p[1]), real(p[2])))
    }

    fn direction(&mut self, d: [f64; 3]) -> usize {
        // 0.0 +: no negative zero
        self.add(format!("IFCDIRECTION(({:.9},{:.9},{:.9}))", 0.0 + d[0], 0.0 + d[1], 0.0 + d[2]))
    }

    fn polyline(&mut self, ring: &[[f64; 2]]) -> usize {
        let ids: Vec<usize> = ring.iter().map(|p| self.add(format!("IFCCARTESIANPOINT(({},{}))", real(p[0]), real(p[1])))).collect();
        self.add(format!("IFCPOLYLINE(({},#{}))", list(&ids), ids[0]))
    }

    /// Rings in the plane of `place`, pushed along `direction` (in that frame).
    fn extrusion(&mut self, rings: &[Vec<[f64; 2]>], place: usize, direction: [f64; 3], depth: f64) -> usize {
        let curves: Vec<usize> = rings
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut r = r.clone();
                if (ring_area(&r) > 0.0) != (i == 0) {
                    r.reverse();
                }
                self.polyline(&r)
            })
            .collect();
        let profile = match &curves[..] {
            [outer] => self.add(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{outer})")),
            [outer, holes @ ..] => self.add(format!("IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#{outer},({}))", list(holes))),
            [] => unreachable!("a polygon has an outer ring"),
        };
        let d = self.direction(direction);
        self.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{place},#{d},{})", real(depth)))
    }

    fn mesh(&mut self, points: &[[f64; 3]], faces: &[[u32; 3]], shift: [f64; 3]) -> usize {
        let mut p = String::new();
        for (i, v) in points.iter().enumerate() {
            let _ = write!(p, "{}({},{},{})", if i > 0 { "," } else { "" }, real(v[0] + shift[0]), real(v[1] + shift[1]), real(v[2] + shift[2]));
        }
        let points = self.add(format!("IFCCARTESIANPOINTLIST3D(({p}))"));
        let mut f = String::new();
        for (i, t) in faces.iter().enumerate() {
            let _ = write!(f, "{}({},{},{})", if i > 0 { "," } else { "" }, t[0] + 1, t[1] + 1, t[2] + 1);
        }
        self.add(format!("IFCTRIANGULATEDFACESET(#{points},$,.F.,({f}),$)"))
    }

    fn shape(&mut self, items: &[usize], kind: &str, style: usize) -> usize {
        for i in items {
            self.add(format!("IFCSTYLEDITEM(#{i},(#{style}),$)"));
        }
        let r = self.add(format!("IFCSHAPEREPRESENTATION(#{CONTEXT},'Body','{kind}',({}))", list(items)));
        self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{r}))"))
    }

    fn style(&mut self, name: &str, c: [f64; 3]) -> usize {
        let c = self.add(format!("IFCCOLOURRGB($,{},{},{})", real(c[0]), real(c[1]), real(c[2])));
        let s = self.add(format!("IFCSURFACESTYLESHADING(#{c},0.)"));
        self.add(format!("IFCSURFACESTYLE('{name}',.BOTH.,(#{s}))"))
    }

    /// A property set on some objects; values are written IFC values.
    fn properties(&mut self, key: &str, set: &str, values: &[(String, String)], on: &[usize]) {
        let p: Vec<usize> = values.iter().map(|(k, v)| self.add(format!("IFCPROPERTYSINGLEVALUE('{}',$,{v},$)", step(k)))).collect();
        let g = self.guid(&format!("{key}/{set}"));
        let s = self.add(format!("IFCPROPERTYSET('{g}',$,'{set}',$,({}))", list(&p)));
        self.define(&format!("{key}/{set}"), s, on);
    }

    fn quantities(&mut self, key: &str, set: &str, values: &[(&str, char, f64)], on: usize) {
        let q: Vec<usize> = values
            .iter()
            .map(|(k, unit, v)| {
                let (class, unit) = match unit {
                    'a' => ("AREA", "#4"),
                    'v' => ("VOLUME", "#5"),
                    _ => ("LENGTH", "#3"),
                };
                self.add(format!("IFCQUANTITY{class}('{k}',$,{unit},{},$)", real(*v)))
            })
            .collect();
        let g = self.guid(&format!("{key}/{set}"));
        let s = self.add(format!("IFCELEMENTQUANTITY('{g}',$,'{set}',$,$,({}))", list(&q)));
        self.define(&format!("{key}/{set}"), s, &[on]);
    }

    fn define(&mut self, key: &str, set: usize, on: &[usize]) {
        let g = self.guid(&format!("{key}/rel"));
        self.add(format!("IFCRELDEFINESBYPROPERTIES('{g}',$,$,$,({}),#{set})", list(on)));
    }

    fn aggregate(&mut self, key: &str, whole: usize, parts: &[usize]) {
        let g = self.guid(&format!("{key}/parts"));
        self.add(format!("IFCRELAGGREGATES('{g}',$,$,$,#{whole},({}))", list(parts)));
    }

    fn contain(&mut self, key: &str, place: usize, what: &[usize]) {
        let g = self.guid(&format!("{key}/contents"));
        self.add(format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('{g}',$,$,$,({}),#{place})", list(what)));
    }

    /// A placement with no offset of its own.
    fn inside(&mut self, parent: usize) -> usize {
        self.add(format!("IFCLOCALPLACEMENT(#{parent},#{WORLD})"))
    }
}

fn list(ids: &[usize]) -> String {
    ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")
}

// numbers of the entities that `ifc` writes first
const CONTEXT: usize = 7;
const WORLD: usize = 8;
const SITE_PLACEMENT: usize = 11;

#[derive(Default)]
struct Counts {
    small: usize,
    open: usize,
    /// Buildings without a floor: facades seen from the street.
    fronts: usize,
    windows: usize,
    doors: usize,
    /// Openings that fit no wall; walls with a source, and those measured.
    lost: usize,
    sourced: usize,
    measured: usize,
}

struct Styles {
    roof: usize,
    /// Roofs with a colour of their own.
    roofs: HashMap<[u8; 3], usize>,
    walls: HashMap<[u8; 3], usize>,
    wall: usize,
    other: usize,
    glass: usize,
    door: usize,
}

pub(super) fn ifc(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    if s.buildings.is_empty() && s.columns.is_empty() && s.surfaces.iter().all(|t| t.faces.is_empty()) {
        return Err(InteropError::InvalidGeometry("surface has no triangles".into()));
    }
    let name = step(&s.name);
    let mut o = Step { text: String::new(), last: 0, seed: s.name.clone() };
    let g = o.guid("project");
    o.add(format!("IFCPROJECT('{g}',$,'{name}',$,$,$,$,(#{CONTEXT}),#2)"));
    o.add("IFCUNITASSIGNMENT((#3,#4,#5,#6))");
    o.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
    o.add("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)");
    o.add("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)");
    o.add("IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)");
    o.add(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#{WORLD},$)"));
    o.add("IFCAXIS2PLACEMENT3D(#9,$,$)");
    o.point([0.0; 3]);
    let g = o.guid("site");
    let site = o.add(format!("IFCSITE('{g}',$,'Site',$,$,#{SITE_PLACEMENT},$,$,.ELEMENT.,$,$,$,$,$)"));
    o.add(format!("IFCLOCALPLACEMENT($,#{WORLD})"));
    o.aggregate("project", 1, &[site]);
    // a map conversion needs a projected CRS; without one the origin goes into the coordinates
    let shift = if let Some(e) = s.epsg {
        let crs = o.add(format!("IFCPROJECTEDCRS('EPSG:{e}',$,$,$,$,$,#3)"));
        o.add(format!("IFCMAPCONVERSION(#{CONTEXT},#{crs},{},{},{},1.,0.,1.)", real(s.origin[0]), real(s.origin[1]), real(s.origin[2])));
        [0.0; 3]
    } else {
        s.origin
    };

    let mut styles = Styles { roofs: HashMap::new(), walls: HashMap::new(), roof: o.style("Roof", [0.66, 0.40, 0.32]), wall: o.style("Wall", [0.90, 0.87, 0.80]), other: o.style("Terrain and other", [0.62, 0.66, 0.55]), glass: o.style("Window", [0.45, 0.60, 0.72]), door: o.style("Door", [0.45, 0.33, 0.24]) };
    let (mut on_site, mut proxies) = (Vec::new(), 0);
    for (i, t) in s.surfaces.iter().enumerate().filter(|(_, t)| !t.faces.is_empty()) {
        let item = o.mesh(&t.points, &t.faces, shift);
        let shape = o.shape(&[item], "Tessellation", styles.other);
        let g = o.guid(&format!("surface {i}"));
        let place = o.inside(SITE_PLACEMENT);
        let name = step(if t.name.is_empty() { &t.layer } else { &t.name });
        on_site.push(if is_terrain(&t.layer) {
            o.add(format!("IFCGEOGRAPHICELEMENT('{g}',$,'{name}',$,$,#{place},#{shape},$,.TERRAIN.)"))
        } else {
            proxies += 1;
            o.add(format!("IFCBUILDINGELEMENTPROXY('{g}',$,'{name}',$,'{}',#{place},#{shape},$,.USERDEFINED.)", step(&t.layer)))
        });
    }
    for (i, c) in s.columns.iter().enumerate() {
        let key = format!("column {i} {}", c.name);
        let at = o.point(std::array::from_fn(|k| c.foot[k] + shift[k]));
        let axis = o.add(format!("IFCAXIS2PLACEMENT3D(#{at},$,$)"));
        let place = o.add(format!("IFCLOCALPLACEMENT(#{SITE_PLACEMENT},#{axis})"));
        let profile = o.add(format!("IFCCIRCLEPROFILEDEF(.AREA.,$,$,{})", real(c.diameter / 2.0)));
        let up = o.direction([0.0, 0.0, 1.0]);
        let item = o.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{WORLD},#{up},{})", real(c.height)));
        let shape = o.shape(&[item], "SweptSolid", styles.other);
        let g = o.guid(&key);
        let e = o.add(format!("IFCCOLUMN('{g}',$,'{}',$,'{}',#{place},#{shape},$,.USERDEFINED.)", step(&c.name), step(&c.layer)));
        o.quantities(&key, "Qto_ColumnBaseQuantities", &[("Length", 'l', c.height)], e);
        on_site.push(e);
    }
    if proxies > 0 {
        notes.push(format!("{proxies} objects are IfcBuildingElementProxy with their type as ObjectType: meshes, not editable elements"));
    }
    if !on_site.is_empty() {
        o.contain("site", site, &on_site);
    }

    let mut counts = Counts::default();
    let buildings: Vec<usize> = s.buildings.iter().enumerate().map(|(i, b)| building(&mut o, i, b, shift, &mut styles, s.thickness, &mut counts)).collect();
    if !buildings.is_empty() {
        o.aggregate("site", site, &buildings);
        notes.push(format!("the thickness of walls, roofs and floors is assumed ({} m, inwards): the scan sees outer faces only", s.thickness));
        if counts.windows + counts.doors > 0 {
            notes.push(format!("{} windows and {} doors where the scan shows openings; their panes are assumed 5 cm thick. No storeys or rooms", counts.windows, counts.doors));
        } else {
            notes.push("no storeys, rooms, doors or windows: the scan does not show them".into());
        }
        if counts.sourced > 0 {
            notes.push(format!("{} of {} walls of the closed buildings were measured; the rest, the heights and the roofs come from the city model (see MPB_Source)", counts.measured, counts.sourced));
            let level = s.buildings.iter().filter(|b| b.attributes.iter().any(|(k, v)| k == "roof_shape_share" && v.as_f64() == Some(0.0))).count();
            if level > 0 {
                notes.push(format!("{level} closed buildings have level roofs because no roof shape is known"));
            }
        }
        if counts.lost > 0 {
            notes.push(format!("{} openings left out: they cross the edge of a wall", counts.lost));
        }
        if counts.fronts > 0 {
            notes.push(format!("{} are street fronts, one IfcBuilding each: no back, roof or floor, as the scan was taken from the street", counts.fronts));
        }
    }
    if counts.small > 0 {
        notes.push(format!("{} faces under {SMALL} m² left out", counts.small));
    }
    if counts.open > 0 {
        notes.push(format!("{} buildings are not closed; their volume is not given", counts.open));
    }
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S");
    Ok(format!("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]'),'2;1');\nFILE_NAME('{name}.ifc','{now}',(''),(''),'Master Plan Builder','Master Plan Builder','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n", o.text).into_bytes())
}

fn building(o: &mut Step, index: usize, b: &Building, shift: [f64; 3], styles: &mut Styles, thickness: f64, counts: &mut Counts) -> usize {
    let s = Solid::new(&b.points, &b.faces);
    let key = format!("building {index} {}", b.name);
    let n = s.points.len().max(1) as f64;
    let mid = s.points.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
    let base = [mid[0].round(), mid[1].round(), b.base];
    let at = o.point(std::array::from_fn(|k| base[k] + shift[k]));
    let axis = o.add(format!("IFCAXIS2PLACEMENT3D(#{at},$,$)"));
    let place = o.add(format!("IFCLOCALPLACEMENT(#{SITE_PLACEMENT},#{axis})"));
    let g = o.guid(&key);
    let id = o.add(format!("IFCBUILDING('{g}',$,'{}',$,$,#{place},$,$,.ELEMENT.,$,$,$)", step(&b.name)));
    let ground = o.inside(place);
    let g = o.guid(&format!("{key}/ground"));
    let storey = o.add(format!("IFCBUILDINGSTOREY('{g}',$,'Ground level',$,$,#{ground},$,$,.ELEMENT.,0.)"));
    o.aggregate(&key, id, &[storey]);

    // without what is all hole: parts that stand over one another
    let mut plan = s.footprint();
    plan.retain(|p| p.iter().map(|r| ring_area(r)).sum::<f64>() > SMALL);
    // only a front: the scan was taken from the street, and its holes are openings
    let front = plan.is_empty();
    let before = counts.windows + counts.doors;
    let colours = Colours::new(b);
    let (mut walls, mut roofs, mut fillings) = (Vec::new(), Vec::new(), Vec::new());
    for f in s.faces.iter().filter(|f| f.kind != Kind::Floor) {
        if f.area < SMALL || f.polygons.is_empty() {
            counts.small += 1;
            continue;
        }
        let (items, holes) = plates(o, f, &s.points, base, thickness, front, &b.openings);
        if f.kind == Kind::Roof {
            let n = roofs.len() + 1;
            let part = format!("{key}/roof {n}");
            let style = match colours.of(f, &s.points) {
                Some(c) => *styles.roofs.entry(c).or_insert_with(|| o.style(&format!("Roof {:02x}{:02x}{:02x}", c[0], c[1], c[2]), c.map(|v| v as f64 / 255.0))),
                None => styles.roof,
            };
            let (shape, local, g) = (o.shape(&items, "SweptSolid", style), o.inside(ground), o.guid(&part));
            let e = o.add(format!("IFCSLAB('{g}',$,'Roof {n}',$,$,#{local},#{shape},$,.ROOF.)"));
            o.quantities(&part, "Qto_SlabBaseQuantities", &[("Width", 'l', thickness), ("GrossArea", 'a', f.area)], e);
            let pitch = f.normal[2].clamp(-1.0, 1.0).acos();
            o.properties(&part, "Pset_SlabCommon", &[("IsExternal".into(), "IFCBOOLEAN(.T.)".into()), ("PitchAngle".into(), format!("IFCPLANEANGLEMEASURE({})", real(pitch)))], &[e]);
            roofs.push(e);
        } else {
            let n = walls.len() + 1;
            let part = format!("{key}/wall {n}");
            let style = match colours.of(f, &s.points) {
                Some(c) => *styles.walls.entry(c).or_insert_with(|| o.style(&format!("Wall {:02x}{:02x}{:02x}", c[0], c[1], c[2]), c.map(|v| v as f64 / 255.0))),
                None => styles.wall,
            };
            let (shape, local, g) = (o.shape(&items, "SweptSolid", style), o.inside(ground), o.guid(&part));
            let e = o.add(format!("IFCWALL('{g}',$,'Wall {n}',$,$,#{local},#{shape},$,.NOTDEFINED.)"));
            let cut = holes.iter().map(|h| h.size[0] * h.size[1]).sum::<f64>();
            // a street front's mesh has its openings left out, a closed building's wall has not
            let gross = if front { f.area + cut } else { f.area };
            o.quantities(&part, "Qto_WallBaseQuantities", &[("Width", 'l', thickness), ("GrossSideArea", 'a', gross), ("NetSideArea", 'a', gross - cut)], e);
            walls.push(e);
            if b.attributes.iter().any(|(k, _)| k == "outline_source") {
                let (share, offset, rmse) = seen(b, f, &s.points);
                let number = |v: f64| format!("IFCREAL({})", real(v));
                let source = if share > 0.5 { "street scan" } else { "city model" };
                let mut p = vec![("Source".to_string(), format!("IFCLABEL('{source}')")), ("ScannedShareOfLength".into(), number(share.min(1.0)))];
                if share > 0.5 {
                    counts.measured += 1;
                    p.push(("MovedFromCityModel_m".into(), number(offset)));
                    p.push(("PlaneRmse_m".into(), number(rmse)));
                }
                counts.sourced += 1;
                o.properties(&part, "MPB_Source", &p, &[e]);
            }
            for (k, h) in holes.iter().enumerate() {
                let part = format!("{part}/opening {}", k + 1);
                let (shape, local, g) = (o.shape(&[h.void], "SweptSolid", styles.other), o.inside(ground), o.guid(&part));
                let void = o.add(format!("IFCOPENINGELEMENT('{g}',$,'Opening {}',$,$,#{local},#{shape},$,.OPENING.)", k + 1));
                let g = o.guid(&format!("{part}/voids"));
                o.add(format!("IFCRELVOIDSELEMENT('{g}',$,$,$,#{e},#{void})"));
                let (name, class, style, n) = if h.door { ("Door", "DOOR", styles.door, &mut counts.doors) } else { ("Window", "WINDOW", styles.glass, &mut counts.windows) };
                *n += 1;
                let name = format!("{name} {n}");
                let (shape, local, g) = (o.shape(&[h.pane], "SweptSolid", style), o.inside(ground), o.guid(&format!("{part}/filling")));
                let fill = o.add(format!("IFC{class}('{g}',$,'{name}',$,$,#{local},#{shape},$,{},{},.{class}.,$,$)", real(h.size[1]), real(h.size[0])));
                let g = o.guid(&format!("{part}/fills"));
                o.add(format!("IFCRELFILLSELEMENT('{g}',$,$,$,#{void},#{fill})"));
                fillings.push(fill);
            }
        }
    }
    if !walls.is_empty() {
        o.properties(&key, "Pset_WallCommon", &[("IsExternal".into(), "IFCBOOLEAN(.T.)".into())], &walls);
    }
    counts.lost += b.openings.len().saturating_sub(counts.windows + counts.doors - before);
    let mut contents = walls;
    contents.extend(fillings);
    if !roofs.is_empty() {
        let part = format!("{key}/roof");
        let (g, local) = (o.guid(&part), o.inside(ground));
        let roof = o.add(format!("IFCROOF('{g}',$,'Roof',$,$,#{local},$,$,.NOTDEFINED.)"));
        o.aggregate(&part, roof, &roofs);
        contents.push(roof);
    }
    // the scanned floor follows the terrain; the slab is level at the ground around the building
    let footprint: f64 = plan.iter().flatten().map(|r| ring_area(r)).sum();
    if !plan.is_empty() {
        let part = format!("{key}/floor");
        let items: Vec<usize> = plan
            .iter()
            .map(|p| {
                let mut rings: Vec<Vec<[f64; 2]>> = p.iter().map(|r| r.iter().map(|q| [q[0] - base[0], q[1] - base[1]]).collect()).collect();
                if !simple(&rings) {
                    rings.iter_mut().for_each(|r| *r = straight(r));
                    rings.retain(|r| r.len() > 2);
                }
                o.extrusion(&rings, WORLD, [0.0, 0.0, -1.0], thickness)
            })
            .collect();
        let (shape, local, g) = (o.shape(&items, "SweptSolid", styles.other), o.inside(ground), o.guid(&part));
        let e = o.add(format!("IFCSLAB('{g}',$,'Floor',$,$,#{local},#{shape},$,.BASESLAB.)"));
        o.quantities(&part, "Qto_SlabBaseQuantities", &[("Width", 'l', thickness), ("GrossArea", 'a', footprint)], e);
        contents.push(e);
    }
    if !contents.is_empty() {
        o.contain(&key, storey, &contents);
    }
    let top = s.points.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    let mut q = vec![("Height", 'l', top - b.base), ("FootprintArea", 'a', footprint)];
    if plan.is_empty() {
        counts.fronts += 1;
        q.truncate(1);
    } else if s.closed {
        q.push(("GrossVolume", 'v', s.volume));
    } else {
        counts.open += 1;
    }
    o.quantities(&key, "Qto_BuildingBaseQuantities", &q, id);
    let mut p: Vec<(String, String)> = b
        .attributes
        .iter()
        .filter_map(|(k, v)| {
            let v = match v {
                serde_json::Value::String(t) => format!("IFCTEXT('{}')", step(t)),
                serde_json::Value::Number(n) => n.as_i64().map(|i| format!("IFCINTEGER({i})")).or_else(|| n.as_f64().map(|f| format!("IFCREAL({})", real(f))))?,
                _ => return None,
            };
            Some((k.clone(), v))
        })
        .collect();
    p.push(("assumed_thickness_m".into(), format!("IFCREAL({})", real(thickness))));
    o.properties(&key, "MPB_ScanModel", &p, &[id]);
    id
}

/// The colours of a building's triangles by their corners: `Solid` renumbers both.
struct Colours(HashMap<[[i64; 3]; 3], [u8; 3]>);

impl Colours {
    fn key(t: [[f64; 3]; 3]) -> [[i64; 3]; 3] {
        let mut k = t.map(|p| p.map(|v| (v * 1000.0).round() as i64));
        k.sort_unstable();
        k
    }

    fn new(b: &Building) -> Colours {
        Colours(b.faces.iter().zip(&b.colours).map(|(f, c)| (Colours::key(f.map(|i| b.points[i as usize])), *c)).collect())
    }

    /// The colour over most of a face.
    fn of(&self, f: &Face, points: &[[f64; 3]]) -> Option<[u8; 3]> {
        let mut area: BTreeMap<[u8; 3], f64> = BTreeMap::new();
        for t in &f.triangles {
            let t = t.map(|i| points[i as usize]);
            if let Some(c) = self.0.get(&Colours::key(t)) {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                *area.entry(*c).or_default() += dot(n, n).sqrt();
            }
        }
        area.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
    }
}

/// An opening in a wall: the solid it takes away, the window or door in it.
struct Hole {
    void: usize,
    pane: usize,
    door: bool,
    size: [f64; 2],
}

/// A wall's outline without the rectangles cut into its foot, and those: doors. The outline is in
/// the wall's plane, the second axis pointing down.
fn notches(ring: &[[f64; 2]]) -> (Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>) {
    let mut r: Vec<[f64; 2]> = Vec::with_capacity(ring.len());
    // corners only
    for k in 0..ring.len() {
        let (a, b, c) = (ring[(k + ring.len() - 1) % ring.len()], ring[k], ring[(k + 1) % ring.len()]);
        let (u, w) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
        // tiles store a few millimetres
        if (u[0] * w[1] - u[1] * w[0]).abs() > 0.004 * w[0].hypot(w[1]) {
            r.push(b);
        }
    }
    let mut cut = Vec::new();
    let mut k = 0;
    while r.len() > 6 && k < r.len() {
        let n = r.len();
        let q: [[f64; 2]; 4] = std::array::from_fn(|i| r[(k + i) % n]);
        let upright = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 0.03 && (a[1] - b[1]).abs() > 1.0;
        // up one side, across, down the other, both feet where the wall ends; the wall itself is
        // such a shape too, but runs the other way round
        let cut_in = ring_area(&q) * ring_area(&r) < 0.0;
        let foot = r.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) - 1.0;
        if cut_in && upright(q[0], q[1]) && upright(q[2], q[3]) && (q[1][1] - q[2][1]).abs() < 0.03 && q[1][1] < q[0][1] && q[0][1] > foot && q[3][1] > foot {
            cut.push(q.to_vec());
            let gone = [(k + 1) % n, (k + 2) % n];
            let mut i = 0;
            r.retain(|_| {
                i += 1;
                !gone.contains(&(i - 1))
            });
            k = 0;
        } else {
            k += 1;
        }
    }
    (r, cut)
}

fn within(r: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut odd = false;
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            odd = !odd;
        }
    }
    odd
}

/// How much of a wall the scan measured: its share of the length, and the mean move and spread.
fn seen(b: &Building, f: &Face, points: &[[f64; 3]]) -> (f64, f64, f64) {
    let l = f.normal[0].hypot(f.normal[1]);
    let n = [f.normal[0] / l, f.normal[1] / l];
    let d = [-n[1], n[0]];
    let along = |p: [f64; 2]| (p[0] - f.center[0]) * d[0] + (p[1] - f.center[1]) * d[1];
    let range = f.triangles.iter().flatten().map(|&i| along([points[i as usize][0], points[i as usize][1]])).fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
    let (mut sum, mut offset, mut rmse) = (0.0, 0.0, 0.0);
    for s in &b.seen {
        if [s.a, s.b].iter().any(|p| ((p[0] - f.center[0]) * n[0] + (p[1] - f.center[1]) * n[1]).abs() > 0.06) {
            continue;
        }
        let (u, v) = (along(s.a), along(s.b));
        let common = (u.max(v).min(range.1) - u.min(v).max(range.0)).max(0.0);
        sum += common;
        offset += common * s.offset;
        rmse += common * s.rmse;
    }
    if sum > 0.0 {
        (sum / (range.1 - range.0).max(1e-9), offset / sum, rmse / sum)
    } else {
        (0.0, 0.0, 0.0)
    }
}

/// Distance of a point from a stretch.
fn away(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((d[0] * q[0] + d[1] * q[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
    (q[0] - t * d[0]).hypot(q[1] - t * d[1])
}

/// The smallest height of a triangle.
fn height(t: &[[f64; 2]]) -> f64 {
    let longest = (0..3).map(|i| (t[i][0] - t[(i + 1) % 3][0]).hypot(t[i][1] - t[(i + 1) % 3][1])).fold(1e-9, f64::max);
    2.0 * ring_area(t).abs() / longest
}

/// Whether no two edges of a polygon's rings cross or touch, other than neighbours at their corner.
fn simple(rings: &[Vec<[f64; 2]>]) -> bool {
    // half the last digit written
    const TOUCH: f64 = 2e-4;
    let e: Vec<([f64; 2], [f64; 2], usize, usize, usize)> = rings.iter().enumerate().flat_map(|(n, r)| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()], n, i, r.len()))).collect();
    for i in 0..e.len() {
        for j in i + 1..e.len() {
            let ((a, b, n, k, l), (c, d, m, q, _)) = (e[i], e[j]);
            if (0..2).any(|k| a[k].min(b[k]) > c[k].max(d[k]) + TOUCH || c[k].min(d[k]) > a[k].max(b[k]) + TOUCH) {
                continue;
            }
            if n == m && q == k + 1 {
                // back over itself
                if l > 3 && (away(a, b, d) < TOUCH || away(c, d, a) < TOUCH) {
                    return false;
                }
            } else if n == m && k == 0 && q == l - 1 {
                if l > 3 && (away(a, b, c) < TOUCH || away(c, d, b) < TOUCH) {
                    return false;
                }
            } else {
                let side = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
                let cross = side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0;
                if cross || [away(a, b, c), away(a, b, d), away(c, d, a), away(c, d, b)].iter().any(|v| *v < TOUCH) {
                    return false;
                }
            }
        }
    }
    true
}

/// A ring without the corners that bend it by less than 4 mm: tiles store a few millimetres.
fn straight(r: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut r = r.to_vec();
    loop {
        let n = r.len();
        if n < 4 {
            return r;
        }
        let bend = |i: usize| away(r[(i + n - 1) % n], r[(i + 1) % n], r[i]);
        let Some(i) = (0..n).min_by(|a, b| bend(*a).total_cmp(&bend(*b))).filter(|i| bend(*i) < 0.004) else { return r };
        r.remove(i);
    }
}

/// A face as plates behind it: walls pushed inwards, roofs straight down; and a wall's openings.
fn plates(o: &mut Step, f: &Face, points: &[[f64; 3]], base: [f64; 3], thickness: f64, front: bool, openings: &[Opening]) -> (Vec<usize>, Vec<Hole>) {
    const PANE: f64 = 0.05;
    let wall = f.kind == Kind::Wall;
    let n = if wall {
        let l = f.normal[0].hypot(f.normal[1]);
        [f.normal[0] / l, f.normal[1] / l, 0.0]
    } else {
        f.normal
    };
    let z = n.map(|v| -v);
    let (x, y) = axes(z);
    let origin = o.point(sub(f.center, base));
    let (dz, dx) = (o.direction(z), o.direction(x));
    let place = o.add(format!("IFCAXIS2PLACEMENT3D(#{origin},#{dz},#{dx})"));
    let (along, depth) = if wall { ([0.0, 0.0, 1.0], thickness) } else { ([-x[2], -y[2], -z[2]], thickness / n[2]) };
    let flat = |&i: &u32| {
        let d = sub(points[i as usize], f.center);
        [dot(d, x), dot(d, y)]
    };
    let mut holes = Vec::new();
    let mut shapes: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();
    for p in &f.polygons {
        let mut rings: Vec<Vec<[f64; 2]>> = p.iter().map(|r| r.iter().map(flat).collect()).collect();
        if wall && (front || !openings.is_empty()) {
            let mut cut: Vec<(Vec<[f64; 2]>, bool)> = if front { rings.drain(1..).map(|r| (r, false)).collect() } else { vec![] };
            // a wall's second axis points up
            let turn = |r: &[[f64; 2]]| r.iter().map(|p| [p[0], -p[1]]).collect::<Vec<_>>();
            if front {
                let (outer, doors) = notches(&turn(&rings[0]));
                rings[0] = turn(&outer);
                cut.extend(doors.iter().map(|d| (turn(d), true)));
            }
            for w in openings {
                let corner = |p: [f64; 2], h: f64| sub([p[0], p[1], h], f.center);
                let c = [corner(w.a, w.bottom), corner(w.b, w.bottom), corner(w.b, w.top), corner(w.a, w.top)];
                if c.iter().any(|d| dot(*d, z).abs() > 0.06) {
                    continue;
                }
                let q = c.map(|d| [dot(d, x), dot(d, y)]);
                if q.iter().all(|q| within(&rings[0], *q)) {
                    cut.push((q.to_vec(), w.door));
                }
            }
            for (r, door) in cut {
                let range = |k: usize| r.iter().map(|p| p[k]).fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
                let (u, v) = (range(0), range(1));
                let at = o.point(std::array::from_fn(|k| f.center[k] - base[k] + z[k] * (thickness - PANE) / 2.0));
                let inner = o.add(format!("IFCAXIS2PLACEMENT3D(#{at},#{dz},#{dx})"));
                let r = [if door && front { r } else { vec![[u.0, v.0], [u.1, v.0], [u.1, v.1], [u.0, v.1]] }];
                holes.push(Hole { void: o.extrusion(&r, place, along, depth), pane: o.extrusion(&r, inner, along, PANE), door, size: [u.1 - u.0, v.1 - v.0] });
            }
        }
        if !simple(&rings) {
            rings.iter_mut().for_each(|r| *r = straight(r));
            rings.retain(|r| r.len() > 2);
        }
        shapes.push(rings);
    }
    // an outline that crosses itself is no profile: its triangles are
    if !front && !shapes.iter().all(|r| !r.is_empty() && simple(r)) {
        shapes = f.triangles.iter().map(|t| vec![t.iter().map(flat).collect::<Vec<_>>()]).filter(|r| height(&r[0]) > 0.005).collect();
    }
    let solids = shapes.iter().filter(|r| !r.is_empty()).map(|r| o.extrusion(r, place, along, depth)).collect();
    (solids, holes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::Column;

    /// Wherever the outline starts, the doors are cut out and the wall stays.
    #[test]
    fn doors_are_notches_and_the_wall_is_not() {
        let wall = [[0.0, 0.0], [0.0, -6.0], [10.0, -6.0], [10.0, 0.0], [8.0, 0.0], [8.0, -2.2], [7.0, -2.2], [7.0, 0.0], [3.0, 0.0], [3.0, -2.5], [1.0, -2.5], [1.0, 0.0]];
        for k in 0..wall.len() {
            for back in [false, true] {
                let mut r = wall.to_vec();
                r.rotate_left(k);
                if back {
                    r.reverse();
                }
                let (outer, doors) = notches(&r);
                assert!((ring_area(&outer).abs() - 60.0).abs() < 1e-9 && doors.len() == 2, "{k} {back}: {outer:?} {doors:?}");
                assert!((doors.iter().map(|d| ring_area(d).abs()).sum::<f64>() - 7.2).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn profiles_do_not_cross_themselves() {
        let square = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        assert!(simple(&[square.clone(), vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0]]]));
        // a hole that touches the edge, a bow tie
        assert!(!simple(&[square.clone(), vec![[0.0, 1.0], [2.0, 1.0], [2.0, 2.0]]]));
        assert!(!simple(&[vec![[0.0, 0.0], [4.0, 4.0], [4.0, 0.0], [0.0, 4.0]]]));
        // a corner a millimetre behind the one before
        let mut back = square.clone();
        back.splice(1..1, [[2.0, 0.0], [1.999, 0.001]]);
        assert!(!simple(&[back.clone()]) || straight(&back).len() == 4);
        assert_eq!(straight(&back), square);
    }

    /// A closed box 10 × 8 × 6 m whose south wall was measured, with one window that fits and one that does not.
    #[test]
    fn a_closed_building_has_openings_and_sources() {
        let points: Vec<[f64; 3]> = [0.0, 6.0].iter().flat_map(|z| [[0.0, 0.0, *z], [10.0, 0.0, *z], [10.0, 8.0, *z], [0.0, 8.0, *z]]).collect();
        let mut faces = vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7]];
        for i in 0..4u32 {
            let j = (i + 1) % 4;
            faces.extend([[i, j, j + 4], [i, j + 4, i + 4]]);
        }
        let window = |x: f64| super::super::Opening { a: [x, 0.0], b: [x + 1.0, 0.0], bottom: 1.0, top: 2.5, door: false };
        let building = Building {
            name: "7".into(),
            points,
            faces,
            attributes: vec![("outline_source".into(), "city model".into())],
            openings: vec![window(2.0), window(9.5)],
            seen: vec![super::super::Seen { a: [0.0, 0.0], b: [10.0, 0.0], offset: 0.1, rmse: 0.02 }],
            colours: vec![[255, 0, 51]; 12],
            ..Default::default()
        };
        let scene = Scene { name: "city".into(), buildings: vec![building], thickness: 0.3, ..Default::default() };
        let mut notes = Notes::new();
        let t = String::from_utf8(ifc(&scene, &mut notes).unwrap()).unwrap();
        for (what, n) in [("=IFCWALL(", 4), ("=IFCWINDOW(", 1), ("IFCSURFACESTYLE('Roof ff0033'", 1), ("IFCLABEL('street scan')", 1), ("IFCLABEL('city model')", 3), ("'GrossSideArea',$,#4,60.0000", 2), ("'NetSideArea',$,#4,58.5000", 1)] {
            assert_eq!(t.matches(what).count(), n, "{what}\n{t}");
        }
        assert!(format!("{notes:?}").contains("1 of 4 walls") && format!("{notes:?}").contains("1 openings left out"), "{notes:?}");
    }

    /// A front 10 × 6 m with a window and a door, as the street scan's tiles hold it.
    #[test]
    fn a_street_front_has_windows_and_doors() {
        let (us, zs) = ([0.0, 2.0, 3.0, 6.0, 7.5, 10.0], [0.0, 2.2, 3.0, 4.5, 6.0]);
        let points: Vec<[f64; 3]> = us.iter().flat_map(|u| zs.iter().map(move |z| [*u, 0.0, *z])).collect();
        let mut faces = vec![];
        for i in 0..us.len() - 1 {
            for j in 0..zs.len() - 1 {
                let door = i == 1 && j == 0;
                let window = i == 3 && j == 2;
                if !door && !window {
                    let k = |i: usize, j: usize| (i * zs.len() + j) as u32;
                    faces.extend([[k(i, j), k(i + 1, j), k(i + 1, j + 1)], [k(i, j), k(i + 1, j + 1), k(i, j + 1)]]);
                }
            }
        }
        let scene = Scene {
            name: "street".into(),
            buildings: vec![Building { name: "1".into(), points, faces, ..Default::default() }],
            columns: vec![Column { name: "Pole 1".into(), layer: "Pole".into(), foot: [5.0, -3.0, 0.0], height: 7.0, diameter: 0.16 }],
            thickness: 0.3,
            ..Default::default()
        };
        let mut notes = Notes::new();
        let t = String::from_utf8(ifc(&scene, &mut notes).unwrap()).unwrap();
        for (what, n) in [("=IFCWALL(", 1), ("=IFCOPENINGELEMENT(", 2), ("=IFCWINDOW(", 1), ("=IFCDOOR(", 1), ("=IFCRELVOIDSELEMENT(", 2), ("=IFCRELFILLSELEMENT(", 2), ("=IFCCOLUMN(", 1)] {
            assert_eq!(t.matches(what).count(), n, "{what}");
        }
        assert!(t.contains("$,1.5000,1.5000,.WINDOW.,$,$)") && t.contains("$,2.2000,1.0000,.DOOR.,$,$)"), "{t}");
        assert!(t.contains("'GrossSideArea',$,#4,60.0000") && t.contains("'NetSideArea',$,#4,55.5500"));
        assert!(notes.iter().any(|n| n.contains("1 windows and 1 doors")) && notes.iter().any(|n| n.contains("street fronts")));
    }
}
