//! Tile body layout (shared by the writer and the reader so they cannot drift apart).
//!
//! ```text
//! tile   := "MPT3" u16:version u16:flags u32:body_len body       (body zstd-compressed if flags&1)
//! body   := varint:layer_count layer*
//! layer  := u8:kind str:name f64[6]:bounds kind-payload            (kind 1 = mesh, 2 = points)
//! ```
//! See docs/MPT3D_FORMAT.md for every field.

use crate::codec::{Reader, Writer};
use crate::*;

const KIND_MESH: u8 = 1;
const KIND_POINTS: u8 = 2;

const M_NORMALS: u8 = 1;
const M_UVS: u8 = 2;
const M_COLORS: u8 = 4;
const M_FEATURES: u8 = 8;

const P_CLASS: u8 = 1;
const P_INTENSITY: u8 = 2;
const P_COLORS: u8 = 4;

const T_STR: u8 = 0;
const T_F64: u8 = 1;
const T_I64: u8 = 2;
const T_BOOL: u8 = 3;

/// Serialise the uncompressed tile body.
pub fn write_body(tile: &Tile) -> Vec<u8> {
    let mut w = Writer::new();
    w.len(tile.layers.len());
    for layer in &tile.layers {
        match layer {
            Layer::Mesh(m) => write_mesh(&mut w, m),
            Layer::Points(p) => write_points(&mut w, p),
        }
    }
    // Write engineering metadata if present
    if let Some(eng) = &tile.engineering {
        w.u8(1); // has_engineering flag
        write_engineering_metadata(&mut w, eng);
    } else {
        w.u8(0); // no engineering metadata
    }
    w.buf
}

/// A complete tile with an uncompressed body (used by tests and when zstd is unavailable).
pub fn encode_uncompressed(tile: &Tile) -> Vec<u8> {
    frame(&write_body(tile), None)
}

pub(crate) fn frame(body: &[u8], compressed: Option<&[u8]>) -> Vec<u8> {
    let mut w = Writer::new();
    w.raw(MAGIC);
    w.u16(VERSION);
    w.u16(if compressed.is_some() { FLAG_ZSTD } else { 0 });
    w.u32(body.len() as u32);
    w.raw(compressed.unwrap_or(body));
    w.buf
}

fn write_bounds(w: &mut Writer, b: &Bounds) {
    for v in b.min.iter().chain(&b.max) {
        w.f64(*v);
    }
}

fn opt_tex(w: &mut Writer, t: Option<u32>) {
    w.varint(t.map_or(0, |i| i as u64 + 1));
}

fn write_mesh(w: &mut Writer, m: &MeshLayer) {
    let n = m.positions.len();
    w.u8(KIND_MESH);
    w.str(&m.name);
    write_bounds(w, &m.bounds);
    w.len(n);
    w.len(m.indices.len());
    let mut flags = 0;
    if m.normals.is_some() { flags |= M_NORMALS }
    if m.uvs.is_some() { flags |= M_UVS }
    if m.colors.is_some() { flags |= M_COLORS }
    if m.feature_ids.is_some() { flags |= M_FEATURES }
    w.u8(flags);
    w.delta_planar(&m.positions);
    if let Some(nr) = &m.normals {
        assert_eq!(nr.len(), n, "normals length");
        w.byte_planar(nr);
    }
    if let Some(uv) = &m.uvs {
        assert_eq!(uv.data.len(), n, "uv length");
        for v in uv.min.iter().chain(&uv.max) {
            w.f32(*v);
        }
        w.delta_planar(&uv.data);
    }
    if let Some(c) = &m.colors {
        assert_eq!(c.len(), n, "colors length");
        w.byte_planar(c);
    }
    if let Some(f) = &m.feature_ids {
        assert_eq!(f.len(), n, "feature id length");
        w.rle_u32(f);
    }
    w.indices(&m.indices);
    w.len(m.groups.len());
    for g in &m.groups {
        w.varint(g.start as u64);
        w.varint(g.count as u64);
        w.varint(g.material as u64);
    }
    w.len(m.materials.len());
    for mat in &m.materials {
        w.str(&mat.name);
        for v in mat.base_color {
            w.f32(v);
        }
        w.f32(mat.metallic);
        w.f32(mat.roughness);
        for v in mat.emissive {
            w.f32(v);
        }
        w.u8(mat.alpha_mode as u8);
        w.f32(mat.alpha_cutoff);
        w.u8(mat.double_sided as u8);
        opt_tex(w, mat.base_color_tex);
        opt_tex(w, mat.normal_tex);
        opt_tex(w, mat.metal_rough_tex);
        opt_tex(w, mat.emissive_tex);
    }
    w.len(m.textures.len());
    for t in &m.textures {
        w.str(&t.mime);
        w.u16(t.wrap[0]);
        w.u16(t.wrap[1]);
        w.bytes(&t.data);
    }
    write_features(w, &m.features);
}

