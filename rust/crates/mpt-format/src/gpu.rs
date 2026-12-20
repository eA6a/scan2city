//! Flatten a decoded tile into one GPU-ready buffer for JavaScript: a JSON header followed by
//! 8-byte-aligned typed-array payloads that map 1:1 onto WebGL vertex attributes. The buffer is
//! transferred (not copied) from the worker; positions stay 16-bit and are placed with the layer
//! transform (`offset` + `scale`), so vertex memory is a fraction of float32 glTF.

use crate::*;
use serde_json::{json, Map, Value};

struct Out {
    data: Vec<u8>,
}

impl Out {
    fn push(&mut self, bytes: &[u8], ty: &str, item: usize) -> Value {
        while self.data.len() % 8 != 0 {
            self.data.push(0);
        }
        let offset = self.data.len();
        self.data.extend_from_slice(bytes);
        json!({ "offset": offset, "length": bytes.len(), "type": ty, "itemSize": item })
    }
}

fn u16s(v: impl Iterator<Item = u16>) -> Vec<u8> {
    v.flat_map(|x| x.to_le_bytes()).collect()
}

/// Effective scale per axis (a flat axis keeps a tiny non-zero scale so matrices stay invertible).
fn layer_scale(b: &Bounds) -> [f64; 3] {
    b.size().map(|s| s.max(1e-4))
}

fn material_json(m: &Material) -> Value {
    json!({
        "name": m.name,
        "baseColor": m.base_color,
        "metallic": m.metallic,
        "roughness": m.roughness,
        "emissive": m.emissive,
        "alphaMode": match m.alpha_mode { AlphaMode::Opaque => "OPAQUE", AlphaMode::Mask => "MASK", AlphaMode::Blend => "BLEND" },
        "alphaCutoff": m.alpha_cutoff,
        "doubleSided": m.double_sided,
        "baseColorTexture": m.base_color_tex,
        "normalTexture": m.normal_tex,
        "metalRoughTexture": m.metal_rough_tex,
        "emissiveTexture": m.emissive_tex,
    })
}

fn features_json(f: &FeatureTable) -> Value {
    let mut cols = Map::new();
    for c in &f.columns {
        let v = match &c.values {
            ColumnValues::Str(v) => json!(v),
            ColumnValues::F64(v) => json!(v),
            ColumnValues::I64(v) => json!(v),
            ColumnValues::Bool(v) => json!(v),
        };
        cols.insert(c.name.clone(), v);
    }
    json!({ "count": f.count, "columns": cols })
}

