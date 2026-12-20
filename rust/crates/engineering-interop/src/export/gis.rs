//! GIS formats: GeoTIFF and Esri ASCII grids, GeoJSON, and points as CSV.

use super::{Notes, Raster, Scene};
use crate::error::{InteropError, InteropResult};
use serde_json::json;
use std::fmt::Write;

const NO_DATA: f64 = -9999.0;

fn raster<'a>(s: &'a Scene, notes: &mut Notes) -> InteropResult<&'a Raster> {
    if s.epsg.is_none() {
        notes.push("the CRS is unknown and not in the file".into());
    }
    s.raster.as_ref().ok_or_else(|| InteropError::InvalidGeometry("no grid".into()))
}

/// A TIFF tag's type, count and bytes.
type Tag = (u16, u16, u32, Vec<u8>);

fn short(tag: u16, v: &[u16]) -> Tag {
    (tag, 3, v.len() as u32, v.iter().flat_map(|v| v.to_le_bytes()).collect())
}
fn long(tag: u16, v: usize) -> Tag {
    (tag, 4, 1, (v as u32).to_le_bytes().to_vec())
}
fn double(tag: u16, v: &[f64]) -> Tag {
    (tag, 12, v.len() as u32, v.iter().flat_map(|v| v.to_le_bytes()).collect())
}

/// Uncompressed 32-bit float GeoTIFF 1.1.
pub(super) fn geotiff(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    const STRIP_OFFSET: u16 = 273;
    let r = raster(s, notes)?;
    let size = r.values.len() * 4;
    let mut tags = vec![
        long(256, r.columns),
        long(257, r.rows),
        short(258, &[32]),
        short(259, &[1]),
        short(262, &[1]),
        long(STRIP_OFFSET, 0), // set below
        short(277, &[1]),
        long(278, r.rows),
        long(279, size),
        short(339, &[3]),
        double(33550, &[r.cell, r.cell, 0.0]),
        double(33922, &[0.0, 0.0, 0.0, r.west + s.origin[0], r.north + s.origin[1], 0.0]),
    ];
    match s.epsg {
        // projected CRS, pixel is area
        Some(e) if e < 32767 => tags.push(short(34735, &[1, 1, 0, 3, 1024, 0, 1, 1, 1025, 0, 1, 1, 3072, 0, 1, e as u16])),
        Some(e) => notes.push(format!("EPSG:{e} does not fit in GeoTIFF keys; set the CRS by hand")),
        None => {}
    }
    tags.push((42113, 2, 6, b"-9999\0".to_vec()));

    let after = 8 + 2 + tags.len() * 12 + 4;
    let pixels = (after + tags.iter().map(|t| t.3.len()).filter(|n| *n > 4).sum::<usize>()).next_multiple_of(8);
    if pixels + size > u32::MAX as usize {
        return Err(InteropError::UnsupportedFeature("grid over 4 GB".into()));
    }
    let mut out = Vec::with_capacity(pixels + size);
    out.extend(b"II*\0");
    out.extend(8u32.to_le_bytes());
    out.extend((tags.len() as u16).to_le_bytes());
    let mut data = Vec::new();
    for (tag, kind, count, mut bytes) in tags {
        if tag == STRIP_OFFSET {
            bytes = (pixels as u32).to_le_bytes().to_vec();
        }
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        if bytes.len() > 4 {
            out.extend(((after + data.len()) as u32).to_le_bytes());
            data.extend(bytes);
        } else {
            bytes.resize(4, 0);
            out.extend(bytes);
        }
    }
    out.extend([0; 4]);
    out.extend(data);
    out.resize(pixels, 0);
    r.values.iter().for_each(|v| out.extend((if v.is_nan() { NO_DATA } else { *v } as f32).to_le_bytes()));
    Ok(out)
}

pub(super) fn ascii_grid(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    let r = raster(s, notes)?;
    if let Some(e) = s.epsg {
        notes.push(format!("an ASCII grid names no CRS: EPSG:{e}"));
    }
    let south = r.north - r.rows as f64 * r.cell;
    let mut o = format!(
        "ncols {}\nnrows {}\nxllcorner {:.4}\nyllcorner {:.4}\ncellsize {}\nNODATA_value {NO_DATA}\n",
        r.columns,
        r.rows,
        r.west + s.origin[0],
        south + s.origin[1],
        r.cell
    );
    for row in r.values.chunks(r.columns) {
        for (i, v) in row.iter().enumerate() {
            let space = if i > 0 { " " } else { "" };
            let _ = if v.is_nan() { write!(o, "{space}{NO_DATA}") } else { write!(o, "{space}{v:.3}") };
        }
        o.push('\n');
    }
    Ok(o.into_bytes())
}

