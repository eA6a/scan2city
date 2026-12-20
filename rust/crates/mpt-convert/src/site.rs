//! Baked OpenStreetMap site (public/sites/<id>.json, made by `npm run site:fetch`) -> city-context
//! tile: extruded buildings with roofs (one pickable feature each, with its height), road ribbons
//! with round joints, greens and water. Geometry is built once here instead of on every page load.

use crate::mesh::MeshData;
use crate::out::{file_size, Output};
use anyhow::{Context, Result};
use mpt_format::tileset::*;
use mpt_format::*;
use serde::Deserialize;
use std::path::Path;

type XZ = [f64; 2];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    pub id: String,
    pub lat: f64,
    pub lon: f64,
    pub rotation: f64,
    pub cell_meters: f64,
    pub buildings: Vec<SiteBuilding>,
    pub roads: Vec<SiteRoad>,
    #[serde(default)]
    pub greens: Vec<Vec<XZ>>,
    #[serde(default)]
    pub water: Vec<Vec<XZ>>,
}

#[derive(Deserialize)]
pub struct SiteBuilding {
    pub h: f64,
    pub pts: Vec<XZ>,
}

#[derive(Deserialize)]
pub struct SiteRoad {
    pub w: f64,
    pub major: bool,
    pub pts: Vec<XZ>,
}

fn hex(c: &str) -> [f32; 4] {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0xffffff);
    let lin = |b: u32| {
        let s = b as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    [lin(v >> 16 & 255), lin(v >> 8 & 255), lin(v & 255), 1.0]
}

fn srgb8(c: &str) -> [u8; 4] {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0xffffff);
    [(v >> 16 & 255) as u8, (v >> 8 & 255) as u8, (v & 255) as u8, 255]
}

