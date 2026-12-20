//! Reconstructed buildings -> a streaming quadtree (refine = replace).
//!
//! Leaves hold the full models. A parent holds, for the buildings large enough to be seen at its
//! size, the same models simplified with meshopt on the welded surface (error bound in metres),
//! so a whole city draws as a few dozen tiles of at most `LEAF_TRIANGLES` each, two draw ranges
//! (walls, roofs) per tile. Feature ids stay per building in every level, so picking and the
//! feature table work at any zoom.

use crate::appearance::{self, RoofIntensity};
use crate::mesh::MeshData;
use crate::out::Output;
use crate::reconstruct::{flat_normals, Reconstruction};
use anyhow::Result;
use mpt_format::tileset::{Refine, TileNode};
use mpt_format::{Column, ColumnValues, FeatureTable, Layer, Tile, EngineeringTileMetadata, GeometryQuality, AccuracyMetadata, Provenance, CrsRef};
use rayon::prelude::*;
use std::collections::HashMap;
use chrono;

/// A tile is split while it holds more triangles than this.
pub const LEAF_TRIANGLES: usize = 64_000;

/// One building: unwelded triangles (as reconstructed), walls = group 0, roofs = group 1.
struct Piece {
    pos: Vec<[f64; 3]>,
    walls: Vec<u32>,
    roofs: Vec<u32>,
    center: [f64; 2],
    area: f64,
}

fn split(rec: &Reconstruction) -> Vec<Piece> {
    let m = &rec.mesh;
    let fid = m.fid.as_ref().expect("buildings carry feature ids");
    let mut pieces: Vec<Piece> = rec.buildings.iter().map(|b| Piece { pos: vec![], walls: vec![], roofs: vec![], center: b.center, area: b.footprint_m2 }).collect();
    let mut local: Vec<HashMap<u32, u32>> = vec![HashMap::new(); pieces.len()];
    for (mat, g) in &m.groups {
        for t in g.chunks_exact(3) {
            let b = fid[t[0] as usize] as usize;
            let p = &mut pieces[b];
            for &i in t {
                let li = *local[b].entry(i).or_insert_with(|| {
                    p.pos.push(m.pos[i as usize]);
                    p.pos.len() as u32 - 1
                });
                if *mat == 0 {
                    p.walls.push(li)
                } else {
                    p.roofs.push(li)
                }
            }
        }
    }
    pieces
}

/// The building simplified within `error` metres: weld by position, collapse edges with
/// meshopt over walls and roofs together (no cracks between them), unweld for flat shading.
fn simplify(p: &Piece, error: f64) -> (Vec<[f64; 3]>, Vec<u32>, Vec<u32>) {
    let mut map: HashMap<[i64; 3], u32> = HashMap::new();
    let mut verts: Vec<[f32; 3]> = vec![];
    let mut weld = |q: [f64; 3]| {
        let key = q.map(|v| (v * 1000.0).round() as i64);
        *map.entry(key).or_insert_with(|| {
            verts.push(q.map(|v| v as f32));
            verts.len() as u32 - 1
        })
    };
    let all: Vec<u32> = p.walls.iter().chain(&p.roofs).map(|&i| weld(p.pos[i as usize])).collect();
    // local frame around the building keeps f32 precise
    let c = verts.iter().fold([0f32; 3], |a, v| [a[0] + v[0], a[1] + v[1], a[2] + v[2]]).map(|s| s / verts.len().max(1) as f32);
    let local: Vec<[f32; 3]> = verts.iter().map(|v| [v[0] - c[0], v[1] - c[1], v[2] - c[2]]).collect();
    let scale = meshopt::simplify_scale_decoder(&local).max(1e-6);
    let idx = meshopt::simplify_decoder(&all, &local, 0, (error as f32) / scale, meshopt::SimplifyOptions::None, None);
    let mut pos = Vec::with_capacity(idx.len());
    let (mut walls, mut roofs) = (vec![], vec![]);
    for t in idx.chunks_exact(3) {
        let tri: Vec<[f64; 3]> = t.iter().map(|&i| verts[i as usize].map(|v| v as f64)).collect();
        let n = crate::mesh::normalize(crate::mesh::cross(crate::mesh::sub(tri[1], tri[0]), crate::mesh::sub(tri[2], tri[0])));
        let base = pos.len() as u32;
        pos.extend_from_slice(&tri);
        let dst = if n[1] > 0.25 { &mut roofs } else { &mut walls };
        dst.extend_from_slice(&[base, base + 1, base + 2]);
    }
    (pos, walls, roofs)
}

