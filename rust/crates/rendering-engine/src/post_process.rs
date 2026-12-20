//! Post-processing effects pipeline

use crate::error::RendererError;
use wgpu::util::DeviceExt;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::sync::Arc;
use image::{ImageBuffer, Rgba, DynamicImage, GenericImageView};
use std::path::{Path, PathBuf};
use rand::Rng;

/// Post-processing configuration
#[derive(Debug, Clone, Copy)]
pub struct PostProcessConfig {
    pub enable_fxaa: bool,
    pub enable_bloom: bool,
    pub enable_tonemapping: bool,
    pub enable_ssao: bool,
    pub enable_vignette: bool,
    pub enable_chromatic_aberration: bool,
    
    // SSAO parameters
    pub ssao_radius: f32,
    pub ssao_bias: f32,
    pub ssao_power: f32,
    
    // Vignette parameters
    pub vignette_intensity: f32,
    pub vignette_smoothness: f32,
    pub vignette_roundness: f32,
    pub vignette_color: [f32; 3],
    pub vignette_center: [f32; 2],
    
    // Chromatic Aberration parameters
    pub chromatic_aberration_intensity: f32,
    pub chromatic_aberration_center: [f32; 2],
}

impl Default for PostProcessConfig {
    fn default() -> Self {
        Self {
            enable_fxaa: true,
            enable_bloom: true,
            enable_tonemapping: true,
            enable_ssao: false,
            enable_vignette: true,
            enable_chromatic_aberration: false,
            
            // SSAO defaults
            ssao_radius: 0.5,
            ssao_bias: 0.025,
            ssao_power: 2.0,
            
            // Vignette defaults
            vignette_intensity: 0.5,
            vignette_smoothness: 0.5,
            vignette_roundness: 1.0,
            vignette_color: [0.0, 0.0, 0.0],
            vignette_center: [0.5, 0.5],
            
            // Chromatic Aberration defaults
            chromatic_aberration_intensity: 0.01,
            chromatic_aberration_center: [0.5, 0.5],
        }
    }
}

