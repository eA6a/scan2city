//! Shared types for rendering

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

/// Uniform buffer for camera and global state
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub view_proj: [[f32; 4]; 4],
    pub screen_size: [f32; 2],
    pub _padding: [f32; 2],
    pub light_dir: [f32; 3],
    pub _pad0: f32,
    pub light_color: [f32; 3],
    pub _pad1: f32,
    pub ambient_color: [f32; 3],
    pub ambient_intensity: f32,
    pub fog_color: [f32; 3],
    pub fog_start: f32,
    pub fog_end: f32,
    pub shadow_cascade_splits: [f32; 4],
    pub shadow_bias: f32,
    pub shadow_normal_bias: f32,
    pub _pad2: [f32; 2],
}

impl Uniforms {
    pub fn new() -> Self {
        let light_dir = Vec3::new(0.5, -1.0, 0.3).normalize();
        Self {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            screen_size: [1920.0, 1080.0],
            _padding: [0.0, 0.0],
            light_dir: light_dir.to_array(),
            _pad0: 0.0,
            light_color: [1.0, 1.0, 1.0],
            _pad1: 0.0,
            ambient_color: [0.3, 0.3, 0.35],
            ambient_intensity: 0.5,
            fog_color: [0.5, 0.55, 0.6],
            fog_start: 100.0,
            fog_end: 10000.0,
            shadow_cascade_splits: [10.0, 50.0, 200.0, 1000.0],
            shadow_bias: 0.005,
            shadow_normal_bias: 0.01,
            _pad2: [0.0, 0.0],
        }
    }
    
    pub fn update_camera(&mut self, view: Mat4, proj: Mat4, _camera_pos: Vec3) {
        self.view_proj = (proj * view).to_cols_array_2d();
    }
    
    pub fn set_light(&mut self, light_dir: Vec3, light_color: Vec3) {
        self.light_dir = light_dir.normalize().to_array();
        self.light_color = light_color.to_array();
    }
}

impl Default for Uniforms {
    fn default() -> Self {
        Self::new()
    }
}

/// Light uniform for PBR rendering
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightUniform {
    pub position: [f32; 3],
    pub light_type: u32, // 0=directional, 1=point, 2=spot
    pub color: [f32; 3],
    pub intensity: f32,
    pub direction: [f32; 3],
    pub range: f32,
    pub inner_cone_angle: f32,
    pub outer_cone_angle: f32,
    pub cast_shadow: u32,
    pub shadow_map_index: u32,
    pub _pad: [f32; 2],
}

impl LightUniform {
    pub fn directional(direction: Vec3, color: Vec3, intensity: f32) -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            light_type: 0,
            color: color.into(),
            intensity,
            direction: direction.into(),
            range: 0.0,
            inner_cone_angle: 0.0,
            outer_cone_angle: 0.0,
            cast_shadow: 1,
            shadow_map_index: 0,
            _pad: [0.0, 0.0],
        }
    }

    pub fn point(position: Vec3, color: Vec3, intensity: f32, range: f32) -> Self {
        Self {
            position: position.into(),
            light_type: 1,
            color: color.into(),
            intensity,
            direction: [0.0, -1.0, 0.0],
            range,
            inner_cone_angle: 0.0,
            outer_cone_angle: 0.0,
            cast_shadow: 1,
            shadow_map_index: 0,
            _pad: [0.0, 0.0],
        }
    }

    pub fn spot(position: Vec3, direction: Vec3, color: Vec3, intensity: f32, range: f32, inner: f32, outer: f32) -> Self {
        Self {
            position: position.into(),
            light_type: 2,
            color: color.into(),
            intensity,
            direction: direction.into(),
            range,
            inner_cone_angle: inner,
            outer_cone_angle: outer,
            cast_shadow: 1,
            shadow_map_index: 0,
            _pad: [0.0, 0.0],
        }
    }
}

/// Instance data for GPU instancing
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceData {
    pub model: [[f32; 4]; 4],
    pub normal_matrix: [[f32; 3]; 3],
    pub color: [f32; 4],
    pub feature_id: u32,
}

