//! `tileset.json`: the spatial hierarchy over `.mpt` tiles, with geometric error for LOD selection
//! and a georeference so LiDAR, city context and models line up on the same site.

use crate::Bounds;
use serde::{Deserialize, Serialize};

pub const TILESET_FORMAT: &str = "mpt-tileset";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tileset {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// What the tileset holds: "model", "city", "lidar" or "mixed".
    pub kind: String,
    pub crs: Crs,
    pub root: TileNode,
    #[serde(default)]
    pub stats: Stats,
}

/// Local frame: metres, x east, y up, z south (three.js convention, north = -z), origin at
/// `origin` (WGS84). `projected` keeps the source CRS and the origin in it, when there was one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Crs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<GeoOrigin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projected: Option<Projected>,
    /// Degrees clockwise from true north that the frame's -z axis points to (0 = true-north ENU;
    /// a master-plan site frame is rotated to line up with its streets).
    #[serde(default)]
    pub rotation: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct GeoOrigin {
    pub lat: f64,
    pub lon: f64,
    /// Ellipsoidal or orthometric height of the local origin, as the source gave it.
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Projected {
    pub epsg: u32,
    /// Origin of the local frame in the projected CRS (easting, northing, height).
    pub origin: [f64; 3],
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Refine {
    /// Children add detail on top of the parent (point clouds, terrain + buildings).
    #[default]
    Add,
    /// Children replace the parent (mesh LODs).
    Replace,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TileNode {
    pub bounds: Bounds,
    /// Metres of error if this tile is drawn without its children (0 = full detail).
    pub error: f64,
    #[serde(default)]
    pub refine: Refine,
    /// Path of the `.mpt` file, relative to tileset.json.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TileNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub tiles: usize,
    pub bytes: u64,
    pub triangles: u64,
    pub points: u64,
    pub features: u64,
    /// Size of the input data, for the compression ratio.
    pub source_bytes: u64,
}

impl TileNode {
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a TileNode)) {
        f(self);
        for c in &self.children {
            c.walk(f);
        }
    }
}
