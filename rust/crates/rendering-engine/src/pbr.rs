//! Physically Based Rendering (PBR) materials with texture support

use crate::error::RendererError;
use glam::{Vec3, Vec4};
use bytemuck::{Pod, Zeroable};
use image::{DynamicImage, ImageBuffer, Rgba};
use std::path::Path;
use std::sync::Arc;
use crate::renderable::{Material, FeatureType};
use crate::renderable::AlphaMode;

/// PBR material parameters (CPU side)
#[derive(Debug, Clone, Default)]
pub struct PbrMaterial {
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
    pub base_color_texture: Option<TextureHandle>,
    pub normal_texture: Option<TextureHandle>,
    pub metallic_roughness_texture: Option<TextureHandle>,
    pub occlusion_texture: Option<TextureHandle>,
    pub emissive_texture: Option<TextureHandle>,
}

/// Texture handle for GPU resources
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureHandle(pub u32);

/// Texture data for GPU upload
#[derive(Debug)]
pub struct TextureData {
    pub handle: TextureHandle,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub label: String,
}

/// Texture loading options
#[derive(Debug, Clone)]
pub struct TextureOptions {
    pub label: String,
    pub is_srgb: bool,
    pub generate_mips: bool,
    pub usage: wgpu::TextureUsages,
}

impl Default for TextureOptions {
    fn default() -> Self {
        Self {
            label: "Texture".to_string(),
            is_srgb: true,
            generate_mips: true,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        }
    }
}

/// Sampler configuration key for caching
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SamplerKey {
    pub address_mode_u: wgpu::AddressMode,
    pub address_mode_v: wgpu::AddressMode,
    pub address_mode_w: wgpu::AddressMode,
    pub mag_filter: wgpu::FilterMode,
    pub min_filter: wgpu::FilterMode,
    pub mipmap_filter: wgpu::FilterMode,
    pub compare: Option<wgpu::CompareFunction>,
    pub anisotropy_clamp: u16,
    pub border_color: Option<wgpu::SamplerBorderColor>,
}

impl Default for SamplerKey {
    fn default() -> Self {
        Self {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            compare: None,
            anisotropy_clamp: 16,
            border_color: None,
        }
    }
}

/// Texture manager for loading and caching textures
pub struct TextureManager {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    textures: std::collections::HashMap<TextureHandle, TextureData>,
    next_handle: u32,
}

impl TextureManager {
    pub fn new(device: Arc<wgpu::Device>, queue: Arc<wgpu::Queue>) -> Self {
        Self {
            device,
            queue,
            textures: std::collections::HashMap::new(),
            next_handle: 1,
        }
    }
    
    /// Load texture from file
    pub fn load_texture(&mut self, path: &Path, options: TextureOptions) -> Result<TextureHandle, RendererError> {
        let image = image::open(path)
            .map_err(|e| RendererError::InvalidGeometry(format!("Failed to load image: {}", e)))?;
        
        self.load_image(image, options)
    }
    
