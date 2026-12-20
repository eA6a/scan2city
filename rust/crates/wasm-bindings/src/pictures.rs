//! Buildings as their photos show them: the relief of their walls with its pictures, their roofs
//! and the rest, as one binary glTF. What the tiles hold is written as it is, nothing is drawn anew.

use engineering_interop::export::Scene;
use mpt_format::{oct_decode, AlphaMode, MeshLayer};
use serde_json::{json, Value};

/// Layers that belong to it. A tile without "relief" has no pictures close enough to matter.
pub const LAYERS: [&str; 4] = ["buildings", "relief", "openings", "poles"];

#[derive(Default)]
struct Buffer {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buffer {
    fn view(&mut self, data: impl Iterator<Item = u8>, target: Option<u32>) -> usize {
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        let start = self.bytes.len();
        self.bytes.extend(data);
        let mut v = json!({ "buffer": 0, "byteOffset": start, "byteLength": self.bytes.len() - start });
        if let Some(t) = target {
            v["target"] = t.into();
        }
        self.views.push(v);
        self.views.len() - 1
    }

    fn accessor(&mut self, data: impl Iterator<Item = u8>, target: u32, mut a: Value) -> usize {
        a["bufferView"] = self.view(data, Some(target)).into();
        self.accessors.push(a);
        self.accessors.len() - 1
    }
}

/// The triangles of `layers` centred in `area` (min x, min z, max x, max z).
pub fn glb(layers: &[MeshLayer], area: [f64; 4], scene: &Scene) -> Result<Vec<u8>, String> {
    let mut b = Buffer::default();
    let (mut nodes, mut meshes, mut materials, mut images) = (vec![], vec![], vec![], vec![]);
    for l in layers {
        let p: Vec<[f64; 3]> = l.positions.iter().map(|q| l.bounds.dequantize(*q)).collect();
        let mut groups: Vec<(u32, Vec<u32>)> = vec![];
        // the vertices that are used, in their first order
        let mut place = vec![u32::MAX; p.len()];
        let mut used = vec![];
        for g in &l.groups {
            let m = &l.materials[g.material as usize];
            if m.alpha_mode == AlphaMode::Mask && m.base_color[3] < m.alpha_cutoff {
                continue;
            }
            let mut idx = vec![];
            for t in l.indices[g.start as usize..(g.start + g.count) as usize].chunks_exact(3) {
                let mid = |k: usize| t.iter().map(|&i| p[i as usize][k]).sum::<f64>() / 3.0;
                let (x, z) = (mid(0), mid(2));
                if x < area[0] || x > area[2] || z < area[1] || z > area[3] {
                    continue;
                }
                for &i in t {
                    if place[i as usize] == u32::MAX {
                        place[i as usize] = used.len() as u32;
                        used.push(i as usize);
                    }
                    idx.push(place[i as usize]);
                }
            }
            if !idx.is_empty() {
                groups.push((g.material, idx));
            }
        }
        if used.is_empty() {
            continue;
        }
        let n = used.len();
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for v in used.iter().flat_map(|&i| p[i].into_iter().enumerate()) {
            (lo[v.0], hi[v.0]) = (lo[v.0].min(v.1 as f32), hi[v.0].max(v.1 as f32));
        }
        let mut attributes = json!({ "POSITION": b.accessor(used.iter().flat_map(|&i| p[i]).flat_map(|v| (v as f32).to_le_bytes()), 34962, json!({ "componentType": 5126, "count": n, "type": "VEC3", "min": lo, "max": hi })) });
        if let Some(v) = &l.normals {
            let unit = |i: usize| {
                let n = oct_decode(v[i]);
                let l = n.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
                n.map(|v| v / l)
            };
            attributes["NORMAL"] = b.accessor(used.iter().flat_map(|&i| unit(i)).flat_map(f32::to_le_bytes), 34962, json!({ "componentType": 5126, "count": n, "type": "VEC3" })).into();
        }
        let pictured = groups.iter().any(|g| l.materials[g.0 as usize].base_color_tex.is_some());
        if let (Some(u), true) = (&l.uvs, pictured) {
            attributes["TEXCOORD_0"] = b.accessor(used.iter().flat_map(|&i| u.get(i)).flat_map(f32::to_le_bytes), 34962, json!({ "componentType": 5126, "count": n, "type": "VEC2" })).into();
        }
        if let (Some(c), false) = (&l.colors, pictured) {
            // glTF's vertex colours are linear
            let linear = |v: u8| {
                let v = v as f32 / 255.0;
                let l = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
                ((l * 65535.0).round() as u16).to_le_bytes()
            };
            let each = used.iter().flat_map(|&i| [linear(c[i][0]), linear(c[i][1]), linear(c[i][2]), u16::MAX.to_le_bytes()]).flatten();
            attributes["COLOR_0"] = b.accessor(each, 34962, json!({ "componentType": 5123, "normalized": true, "count": n, "type": "VEC4" })).into();
        }
        let mut primitives = vec![];
        for (m, idx) in groups {
            let m = &l.materials[m as usize];
            let mut look = json!({ "name": m.name, "doubleSided": m.double_sided, "pbrMetallicRoughness": { "baseColorFactor": m.base_color, "metallicFactor": m.metallic, "roughnessFactor": m.roughness } });
            if let Some(t) = m.base_color_tex.and_then(|t| l.textures.get(t as usize)) {
                let view = b.view(t.data.iter().copied(), None);
                images.push(json!({ "bufferView": view, "mimeType": t.mime }));
                look["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": images.len() - 1 });
                // the daylight is in the photo already
                look["extensions"] = json!({ "KHR_materials_unlit": {} });
            }
            materials.push(look);
            let count = idx.len();
            let i = b.accessor(idx.into_iter().flat_map(u32::to_le_bytes), 34963, json!({ "componentType": 5125, "count": count, "type": "SCALAR" }));
            primitives.push(json!({ "attributes": attributes, "indices": i, "material": materials.len() - 1 }));
        }
        nodes.push(json!({ "name": format!("{} {}", l.name, nodes.len() + 1), "mesh": meshes.len(), "extras": { "layer": l.name } }));
        meshes.push(json!({ "primitives": primitives }));
    }
    if nodes.is_empty() {
        return Err("no buildings in the area".into());
    }
    let gltf = json!({
        "asset": { "version": "2.0", "generator": "Master Plan Builder", "extras": { "epsg": scene.epsg, "origin": scene.origin } },
        "extensionsUsed": ["KHR_materials_unlit"],
        "scene": 0,
        "scenes": [{ "name": scene.name, "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "textures": (0..images.len()).map(|i| json!({ "source": i, "sampler": 0 })).collect::<Vec<_>>(),
        "images": images,
        "samplers": [{ "magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071 }],
        "buffers": [{ "byteLength": b.bytes.len() }],
        "bufferViews": b.views,
        "accessors": b.accessors,
    });
    let mut text = serde_json::to_vec(&gltf).map_err(|e| e.to_string())?;
    text.resize(text.len().next_multiple_of(4), b' ');
    b.bytes.resize(b.bytes.len().next_multiple_of(4), 0);
    let total = 28 + text.len() + b.bytes.len();
    if total > u32::MAX as usize {
        return Err("GLB over 4 GB: choose a smaller area".into());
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

#[cfg(test)]
mod tests {
    use super::*;
    use mpt_format::{Bounds, Group, Material, Texture, UvSet};

    #[test]
    fn pictures_are_embedded_and_hidden_walls_left_out() {
        let bounds = Bounds { min: [0.0; 3], max: [10.0; 3] };
        let positions = vec![[0, 0, 0], [65535, 0, 0], [0, 65535, 0], [65535, 65535, 0]];
        let hidden = Material { name: "hidden".into(), alpha_mode: AlphaMode::Mask, base_color: [1.0, 1.0, 1.0, 0.0], ..Default::default() };
        let solid = MeshLayer {
            name: "buildings".into(),
            bounds,
            positions: positions.clone(),
            normals: None,
            uvs: None,
            colors: Some(vec![[255, 0, 0, 255]; 4]),
            feature_ids: None,
            indices: vec![0, 1, 2, 1, 3, 2],
            groups: vec![Group { start: 0, count: 3, material: 0 }, Group { start: 3, count: 3, material: 1 }],
            materials: vec![Material::default(), hidden],
            textures: vec![],
            features: Default::default(),
        };
        let relief = MeshLayer {
            name: "relief".into(),
            colors: None,
            uvs: Some(UvSet::from_f32(&[[0.0, 1.0], [1.0, 1.0], [0.0, 0.0], [1.0, 0.0]])),
            groups: vec![Group { start: 0, count: 6, material: 0 }],
            materials: vec![Material { name: "photo".into(), base_color_tex: Some(0), ..Default::default() }],
            textures: vec![Texture { mime: "image/jpeg".into(), data: vec![1, 2, 3], wrap: [33071; 2] }],
            ..solid.clone()
        };
        let layers = [solid, relief];
        let f = glb(&layers, [-1.0, -1.0, 11.0, 11.0], &Scene::default()).unwrap();
        let u = |i: usize| u32::from_le_bytes(f[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!((u(8), f.len() % 4), (f.len(), 0));
        let j: Value = serde_json::from_slice(&f[20..20 + u(12)]).unwrap();
        assert_eq!(j["accessors"][0]["count"], 3, "the hidden wall's vertex is not written");
        assert_eq!(j["meshes"][0]["primitives"].as_array().unwrap().len(), 1);
        assert_eq!(j["images"][0]["mimeType"], "image/jpeg");
        assert_eq!(j["materials"][1]["pbrMetallicRoughness"]["baseColorTexture"]["index"], 0);
        assert!(glb(&layers, [50.0, 50.0, 60.0, 60.0], &Scene::default()).is_err());
    }
}