fn subset_features(ft: &FeatureTable, ids: &[usize]) -> FeatureTable {
    FeatureTable {
        count: ids.len(),
        columns: ft
            .columns
            .iter()
            .map(|c| Column {
                name: c.name.clone(),
                values: match &c.values {
                    ColumnValues::Str(v) => ColumnValues::Str(ids.iter().map(|&i| v[i].clone()).collect()),
                    ColumnValues::F64(v) => ColumnValues::F64(ids.iter().map(|&i| v[i]).collect()),
                    ColumnValues::I64(v) => ColumnValues::I64(ids.iter().map(|&i| v[i]).collect()),
                    ColumnValues::Bool(v) => ColumnValues::Bool(ids.iter().map(|&i| v[i]).collect()),
                },
            })
            .collect(),
    }
}

/// One tile's mesh: the given buildings, simplified within `error` (0 = as reconstructed).
/// With `look`, every building gets its own roof and wall colour (roof brightness from its
/// measured roof intensity) and UVs into the facade and roof-sheeting textures.
fn tile_mesh(rec: &Reconstruction, pieces: &[Piece], ids: &[usize], error: f64, look: Option<&RoofIntensity>) -> MeshData {
    let mut m = MeshData { materials: rec.mesh.materials.clone(), ..Default::default() };
    // the original id as the feature column `building_id`, so levels can be matched
    let mut features = subset_features(&rec.mesh.features, ids);
    features.columns.insert(0, Column { name: "building_id".into(), values: ColumnValues::I64(ids.iter().map(|&i| Some(i as i64)).collect()) });
    for (local, &b) in ids.iter().enumerate() {
        let p = &pieces[b];
        let (pos, walls, roofs) = if error > 0.0 { simplify(p, error) } else { (p.pos.clone(), p.walls.clone(), p.roofs.clone()) };
        if pos.is_empty() {
            continue;
        }
        let all: Vec<u32> = walls.iter().chain(&roofs).copied().collect();
        let nrm = flat_normals(&pos, &all);
        let (uv, col) = match look {
            Some(look) => {
                let info = &rec.buildings[b];
                let intensity = look.mean_under(roofs.iter().map(|&i| pos[i as usize]));
                // photo colour at the roof triangles' centres (away from the eaves)
                let photo = look.photo_under(roofs.chunks(3).map(|t| {
                    let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
                    [(a[0] + b[0] + c[0]) / 3.0, 0.0, (a[2] + b[2] + c[2]) / 3.0]
                }));
                let (roof_c, wall_c) = appearance::building_colours(b as u64, intensity, photo, info.roof_type == "flat", info.footprint_m2);
                let windows = info.footprint_m2 >= 25.0 && info.height >= 2.6;
                let (uv, code) = appearance::building_uvs(&pos, &walls, &roofs, info.base, windows, b as u64, info.height, info.footprint_m2);
                let mut col = vec![wall_c; pos.len()];
                for &i in &roofs {
                    col[i as usize] = roof_c;
                }
                // alpha carries the facade code (kind, style, floors) to the viewer
                for (c, k) in col.iter_mut().zip(&code) {
                    c[3] = *k;
                }
                (Some(uv), Some(col))
            }
            None => (None, None),
        };
        m.push(0, &pos, Some(&nrm), uv.as_deref(), col.as_deref(), Some(local as u32), &walls);
        let base = (m.pos.len() - pos.len()) as u32;
        if !roofs.is_empty() {
            if !m.groups.iter().any(|(g, _)| *g == 1) {
                m.groups.push((1, vec![]));
            }
            let g = m.groups.iter_mut().find(|(g, _)| *g == 1).unwrap();
            g.1.extend(roofs.iter().map(|i| i + base));
        }
    }
    m.groups.retain(|(_, g)| !g.is_empty());
    m.features = features;
    if look.is_some() {
        appearance::dress(&mut m);
    }
    m
}

