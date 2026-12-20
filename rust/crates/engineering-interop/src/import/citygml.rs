//! CityGML 1.0 / 2.0 / 3.0: the polygons of each city object at its highest level of detail, and TIN relief.

use super::xml::{self, Node};
use super::{numbers, Collector, Mesh};
use crate::error::{InteropError, InteropResult};
use crate::primitives::*;
use std::collections::HashMap;

/// Parts that are features of their own, or lie inside a building.
const SEPARATE: [&str; 9] =
    ["BuildingPart", "BridgePart", "TunnelPart", "interiorRoom", "interiorFurniture", "interiorBuildingInstallation", "interiorBridgeInstallation", "interiorTunnelInstallation", "address"];

pub(crate) fn read(text: &str, c: &mut Collector) -> InteropResult<()> {
    let root = xml::parse(text)?;
    if root.name != "CityModel" {
        return Err(InteropError::MissingElement(format!("CityModel, found {}", root.name)));
    }
    if let Some(srs) = root.descendants("Envelope").into_iter().chain(root.descendants("Solid")).find_map(|e| e.attr("srsName")) {
        if let Some(code) = epsg(srs) {
            if matches!(code, 4326 | 4258 | 4979 | 4937) {
                return Err(InteropError::UnsupportedFeature(format!("geographic coordinates (EPSG:{code}); project the file first")));
            }
            c.crs = Some(CrsRef::new("EPSG".into(), code));
        }
    }
    let mut ids = HashMap::new();
    index(&root, &mut ids);

    for member in root.children.iter().filter(|m| m.name.ends_with("ember")) {
        for object in &member.children {
            city_object(object, &ids, c);
        }
    }
    Ok(())
}

/// The first EPSG code in an srsName: the horizontal one of a compound CRS.
fn epsg(srs: &str) -> Option<u32> {
    let at = srs.find("EPSG").or_else(|| srs.find("epsg"))?;
    let digits = srs[at + 4..].trim_start_matches(|ch: char| !ch.is_ascii_digit());
    let end = digits.find(|ch: char| !ch.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().ok()
}

fn index<'a>(n: &'a Node, ids: &mut HashMap<&'a str, &'a Node>) {
    if let Some(id) = n.attr("id") {
        ids.insert(id, n);
    }
    n.children.iter().for_each(|k| index(k, ids));
}

fn city_object(o: &Node, ids: &HashMap<&str, &Node>, c: &mut Collector) {
    use InteropFeatureType as T;
    let kind = match o.name.as_str() {
        "Building" | "BuildingPart" => T::Building,
        "Bridge" | "BridgePart" => T::Bridge,
        "Tunnel" | "TunnelPart" => T::Tunnel,
        "Railway" => T::Railway,
        "WaterBody" => T::WaterBody,
        "LandUse" => T::LandUse,
        "ReliefFeature" | "TINRelief" => T::Terrain,
        _ => T::Surface,
    };
    let name = o.child("name").map(|n| n.text.trim()).unwrap_or_default();
    let mut lods: Vec<(u8, &str, &Node)> = Vec::new();
    if kind == T::Terrain {
        let tins = o.descendants("tin");
        if tins.is_empty() {
            c.warn("relief that is not a TIN not read");
        }
        lods.extend(tins.into_iter().map(|t| (0, "tin", t)));
    } else {
        geometry(o, &mut lods);
    }
    if let Some(best) = lods.iter().map(|(l, ..)| *l).max() {
        let at: Vec<_> = lods.iter().filter(|(l, ..)| *l == best).collect();
        // the solid, when there is one, is the whole object; its faces are repeated as surfaces
        let solid = at.iter().any(|(_, k, _)| k.ends_with("Solid"));
        let mut mesh = Mesh::default();
        for (_, _, node) in at.iter().filter(|(_, k, _)| !solid || k.ends_with("Solid")) {
            polygons(node, ids, false, 0, &mut mesh, c);
        }
        if mesh.is_empty() {
            c.warn(format!("{} without polygons", o.name));
        } else {
            let mut props: Vec<(&str, serde_json::Value)> = vec![("class", o.name.as_str().into())];
            if kind != T::Terrain {
                props.push(("lod", best.into()));
            }
            if let Some(id) = o.attr("id") {
                props.push(("gml_id", id.into()));
            }
            for (key, tag) in [("height", "measuredHeight"), ("storeys", "storeysAboveGround")] {
                if let Some(v) = o.child(tag).and_then(|n| n.text.trim().parse::<f64>().ok()) {
                    props.push((key, v.into()));
                }
            }
            let shape = if kind == T::Terrain { "TIN" } else { "Mesh" };
            c.add(kind, name, mesh.surface(shape), &props);
        }
    }
    if o.children.iter().any(|k| k.name.starts_with("interior")) {
        c.warn(format!("{} interior (rooms, furniture, installations) not read", o.name));
    }
    let mut parts = Vec::new();
    for k in ["BuildingPart", "BridgePart", "TunnelPart"] {
        o.find(k, &mut parts);
    }
    if lods.is_empty() && parts.is_empty() {
        c.warn(format!("{} without geometry", o.name));
    }
    // nested parts are found with the outermost object
    if !o.name.ends_with("Part") {
        parts.into_iter().for_each(|p| city_object(p, ids, c));
    }
}

