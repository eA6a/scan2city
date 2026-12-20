//! City models: CityGML 2.0 and CityJSON 2.0, buildings at LoD2 with roof, wall and ground surfaces.

use super::solid::{Kind, Solid};
use super::{is_terrain, Building, Notes, Scene, Surface};
use crate::error::{InteropError, InteropResult};
use crate::terrain_export::{citygml_relief, xml, TerrainMesh};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fmt::Write;

/// A polygon may leave its plane by this much; beyond it the face stays triangles, metres.
const FLAT: f64 = 0.01;

fn surface_class(k: Kind) -> &'static str {
    match k {
        Kind::Roof => "RoofSurface",
        Kind::Wall => "WallSurface",
        Kind::Floor => "GroundSurface",
    }
}

/// Polygons (rings of point indices) with the index of the face that they belong to.
fn polygons(s: &Solid) -> Vec<(usize, Vec<Vec<u32>>)> {
    let mut out = Vec::new();
    for (i, f) in s.faces.iter().enumerate() {
        if f.flatness <= FLAT && !f.polygons.is_empty() {
            out.extend(f.polygons.iter().map(|p| (i, p.clone())));
        } else {
            out.extend(f.triangles.iter().map(|t| (i, vec![t.to_vec()])));
        }
    }
    out
}

fn id(i: usize, b: &Building) -> String {
    let clean: String = b.name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    format!("building_{i}_{clean}")
}

fn height(b: &Building) -> f64 {
    let top = b.points.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    (100.0 * (top - b.base)).round() / 100.0
}

fn open_note(open: usize, notes: &mut Notes) {
    if open > 0 {
        notes.push(format!("{open} buildings are not closed: written as surfaces, not as solids"));
    }
}

fn nothing() -> InteropError {
    InteropError::InvalidGeometry("surface has no triangles".into())
}

fn relief(s: &Scene, t: &Surface, i: usize) -> InteropResult<String> {
    let name = if t.name.is_empty() { &s.name } else { &t.name };
    let m = TerrainMesh { name: name.clone(), epsg: s.epsg, origin: s.origin, points: t.points.clone(), faces: t.faces.clone(), contours: vec![] };
    citygml_relief(&m, &if i == 0 { "terrain".into() } else { format!("terrain{i}") })
}

pub(super) fn citygml(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    let surfaces: Vec<_> = s.surfaces.iter().filter(|t| !t.faces.is_empty()).collect();
    if surfaces.is_empty() && s.buildings.is_empty() {
        return Err(nothing());
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in s.vertices() {
        let w = s.world(p);
        (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(w[k]), hi[k].max(w[k])));
    }
    // "EPSG:n" (not the URN) keeps easting-northing order whatever the CRS's official axis order
    let srs = s.epsg.map(|e| format!(" srsName=\"EPSG:{e}\"")).unwrap_or_default();
    const Q: &str = "http://www.opengis.net/citygml";
    const X: &str = "http://schemas.opengis.net/citygml";
    let mut o = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<core:CityModel xmlns:core=\"{Q}/2.0\" xmlns:gml=\"http://www.opengis.net/gml\" xmlns:dem=\"{Q}/relief/2.0\" xmlns:bldg=\"{Q}/building/2.0\" xmlns:gen=\"{Q}/generics/2.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"{Q}/2.0 {X}/2.0/cityGMLBase.xsd {Q}/relief/2.0 {X}/relief/2.0/relief.xsd {Q}/building/2.0 {X}/building/2.0/building.xsd {Q}/generics/2.0 {X}/generics/2.0/generics.xsd\">\n<gml:boundedBy><gml:Envelope{srs} srsDimension=\"3\"><gml:lowerCorner>{:.3} {:.3} {:.3}</gml:lowerCorner><gml:upperCorner>{:.3} {:.3} {:.3}</gml:upperCorner></gml:Envelope></gml:boundedBy>\n",
        lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]
    );
    for (i, t) in surfaces.iter().enumerate() {
        let object = if is_terrain(&t.layer) {
            relief(s, t, i)?
        } else {
            let mut g = format!("<gen:GenericCityObject gml:id=\"object{i}\"><gml:name>{}</gml:name><gen:class>{}</gen:class><gen:lod2Geometry><gml:MultiSurface>", xml(&t.name), xml(&t.layer));
            for f in &t.faces {
                g.push_str("<gml:surfaceMember>");
                polygon(&mut g, s, &t.points, &[f.to_vec()], None);
                g.push_str("</gml:surfaceMember>\n");
            }
            g + "</gml:MultiSurface></gen:lod2Geometry></gen:GenericCityObject>"
        };
        let _ = writeln!(o, "<core:cityObjectMember>{object}</core:cityObjectMember>");
    }
    let mut open = 0;
    for (i, b) in s.buildings.iter().enumerate() {
        open += !building(&mut o, s, i, b) as usize;
    }
    open_note(open, notes);
    o.push_str("</core:CityModel>\n");
    Ok(o.into_bytes())
}

