//! Native wgpu rendering engine for engineering geometry - Minimal M8 implementation
//!
//! This crate provides the foundational wgpu-based renderer for engineering geometry.
//! Full PBR, shadows, and Three.js parity will be implemented in stages.

pub mod renderable;
pub mod error;
pub mod materials;
pub mod visual_regression;
pub mod renderer;
pub mod camera;
pub mod shadows;
pub mod pbr;
pub mod post_process;
pub mod types;
pub mod geometry_integration;

pub use visual_regression::VisualRegressionConfig;
pub use types::{Uniforms, TextureDescriptor, oct_encode, oct_decode, SamplerDescriptor};
pub use renderable::{Renderable, EngineeringVertex, MeshData, Material, FeatureType, AlphaMode, BoundingBox, RenderableGeometry, RenderableError};
pub use pbr::PbrMaterial;
pub use renderer::{WgpuRenderer, MeshBuffers, PointVertex};

/// Main renderer configuration
#[derive(Debug, Clone)]
pub struct RendererConfig {
    pub width: u32,
    pub height: u32,
    pub sample_count: u32,
    pub vsync: bool,
    pub enable_shadows: bool,
    pub enable_pbr: bool,
}

impl Default for RendererConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            sample_count: 1,
            vsync: true,
            enable_shadows: true,
            enable_pbr: true,
        }
    }
}

/// Renderer builder for fluent construction
pub struct RendererBuilder {
    config: RendererConfig,
}

impl RendererBuilder {
    pub fn new() -> Self {
        Self {
            config: RendererConfig::default(),
        }
    }

    pub fn with_size(mut self, width: u32, height: u32) -> Self {
        self.config.width = width;
        self.config.height = height;
        self
    }

    pub fn build_headless(self) -> Result<WgpuRenderer, crate::error::RendererError> {
        pollster::block_on(async { WgpuRenderer::new_headless(self.config).await })
    }
}

/// Renderer statistics
#[derive(Debug, Clone)]
pub struct RendererStats {
    pub frame_count: u64,
    pub frame_time_ms: f32,
    pub node_count: usize,
    pub mesh_count: usize,
}

/// Preferred backend name function (maintains compatibility)
pub fn preferred_backend_name(webgpu_available: bool) -> &'static str {
    if webgpu_available {
        "webgpu"
    } else {
        "webgl2-fallback"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_backend_name() {
        assert_eq!(preferred_backend_name(true), "webgpu");
        assert_eq!(preferred_backend_name(false), "webgl2-fallback");
    }

    #[test]
    fn test_uniforms() {
        let uniforms = crate::types::Uniforms::new();
        assert_eq!(uniforms.screen_size, [1920.0, 1080.0]);
    }
}