fn presence<T>(w: &mut Writer, v: &[Option<T>]) {
    let mut bits = vec![0u8; v.len().div_ceil(8)];
    for (i, x) in v.iter().enumerate() {
        if x.is_some() {
            bits[i / 8] |= 1 << (i % 8);
        }
    }
    w.raw(&bits);
}

fn write_features(w: &mut Writer, f: &FeatureTable) {
    w.len(f.count);
    w.len(f.columns.len());
    for col in &f.columns {
        assert_eq!(col.values.len(), f.count, "column {} length", col.name);
        w.str(&col.name);
        match &col.values {
            ColumnValues::Str(v) => {
                w.u8(T_STR);
                presence(w, v);
                // dictionary encoding: most string columns repeat a handful of values
                let mut dict: Vec<&str> = Vec::new();
                let mut codes = Vec::new();
                for s in v.iter().flatten() {
                    let code = dict.iter().position(|d| *d == s.as_str()).unwrap_or_else(|| {
                        dict.push(s);
                        dict.len() - 1
                    });
                    codes.push(code);
                }
                w.len(dict.len());
                for d in dict {
                    w.str(d);
                }
                for c in codes {
                    w.len(c);
                }
            }
            ColumnValues::F64(v) => {
                w.u8(T_F64);
                presence(w, v);
                for x in v.iter().flatten() {
                    w.f64(*x);
                }
            }
            ColumnValues::I64(v) => {
                w.u8(T_I64);
                presence(w, v);
                let mut prev = 0i64;
                for x in v.iter().flatten() {
                    w.svarint(x.wrapping_sub(prev));
                    prev = *x;
                }
            }
            ColumnValues::Bool(v) => {
                w.u8(T_BOOL);
                presence(w, v);
                let vals: Vec<Option<bool>> = v.iter().flatten().map(|b| b.then_some(true)).collect();
                presence(w, &vals);
            }
        }
    }
}

fn write_points(w: &mut Writer, p: &PointLayer) {
    let n = p.positions.len();
    w.u8(KIND_POINTS);
    w.str(&p.name);
    write_bounds(w, &p.bounds);
    w.len(n);
    let mut flags = 0;
    if p.classification.is_some() { flags |= P_CLASS }
    if p.intensity.is_some() { flags |= P_INTENSITY }
    if p.colors.is_some() { flags |= P_COLORS }
    w.u8(flags);
    w.delta_planar(&p.positions);
    if let Some(c) = &p.classification {
        assert_eq!(c.len(), n);
        w.raw(c);
    }
    if let Some(i) = &p.intensity {
        assert_eq!(i.len(), n);
        let planar: Vec<[u16; 1]> = i.iter().map(|&v| [v]).collect();
        w.delta_planar(&planar);
    }
    if let Some(c) = &p.colors {
        assert_eq!(c.len(), n);
        w.byte_planar(c);
    }
}

// ---------------------------------------------------------------------------------------------