fn polygon(o: &mut String, s: &Scene, points: &[[f64; 3]], rings: &[Vec<u32>], id: Option<String>) {
    let id = id.map_or(String::new(), |id| format!(" gml:id=\"{id}\""));
    let _ = write!(o, "<gml:Polygon{id}>");
    for (k, r) in rings.iter().enumerate() {
        let tag = if k == 0 { "exterior" } else { "interior" };
        let _ = write!(o, "<gml:{tag}><gml:LinearRing><gml:posList srsDimension=\"3\">");
        // a ring repeats its first vertex
        for (j, &i) in r.iter().chain(&r[..1]).enumerate() {
            let [e, n, h] = s.world(&points[i as usize]);
            let _ = write!(o, "{}{e:.3} {n:.3} {h:.3}", if j > 0 { " " } else { "" });
        }
        let _ = write!(o, "</gml:posList></gml:LinearRing></gml:{tag}>");
    }
    o.push_str("</gml:Polygon>");
}

/// Returns whether the building is a closed solid.
fn building(o: &mut String, s: &Scene, i: usize, b: &Building) -> bool {
    let solid = Solid::new(&b.points, &b.faces);
    let (me, polys) = (id(i, b), polygons(&solid));
    let _ = write!(o, "<core:cityObjectMember><bldg:Building gml:id=\"{me}\"><gml:name>{}</gml:name>", xml(&b.name));
    for (k, v) in &b.attributes {
        let (kind, v) = match v {
            Value::String(v) => ("string", v.clone()),
            Value::Number(v) if v.is_i64() => ("int", v.to_string()),
            Value::Number(v) => ("double", v.to_string()),
            _ => continue,
        };
        let _ = write!(o, "<gen:{kind}Attribute name=\"{}\"><gen:value>{}</gen:value></gen:{kind}Attribute>", xml(k), xml(&v));
    }
    let _ = write!(o, "<bldg:measuredHeight uom=\"m\">{}</bldg:measuredHeight>", height(b));
    if solid.closed {
        o.push_str("<bldg:lod2Solid><gml:Solid><gml:exterior><gml:CompositeSurface>");
        for i in 0..polys.len() {
            let _ = write!(o, "<gml:surfaceMember xlink:href=\"#{me}_p{i}\"/>");
        }
        o.push_str("</gml:CompositeSurface></gml:exterior></gml:Solid></bldg:lod2Solid>");
    }
    let mut at = 0;
    while at < polys.len() {
        let f = polys[at].0;
        let class = surface_class(solid.faces[f].kind);
        let _ = write!(o, "\n<bldg:boundedBy><bldg:{class} gml:id=\"{me}_f{f}\"><bldg:lod2MultiSurface><gml:MultiSurface>");
        while at < polys.len() && polys[at].0 == f {
            o.push_str("<gml:surfaceMember>");
            polygon(o, s, &solid.points, &polys[at].1, Some(format!("{me}_p{at}")));
            o.push_str("</gml:surfaceMember>");
            at += 1;
        }
        let _ = write!(o, "</gml:MultiSurface></bldg:lod2MultiSurface></bldg:{class}></bldg:boundedBy>");
    }
    o.push_str("</bldg:Building></core:cityObjectMember>\n");
    solid.closed
}

