//! # MPT3D: Master Plan Tiles 3D
//!
//! A binary 3D tile format built on the ideas of MapLibre Tile (MLT) v2 (columnar layers,
//! lightweight integer codecs, feature property columns, 3D meshes) and extended with what MLT v2 3D
//! does not carry yet:
//!
//! * **textured, PBR-material meshes** (base colour / normal / metal-rough / emissive textures,
//!   alpha modes, double-sided), so architects' models keep their look;
//! * **LiDAR point clouds** (classification, intensity, RGB) as a first-class layer;
//! * **16-bit quantised positions, octahedral normals and 16-bit UVs** that stay quantised on the
//!   GPU (3-5x less vertex memory than float glTF);
//! * a **tileset manifest** with a spatial hierarchy and geometric error for level-of-detail
//!   streaming (city context, LiDAR, terrain, models with LODs), georeferenced to WGS84.
//!
//! The spec is in `docs/MPT3D_FORMAT.md`. The decoder is pure Rust and compiles to WASM; the encoder
//! (feature `encode`) uses native zstd.

pub mod codec;
pub mod decode;
pub mod gpu;
pub mod tileset;
#[cfg(feature = "encode")]
pub mod encode;

pub const MAGIC: &[u8; 4] = b"MPT3";
pub const VERSION: u16 = 1;
pub const FLAG_ZSTD: u16 = 1;

#[derive(Debug, PartialEq)]
pub enum Error {
    Truncated,
    BadMagic,
    UnsupportedVersion(u16),
    Corrupt(&'static str),
    Decompress(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Truncated => write!(f, "MPT3D tile is truncated"),
            Error::BadMagic => write!(f, "not an MPT3D tile (bad magic)"),
            Error::UnsupportedVersion(v) => write!(f, "MPT3D version {v} is newer than this decoder ({VERSION})"),
            Error::Corrupt(why) => write!(f, "MPT3D tile is corrupt: {why}"),
            Error::Decompress(e) => write!(f, "MPT3D decompression failed: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// Axis-aligned box in the tileset's local frame (metres; x east, y up, z south).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Bounds {
    pub const EMPTY: Bounds = Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

    pub fn add(&mut self, p: [f64; 3]) {
        for a in 0..3 {
            self.min[a] = self.min[a].min(p[a]);
            self.max[a] = self.max[a].max(p[a]);
        }
    }
    pub fn union(&mut self, o: &Bounds) {
        self.add(o.min);
        self.add(o.max);
    }
    pub fn is_empty(&self) -> bool {
        self.min[0] > self.max[0]
    }
    pub fn size(&self) -> [f64; 3] {
        [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]]
    }
    /// Step of one 16-bit quantum on each axis (0 for a flat axis).
    pub fn quantum(&self) -> [f64; 3] {
        self.size().map(|s| s / 65535.0)
    }
    pub fn quantize(&self, p: [f64; 3]) -> [u16; 3] {
        let s = self.size();
        std::array::from_fn(|a| {
            if s[a] <= 0.0 {
                0
            } else {
                (((p[a] - self.min[a]) / s[a]) * 65535.0).round().clamp(0.0, 65535.0) as u16
            }
        })
    }
    pub fn dequantize(&self, q: [u16; 3]) -> [f64; 3] {
        let s = self.size();
        std::array::from_fn(|a| self.min[a] + q[a] as f64 / 65535.0 * s[a])
    }
}

/// Octahedral normal encoding into two bytes.
pub fn oct_encode(n: [f32; 3]) -> [u8; 2] {
    let l1 = n[0].abs() + n[1].abs() + n[2].abs();
    if l1 == 0.0 || !l1.is_finite() {
        return [128, 255];
    }
    let (mut x, mut y) = (n[0] / l1, n[1] / l1);
    if n[2] < 0.0 {
        let (ox, oy) = (x, y);
        x = (1.0 - oy.abs()) * if ox >= 0.0 { 1.0 } else { -1.0 };
        y = (1.0 - ox.abs()) * if oy >= 0.0 { 1.0 } else { -1.0 };
    }
    let q = |v: f32| ((v * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    [q(x), q(y)]
}

pub fn oct_decode(e: [u8; 2]) -> [f32; 3] {
    let x = e[0] as f32 / 255.0 * 2.0 - 1.0;
    let y = e[1] as f32 / 255.0 * 2.0 - 1.0;
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    let x = x + if x >= 0.0 { -t } else { t };
    let y = y + if y >= 0.0 { -t } else { t };
    let l = (x * x + y * y + z * z).sqrt().max(1e-12);
    [x / l, y / l, z / l]
}

// ---------------------------------------------------------------------------------------------
// Logical tile model (what the encoder takes and the decoder returns)

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tile {
    pub layers: Vec<Layer>,
    /// Engineering geometry metadata for features in this tile.
    /// When present, enables quality-aware rendering and validation.
    pub engineering: Option<EngineeringTileMetadata>,
}

/// Metadata about engineering geometry features in a tile.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EngineeringTileMetadata {
    /// Feature quality metadata per feature ID.
    pub feature_quality: std::collections::HashMap<u32, GeometryQuality>,
    /// Accuracy metadata per feature ID.
    pub feature_accuracy: std::collections::HashMap<u32, AccuracyMetadata>,
    /// Provenance metadata per feature ID.
    pub feature_provenance: std::collections::HashMap<u32, Provenance>,
    /// CRS reference for all features in this tile.
    pub crs: CrsRef,
}

/// Geometry quality classification (matches engineering-geometry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GeometryQuality {
    VisualizationOnly = 0,
    Analytical = 1,
    EngineeringPendingValidation = 2,
    EngineeringValidated = 3,
    Rejected = 4,
}

impl GeometryQuality {
    /// Convert from u8, defaulting to Analytical for unknown values.
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => GeometryQuality::VisualizationOnly,
            1 => GeometryQuality::Analytical,
            2 => GeometryQuality::EngineeringPendingValidation,
            3 => GeometryQuality::EngineeringValidated,
            4 => GeometryQuality::Rejected,
            _ => GeometryQuality::Analytical,
        }
    }
}