/// Parse the frame and return the (decompressed) body.
pub fn unframe(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut r = Reader::new(bytes);
    if r.raw(4).map_err(|_| Error::BadMagic)? != MAGIC {
        return Err(Error::BadMagic);
    }
    let version = r.u16()?;
    if version > VERSION {
        return Err(Error::UnsupportedVersion(version));
    }
    let flags = r.u16()?;
    let len = r.u32()? as usize;
    let rest = &bytes[r.pos..];
    if flags & FLAG_ZSTD == 0 {
        if rest.len() != len {
            return Err(Error::Truncated);
        }
        return Ok(rest.to_vec());
    }
    use std::io::Read;
    let mut dec = ruzstd::decoding::StreamingDecoder::new(rest).map_err(|e| Error::Decompress(e.to_string()))?;
    let mut out = Vec::with_capacity(len.min(512 << 20));
    dec.read_to_end(&mut out).map_err(|e| Error::Decompress(e.to_string()))?;
    if out.len() != len {
        return Err(Error::Corrupt("body length mismatch"));
    }
    Ok(out)
}

/// Decode a complete `.mpt` tile.
pub fn decode_tile(bytes: &[u8]) -> Result<Tile, Error> {
    let body = unframe(bytes)?;
    let mut r = Reader::new(&body);
    let count = r.len()?;
    let mut layers = Vec::with_capacity(count.min(64));
    for _ in 0..count {
        layers.push(match r.u8()? {
            KIND_MESH => Layer::Mesh(read_mesh(&mut r)?),
            KIND_POINTS => Layer::Points(read_points(&mut r)?),
            _ => return Err(Error::Corrupt("unknown layer kind")),
        });
    }
    // Engineering metadata is an optional trailer: tiles written before it existed end right
    // after the layers, so a missing flag byte means "none" rather than a truncated tile.
    let has_engineering = r.pos < body.len() && r.u8()? != 0;
    let engineering = if has_engineering {
        Some(read_engineering_metadata(&mut r)?)
    } else {
        None
    };
    Ok(Tile { layers, engineering })
}

fn read_bounds(r: &mut Reader) -> Result<Bounds, Error> {
    let mut v = [0f64; 6];
    for x in v.iter_mut() {
        *x = r.f64()?;
    }
    Ok(Bounds { min: [v[0], v[1], v[2]], max: [v[3], v[4], v[5]] })
}

fn tex_ref(v: u64, textures: usize) -> Result<Option<u32>, Error> {
    match v {
        0 => Ok(None),
        i if (i as usize) <= textures => Ok(Some(i as u32 - 1)),
        _ => Err(Error::Corrupt("texture index out of range")),
    }
}

