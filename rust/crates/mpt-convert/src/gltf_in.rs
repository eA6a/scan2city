//! glTF 2.0 / GLB reader -> MeshData. Bakes the node hierarchy, keeps PBR materials and the
//! original texture bytes, decodes KHR_draco_mesh_compression, and records one feature per node
//! (name + mesh) so every object stays pickable.

use crate::mesh::{normalize, MeshData};
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use mpt_format::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

pub struct Gltf {
    pub json: Value,
    pub buffers: Vec<Vec<u8>>,
}

pub fn load(path: &Path) -> Result<Gltf> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    parse(&bytes, path.parent())
}

pub fn parse(bytes: &[u8], dir: Option<&Path>) -> Result<Gltf> {
    let (json, bin): (Value, Option<Vec<u8>>) = if bytes.starts_with(b"glTF") {
        let u32_at = |o: usize| -> Result<u32> { Ok(u32::from_le_bytes(bytes.get(o..o + 4).ok_or_else(|| anyhow!("truncated GLB"))?.try_into()?)) };
        if u32_at(4)? != 2 {
            bail!("only glTF 2.0 is supported");
        }
        let mut off = 12;
        let mut json = None;
        let mut bin = None;
        while off + 8 <= bytes.len() {
            let len = u32_at(off)? as usize;
            let ty = u32_at(off + 4)?;
            let chunk = bytes.get(off + 8..off + 8 + len).ok_or_else(|| anyhow!("truncated GLB chunk"))?;
            match ty {
                0x4E4F534A => json = Some(serde_json::from_slice(chunk)?),
                0x004E4942 => bin = Some(chunk.to_vec()),
                _ => {}
            }
            off += 8 + len.div_ceil(4) * 4;
        }
        (json.ok_or_else(|| anyhow!("GLB without JSON chunk"))?, bin)
    } else {
        (serde_json::from_slice(bytes).context("not a GLB or glTF JSON file")?, None)
    };
    let used = json["extensionsUsed"].as_array().cloned().unwrap_or_default();
    if used.iter().any(|e| e == "EXT_meshopt_compression" || e == "KHR_meshopt_compression") {
        bail!("meshopt-compressed glTF: decompress first, e.g. `npx @gltf-transform/cli copy in.glb plain.glb` after `meshopt --decode`, or export without meshopt");
    }
    let mut buffers = Vec::new();
    for (i, b) in json["buffers"].as_array().cloned().unwrap_or_default().iter().enumerate() {
        let data = match b["uri"].as_str() {
            None if i == 0 => bin.clone().unwrap_or_default(),
            None => Vec::new(),
            Some(uri) if uri.starts_with("data:") => {
                let b64 = uri.split_once(',').map(|x| x.1).unwrap_or("");
                base64::engine::general_purpose::STANDARD.decode(b64)?
            }
            Some(uri) => {
                let p = dir.unwrap_or(Path::new(".")).join(percent_decode(uri));
                std::fs::read(&p).with_context(|| format!("reading buffer {}", p.display()))?
            }
        };
        buffers.push(data);
    }
    Ok(Gltf { json, buffers })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Gltf {
    fn arr(&self, key: &str) -> &[Value] {
        self.json[key].as_array().map(|v| v.as_slice()).unwrap_or(&[])
    }

    fn view(&self, idx: usize) -> Result<(&[u8], usize)> {
        let v = self.arr("bufferViews").get(idx).ok_or_else(|| anyhow!("bufferView {idx} missing"))?;
        let buf = self.buffers.get(v["buffer"].as_u64().unwrap_or(0) as usize).ok_or_else(|| anyhow!("buffer missing"))?;
        let off = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = v["byteLength"].as_u64().unwrap_or(0) as usize;
        let data = buf.get(off..off + len).ok_or_else(|| anyhow!("bufferView {idx} out of range"))?;
        Ok((data, v["byteStride"].as_u64().unwrap_or(0) as usize))
    }

    /// Read an accessor as f32 components (normalised integers mapped to 0..1 / -1..1).
    pub fn accessor_f32(&self, idx: usize) -> Result<(Vec<f32>, usize)> {
        let a = self.arr("accessors").get(idx).ok_or_else(|| anyhow!("accessor {idx} missing"))?;
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let comps = match a["type"].as_str().unwrap_or("") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            t => bail!("accessor type {t} not supported"),
        };
        let ct = a["componentType"].as_u64().unwrap_or(5126);
        let norm = a["normalized"].as_bool().unwrap_or(false);
        let size = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => bail!("component type {ct}"),
        };
        let mut out = vec![0f32; count * comps];
        if let Some(bv) = a["bufferView"].as_u64() {
            let (data, stride) = self.view(bv as usize)?;
            let stride = if stride == 0 { size * comps } else { stride };
            let base = a["byteOffset"].as_u64().unwrap_or(0) as usize;
            for i in 0..count {
                for c in 0..comps {
                    let o = base + i * stride + c * size;
                    let b = data.get(o..o + size).ok_or_else(|| anyhow!("accessor {idx} out of range"))?;
                    out[i * comps + c] = match ct {
                        5120 => {
                            let v = b[0] as i8 as f32;
                            if norm {
                                (v / 127.0).max(-1.0)
                            } else {
                                v
                            }
                        }
                        5121 => {
                            let v = b[0] as f32;
                            if norm {
                                v / 255.0
                            } else {
                                v
                            }
                        }
                        5122 => {
                            let v = i16::from_le_bytes([b[0], b[1]]) as f32;
                            if norm {
                                (v / 32767.0).max(-1.0)
                            } else {
                                v
                            }
                        }
                        5123 => {
                            let v = u16::from_le_bytes([b[0], b[1]]) as f32;
                            if norm {
                                v / 65535.0
                            } else {
                                v
                            }
                        }
                        5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                        _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    };
                }
            }
        }
        if a.get("sparse").is_some() {
            eprintln!("warning: sparse accessor {idx} read without its sparse substitutions");
        }
        Ok((out, comps))
    }

    pub fn accessor_u32(&self, idx: usize) -> Result<Vec<u32>> {
        let a = &self.arr("accessors")[idx];
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let ct = a["componentType"].as_u64().unwrap_or(5125);
        let (data, _) = self.view(a["bufferView"].as_u64().ok_or_else(|| anyhow!("index accessor without bufferView"))? as usize)?;
        let base = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let size = match ct {
            5121 => 1,
            5123 => 2,
            5125 => 4,
            _ => bail!("index component type {ct}"),
        };
        (0..count)
            .map(|i| {
                let o = base + i * size;
                let b = data.get(o..o + size).ok_or_else(|| anyhow!("index accessor out of range"))?;
                Ok(match size {
                    1 => b[0] as u32,
                    2 => u16::from_le_bytes([b[0], b[1]]) as u32,
                    _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                })
            })
            .collect()
    }
}