// Uniform structs for post-processing (module level)
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsaoUniforms {
    proj_info: [f32; 4],
    inv_proj_info: [f32; 4],
    screen_size: [f32; 2],
    inv_screen_size: [f32; 2],
    radius: f32,
    bias: f32,
    power: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BrightUniforms {
    threshold: f32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FxaaUniforms {
    screen_size: [f32; 2],
    inv_screen_size: [f32; 2],
    fxaa_quality_subpix: f32,
    fxaa_quality_edge_threshold: f32,
    fxaa_quality_edge_threshold_min: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlurUniforms {
    inv_screen_size: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CompositeUniforms {
    intensity: f32,
    exposure: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TonemapUniforms {
    exposure: f32,
    gamma: f32,
    white_point: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VignetteUniforms {
    intensity: f32,
    smoothness: f32,
    roundness: f32,
    _pad: f32,
    color: [f32; 3],
    _pad2: f32,
    center: [f32; 2],
    aspect: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CAUniforms {
    intensity: f32,
    _pad: [f32; 3],
    center: [f32; 2],
    aspect: [f32; 2],
}

/// Post-processing pipeline
pub struct PostProcessPipeline {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
    config: PostProcessConfig,
    size: (u32, u32),
    
    // FXAA
    fxaa_pipeline: Option<wgpu::RenderPipeline>,
    fxaa_bind_group_layout: Option<wgpu::BindGroupLayout>,
    fxaa_uniform_buffer: Option<wgpu::Buffer>,
    fxaa_bind_group: Option<wgpu::BindGroup>,
    // Cached sampler for FXAA
    fxaa_sampler: Option<wgpu::Sampler>,
    
    // Bloom (multi-pass)
    bright_pipeline: Option<wgpu::RenderPipeline>,
    bright_bind_group_layout: Option<wgpu::BindGroupLayout>,
    bright_uniform_buffer: Option<wgpu::Buffer>,
    bright_bind_group: Option<wgpu::BindGroup>,
    blur_h_pipeline: Option<wgpu::RenderPipeline>,
    blur_v_pipeline: Option<wgpu::RenderPipeline>,
    blur_bind_group_layout: Option<wgpu::BindGroupLayout>,
    blur_uniform_buffer: Option<wgpu::Buffer>,
    blur_bind_group_h: Option<wgpu::BindGroup>,
    blur_bind_group_v: Option<wgpu::BindGroup>,
    // Cached samplers for bloom
    blur_sampler: Option<wgpu::Sampler>,
    composite_pipeline: Option<wgpu::RenderPipeline>,
    composite_bind_group_layout: Option<wgpu::BindGroupLayout>,
    composite_uniform_buffer: Option<wgpu::Buffer>,
    composite_bind_group: Option<wgpu::BindGroup>,
    
    // Tonemapping
    tonemap_pipeline: Option<wgpu::RenderPipeline>,
    tonemap_bind_group_layout: Option<wgpu::BindGroupLayout>,
    tonemap_uniform_buffer: Option<wgpu::Buffer>,
    tonemap_bind_group: Option<wgpu::BindGroup>,
    
    // SSAO
    ssao_pipeline: Option<wgpu::RenderPipeline>,
    ssao_bind_group_layout: Option<wgpu::BindGroupLayout>,
    ssao_uniform_buffer: Option<wgpu::Buffer>,
    ssao_bind_group: Option<wgpu::BindGroup>,
    // Cached samplers for SSAO
    ssao_depth_sampler: Option<wgpu::Sampler>,
    ssao_normal_sampler: Option<wgpu::Sampler>,
    ssao_noise_sampler: Option<wgpu::Sampler>,
    
    // Vignette
    vignette_pipeline: Option<wgpu::RenderPipeline>,
    vignette_bind_group_layout: Option<wgpu::BindGroupLayout>,
    vignette_uniform_buffer: Option<wgpu::Buffer>,
    vignette_bind_group: Option<wgpu::BindGroup>,
    
    // Chromatic Aberration
    ca_pipeline: Option<wgpu::RenderPipeline>,
    ca_bind_group_layout: Option<wgpu::BindGroupLayout>,
    ca_uniform_buffer: Option<wgpu::Buffer>,
    ca_bind_group: Option<wgpu::BindGroup>,
    
    // Fullscreen quad
    quad_pipeline: Option<wgpu::RenderPipeline>,
    quad_vertex_buffer: Option<wgpu::Buffer>,
    quad_index_buffer: Option<wgpu::Buffer>,
    pp_quad_vertex_buffer: Option<wgpu::Buffer>,
    
    // Intermediate textures
    hdr_texture: Option<wgpu::Texture>,
    hdr_view: Option<wgpu::TextureView>,
    depth_texture: Option<wgpu::Texture>,
    pub depth_view: Option<wgpu::TextureView>,
    pub normal_texture: Option<wgpu::Texture>,
    pub normal_view: Option<wgpu::TextureView>,
    noise_texture: Option<wgpu::Texture>,
    noise_view: Option<wgpu::TextureView>,
    
    // Bloom intermediate textures (downsampled chain)
    bloom_textures: Vec<wgpu::Texture>,
    bloom_views: Vec<wgpu::TextureView>,
    bloom_blur_textures: Vec<wgpu::Texture>,
    bloom_blur_views: Vec<wgpu::TextureView>,
}

impl PostProcessPipeline {
    pub fn new(
        device: &Arc<wgpu::Device>,
        queue: &Arc<wgpu::Queue>,
        config: PostProcessConfig,
        size: (u32, u32),
    ) -> Result<Self, RendererError> {
        let mut pipeline = Self {
            device: device.clone(),
            queue: queue.clone(),
            config,
            size,
            fxaa_pipeline: None,
            fxaa_bind_group_layout: None,
            fxaa_uniform_buffer: None,
            fxaa_bind_group: None,
            fxaa_sampler: None,
            bright_pipeline: None,
            bright_bind_group_layout: None,
            bright_uniform_buffer: None,
            bright_bind_group: None,
            blur_h_pipeline: None,
            blur_v_pipeline: None,
            blur_bind_group_layout: None,
            blur_uniform_buffer: None,
            blur_bind_group_h: None,
            blur_bind_group_v: None,
            blur_sampler: None,
            composite_pipeline: None,
            composite_bind_group_layout: None,
            composite_uniform_buffer: None,
            composite_bind_group: None,
            tonemap_pipeline: None,
            tonemap_bind_group_layout: None,
            tonemap_uniform_buffer: None,
            tonemap_bind_group: None,
            ssao_pipeline: None,
            ssao_bind_group_layout: None,
            ssao_uniform_buffer: None,
            ssao_bind_group: None,
            ssao_depth_sampler: None,
            ssao_normal_sampler: None,
            ssao_noise_sampler: None,
            vignette_pipeline: None,
            vignette_bind_group_layout: None,
            vignette_uniform_buffer: None,
            vignette_bind_group: None,
            ca_pipeline: None,
            ca_bind_group_layout: None,
            ca_uniform_buffer: None,
            ca_bind_group: None,
            quad_pipeline: None,
            quad_vertex_buffer: None,
            quad_index_buffer: None,
            pp_quad_vertex_buffer: None,
            hdr_texture: None,
            hdr_view: None,
            depth_texture: None,
            depth_view: None,
            normal_texture: None,
            normal_view: None,
            noise_texture: None,
            noise_view: None,
            bloom_textures: Vec::new(),
            bloom_views: Vec::new(),
            bloom_blur_textures: Vec::new(),
            bloom_blur_views: Vec::new(),
        };
        
        pipeline.init(device, queue)?;
        Ok(pipeline)
    }
    
    fn init(&mut self, device: &Arc<wgpu::Device>, queue: &Arc<wgpu::Queue>) -> Result<(), RendererError> {
        // Create fullscreen quad
        self.create_quad_buffers(device)?;
        
        // Create HDR texture
        self.create_hdr_texture(device)?;
        
        // Create depth texture
        self.create_depth_texture(device)?;
        
        // Create normal texture for SSAO
        self.create_normal_texture(device)?;
        
        // Create noise texture for SSAO
        self.create_noise_texture(device)?;
        
        // Create bloom chain textures
        self.create_bloom_chain_textures(device)?;
        
        // Create fullscreen quad pipeline
        self.create_quad_pipeline(device)?;
        
        // Create post-processing pipelines
        self.create_fxaa_pipeline(device)?;
        self.create_bright_pipeline(device)?;
        self.create_blur_pipelines(device)?;
        self.create_composite_pipeline(device)?;
        self.create_tonemap_pipeline(device)?;
        self.create_ssao_pipeline(device)?;
        self.create_vignette_pipeline(device)?;
        self.create_chromatic_aberration_pipeline(device)?;
        
        // Create uniform buffers and bind groups
        self.create_uniform_buffers_and_bind_groups(device, queue)?;
        
        Ok(())
    }
    
    fn create_quad_buffers(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        // Fullscreen quad for engineering shader (position, uv, normal, color, etc.)
        let engineering_vertices = [
            [-1.0, -1.0, 0.0, 0.0],
            [ 1.0, -1.0, 1.0, 0.0],
            [ 1.0,  1.0, 1.0, 1.0],
            [-1.0,  1.0, 0.0, 1.0],
        ];
        
        let indices: [u16; 6] = [0, 1, 2, 2, 3, 0];
        
        self.quad_vertex_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Fullscreen Quad Vertex Buffer"),
            contents: bytemuck::cast_slice(&engineering_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }));
        
        self.quad_index_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Fullscreen Quad Index Buffer"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        }));
        
        // Post-processing quad vertex buffer (simple position + uv)
        #[repr(C)]
        #[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
        struct PostProcessVertex {
            position: [f32; 2],
            uv: [f32; 2],
        }
        
        let pp_vertices = [
            PostProcessVertex { position: [-1.0, -1.0], uv: [0.0, 0.0] },
            PostProcessVertex { position: [ 1.0, -1.0], uv: [1.0, 0.0] },
            PostProcessVertex { position: [ 1.0,  1.0], uv: [1.0, 1.0] },
            PostProcessVertex { position: [-1.0,  1.0], uv: [0.0, 1.0] },
        ];
        
        self.pp_quad_vertex_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Post-Process Quad Vertex Buffer"),
            contents: bytemuck::cast_slice(&pp_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }));
        
        Ok(())
    }
    
    fn create_hdr_texture(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("HDR Render Target"),
            size: wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        
        self.hdr_texture = Some(texture);
        self.hdr_view = Some(view);
        
        Ok(())
    }
    
    fn create_depth_texture(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Post-Process Depth Texture"),
            size: wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        
        self.depth_texture = Some(texture);
        self.depth_view = Some(view);
        
        Ok(())
    }
    
    fn create_quad_pipeline(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Quad Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/quad.wgsl").into()),
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Quad Pipeline Layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Quad Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[crate::renderable::EngineeringVertex::desc()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.quad_pipeline = Some(pipeline);
        Ok(())
    }
    
    fn post_process_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<[f32; 4]>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::size_of::<[f32; 2]>() as wgpu::BufferAddress,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x2,
                },
            ],
        }
    }
    
    fn create_fxaa_pipeline(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FXAA Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/fxaa.wgsl").into()),
        });
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("FXAA Bind Group Layout"),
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
            ],
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("FXAA Pipeline Layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("FXAA Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.fxaa_pipeline = Some(pipeline);
        self.fxaa_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }
    
    fn create_bloom_chain_textures(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        // Create bloom chain: 4 levels of downsampling
        let levels = 4;
        let mut width = self.size.0 / 2;
        let mut height = self.size.1 / 2;
        
        for level in 0..levels {
            // Main bloom texture
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&format!("Bloom Texture Level {}", level)),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            
            self.bloom_textures.push(texture);
            self.bloom_views.push(view);
            
            // Blur ping-pong texture
            let blur_texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&format!("Bloom Blur Texture Level {}", level)),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            
            let blur_view = blur_texture.create_view(&wgpu::TextureViewDescriptor::default());
            
            self.bloom_blur_textures.push(blur_texture);
            self.bloom_blur_views.push(blur_view);
            
            width = (width / 2).max(1);
            height = (height / 2).max(1);
        }
        
        // Create cached sampler for bloom
        self.blur_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        }));
        
        // Create cached sampler for FXAA
        self.fxaa_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        }));
        
        // Create cached samplers for SSAO
        self.ssao_depth_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        }));
        
        self.ssao_normal_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        }));
        
        self.ssao_noise_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        }));
        
        Ok(())
    }
    
    fn create_bright_pipeline(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Bright Pass Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/bloom.wgsl").into()),
        });
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Bright Pass Bind Group Layout"),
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
            ],
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Bright Pass Pipeline Layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Bright Pass Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_bright",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.bright_pipeline = Some(pipeline);
        self.bright_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }
    
    fn create_blur_pipelines(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Blur Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/bloom.wgsl").into()),
        });
        
        // Blur bind group layout (same for horizontal and vertical)
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Blur Bind Group Layout"),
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
            ],
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Blur Pipeline Layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        
        // Horizontal blur pipeline
        let blur_h_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Blur Horizontal Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_blur_h",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        // Vertical blur pipeline
        let blur_v_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Blur Vertical Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_blur_v",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.blur_h_pipeline = Some(blur_h_pipeline);
        self.blur_v_pipeline = Some(blur_v_pipeline);
        self.blur_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }
    
    fn create_composite_pipeline(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Composite Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/bloom.wgsl").into()),
        });
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Composite Bind Group Layout"),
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
            ],
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Composite Pipeline Layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Composite Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_composite",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.composite_pipeline = Some(pipeline);
        self.composite_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }
    
    fn create_tonemap_pipeline(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Tonemap Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/tonemap.wgsl").into()),
        });
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Tonemap Bind Group Layout"),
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
            ],
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Tonemap Pipeline Layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Tonemap Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.tonemap_pipeline = Some(pipeline);
        self.tonemap_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }
    
    fn create_normal_texture(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Normal Texture"),
            size: wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        
        self.normal_texture = Some(texture);
        self.normal_view = Some(view);
        
        Ok(())
    }
    
    fn create_noise_texture(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        // Create a 4x4 noise texture for SSAO
        let mut noise_data = Vec::with_capacity(4 * 4 * 4);
        use rand::Rng;
        let mut rng = rand::thread_rng();
        
        for _ in 0..16 {
            let angle: f32 = rng.gen_range(0.0..std::f32::consts::TAU);
            let radius: f32 = rng.gen_range(0.0..1.0);
            let x = angle.cos() * radius;
            let y = angle.sin() * radius;
            let z = rng.gen_range(0.0..1.0);
            noise_data.extend_from_slice(&[x * 0.5 + 0.5, y * 0.5 + 0.5, radius, 1.0]);
        }
        
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("SSAO Noise Texture"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&noise_data),
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4 * 4 * 4),
                rows_per_image: Some(4),
            },
            wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
        );
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        
        self.noise_texture = Some(texture);
        self.noise_view = Some(view);
        
        Ok(())
    }
    
    // Helper methods for creating intermediate textures
    fn create_ssao_output_texture(&self) -> Result<wgpu::TextureView, RendererError> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("SSAO Output"),
            size: wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(view)
    }
    
    fn create_fxaa_output_texture(&self) -> Result<wgpu::TextureView, RendererError> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("FXAA Output"),
            size: wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(view)
    }
    
    fn create_ping_pong_texture(&self) -> Result<wgpu::TextureView, RendererError> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Ping-Pong Texture"),
            size: wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(view)
    }
    
    fn create_blur_bind_group_h(&self, input_view: &wgpu::TextureView, level: usize) -> Result<Option<wgpu::BindGroup>, RendererError> {
        if let Some(layout) = &self.blur_bind_group_layout {
            if level >= self.bloom_views.len() {
                return Ok(None);
            }
            
            let sampler = self.blur_sampler.as_ref().ok_or(RendererError::InvalidGeometry("Blur sampler not initialized".into()))?;
            
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("Blur Horizontal Bind Group Level {}", level)),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.blur_uniform_buffer.as_ref().unwrap().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            });
            Ok(Some(bind_group))
        } else {
            Ok(None)
        }
    }
    
    fn create_blur_bind_group_v(&self, input_view: &wgpu::TextureView, level: usize) -> Result<Option<wgpu::BindGroup>, RendererError> {
        if let Some(layout) = &self.blur_bind_group_layout {
            if level >= self.bloom_blur_views.len() {
                return Ok(None);
            }
            
            let sampler = self.blur_sampler.as_ref().ok_or(RendererError::InvalidGeometry("Blur sampler not initialized".into()))?;
            
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("Blur Vertical Bind Group Level {}", level)),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.blur_uniform_buffer.as_ref().unwrap().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            });
            Ok(Some(bind_group))
        } else {
            Ok(None)
        }
    }
    
    fn create_composite_bind_group(&self, hdr_view: &wgpu::TextureView) -> Result<Option<wgpu::BindGroup>, RendererError> {
        if let Some(layout) = &self.composite_bind_group_layout {
            if self.bloom_blur_views.is_empty() {
                return Ok(None);
            }
            
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Composite Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.composite_uniform_buffer.as_ref().unwrap().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(hdr_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(self.bloom_blur_views.last().unwrap()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            });
            Ok(Some(bind_group))
        } else {
            Ok(None)
        }
    }
    
    fn create_fxaa_bind_group(&self, input_view: &wgpu::TextureView) -> Result<Option<wgpu::BindGroup>, RendererError> {
        if let Some(layout) = &self.fxaa_bind_group_layout {
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("FXAA Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.fxaa_uniform_buffer.as_ref().unwrap().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            });
            Ok(Some(bind_group))
        } else {
            Ok(None)
        }
    }
    
    fn create_ssao_pipeline(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("SSAO Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ssao.wgsl").into()),
        });
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SSAO Bind Group Layout"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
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
            ],
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("SSAO Pipeline Layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("SSAO Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.ssao_pipeline = Some(pipeline);
        self.ssao_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }
    
    fn create_vignette_pipeline(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Vignette Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/vignette.wgsl").into()),
        });
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Vignette Bind Group Layout"),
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
            ],
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Vignette Pipeline Layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Vignette Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.vignette_pipeline = Some(pipeline);
        self.vignette_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }
    
    fn create_chromatic_aberration_pipeline(&mut self, device: &Arc<wgpu::Device>) -> Result<(), RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Chromatic Aberration Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/chromatic_aberration.wgsl").into()),
        });
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Chromatic Aberration Bind Group Layout"),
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
            ],
        });
        
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Chromatic Aberration Pipeline Layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Chromatic Aberration Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[Self::post_process_vertex_layout()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        
        self.ca_pipeline = Some(pipeline);
        self.ca_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }
    
    fn create_uniform_buffers_and_bind_groups(
        &mut self,
        device: &Arc<wgpu::Device>,
        queue: &Arc<wgpu::Queue>,
    ) -> Result<(), RendererError> {
        // FXAA uniform buffer and bind group
        let fxaa_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("FXAA Uniform Buffer"),
            contents: bytemuck::bytes_of(&FxaaUniforms {
                screen_size: [self.size.0 as f32, self.size.1 as f32],
                inv_screen_size: [1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32],
                fxaa_quality_subpix: 0.75,
                fxaa_quality_edge_threshold: 0.166,
                fxaa_quality_edge_threshold_min: 0.0833,
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let fxaa_bind_group = self.fxaa_bind_group_layout.as_ref().map(|layout| {
            let fxaa_sampler = self.fxaa_sampler.as_ref().unwrap();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("FXAA Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: fxaa_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(self.hdr_view.as_ref().unwrap()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(fxaa_sampler),
                    },
                ],
            })
        });
        
        self.fxaa_uniform_buffer = Some(fxaa_uniform_buffer);
        self.fxaa_bind_group = fxaa_bind_group;
        
        // SSAO uniform buffer and bind group
        let ssao_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("SSAO Uniform Buffer"),
            contents: bytemuck::bytes_of(&SsaoUniforms {
                proj_info: [0.0; 4],
                inv_proj_info: [0.0; 4],
                screen_size: [self.size.0 as f32, self.size.1 as f32],
                inv_screen_size: [1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32],
                radius: 2.0,
                bias: 0.025,
                power: 2.0,
                _pad: 0.0,
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let ssao_bind_group = self.ssao_bind_group_layout.as_ref().and_then(|layout| {
            if self.depth_view.is_some() && self.normal_view.is_some() && self.noise_view.is_some() {
                let ssao_depth_sampler = self.ssao_depth_sampler.as_ref().unwrap();
                let ssao_normal_sampler = self.ssao_normal_sampler.as_ref().unwrap();
                let ssao_noise_sampler = self.ssao_noise_sampler.as_ref().unwrap();
                
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("SSAO Bind Group"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: ssao_uniform_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(self.depth_view.as_ref().unwrap()),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(ssao_depth_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(self.normal_view.as_ref().unwrap()),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(ssao_normal_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(self.noise_view.as_ref().unwrap()),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::Sampler(ssao_noise_sampler),
                        },
                    ],
                }))
            } else {
                None
            }
        });
        
        self.ssao_uniform_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("SSAO Uniform Buffer"),
            contents: bytemuck::bytes_of(&SsaoUniforms {
                proj_info: [0.0; 4],
                inv_proj_info: [0.0; 4],
                screen_size: [self.size.0 as f32, self.size.1 as f32],
                inv_screen_size: [1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32],
                radius: 2.0,
                bias: 0.025,
                power: 2.0,
                _pad: 0.0,
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        }));
        self.ssao_bind_group = ssao_bind_group;
        
        // Bright pass (bloom) uniform buffer and bind group
        let bright_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Bright Pass Uniform Buffer"),
            contents: bytemuck::bytes_of(&BrightUniforms {
                threshold: 0.8,
                _pad: [0.0; 3],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let bright_bind_group = self.bright_bind_group_layout.as_ref().map(|layout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Bright Pass Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: bright_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(self.hdr_view.as_ref().unwrap()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            })
        });
        
        self.bright_uniform_buffer = Some(bright_uniform_buffer);
        self.bright_bind_group = bright_bind_group;
        
        // Blur uniform buffer and bind groups
        let blur_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Blur Uniform Buffer"),
            contents: bytemuck::bytes_of(&BlurUniforms {
                inv_screen_size: [1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32],
                _pad: [0.0; 2],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let blur_bind_group_h = self.blur_bind_group_layout.as_ref().map(|layout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Blur Horizontal Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: blur_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.bloom_views[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            })
        });
        
        let blur_bind_group_v = self.blur_bind_group_layout.as_ref().map(|layout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Blur Vertical Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: blur_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.bloom_blur_views[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            })
        });
        
        self.blur_uniform_buffer = Some(blur_uniform_buffer);
        self.blur_bind_group_h = blur_bind_group_h;
        self.blur_bind_group_v = blur_bind_group_v;
        
        // Composite uniform buffer and bind group
        let composite_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Composite Uniform Buffer"),
            contents: bytemuck::bytes_of(&CompositeUniforms {
                intensity: 1.0,
                exposure: 1.0,
                _pad: [0.0; 2],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let composite_bind_group = self.composite_bind_group_layout.as_ref().map(|layout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Composite Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: composite_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(self.hdr_view.as_ref().unwrap()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(self.bloom_blur_views.last().unwrap()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            })
        });
        
        self.composite_uniform_buffer = Some(composite_uniform_buffer);
        self.composite_bind_group = composite_bind_group;
        
        // Tonemap uniform buffer and bind group
        let tonemap_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Tonemap Uniform Buffer"),
            contents: bytemuck::bytes_of(&TonemapUniforms {
                exposure: 1.0,
                gamma: 2.2,
                white_point: 1.0,
                _pad: 0.0,
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let tonemap_bind_group = self.tonemap_bind_group_layout.as_ref().map(|layout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Tonemap Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: tonemap_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(self.hdr_view.as_ref().unwrap()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            })
        });
        
        self.tonemap_uniform_buffer = Some(tonemap_uniform_buffer);
        self.tonemap_bind_group = tonemap_bind_group;
        
        // SSAO uniform buffer and bind group
        let ssao_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("SSAO Uniform Buffer"),
            contents: bytemuck::bytes_of(&SsaoUniforms {
                proj_info: [0.0; 4],
                inv_proj_info: [0.0; 4],
                screen_size: [self.size.0 as f32, self.size.1 as f32],
                inv_screen_size: [1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32],
                radius: 2.0,
                bias: 0.025,
                power: 2.0,
                _pad: 0.0,
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let ssao_bind_group = self.ssao_bind_group_layout.as_ref().and_then(|layout| {
            if self.depth_view.is_some() && self.normal_view.is_some() && self.noise_view.is_some() {
                let ssao_depth_sampler = self.ssao_depth_sampler.as_ref().unwrap();
                let ssao_normal_sampler = self.ssao_normal_sampler.as_ref().unwrap();
                let ssao_noise_sampler = self.ssao_noise_sampler.as_ref().unwrap();
                
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("SSAO Bind Group"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: ssao_uniform_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(self.depth_view.as_ref().unwrap()),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(ssao_depth_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(self.normal_view.as_ref().unwrap()),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(ssao_normal_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(self.noise_view.as_ref().unwrap()),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::Sampler(ssao_noise_sampler),
                        },
                    ],
                }))
            } else {
                None
            }
        });
        
        self.ssao_uniform_buffer = Some(ssao_uniform_buffer);
        self.ssao_bind_group = ssao_bind_group;
        
        // Vignette uniform buffer and bind group
        let vignette_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Vignette Uniform Buffer"),
            contents: bytemuck::bytes_of(&VignetteUniforms {
                intensity: 0.5,
                smoothness: 0.5,
                roundness: 1.0,
                _pad: 0.0,
                color: [0.0, 0.0, 0.0],
                _pad2: 0.0,
                center: [0.5, 0.5],
                aspect: [1.0, 1.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let vignette_bind_group = self.vignette_bind_group_layout.as_ref().map(|layout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Vignette Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: vignette_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(self.hdr_view.as_ref().unwrap()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            })
        });
        
        self.vignette_uniform_buffer = Some(vignette_uniform_buffer);
        self.vignette_bind_group = vignette_bind_group;
        
        // Chromatic aberration uniform buffer and bind group
        let ca_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Chromatic Aberration Uniform Buffer"),
            contents: bytemuck::bytes_of(&CAUniforms {
                intensity: 0.01,
                _pad: [0.0; 3],
                center: [0.5, 0.5],
                aspect: [1.0, 1.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        let ca_bind_group = self.ca_bind_group_layout.as_ref().map(|layout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Chromatic Aberration Bind Group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: ca_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(self.hdr_view.as_ref().unwrap()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.device.create_sampler(&wgpu::SamplerDescriptor {
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        })),
                    },
                ],
            })
        });
        
        self.ca_uniform_buffer = Some(ca_uniform_buffer);
        self.ca_bind_group = ca_bind_group;
        
        Ok(())
    }
    
    /// Update per-frame uniforms for post-processing effects
    fn update_uniforms(
        &mut self,
        _encoder: &mut wgpu::CommandEncoder,
        view_proj: glam::Mat4,
        _camera_pos: glam::Vec3,
        screen_size: (u32, u32),
    ) -> Result<(), RendererError> {
        let (width, height) = screen_size;
        let screen_size_f = [width as f32, height as f32];
        let inv_screen_size = [1.0 / width as f32, 1.0 / height as f32];
        
        // Update SSAO uniforms (needs projection info)
        if let Some(ssao_buffer) = &self.ssao_uniform_buffer {
            // Extract projection matrix components for SSAO
            let proj = view_proj.to_cols_array_2d();
            let proj_info = [proj[0][0], proj[1][1], proj[2][2], proj[3][2]];
            let inv_proj = view_proj.inverse().to_cols_array_2d();
            let inv_proj_info = [inv_proj[0][0], inv_proj[1][1], inv_proj[2][2], inv_proj[3][2]];
            
            let ssao_uniforms = SsaoUniforms {
                proj_info,
                inv_proj_info,
                screen_size: screen_size_f,
                inv_screen_size,
                radius: self.config.ssao_radius,
                bias: self.config.ssao_bias,
                power: self.config.ssao_power,
                _pad: 0.0,
            };
            
            self.queue.write_buffer(ssao_buffer, 0, bytemuck::bytes_of(&ssao_uniforms));
        }
        
        // Update FXAA uniforms
        if let Some(fxaa_buffer) = &self.fxaa_uniform_buffer {
            let fxaa_uniforms = FxaaUniforms {
                screen_size: screen_size_f,
                inv_screen_size,
                fxaa_quality_subpix: 0.75,
                fxaa_quality_edge_threshold: 0.166,
                fxaa_quality_edge_threshold_min: 0.0833,
            };
            
            self.queue.write_buffer(fxaa_buffer, 0, bytemuck::bytes_of(&fxaa_uniforms));
        }
        
        // Update Vignette uniforms
        if let Some(vignette_buffer) = &self.vignette_uniform_buffer {
            let vignette_uniforms = VignetteUniforms {
                intensity: self.config.vignette_intensity,
                smoothness: self.config.vignette_smoothness,
                roundness: self.config.vignette_roundness,
                _pad: 0.0,
                color: self.config.vignette_color,
                _pad2: 0.0,
                center: self.config.vignette_center,
                aspect: [width as f32 / height as f32, height as f32 / width as f32],
            };
            
            self.queue.write_buffer(vignette_buffer, 0, bytemuck::bytes_of(&vignette_uniforms));
        }
        
        // Update Chromatic Aberration uniforms
        if let Some(ca_buffer) = &self.ca_uniform_buffer {
            let ca_uniforms = CAUniforms {
                intensity: self.config.chromatic_aberration_intensity,
                _pad: [0.0; 3],
                center: self.config.chromatic_aberration_center,
                aspect: [width as f32 / height as f32, height as f32 / width as f32],
            };
            
            self.queue.write_buffer(ca_buffer, 0, bytemuck::bytes_of(&ca_uniforms));
        }
        
        Ok(())
    }
    
    pub fn process(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        _input_view: &wgpu::TextureView,
        output_view: &wgpu::TextureView,
        view_proj: glam::Mat4,
        camera_pos: glam::Vec3,
        screen_size: (u32, u32),
    ) -> Result<(), RendererError> {
        // Update per-frame uniforms for post-processing effects
        self.update_uniforms(encoder, view_proj, camera_pos, screen_size)?;
        
        // We need the HDR texture view for intermediate results
        let hdr_view = self.hdr_view.as_ref().ok_or(RendererError::InvalidGeometry("HDR view not initialized".into()))?;
        
        // Get depth and normal views directly from self
        let depth_view = self.depth_view.as_ref();
        let normal_view = self.normal_view.as_ref();
        
        // We'll use a ping-pong approach with two intermediate textures
        // For bloom, we use the bloom chain textures (already created at 4 levels)
        // For other effects, we use a single ping-pong texture
        
        // Create a temporary texture for ping-pong if needed
        let ping_pong_view = self.create_ping_pong_texture()?;
        
        // === STEP 1: Copy input to HDR texture ===
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Post-Process: Copy to HDR"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: hdr_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            
            if let Some(pipeline) = &self.quad_pipeline {
                if let (Some(vb), Some(ib)) = (&self.quad_vertex_buffer, &self.quad_index_buffer) {
                    render_pass.set_pipeline(pipeline);
                    render_pass.set_vertex_buffer(0, vb.slice(..));
                    render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint16);
                    render_pass.draw_indexed(0..6, 0, 0..1);
                }
            }
        }
        
        // Track current input/output for chaining (reserved for future ping-pong implementation)
        let _current_input = hdr_view;
        let _current_output = &ping_pong_view;
        let _used_ping_pong = false;
        
        // === STEP 2: SSAO (if enabled) ===
        if self.config.enable_ssao {
            if let (Some(ssao_pipeline), Some(ssao_bind_group), Some(_normal_view), Some(_depth_view)) = 
                (&self.ssao_pipeline, &self.ssao_bind_group, normal_view, depth_view) {
                
                let ssao_output = self.create_ssao_output_texture()?;
                
                let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Post-Process: SSAO"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &ssao_output,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                
                render_pass.set_pipeline(ssao_pipeline);
                render_pass.set_bind_group(0, ssao_bind_group, &[]);
                if let Some(vb) = &self.pp_quad_vertex_buffer {
                    render_pass.set_vertex_buffer(0, vb.slice(..));
                    render_pass.draw(0..4, 0..1);
                }
                
                // For now, we just output SSAO to its own texture
                // In a full implementation, we'd combine with lighting
            }
        }
        
        // === STEP 3: Bloom Chain (if enabled) ===
        if self.config.enable_bloom {
            // Extract needed references before mutable operations
            let bright_pipeline = self.bright_pipeline.as_ref();
            let bright_bind_group = self.bright_bind_group.as_ref();
            let hdr_view = self.hdr_view.as_ref();
            let blur_h_pipeline = self.blur_h_pipeline.as_ref();
            let blur_v_pipeline = self.blur_v_pipeline.as_ref();
            let composite_pipeline = self.composite_pipeline.as_ref();
            let composite_bind_group = self.composite_bind_group.as_ref();
            
            if bright_pipeline.is_some() && bright_bind_group.is_some() && hdr_view.is_some() 
                && blur_h_pipeline.is_some() && blur_v_pipeline.is_some() 
                && composite_pipeline.is_some() && composite_bind_group.is_some() {
                
                let hdr_view = hdr_view.unwrap();
                
                // Bright pass - extract bright areas from HDR
                let _current_input = hdr_view;
                let _current_output = &self.bloom_blur_views[0]; // First blur target
                
                // Bright pass
                {
                    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Post-Process: Bloom Bright Pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &self.bloom_views[0],
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    
                    render_pass.set_pipeline(bright_pipeline.as_ref().unwrap());
                    render_pass.set_bind_group(0, bright_bind_group.as_ref().unwrap(), &[]);
                    if let Some(vb) = &self.pp_quad_vertex_buffer {
                        render_pass.set_vertex_buffer(0, vb.slice(..));
                        render_pass.draw(0..4, 0..1);
                    }
                }
                
                // Multi-level blur (4 levels, ping-pong between bloom_views and bloom_blur_views)
                for level in 0..self.bloom_textures.len() {
                    let input_view = if level == 0 { &self.bloom_views[0] } else { &self.bloom_blur_views[level - 1] };
                    let output_view = &self.bloom_blur_views[level];
                    
                    // Horizontal blur
                    {
                        let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some(&format!("Post-Process: Bloom Blur H Level {}", level)),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: output_view,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        });
                        
                        // Create blur H bind group for this level
                        let blur_h_bind_group = self.create_blur_bind_group_h(input_view, level)?;
                        
                        render_pass.set_pipeline(&self.blur_h_pipeline.as_ref().unwrap());
                        render_pass.set_bind_group(0, &blur_h_bind_group.unwrap(), &[]);
                        if let Some(vb) = &self.pp_quad_vertex_buffer {
                            render_pass.set_vertex_buffer(0, vb.slice(..));
                            render_pass.draw(0..4, 0..1);
                        }
                    }
                    
                    // Vertical blur
                    {
                        let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some(&format!("Post-Process: Bloom Blur V Level {}", level)),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &self.bloom_blur_views[level],
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        });
                        
                        // Create blur V bind group for this level
                        let blur_v_bind_group = self.create_blur_bind_group_v(&self.bloom_blur_views[level], level)?;
                        
                        render_pass.set_pipeline(&self.blur_v_pipeline.as_ref().unwrap());
                        render_pass.set_bind_group(0, &blur_v_bind_group.unwrap(), &[]);
                        if let Some(vb) = &self.pp_quad_vertex_buffer {
                            render_pass.set_vertex_buffer(0, vb.slice(..));
                            render_pass.draw(0..4, 0..1);
                        }
                    }
                    
                    // Next level input is the blur output
                }
                
                // Composite - combine bloom with original HDR
                let composite_bind_group = self.create_composite_bind_group(hdr_view)?;
                
                {
                    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Post-Process: Bloom Composite"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: output_view, // Direct to output for final composite
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    
                    render_pass.set_pipeline(&self.composite_pipeline.as_ref().unwrap());
                    render_pass.set_bind_group(0, &composite_bind_group.unwrap(), &[]);
                    if let Some(vb) = &self.pp_quad_vertex_buffer {
                        render_pass.set_vertex_buffer(0, vb.slice(..));
                        render_pass.draw(0..4, 0..1);
                    }
                    
                    // Skip tonemapping since composite does it
                    return Ok(());
                }
            }
        } // End bloom chain if block
        
        // === If no bloom, do standard tonemapping ===
        if !self.config.enable_bloom {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Post-Process: Tonemap"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            
            if let Some(pipeline) = &self.tonemap_pipeline {
                if let Some(tonemap_bind_group) = &self.tonemap_bind_group {
                    if let Some(vb) = &self.pp_quad_vertex_buffer {
                        render_pass.set_pipeline(pipeline);
                        render_pass.set_bind_group(0, tonemap_bind_group, &[]);
                        render_pass.set_vertex_buffer(0, vb.slice(..));
                        render_pass.draw(0..4, 0..1);
                    }
                }
            }
        }
        
        // === STEP 4: FXAA (if enabled) ===
        if self.config.enable_fxaa {
            if let (Some(fxaa_pipeline), Some(_fxaa_bind_group)) = (&self.fxaa_pipeline, &self.fxaa_bind_group) {
                // FXAA needs to read from output and write back (or to temp)
                let fxaa_output = self.create_fxaa_output_texture()?;
                
                let fxaa_bind_group = self.create_fxaa_bind_group(output_view)?;
                
                let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Post-Process: FXAA"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &fxaa_output,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                
                render_pass.set_pipeline(fxaa_pipeline);
                render_pass.set_bind_group(0, &fxaa_bind_group.unwrap(), &[]);
                if let Some(vb) = &self.pp_quad_vertex_buffer {
                    render_pass.set_vertex_buffer(0, vb.slice(..));
                    render_pass.draw(0..4, 0..1);
                }
                
                // Copy FXAA result to output
                // (In a real implementation, we'd ping-pong)
                {
                    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Post-Process: FXAA Copy to Output"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: output_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    
                    // Simple copy via quad pipeline
                    if let Some(pipeline) = &self.quad_pipeline {
                        if let (Some(vb), Some(ib)) = (&self.quad_vertex_buffer, &self.quad_index_buffer) {
                            render_pass.set_pipeline(pipeline);
                            render_pass.set_vertex_buffer(0, vb.slice(..));
                            render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint16);
                            render_pass.draw_indexed(0..6, 0, 0..1);
                        }
                    }
                }
            }
        }
        
        // === STEP 5: Vignette (if enabled) ===
        if self.config.enable_vignette {
            if let (Some(vignette_pipeline), Some(vignette_bind_group)) = (&self.vignette_pipeline, &self.vignette_bind_group) {
                {
                    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Post-Process: Vignette"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: output_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    
                    render_pass.set_pipeline(vignette_pipeline);
                    render_pass.set_bind_group(0, vignette_bind_group, &[]);
                    if let Some(vb) = &self.pp_quad_vertex_buffer {
                        render_pass.set_vertex_buffer(0, vb.slice(..));
                        render_pass.draw(0..4, 0..1);
                    }
                }
            }
        }
        
        // === STEP 6: Chromatic Aberration (if enabled) ===
        if self.config.enable_chromatic_aberration {
            if let (Some(ca_pipeline), Some(ca_bind_group)) = (&self.ca_pipeline, &self.ca_bind_group) {
                {
                    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Post-Process: Chromatic Aberration"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: output_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    
                    render_pass.set_pipeline(ca_pipeline);
                    render_pass.set_bind_group(0, ca_bind_group, &[]);
                    if let Some(vb) = &self.pp_quad_vertex_buffer {
                        render_pass.set_vertex_buffer(0, vb.slice(..));
                        render_pass.draw(0..4, 0..1);
                    }
                }
            }
        }
        
        Ok(())
    }
    
    /// Resize post-processing resources
    pub fn resize(&mut self, device: &Arc<wgpu::Device>, _queue: &Arc<wgpu::Queue>, size: (u32, u32)) -> Result<(), RendererError> {
        self.size = size;
        self.create_hdr_texture(device)?;
        self.create_depth_texture(device)?;
        Ok(())
    }

    /// Set HDR view for post-processing
    pub fn set_hdr_view(&mut self, hdr_view: wgpu::TextureView) {
        self.hdr_view = Some(hdr_view);
    }

    /// Set depth view for post-processing
    pub fn set_depth_view(&mut self, depth_view: wgpu::TextureView) {
        self.depth_view = Some(depth_view);
    }
}

