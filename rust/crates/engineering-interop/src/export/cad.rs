//! DXF R12: the version every CAD program reads.

use super::{Notes, Scene};
use crate::error::InteropResult;
use std::collections::BTreeSet;
use std::fmt::Write;

/// R12 names: A-Z, 0-9, $, - and _, at most 31 characters.
fn layer(s: &str) -> String {
    let name: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || "$-_".contains(c) { c.to_ascii_uppercase() } else { '_' }).take(31).collect();
    if name.is_empty() {
        "0".into()
    } else {
        name
    }
}

pub(super) fn dxf(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    let mut layers: BTreeSet<String> = s.surfaces.iter().map(|s| layer(&s.layer)).chain(s.lines.iter().map(|l| layer(&l.layer))).collect();
    if !s.points.is_empty() {
        layers.insert("POINTS".into());
    }
    // the extents let a viewer open on the drawing
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for w in s.vertices().map(|p| s.world(p)) {
        (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(w[k]), hi[k].max(w[k])));
    }
    let mut o = String::from("  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1009\n");
    for (var, p) in [("$EXTMIN", lo), ("$EXTMAX", hi)] {
        let _ = write!(o, "  9\n{var}\n 10\n{:.4}\n 20\n{:.4}\n 30\n{:.4}\n", p[0], p[1], p[2]);
    }
    o.push_str("  0\nENDSEC\n  0\nSECTION\n  2\nTABLES\n  0\nTABLE\n  2\nLTYPE\n 70\n1\n");
    o.push_str("  0\nLTYPE\n  2\nCONTINUOUS\n 70\n0\n  3\nSolid line\n 72\n65\n 73\n0\n 40\n0.0\n  0\nENDTAB\n");
    let _ = write!(o, "  0\nTABLE\n  2\nLAYER\n 70\n{}\n", layers.len());
    for (i, l) in layers.iter().enumerate() {
        let _ = write!(o, "  0\nLAYER\n  2\n{l}\n 70\n0\n 62\n{}\n  6\nCONTINUOUS\n", i % 6 + 1);
    }
    o.push_str("  0\nENDTAB\n  0\nENDSEC\n  0\nSECTION\n  2\nENTITIES\n");

    let xyz = |o: &mut String, k: usize, p: &[f64; 3]| {
        let w = s.world(p);
        let _ = write!(o, " 1{k}\n{:.4}\n 2{k}\n{:.4}\n 3{k}\n{:.4}\n", w[0], w[1], w[2]);
    };
    for t in &s.surfaces {
        let l = layer(&t.layer);
        for f in &t.faces {
            let _ = write!(o, "  0\n3DFACE\n  8\n{l}\n");
            // the fourth corner repeats the third
            for (k, i) in [f[0], f[1], f[2], f[2]].into_iter().enumerate() {
                xyz(&mut o, k, &t.points[i as usize]);
            }
        }
    }
    for line in &s.lines {
        let l = layer(&line.layer);
        for r in &line.rings {
            let _ = write!(o, "  0\nPOLYLINE\n  8\n{l}\n 66\n1\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 70\n{}\n", 8 + line.closed as u8);
            for p in r {
                let _ = write!(o, "  0\nVERTEX\n  8\n{l}\n");
                xyz(&mut o, 0, p);
                o.push_str(" 70\n32\n");
            }
            let _ = write!(o, "  0\nSEQEND\n  8\n{l}\n");
        }
    }
    for (_, p) in &s.points {
        o.push_str("  0\nPOINT\n  8\nPOINTS\n");
        xyz(&mut o, 0, p);
    }
    o.push_str("  0\nENDSEC\n  0\nEOF\n");
    notes.push(format!("DXF names no CRS or unit: metres, {}", s.epsg.map_or("CRS unknown".into(), |e| format!("EPSG:{e}"))));
    if s.surfaces.iter().any(|t| !t.name.is_empty()) || s.lines.iter().any(|l| !l.name.is_empty()) || s.points.iter().any(|p| !p.0.is_empty()) {
        notes.push("DXF keeps the types as layers, not the names of single objects".into());
    }
    Ok(o.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn entities_layers_and_coordinates() {
        let (bytes, _) = write(format("dxf").unwrap(), &sample()).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.is_ascii());
        let count = |e: &str| text.lines().filter(|l| *l == e).count();
        assert_eq!((count("3DFACE"), count("POLYLINE"), count("VERTEX"), count("SEQEND"), count("POINT")), (2, 3, 8, 3, 1));
        assert!(text.contains(" 10\n1752640.0000\n 20\n5860321.0000\n 30\n-5.0000\n"));
        // group codes and values alternate
        assert!(text.lines().step_by(2).all(|c| c.trim().parse::<u16>().is_ok()));
        assert_eq!(super::layer("Roof / شرفة"), "ROOF_______");
    }
}