/// Properties such as `lod2Solid` of an object and its boundary surfaces, with their level.
fn geometry<'a>(n: &'a Node, out: &mut Vec<(u8, &'a str, &'a Node)>) {
    for k in &n.children {
        if SEPARATE.contains(&k.name.as_str()) {
            continue;
        }
        let level = k.name.strip_prefix("lod").and_then(|r| r.bytes().next()).filter(u8::is_ascii_digit);
        let lines = ["Curve", "TerrainIntersection", "Network"].iter().any(|s| k.name.ends_with(s));
        match level {
            Some(l) if !lines => out.push((l - b'0', &k.name, k)),
            Some(_) => {}
            None => geometry(k, out),
        }
    }
}

fn polygons(n: &Node, ids: &HashMap<&str, &Node>, flip: bool, depth: u32, mesh: &mut Mesh, c: &mut Collector) {
    if depth > 64 {
        return c.warn("references that go in circles");
    }
    if n.name == "ImplicitGeometry" {
        return c.warn("library objects (ImplicitGeometry) not read");
    }
    if n.name == "Polygon" || n.name == "Triangle" || n.name == "Rectangle" {
        let mut rings: Vec<Vec<[f64; 3]>> = n.children.iter().filter(|k| k.name == "exterior" || k.name == "interior").map(|k| ring(k, ids)).collect();
        if flip {
            rings.iter_mut().for_each(|r| r.reverse());
        }
        if !mesh.polygon(&rings) {
            c.warn("polygon without area");
        }
        return;
    }
    if let Some(href) = n.attr("href").filter(|_| n.children.is_empty()) {
        return match ids.get(href.trim_start_matches('#')) {
            Some(target) => polygons(target, ids, flip, depth + 1, mesh, c),
            None => c.warn("reference to something outside the file"),
        };
    }
    let flip = flip ^ (n.name == "OrientableSurface" && n.attr("orientation") == Some("-"));
    n.children.iter().for_each(|k| polygons(k, ids, flip, depth + 1, mesh, c));
}

fn ring(n: &Node, ids: &HashMap<&str, &Node>) -> Vec<[f64; 3]> {
    let mut v = Vec::new();
    fn coords(n: &Node, ids: &HashMap<&str, &Node>, v: &mut Vec<f64>, depth: u32) {
        match n.name.as_str() {
            "posList" | "pos" => v.extend(numbers(&n.text)),
            "coordinates" => v.extend(numbers(&n.text.replace(',', " "))),
            _ => {
                if let Some(t) = n.attr("href").and_then(|h| ids.get(h.trim_start_matches('#'))).filter(|_| depth < 8) {
                    coords(t, ids, v, depth + 1);
                }
                n.children.iter().for_each(|k| coords(k, ids, v, depth));
            }
        }
    }
    coords(n, ids, &mut v, 0);
    v.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect()
}

