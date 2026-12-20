//! Meshes for 3D programs: binary glTF 2.0, Wavefront OBJ and binary STL. Coordinates stay
//! relative to the scene's origin, because these programs compute with 32-bit numbers.

use super::{Notes, Scene};
use crate::error::{InteropError, InteropResult};
use crate::import::{cross, dot, sub};
use serde_json::{json, Value};
use std::fmt::Write;

/// glTF and OBJ: x east, y up, z south.
fn y_up(p: &[f64; 3]) -> [f64; 3] {
    // 0.0 - y: no negative zero
    [p[0], p[2], 0.0 - p[1]]
}

fn label<'a>(name: &'a str, layer: &'a str) -> &'a str {
    if name.is_empty() {
        layer
    } else {
        name
    }
}

/// The binary chunk and what points into it.
#[derive(Default)]
struct Buffer {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buffer {
    /// Close the view that began at `start`; returns the accessor's index.
    fn view(&mut self, start: usize, target: u32, mut accessor: Value) -> usize {
        self.views.push(json!({ "buffer": 0, "byteOffset": start, "byteLength": self.bytes.len() - start, "target": target }));
        accessor["bufferView"] = (self.views.len() - 1).into();
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn positions<'a>(&mut self, points: impl Iterator<Item = &'a [f64; 3]>) -> usize {
        let (start, mut n) = (self.bytes.len(), 0);
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in points {
            let v = y_up(p).map(|v| v as f32);
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(v[k]), hi[k].max(v[k]));
                self.bytes.extend(v[k].to_le_bytes());
            }
            n += 1;
        }
        self.view(start, 34962, json!({ "componentType": 5126, "count": n, "type": "VEC3", "min": lo, "max": hi }))
    }

    fn indices(&mut self, index: impl Iterator<Item = u32>) -> usize {
        let (start, mut n) = (self.bytes.len(), 0);
        for i in index {
            self.bytes.extend(i.to_le_bytes());
            n += 1;
        }
        self.view(start, 34963, json!({ "componentType": 5125, "count": n, "type": "SCALAR" }))
    }
}