/// `[u32 header length][header JSON][padding][payloads...]`
pub fn to_gpu_buffer(tile: &Tile) -> Vec<u8> {
    let mut out = Out { data: Vec::new() };
    let mut layers = Vec::new();
    for layer in &tile.layers {
        match layer {
            Layer::Mesh(m) => {
                let n = m.positions.len();
                let scale = layer_scale(&m.bounds);
                let mut attrs = Map::new();
                attrs.insert("position".into(), out.push(&u16s(m.positions.iter().flatten().copied()), "u16n", 3));
                if let Some(nr) = &m.normals {
                    // normals pre-multiplied by the layer scale, so the renderer's normal matrix
                    // (inverse transpose of the scale) brings them back to unit model-space normals
                    let mut buf = Vec::with_capacity(n * 6);
                    for e in nr {
                        let d = oct_decode(*e);
                        let s = [d[0] as f64 * scale[0], d[1] as f64 * scale[1], d[2] as f64 * scale[2]];
                        let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt().max(1e-12);
                        for v in s {
                            buf.extend_from_slice(&(((v / l) * 32767.0).round() as i16).to_le_bytes());
                        }
                    }
                    attrs.insert("normal".into(), out.push(&buf, "i16n", 3));
                }
                if let Some(uv) = &m.uvs {
                    let buf: Vec<u8> = (0..n).flat_map(|i| uv.get(i)).flat_map(f32::to_le_bytes).collect();
                    attrs.insert("uv".into(), out.push(&buf, "f32", 2));
                }
                if let Some(c) = &m.colors {
                    attrs.insert("color".into(), out.push(&c.concat(), "u8n", 4));
                }
                let index = if n <= u16::MAX as usize + 1 {
                    out.push(&u16s(m.indices.iter().map(|&i| i as u16)), "u16", 1)
                } else {
                    out.push(&m.indices.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<_>>(), "u32", 1)
                };
                let feature_ids = m.feature_ids.as_ref().map(|f| out.push(&f.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<_>>(), "u32", 1));
                let textures: Vec<Value> = m
                    .textures
                    .iter()
                    .map(|t| {
                        let mut v = out.push(&t.data, "bytes", 1);
                        v["mime"] = json!(t.mime);
                        v["wrap"] = json!(t.wrap);
                        v
                    })
                    .collect();
                layers.push(json!({
                    "kind": "mesh",
                    "name": m.name,
                    "bounds": m.bounds,
                    "offset": m.bounds.min,
                    "scale": scale,
                    "vertexCount": n,
                    "indexCount": m.indices.len(),
                    "attributes": attrs,
                    "index": index,
                    "featureIds": feature_ids,
                    "groups": m.groups.iter().map(|g| json!({"start": g.start, "count": g.count, "material": g.material})).collect::<Vec<_>>(),
                    "materials": m.materials.iter().map(material_json).collect::<Vec<_>>(),
                    "textures": textures,
                    "features": features_json(&m.features),
                }));
            }
            Layer::Points(p) => {
                let mut attrs = Map::new();
                attrs.insert("position".into(), out.push(&u16s(p.positions.iter().flatten().copied()), "u16n", 3));
                if let Some(c) = &p.classification {
                    attrs.insert("classification".into(), out.push(c, "u8", 1));
                }
                if let Some(i) = &p.intensity {
                    attrs.insert("intensity".into(), out.push(&u16s(i.iter().copied()), "u16n", 1));
                }
                if let Some(c) = &p.colors {
                    attrs.insert("color".into(), out.push(&c.concat(), "u8n", 3));
                }
                layers.push(json!({
                    "kind": "points",
                    "name": p.name,
                    "bounds": p.bounds,
                    "offset": p.bounds.min,
                    "scale": layer_scale(&p.bounds),
                    "pointCount": p.positions.len(),
                    "attributes": attrs,
                }));
            }
        }
    }
    let header = serde_json::to_vec(&json!({ "format": "mpt-gpu", "version": 1, "layers": layers })).expect("header json");
    let mut head_len = 4 + header.len();
    while head_len % 8 != 0 {
        head_len += 1;
    }
    let mut buf = Vec::with_capacity(head_len + out.data.len());
    buf.extend_from_slice(&(header.len() as u32).to_le_bytes());
    buf.extend_from_slice(&header);
    buf.resize(head_len, b' ');
    buf.extend_from_slice(&out.data);
    buf
}

/// Header of a GPU buffer (payload offsets in it are relative to `payload_start`).
pub fn read_gpu_header(buf: &[u8]) -> Option<(Value, usize)> {
    let len = u32::from_le_bytes(buf.get(0..4)?.try_into().ok()?) as usize;
    let header: Value = serde_json::from_slice(buf.get(4..4 + len)?).ok()?;
    Some((header, (4 + len).div_ceil(8) * 8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::tests::sample_tile;

    #[test]
    fn gpu_buffer_has_aligned_views() {
        let buf = to_gpu_buffer(&sample_tile());
        let (h, start) = read_gpu_header(&buf).unwrap();
        assert_eq!(start % 8, 0);
        let mesh = &h["layers"][0];
        assert_eq!(mesh["vertexCount"], 4);
        assert_eq!(mesh["index"]["type"], "u16");
        let pos = &mesh["attributes"]["position"];
        assert_eq!(pos["length"], 4 * 3 * 2);
        assert_eq!(pos["offset"].as_u64().unwrap() % 8, 0);
        assert_eq!(mesh["features"]["columns"]["kind"][0], "tower");
        let tex = &mesh["textures"][0];
        let off = start + tex["offset"].as_u64().unwrap() as usize;
        assert_eq!(&buf[off..off + 4], &[137, 80, 78, 71]);
        assert_eq!(h["layers"][1]["pointCount"], 4);
    }
}