fn area2(p: &[XZ]) -> f64 {
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

/// Add a flat triangle facing +y (or -y when `down`).
fn flat_tri(pos: &mut Vec<[f64; 3]>, idx: &mut Vec<u32>, a: [f64; 3], b: [f64; 3], c: [f64; 3]) {
    let ny = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
    let base = pos.len() as u32;
    if ny >= 0.0 {
        pos.extend_from_slice(&[a, b, c]);
    } else {
        pos.extend_from_slice(&[a, c, b]);
    }
    idx.extend_from_slice(&[base, base + 1, base + 2]);
}

fn polygon(pos: &mut Vec<[f64; 3]>, idx: &mut Vec<u32>, ring: &[XZ], y: f64) {
    if ring.len() < 3 {
        return;
    }
    let flat: Vec<f64> = ring.iter().flatten().copied().collect();
    let Ok(tris) = earcutr::earcut(&flat, &[], 2) else {
        return;
    };
    for t in tris.chunks_exact(3) {
        let p = |i: usize| [ring[i][0], y, ring[i][1]];
        flat_tri(pos, idx, p(t[0]), p(t[1]), p(t[2]));
    }
}

fn ribbon(pos: &mut Vec<[f64; 3]>, idx: &mut Vec<u32>, pts: &[XZ], width: f64, y: f64) {
    let half = width / 2.0;
    for s in pts.windows(2) {
        let ([x0, z0], [x1, z1]) = (s[0], s[1]);
        let len = (x1 - x0).hypot(z1 - z0);
        if len == 0.0 {
            continue;
        }
        let (nx, nz) = (-(z1 - z0) / len * half, (x1 - x0) / len * half);
        let a = [x0 + nx, y, z0 + nz];
        let b = [x1 + nx, y, z1 + nz];
        let c = [x1 - nx, y, z1 - nz];
        let d = [x0 - nx, y, z0 - nz];
        flat_tri(pos, idx, a, b, c);
        flat_tri(pos, idx, a, c, d);
    }
    // round joints so corners don't gap
    for &[x, z] in pts {
        for k in 0..8 {
            let (t0, t1) = (k as f64 / 8.0 * std::f64::consts::TAU, (k + 1) as f64 / 8.0 * std::f64::consts::TAU);
            flat_tri(pos, idx, [x, y, z], [x + t0.cos() * half, y, z + t0.sin() * half], [x + t1.cos() * half, y, z + t1.sin() * half]);
        }
    }
}

pub fn site_tile(site: &Site) -> Tile {
    let cm = site.cell_meters.max(0.1);
    // buildings: white massing model, one feature per building
    let (wall, tall, roof) = (srgb8("#efe6d8"), srgb8("#e6dccb"), srgb8("#f8f3ea"));
    let mut bm = MeshData { materials: vec![Material { name: "massing".into(), roughness: 0.9, double_sided: true, ..Default::default() }], ..Default::default() };
    let mut heights = Vec::new();
    for b in &site.buildings {
        if b.pts.len() < 3 {
            continue;
        }
        let mut ring = b.pts.clone();
        if ring.first() == ring.last() {
            ring.pop();
        }
        if ring.len() < 3 {
            continue;
        }
        if area2(&ring) > 0.0 {
            ring.reverse();
        }
        let h = b.h.max(1.0);
        let wc = if h > 3.0 * cm { tall } else { wall };
        let mut pos = Vec::new();
        let mut idx = Vec::new();
        let mut col = Vec::new();
        for i in 0..ring.len() {
            let ([x0, z0], [x1, z1]) = (ring[i], ring[(i + 1) % ring.len()]);
            let base = pos.len() as u32;
            pos.extend_from_slice(&[[x0, 0.0, z0], [x1, 0.0, z1], [x1, h, z1], [x0, h, z0]]);
            col.extend_from_slice(&[wc; 4]);
            idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let before = pos.len();
        polygon(&mut pos, &mut idx, &ring, h);
        col.extend(std::iter::repeat(roof).take(pos.len() - before));
        // flat-shaded look: per-face normals (walls and roofs do not share vertices)
        let nrm = face_normals(&pos, &idx);
        let fid = heights.len() as u32;
        heights.push(Some(h));
        bm.push(0, &pos, Some(&nrm), None, Some(&col), Some(fid), &idx);
    }
    bm.features = FeatureTable {
        count: heights.len(),
        columns: vec![
            Column { name: "height".into(), values: ColumnValues::F64(heights.clone()) },
            Column { name: "class".into(), values: ColumnValues::Str(vec![Some("building".into()); heights.len()]) },
        ],
    };

    // ground: casing, roads, major roads, greens, water as draw groups of one layer
    let mats = vec![
        Material { name: "sidewalk".into(), base_color: hex("#e6d8c0"), double_sided: true, ..Default::default() },
        Material { name: "road".into(), base_color: hex("#a39b92"), double_sided: true, ..Default::default() },
        Material { name: "asphalt".into(), base_color: hex("#857d75"), double_sided: true, ..Default::default() },
        Material { name: "grass".into(), base_color: hex("#a9c77f"), double_sided: true, ..Default::default() },
        Material { name: "water".into(), base_color: hex("#6fd3d6"), roughness: 0.2, double_sided: true, ..Default::default() },
    ];
    let mut gm = MeshData { materials: mats, ..Default::default() };
    let up = [0f32, 1.0, 0.0];
    let add = |gm: &mut MeshData, mat: u32, pos: Vec<[f64; 3]>, idx: Vec<u32>| {
        if !idx.is_empty() {
            let n = vec![up; pos.len()];
            gm.push(mat, &pos, Some(&n), None, None, None, &idx);
        }
    };
    let (mut p, mut i) = (Vec::new(), Vec::new());
    for r in &site.roads {
        ribbon(&mut p, &mut i, &r.pts, r.w + 5.0, 0.004 * cm);
    }
    add(&mut gm, 0, std::mem::take(&mut p), std::mem::take(&mut i));
    for r in site.roads.iter().filter(|r| !r.major) {
        ribbon(&mut p, &mut i, &r.pts, r.w, 0.012 * cm);
    }
    add(&mut gm, 1, std::mem::take(&mut p), std::mem::take(&mut i));
    for r in site.roads.iter().filter(|r| r.major) {
        ribbon(&mut p, &mut i, &r.pts, r.w, 0.016 * cm);
    }
    add(&mut gm, 2, std::mem::take(&mut p), std::mem::take(&mut i));
    for g in &site.greens {
        polygon(&mut p, &mut i, g, 0.008 * cm);
    }
    add(&mut gm, 3, std::mem::take(&mut p), std::mem::take(&mut i));
    for w in &site.water {
        polygon(&mut p, &mut i, w, 0.01 * cm);
    }
    add(&mut gm, 4, std::mem::take(&mut p), std::mem::take(&mut i));

    let mut layers = Vec::new();
    if bm.triangles() > 0 {
        layers.push(Layer::Mesh(bm.to_layer("buildings")));
    }
    if gm.triangles() > 0 {
        layers.push(Layer::Mesh(gm.to_layer("ground")));
    }
    Tile { layers, engineering: None }
}

fn face_normals(pos: &[[f64; 3]], idx: &[u32]) -> Vec<[f32; 3]> {
    let mut n = vec![[0f32, 1.0, 0.0]; pos.len()];
    for t in idx.chunks_exact(3) {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        let f = crate::mesh::normalize(crate::mesh::cross(crate::mesh::sub(pos[b], pos[a]), crate::mesh::sub(pos[c], pos[a])));
        for v in [a, b, c] {
            n[v] = f;
        }
    }
    n
}

pub fn run(path: &Path, out: Output) -> Result<Tileset> {
    let site: Site = serde_json::from_slice(&std::fs::read(path).with_context(|| format!("reading {}", path.display()))?).context("not a baked site JSON")?;
    let tile = site_tile(&site);
    let mut bounds = Bounds::EMPTY;
    for l in &tile.layers {
        if let Layer::Mesh(m) = l {
            bounds.union(&m.bounds);
        }
    }
    let content = out.write("site", &tile)?;
    let root = TileNode { bounds, error: 0.0, refine: Refine::Add, content: Some(content), children: vec![] };
    let crs = Crs { origin: Some(GeoOrigin { lat: site.lat, lon: site.lon, h: 0.0 }), projected: None, rotation: site.rotation };
    out.finish(&site.id, "city", crs, root, file_size(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_city_layers_with_features() {
        let site: Site = serde_json::from_value(serde_json::json!({
            "id": "t", "lat": 24.8, "lon": 46.6, "rotation": 0, "cellMeters": 10,
            "buildings": [{"h": 12, "pts": [[0,0],[10,0],[10,8],[0,8]]}, {"h": 4, "pts": [[20,0],[30,0],[25,9]]}],
            "roads": [{"w": 9, "major": false, "pts": [[-50,20],[50,20],[60,40]]}, {"w": 20, "major": true, "pts": [[-50,-30],[50,-30]]}],
            "greens": [[[40,40],[60,40],[60,60],[40,60]]], "water": []
        }))
        .unwrap();
        let t = site_tile(&site);
        let Layer::Mesh(b) = &t.layers[0] else { panic!() };
        assert_eq!(b.features.count, 2);
        assert!((b.bounds.max[1] - 12.0).abs() < 1e-9);
        // 4 walls + 2 roof tris, 3 walls + 1 roof tri
        assert_eq!(b.indices.len() / 3, 4 * 2 + 2 + 3 * 2 + 1);
        let Layer::Mesh(g) = &t.layers[1] else { panic!() };
        assert_eq!(g.groups.len(), 4); // casing, road, asphalt, grass (no water)
    }
}
