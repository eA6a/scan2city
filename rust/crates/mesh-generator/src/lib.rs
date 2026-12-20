use serde::Serialize;

/// Indexed triangle mesh: `vertices` are xyz triples, `normals` match them one to one.
#[derive(Debug, Clone, Serialize)]
pub struct MeshResult {
    pub vertices: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u32>,
    pub vertex_count: u32,
    pub index_count: u32,
}

/// Axis-aligned box centred on the origin with flat per-face normals (24 vertices, 12 triangles,
/// counter-clockwise when seen from outside, as Three.js expects).
pub fn box_mesh(width: f32, height: f32, depth: f32) -> MeshResult {
    let (w, h, d) = (width * 0.5, height * 0.5, depth * 0.5);
    // each face: normal, then four corners counter-clockwise from outside
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        (
            [1.0, 0.0, 0.0],
            [[w, -h, d], [w, -h, -d], [w, h, -d], [w, h, d]],
        ),
        (
            [-1.0, 0.0, 0.0],
            [[-w, -h, -d], [-w, -h, d], [-w, h, d], [-w, h, -d]],
        ),
        (
            [0.0, 1.0, 0.0],
            [[-w, h, d], [w, h, d], [w, h, -d], [-w, h, -d]],
        ),
        (
            [0.0, -1.0, 0.0],
            [[-w, -h, -d], [w, -h, -d], [w, -h, d], [-w, -h, d]],
        ),
        (
            [0.0, 0.0, 1.0],
            [[-w, -h, d], [w, -h, d], [w, h, d], [-w, h, d]],
        ),
        (
            [0.0, 0.0, -1.0],
            [[w, -h, -d], [-w, -h, -d], [-w, h, -d], [w, h, -d]],
        ),
    ];
    let mut vertices = Vec::with_capacity(72);
    let mut normals = Vec::with_capacity(72);
    let mut indices = Vec::with_capacity(36);
    for (face, (normal, corners)) in faces.iter().enumerate() {
        for corner in corners {
            vertices.extend_from_slice(corner);
            normals.extend_from_slice(normal);
        }
        let base = (face * 4) as u32;
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    MeshResult {
        vertex_count: (vertices.len() / 3) as u32,
        index_count: indices.len() as u32,
        vertices,
        normals,
        indices,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(m: &MeshResult, i: u32) -> [f32; 3] {
        let i = i as usize * 3;
        [m.vertices[i], m.vertices[i + 1], m.vertices[i + 2]]
    }

    #[test]
    fn box_has_flat_faces_and_outward_winding() {
        let m = box_mesh(2.0, 4.0, 6.0);
        assert_eq!((m.vertex_count, m.index_count), (24, 36));
        assert_eq!(m.normals.len(), m.vertices.len());
        for tri in m.indices.chunks(3) {
            let (a, b, c) = (v(&m, tri[0]), v(&m, tri[1]), v(&m, tri[2]));
            let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let n = &m.normals[tri[0] as usize * 3..tri[0] as usize * 3 + 3];
            assert!(
                cross[0] * n[0] + cross[1] * n[1] + cross[2] * n[2] > 0.0,
                "triangle {tri:?} winds inward"
            );
        }
        let max_y = m.vertices.chunks(3).map(|p| p[1]).fold(f32::MIN, f32::max);
        assert_eq!(max_y, 2.0);
    }
}