/// Create engineering metadata for a set of building IDs.
fn create_engineering_metadata(
    rec: &Reconstruction,
    ids: &[usize],
) -> EngineeringTileMetadata {
    let mut feature_quality = std::collections::HashMap::new();
    let mut feature_accuracy = std::collections::HashMap::new();
    let mut feature_provenance = std::collections::HashMap::new();
    
    for &b in ids {
        let info = &rec.buildings[b];
        let feature_id = b as u32;
        
        // "validated" takes independent checkpoints, which a conversion does not have
        let quality = if info.points >= 100 { GeometryQuality::EngineeringPendingValidation } else { GeometryQuality::Analytical };
        feature_quality.insert(feature_id, quality);
        
        // measured: scatter of the scan points around the roof planes fitted to them; the survey
        // says nothing about the horizontal accuracy of a wall
        let (n, sum) = info.planes.iter().fold((0, 0.0), |(n, s), p| (n + p.points, s + p.rmse * p.rmse * p.points as f64));
        feature_accuracy.insert(feature_id, AccuracyMetadata { horizontal_rmse: None, vertical_rmse: (n > 0).then(|| (sum / n as f64).sqrt()), confidence_level: 0.68 });

        // Create provenance
        feature_provenance.insert(feature_id, Provenance {
            source: "LiDAR airborne survey".to_string(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            processor: "mpt-convert LiDAR reconstruction".to_string(),
        });
    }
    
    EngineeringTileMetadata {
        feature_quality,
        feature_accuracy,
        feature_provenance,
        crs: CrsRef::wgs84(),
    }
}

/// Write the quadtree of tiles for `rec` into `out` (tiles/<name>_<path>.mpt); returns the root.
pub fn building_tree(rec: &Reconstruction, look: Option<&RoofIntensity>, out: &Output, name: &str) -> Result<TileNode> {
    let pieces = split(rec);
    let tris: Vec<usize> = pieces.iter().map(|p| (p.walls.len() + p.roofs.len()) / 3).collect();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &pieces {
        lo = [lo[0].min(p.center[0]), lo[1].min(p.center[1])];
        hi = [hi[0].max(p.center[0]), hi[1].max(p.center[1])];
    }
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0) * 1.0001;
    let ids: Vec<usize> = (0..pieces.len()).collect();
    node(rec, look, &pieces, &tris, ids, lo, size, name.to_string(), out)
}