fn read_mesh(r: &mut Reader) -> Result<MeshLayer, Error> {
    let name = r.str()?;
    let bounds = read_bounds(r)?;
    let n = r.len()?;
    let ni = r.len()?;
    let flags = r.u8()?;
    let positions = r.delta_planar::<3>(n)?;
    let normals = if flags & M_NORMALS != 0 { Some(r.byte_planar::<2>(n)?) } else { None };
    let uvs = if flags & M_UVS != 0 {
        let mut mm = [0f32; 4];
        for x in mm.iter_mut() {
            *x = r.f32()?;
        }
        Some(UvSet { min: [mm[0], mm[1]], max: [mm[2], mm[3]], data: r.delta_planar::<2>(n)? })
    } else {
        None
    };
    let colors = if flags & M_COLORS != 0 { Some(r.byte_planar::<4>(n)?) } else { None };
    let feature_ids = if flags & M_FEATURES != 0 { Some(r.rle_u32(n)?) } else { None };
    let indices = r.indices(ni, n)?;
    let ng = r.len()?;
    let mut groups = Vec::with_capacity(ng);
    for _ in 0..ng {
        let g = Group { start: r.varint()? as u32, count: r.varint()? as u32, material: r.varint()? as u32 };
        if g.start as usize + g.count as usize > ni {
            return Err(Error::Corrupt("group out of range"));
        }
        groups.push(g);
    }
    let nm = r.len()?;
    // textures come after materials, so texture references are validated afterwards
    let mut raw_materials = Vec::with_capacity(nm);
    for _ in 0..nm {
        let name = r.str()?;
        let mut bc = [0f32; 4];
        for x in bc.iter_mut() {
            *x = r.f32()?;
        }
        let metallic = r.f32()?;
        let roughness = r.f32()?;
        let emissive = [r.f32()?, r.f32()?, r.f32()?];
        let alpha_mode = match r.u8()? {
            0 => AlphaMode::Opaque,
            1 => AlphaMode::Mask,
            2 => AlphaMode::Blend,
            _ => return Err(Error::Corrupt("alpha mode")),
        };
        let alpha_cutoff = r.f32()?;
        let double_sided = r.u8()? != 0;
        let texs = [r.varint()?, r.varint()?, r.varint()?, r.varint()?];
        raw_materials.push((
            Material { name, base_color: bc, metallic, roughness, emissive, alpha_mode, alpha_cutoff, double_sided, ..Default::default() },
            texs,
        ));
    }
    let nt = r.len()?;
    let mut textures = Vec::with_capacity(nt);
    for _ in 0..nt {
        let mime = r.str()?;
        let wrap = [r.u16()?, r.u16()?];
        textures.push(Texture { mime, wrap, data: r.bytes()?.to_vec() });
    }
    let mut materials = Vec::with_capacity(nm);
    for (mut m, t) in raw_materials {
        m.base_color_tex = tex_ref(t[0], nt)?;
        m.normal_tex = tex_ref(t[1], nt)?;
        m.metal_rough_tex = tex_ref(t[2], nt)?;
        m.emissive_tex = tex_ref(t[3], nt)?;
        materials.push(m);
    }
    for g in &groups {
        if g.material as usize >= materials.len().max(1) {
            return Err(Error::Corrupt("group material out of range"));
        }
    }
    let features = read_features(r)?;
    if let Some(ids) = &feature_ids {
        if ids.iter().any(|&i| i as usize >= features.count.max(1)) {
            return Err(Error::Corrupt("feature id out of range"));
        }
    }
    Ok(MeshLayer { name, bounds, positions, normals, uvs, colors, feature_ids, indices, groups, materials, textures, features })
}

fn read_presence(r: &mut Reader, n: usize) -> Result<Vec<bool>, Error> {
    let bits = r.raw(n.div_ceil(8))?;
    Ok((0..n).map(|i| bits[i / 8] & (1 << (i % 8)) != 0).collect())
}

fn read_features(r: &mut Reader) -> Result<FeatureTable, Error> {
    let count = r.len()?;
    let nc = r.len()?;
    let mut columns = Vec::with_capacity(nc);
    for _ in 0..nc {
        let name = r.str()?;
        let ty = r.u8()?;
        let present = read_presence(r, count)?;
        let values = match ty {
            T_STR => {
                let nd = r.len()?;
                let dict = (0..nd).map(|_| r.str()).collect::<Result<Vec<_>, _>>()?;
                let mut v = Vec::with_capacity(count);
                for &p in &present {
                    v.push(if p {
                        Some(dict.get(r.len()?).ok_or(Error::Corrupt("dictionary code"))?.clone())
                    } else {
                        None
                    });
                }
                ColumnValues::Str(v)
            }
            T_F64 => ColumnValues::F64(present.iter().map(|&p| if p { r.f64().map(Some) } else { Ok(None) }).collect::<Result<_, _>>()?),
            T_I64 => {
                let mut prev = 0i64;
                let mut v = Vec::with_capacity(count);
                for &p in &present {
                    v.push(if p {
                        prev = prev.wrapping_add(r.svarint()?);
                        Some(prev)
                    } else {
                        None
                    });
                }
                ColumnValues::I64(v)
            }
            T_BOOL => {
                let n_present = present.iter().filter(|p| **p).count();
                let vals = read_presence(r, n_present)?;
                let mut it = vals.into_iter();
                ColumnValues::Bool(present.iter().map(|&p| if p { it.next() } else { None }).collect())
            }
            _ => return Err(Error::Corrupt("column type")),
        };
        columns.push(Column { name, values });
    }
    Ok(FeatureTable { count, columns })
}

