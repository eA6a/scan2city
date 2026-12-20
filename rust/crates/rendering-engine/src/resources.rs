//! Resource management for textures, samplers, and buffers

use crate::error::RendererError;
use wgpu::util::DeviceExt;
use std::sync::Arc;
use std::collections::HashMap;

/// Handle to a texture resource
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureHandle(pub u64);

/// Handle to a sampler resource
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SamplerHandle(pub u64);

/// Handle to a buffer resource
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BufferHandle(pub u64);

/// Texture resource with view and metadata
pub struct TextureResource {
    pub handle: TextureHandle,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub width: u32,
    pub height: u32,
    pub label: String,
}

/// Sampler resource
pub struct SamplerResource {
    pub handle: SamplerHandle,
    pub sampler: wgpu::Sampler,
    pub label: String,
}

/// Buffer resource
pub struct BufferResource {
    pub handle: BufferHandle,
    pub buffer: wgpu::Buffer,
    pub size: u64,
    pub usage: wgpu::BufferUsages,
    pub label: String,
}

/// Resource manager for all GPU resources
pub struct ResourceManager {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    
    textures: HashMap<TextureHandle, TextureResource>,
    samplers: HashMap<SamplerHandle, SamplerResource>,
    buffers: HashMap<BufferHandle, BufferResource>,
    
    next_texture_id: u64,
    next_sampler_id: u64,
    next_buffer_id: u64,
}

impl ResourceManager {
    pub fn new(device: Arc<wgpu::Device>, queue: Arc<wgpu::Queue>) -> Self {
        Self {
            device,
            queue,
            textures: HashMap::new(),
            samplers: HashMap::new(),
            buffers: HashMap::new(),
            next_texture_id: 1,
            next_sampler_id: 1,
            next_buffer_id: 1,
        }
    }

    pub fn create_buffer(&mut self, label: &str, size: u64, usage: wgpu::BufferUsages) -> Result<BufferHandle, RendererError> {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        });

        let handle = BufferHandle(self.next_buffer_id);
        self.next_buffer_id += 1;

        let resource = BufferResource {
            handle,
            buffer,
            size,
            usage,
            label: label.to_string(),
        };

        self.buffers.insert(handle, resource);
        Ok(handle)
    }

    pub fn get_buffer(&self, handle: BufferHandle) -> Option<&wgpu::Buffer> {
        self.buffers.get(&handle).map(|r| &r.buffer)
    }
}