    /// Load texture from image
    pub fn load_image(&mut self, image: DynamicImage, options: TextureOptions) -> Result<TextureHandle, RendererError> {
        let image = if options.is_srgb {
            image.to_rgba8()
        } else {
            image.to_rgba8()
        };
        
        let (width, height) = image.dimensions();
        
        let format = if options.is_srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        
        let mip_level_count = if options.generate_mips {
            (width.max(height) as f32).log2().floor() as u32 + 1
        } else {
            1
        };
        
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&options.label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: options.usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        
        // image is already ImageBuffer<Rgba<u8>, Vec<u8>> from to_rgba8() call above
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &image,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some(&format!("{} View", options.label)),
            format: Some(format),
            dimension: Some(wgpu::TextureViewDimension::D2),
            aspect: wgpu::TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: Some(mip_level_count),
            base_array_layer: 0,
            array_layer_count: Some(1),
        });
        
        let handle = TextureHandle(self.next_handle);
        self.next_handle += 1;
        
        let texture_data = TextureData {
            handle,
            texture,
            view,
            width,
            height,
            format,
            label: options.label,
        };
        
        self.textures.insert(handle, texture_data);
        Ok(handle)
    }
    
    /// Create texture from raw pixel data
    pub fn create_texture_from_data(
        &mut self,
        data: &[u8],
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        options: TextureOptions,
    ) -> Result<TextureHandle, RendererError> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&options.label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: options.usage | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(width * format.block_copy_size(None).unwrap() as u32),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some(&format!("{} View", options.label)),
            format: Some(format),
            dimension: Some(wgpu::TextureViewDimension::D2),
            aspect: wgpu::TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(1),
        });
        
        let handle = TextureHandle(self.next_handle);
        self.next_handle += 1;
        
        let texture_data = TextureData {
            handle,
            texture,
            view,
            width,
            height,
            format,
            label: options.label,
        };
        
        self.textures.insert(handle, texture_data);
        Ok(handle)
    }
    
    /// Get texture data
    pub fn get(&self, handle: TextureHandle) -> Option<&TextureData> {
        self.textures.get(&handle)
    }
    
    /// Get texture view
    pub fn get_view(&self, handle: TextureHandle) -> Option<&wgpu::TextureView> {
        self.textures.get(&handle).map(|t| &t.view)
    }
    
    /// Get texture sampler
    pub fn get_sampler(&self, handle: TextureHandle) -> Option<wgpu::Sampler> {
        if let Some(texture) = self.textures.get(&handle) {
            let sampler_desc = wgpu::SamplerDescriptor {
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
                label: Some(&format!("{} Sampler", texture.label)),
            };
            Some(self.device.create_sampler(&sampler_desc))
        } else {
            None
        }
    }
    
    /// Remove texture
    pub fn remove(&mut self, handle: TextureHandle) -> bool {
        self.textures.remove(&handle).is_some()
    }
    
    /// Get default white texture
    pub fn default_white(&mut self) -> TextureHandle {
        let white_data = [255u8, 255, 255, 255];
        self.create_texture_from_data(
            &white_data,
            1, 1,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            TextureOptions {
                label: "Default White".to_string(),
                is_srgb: true,
                generate_mips: false,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            }
        ).unwrap()
    }
    
    /// Get default normal map texture (flat normal)
    pub fn default_normal(&mut self) -> TextureHandle {
        let normal_data = [128u8, 128, 255, 255];
        self.create_texture_from_data(
            &normal_data,
            1, 1,
            wgpu::TextureFormat::Rgba8Unorm,
            TextureOptions {
                label: "Default Normal".to_string(),
                is_srgb: false,
                generate_mips: false,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            }
        ).unwrap()
    }
    
    /// Get default black texture
    pub fn default_black(&mut self) -> TextureHandle {
        let black_data = [0u8, 0, 0, 255];
        self.create_texture_from_data(
            &black_data,
            1, 1,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            TextureOptions {
                label: "Default Black".to_string(),
                is_srgb: true,
                generate_mips: false,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            }
        ).unwrap()
    }
}

/// PBR material uniform buffer (GPU side)
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuPbrMaterial {
    pub base_color: [f32; 4],
    pub metallic_roughness: [f32; 2],
    pub emissive: [f32; 3],
    pub _pad0: f32,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha_mode: u32, // 0 = opaque, 1 = mask, 2 = blend
    pub alpha_cutoff: f32,
    pub double_sided: u32,
    pub has_base_color_texture: u32,
    pub has_normal_texture: u32,
    pub has_metallic_roughness_texture: u32,
    pub has_occlusion_texture: u32,
    pub has_emissive_texture: u32,
    pub _pad1: [f32; 3],
}