impl InstanceData {
    pub fn new(transform: Mat4, color: [f32; 4], feature_id: u32, layer_id: u32, cast_shadow: bool, receive_shadow: bool) -> Self {
        let normal_matrix = transform.inverse().transpose();
        let normal_3x3 = [
            [normal_matrix.x_axis.x, normal_matrix.x_axis.y, normal_matrix.x_axis.z],
            [normal_matrix.y_axis.x, normal_matrix.y_axis.y, normal_matrix.y_axis.z],
            [normal_matrix.z_axis.x, normal_matrix.z_axis.y, normal_matrix.z_axis.z],
        ];
        
        Self {
            model: transform.to_cols_array_2d(),
            normal_matrix: normal_3x3,
            color,
            feature_id,
        }
    }
    
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        use std::mem;
        wgpu::VertexBufferLayout {
            array_stride: mem::size_of::<InstanceData>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                // model matrix (mat4x4) - 4 vec4 attributes
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 7,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 4]>() as wgpu::BufferAddress,
                    shader_location: 8,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 4]>() * 2) as wgpu::BufferAddress,
                    shader_location: 9,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 4]>() * 3) as wgpu::BufferAddress,
                    shader_location: 10,
                    format: wgpu::VertexFormat::Float32x4,
                },
                // normal_matrix (mat3x3) - 3 vec3 attributes
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 4]>() * 4) as wgpu::BufferAddress,
                    shader_location: 11,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 4]>() * 4 + mem::size_of::<[f32; 3]>()) as wgpu::BufferAddress,
                    shader_location: 12,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 4]>() * 4 + mem::size_of::<[f32; 3]>() * 2) as wgpu::BufferAddress,
                    shader_location: 13,
                    format: wgpu::VertexFormat::Float32x3,
                },
                // color
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 4]>() * 4 + mem::size_of::<[f32; 3]>() * 3) as wgpu::BufferAddress,
                    shader_location: 14,
                    format: wgpu::VertexFormat::Float32x4,
                },
                // feature_id
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 4]>() * 4 + mem::size_of::<[f32; 3]>() * 3 + mem::size_of::<[f32; 4]>()) as wgpu::BufferAddress,
                    shader_location: 15,
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        }
    }
}

/// Material data for GPU
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuMaterial {
    pub base_color: [f32; 4],
    pub metallic_roughness: [f32; 2],
    pub emissive: [f32; 3],
    pub _pad0: f32,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha_mode: u32, // 0=opaque, 1=mask, 2=blend
    pub alpha_cutoff: f32,
    pub double_sided: u32,
    pub has_base_color_texture: u32,
    pub has_normal_texture: u32,
    pub has_metallic_roughness_texture: u32,
    pub has_occlusion_texture: u32,
    pub has_emissive_texture: u32,
    pub _pad1: [f32; 3],
}

impl Default for GpuMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic_roughness: [0.0, 0.5],
            emissive: [0.0, 0.0, 0.0],
            _pad0: 0.0,
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: 0,
            alpha_cutoff: 0.5,
            double_sided: 0,
            has_base_color_texture: 0,
            has_normal_texture: 0,
            has_metallic_roughness_texture: 0,
            has_occlusion_texture: 0,
            has_emissive_texture: 0,
            _pad1: [0.0, 0.0, 0.0],
        }
    }
}

/// Draw command for indirect rendering
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DrawCommand {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    pub base_instance: u32,
}

/// Frustum planes for culling
#[derive(Debug, Clone, Copy)]
pub struct Frustum {
    pub planes: [[f32; 4]; 6], // left, right, bottom, top, near, far
}

