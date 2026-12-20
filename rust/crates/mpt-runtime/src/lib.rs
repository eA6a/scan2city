//! MPT3D streaming runtime: the one 3D engine core shared by the web (WASM), iOS and Android.
//!
//! The host (three.js, a MapLibre Native layer on Metal / Vulkan / GL) owns fetching, GPU upload
//! and drawing. This crate owns every decision that must be identical on all of them:
//!
//! * [`lod::Runtime`]: which tiles to draw, which to load next and which to evict (screen-space
//!   error, frustum culling, refine add/replace without holes, load priority, LRU memory budget).
//! * [`geo`]: where a tileset sits, either in the platform's site frame or on a Web Mercator map
//!   (the matrix a MapLibre layer multiplies with its projection matrix).
//! * [`pick`]: which feature (building, unit) a ray hits in a decoded tile.

pub mod geo;
pub mod lod;
pub mod math;
pub mod pick;

pub use lod::{Camera, Options, Runtime, TileState, Update};
