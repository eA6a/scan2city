//! Primitive types for engineering-terrain

use engineering_geometry::primitives::*;

/// Re-export all primitives from engineering_geometry
pub use engineering_geometry::primitives::*;

/// Tolerance constants
pub mod tolerance {
    pub use engineering_geometry::precision::tolerance::*;
}