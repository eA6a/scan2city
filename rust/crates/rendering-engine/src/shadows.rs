//! Shadow mapping system with cascaded shadow maps (CSM)

use crate::error::RendererError;
use wgpu::util::DeviceExt;
use glam::{Mat4, Vec3, Vec4};
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;

/// Shadow mapping configuration
#[derive(Debug, Clone, Copy)]
pub struct ShadowConfig {
    /// Number of cascades (1-4)
    pub cascade_count: u32,
    /// Shadow map resolution per cascade
    pub resolution: u32,
    /// Cascade split lambda (0.0 = uniform, 1.0 = logarithmic)
    pub split_lambda: f32,
    /// Shadow bias
    pub depth_bias: f32,
    /// Normal offset bias
    pub normal_bias: f32,
    /// Shadow distance
    pub max_distance: f32,
}

impl Default for ShadowConfig {
    fn default() -> Self {
        Self {
            cascade_count: 4,
            resolution: 2048,
            split_lambda: 0.95,
            depth_bias: 0.005,
            normal_bias: 0.01,
            max_distance: 1000.0,
        }
    }
}

/// Cascade split distances
#[derive(Debug, Clone, Copy)]
pub struct CascadeSplits {
    pub splits: [f32; 4],
    pub count: u32,
}

impl CascadeSplits {
    pub fn new(config: &ShadowConfig, near: f32, far: f32) -> Self {
        let count = config.cascade_count.min(4) as usize;
        let mut splits = [0.0; 4];
        
        for i in 0..count {
            let idm = i as f32 / count as f32;
            let idm1 = (i + 1) as f32 / count as f32;
            
            // Logarithmic split
            let log = near * (far / near).powf(idm1);
            // Uniform split
            let uniform = near + (far - near) * idm1;
            
            splits[i] = config.split_lambda * log + (1.0 - config.split_lambda) * uniform;
        }
        
        Self { splits, count: config.cascade_count }
    }
    
    pub fn get_split(&self, index: usize) -> f32 {
        if index == 0 { return 0.0; }
        self.splits[index - 1]
    }
}

/// Shadow uniform buffer for cascaded shadow maps
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadowUniforms {
    pub view_proj: [[[f32; 4]; 4]; 4], // 4 cascade matrices
    pub cascade_splits: [f32; 4],
    pub shadow_bias: f32,
    pub shadow_normal_bias: f32,
    pub cascade_count: u32,
    pub _padding: [f32; 2],
}

impl ShadowUniforms {
    pub fn new() -> Self {
        Self {
            view_proj: [Mat4::IDENTITY.to_cols_array_2d(); 4],
            cascade_splits: [0.0; 4],
            shadow_bias: 0.005,
            shadow_normal_bias: 0.01,
            cascade_count: 4,
            _padding: [0.0; 2],
        }
    }
    
    pub fn update(&mut self, view_proj: [Mat4; 4], splits: &CascadeSplits, config: &ShadowConfig) {
        for i in 0..4 {
            self.view_proj[i] = view_proj[i].to_cols_array_2d();
        }
        for i in 0..4 {
            self.cascade_splits[i] = splits.splits[i];
        }
        self.shadow_bias = config.depth_bias;
        self.shadow_normal_bias = config.normal_bias;
        self.cascade_count = config.cascade_count;
    }
}

/// Shadow map resources
pub struct ShadowMaps {
    pub textures: Vec<wgpu::Texture>,
    pub views: Vec<wgpu::TextureView>,
    pub samplers: Vec<wgpu::Sampler>,
    pub uniform_buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub config: ShadowConfig,
    pub cascade_splits: CascadeSplits,
}