/// Lines, areas and points in the file's own CRS. The current GeoJSON standard wants longitude and
/// latitude; GIS programs still read the older `crs` member.
pub(super) fn geojson(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    let at = |p: &[f64; 3]| s.world(p).map(|v| (v * 1000.0).round() / 1000.0);
    let feature = |name: &str, layer: &str, kind: &str, c: serde_json::Value| {
        json!({ "type": "Feature", "properties": { "name": name, "layer": layer }, "geometry": { "type": kind, "coordinates": c } })
    };
    let mut features = Vec::new();
    for l in &s.lines {
        // a ring repeats its first point
        let mut rings: Vec<Vec<_>> = l.rings.iter().map(|r| r.iter().chain(r.first().filter(|_| l.closed)).map(at).collect()).collect();
        features.push(if l.closed && rings.iter().all(|r| r.len() > 3) {
            feature(&l.name, &l.layer, "Polygon", json!(rings))
        } else if rings.len() == 1 {
            feature(&l.name, &l.layer, "LineString", json!(rings.remove(0)))
        } else {
            feature(&l.name, &l.layer, "MultiLineString", json!(rings))
        });
    }
    features.extend(s.points.iter().map(|(n, p)| feature(n, "Points", "Point", json!(at(p)))));
    let mut doc = json!({ "type": "FeatureCollection", "name": s.name, "features": features });
    match s.epsg {
        Some(e) => {
            doc["crs"] = json!({ "type": "name", "properties": { "name": format!("urn:ogc:def:crs:EPSG::{e}") } });
            notes.push(format!("coordinates are in EPSG:{e}, not longitude and latitude; web maps may not accept that"));
        }
        None => notes.push("the CRS is unknown and not in the file".into()),
    }
    Ok(serde_json::to_vec(&doc)?)
}

pub(super) fn csv(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    notes.push(format!("columns: name, easting, northing, height; {}", s.epsg.map_or("CRS unknown".into(), |e| format!("EPSG:{e}"))));
    let mut o = String::from("name,easting,northing,height\n");
    for (name, p) in &s.points {
        let [e, n, h] = s.world(p);
        // a leading formula sign would run in a spreadsheet
        let formula = name.starts_with(['=', '+', '-', '@']) && name.parse::<f64>().is_err();
        let mut name = if formula { format!("'{name}") } else { name.clone() };
        if name.contains([',', '"', '\n', '\r']) {
            name = format!("\"{}\"", name.replace('"', "\"\""));
        }
        let _ = writeln!(o, "{name},{e:.3},{n:.3},{h:.3}");
    }
    Ok(o.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn grids() {
        let (t, _) = write(format("asc").unwrap(), &sample()).unwrap();
        let expected = "ncols 3\nnrows 2\nxllcorner 1752639.0000\nyllcorner 5860319.0000\ncellsize 2\nNODATA_value -9999\n1.000 2.000 3.000\n4.000 5.000 -9999\n";
        assert_eq!(String::from_utf8(t).unwrap(), expected);
        let (b, _) = write(format("tif").unwrap(), &sample()).unwrap();
        let last: Vec<f32> = b[b.len() - 24..].chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(last, [1.0, 2.0, 3.0, 4.0, 5.0, -9999.0]);
    }

    #[test]
    fn geojson_and_csv() {
        let g: serde_json::Value = serde_json::from_slice(&write(format("geojson").unwrap(), &sample()).unwrap().0).unwrap();
        assert_eq!(g["features"][1]["geometry"]["type"], "Polygon");
        assert_eq!(g["features"][1]["geometry"]["coordinates"][0].as_array().unwrap().len(), 4);
        assert_eq!(g["features"][2]["geometry"]["coordinates"], serde_json::json!([1752640.0, 5860321.0, -5.0]));
        let c = String::from_utf8(write(format("csv").unwrap(), &sample()).unwrap().0).unwrap();
        assert_eq!(c, "name,easting,northing,height\n\"P,1\",1752640.000,5860321.000,-5.000\n");
    }
}