/// Configuration for visual regression testing
#[derive(Debug, Clone)]
pub struct VisualRegressionConfig {
    pub threshold: f32,
    pub max_diff_percentage: f32,
    pub ignore_aa: bool,
    pub output_dir: PathBuf,
    pub baseline_dir: PathBuf,
}

impl Default for VisualRegressionConfig {
    fn default() -> Self {
        Self {
            threshold: 0.05,
            max_diff_percentage: 0.5,
            ignore_aa: true,
            output_dir: PathBuf::from("test_output/visual_regression"),
            baseline_dir: PathBuf::from("test_baselines/visual_regression"),
        }
    }
}

/// Result of a visual regression test
#[derive(Debug, Clone)]
pub struct VisualRegressionResult {
    pub test_name: String,
    pub passed: bool,
    pub diff_percentage: f32,
    pub total_pixels: u32,
    pub diff_pixels: u32,
    pub diff_image_path: Option<PathBuf>,
    pub baseline_image_path: PathBuf,
    pub actual_image_path: PathBuf,
    pub error_message: Option<String>,
}

/// Visual regression test runner
pub struct VisualRegressionTester {
    config: VisualRegressionConfig,
    results: Vec<VisualRegressionResult>,
}

impl VisualRegressionTester {
    pub fn new(config: VisualRegressionConfig) -> Self {
        Self {
            config,
            results: Vec::new(),
        }
    }
    