impl ShadowMaps {
    pub fn new(
        device: &Arc<wgpu::Device>,
        queue: &Arc<wgpu::Queue>,
        config: ShadowConfig,
        camera_near: f32,
        camera_far: f32,
    ) -> Result<Self, RendererError> {
        let cascade_splits = CascadeSplits::new(&config, camera_near, camera_far);
        
        // Create shadow map textures
        let mut textures = Vec::new();
        let mut views = Vec::new();
        let mut samplers = Vec::new();
        
        for i in 0..config.cascade_count {
            let size = config.resolution;
            
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&format!("Shadow Map Cascade {}", i)),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some(&format!("Shadow Map View Cascade {}", i)),
                format: Some(wgpu::TextureFormat::Depth32Float),
                dimension: Some(wgpu::TextureViewDimension::D2),
                aspect: wgpu::TextureAspect::All,
                base_mip_level: 0,
                mip_level_count: Some(1),
                base_array_layer: 0,
                array_layer_count: Some(1),
            });
            
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(&format!("Shadow Sampler Cascade {}", i)),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Nearest,
                lod_min_clamp: 0.0,
                lod_max_clamp: 100.0,
                compare: Some(wgpu::CompareFunction::LessEqual),
                anisotropy_clamp: 1,
                border_color: None,
            });
            
            textures.push(texture);
            views.push(view);
            samplers.push(sampler);
        }
        
        // Create uniform buffer
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Shadow Uniform Buffer"),
            contents: bytemuck::bytes_of(&ShadowUniforms::new()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        
        // Create bind group layout
        let mut entries = vec![
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ];
        
        // Add texture and sampler entries for each cascade
        for i in 0..config.cascade_count as u32 {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 1 + i * 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 2 + i * 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            });
        }
        
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Shadow Bind Group Layout"),
            entries: &entries,
        });
        
        // Create bind group
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            },
        ];
        
        for i in 0..config.cascade_count as u32 {
            entries.push(wgpu::BindGroupEntry {
                binding: 1 + i * 2,
                resource: wgpu::BindingResource::TextureView(&views[i as usize]),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + i * 2,
                resource: wgpu::BindingResource::Sampler(&samplers[i as usize]),
            });
        }
        
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Shadow Bind Group"),
            layout: &bind_group_layout,
            entries: &entries,
        });
        
        Ok(Self {
            textures,
            views,
            samplers,
            uniform_buffer,
            bind_group,
            bind_group_layout,
            config,
            cascade_splits,
        })
    }
    
    pub fn update(&mut self, queue: &Arc<wgpu::Queue>, view_proj: [Mat4; 4], camera_near: f32, camera_far: f32) {
        self.cascade_splits = CascadeSplits::new(&self.config, 0.1, 1000.0);
        
        let mut uniforms = ShadowUniforms::new();
        uniforms.update(view_proj, &CascadeSplits::new(&self.config, 0.1, 1000.0), &self.config);
        
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
    }
    
    pub fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }
    
    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }
    
    pub fn cascade_count(&self) -> u32 {
        self.config.cascade_count
    }
    
    pub fn views(&self) -> &[wgpu::TextureView] {
        &self.views
    }
    
    /// Compute cascade view-projection matrices for all cascades
    pub fn compute_cascade_view_projs(
        &self,
        inv_view_proj: &Mat4,
        light_view: Mat4,
        camera_pos: Vec3,
        camera_near: f32,
        camera_far: f32,
    ) -> [Mat4; 4] {
        let mut cascade_view_projs = [Mat4::IDENTITY; 4];
        
        // Recreate cascade splits with current camera near/far
        let cascade_splits = CascadeSplits::new(&self.config, camera_near, camera_far);
        
        // Extract camera view and projection from inverse view-proj
        // This is approximate - in practice you'd pass them separately
        // For now, use a simplified approach
        let light_dir = Vec3::new(0.5, -1.0, 0.3).normalize();
        
        for i in 0..self.config.cascade_count as usize {
            if i < cascade_splits.splits.len() - 1 {
                let near = cascade_splits.splits[i];
                let far = cascade_splits.splits[i + 1];
                
                // Use the accurate computation function
                cascade_view_projs[i] = compute_cascade_view_proj_accurate(
                    light_dir,
                    light_view,
                    *inv_view_proj, // Approximate - using inv_view_proj as camera view
                    (near, far),
                );
            }
        }
        
        cascade_view_projs
    }
}

/// Light source for shadow casting
#[derive(Debug, Clone, Copy)]
pub struct DirectionalLight {
    pub direction: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub shadow_config: ShadowConfig,
}

