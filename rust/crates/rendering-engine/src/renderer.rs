//! Main renderer implementation

use crate::renderable::{Renderable, EngineeringVertex};
use crate::error::RendererError;
use crate::types::Uniforms;
use wgpu::util::DeviceExt;
use glam::{Mat4, Vec3, Vec4};
use std::sync::Arc;
use std::time::Instant;
use std::collections::HashSet;

/// Main renderer state
pub struct WgpuRenderer {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
    pub config: crate::RendererConfig,
    pub render_pipeline: Option<wgpu::RenderPipeline>,
    pub pbr_pipeline: Option<wgpu::RenderPipeline>,
    pub pbr_instanced_pipeline: Option<wgpu::RenderPipeline>,
    pub normal_pipeline: Option<wgpu::RenderPipeline>,
    pub resolve_pipeline: Option<wgpu::RenderPipeline>,
    pub uniform_buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    pub material_manager: Option<crate::pbr::MaterialManager>,
    pub shadow_maps: Option<crate::shadows::ShadowMaps>,
    pub post_process: Option<crate::post_process::PostProcessPipeline>,
    
    // Mesh storage
    meshes: Vec<MeshBuffers>,
    // Point-cloud storage and pipeline
    pub point_pipeline: Option<wgpu::RenderPipeline>,
    /// Pipelines that read every 2nd / 4th point (index 0 = stride 2, 1 = stride 4).
    point_pipelines_thin: Vec<wgpu::RenderPipeline>,
    /// 1, 2 or 4: draw every n-th point (set by the viewer while the camera moves).
    pub point_stride: u32,
    /// Instances drawn last frame (for stats).
    pub last_points_drawn: u64,
    pub last_draw_calls: u32,
    points: Vec<PointBuffers>,
    /// When set, only meshes/points whose group is in this set are drawn
    /// (the viewer uses one group per tile id).
    visible_groups: Option<HashSet<u32>>,
    /// Screen-space point size in pixels.
    pub point_size: f32,
    pub clear_color: wgpu::Color,
    pub show_meshes: bool,
    pub show_points: bool,
    
    frame_count: u64,
    last_frame_time: f32,
    frame_start: Option<Instant>,
}

/// GPU buffers for a mesh
pub struct MeshBuffers {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    pub material_name: String,
    // Instance rendering support
    pub instance_buffer: Option<wgpu::Buffer>,
    pub instance_count: u32,
    /// Owner group (e.g. tile id) used for visibility and removal.
    pub group: u32,
}

/// Compact point-cloud vertex: position + RGBA8 color (16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PointVertex {
    pub position: [f32; 3],
    pub color: [u8; 4],
}

impl PointVertex {
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        Self::desc_strided(1)
    }

    /// Layout that reads every `stride`-th point (used to thin the cloud while the camera moves).
    pub fn desc_strided(stride: u32) -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: (std::mem::size_of::<PointVertex>() as u32 * stride.max(1)) as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Unorm8x4 },
            ],
        }
    }
}

/// GPU buffer for a batch of points
pub struct PointBuffers {
    pub buffer: wgpu::Buffer,
    pub count: u32,
    pub group: u32,
}

impl MeshBuffers {
    pub fn new(device: &wgpu::Device, mesh: crate::renderable::MeshData) -> Result<Self, crate::error::RendererError> {
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Vertex Buffer"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });

        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Index Buffer"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        });

        let index_count = mesh.indices.len() as u32;
        let material_name = mesh.material.name.clone();

        Ok(Self {
            vertex_buffer,
            index_buffer,
            index_count,
            material_name,
            instance_buffer: None,
            instance_count: 0,
            group: 0,
        })
    }
}

