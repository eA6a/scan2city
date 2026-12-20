//! Float mesh assembly -> optimised, quantised MPT3D mesh layers (and simplified LODs).

use mpt_format::*;
use std::collections::HashMap;

/// A triangle mesh in float precision, grouped by material, before quantisation.
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub pos: Vec<[f64; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Option<Vec<[f32; 2]>>,
    pub col: Option<Vec<[u8; 4]>>,
    pub fid: Option<Vec<u32>>,
    /// (material index, triangle indices into the vertex arrays)
    pub groups: Vec<(u32, Vec<u32>)>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    pub features: FeatureTable,
}

impl MeshData {
    pub fn triangles(&self) -> usize {
        self.groups.iter().map(|(_, g)| g.len() / 3).sum()
    }

    pub fn bounds(&self) -> Bounds {
        let mut b = Bounds::EMPTY;
        for (_, g) in &self.groups {
            for &i in g {
                b.add(self.pos[i as usize]);
            }
        }
        b
    }

    /// Append a triangle soup / indexed primitive with a material.
    pub fn push(&mut self, material: u32, pos: &[[f64; 3]], nrm: Option<&[[f32; 3]]>, uv: Option<&[[f32; 2]]>, col: Option<&[[u8; 4]]>, fid: Option<u32>, indices: &[u32]) {
        let base = self.pos.len() as u32;
        let n = pos.len();
        self.pos.extend_from_slice(pos);
        match nrm {
            Some(v) => self.nrm.extend_from_slice(v),
            None => self.nrm.extend(smooth_normals(pos, indices)),
        }
        if uv.is_some() || self.uv.is_some() {
            let dst = self.uv.get_or_insert_with(|| vec![[0.0; 2]; base as usize]);
            match uv {
                Some(v) => dst.extend_from_slice(v),
                None => dst.extend(std::iter::repeat([0.0; 2]).take(n)),
            }
        }
        if col.is_some() || self.col.is_some() {
            let dst = self.col.get_or_insert_with(|| vec![[255; 4]; base as usize]);
            match col {
                Some(v) => dst.extend_from_slice(v),
                None => dst.extend(std::iter::repeat([255; 4]).take(n)),
            }
        }
        if fid.is_some() || self.fid.is_some() {
            let dst = self.fid.get_or_insert_with(|| vec![0; base as usize]);
            dst.extend(std::iter::repeat(fid.unwrap_or(0)).take(n));
        }
        let idx: Vec<u32> = indices.iter().map(|i| i + base).collect();
        match self.groups.iter_mut().find(|(m, _)| *m == material) {
            Some((_, g)) => g.extend(idx),
            None => self.groups.push((material, idx)),
        }
    }