impl Default for GpuPbrMaterial {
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

impl From<&crate::renderable::Material> for GpuPbrMaterial {
    fn from(mat: &crate::renderable::Material) -> Self {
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

/// Material manager for GPU material buffers
#[allow(dead_code)]
pub struct MaterialManager {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    uniform_buffer: wgpu::Buffer,
    bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    texture_manager: TextureManager,
    materials: std::collections::HashMap<String, PbrMaterial>,
    material_bind_groups: std::collections::HashMap<String, wgpu::BindGroup>,
    max_materials: usize,
}

impl MaterialManager {
    pub fn new(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        max_materials: usize,
    ) -> Result<Self, RendererError> {
        let max_materials = max_materials.max(1);
        let buffer_size = std::mem::size_of::<GpuPbrMaterial>() * max_materials;
        
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Material Uniform Buffer"),
            size: buffer_size as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Material Bind Group Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                // Base color texture
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // Normal texture
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // Metallic/Roughness texture
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // Occlusion texture
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // Emissive texture
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        
        // Create texture manager and default textures
        let mut texture_manager = TextureManager::new(device.clone(), queue.clone());
        let default_white = texture_manager.default_white();
        let default_normal = texture_manager.default_normal();
        let default_black = texture_manager.default_black();
        
        let white_view = texture_manager.get_view(default_white).unwrap();
        let white_sampler = texture_manager.get_sampler(default_white).unwrap();
        let normal_view = texture_manager.get_view(default_normal).unwrap();
        let normal_sampler = texture_manager.get_sampler(default_normal).unwrap();
        let black_view = texture_manager.get_view(default_black).unwrap();
        let black_sampler = texture_manager.get_sampler(default_black).unwrap();
        
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Material Bind Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(white_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&white_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&normal_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(white_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&white_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(white_view),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::Sampler(&white_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(black_view),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::Sampler(&black_sampler),
                },
            ],
        });
        
        Ok(Self {
            device: device.clone(),
            queue: queue.clone(),
            uniform_buffer,
            bind_group_layout,
            bind_group,
            texture_manager: TextureManager::new(device, queue),
            materials: std::collections::HashMap::new(),
            material_bind_groups: std::collections::HashMap::new(),
            max_materials,
        })
    }
    
    pub fn add_material(&mut self, name: String, material: PbrMaterial) {
        self.materials.insert(name, material);
    }
    
    pub fn get_material(&self, name: &str) -> Option<&PbrMaterial> {
        self.materials.get(name)
    }
    
    /// Get the bind group for a specific material
    pub fn get_material_bind_group(&self, name: &str) -> Option<&wgpu::BindGroup> {
        self.material_bind_groups.get(name)
    }
    
    /// Get the bind group layout for materials
    pub fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }
    
    pub fn get_texture_manager(&mut self) -> &mut TextureManager {
        &mut self.texture_manager
    }
    
    pub fn texture_manager(&self) -> &TextureManager {
        &self.texture_manager
    }
    
    pub fn update_material(&mut self, name: &str, index: u32) -> Result<(), RendererError> {
        if let Some(material) = self.materials.get(name) {
            let mut gpu_material: GpuPbrMaterial = (&crate::renderable::Material {
                name: material.name.clone(),
                base_color: material.base_color,
                metallic: material.metallic,
                roughness: material.roughness,
                emissive: material.emissive,
                normal_scale: material.normal_scale,
                occlusion_strength: material.occlusion_strength,
                alpha_mode: material.alpha_mode,
                alpha_cutoff: material.alpha_cutoff,
                double_sided: material.double_sided,
            }).into();
            
            // Update texture flags
            gpu_material.has_base_color_texture = if material.base_color_texture.is_some() { 1 } else { 0 };
            gpu_material.has_normal_texture = if material.normal_texture.is_some() { 1 } else { 0 };
            gpu_material.has_metallic_roughness_texture = if material.metallic_roughness_texture.is_some() { 1 } else { 0 };
            gpu_material.has_occlusion_texture = if material.occlusion_texture.is_some() { 1 } else { 0 };
            gpu_material.has_emissive_texture = if material.emissive_texture.is_some() { 1 } else { 0 };
            
            let offset = (index as usize) * std::mem::size_of::<GpuPbrMaterial>();
            self.queue.write_buffer(
                &self.uniform_buffer,
                offset as u64,
                bytemuck::bytes_of(&gpu_material),
            );
            Ok(())
        } else {
            Err(RendererError::InvalidGeometry(format!("Material '{}' not found", name)))
        }
    }
    