impl Default for GeometryQuality {
    fn default() -> Self {
        GeometryQuality::Analytical
    }
}

/// Accuracy metadata (matches engineering-geometry).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AccuracyMetadata {
    pub horizontal_rmse: Option<f64>,
    pub vertical_rmse: Option<f64>,
    pub confidence_level: f64,
}

impl Default for AccuracyMetadata {
    fn default() -> Self {
        AccuracyMetadata {
            horizontal_rmse: None,
            vertical_rmse: None,
            confidence_level: 0.95,
        }
    }
}

/// Provenance metadata (matches engineering-geometry).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Provenance {
    pub source: String,
    pub timestamp: String,
    pub version: String,
    pub processor: String,
}

impl Default for Provenance {
    fn default() -> Self {
        Provenance {
            source: "unknown".to_string(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            processor: "mpt-convert".to_string(),
        }
    }
}

/// CRS reference (matches engineering-geometry).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CrsRef {
    pub epsg: Option<u32>,
    pub wkt: Option<String>,
    pub name: Option<String>,
}

impl CrsRef {
    pub fn wgs84() -> Self {
        CrsRef { epsg: Some(4326), wkt: None, name: Some("WGS84".to_string()) }
    }
}

impl Default for CrsRef {
    fn default() -> Self {
        CrsRef::wgs84()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Layer {
    Mesh(MeshLayer),
    Points(PointLayer),
}

impl Layer {
    pub fn name(&self) -> &str {
        match self {
            Layer::Mesh(m) => &m.name,
            Layer::Points(p) => &p.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UvSet {
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub data: Vec<[u16; 2]>,
}

impl UvSet {
    pub fn from_f32(uvs: &[[f32; 2]]) -> UvSet {
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for uv in uvs {
            for a in 0..2 {
                min[a] = min[a].min(uv[a]);
                max[a] = max[a].max(uv[a]);
            }
        }
        if uvs.is_empty() {
            min = [0.0; 2];
            max = [0.0; 2];
        }
        let data = uvs
            .iter()
            .map(|uv| {
                std::array::from_fn(|a| {
                    let s = max[a] - min[a];
                    if s <= 0.0 { 0 } else { (((uv[a] - min[a]) / s) * 65535.0).round().clamp(0.0, 65535.0) as u16 }
                })
            })
            .collect();
        UvSet { min, max, data }
    }
    pub fn get(&self, i: usize) -> [f32; 2] {
        std::array::from_fn(|a| self.min[a] + self.data[i][a] as f32 / 65535.0 * (self.max[a] - self.min[a]))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Group {
    /// First index (into `indices`) of this draw range.
    pub start: u32,
    pub count: u32,
    pub material: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlphaMode {
    Opaque = 0,
    Mask = 1,
    Blend = 2,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    /// Texture indices into the layer's `textures`.
    pub base_color_tex: Option<u32>,
    pub normal_tex: Option<u32>,
    pub metal_rough_tex: Option<u32>,
    pub emissive_tex: Option<u32>,
}

impl Default for Material {
    fn default() -> Self {
        Material {
            name: String::new(),
            base_color: [1.0; 4],
            metallic: 0.0,
            roughness: 1.0,
            emissive: [0.0; 3],
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            base_color_tex: None,
            normal_tex: None,
            metal_rough_tex: None,
            emissive_tex: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    /// image/png, image/jpeg, image/webp, image/ktx2, image/avif
    pub mime: String,
    pub data: Vec<u8>,
    /// glTF wrap modes (33071 clamp, 33648 mirrored, 10497 repeat).
    pub wrap: [u16; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub enum ColumnValues {
    Str(Vec<Option<String>>),
    F64(Vec<Option<f64>>),
    I64(Vec<Option<i64>>),
    Bool(Vec<Option<bool>>),
}

impl ColumnValues {
    pub fn len(&self) -> usize {
        match self {
            ColumnValues::Str(v) => v.len(),
            ColumnValues::F64(v) => v.len(),
            ColumnValues::I64(v) => v.len(),
            ColumnValues::Bool(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    pub values: ColumnValues,
}

/// Feature property table (MLT-style columns). Row `i` describes feature id `i`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeatureTable {
    pub count: usize,
    pub columns: Vec<Column>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MeshLayer {
    pub name: String,
    pub bounds: Bounds,
    /// Positions quantised to `bounds` (16 bits per axis).
    pub positions: Vec<[u16; 3]>,
    pub normals: Option<Vec<[u8; 2]>>,
    pub uvs: Option<UvSet>,
    pub colors: Option<Vec<[u8; 4]>>,
    /// Per-vertex feature id (row in `features`), for picking and styling.
    pub feature_ids: Option<Vec<u32>>,
    pub indices: Vec<u32>,
    pub groups: Vec<Group>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    pub features: FeatureTable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PointLayer {
    pub name: String,
    pub bounds: Bounds,
    pub positions: Vec<[u16; 3]>,
    /// ASPRS classes (2 ground, 3-5 vegetation, 6 building, 9 water...).
    pub classification: Option<Vec<u8>>,
    pub intensity: Option<Vec<u16>>,
    pub colors: Option<Vec<[u8; 3]>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantization_is_within_one_step() {
        let b = Bounds { min: [-100.0, 0.0, 5.0], max: [400.0, 80.0, 5.0] };
        let p = [123.456, 33.3, 5.0];
        let r = b.dequantize(b.quantize(p));
        let q = b.quantum();
        for a in 0..3 {
            assert!((r[a] - p[a]).abs() <= q[a] * 0.5 + 1e-9, "axis {a}");
        }
    }

    #[test]
    fn octahedral_normals_round_trip() {
        for n in [[0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.577, -0.577, 0.577], [-1.0, 0.0, 0.0]] {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2] as f32).sqrt();
            let n = n.map(|v: f32| v / l);
            let d = oct_decode(oct_encode(n));
            let dot = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
            assert!(dot > 0.999, "{n:?} -> {d:?}");
        }
    }
}