impl DirectionalLight {
    pub fn new(direction: Vec3, color: Vec3, intensity: f32) -> Self {
        Self {
            direction: direction.normalize(),
            color,
            intensity,
            shadow_config: ShadowConfig::default(),
        }
    }
    
    pub fn with_shadow_config(mut self, config: ShadowConfig) -> Self {
        self.shadow_config = config;
        self
    }
}

/// Compute light view-projection matrix for a cascade
/// Computes the frustum corners for the cascade split and fits an orthographic projection
pub fn compute_cascade_view_proj(
    light: &DirectionalLight,
    camera_view: Mat4,
    cascade_split: (f32, f32),
    shadow_config: &ShadowConfig,
) -> Mat4 {
    let (near, far) = cascade_split;
    let light_dir = light.direction;
    
    // Get camera projection parameters from the view matrix
    // Extract frustum corners in view space
    let inv_view = camera_view.inverse();
    
    // Frustum corners in NDC space (-1 to 1)
    let ndc_corners = [
        Vec4::new(-1.0, -1.0, -1.0, 1.0), // near bottom-left
        Vec4::new( 1.0, -1.0, -1.0, 1.0), // near bottom-right
        Vec4::new( 1.0,  1.0, -1.0, 1.0), // near top-right
        Vec4::new(-1.0,  1.0, -1.0, 1.0), // near top-left
        Vec4::new(-1.0, -1.0,  1.0, 1.0), // far bottom-left
        Vec4::new( 1.0, -1.0,  1.0, 1.0), // far bottom-right
        Vec4::new( 1.0,  1.0,  1.0, 1.0), // far top-right
        Vec4::new(-1.0,  1.0,  1.0, 1.0), // far top-left
    ];
    
    // We need the camera projection matrix to get the correct NDC to view transform
    // For now, approximate by using the cascade split distances directly
    // The cascade splits are in world space distance from camera
    
    // Transform NDC corners to world space for near and far planes of this cascade
    let mut world_corners = [Vec3::ZERO; 8];
    
    // Approximate: assume perspective projection with standard parameters
    // The cascade splits are world-space distances
    for i in 0..4 {
        // Near plane corners
        let z = near;
        let x = (ndc_corners[i].x * z).abs(); // Simplified: assume 45 deg FOV
        let y = (ndc_corners[i].y * z).abs();
        world_corners[i] = Vec3::new(ndc_corners[i].x * z, ndc_corners[i].y * z, z);
        
        // Far plane corners
        let z = far;
        world_corners[i + 4] = Vec3::new(ndc_corners[i].x * z, ndc_corners[i].y * z, z);
    }
    
    // Transform corners from view space to world space
    let inv_view = camera_view.inverse();
    for i in 0..8 {
        let view_pos = Vec4::new(world_corners[i].x, world_corners[i].y, world_corners[i].z, 1.0);
        let world_pos = inv_view * view_pos;
        world_corners[i] = world_pos.truncate();
    }
    
    // Compute bounding box of frustum corners in light space
    let light_view = Mat4::look_at_rh(
        Vec3::ZERO, // We'll center on the frustum
        light_dir,
        Vec3::Y,
    );
    
    // Transform corners to light space to find bounds
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    
    for corner in &world_corners {
        let light_space = light_view * corner.extend(1.0);
        let ls = light_space.truncate();
        min = min.min(ls);
        max = max.max(ls);
    }
    
    // Center the light view on the frustum
    let center = (min + max) * 0.5;
    let light_view = Mat4::look_at_rh(
        center - light_dir * 100.0,
        center,
        Vec3::Y,
    );
    
    // Create orthographic projection that tightly bounds the frustum
    let light_proj = Mat4::orthographic_rh(
        min.x, max.x,
        min.y, max.y,
        min.z - 100.0, max.z + 100.0, // Extend depth range for objects casting shadows
    );
    
    light_proj * light_view
}