    /// Update the bind group for a specific material with its textures
    pub fn update_material_bind_group(&mut self, material: &PbrMaterial, index: u32) -> Result<(), RendererError> {
        // Get default textures we might need
        let default_white = self.texture_manager.default_white();
        let default_normal = self.texture_manager.default_normal();
        let default_black = self.texture_manager.default_black();
        
        let default_white_view = self.texture_manager.get_view(default_white).unwrap();
        let default_white_sampler = self.texture_manager.get_sampler(default_white).unwrap();
        let default_normal_view = self.texture_manager.get_view(default_normal).unwrap();
        let default_normal_sampler = self.texture_manager.get_sampler(default_normal).unwrap();
        let default_black_view = self.texture_manager.get_view(default_black).unwrap();
        let default_black_sampler = self.texture_manager.get_sampler(default_black).unwrap();
        
        // Get texture views and samplers for this material
        let base_color_view = if let Some(handle) = material.base_color_texture {
            self.texture_manager.get_view(handle).unwrap_or_else(|| self.texture_manager.get_view(default_white).unwrap())
        } else {
            self.texture_manager.get_view(default_white).unwrap()
        };
        
        let base_color_sampler = if let Some(handle) = material.base_color_texture {
            self.texture_manager.get_sampler(handle).unwrap_or_else(|| self.texture_manager.get_sampler(default_white).unwrap())
        } else {
            self.texture_manager.get_sampler(default_white).unwrap()
        };
        
        let normal_view = if let Some(handle) = material.normal_texture {
            self.texture_manager.get_view(handle).unwrap_or_else(|| self.texture_manager.get_view(default_normal).unwrap())
        } else {
            self.texture_manager.get_view(default_normal).unwrap()
        };
        
        let normal_sampler = if let Some(handle) = material.normal_texture {
            self.texture_manager.get_sampler(handle).unwrap_or_else(|| self.texture_manager.get_sampler(default_normal).unwrap())
        } else {
            self.texture_manager.get_sampler(default_normal).unwrap()
        };
        
        let metallic_roughness_view = if let Some(handle) = material.metallic_roughness_texture {
            self.texture_manager.get_view(handle).unwrap_or_else(|| self.texture_manager.get_view(default_white).unwrap())
        } else {
            self.texture_manager.get_view(default_white).unwrap()
        };
        
        let metallic_roughness_sampler = if let Some(handle) = material.metallic_roughness_texture {
            self.texture_manager.get_sampler(handle).unwrap_or_else(|| self.texture_manager.get_sampler(default_white).unwrap())
        } else {
            self.texture_manager.get_sampler(default_white).unwrap()
        };
        
        let occlusion_view = if let Some(handle) = material.occlusion_texture {
            self.texture_manager.get_view(handle).unwrap_or_else(|| self.texture_manager.get_view(default_white).unwrap())
        } else {
            self.texture_manager.get_view(default_white).unwrap()
        };
        
        let occlusion_sampler = if let Some(handle) = material.occlusion_texture {
            self.texture_manager.get_sampler(handle).unwrap_or_else(|| self.texture_manager.get_sampler(default_white).unwrap())
        } else {
            self.texture_manager.get_sampler(default_white).unwrap()
        };
        
        let emissive_view = if let Some(handle) = material.emissive_texture {
            self.texture_manager.get_view(handle).unwrap_or_else(|| self.texture_manager.get_view(default_black).unwrap())
        } else {
            self.texture_manager.get_view(default_black).unwrap()
        };
        
        let emissive_sampler = if let Some(handle) = material.emissive_texture {
            self.texture_manager.get_sampler(handle).unwrap_or_else(|| self.texture_manager.get_sampler(default_black).unwrap())
        } else {
            self.texture_manager.get_sampler(default_black).unwrap()
        };
        
        // Update GpuPbrMaterial with texture flags
        let mut gpu_material: GpuPbrMaterial = (&crate::renderable::Material {
            name: material.name.clone(),
            base_color: material.base_color,
            metallic: material.metallic,
            roughness: material.roughness,
            emissive: material.emissive,
            normal_scale: material.normal_scale,
            occlusion_strength: material.occlusion_strength,
            alpha_mode: material.alpha_mode,
            alpha_cutoff: material.alpha_cutoff,
            double_sided: material.double_sided,
        }).into();
        
        gpu_material.has_base_color_texture = if material.base_color_texture.is_some() { 1 } else { 0 };
        gpu_material.has_normal_texture = if material.normal_texture.is_some() { 1 } else { 0 };
        gpu_material.has_metallic_roughness_texture = if material.metallic_roughness_texture.is_some() { 1 } else { 0 };
        gpu_material.has_occlusion_texture = if material.occlusion_texture.is_some() { 1 } else { 0 };
        gpu_material.has_emissive_texture = if material.emissive_texture.is_some() { 1 } else { 0 };
        
        let offset = (index as usize) * std::mem::size_of::<GpuPbrMaterial>();
        self.queue.write_buffer(
            &self.uniform_buffer,
            offset as u64,
            bytemuck::bytes_of(&gpu_material),
        );
        
        // Create new bind group for this material
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("Material Bind Group: {}", material.name)),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(self.texture_manager.get_view(material.base_color_texture.unwrap_or(default_white)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.texture_manager.get_sampler(material.base_color_texture.unwrap_or(default_white)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(self.texture_manager.get_view(material.normal_texture.unwrap_or(default_normal)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.texture_manager.get_sampler(material.normal_texture.unwrap_or(default_normal)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(self.texture_manager.get_view(material.metallic_roughness_texture.unwrap_or(default_white)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&self.texture_manager.get_sampler(material.metallic_roughness_texture.unwrap_or(default_white)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(self.texture_manager.get_view(material.occlusion_texture.unwrap_or(default_white)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::Sampler(&self.texture_manager.get_sampler(material.occlusion_texture.unwrap_or(default_white)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(self.texture_manager.get_view(material.emissive_texture.unwrap_or(default_black)).unwrap()),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::Sampler(&self.texture_manager.get_sampler(material.emissive_texture.unwrap_or(default_black)).unwrap()),
                },
            ],
        });
        
        // Store the bind group for this material
        self.material_bind_groups.insert(material.name.clone(), bind_group);
        
        Ok(())
    }
}

/// Default engineering materials
pub fn create_engineering_materials() -> Vec<(String, PbrMaterial)> {
    vec![
        // Ground / Terrain
        ("terrain".to_string(), PbrMaterial {
            name: "terrain".to_string(),
            base_color: [0.45, 0.55, 0.35, 1.0],
            metallic: 0.0,
            roughness: 0.9,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Building
        ("building".to_string(), PbrMaterial {
            name: "building".to_string(),
            base_color: [0.75, 0.72, 0.68, 1.0],
            metallic: 0.0,
            roughness: 0.4,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Road
        ("road".to_string(), PbrMaterial {
            name: "road".to_string(),
            base_color: [0.22, 0.22, 0.24, 1.0],
            metallic: 0.0,
            roughness: 0.85,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Parcel / Grass
        ("parcel".to_string(), PbrMaterial {
            name: "parcel".to_string(),
            base_color: [0.68, 0.75, 0.62, 1.0],
            metallic: 0.0,
            roughness: 0.6,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: true,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Pipe
        ("pipe".to_string(), PbrMaterial {
            name: "pipe".to_string(),
            base_color: [0.35, 0.35, 0.4, 1.0],
            metallic: 0.8,
            roughness: 0.3,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Point marker
        ("point".to_string(), PbrMaterial {
            name: "point".to_string(),
            base_color: [1.0, 0.2, 0.2, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            emissive: [0.5, 0.1, 0.1],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: true,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Vegetation
        ("vegetation".to_string(), PbrMaterial {
            name: "vegetation".to_string(),
            base_color: [0.2, 0.5, 0.2, 0.8],
            metallic: 0.0,
            roughness: 0.95,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Water
        ("water".to_string(), PbrMaterial {
            name: "water".to_string(),
            base_color: [0.05, 0.25, 0.55, 0.6],
            metallic: 0.05,
            roughness: 0.1,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Selection highlight
        ("selection".to_string(), PbrMaterial {
            name: "selection".to_string(),
            base_color: [1.0, 0.85, 0.0, 0.5],
            metallic: 0.0,
            roughness: 0.1,
            emissive: [0.5, 0.4, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
        
        // Hover highlight
        ("hover".to_string(), PbrMaterial {
            name: "hover".to_string(),
            base_color: [0.0, 0.6, 1.0, 0.4],
            metallic: 0.0,
            roughness: 0.2,
            emissive: [0.0, 0.3, 0.5],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_pbr_material_default() {
        let mat = PbrMaterial::default();
        assert_eq!(mat.metallic, 0.0);
        assert_eq!(mat.roughness, 0.0); // Default is 0.0 for f32
    }
    
    #[test]
    fn test_gpu_material_conversion() {
        let mat = PbrMaterial {
            base_color: [1.0, 0.5, 0.25, 1.0],
            metallic: 0.5,
            roughness: 0.3,
            ..Default::default()
        };
        
        let gpu: GpuPbrMaterial = (&crate::renderable::Material {
            name: "test".to_string(),
            base_color: mat.base_color,
            metallic: mat.metallic,
            roughness: mat.roughness,
            emissive: mat.emissive,
            normal_scale: mat.normal_scale,
            occlusion_strength: mat.occlusion_strength,
            alpha_mode: mat.alpha_mode,
            alpha_cutoff: mat.alpha_cutoff,
            double_sided: mat.double_sided,
        }).into();
        assert_eq!(gpu.base_color, [1.0, 0.5, 0.25, 1.0]);
        assert_eq!(gpu.metallic_roughness, [0.5, 0.3]);
    }
}