impl Frustum {
    pub fn from_view_proj(view_proj: glam::Mat4) -> Self {
        let normalize = |v: [f32; 4]| {
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if len > 0.0 {
                [v[0] / len, v[1] / len, v[2] / len, v[3] / len]
            } else {
                v
            }
        };
        
        let m = view_proj.to_cols_array_2d();
        
        Self {
            planes: [
                // left
                normalize([
                    m[0][3] + m[0][0],
                    m[1][3] + m[1][0],
                    m[2][3] + m[2][0],
                    m[3][3] + m[3][0],
                ]),
                // right
                normalize([
                    m[0][3] - m[0][0],
                    m[1][3] - m[1][0],
                    m[2][3] - m[2][0],
                    m[3][3] - m[3][0],
                ]),
                // bottom
                normalize([
                    m[0][3] + m[0][1],
                    m[1][3] + m[1][1],
                    m[2][3] + m[2][1],
                    m[3][3] + m[3][1],
                ]),
                // top
                normalize([
                    m[0][3] - m[0][1],
                    m[1][3] - m[1][1],
                    m[2][3] - m[2][1],
                    m[3][3] - m[3][1],
                ]),
                // near
                normalize([
                    m[0][3] + m[0][2],
                    m[1][3] + m[1][2],
                    m[2][3] + m[2][2],
                    m[3][3] + m[3][2],
                ]),
                // far
                normalize([
                    m[0][3] - m[0][2],
                    m[1][3] - m[1][2],
                    m[2][3] - m[2][2],
                    m[3][3] - m[3][2],
                ]),
            ],
        }
    }
    
    pub fn contains_box(&self, bounds: &crate::renderable::BoundingBox) -> bool {
        for plane in &self.planes {
            let normal = [plane[0], plane[1], plane[2]];

            let p = [
                if normal[0] >= 0.0 { bounds.max[0] } else { bounds.min[0] },
                if normal[1] >= 0.0 { bounds.max[1] } else { bounds.min[1] },
                if normal[2] >= 0.0 { bounds.max[2] } else { bounds.min[2] },
            ];

            let dot = normal[0]*p[0] + normal[1]*p[1] + normal[2]*p[2];
            if dot + plane[3] < 0.0 {
                return false;
            }
        }
        true
    }
}

/// Texture descriptor for engineering materials
#[derive(Debug, Clone)]
pub struct TextureDescriptor {
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub usage: wgpu::TextureUsages,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub dimension: wgpu::TextureDimension,
    pub data: Vec<u8>,
}

impl Default for TextureDescriptor {
    fn default() -> Self {
        Self {
            label: "Engineering Texture".to_string(),
            width: 1024,
            height: 1024,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            data: Vec::new(),
        }
    }
}

/// Octahedral normal encoding/decoding
pub fn oct_encode(n: [f32; 3]) -> [u8; 2] {
    let l1 = n[0].abs() + n[1].abs() + n[2].abs();
    if l1 == 0.0 || !l1.is_finite() {
        return [128, 255];
    }
    let (mut x, mut y) = (n[0] / l1, n[1] / l1);
    if n[2] < 0.0 {
        let (ox, oy) = (x, y);
        x = (1.0 - oy.abs()) * if ox >= 0.0 { 1.0 } else { -1.0 };
        y = (1.0 - ox.abs()) * if oy >= 0.0 { 1.0 } else { -1.0 };
    }
    let q = |v: f32| ((v * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    [q(x), q(y)]
}

pub fn oct_decode(e: [u8; 2]) -> [f32; 3] {
    let x = e[0] as f32 / 255.0 * 2.0 - 1.0;
    let y = e[1] as f32 / 255.0 * 2.0 - 1.0;
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    let x = x + if x >= 0.0 { -t } else { t };
    let y = y + if y >= 0.0 { -t } else { t };
    let l = (x * x + y * y + z * z).sqrt().max(1e-12);
    [x / l, y / l, z / l]
}

/// Sampler descriptor
#[derive(Debug, Clone)]
pub struct SamplerDescriptor {
    pub label: Option<String>,
    pub address_mode_u: wgpu::AddressMode,
    pub address_mode_v: wgpu::AddressMode,
    pub address_mode_w: wgpu::AddressMode,
    pub mag_filter: wgpu::FilterMode,
    pub min_filter: wgpu::FilterMode,
    pub mipmap_filter: wgpu::FilterMode,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub compare: Option<wgpu::CompareFunction>,
    pub anisotropy_clamp: u16,
    pub border_color: Option<wgpu::SamplerBorderColor>,
}

impl Default for SamplerDescriptor {
    fn default() -> Self {
        Self {
            label: None,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            lod_min_clamp: 0.0,
            lod_max_clamp: 100.0,
            compare: None,
            anisotropy_clamp: 16,
            border_color: None,
        }
    }
}