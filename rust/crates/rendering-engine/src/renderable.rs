//! Renderable types for rendering engine
//!
//! This module defines the GPU-ready vertex formats, materials, and mesh data
//! used by the rendering engine.

use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use wgpu;

/// Vertex format for engineering rendering
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, Serialize, Deserialize)]
pub struct EngineeringVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub feature_id: u32,
    pub quality: u32,
    pub layer_id: u32,
    pub _padding: u32,
}

impl EngineeringVertex {
    pub fn new(
        position: [f32; 3],
        normal: [f32; 3],
        uv: [f32; 2],
        color: [f32; 4],
        feature_id: u32,
        quality: u32,
        layer_id: u32,
    ) -> Self {
        Self {
            position,
            normal,
            uv,
            color,
            feature_id,
            quality,
            layer_id,
            _padding: 0,
        }
    }

    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        use std::mem;
        wgpu::VertexBufferLayout {
            array_stride: mem::size_of::<EngineeringVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 3]>() as wgpu::BufferAddress,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 3]>() * 2) as wgpu::BufferAddress,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 3]>() * 2 + mem::size_of::<[f32; 2]>()) as wgpu::BufferAddress,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 3]>() * 2 + mem::size_of::<[f32; 2]>() + mem::size_of::<[f32; 4]>()) as wgpu::BufferAddress,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Uint32,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 3]>() * 2 + mem::size_of::<[f32; 2]>() + mem::size_of::<[f32; 4]>() + mem::size_of::<u32>()) as wgpu::BufferAddress,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Uint32,
                },
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 3]>() * 2 + mem::size_of::<[f32; 2]>() + mem::size_of::<[f32; 4]>() + mem::size_of::<u32>() * 2) as wgpu::BufferAddress,
                    shader_location: 6,
                    format: wgpu::VertexFormat::Uint32,
                },
            ]
        }
    }
}

/// Material definition for PBR rendering
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Material {
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: "default".to_string(),
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
        }
    }
}

/// Mesh data for rendering
#[derive(Debug, Clone)]
pub struct MeshData {
    pub vertices: Vec<EngineeringVertex>,
    pub indices: Vec<u32>,
    pub material: Material,
    pub bounds: BoundingBox,
    pub feature_type: FeatureType,
}

impl MeshData {
    pub fn new(feature_type: FeatureType) -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            material: Material::default(),
            bounds: BoundingBox::new(),
            feature_type,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FeatureType {
    Building,
    Road,
    Parcel,
    Terrain,
    Pipe,
    Point,
    Vegetation,
    WaterBody,
    Other,
}

/// Bounding box for frustum culling
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl BoundingBox {
    pub fn new() -> Self {
        Self {
            min: [f32::INFINITY, f32::INFINITY, f32::INFINITY],
            max: [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY],
        }
    }

    pub fn from_min_max(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    pub fn expand(&mut self, point: [f32; 3]) {
        self.min[0] = self.min[0].min(point[0]);
        self.min[1] = self.min[1].min(point[1]);
        self.min[2] = self.min[2].min(point[2]);
        self.max[0] = self.max[0].max(point[0]);
        self.max[1] = self.max[1].max(point[1]);
        self.max[2] = self.max[2].max(point[2]);
    }

    pub fn expand_point3d(&mut self, point: &engineering_geometry::primitives::Point3D) {
        self.expand([point.x as f32, point.y as f32, point.z as f32]);
    }

    pub fn is_valid(&self) -> bool {
        self.min[0] <= self.max[0] && self.min[1] <= self.max[1] && self.min[2] <= self.max[2]
    }
}

/// Renderable output
#[derive(Debug, Clone)]
pub struct Renderable {
    pub meshes: Vec<MeshData>,
    pub transform: glam::Mat4,
    pub layer_id: u32,
    pub visible: bool,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
}

impl Renderable {
    /// Create a renderable from a single mesh
    pub fn from_mesh(mesh: MeshData) -> Self {
        Self {
            meshes: vec![mesh],
            transform: glam::Mat4::IDENTITY,
            layer_id: 0,
            visible: true,
            cast_shadow: true,
            receive_shadow: true,
        }
    }
}

/// Errors during renderable conversion
#[derive(Debug, Error)]
pub enum RenderableError {
    #[error("Geometry has no vertices")]
    EmptyGeometry,
    #[error("Unsupported geometry type: {0}")]
    UnsupportedGeometryType(String),
    #[error("Buffer creation failed: {0}")]
    BufferCreationFailed(String),
    #[error("Invalid material: {0}")]
    InvalidMaterial(String),
}

/// GPU material for shaders
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, Serialize, Deserialize)]
pub struct GpuMaterial {
    pub base_color: [f32; 4],
    pub metallic_roughness: [f32; 2],
    pub emissive: [f32; 3],
    pub _pad0: f32,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha_mode: u32,
    pub alpha_cutoff: f32,
    pub double_sided: u32,
    pub has_base_color_texture: u32,
    pub has_normal_texture: u32,
    pub has_metallic_roughness_texture: u32,
    pub has_occlusion_texture: u32,
    pub has_emissive_texture: u32,
    pub _pad1: [f32; 3],
}

impl From<Material> for GpuMaterial {
    fn from(mat: Material) -> Self {
        Self {
            base_color: mat.base_color,
            metallic_roughness: [mat.metallic, mat.roughness],
            emissive: mat.emissive,
            _pad0: 0.0,
            normal_scale: mat.normal_scale,
            occlusion_strength: mat.occlusion_strength,
            alpha_mode: mat.alpha_mode as u32,
            alpha_cutoff: mat.alpha_cutoff,
            double_sided: mat.double_sided as u32,
            has_base_color_texture: 0,
            has_normal_texture: 0,
            has_metallic_roughness_texture: 0,
            has_occlusion_texture: 0,
            has_emissive_texture: 0,
            _pad1: [0.0, 0.0, 0.0],
        }
    }
}

/// Trait for converting engineering geometry to renderable GPU data
pub trait RenderableGeometry {
    /// Convert to renderable mesh data
    fn to_renderable(
        &self,
        feature_id: engineering_geometry::primitives::FeatureId,
        quality: engineering_geometry::primitives::GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError>;

    /// Get bounding box for frustum culling
    fn bounding_box(&self) -> BoundingBox;

    /// Get feature type for rendering pipeline selection
    fn feature_type(&self) -> FeatureType;
}