/// One city object's polygons as they are written, not triangulated: each an exterior and its
/// holes, counter-clockwise seen from outside, without the repeated last point.
#[derive(Debug, Clone, Default)]
pub struct Shell {
    pub name: String,
    pub polygons: Vec<Vec<Vec<[f64; 3]>>>,
}

/// The buildings and building parts of a CityGML file at their highest level of detail, and the
/// EPSG code of its grid.
pub fn building_shells(text: &str) -> InteropResult<(Option<u32>, Vec<Shell>)> {
    let root = xml::parse(text)?;
    if root.name != "CityModel" {
        return Err(InteropError::MissingElement(format!("CityModel, found {}", root.name)));
    }
    let code = root.descendants("Envelope").into_iter().chain(root.descendants("Solid")).filter_map(|e| e.attr("srsName")).find_map(epsg);
    let mut ids = HashMap::new();
    index(&root, &mut ids);
    let mut out = Vec::new();
    for kind in ["Building", "BuildingPart"] {
        for o in root.descendants(kind) {
            let mut lods = Vec::new();
            geometry(o, &mut lods);
            let Some(best) = lods.iter().map(|(l, ..)| *l).max() else { continue };
            let solid = lods.iter().any(|(l, k, _)| *l == best && k.ends_with("Solid"));
            let mut s = Shell { name: o.child("name").map(|n| n.text.trim().to_string()).unwrap_or_default(), ..Default::default() };
            for (_, _, n) in lods.iter().filter(|(l, k, _)| *l == best && (!solid || k.ends_with("Solid"))) {
                written(n, &ids, false, 0, &mut s.polygons);
            }
            if !s.polygons.is_empty() {
                out.push(s);
            }
        }
    }
    Ok((code, out))
}

fn written(n: &Node, ids: &HashMap<&str, &Node>, flip: bool, depth: u32, out: &mut Vec<Vec<Vec<[f64; 3]>>>) {
    if depth > 64 {
        return;
    }
    if n.name == "Polygon" || n.name == "Triangle" || n.name == "Rectangle" {
        let mut p: Vec<Vec<[f64; 3]>> = n.children.iter().filter(|k| k.name == "exterior" || k.name == "interior").map(|k| ring(k, ids)).collect();
        for r in &mut p {
            if r.len() > 1 && r.first() == r.last() {
                r.pop();
            }
            if flip {
                r.reverse();
            }
        }
        if p.first().is_some_and(|r| r.len() > 2) {
            out.push(p);
        }
        return;
    }
    if let Some(href) = n.attr("href").filter(|_| n.children.is_empty()) {
        if let Some(t) = ids.get(href.trim_start_matches('#')) {
            written(t, ids, flip, depth + 1, out);
        }
        return;
    }
    let flip = flip ^ (n.name == "OrientableSurface" && n.attr("orientation") == Some("-"));
    n.children.iter().for_each(|k| written(k, ids, flip, depth + 1, out));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shells_keep_their_polygons() {
        let quad = "<gml:surfaceMember><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>0 0 5 4 0 5 4 3 5 0 3 5 0 0 5</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember>";
        let text = format!("<core:CityModel xmlns:core=\"c\" xmlns:gml=\"g\" xmlns:bldg=\"b\"><core:cityObjectMember><bldg:Building><gml:name>7</gml:name><bldg:consistsOfBuildingPart><bldg:BuildingPart><bldg:lod2Solid><gml:Solid srsName=\"urn:ogc:def:crs,crs:EPSG::31256\"><gml:exterior><gml:CompositeSurface>{quad}</gml:CompositeSurface></gml:exterior></gml:Solid></bldg:lod2Solid></bldg:BuildingPart></bldg:consistsOfBuildingPart></bldg:Building></core:cityObjectMember></core:CityModel>");
        let (code, shells) = building_shells(&text).unwrap();
        assert_eq!((code, shells.len()), (Some(31256), 1));
        assert_eq!(shells[0].polygons, vec![vec![vec![[0.0, 0.0, 5.0], [4.0, 0.0, 5.0], [4.0, 3.0, 5.0], [0.0, 3.0, 5.0]]]]);
        assert!(building_shells("<a/>").is_err());
    }
}
