//! Terrain surfaces as LandXML 1.2, CityGML 2.0 (TINRelief) and IFC4 (STEP), as text.
//!
//! No file or C dependencies, so it also runs in the browser. Coordinates are easting, northing,
//! height in metres; faces index `points` from 0 and are counter-clockwise seen from above.

use crate::error::{InteropError, InteropResult};
use crate::primitives::{ExportResult, InteropFeature, InteropFormat, InteropGeometry};
use std::fmt::Write;

#[derive(Debug, Clone, Default)]
pub struct TerrainMesh {
    pub name: String,
    /// EPSG code of the projected CRS; None for a local frame.
    pub epsg: Option<u32>,
    /// Added to every point: keeps `points` small and precise. IFC writes it as a map conversion.
    pub origin: [f64; 3],
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<[u32; 3]>,
    /// Contours: elevation (relative to `origin`) and easting / northing vertices.
    pub contours: Vec<(f64, Vec<[f64; 2]>)>,
}

impl TerrainMesh {
    fn check(&self) -> InteropResult<()> {
        if self.faces.is_empty() {
            return Err(InteropError::InvalidGeometry("surface has no triangles".into()));
        }
        let n = self.points.len() as u32;
        if self.faces.iter().flatten().any(|&i| i >= n) {
            return Err(InteropError::InvalidGeometry("face index out of range".into()));
        }
        if !self.points.iter().flatten().chain(&self.origin).all(|v| v.is_finite()) {
            return Err(InteropError::InvalidGeometry("non-finite coordinate".into()));
        }
        Ok(())
    }

    fn world(&self, p: &[f64; 3]) -> [f64; 3] {
        std::array::from_fn(|k| p[k] + self.origin[k])
    }
}

/// The TIN of a terrain model, or its grid as triangles. A model with both is written as its TIN.
pub(crate) fn terrain_surface(model: &engineering_terrain::surface::TerrainModel) -> InteropResult<InteropGeometry> {
    let from_grid;
    let tin = match (&model.tin, &model.grid) {
        (Some(tin), _) => tin,
        (None, Some(grid)) => {
            from_grid = grid.to_tin();
            &from_grid
        }
        _ => return Err(InteropError::InvalidGeometry("terrain model without a TIN or a grid".into())),
    };
    let point = |p: &engineering_geometry::primitives::Point3D| crate::primitives::Point3D::new(p.x, p.y, p.z);
    Ok(InteropGeometry::Surface(crate::primitives::TerrainSurface {
        surface_type: format!("{:?}", model.surface_type),
        points: tin.vertices.iter().map(point).collect(),
        triangles: Some(tin.triangles.iter().map(|t| t.map(|i| i as usize)).collect()),
        breaklines: model.breaklines.iter().map(|b| b.vertices.iter().map(point).collect()).collect(),
    }))
}

/// Write the single terrain surface in `features` with `format`; anything else is an error.
pub(crate) fn export_surface(
    mut writer: impl std::io::Write,
    features: &[InteropFeature],
    format: InteropFormat,
    text: fn(&TerrainMesh) -> InteropResult<String>,
) -> InteropResult<ExportResult> {
    let [feature] = features else {
        return Err(InteropError::UnsupportedFeature(format!("{format:?} export takes exactly one terrain surface, got {} features", features.len())));
    };
    let InteropGeometry::Surface(surface) = &feature.geometry else {
        return Err(InteropError::UnsupportedFeature(format!("{format:?} export of {:?}", feature.feature_type)));
    };
    let name = feature.properties.get("name").and_then(|v| v.as_str()).unwrap_or("Terrain");
    let out = text(&surface.to_mesh(name))?;
    writer.write_all(out.as_bytes())?;
    Ok(ExportResult { format, file_path: String::new(), file_size_bytes: out.len() as u64, features_exported: 1, errors: Vec::new(), processing_time_ms: 0 })
}