    /// Compare two images and return regression result
    pub fn compare_images(
        &mut self,
        test_name: &str,
        actual: &image::DynamicImage,
        baseline: &image::DynamicImage,
    ) -> Result<VisualRegressionResult, RendererError> {
        if actual.dimensions() != baseline.dimensions() {
            return Ok(VisualRegressionResult {
                test_name: test_name.to_string(),
                passed: false,
                diff_percentage: 100.0,
                total_pixels: 0,
                diff_pixels: 0,
                diff_image_path: None,
                baseline_image_path: self.config.baseline_dir.join(format!("{}.png", test_name)),
                actual_image_path: self.config.output_dir.join(format!("{}_actual.png", test_name)),
                error_message: Some(format!("Image dimensions mismatch: actual {}x{}, baseline {}x{}", 
                    actual.width(), actual.height(), baseline.width(), baseline.height())),
            });
        }
        
        let (width, height) = actual.dimensions();
        let total_pixels = width * height;
        
        let actual_rgba = actual.to_rgba8();
        let baseline_rgba = baseline.to_rgba8();
        
        let mut diff_pixels = 0u32;
        let mut diff_image: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(width, height);
        
        for y in 0..height {
            for x in 0..width {
                let actual_pixel = actual_rgba.get_pixel(x, y);
                let baseline_pixel = baseline_rgba.get_pixel(x, y);
                
                let diff = self.pixel_diff(actual_pixel, baseline_pixel);
                
                if diff > self.config.threshold {
                    diff_pixels += 1;
                    diff_image.put_pixel(x, y, Rgba([255, 0, 0, 255])); // Red for differences
                } else {
                    diff_image.put_pixel(x, y, Rgba([0, 255, 0, 255])); // Green for match
                }
            }
        }
        
        let diff_percentage = (diff_pixels as f32 / total_pixels as f32) * 100.0;
        let passed = diff_percentage <= self.config.max_diff_percentage;
        
        // Save images
        std::fs::create_dir_all(&self.config.output_dir)?;
        
        let actual_path = self.config.output_dir.join(format!("{}_actual.png", test_name));
        let diff_path = self.config.output_dir.join(format!("{}_diff.png", test_name));
        let baseline_path = self.config.baseline_dir.join(format!("{}.png", test_name));
        
        actual.save(&actual_path).map_err(|e| RendererError::ImageError(e.to_string()))?;
        diff_image.save(&diff_path).map_err(|e| RendererError::ImageError(e.to_string()))?;
        
        // Save baseline if it doesn't exist
        if !baseline_path.exists() {
            std::fs::create_dir_all(&self.config.baseline_dir)?;
            baseline.save(&baseline_path).map_err(|e| RendererError::ImageError(e.to_string()))?;
        }
        
        let result = VisualRegressionResult {
            test_name: test_name.to_string(),
            passed,
            diff_percentage,
            total_pixels,
            diff_pixels,
            diff_image_path: Some(diff_path),
            baseline_image_path: baseline_path.clone(),
            actual_image_path: actual_path.clone(),
            error_message: if passed { None } else { Some(format!("Diff percentage {:.2}% exceeds threshold {:.2}%", diff_percentage, self.config.max_diff_percentage)) },
        };
        
        self.results.push(result.clone());
        Ok(result)
    }
    