type Mat4 = [f64; 16]; // column-major, like glTF

const IDENTITY: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for row in 0..4 {
            r[c * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[c * 4 + k]).sum();
        }
    }
    r
}

fn node_matrix(n: &Value) -> Mat4 {
    if let Some(m) = n["matrix"].as_array() {
        if m.len() == 16 {
            return std::array::from_fn(|i| m[i].as_f64().unwrap_or(0.0));
        }
    }
    let v = |k: &str, d: &[f64]| -> Vec<f64> { n[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_else(|| d.to_vec()) };
    let t = v("translation", &[0.0, 0.0, 0.0]);
    let q = v("rotation", &[0.0, 0.0, 0.0, 1.0]);
    let s = v("scale", &[1.0, 1.0, 1.0]);
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let r = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
    ];
    [r[0] * s[0], r[1] * s[0], r[2] * s[0], 0.0, r[3] * s[1], r[4] * s[1], r[5] * s[1], 0.0, r[6] * s[2], r[7] * s[2], r[8] * s[2], 0.0, t[0], t[1], t[2], 1.0]
}

fn transform_point(m: &Mat4, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
}

/// Inverse-transpose of the upper 3x3 (for normals), and its determinant sign.
fn normal_matrix(m: &Mat4) -> ([f64; 9], f64) {
    let a = [m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]]; // columns
    let (c0, c1, c2) = ([a[0], a[1], a[2]], [a[3], a[4], a[5]], [a[6], a[7], a[8]]);
    let x = crate::mesh::cross(c1, c2);
    let y = crate::mesh::cross(c2, c0);
    let z = crate::mesh::cross(c0, c1);
    let det = c0[0] * x[0] + c0[1] * x[1] + c0[2] * x[2];
    // inverse-transpose = cofactor matrix / det; rows x, y, z become the columns of the result
    ([x[0], x[1], x[2], y[0], y[1], y[2], z[0], z[1], z[2]].map(|v| v / if det == 0.0 { 1.0 } else { det }), det)
}