/// Write engineering metadata to the writer.
fn write_engineering_metadata(w: &mut Writer, eng: &EngineeringTileMetadata) {
    // Write feature_quality
    w.len(eng.feature_quality.len());
    for (fid, quality) in &eng.feature_quality {
        w.varint(*fid as u64);
        w.u8(*quality as u8);
    }
    
    // Write feature_accuracy
    w.len(eng.feature_accuracy.len());
    for (fid, acc) in &eng.feature_accuracy {
        w.varint(*fid as u64);
        // horizontal_rmse
        if let Some(h) = acc.horizontal_rmse {
            w.u8(1);
            w.f64(h);
        } else {
            w.u8(0);
        }
        // vertical_rmse
        if let Some(v) = acc.vertical_rmse {
            w.u8(1);
            w.f64(v);
        } else {
            w.u8(0);
        }
        w.f64(acc.confidence_level);
    }
    
    // Write feature_provenance
    w.len(eng.feature_provenance.len());
    for (fid, prov) in &eng.feature_provenance {
        w.varint(*fid as u64);
        w.str(&prov.source);
        w.str(&prov.timestamp);
        w.str(&prov.version);
        w.str(&prov.processor);
    }
    
    // Write CRS
    w.str(&eng.crs.epsg.map_or("".to_string(), |e| e.to_string()));
    w.str(eng.crs.wkt.as_deref().unwrap_or(""));
    w.str(eng.crs.name.as_deref().unwrap_or(""));
}

/// Read engineering metadata from the reader.
fn read_engineering_metadata(r: &mut Reader) -> Result<EngineeringTileMetadata, Error> {
    let mut feature_quality = std::collections::HashMap::new();
    let mut feature_accuracy = std::collections::HashMap::new();
    let mut feature_provenance = std::collections::HashMap::new();
    
    // Read feature_quality
    let quality_count = r.len()?;
    for _ in 0..quality_count {
        let fid = r.varint()? as u32;
        let quality = GeometryQuality::from_u8(r.u8()?);
        feature_quality.insert(fid, quality);
    }
    
    // Read feature_accuracy
    let accuracy_count = r.len()?;
    for _ in 0..accuracy_count {
        let fid = r.varint()? as u32;
        let has_h = r.u8()? != 0;
        let horizontal_rmse = if has_h { Some(r.f64()?) } else { None };
        let has_v = r.u8()? != 0;
        let vertical_rmse = if has_v { Some(r.f64()?) } else { None };
        let confidence_level = r.f64()?;
        feature_accuracy.insert(fid, AccuracyMetadata {
            horizontal_rmse,
            vertical_rmse,
            confidence_level,
        });
    }
    
    // Read feature_provenance
    let provenance_count = r.len()?;
    for _ in 0..provenance_count {
        let fid = r.varint()? as u32;
        let source = r.str()?;
        let timestamp = r.str()?;
        let version = r.str()?;
        let processor = r.str()?;
        feature_provenance.insert(fid, Provenance {
            source,
            timestamp,
            version,
            processor,
        });
    }
    
    // Read CRS
    let epsg_str = r.str()?;
    let epsg = if epsg_str.is_empty() { None } else { Some(epsg_str.parse().map_err(|_| Error::Corrupt("invalid EPSG"))? ) };
    let wkt = r.str()?;
    let wkt = if wkt.is_empty() { None } else { Some(wkt) };
    let name = r.str()?;
    let name = if name.is_empty() { None } else { Some(name) };
    
    let crs = CrsRef { epsg, wkt, name };
    
    Ok(EngineeringTileMetadata {
        feature_quality,
        feature_accuracy,
        feature_provenance,
        crs,
    })
}

