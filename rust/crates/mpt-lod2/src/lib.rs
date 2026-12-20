//! LoD2 buildings from footprints and roof attributes.

pub mod batch;
pub mod expr;
pub mod mesh;
pub mod roof;
pub mod skeleton;
pub mod style;
#[cfg(feature = "mlt")]
pub mod tile;

pub use batch::{build_batch, shape_code, BatchStats, ShapeCache, ATTRS};
pub use mesh::{Mesh, Vertex, ROOF, WALL};
pub use roof::{build, build_graded, Roof, RoofShape, SkeletonLevel};
