//! MeshData -> binary glTF 2.0 (GLB): float positions and normals, u32 indices, one primitive
//! per material, feature ids as `_FEATURE_ID_0` (EXT_mesh_features) and the feature table as
//! node extras. Opens in any glTF viewer, ARKit/SceneKit (via conversion), SceneView/Filament
//! on Android, three.js, Blender, and back through `mpt model`.

use crate::mesh::MeshData;
use mpt_format::ColumnValues;
use serde_json::{json, Value};

pub fn write_glb(m: &MeshData, name: &str) -> Vec<u8> {
    let mut bin: Vec<u8> = vec![];
    let mut views: Vec<Value> = vec![];
    let mut accessors: Vec<Value> = vec![];
    let mut view = |bin: &mut Vec<u8>, bytes: &[u8], target: u32| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len(), "target": target}));
        bin.extend_from_slice(bytes);
        views.len() - 1
    };
    let f32s = |v: &mut dyn Iterator<Item = f32>| v.flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();

    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &m.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k] as f32);
            hi[k] = hi[k].max(p[k] as f32);
        }
    }
    let n = m.pos.len();
    let pv = view(&mut bin, &f32s(&mut m.pos.iter().flat_map(|p| p.map(|v| v as f32))), 34962);
    accessors.push(json!({"bufferView": pv, "componentType": 5126, "count": n, "type": "VEC3", "min": lo, "max": hi}));
    let nv = view(&mut bin, &f32s(&mut m.nrm.iter().flat_map(|p| *p)), 34962);
    accessors.push(json!({"bufferView": nv, "componentType": 5126, "count": n, "type": "VEC3"}));
    let mut attributes = json!({"POSITION": 0, "NORMAL": 1});
    let fid_acc = m.fid.as_ref().map(|f| {
        let fv = view(&mut bin, &f32s(&mut f.iter().map(|&i| i as f32)), 34962);
        accessors.push(json!({"bufferView": fv, "componentType": 5126, "count": n, "type": "SCALAR"}));
        accessors.len() - 1
    });
    if let Some(a) = fid_acc {
        attributes["_FEATURE_ID_0"] = json!(a);
    }
    let mut primitives = vec![];
    for (mat, g) in &m.groups {
        if g.is_empty() {
            continue;
        }
        let iv = view(&mut bin, &g.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>(), 34963);
        accessors.push(json!({"bufferView": iv, "componentType": 5125, "count": g.len(), "type": "SCALAR"}));
        let mut prim = json!({"attributes": attributes, "indices": accessors.len() - 1, "material": mat, "mode": 4});
        if fid_acc.is_some() {
            prim["extensions"] = json!({"EXT_mesh_features": {"featureIds": [{"featureCount": m.features.count, "attribute": 0}]}});
        }
        primitives.push(prim);
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let materials: Vec<Value> = m
        .materials
        .iter()
        .map(|mt| json!({"name": mt.name, "doubleSided": mt.double_sided, "pbrMetallicRoughness": {"baseColorFactor": mt.base_color, "metallicFactor": mt.metallic, "roughnessFactor": mt.roughness}}))
        .collect();
    // the feature table as rows, for viewers that only read extras
    let rows: Vec<Value> = (0..m.features.count)
        .map(|i| {
            let mut row = serde_json::Map::new();
            for c in &m.features.columns {
                let v = match &c.values {
                    ColumnValues::Str(v) => json!(v[i]),
                    ColumnValues::F64(v) => json!(v[i]),
                    ColumnValues::I64(v) => json!(v[i]),
                    ColumnValues::Bool(v) => json!(v[i]),
                };
                row.insert(c.name.clone(), v);
            }
            Value::Object(row)
        })
        .collect();
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": "mpt (master-plan-builder)"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": name, "mesh": 0, "extras": {"features": rows}}],
        "meshes": [{"name": name, "primitives": primitives}],
        "materials": materials,
        "buffers": [{"byteLength": bin.len()}],
        "bufferViews": views,
        "accessors": accessors,
    });
    if fid_acc.is_some() {
        doc["extensionsUsed"] = json!(["EXT_mesh_features"]);
    }
    let mut js = serde_json::to_vec(&doc).unwrap();
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}