fn read_points(r: &mut Reader) -> Result<PointLayer, Error> {
    let name = r.str()?;
    let bounds = read_bounds(r)?;
    let n = r.len()?;
    let flags = r.u8()?;
    let positions = r.delta_planar::<3>(n)?;
    let classification = if flags & P_CLASS != 0 { Some(r.raw(n)?.to_vec()) } else { None };
    let intensity = if flags & P_INTENSITY != 0 { Some(r.delta_planar::<1>(n)?.into_iter().map(|v| v[0]).collect()) } else { None };
    let colors = if flags & P_COLORS != 0 { Some(r.byte_planar::<3>(n)?) } else { None };
    Ok(PointLayer { name, bounds, positions, classification, intensity, colors })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sample_tile() -> Tile {
        let bounds = Bounds { min: [0.0, 0.0, 0.0], max: [10.0, 5.0, 10.0] };
        let positions: Vec<[u16; 3]> = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 5.0, 10.0], [0.0, 5.0, 10.0]].iter().map(|p| bounds.quantize(*p)).collect();
        let mesh = MeshLayer {
            name: "buildings".into(),
            bounds,
            positions: positions.clone(),
            normals: Some(vec![oct_encode([0.0, 1.0, 0.0]); 4]),
            uvs: Some(UvSet::from_f32(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]])),
            colors: Some(vec![[255, 0, 0, 255]; 4]),
            feature_ids: Some(vec![0, 0, 1, 1]),
            indices: vec![0, 1, 2, 0, 2, 3],
            groups: vec![Group { start: 0, count: 3, material: 0 }, Group { start: 3, count: 3, material: 1 }],
            materials: vec![
                Material { name: "stone".into(), base_color_tex: Some(0), ..Default::default() },
                Material { name: "glass".into(), alpha_mode: AlphaMode::Blend, base_color: [0.5, 0.7, 0.9, 0.4], ..Default::default() },
            ],
            textures: vec![Texture { mime: "image/png".into(), data: vec![137, 80, 78, 71], wrap: [10497, 33071] }],
            features: FeatureTable {
                count: 2,
                columns: vec![
                    Column { name: "kind".into(), values: ColumnValues::Str(vec![Some("tower".into()), None]) },
                    Column { name: "height".into(), values: ColumnValues::F64(vec![Some(42.5), Some(7.0)]) },
                    Column { name: "levels".into(), values: ColumnValues::I64(vec![Some(12), Some(-2)]) },
                    Column { name: "mosque".into(), values: ColumnValues::Bool(vec![Some(false), Some(true)]) },
                ],
            },
        };
        let points = PointLayer {
            name: "lidar".into(),
            bounds,
            positions,
            classification: Some(vec![2, 2, 6, 5]),
            intensity: Some(vec![100, 65535, 0, 7]),
            colors: Some(vec![[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]),
        };
        Tile { layers: vec![Layer::Mesh(mesh), Layer::Points(points)], engineering: None }
    }

    #[test]
    fn tile_round_trips_uncompressed() {
        let tile = sample_tile();
        assert_eq!(decode_tile(&encode_uncompressed(&tile)).unwrap(), tile);
    }

    #[test]
    fn decodes_tiles_written_before_engineering_trailer() {
        // Older writers ended the body right after the layers (no metadata flag byte).
        let tile = sample_tile();
        let mut bytes = encode_uncompressed(&tile);
        assert_eq!(bytes.pop(), Some(0), "trailer is the 'no metadata' flag");
        let body_len = (bytes.len() - 12) as u32;
        bytes[8..12].copy_from_slice(&body_len.to_le_bytes());
        assert_eq!(decode_tile(&bytes).unwrap(), tile);
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(decode_tile(b"nope").unwrap_err(), Error::BadMagic);
        let mut bytes = encode_uncompressed(&sample_tile());
        bytes.truncate(bytes.len() - 3);
        assert!(decode_tile(&bytes).is_err());
        let mut bytes = encode_uncompressed(&sample_tile());
        bytes[4] = 99;
        assert_eq!(decode_tile(&bytes).unwrap_err(), Error::UnsupportedVersion(99));
    }

    #[test]
    fn corrupt_bodies_never_panic() {
        let good = encode_uncompressed(&sample_tile());
        for i in 12..good.len() {
            for v in [0u8, 0xff, 0x80] {
                let mut b = good.clone();
                b[i] = v;
                let _ = decode_tile(&b);
            }
        }
    }
}