impl WgpuRenderer {
    /// Create a new headless renderer (creates its own device)
    pub async fn new_headless(config: crate::RendererConfig) -> Result<Self, RendererError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: true,
            })
            .await
            .ok_or(RendererError::NoAdapter)?;

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("Engineering Renderer Device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::default(),
                },
                None,
            )
            .await?;

        let device = Arc::new(device);
        let queue = Arc::new(queue);

        // Create uniform buffer
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Uniform Buffer"),
            contents: bytemuck::bytes_of(&crate::types::Uniforms::new()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        // Create bind group layout
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Uniform Bind Group Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        // Create bind group
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Uniform Bind Group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        // Create basic render pipeline
        let render_pipeline = Self::create_basic_pipeline(&device, &bind_group_layout, wgpu::TextureFormat::Rgba8UnormSrgb, true).await?;

        // Create resolve pipeline (no depth) for HDR resolve pass
        let resolve_pipeline = Self::create_resolve_pipeline(&device, &bind_group_layout, wgpu::TextureFormat::Rgba8UnormSrgb).await?;
        let point_pipeline = Self::create_point_pipeline(&device, &bind_group_layout, wgpu::TextureFormat::Rgba8UnormSrgb, 1);
        let point_pipelines_thin = vec![
            Self::create_point_pipeline(&device, &bind_group_layout, wgpu::TextureFormat::Rgba8UnormSrgb, 2),
            Self::create_point_pipeline(&device, &bind_group_layout, wgpu::TextureFormat::Rgba8UnormSrgb, 4),
        ];

        Ok(Self {
            device,
            queue,
            config,
            render_pipeline: Some(render_pipeline),
            pbr_pipeline: None,
            pbr_instanced_pipeline: None,
            normal_pipeline: None,
            resolve_pipeline: Some(resolve_pipeline),
            uniform_buffer,
            bind_group,
            material_manager: None,
            shadow_maps: None,
            post_process: None,
            meshes: Vec::new(),
            point_pipeline: Some(point_pipeline),
            point_pipelines_thin,
            point_stride: 1,
            last_points_drawn: 0,
            last_draw_calls: 0,
            points: Vec::new(),
            visible_groups: None,
            point_size: 2.0,
            clear_color: wgpu::Color { r: 0.02, g: 0.025, b: 0.035, a: 1.0 },
            show_meshes: true,
            show_points: true,
            frame_count: 0,
            last_frame_time: 0.0,
            frame_start: None,
        })
    }
    
    /// Create a new renderer with an existing device and queue (for use with surfaces)
    pub async fn new_with_device(
        config: crate::RendererConfig,
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        surface_format: wgpu::TextureFormat,
    ) -> Result<Self, RendererError> {
        // Create uniform buffer
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Uniform Buffer"),
            contents: bytemuck::bytes_of(&crate::types::Uniforms::new()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        // Create bind group layout
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Uniform Bind Group Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        // Create bind group
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Uniform Bind Group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        // Create basic render pipeline
        let render_pipeline = Self::create_basic_pipeline(&device, &bind_group_layout, surface_format, true).await?;

        // Create resolve pipeline (no depth) for HDR resolve pass
        let resolve_pipeline = Self::create_resolve_pipeline(&device, &bind_group_layout, surface_format).await?;
        let point_pipeline = Self::create_point_pipeline(&device, &bind_group_layout, surface_format, 1);
        let point_pipelines_thin = vec![
            Self::create_point_pipeline(&device, &bind_group_layout, surface_format, 2),
            Self::create_point_pipeline(&device, &bind_group_layout, surface_format, 4),
        ];

        Ok(Self {
            device,
            queue,
            config,
            render_pipeline: Some(render_pipeline),
            pbr_pipeline: None,
            pbr_instanced_pipeline: None,
            normal_pipeline: None,
            resolve_pipeline: Some(resolve_pipeline),
            uniform_buffer,
            bind_group,
            material_manager: None,
            shadow_maps: None,
            post_process: None,
            meshes: Vec::new(),
            point_pipeline: Some(point_pipeline),
            point_pipelines_thin,
            point_stride: 1,
            last_points_drawn: 0,
            last_draw_calls: 0,
            points: Vec::new(),
            visible_groups: None,
            point_size: 2.0,
            clear_color: wgpu::Color { r: 0.02, g: 0.025, b: 0.035, a: 1.0 },
            show_meshes: true,
            show_points: true,
            frame_count: 0,
            last_frame_time: 0.0,
            frame_start: None,
        })
    }
    
    async fn create_basic_pipeline(
        device: &wgpu::Device,
        bind_group_layout: &wgpu::BindGroupLayout,
        surface_format: wgpu::TextureFormat,
        with_depth: bool,
    ) -> Result<wgpu::RenderPipeline, RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Basic Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/basic.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Basic Pipeline Layout"),
            bind_group_layouts: &[bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Basic Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[EngineeringVertex::desc()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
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
            depth_stencil: if with_depth {
                Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                })
            } else {
                None
            },
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        Ok(pipeline)
    }
    
    async fn create_resolve_pipeline(
        device: &wgpu::Device,
        bind_group_layout: &wgpu::BindGroupLayout,
        surface_format: wgpu::TextureFormat,
    ) -> Result<wgpu::RenderPipeline, RendererError> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Resolve Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/resolve.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Resolve Pipeline Layout"),
            bind_group_layouts: &[bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Resolve Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[],  // No vertex buffers for fullscreen triangle
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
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

        Ok(pipeline)
    }
    
    fn create_point_pipeline(
        device: &wgpu::Device,
        bind_group_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        stride: u32,
    ) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Point Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/points.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Point Pipeline Layout"),
            bind_group_layouts: &[bind_group_layout],
            push_constant_ranges: &[],
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Point Pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[PointVertex::desc_strided(stride)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        })
    }

    /// Update uniform buffer with camera data
    pub fn update_uniforms(&mut self, view_proj: Mat4) {
        let mut uniforms = crate::types::Uniforms::new();
        uniforms.view_proj = view_proj.to_cols_array_2d();
        uniforms.screen_size = [self.config.width as f32, self.config.height as f32];
        uniforms._padding = [self.point_size, 0.0]; // read as `point_size` by points.wgsl
        self.queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
    }
    
    /// Begin a render pass
    pub fn begin_render_pass<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        view: &'a wgpu::TextureView,
    ) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Main Render Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        })
    }
    
    /// Get renderer stats
    pub fn stats(&self) -> crate::RendererStats {
        crate::RendererStats {
            frame_count: self.frame_count,
            frame_time_ms: self.last_frame_time * 1000.0,
            node_count: 0,
            mesh_count: self.meshes.len() + self.points.len(),
        }
    }
    
    /// Begin a frame
    pub fn begin_frame(&mut self) {
        self.frame_start = Some(Instant::now());
    }
    
    /// End frame and record stats
    pub fn end_frame(&mut self) {
        if let Some(start) = self.frame_start {
            self.last_frame_time = start.elapsed().as_secs_f32();
            self.frame_count += 1;
        }
    }

    /// Resize the renderer
    pub fn resize(&mut self, size: (u32, u32)) {
        self.config.width = size.0;
        self.config.height = size.1;
        // Recreate post-processing pipeline with new size
        if let Some(post_process) = &mut self.post_process {
            let _ = post_process.resize(&self.device, &self.queue, size);
        }
    }

    /// Add a mesh to the renderer
    pub fn add_mesh(&mut self, mesh_data: crate::renderable::MeshData) -> Result<(), crate::error::RendererError> {
        let mesh_buffers = MeshBuffers::new(&self.device, mesh_data)?;
        self.meshes.push(mesh_buffers);
        Ok(())
    }

    /// Add a mesh owned by `group` (e.g. a tile id)
    pub fn add_mesh_to_group(&mut self, group: u32, mesh_data: crate::renderable::MeshData) -> Result<(), crate::error::RendererError> {
        let mut mesh_buffers = MeshBuffers::new(&self.device, mesh_data)?;
        mesh_buffers.group = group;
        self.meshes.push(mesh_buffers);
        Ok(())
    }

    /// Upload a batch of points owned by `group`
    pub fn add_points(&mut self, group: u32, points: &[PointVertex]) {
        if points.is_empty() {
            return;
        }
        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Point Buffer"),
            contents: bytemuck::cast_slice(points),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.points.push(PointBuffers { buffer, count: points.len() as u32, group });
    }

    /// Drop every mesh and point batch owned by `group`
    pub fn remove_group(&mut self, group: u32) {
        self.meshes.retain(|m| m.group != group);
        self.points.retain(|p| p.group != group);
    }

    /// Restrict drawing to these groups (`None` draws everything)
    pub fn set_visible_groups(&mut self, groups: Option<HashSet<u32>>) {
        self.visible_groups = groups;
    }

    /// Total points / triangles currently uploaded
    pub fn point_count(&self) -> u64 {
        self.points.iter().map(|p| p.count as u64).sum()
    }
    pub fn triangle_count(&self) -> u64 {
        self.meshes.iter().map(|m| (m.index_count / 3) as u64).sum()
    }

    fn group_visible(&self, group: u32) -> bool {
        self.visible_groups.as_ref().map_or(true, |v| v.contains(&group))
    }

    /// Clear all meshes and points
    pub fn clear_meshes(&mut self) {
        self.meshes.clear();
        self.points.clear();
    }

    /// Create a depth texture
    pub fn create_depth_texture(&self, width: u32, height: u32) -> wgpu::TextureView {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Depth Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Create an HDR texture
    pub fn create_hdr_texture(&self, width: u32, height: u32) -> wgpu::TextureView {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("HDR Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Update post-processing views
    pub fn update_post_process_views(&mut self, hdr_view: wgpu::TextureView, depth_view: wgpu::TextureView) {
        if let Some(post_process) = &mut self.post_process {
            post_process.set_hdr_view(hdr_view);
            post_process.set_depth_view(depth_view);
        }
    }

    /// Render a frame with shadows and post-processing
    pub fn render_frame(
        &mut self,
        view_proj: Mat4,
        camera_pos: Vec3,
        output_view: &wgpu::TextureView,
        depth_view: Option<&wgpu::TextureView>,
        hdr_view: Option<&wgpu::TextureView>,
    ) -> Result<(), RendererError> {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Frame Encoder"),
        });
        
        // Update main uniforms
        self.update_uniforms(view_proj);
        
        // Update shadow maps if enabled
        if let Some(shadow_maps) = &mut self.shadow_maps {
            // Compute light view-projection matrices for cascaded shadow maps
            // Use a directional light from above (sun-like)
            let light_dir = Vec3::new(0.5, -1.0, 0.3).normalize();
            let light_view = Mat4::look_at_rh(
                camera_pos - light_dir * 50.0,  // Light position
                camera_pos,                       // Look at camera
                Vec3::Y                           // Up vector
            );
            
            // Extract camera frustum corners for cascade splits
            let inv_view_proj = view_proj.inverse();
            let light_view_proj = shadow_maps.compute_cascade_view_projs(
                &inv_view_proj,
                light_view,
                camera_pos,
                0.1,
                1000.0,
            );
            
            shadow_maps.update(&self.queue, light_view_proj, 0.1, 1000.0);
        }
        
        // Determine render target (HDR for post-processing, or direct output)
        let render_target = if self.post_process.is_some() {
            hdr_view.expect("HDR view required for post-processing")
        } else {
            output_view
        };
        
        let depth_target = depth_view;
        
        // Normal rendering pass (for SSAO)
        if let Some(normal_pipeline) = &self.normal_pipeline {
            if let Some(post_process) = &mut self.post_process {
                if let Some(normal_view) = &post_process.normal_view {
                    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Normal Pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: normal_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: depth_target.map(|view| wgpu::RenderPassDepthStencilAttachment {
                            view,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(1.0),
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    
                    render_pass.set_pipeline(normal_pipeline);
                    render_pass.set_bind_group(0, &self.bind_group, &[]);
                    // Draw all meshes for normal texture (with instancing support)
                    for mesh in &self.meshes {
                        render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                        if let Some(instance_buffer) = &mesh.instance_buffer {
                            render_pass.set_vertex_buffer(1, instance_buffer.slice(..));
                            render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            render_pass.draw_indexed(0..mesh.index_count, 0, 0..mesh.instance_count);
                        } else {
                            render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            render_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                        }
                    }
                }
            }
        }
        
        // Main render pass with PBR pipeline
        let mut points_drawn = 0u64;
        let mut draw_calls = 0u32;
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Main Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: render_target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(self.clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: depth_target.map(|view| wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            
            // Use PBR instanced pipeline for meshes with instances, regular PBR for others
            // Group meshes by material to reduce bind group changes
            let mut instanced_by_material: std::collections::HashMap<&str, Vec<&MeshBuffers>> = std::collections::HashMap::new();
            let mut regular_by_material: std::collections::HashMap<&str, Vec<&MeshBuffers>> = std::collections::HashMap::new();
            let use_pbr = self.pbr_pipeline.is_some() || self.pbr_instanced_pipeline.is_some();
            
            for mesh in self.meshes.iter().filter(|m| use_pbr && self.show_meshes && self.group_visible(m.group)) {
                if mesh.instance_buffer.is_some() {
                    instanced_by_material.entry(&mesh.material_name).or_default().push(mesh);
                } else {
                    regular_by_material.entry(&mesh.material_name).or_default().push(mesh);
                }
            }
            
            let has_instances = !instanced_by_material.is_empty();
            
            if has_instances {
                // Use instanced pipeline for meshes with instances
                if let Some(instanced_pipeline) = &self.pbr_instanced_pipeline {
                    if let Some(material_manager) = &self.material_manager {
                        render_pass.set_pipeline(instanced_pipeline);
                        render_pass.set_bind_group(0, &self.bind_group, &[]);
                        
                        // Draw instanced meshes grouped by material
                        for (material_name, meshes) in &instanced_by_material {
                            // Set material bind group at group 1 (once per material)
                            if let Some(bind_group) = material_manager.get_material_bind_group(material_name) {
                                render_pass.set_bind_group(1, bind_group, &[]);
                            }
                            
                            // Draw all meshes with this material
                            for mesh in meshes {
                                render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                                if let Some(instance_buffer) = &mesh.instance_buffer {
                                    render_pass.set_vertex_buffer(1, instance_buffer.slice(..));
                                    render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                                    render_pass.draw_indexed(0..mesh.index_count, 0, 0..mesh.instance_count);
                                }
                            }
                        }
                    }
                }
                
                // Draw non-instanced meshes with regular PBR pipeline
                if let Some(regular_pipeline) = &self.pbr_pipeline {
                    if let Some(material_manager) = &self.material_manager {
                        render_pass.set_pipeline(regular_pipeline);
                        render_pass.set_bind_group(0, &self.bind_group, &[]);
                        
                        for (material_name, meshes) in &regular_by_material {
                            // Set material bind group at group 1 (once per material)
                            if let Some(bind_group) = material_manager.get_material_bind_group(material_name) {
                                render_pass.set_bind_group(1, bind_group, &[]);
                            }
                            
                            // Draw all meshes with this material
                            for mesh in meshes {
                                render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                                render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                                render_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                            }
                        }
                    }
                }
            } else {
                // Fallback to basic pipeline
                if let Some(basic_pipeline) = &self.render_pipeline {
                    render_pass.set_pipeline(basic_pipeline);
                    render_pass.set_bind_group(0, &self.bind_group, &[]);
                    // Draw all meshes (with instancing support)
                    for mesh in self.meshes.iter().filter(|m| self.show_meshes && self.group_visible(m.group)) {
                        render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                        if let Some(instance_buffer) = &mesh.instance_buffer {
                            render_pass.set_vertex_buffer(1, instance_buffer.slice(..));
                            render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            render_pass.draw_indexed(0..mesh.index_count, 0, 0..mesh.instance_count);
                        } else {
                            render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            render_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                        }
                    }
                }
            }

            // Point clouds (LiDAR)
            if self.show_points && depth_target.is_some() {
                let (stride, pipeline) = match self.point_stride {
                    s if s >= 4 => (4, self.point_pipelines_thin.get(1)),
                    2 | 3 => (2, self.point_pipelines_thin.first()),
                    _ => (1, self.point_pipeline.as_ref()),
                };
                if let Some(point_pipeline) = pipeline {
                    render_pass.set_pipeline(point_pipeline);
                    render_pass.set_bind_group(0, &self.bind_group, &[]);
                    for batch in self.points.iter().filter(|p| self.group_visible(p.group)) {
                        let n = batch.count / stride;
                        if n == 0 {
                            continue;
                        }
                        render_pass.set_vertex_buffer(0, batch.buffer.slice(..));
                        render_pass.draw(0..6, 0..n);
                        points_drawn += n as u64;
                        draw_calls += 1;
                    }
                }
            }
        }
        self.last_points_drawn = points_drawn;
        self.last_draw_calls = draw_calls;
        
        // Post-processing pass
        if let Some(post_process) = &mut self.post_process {
            post_process.process(&mut encoder, render_target, output_view, view_proj, camera_pos, (self.config.width, self.config.height))?;
        }
        // Without post-processing the main pass rendered straight into `output_view`,
        // so no resolve pass is needed. (The old resolve shader is a placeholder that
        // outputs solid white and covered the whole frame.)
        
        self.queue.submit(std::iter::once(encoder.finish()));
        
        self.frame_count += 1;
        
        Ok(())
    }
}