pub(crate) fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// One LandXML `<Surface>`. LandXML orders coordinates northing, easting, elevation; ids start at 1.
pub fn landxml_surface(m: &TerrainMesh) -> InteropResult<String> {
    m.check()?;
    let mut s = String::with_capacity(m.points.len() * 60 + m.faces.len() * 30);
    let _ = writeln!(s, "<Surface name=\"{}\">", xml(&m.name));
    if !m.contours.is_empty() {
        s.push_str("<SourceData><Contours>\n");
        for (z, line) in &m.contours {
            let _ = write!(s, "<Contour elev=\"{:.3}\"><PntList2D>", z + m.origin[2]);
            for (i, p) in line.iter().enumerate() {
                let _ = write!(s, "{}{:.3} {:.3}", if i > 0 { " " } else { "" }, p[1] + m.origin[1], p[0] + m.origin[0]);
            }
            s.push_str("</PntList2D></Contour>\n");
        }
        s.push_str("</Contours></SourceData>\n");
    }
    s.push_str("<Definition surfType=\"TIN\">\n<Pnts>\n");
    for (i, p) in m.points.iter().enumerate() {
        let [e, n, h] = m.world(p);
        let _ = writeln!(s, "<P id=\"{}\">{n:.3} {e:.3} {h:.3}</P>", i + 1);
    }
    s.push_str("</Pnts>\n<Faces>\n");
    for f in &m.faces {
        let _ = writeln!(s, "<F>{} {} {}</F>", f[0] + 1, f[1] + 1, f[2] + 1);
    }
    s.push_str("</Faces>\n</Definition>\n</Surface>\n");
    Ok(s)
}

pub const LANDXML_UNITS: &str = "<Units><Metric areaUnit=\"squareMeter\" linearUnit=\"meter\" volumeUnit=\"cubicMeter\" temperatureUnit=\"celsius\" pressureUnit=\"milliBars\" angularUnit=\"decimal degrees\" directionUnit=\"decimal degrees\"/></Units>\n";

pub fn landxml(m: &TerrainMesh) -> InteropResult<String> {
    let surface = landxml_surface(m)?;
    let now = chrono::Utc::now();
    let mut s = String::with_capacity(surface.len() + 1200);
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        s,
        "<LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://www.landxml.org/schema/LandXML-1.2 http://www.landxml.org/schema/LandXML-1.2/LandXML-1.2.xsd\" version=\"1.2\" date=\"{}\" time=\"{}\" language=\"English\" readOnly=\"false\">",
        now.format("%Y-%m-%d"),
        now.format("%H:%M:%S")
    );
    s.push_str(LANDXML_UNITS);
    if let Some(e) = m.epsg {
        let _ = writeln!(s, "<CoordinateSystem epsgCode=\"{e}\" name=\"EPSG:{e}\"/>");
    }
    let _ = writeln!(s, "<Project name=\"{}\"/>", xml(&m.name));
    s.push_str("<Application name=\"Master Plan Builder\"/>\n<Surfaces>\n");
    s.push_str(&surface);
    s.push_str("</Surfaces>\n</LandXML>\n");
    Ok(s)
}

/// The `dem:ReliefFeature` of a terrain, for a CityModel that binds the gml and dem prefixes.
pub fn citygml_relief(m: &TerrainMesh, id: &str) -> InteropResult<String> {
    m.check()?;
    let mut s = String::with_capacity(m.faces.len() * 220);
    let _ = writeln!(
        s,
        "<dem:ReliefFeature gml:id=\"{id}\"><gml:name>{}</gml:name><dem:lod>2</dem:lod><dem:reliefComponent><dem:TINRelief gml:id=\"{id}_tin\"><dem:lod>2</dem:lod><dem:tin><gml:TriangulatedSurface><gml:trianglePatches>",
        xml(&m.name)
    );
    for f in &m.faces {
        s.push_str("<gml:Triangle><gml:exterior><gml:LinearRing><gml:posList srsDimension=\"3\">");
        // a ring repeats its first vertex
        for (k, &i) in [f[0], f[1], f[2], f[0]].iter().enumerate() {
            let [e, n, h] = m.world(&m.points[i as usize]);
            let _ = write!(s, "{}{e:.3} {n:.3} {h:.3}", if k > 0 { " " } else { "" });
        }
        s.push_str("</gml:posList></gml:LinearRing></gml:exterior></gml:Triangle>\n");
    }
    s.push_str("</gml:trianglePatches></gml:TriangulatedSurface></dem:tin></dem:TINRelief></dem:reliefComponent></dem:ReliefFeature>");
    Ok(s)
}

/// One terrain surface through the scene writers.
fn single(m: &TerrainMesh, id: &str) -> InteropResult<String> {
    m.check()?;
    let surface = crate::export::Surface { name: m.name.clone(), layer: "Terrain".into(), points: m.points.clone(), faces: m.faces.clone() };
    let scene = crate::export::Scene { name: m.name.clone(), epsg: m.epsg, origin: m.origin, surfaces: vec![surface], ..Default::default() };
    let (bytes, _) = crate::export::write(crate::export::format(id)?, &scene)?;
    Ok(String::from_utf8(bytes).expect("a text format"))
}

