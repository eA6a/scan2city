//! Ray picking against decoded tiles: which feature (building, unit, exhibit) is under a tap.
//! Rays are in tileset-local metres; native hosts unproject the tap with the inverse MVP.

use crate::math::{invert, ray_box, transform_point, Mat4};
use mpt_format::{Layer, Tile};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Index of the layer in the tile.
    pub layer: u32,
    /// Feature id (row in the layer's feature table), or `u32::MAX` when the layer has none.
    pub feature: u32,
    /// First index of the hit triangle.
    pub triangle: u32,
    /// Distance along the ray (in units of `dir`).
    pub t: f64,
}

/// Nearest triangle hit in a tile.
pub fn pick_tile(tile: &Tile, origin: [f64; 3], dir: [f64; 3]) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for (li, layer) in tile.layers.iter().enumerate() {
        let Layer::Mesh(m) = layer else { continue };
        let Some(entry) = ray_box(&m.bounds, origin, dir) else { continue };
        if best.is_some_and(|b| entry > b.t) {
            continue;
        }
        let v = |i: u32| m.bounds.dequantize(m.positions[i as usize]);
        for (tri, idx) in m.indices.chunks_exact(3).enumerate() {
            if let Some(t) = ray_triangle(origin, dir, v(idx[0]), v(idx[1]), v(idx[2])) {
                if best.map_or(true, |b| t < b.t) {
                    let feature = m.feature_ids.as_ref().and_then(|f| f.get(idx[0] as usize).copied()).unwrap_or(u32::MAX);
                    best = Some(Hit { layer: li as u32, feature, triangle: (tri * 3) as u32, t });
                }
            }
        }
    }
    best
}

/// Möller-Trumbore, double-sided.
pub fn ray_triangle(o: [f64; 3], d: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Option<f64> {
    let sub = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let cross = |p: [f64; 3], q: [f64; 3]| [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let (e1, e2) = (sub(b, a), sub(c, a));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, a);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = dot(e2, q) * inv;
    (t > 1e-9).then_some(t)
}

/// A ray through a screen point (normalised device x, y in -1..1) in the frame of `mvp`.
pub fn ray_from_ndc(mvp: &Mat4, ndc_x: f64, ndc_y: f64) -> Option<([f64; 3], [f64; 3])> {
    let inv = invert(mvp)?;
    let unproject = |z: f64| {
        let p = transform_point(&inv, [ndc_x, ndc_y, z]);
        [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
    };
    let (near, far) = (unproject(-1.0), unproject(1.0));
    let d = [far[0] - near[0], far[1] - near[1], far[2] - near[2]];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (l > 0.0 && l.is_finite()).then(|| (near, [d[0] / l, d[1] / l, d[2] / l]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mpt_format::*;

    fn quad_tile() -> Tile {
        let bounds = Bounds { min: [0.0, 0.0, 0.0], max: [10.0, 10.0, 0.0] };
        let pos = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]];
        Tile {
            layers: vec![Layer::Mesh(MeshLayer {
                name: "quad".into(),
                bounds,
                positions: pos.iter().map(|p| bounds.quantize(*p)).collect(),
                normals: None,
                uvs: None,
                colors: None,
                feature_ids: Some(vec![7, 7, 9, 9]),
                indices: vec![0, 1, 2, 0, 2, 3],
                groups: vec![],
                materials: vec![],
                textures: vec![],
                features: FeatureTable { count: 10, columns: vec![] },
            })],
            engineering: None,
        }
    }

    #[test]
    fn picks_the_feature_under_the_ray() {
        let hit = pick_tile(&quad_tile(), [8.0, 2.0, 5.0], [0.0, 0.0, -1.0]).unwrap();
        assert_eq!(hit.layer, 0);
        assert_eq!(hit.triangle, 0);
        assert_eq!(hit.feature, 7);
        assert!((hit.t - 5.0).abs() < 1e-9);
        assert!(pick_tile(&quad_tile(), [20.0, 2.0, 5.0], [0.0, 0.0, -1.0]).is_none());
    }
}