/// Properly compute cascade view-projection matrices using frustum corner bounding
pub fn compute_cascade_view_proj_accurate(
    light_dir: Vec3,
    camera_view: Mat4,
    camera_proj: Mat4,
    cascade_split: (f32, f32),
) -> Mat4 {
    let (near, far) = cascade_split;
    
    // Get frustum corners in world space
    let inv_view_proj = (camera_proj * camera_view).inverse();
    
    let ndc_corners = [
        Vec4::new(-1.0, -1.0, -1.0, 1.0),
        Vec4::new( 1.0, -1.0, -1.0, 1.0),
        Vec4::new( 1.0,  1.0, -1.0, 1.0),
        Vec4::new(-1.0,  1.0, -1.0, 1.0),
        Vec4::new(-1.0, -1.0,  1.0, 1.0),
        Vec4::new( 1.0, -1.0,  1.0, 1.0),
        Vec4::new( 1.0,  1.0,  1.0, 1.0),
        Vec4::new(-1.0,  1.0,  1.0, 1.0),
    ];
    
    let mut world_corners = [Vec3::ZERO; 8];
    for i in 0..8 {
        let ndc = ndc_corners[i];
        // For near plane corners, use -1 depth; for far, use 1 depth
        let z = if i < 4 { -1.0 } else { 1.0 };
        let clip = Vec4::new(ndc.x, ndc.y, z, 1.0);
        let world = inv_view_proj * clip;
        world_corners[i] = (world / world.w).truncate();
    }
    
    // Interpolate corners for cascade split
    // Split the frustum along the view direction
    let view_dir = -(camera_view * Vec4::Z).truncate().normalize();
    let cam_pos = camera_view.inverse() * Vec4::new(0.0, 0.0, 0.0, 1.0);
    let cam_pos = cam_pos.truncate();
    
    let mut cascade_corners = [Vec3::ZERO; 8];
    for i in 0..8 {
        let corner = world_corners[i];
        let to_corner = corner - cam_pos;
        let dist = to_corner.dot(view_dir);
        
        // Linear interpolation between near and far planes of cascade
        let t = (dist - near) / (far - near);
        let clamped_t = t.clamp(0.0, 1.0);
        
        // Find near and far corners for this cascade
        // This is a simplified approach - proper implementation would split the frustum
        let near_corner = cam_pos + view_dir * near + (corner - cam_pos).reject_from(view_dir);
        let far_corner = cam_pos + view_dir * far + (corner - cam_pos).reject_from(view_dir);
        
        if i < 4 {
            cascade_corners[i] = near_corner;
        } else {
            cascade_corners[i] = far_corner;
        }
    }
    
    // Transform corners to light space
    let light_view = Mat4::look_at_rh(
        Vec3::ZERO,
        light_dir,
        Vec3::Y,
    );
    
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    
    for corner in &cascade_corners {
        let ls = (light_view * corner.extend(1.0)).truncate();
        min = min.min(ls);
        max = max.max(ls);
    }
    
    // Add padding
    let padding = (max - min) * 0.1;
    min -= padding;
    max += padding;
    
    // Center the view
    let center = (min + max) * 0.5;
    let light_view = Mat4::look_at_rh(
        center - light_dir * 100.0,
        center,
        Vec3::Y,
    );
    
    let light_proj = Mat4::orthographic_rh(
        min.x, max.x,
        min.y, max.y,
        min.z, max.z,
    );
    
    light_proj * light_view
}

/// Compute all cascade view-projection matrices for a directional light
pub fn compute_all_cascade_view_projs(
    light: &DirectionalLight,
    camera_view: Mat4,
    camera_proj: Mat4,
    shadow_config: &ShadowConfig,
    camera_near: f32,
    camera_far: f32,
) -> [Mat4; 4] {
    let cascade_splits = CascadeSplits::new(shadow_config, camera_near, camera_far);
    let mut view_projs = [Mat4::IDENTITY; 4];
    
    for i in 0..shadow_config.cascade_count as usize {
        let split_start = if i == 0 { camera_near } else { cascade_splits.splits[i - 1] };
        let split_end = cascade_splits.splits[i];
        
        view_projs[i] = compute_cascade_view_proj_accurate(
            light.direction,
            camera_view,
            camera_proj,
            (split_start, split_end),
        );
    }
    
    view_projs
}