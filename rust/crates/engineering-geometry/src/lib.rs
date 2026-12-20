//! Engineering Geometry Kernel
//!
//! Core geometry types, operations, and validation for engineering-grade
//! geospatial applications. This crate provides the mathematical foundation
//! for all engineering geometry in the platform.

pub mod primitives;
pub mod geometries;
pub mod attributes;
pub mod validation;
pub mod precision;
pub mod operations;

// Re-exports for convenience
pub use primitives::*;
pub use geometries::*;
pub use attributes::*;
pub use validation::*;
pub use precision::*;
pub use operations::*;

// Simple RenderableGeometry trait (without wgpu dependencies)
// Full implementation with wgpu is in rendering-engine crate
pub trait RenderableGeometry {
    /// Convert to renderable mesh data (placeholder - full implementation in rendering-engine)
    fn to_renderable(&self) -> Result<(), String> {
        Err("Render feature requires rendering-engine crate".to_string())
    }

    /// Get bounding box for frustum culling
    fn bounding_box(&self) -> ();

    /// Get feature type for rendering pipeline selection
    fn feature_type(&self) -> ();
}

// Implement for Point3D
impl RenderableGeometry for crate::primitives::Point3D {
    fn bounding_box(&self) -> () { () }
    fn feature_type(&self) -> () { () }
}

// Implement for EngineeringLineString
impl RenderableGeometry for crate::geometries::EngineeringLineString {
    fn bounding_box(&self) -> () { () }
    fn feature_type(&self) -> () { () }
}

// Implement for EngineeringPolygon
impl RenderableGeometry for crate::geometries::EngineeringPolygon {
    fn bounding_box(&self) -> () { () }
    fn feature_type(&self) -> () { () }
}

// Implement for EngineeringGeometryCollection
impl RenderableGeometry for crate::geometries::EngineeringGeometryCollection {
    fn bounding_box(&self) -> () { () }
    fn feature_type(&self) -> () { () }
}