/// Shared vertices as whole millimetres.
#[derive(Default)]
struct Vertices {
    list: Vec<[i64; 3]>,
    ids: HashMap<[i64; 3], usize>,
}

impl Vertices {
    fn add(&mut self, p: &[f64; 3]) -> usize {
        let k = p.map(|v| (v * 1000.0).round() as i64);
        *self.ids.entry(k).or_insert_with(|| {
            self.list.push(k);
            self.list.len() - 1
        })
    }

    fn rings(&mut self, points: &[[f64; 3]], rings: &[Vec<u32>]) -> Value {
        rings.iter().map(|r| r.iter().map(|&i| self.add(&points[i as usize])).collect::<Vec<_>>()).collect::<Vec<_>>().into()
    }
}

pub(super) fn cityjson(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    let mut v = Vertices::default();
    let mut objects = Map::new();
    for (i, t) in s.surfaces.iter().enumerate().filter(|(_, t)| !t.faces.is_empty()) {
        let faces: Vec<Value> = t.faces.iter().map(|f| v.rings(&t.points, &[f.to_vec()])).collect();
        let (prefix, class, kind) = if is_terrain(&t.layer) { ("terrain", "TINRelief", "CompositeSurface") } else { ("object", "GenericCityObject", "MultiSurface") };
        objects.insert(
            format!("{prefix}_{i}"),
            json!({ "type": class, "attributes": { "name": t.name, "class": t.layer }, "geometry": [{ "type": kind, "lod": "2", "boundaries": faces }] }),
        );
    }
    let mut open = 0;
    for (i, b) in s.buildings.iter().enumerate() {
        let solid = Solid::new(&b.points, &b.faces);
        let polys = polygons(&solid);
        let shell: Vec<Value> = polys.iter().map(|(_, r)| v.rings(&solid.points, r)).collect();
        let surfaces: Vec<Value> = solid.faces.iter().map(|f| json!({ "type": surface_class(f.kind) })).collect();
        let values: Vec<usize> = polys.iter().map(|p| p.0).collect();
        open += !solid.closed as usize;
        let geometry = if solid.closed {
            json!({ "type": "Solid", "lod": "2", "boundaries": [shell], "semantics": { "surfaces": surfaces, "values": [values] } })
        } else {
            json!({ "type": "MultiSurface", "lod": "2", "boundaries": shell, "semantics": { "surfaces": surfaces, "values": values } })
        };
        let mut a: Map<String, Value> = b.attributes.iter().cloned().collect();
        a.insert("name".into(), b.name.clone().into());
        a.insert("measuredHeight".into(), height(b).into());
        objects.insert(id(i, b), json!({ "type": "Building", "attributes": a, "geometry": [geometry] }));
    }
    if objects.is_empty() {
        return Err(nothing());
    }
    open_note(open, notes);
    let mut metadata = json!({ "title": s.name });
    if let Some(e) = s.epsg {
        metadata["referenceSystem"] = format!("https://www.opengis.net/def/crs/EPSG/0/{e}").into();
        notes.push(format!("EPSG:{e} names the horizontal CRS; heights are in the survey's own vertical datum"));
    }
    Ok(serde_json::to_vec(&json!({
        "type": "CityJSON",
        "version": "2.0",
        "transform": { "scale": [0.001, 0.001, 0.001], "translate": s.origin },
        "metadata": metadata,
        "CityObjects": objects,
        "vertices": v.list,
    }))?)
}