    /// Compare rendered frame with baseline
    pub fn test_render<F>(
        &mut self,
        test_name: &str,
        render_fn: F,
        baseline_path: Option<&Path>,
    ) -> Result<VisualRegressionResult, RendererError>
    where
        F: FnOnce() -> Result<image::DynamicImage, RendererError>,
    {
        let actual = render_fn()?;
        
        let baseline = if let Some(path) = baseline_path {
            DynamicImage::ImageRgba8(image::open(path).map_err(|e| RendererError::ImageError(e.to_string()))?.to_rgba8())
        } else {
            let baseline_path = self.config.baseline_dir.join(format!("{}.png", test_name));
            if baseline_path.exists() {
                DynamicImage::ImageRgba8(image::open(&baseline_path).map_err(|e| RendererError::ImageError(e.to_string()))?.to_rgba8())
            } else {
                // First run - save as baseline
                std::fs::create_dir_all(&self.config.baseline_dir)?;
                let baseline_path = self.config.baseline_dir.join(format!("{}.png", test_name));
                actual.save(&baseline_path).map_err(|e| RendererError::ImageError(e.to_string()))?;
                
                return Ok(VisualRegressionResult {
                    test_name: test_name.to_string(),
                    passed: true,
                    diff_percentage: 0.0,
                    total_pixels: actual.width() * actual.height(),
                    diff_pixels: 0,
                    diff_image_path: None,
                    baseline_image_path: baseline_path.clone(),
                    actual_image_path: baseline_path,
                    error_message: None,
                });
            }
        };
        
        self.compare_images(test_name, &actual, &baseline)
    }
    
