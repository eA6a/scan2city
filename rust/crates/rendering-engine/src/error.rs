//! Renderer error types

use thiserror::Error;

#[derive(Debug, Error)]
pub enum RendererError {
    #[error("No surface provided")]
    NoSurface,
    #[error("No adapter found")]
    NoAdapter,
    #[error("Device request failed: {0}")]
    DeviceRequestFailed(#[from] wgpu::RequestDeviceError),
    #[error("Surface configuration failed")]
    SurfaceConfigurationFailed,
    #[error("Buffer creation failed: {0}")]
    BufferCreationFailed(String),
    #[error("Pipeline creation failed: {0}")]
    PipelineCreationFailed(String),
    #[error("Shader compilation failed: {0}")]
    ShaderCompilationFailed(String),
    #[error("Invalid geometry: {0}")]
    InvalidGeometry(String),
    #[error("Unsupported geometry type: {0}")]
    UnsupportedGeometryType(String),
    #[error("Texture creation failed: {0}")]
    TextureCreationFailed(String),
    #[error("Command buffer error: {0}")]
    CommandBufferError(String),
    #[error("Surface lost")]
    SurfaceLost,
    #[error("Out of memory")]
    OutOfMemory,
    #[error("Feature not supported: {0}")]
    FeatureNotSupported(String),
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Image error: {0}")]
    ImageError(String),
}

impl From<wgpu::SurfaceError> for RendererError {
    fn from(err: wgpu::SurfaceError) -> Self {
        match err {
            wgpu::SurfaceError::Lost => RendererError::SurfaceLost,
            wgpu::SurfaceError::OutOfMemory => RendererError::OutOfMemory,
            wgpu::SurfaceError::Timeout => RendererError::CommandBufferError("Surface timeout".into()),
            wgpu::SurfaceError::Outdated => RendererError::SurfaceConfigurationFailed,
        }
    }
}

impl From<std::io::Error> for RendererError {
    fn from(e: std::io::Error) -> Self {
        RendererError::IoError(e.to_string())
    }
}

impl From<image::ImageError> for RendererError {
    fn from(e: image::ImageError) -> Self {
        RendererError::ImageError(e.to_string())
    }
}