pub fn citygml(m: &TerrainMesh) -> InteropResult<String> {
    single(m, "citygml")
}

pub fn ifc(m: &TerrainMesh) -> InteropResult<String> {
    single(m, "ifc")
}

/// STEP string: quotes and backslashes doubled, non-ASCII as \X2\ UTF-16 escapes.
pub(crate) fn step(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\'' => o.push_str("''"),
            '\\' => o.push_str("\\\\"),
            ' '..='~' => o.push(c),
            _ => {
                o.push_str("\\X2\\");
                for u in c.encode_utf16(&mut [0; 2]) {
                    let _ = write!(o, "{u:04X}");
                }
                o.push_str("\\X0\\");
            }
        }
    }
    o
}

/// STEP REAL: always has a decimal point.
pub(crate) fn real(v: f64) -> String {
    format!("{v:.4}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use quick_xml::{events::Event, Reader};

    fn square() -> TerrainMesh {
        TerrainMesh {
            name: "A & B 'x'".into(),
            epsg: Some(2193),
            origin: [1752639.0, 5860319.0, -8.0],
            points: vec![[0.0, 0.0, 1.0], [10.0, 0.0, 2.0], [10.0, 10.0, 3.0], [0.0, 10.0, 4.0]],
            faces: vec![[0, 1, 2], [0, 2, 3]],
            contours: vec![(2.0, vec![[1.0, 2.0], [3.0, 4.0]])],
        }
    }

    /// Text of every `tag` element; also proves the document is well formed.
    fn texts(doc: &str, tag: &str) -> Vec<String> {
        let mut r = Reader::from_str(doc);
        let (mut out, mut on, mut depth) = (Vec::new(), false, 0i32);
        loop {
            match r.read_event().expect("well-formed XML") {
                Event::Start(e) => {
                    depth += 1;
                    on = e.name().as_ref() == tag.as_bytes();
                }
                Event::Text(t) if on => out.push(t.unescape().unwrap().to_string()),
                Event::End(_) => {
                    depth -= 1;
                    on = false;
                }
                Event::Eof => break,
                _ => {}
            }
        }
        assert_eq!(depth, 0);
        out
    }

    #[test]
    fn landxml_is_northing_first_and_one_based() {
        let d = landxml(&square()).unwrap();
        assert_eq!(texts(&d, "P")[1], "5860319.000 1752649.000 -6.000");
        assert_eq!(texts(&d, "F"), ["1 2 3", "1 3 4"]);
        assert_eq!(texts(&d, "PntList2D"), ["5860321.000 1752640.000 5860323.000 1752642.000"]);
        assert!(d.contains("<Contour elev=\"-6.000\">") && d.contains("epsgCode=\"2193\""));
    }

    #[test]
    fn citygml_rings_are_closed() {
        let d = citygml(&square()).unwrap();
        let rings = texts(&d, "gml:posList");
        assert_eq!(rings.len(), 2);
        let v: Vec<&str> = rings[0].split(' ').collect();
        assert_eq!(v.len(), 12);
        assert_eq!(v[..3], v[9..]);
    }

    #[test]
    fn ifc_references_resolve() {
        let d = ifc(&square()).unwrap();
        let data = &d[d.find("DATA;").unwrap()..];
        let defined: std::collections::HashSet<&str> = data.lines().filter_map(|l| l.split_once('=')).map(|(a, _)| a).collect();
        for l in data.lines().filter(|l| l.starts_with('#')) {
            let body = l.split_once('=').unwrap().1;
            for part in body.split('#').skip(1) {
                let n: String = part.chars().take_while(char::is_ascii_digit).collect();
                assert!(defined.contains(format!("#{n}").as_str()), "#{n} undefined in {l}");
            }
        }
        assert!(d.contains("IFCMAPCONVERSION(#7,#13,1752639.0000,5860319.0000,-8.0000"));
        assert!(d.contains("((1,2,3),(1,3,4))") && d.contains("'A & B ''x'''"));
        let guid = d.split("IFCPROJECT('").nth(1).unwrap().split('\'').next().unwrap();
        assert!(guid.len() == 22 && ('0'..='3').contains(&guid.chars().next().unwrap()), "{guid}");
    }

    #[test]
    fn bad_meshes_are_rejected() {
        let mut m = square();
        m.faces.push([0, 1, 9]);
        assert!(landxml(&m).is_err() && citygml(&m).is_err() && ifc(&m).is_err());
    }
}