    fn pixel_diff(&self, a: &image::Rgba<u8>, b: &image::Rgba<u8>) -> f32 {
        let dr = (a[0] as f32 - b[0] as f32).abs() / 255.0;
        let dg = (a[1] as f32 - b[1] as f32).abs() / 255.0;
        let db = (a[2] as f32 - b[2] as f32).abs() / 255.0;
        let da = (a[3] as f32 - b[3] as f32).abs() / 255.0;
        
        // Use perceptual difference that's more tolerant to anti-aliasing
        (0.299 * dr + 0.587 * dg + 0.114 * db + 0.1 * da).min(1.0)
    }
    
    /// Get all results
    pub fn results(&self) -> &[VisualRegressionResult] {
        &self.results
    }
    
    /// Generate HTML report
    pub fn generate_report(&self, output_path: &Path) -> Result<(), RendererError> {
        let mut html = String::new();
        html.push_str("<!DOCTYPE html>\n<html>\n<head>\n    <title>Visual Regression Test Report</title>\n    <style>\n        body { font-family: monospace; margin: 20px; }\n        .test { margin: 20px 0; padding: 10px; border: 1px solid #ccc; }\n        .passed { border-color: green; background: #e8f5e9; }\n        .failed { border-color: red; background: #fdeaea; }\n        img { max-width: 400px; margin: 5px; }\n        .images { display: flex; flex-wrap: wrap; }\n        .stats { margin: 10px 0; }\n    </style>\n</head>\n<body>\n    <h1>Visual Regression Test Report</h1>\n");
        
        let passed = self.results.iter().filter(|r| r.passed).count();
        let failed = self.results.iter().filter(|r| !r.passed).count();
        
        html.push_str(&format!(
            "<p>Total: {} | Passed: {} | Failed: {}</p>",
            self.results.len(), passed, failed
        ));
        
        for result in &self.results {
            let class = if result.passed { "passed" } else { "failed" };
            let status = if result.passed { "PASSED" } else { "FAILED" };
            let _error_msg = result.error_message.as_deref().unwrap_or("");
            let baseline_path = result.baseline_image_path.display().to_string();
            let actual_path = result.actual_image_path.display().to_string();
            let diff_path = result.diff_image_path.as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "".to_string());
            
            html.push_str(&format!(
r#"
<div class="test {class}">
    <h2>{name} - {status}</h2>
    <div class="stats">
        <strong>Diff:</strong> {diff_percent:.2}% ({diff_pixels}/{total} pixels)
        {error}
    </div>
    <div class="images">
        <div>
            <p>Baseline</p>
            <img src="{baseline}">
        </div>
        <div>
            <p>Actual</p>
            <img src="{actual}">
        </div>
        <div>
            <p>Diff</p>
            <img src="{diff_img}">
        </div>
    </div>
</div>
"#,
                class = if result.passed { "passed" } else { "failed" },
                name = result.test_name,
                status = if result.passed { "PASSED" } else { "FAILED" },
                diff_percent = result.diff_percentage,
                diff_pixels = result.diff_pixels,
                total = result.total_pixels,
                error = result.error_message.as_deref().unwrap_or(""),
                baseline = baseline_path,
                actual = actual_path,
                diff_img = diff_path,
            ));
        }
        