fn transform_normal(n: &[f64; 9], v: [f32; 3]) -> [f32; 3] {
    // n holds cof rows: result = x*v0 + y*v1 + z*v2
    let v = [v[0] as f64, v[1] as f64, v[2] as f64];
    normalize(std::array::from_fn(|r| n[r] * v[0] + n[3 + r] * v[1] + n[6 + r] * v[2]))
}

struct Prim {
    pos: Vec<[f64; 3]>,
    nrm: Option<Vec<[f32; 3]>>,
    uv: Option<Vec<[f32; 2]>>,
    col: Option<Vec<[u8; 4]>>,
    idx: Vec<u32>,
}

fn chunk<const N: usize>(v: &[f32], comps: usize) -> Vec<[f32; N]> {
    v.chunks_exact(comps).map(|c| std::array::from_fn(|i| *c.get(i).unwrap_or(&1.0))).collect()
}

fn colors(v: &[f32], comps: usize) -> Vec<[u8; 4]> {
    v.chunks_exact(comps).map(|c| std::array::from_fn(|i| if i < comps { (srgb(c[i], i) * 255.0).round().clamp(0.0, 255.0) as u8 } else { 255 })).collect()
}

/// glTF vertex colours are linear; store sRGB bytes like textures (alpha stays linear).
fn srgb(v: f32, channel: usize) -> f32 {
    if channel == 3 {
        return v;
    }
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

impl Gltf {
    fn primitive(&self, p: &Value) -> Result<Option<Prim>> {
        let mode = p["mode"].as_u64().unwrap_or(4);
        if mode != 4 && mode != 5 && mode != 6 {
            return Ok(None); // points / lines are not part of a building model
        }
        let attrs = &p["attributes"];
        let draco = &p["extensions"]["KHR_draco_mesh_compression"];
        let mut prim = if draco.is_object() {
            self.draco_primitive(draco)?
        } else {
            let Some(pa) = attrs["POSITION"].as_u64() else {
                return Ok(None);
            };
            let (pos, pc) = self.accessor_f32(pa as usize)?;
            let pos: Vec<[f64; 3]> = chunk::<3>(&pos, pc).into_iter().map(|p| p.map(|v| v as f64)).collect();
            let nrm = attrs["NORMAL"].as_u64().map(|a| self.accessor_f32(a as usize)).transpose()?.map(|(v, c)| chunk::<3>(&v, c));
            let uv = attrs["TEXCOORD_0"].as_u64().map(|a| self.accessor_f32(a as usize)).transpose()?.map(|(v, c)| chunk::<2>(&v, c));
            let col = attrs["COLOR_0"].as_u64().map(|a| self.accessor_f32(a as usize)).transpose()?.map(|(v, c)| colors(&v, c));
            let idx = match p["indices"].as_u64() {
                Some(i) => self.accessor_u32(i as usize)?,
                None => (0..pos.len() as u32).collect(),
            };
            Prim { pos, nrm, uv, col, idx }
        };
        // strips and fans -> lists
        if mode == 5 {
            prim.idx = (2..prim.idx.len())
                .flat_map(|i| if i % 2 == 0 { [prim.idx[i - 2], prim.idx[i - 1], prim.idx[i]] } else { [prim.idx[i - 1], prim.idx[i - 2], prim.idx[i]] })
                .collect();
        } else if mode == 6 {
            prim.idx = (2..prim.idx.len()).flat_map(|i| [prim.idx[0], prim.idx[i - 1], prim.idx[i]]).collect();
        }
        let n = prim.pos.len() as u32;
        if prim.idx.iter().any(|&i| i >= n) {
            bail!("primitive index out of range");
        }
        prim.idx.truncate(prim.idx.len() / 3 * 3);
        Ok(Some(prim))
    }

    fn draco_primitive(&self, ext: &Value) -> Result<Prim> {
        use draco_core::{DecoderBuffer, Mesh, MeshDecoder};
        let (data, _) = self.view(ext["bufferView"].as_u64().ok_or_else(|| anyhow!("draco without bufferView"))? as usize)?;
        let mut buf = DecoderBuffer::new(data);
        let mut mesh = Mesh::new();
        MeshDecoder::new().decode(&mut buf, &mut mesh).map_err(|e| anyhow!("Draco decode failed: {e:?}"))?;
        let np = mesh.num_points();
        let read = |name: &str, comps: usize| -> Option<Vec<f32>> {
            let id = ext["attributes"][name].as_u64()?;
            let att = mesh.attribute_by_unique_id(id as u32)?;
            let mut v = att.read_f32s(np, comps);
            if att.normalized() {
                let scale = match att.data_type().byte_length() {
                    1 => 255.0,
                    2 => 65535.0,
                    _ => 1.0,
                };
                v.iter_mut().for_each(|x| *x /= scale);
            }
            Some(v)
        };
        let pos = read("POSITION", 3).ok_or_else(|| anyhow!("draco primitive without POSITION"))?;
        let pos: Vec<[f64; 3]> = pos.chunks_exact(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect();
        let nrm = read("NORMAL", 3).map(|v| chunk::<3>(&v, 3));
        let uv = read("TEXCOORD_0", 2).map(|v| chunk::<2>(&v, 2));
        let col = ext["attributes"]["COLOR_0"].as_u64().and_then(|id| {
            let att = mesh.attribute_by_unique_id(id as u32)?;
            let c = att.num_components() as usize;
            let mut v = att.read_f32s(np, c);
            if att.normalized() || att.data_type().byte_length() < 4 {
                let s = match att.data_type().byte_length() {
                    1 => 255.0,
                    2 => 65535.0,
                    _ => 1.0,
                };
                v.iter_mut().for_each(|x| *x /= s);
            }
            Some(colors(&v, c))
        });
        let idx = mesh.faces().iter().flat_map(|f| f.map(|p| p.0)).collect();
        Ok(Prim { pos, nrm, uv, col, idx })
    }

    fn image_texture(&self, tex_idx: usize, cache: &mut HashMap<usize, u32>, out: &mut Vec<Texture>) -> Result<Option<u32>> {
        if let Some(&t) = cache.get(&tex_idx) {
            return Ok(Some(t));
        }
        let Some(tex) = self.arr("textures").get(tex_idx) else {
            return Ok(None);
        };
        let ext = &tex["extensions"];
        let source =
            ext["KHR_texture_basisu"]["source"].as_u64().or(ext["EXT_texture_webp"]["source"].as_u64()).or(ext["EXT_texture_avif"]["source"].as_u64()).or(tex["source"].as_u64());
        let Some(src) = source else { return Ok(None) };
        let img = &self.arr("images")[src as usize];
        let (data, mime) = if let Some(bv) = img["bufferView"].as_u64() {
            (self.view(bv as usize)?.0.to_vec(), img["mimeType"].as_str().unwrap_or("").to_string())
        } else if let Some(uri) = img["uri"].as_str() {
            if let Some(rest) = uri.strip_prefix("data:") {
                let (meta, b64) = rest.split_once(',').unwrap_or(("", ""));
                (base64::engine::general_purpose::STANDARD.decode(b64)?, meta.split(';').next().unwrap_or("").to_string())
            } else {
                bail!("external image files are not supported yet ({uri}); export a GLB with embedded textures");
            }
        } else {
            return Ok(None);
        };
        let mime = if mime.is_empty() { sniff_mime(&data).to_string() } else { mime };
        let sampler = tex["sampler"].as_u64().and_then(|s| self.arr("samplers").get(s as usize));
        let wrap = sampler.map_or([10497, 10497], |s| [s["wrapS"].as_u64().unwrap_or(10497) as u16, s["wrapT"].as_u64().unwrap_or(10497) as u16]);
        out.push(Texture { mime, data, wrap });
        let id = out.len() as u32 - 1;
        cache.insert(tex_idx, id);
        Ok(Some(id))
    }

    fn materials(&self) -> Result<(Vec<Material>, Vec<Texture>)> {
        let mut textures = Vec::new();
        let mut cache = HashMap::new();
        let mut mats = Vec::new();
        for m in self.arr("materials") {
            let pbr = &m["pbrMetallicRoughness"];
            let f = |v: &Value, d: f32| v.as_f64().map_or(d, |x| x as f32);
            let bc = pbr["baseColorFactor"].as_array().map(|a| std::array::from_fn(|i| a.get(i).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32)).unwrap_or([1.0; 4]);
            let strength = f(&m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"], 1.0);
            let em = m["emissiveFactor"].as_array().map(|a| std::array::from_fn(|i| a.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32 * strength)).unwrap_or([0.0; 3]);
            let mut tex = |key: &Value| -> Result<Option<u32>> {
                match key["index"].as_u64() {
                    Some(i) => self.image_texture(i as usize, &mut cache, &mut textures),
                    None => Ok(None),
                }
            };
            mats.push(Material {
                name: m["name"].as_str().unwrap_or("").into(),
                base_color: bc,
                metallic: f(&pbr["metallicFactor"], 1.0),
                roughness: f(&pbr["roughnessFactor"], 1.0),
                emissive: em,
                alpha_mode: match m["alphaMode"].as_str() {
                    Some("MASK") => AlphaMode::Mask,
                    Some("BLEND") => AlphaMode::Blend,
                    _ => AlphaMode::Opaque,
                },
                alpha_cutoff: f(&m["alphaCutoff"], 0.5),
                double_sided: m["doubleSided"].as_bool().unwrap_or(false),
                base_color_tex: tex(&pbr["baseColorTexture"])?,
                normal_tex: tex(&m["normalTexture"])?,
                metal_rough_tex: tex(&pbr["metallicRoughnessTexture"])?,
                emissive_tex: tex(&m["emissiveTexture"])?,
            });
        }
        // glTF default material for primitives without one
        mats.push(Material { name: "default".into(), metallic: 1.0, ..Default::default() });
        Ok((mats, textures))
    }

    /// Bake the default scene into one MeshData (glTF is Y-up metres, like MPT3D).
    pub fn to_mesh(&self) -> Result<MeshData> {
        let (materials, textures) = self.materials()?;
        let default_mat = materials.len() as u32 - 1;
        let mut md = MeshData { materials, textures, ..Default::default() };
        let mut names: Vec<Option<String>> = Vec::new();
        let mut mesh_names: Vec<Option<String>> = Vec::new();
        let scene = self.json["scene"].as_u64().unwrap_or(0) as usize;
        let roots: Vec<u64> = match self.arr("scenes").get(scene) {
            Some(s) => s["nodes"].as_array().map(|a| a.iter().filter_map(|v| v.as_u64()).collect()).unwrap_or_default(),
            None => (0..self.arr("nodes").len() as u64).collect(),
        };
        let mut stack: Vec<(u64, Mat4, usize)> = roots.into_iter().map(|r| (r, IDENTITY, 0)).collect();
        while let Some((ni, parent, depth)) = stack.pop() {
            if depth > 64 {
                bail!("node hierarchy too deep (cycle?)");
            }
            let Some(node) = self.arr("nodes").get(ni as usize) else {
                continue;
            };
            let world = mul(&parent, &node_matrix(node));
            if let Some(mi) = node["mesh"].as_u64() {
                let mesh = &self.arr("meshes")[mi as usize];
                let fid = names.len() as u32;
                names.push(node["name"].as_str().map(String::from));
                mesh_names.push(mesh["name"].as_str().map(String::from));
                let (nm, det) = normal_matrix(&world);
                for p in mesh["primitives"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
                    let Some(mut prim) = self.primitive(p)? else {
                        continue;
                    };
                    let pos: Vec<[f64; 3]> = prim.pos.iter().map(|&v| transform_point(&world, v)).collect();
                    let nrm = prim.nrm.as_ref().map(|n| n.iter().map(|&v| transform_normal(&nm, v)).collect::<Vec<_>>());
                    if det < 0.0 {
                        for t in prim.idx.chunks_exact_mut(3) {
                            t.swap(1, 2);
                        }
                    }
                    let mat = p["material"].as_u64().map_or(default_mat, |m| m as u32);
                    md.push(mat, &pos, nrm.as_deref(), prim.uv.as_deref(), prim.col.as_deref(), Some(fid), &prim.idx);
                }
            }
            for c in node["children"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
                if let Some(c) = c.as_u64() {
                    stack.push((c, world, depth + 1));
                }
            }
        }
        md.features = FeatureTable {
            count: names.len(),
            columns: vec![Column { name: "name".into(), values: ColumnValues::Str(names) }, Column { name: "mesh".into(), values: ColumnValues::Str(mesh_names) }],
        };
        // drop materials/textures nothing uses? keep indices stable: cheap enough to keep
        Ok(md)
    }
}

pub fn sniff_mime(b: &[u8]) -> &'static str {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if b.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "image/webp"
    } else if b.starts_with(&[0xAB, b'K', b'T', b'X', b' ', b'2', b'0']) {
        "image/ktx2"
    } else {
        "application/octet-stream"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-triangle glTF with an embedded buffer and a node transform.
    fn triangle() -> Vec<u8> {
        let mut bin = Vec::new();
        for v in [0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        for i in [0u16, 1, 2, 0] {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bin);
        serde_json::to_vec(&serde_json::json!({
            "asset": {"version": "2.0"},
            "scenes": [{"nodes": [0]}],
            "nodes": [{"name": "roof", "mesh": 0, "translation": [10.0, 2.0, 0.0], "scale": [2.0, 2.0, 2.0]}],
            "meshes": [{"name": "m", "primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
            "materials": [{"name": "stone", "pbrMetallicRoughness": {"baseColorFactor": [0.8, 0.7, 0.6, 1.0], "metallicFactor": 0.0}}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"}
            ],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 6}],
            "buffers": [{"byteLength": 44, "uri": format!("data:application/octet-stream;base64,{b64}")}]
        }))
        .unwrap()
    }

    #[test]
    fn bakes_nodes_and_materials() {
        let g = parse(&triangle(), None).unwrap();
        let m = g.to_mesh().unwrap();
        assert_eq!(m.triangles(), 1);
        assert_eq!(m.pos[1], [12.0, 2.0, 0.0]);
        assert_eq!(m.materials[0].name, "stone");
        assert_eq!(m.materials[0].metallic, 0.0);
        assert_eq!(m.features.count, 1);
        // triangle (0,0,0) (1,0,0) (0,0,-1) faces +y
        assert!(m.nrm[0][1] > 0.99);
    }
}