pub(super) fn glb(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    let mut b = Buffer::default();
    let colour = |layer: &str| match layer {
        "Building_roof" => 2,
        "Building_wall" => 3,
        _ => 0,
    };
    let (mut meshes, mut nodes) = (Vec::new(), Vec::new());
    let mut object = |name: &str, layer: &str, primitive: Value| {
        nodes.push(json!({ "name": label(name, layer), "mesh": meshes.len(), "extras": { "layer": layer } }));
        meshes.push(json!({ "primitives": [primitive] }));
    };
    for t in s.surfaces.iter().filter(|t| !t.faces.is_empty()) {
        let (p, i) = (b.positions(t.points.iter()), b.indices(t.faces.iter().flatten().copied()));
        object(&t.name, &t.layer, json!({ "attributes": { "POSITION": p }, "indices": i, "material": colour(&t.layer) }));
    }
    for l in &s.lines {
        let p = b.positions(l.rings.iter().flatten());
        let (mut first, mut pairs) = (0, Vec::new());
        for r in &l.rings {
            let n = r.len() as u32;
            (1..n).for_each(|k| pairs.extend([first + k - 1, first + k]));
            if l.closed {
                pairs.extend([first + n - 1, first]);
            }
            first += n;
        }
        let i = b.indices(pairs.into_iter());
        object(&l.name, &l.layer, json!({ "attributes": { "POSITION": p }, "indices": i, "material": 1, "mode": 1 }));
    }
    if nodes.is_empty() {
        return Err(InteropError::InvalidGeometry("no triangles or lines".into()));
    }
    s.relative_note(notes);
    let material = |c: [f64; 4]| json!({ "pbrMetallicRoughness": { "baseColorFactor": c, "metallicFactor": 0.0, "roughnessFactor": 0.9 }, "doubleSided": true });
    let gltf = json!({
        "asset": { "version": "2.0", "generator": "Master Plan Builder", "extras": { "epsg": s.epsg, "origin": s.origin } },
        "scene": 0,
        "scenes": [{ "name": s.name, "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": [material([0.72, 0.7, 0.65, 1.0]), material([0.8, 0.1, 0.2, 1.0]), material([0.39, 0.13, 0.08, 1.0]), material([0.79, 0.73, 0.6, 1.0])],
        "buffers": [{ "byteLength": b.bytes.len() }],
        "bufferViews": b.views,
        "accessors": b.accessors,
    });
    let mut text = serde_json::to_vec(&gltf)?;
    text.resize(text.len().next_multiple_of(4), b' ');
    let total = 28 + text.len() + b.bytes.len();
    if total > u32::MAX as usize {
        return Err(InteropError::UnsupportedFeature("GLB over 4 GB".into()));
    }
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    for v in [2, total, text.len()] {
        out.extend((v as u32).to_le_bytes());
    }
    out.extend(b"JSON");
    out.extend(&text);
    out.extend((b.bytes.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(&b.bytes);
    Ok(out)
}

pub(super) fn obj(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    s.relative_note(notes);
    let [e, n, h] = s.origin;
    let mut o = format!("# Master Plan Builder; metres, x east, y up, z south\n# relative to E {e} N {n} H {h}{}\n", s.epsg.map_or(String::new(), |e| format!(" EPSG:{e}")));
    // a name ends at white space
    let name = |n: &str, l: &str| label(n, l).split_whitespace().collect::<Vec<_>>().join("_");
    let vertex = |o: &mut String, p: &[f64; 3]| {
        let [x, y, z] = y_up(p);
        let _ = writeln!(o, "v {x:.4} {y:.4} {z:.4}");
    };
    let mut next = 1;
    for t in &s.surfaces {
        let _ = writeln!(o, "o {}", name(&t.name, &t.layer));
        t.points.iter().for_each(|p| vertex(&mut o, p));
        for f in &t.faces {
            let _ = writeln!(o, "f {} {} {}", f[0] + next, f[1] + next, f[2] + next);
        }
        next += t.points.len() as u32;
    }
    for l in &s.lines {
        let _ = writeln!(o, "o {}", name(&l.name, &l.layer));
        for r in &l.rings {
            r.iter().for_each(|p| vertex(&mut o, p));
            o.push('l');
            (0..r.len() as u32).chain(l.closed.then_some(0)).for_each(|k| {
                let _ = write!(o, " {}", next + k);
            });
            o.push('\n');
            next += r.len() as u32;
        }
    }
    Ok(o.into_bytes())
}

/// STL keeps the engineering axes: x east, y north, z up.
pub(super) fn stl(s: &Scene, notes: &mut Notes) -> InteropResult<Vec<u8>> {
    s.relative_note(notes);
    let n: usize = s.surfaces.iter().map(|t| t.faces.len()).sum();
    if n == 0 {
        return Err(InteropError::InvalidGeometry("no triangles".into()));
    }
    let mut out = vec![0; 80];
    let head = b"Master Plan Builder, metres";
    out[..head.len()].copy_from_slice(head);
    out.extend((n as u32).to_le_bytes());
    for [a, b, c] in s.surfaces.iter().flat_map(|t| t.faces.iter().map(|f| f.map(|i| t.points[i as usize]))) {
        let n = cross(sub(b, a), sub(c, a));
        let l = dot(n, n).sqrt().max(f64::MIN_POSITIVE);
        for v in [n.map(|v| v / l), a, b, c].iter().flatten() {
            out.extend((*v as f32).to_le_bytes());
        }
        out.extend([0, 0]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn glb_chunks_add_up() {
        let (b, notes) = write(format("glb").unwrap(), &sample()).unwrap();
        let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&b[..4], u(4), u(8)), (&b"glTF"[..], 2, b.len()));
        let g: serde_json::Value = serde_json::from_slice(&b[20..20 + u(12)]).unwrap();
        assert_eq!(b.len(), 28 + u(12) + u(20 + u(12)));
        // north 10 is z = -10
        assert_eq!(g["accessors"][0]["min"], serde_json::json!([0.0, 1.0, -10.0]));
        assert_eq!((g["nodes"].as_array().unwrap().len(), g["accessors"][5]["count"].as_u64()), (3, Some(12)));
        assert!(notes.iter().any(|n| n.contains("E 1752639.000")));
    }

    #[test]
    fn stl_and_obj_triangles() {
        let (b, _) = write(format("stl").unwrap(), &sample()).unwrap();
        assert_eq!(b.len(), 84 + 2 * 50);
        assert!(f32::from_le_bytes(b[92..96].try_into().unwrap()) > 0.99, "normal up");
        let t = String::from_utf8(write(format("obj").unwrap(), &sample()).unwrap().0).unwrap();
        assert!(t.contains("\nf 1 2 3\nf 1 3 4\n") && t.contains("\nl 5 6\n") && t.contains("\nl 7 8 9 7\n"), "{t}");
    }
}