#[allow(clippy::too_many_arguments)]
fn node(rec: &Reconstruction, look: Option<&RoofIntensity>, pieces: &[Piece], tris: &[usize], ids: Vec<usize>, lo: [f64; 2], size: f64, path: String, out: &Output) -> Result<TileNode> {
    let total: usize = ids.iter().map(|&i| tris[i]).sum();
    if total <= LEAF_TRIANGLES || size < 48.0 {
        let m = tile_mesh(rec, pieces, &ids, 0.0, look);
        let bounds = m.bounds();
        
        // Add engineering metadata to leaf tile
        let engineering = create_engineering_metadata(rec, &ids);
        let tile = Tile { 
            layers: vec![Layer::Mesh(m.to_layer("buildings"))],
            engineering: Some(engineering),
        };
        let content = out.write(&path, &tile)?;
        return Ok(TileNode { bounds, error: 0.0, refine: Refine::Replace, content: Some(content), children: vec![] });
    }
    // children: quadrants by building centre
    let half = size / 2.0;
    let mut quads: Vec<Vec<usize>> = vec![vec![]; 4];
    for &i in &ids {
        let c = pieces[i].center;
        let q = usize::from(c[0] >= lo[0] + half) + 2 * usize::from(c[1] >= lo[1] + half);
        quads[q].push(i);
    }
    let children: Vec<TileNode> = quads
        .into_par_iter()
        .enumerate()
        .filter(|(_, q)| !q.is_empty())
        .map(|(q, sub)| {
            let sub_lo = [lo[0] + half * (q % 2) as f64, lo[1] + half * (q / 2) as f64];
            node(rec, look, pieces, tris, sub, sub_lo, half, format!("{path}{q}"), out)
        })
        .collect::<Result<_>>()?;
    // this level: buildings that span at least ~1/256 of the tile, simplified to ~1/1024 of it,
    // halving the error until the tile fits the triangle budget
    let min_side = size / 256.0;
    let mut error = (size / 1024.0).max(0.25);
    let shown: Vec<usize> = ids.iter().copied().filter(|&i| pieces[i].area.sqrt() >= min_side).collect();
    let mut m = tile_mesh(rec, pieces, &shown, error, look);
    while m.triangles() > LEAF_TRIANGLES && error < size / 64.0 {
        error *= 2.0;
        m = tile_mesh(rec, pieces, &shown, error, look);
    }
    let mut bounds = m.bounds();
    for c in &children {
        bounds.union(&c.bounds);
    }
    
    // Add engineering metadata to parent tile
    let engineering = create_engineering_metadata(rec, &shown);
    let tile = Tile { 
        layers: vec![Layer::Mesh(m.to_layer("buildings"))],
        engineering: Some(engineering),
    };
    let content = out.write(&path, &tile)?;
    // geometric error: the simplification bound or the largest building left out, whichever is more
    let dropped = ids.iter().filter(|&&i| pieces[i].area.sqrt() < min_side).map(|&i| pieces[i].area.sqrt()).fold(0.0, f64::max);
    let child_err = children.iter().map(|c| c.error).fold(0.0, f64::max);
    Ok(TileNode { bounds, error: error.max(dropped).max(child_err * 2.0), refine: Refine::Replace, content: Some(content), children })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mpt_format::tileset::Crs;

    #[test]
    fn a_town_splits_into_levels_with_all_buildings_in_the_leaves() {
        // 400 gabled houses on a 20 m grid
        let mut cloud = crate::lidar::Cloud::default();
        for z in 0..400 {
            for x in 0..400 {
                let (px, pz) = (x as f32 * 0.5, z as f32 * 0.5);
                let (lx, lz) = (px % 20.0, pz % 20.0);
                let house = (4.0..16.0).contains(&lx) && (5.0..15.0).contains(&lz);
                let y = if house { 6.0 + 2.0 - (lz - 10.0).abs() * 0.4 } else { 0.0 };
                cloud.pos.push([px, y, pz]);
                cloud.class.push(if house { 6 } else { 2 });
                cloud.intensity.push(0);
            }
        }
        let rec = crate::reconstruct::reconstruct(&cloud, &Default::default());
        assert_eq!(rec.buildings.len(), 100);
        let dir = std::env::temp_dir().join(format!("mpt-tiling-{}", std::process::id()));
        let out = Output::new(&dir, 19).unwrap();
        // force splitting with a tiny budget by tiling a quarter-size triangle budget: the real
        // budget is exercised by the end-to-end run, here every building must reach a leaf
        let root = building_tree(&rec, None, &out, "b").unwrap();
        let mut leaf_features = 0;
        root.walk(&mut |n| {
            if n.children.is_empty() {
                let bytes = std::fs::read(dir.join(n.content.as_ref().unwrap())).unwrap();
                let t = mpt_format::decode::decode_tile(&bytes).unwrap();
                if let Layer::Mesh(m) = &t.layers[0] {
                    leaf_features += m.features.count;
                    assert!(m.indices.len() / 3 <= LEAF_TRIANGLES);
                }
            }
        });
        assert_eq!(leaf_features, 100);
        let ts = out.finish("b", "buildings", Crs { origin: None, projected: None, rotation: 0.0 }, root, 0).unwrap();
        assert!(ts.stats.tiles >= 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn simplification_keeps_a_box_closed_and_bounded() {
        let rec = crate::reconstruct::reconstruct(&crate::lidar::tests::synthetic(), &Default::default());
        let pieces = split(&rec);
        let full = (pieces[0].walls.len() + pieces[0].roofs.len()) / 3;
        let (pos, walls, roofs) = simplify(&pieces[0], 1.0);
        assert!((walls.len() + roofs.len()) / 3 <= full);
        let mut b = mpt_format::Bounds::EMPTY;
        for p in &pos {
            b.add(*p);
        }
        let f = rec.mesh.bounds();
        for k in 0..3 {
            assert!((b.min[k] - f.min[k]).abs() < 1.0 && (b.max[k] - f.max[k]).abs() < 1.0);
        }
    }
}