    /// Quantise, weld identical vertices, optimise for the GPU vertex cache and order vertices by
    /// first use (which also makes the index stream almost free to store).
    pub fn to_layer(&self, name: &str) -> MeshLayer {
        let mut bounds = self.bounds();
        if bounds.is_empty() {
            bounds = Bounds { min: [0.0; 3], max: [0.0; 3] };
        }
        let uvset = self.uv.as_ref().map(|u| UvSet::from_f32(u));
        // weld
        let mut map: HashMap<([u16; 3], [u8; 2], [u16; 2], [u8; 4], u32), u32> = HashMap::new();
        let mut remap = vec![u32::MAX; self.pos.len()];
        let mut src_of: Vec<u32> = Vec::new();
        let mut groups: Vec<(u32, Vec<u32>)> = Vec::new();
        for (mat, g) in &self.groups {
            let mut out = Vec::with_capacity(g.len());
            for tri in g.chunks_exact(3) {
                let t: [u32; 3] = std::array::from_fn(|k| {
                    let i = tri[k] as usize;
                    if remap[i] == u32::MAX {
                        let key = (
                            bounds.quantize(self.pos[i]),
                            oct_encode(self.nrm[i]),
                            uvset.as_ref().map_or([0; 2], |u| u.data[i]),
                            self.col.as_ref().map_or([0; 4], |c| c[i]),
                            self.fid.as_ref().map_or(0, |f| f[i]),
                        );
                        remap[i] = *map.entry(key).or_insert_with(|| {
                            src_of.push(i as u32);
                            src_of.len() as u32 - 1
                        });
                    }
                    remap[i]
                });
                // drop triangles that collapsed in quantisation
                if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                    out.extend_from_slice(&t);
                }
            }
            if !out.is_empty() {
                groups.push((*mat, out));
            }
        }
        let welded = src_of.len();
        // vertex cache order per material group, then one index buffer with draw ranges
        let mut indices = Vec::new();
        let mut ranges = Vec::new();
        for (mat, g) in &groups {
            let opt = meshopt::optimize_vertex_cache(g, welded);
            ranges.push(Group { start: indices.len() as u32, count: opt.len() as u32, material: *mat });
            indices.extend(opt);
        }
        // first-use vertex order
        let mut order = vec![u32::MAX; welded];
        let mut next = 0u32;
        for i in indices.iter_mut() {
            let o = &mut order[*i as usize];
            if *o == u32::MAX {
                *o = next;
                next += 1;
            }
            *i = *o;
        }
        let mut src = vec![0u32; next as usize];
        for (w, &o) in order.iter().enumerate() {
            if o != u32::MAX {
                src[o as usize] = src_of[w];
            }
        }
        let positions = src.iter().map(|&i| bounds.quantize(self.pos[i as usize])).collect();
        let normals = Some(src.iter().map(|&i| oct_encode(self.nrm[i as usize])).collect());
        let uvs = uvset.map(|u| UvSet { min: u.min, max: u.max, data: src.iter().map(|&i| u.data[i as usize]).collect() });
        let colors = self.col.as_ref().map(|c| src.iter().map(|&i| c[i as usize]).collect());
        let feature_ids = self.fid.as_ref().map(|f| src.iter().map(|&i| f[i as usize]).collect());
        let mut materials = self.materials.clone();
        if materials.is_empty() {
            materials.push(Material::default());
        }
        MeshLayer {
            name: name.into(),
            bounds,
            positions,
            normals,
            uvs,
            colors,
            feature_ids,
            indices,
            groups: ranges,
            materials,
            textures: self.textures.clone(),
            features: self.features.clone(),
        }
    }

    /// Simplified copy keeping about `ratio` of the triangles; returns it with its error in metres.
    pub fn simplified(&self, ratio: f32) -> (MeshData, f64) {
        let verts: Vec<[f32; 3]> = self.pos.iter().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
        let scale = meshopt::simplify_scale_decoder(&verts) as f64;
        let mut worst = 0f32;
        let mut out = self.clone();
        for (_, g) in out.groups.iter_mut() {
            let target = ((g.len() / 3) as f32 * ratio) as usize * 3;
            let mut err = 0f32;
            let s = meshopt::simplify_decoder(g, &verts, target.max(3), 0.05, meshopt::SimplifyOptions::None, Some(&mut err));
            worst = worst.max(err);
            *g = s;
        }
        out.groups.retain(|(_, g)| !g.is_empty());
        (out, worst as f64 * scale)
    }
}

pub fn smooth_normals(pos: &[[f64; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut n = vec![[0f64; 3]; pos.len()];
    for t in indices.chunks_exact(3) {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        let u = sub(pos[b], pos[a]);
        let v = sub(pos[c], pos[a]);
        let f = cross(u, v);
        for i in [a, b, c] {
            for k in 0..3 {
                n[i][k] += f[k];
            }
        }
    }
    n.iter()
        .map(|v| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if l > 0.0 {
                [(v[0] / l) as f32, (v[1] / l) as f32, (v[2] / l) as f32]
            } else {
                [0.0, 1.0, 0.0]
            }
        })
        .collect()
}

pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn normalize(v: [f64; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 {
        [(v[0] / l) as f32, (v[1] / l) as f32, (v[2] / l) as f32]
    } else {
        [0.0, 1.0, 0.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(n: usize) -> MeshData {
        let mut m = MeshData::default();
        let mut pos = Vec::new();
        let mut idx = Vec::new();
        for z in 0..=n {
            for x in 0..=n {
                pos.push([x as f64, ((x * z) as f64 * 0.01).sin(), z as f64]);
            }
        }
        let w = n as u32 + 1;
        for z in 0..n as u32 {
            for x in 0..n as u32 {
                let a = z * w + x;
                idx.extend_from_slice(&[a, a + w, a + 1, a + 1, a + w, a + w + 1]);
            }
        }
        m.push(0, &pos, None, None, None, Some(0), &idx);
        m.features = FeatureTable { count: 1, columns: vec![] };
        m
    }

    #[test]
    fn layer_is_welded_and_in_first_use_order() {
        let m = grid(20);
        let layer = m.to_layer("t");
        assert_eq!(layer.positions.len(), 21 * 21);
        assert_eq!(layer.indices.len(), 20 * 20 * 6);
        let mut high = 0;
        for &i in &layer.indices {
            assert!(i <= high);
            if i == high {
                high += 1;
            }
        }
    }

    #[test]
    fn simplification_reduces_triangles() {
        let m = grid(40);
        let (s, err) = m.simplified(0.25);
        assert!(s.triangles() < m.triangles() / 2, "{} vs {}", s.triangles(), m.triangles());
        assert!(err >= 0.0);
    }
}