        html.push_str("</body></html>");
        std::fs::write(output_path, html).map_err(|e| RendererError::IoError(e.to_string()))?;
        Ok(())
    }
    
    /// Clear results
    pub fn clear(&mut self) {
        self.results.clear();
    }
}

/// Helper for capturing framebuffer in headless rendering
#[allow(dead_code)]
pub struct FrameCapture {
    width: u32,
    height: u32,
}

impl FrameCapture {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageBuffer, Rgba};
    
    #[test]
    fn test_pixel_diff_identical() {
        let config = VisualRegressionConfig::default();
        let tester = VisualRegressionTester::new(config);
        
        let a = image::Rgba([100, 150, 200, 255]);
        let b = image::Rgba([100, 150, 200, 255]);
        let diff = tester.pixel_diff(&a, &b);
        assert_eq!(diff, 0.0);
    }
    
    #[test]
    fn test_pixel_diff_different() {
        let config = VisualRegressionConfig::default();
        let tester = VisualRegressionTester::new(config);
        
        let a = image::Rgba([100, 150, 200, 255]);
        let b = image::Rgba([150, 100, 150, 255]);
        let diff = tester.pixel_diff(&a, &b);
        assert!(diff > 0.0);
        assert!(diff <= 1.0);
    }
    
    #[test]
    fn test_visual_regression_baseline_creation() {
        let config = VisualRegressionConfig {
            baseline_dir: PathBuf::from("/tmp/test_baselines"),
            output_dir: PathBuf::from("/tmp/test_output"),
            ..Default::default()
        };
        
        let mut tester = VisualRegressionTester::new(config);
        
        let img = DynamicImage::ImageRgba8(ImageBuffer::from_fn(10, 10, |x, y| {
            Rgba([x as u8 * 25, y as u8 * 25, 128, 255])
        }));
        
        let result = tester.test_render("test_pattern", || Ok(img.clone()), None).unwrap();
        assert!(result.passed);
        assert_eq!(result.diff_percentage, 0.0);
    }
}