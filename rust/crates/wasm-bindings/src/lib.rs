use master_plan_core::{calculate_scene_metrics, validate_layout, ProjectLayout};
use wasm_bindgen::prelude::*;

pub mod engineering;
pub mod buildings;
pub mod pictures;
pub mod export;
pub mod import;

#[wasm_bindgen]
pub fn engine_version() -> String {
    concat!("master-plan-rust-engine/", env!("CARGO_PKG_VERSION")).to_string()
}

/// Plain-Rust core of [`analyze_layout_json`] (testable without a JS host).
pub fn analyze_layout(json: &str) -> Result<String, String> {
    let layout: ProjectLayout =
        serde_json::from_str(json).map_err(|error| format!("Invalid project layout: {error}"))?;
    validate_layout(&layout)?;
    serde_json::to_string(&calculate_scene_metrics(&layout))
        .map_err(|error| format!("Could not serialize metrics: {error}"))
}

/// Plain-Rust core of [`building_mesh_json`].
pub fn building_mesh(kind: &str, height: f32) -> Result<String, String> {
    if !height.is_finite() || height <= 0.0 {
        return Err(format!(
            "Building height must be a positive number, got {height}"
        ));
    }
    let (width, depth) = geometry_engine::building_footprint(kind).size();
    let mesh = mesh_generator::box_mesh(width as f32, height, depth as f32);
    serde_json::to_string(&mesh).map_err(|error| format!("Could not serialize mesh: {error}"))
}

#[wasm_bindgen]
pub fn analyze_layout_json(json: &str) -> Result<String, JsValue> {
    analyze_layout(json).map_err(|error| JsValue::from_str(&error))
}

#[wasm_bindgen]
pub fn building_mesh_json(kind: &str, height: f32) -> Result<String, JsValue> {
    building_mesh(kind, height).map_err(|error| JsValue::from_str(&error))
}

/// Plain-Rust core of [`decode_mpt_tile`]: `.mpt` tile -> GPU-ready buffer
/// (`[u32 header length][JSON header][8-aligned typed arrays]`).
pub fn decode_mpt(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let tile = mpt_format::decode::decode_tile(bytes).map_err(|error| format!("Invalid MPT3D tile: {error:?}"))?;
    Ok(mpt_format::gpu::to_gpu_buffer(&tile))
}

/// Decode an MPT3D tile (zstd + columnar streams) into one buffer that JavaScript slices into
/// typed arrays and hands to WebGL without copying.
#[wasm_bindgen]
pub fn decode_mpt_tile(bytes: &[u8]) -> Result<Vec<u8>, JsValue> {
    decode_mpt(bytes).map_err(|error| JsValue::from_str(&error))
}

/// The shared MPT3D streaming runtime (LOD selection, load scheduling, memory budget): the same
/// Rust code drives the MapLibre Native layers on iOS and Android.
#[wasm_bindgen]
pub struct MptRuntime {
    rt: mpt_runtime::Runtime,
}

#[wasm_bindgen]
impl MptRuntime {
    /// `tileset_json`: the text of a tileset.json.
    #[wasm_bindgen(constructor)]
    pub fn new(tileset_json: &str, max_screen_error: f64, budget_mb: f64, max_concurrent: u32) -> Result<MptRuntime, JsValue> {
        let options = mpt_runtime::Options { max_screen_error, budget_bytes: (budget_mb.max(0.0) * 1e6) as u64, max_concurrent: max_concurrent.max(1) as usize };
        mpt_runtime::Runtime::from_json(tileset_json.as_bytes(), options).map(|rt| MptRuntime { rt }).map_err(|e| JsValue::from_str(&e))
    }

    pub fn set_options(&mut self, max_screen_error: f64, budget_mb: f64, max_concurrent: u32) {
        self.rt.options = mpt_runtime::Options { max_screen_error, budget_bytes: (budget_mb.max(0.0) * 1e6) as u64, max_concurrent: max_concurrent.max(1) as usize };
    }

    /// One frame. `view_proj`: tileset-local -> clip (16, column-major); `camera_position`: in
    /// tileset-local units. Returns `[n, ...visible, n, ...load, n, ...evict]`.
    pub fn update(&mut self, view_proj: &[f64], camera_position: &[f64], sse_factor: f64, perspective: bool) -> Result<Vec<u32>, JsValue> {
        let (Ok(view_proj), Ok(position)) = (view_proj.try_into(), camera_position.try_into()) else {
            return Err(JsValue::from_str("view_proj needs 16 numbers, camera_position 3"));
        };
        let u = self.rt.update(&mpt_runtime::Camera { view_proj, position, sse_factor, perspective });
        let mut out = Vec::with_capacity(3 + u.visible.len() + u.load.len() + u.evict.len());
        for list in [&u.visible, &u.load, &u.evict] {
            out.push(list.len() as u32);
            out.extend_from_slice(list);
        }
        Ok(out)
    }

    /// `.mpt` path of a tile, relative to tileset.json.
    pub fn content(&self, id: u32) -> Option<String> {
        self.rt.content(id).map(str::to_string)
    }

    /// False: the runtime no longer wants this tile, dispose it.
    pub fn tile_loaded(&mut self, id: u32, bytes: f64) -> bool {
        self.rt.tile_loaded(id, bytes.max(0.0) as u64)
    }

    pub fn tile_failed(&mut self, id: u32) {
        self.rt.tile_failed(id)
    }

    pub fn reset(&mut self) {
        self.rt.reset()
    }

    pub fn tile_count(&self) -> u32 {
        self.rt.len() as u32
    }

    /// Decoded tile memory being tracked, in bytes.
    pub fn bytes(&self) -> f64 {
        self.rt.stats().bytes as f64
    }

    pub fn in_flight(&self) -> u32 {
        self.rt.stats().in_flight as u32
    }
}

/// TIN, areas, volume above a datum and contours from ground points (see `engineering.rs`).
#[wasm_bindgen]
pub fn terrain_report_json(json: &str) -> Result<String, JsValue> {
    engineering::terrain_report_json(json).map_err(|e| JsValue::from_str(&e))
}

/// Vertical accuracy of a surface against surveyed checkpoints (RMSEz, NSSDA 95 %).
#[wasm_bindgen]
pub fn checkpoint_report_json(json: &str) -> Result<String, JsValue> {
    engineering::checkpoint_report_json(json).map_err(|e| JsValue::from_str(&e))
}

/// A file to save, and what to tell about it.
#[wasm_bindgen]
pub struct ExportedFile(export::Exported);

#[wasm_bindgen]
impl ExportedFile {
    #[wasm_bindgen(getter)]
    pub fn bytes(&self) -> Vec<u8> {
        self.0.bytes.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn extension(&self) -> String {
        self.0.extension.into()
    }
    #[wasm_bindgen(getter)]
    pub fn notes(&self) -> Vec<String> {
        self.0.notes.clone()
    }
}

fn request<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, JsValue> {
    serde_json::from_str(json).map_err(|e| JsValue::from_str(&format!("request: {e}")))
}

fn exported(r: Result<export::Exported, String>) -> Result<ExportedFile, JsValue> {
    r.map(ExportedFile).map_err(|e| JsValue::from_str(&e))
}

/// The export formats and what each holds (see `export.rs`).
#[wasm_bindgen]
pub fn export_formats_json() -> String {
    export::formats_json()
}

/// The ground of an area in any export format.
#[wasm_bindgen]
pub fn terrain_export(json: &str) -> Result<ExportedFile, JsValue> {
    exported(export::terrain_export(&request(json)?))
}

/// A LandXML, CityGML or IFC file in any export format that can hold it.
#[wasm_bindgen]
pub fn convert_file(bytes: &[u8], name: &str, format: &str, cell: Option<f64>) -> Result<ExportedFile, JsValue> {
    exported(export::convert(bytes, name, format, cell))
}

/// A cut/fill map as a grid file.
#[wasm_bindgen]
pub fn difference_export(json: &str) -> Result<ExportedFile, JsValue> {
    exported(export::map_export(&request(json)?))
}

/// Cut and fill between the ground and a design surface.
#[wasm_bindgen]
pub fn earthwork_json(json: &str) -> Result<String, JsValue> {
    let r = export::earthwork_report(&request(json)?).map_err(|e| JsValue::from_str(&e))?;
    serde_json::to_string(&r).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// A LandXML, CityGML or IFC file as drawable geometry and a list of its contents (see `import.rs`).
#[wasm_bindgen]
pub fn import_report_json(bytes: &[u8], request: &str) -> Result<String, JsValue> {
    import::import_report_json(bytes, request).map_err(|e| JsValue::from_str(&e))
}

/// Closure and adjustment of a closed-loop traverse.
#[wasm_bindgen]
pub fn traverse_report_json(json: &str) -> Result<String, JsValue> {
    engineering::traverse_report_json(json).map_err(|e| JsValue::from_str(&e))
}

/// Grid convergence and point scale factor at an easting and northing of a Transverse Mercator grid.
#[wasm_bindgen]
pub fn grid_factors_json(json: &str) -> Result<String, JsValue> {
    engineering::grid_factors_json(json).map_err(|e| JsValue::from_str(&e))
}

/// A parcel's metrics, building envelope inside the setbacks, and peak runoff by the rational method.
#[wasm_bindgen]
pub fn site_report_json(json: &str) -> Result<String, JsValue> {
    engineering::site_report_json(json).map_err(|e| JsValue::from_str(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_a_layout() {
        let json = r#"{"buildings":[{"id":"a","kind":"tower","x":1,"z":2,"rotation":0},{"id":"b","kind":"villa","x":5,"z":2,"rotation":0}],"width":20,"depth":20}"#;
        let out: serde_json::Value = serde_json::from_str(&analyze_layout(json).unwrap()).unwrap();
        assert_eq!(out["residential_units"], 123);
        assert_eq!(out["building_count"], 2);
    }

    #[test]
    fn reports_bad_input() {
        assert!(analyze_layout("{")
            .unwrap_err()
            .starts_with("Invalid project layout"));
        assert!(analyze_layout(r#"{"buildings":[],"width":0,"depth":5}"#).is_err());
        assert!(building_mesh("tower", 0.0).is_err());
        assert!(building_mesh("tower", f32::NAN).is_err());
    }

    #[test]
    fn builds_a_mesh_for_every_type() {
        for kind in ["tower", "villa", "najdi", "souq", "office", "unknown"] {
            let out: serde_json::Value =
                serde_json::from_str(&building_mesh(kind, 10.0).unwrap()).unwrap();
            assert_eq!(out["vertex_count"], 24, "{kind}");
        }
    }

    #[test]
    fn decodes_mpt_tiles_to_gpu_buffers() {
        assert!(decode_mpt(b"not a tile").unwrap_err().starts_with("Invalid MPT3D tile"));
        let tile = mpt_format::Tile { layers: vec![mpt_format::Layer::Points(mpt_format::PointLayer {
            name: "p".into(),
            bounds: mpt_format::Bounds { min: [0.0; 3], max: [1.0; 3] },
            positions: vec![[0, 0, 0], [65535, 65535, 65535]],
            classification: Some(vec![2, 6]),
            intensity: None,
            colors: None,
        })], engineering: None };
        let buf = decode_mpt(&mpt_format::decode::encode_uncompressed(&tile)).unwrap();
        let (header, start) = mpt_format::gpu::read_gpu_header(&buf).unwrap();
        assert_eq!(header["layers"][0]["pointCount"], 2);
        assert!(start % 8 == 0 && start < buf.len());
    }

    #[test]
    fn runtime_selects_and_streams_tiles() {
        let ts = r#"{"format":"mpt-tileset","version":1,"name":"t","kind":"model","crs":{},
          "root":{"bounds":{"min":[-1,-1,-1],"max":[1,1,1]},"error":0,"content":"a.mpt"}}"#;
        let mut rt = MptRuntime::new(ts, 16.0, 100.0, 4).unwrap();
        // orthographic identity view: the unit box fills clip space
        let id: Vec<f64> = (0..16).map(|i| if i % 5 == 0 { 1.0 } else { 0.0 }).collect();
        let out = rt.update(&id, &[0.0, 0.0, 5.0], 100.0, false).unwrap();
        assert_eq!(out, vec![0, 1, 0, 0]);
        assert_eq!(rt.content(0).as_deref(), Some("a.mpt"));
        assert!(rt.tile_loaded(0, 1e6));
        assert_eq!(rt.update(&id, &[0.0, 0.0, 5.0], 100.0, false).unwrap(), vec![1, 0, 0, 0]);
        assert_eq!(rt.bytes(), 1e6);
    }
}


/// LoD2 roofs and walls for streaming renderers: one builder per worker, keeping its
/// footprint-shape cache across tiles.
#[wasm_bindgen]
pub struct Lod2Builder {
    cache: mpt_lod2::ShapeCache,
}

/// One built batch: interleaved 20-byte vertices (position f32x3, normal snorm8x3, surface u8,
/// feature u32), u32 indices, each feature's first vertex.
#[wasm_bindgen]
pub struct Lod2Batch {
    verts: Vec<u8>,
    idx: Vec<u32>,
    first: Vec<u32>,
    stats: mpt_lod2::BatchStats,
}

#[wasm_bindgen]
impl Lod2Builder {
    #[wasm_bindgen(constructor)]
    pub fn new(cache_capacity: usize) -> Lod2Builder {
        Lod2Builder { cache: mpt_lod2::ShapeCache::new(cache_capacity) }
    }
    /// `coords` x, y pairs in metres (x east, y north); `ring_lens` points per ring;
    /// `feature_rings` rings per feature; `attrs` 8 per feature (height, min_height, roof_height,
    /// direction or NaN, angle or NaN, shape code, across, 0); `ids` the feature index per vertex.
    pub fn build(&mut self, coords: &[f64], ring_lens: &[u32], feature_rings: &[u32], attrs: &[f32], ids: &[u32]) -> Lod2Batch {
        let mut mesh = mpt_lod2::Mesh::default();
        let mut first = Vec::new();
        let stats = mpt_lod2::build_batch(coords, ring_lens, feature_rings, attrs, ids, &mut self.cache, &mut mesh, &mut first);
        let mut verts = Vec::with_capacity(mesh.verts.len() * 20);
        for v in &mesh.verts {
            for c in v.pos {
                verts.extend_from_slice(&c.to_le_bytes());
            }
            verts.extend(v.nrm.map(|b| b as u8));
            verts.extend_from_slice(&v.feature.to_le_bytes());
        }
        Lod2Batch { verts, idx: mesh.idx, first, stats }
    }
    pub fn cache_hits(&self) -> f64 {
        self.cache.hits as f64
    }
    pub fn cache_misses(&self) -> f64 {
        self.cache.misses as f64
    }
}

#[wasm_bindgen]
impl Lod2Batch {
    pub fn vertices(&self) -> Vec<u8> {
        self.verts.clone()
    }
    pub fn indices(&self) -> Vec<u32> {
        self.idx.clone()
    }
    pub fn first_vertex(&self) -> Vec<u32> {
        self.first.clone()
    }
    pub fn built(&self) -> u32 {
        self.stats.built
    }
    pub fn cache_hits(&self) -> u32 {
        self.stats.cache_hits
    }
    pub fn failed(&self) -> u32 {
        self.stats.failed
    }
    /// Fresh roofs per skeleton level: [not needed, direct, snapped 1, 2, 3, fallback].
    pub fn levels(&self) -> Vec<u32> {
        self.stats.levels.to_vec()
    }
}

/// The shape codes `Lod2Builder::build` takes, index = code.
#[wasm_bindgen]
pub fn lod2_shape_names() -> Vec<String> {
    mpt_lod2::RoofShape::ALL.iter().map(|s| s.name().to_string()).collect()
}

/// Scan to BIM for the web app: add the tiles over an area, then measure and export the buildings.
#[wasm_bindgen]
pub struct ScanModel {
    area: [f64; 4],
    request: buildings::BuildingsRequest,
    model: Option<buildings::Model>,
}

#[wasm_bindgen]
impl ScanModel {
    #[wasm_bindgen(constructor)]
    pub fn new(min_x: f64, min_z: f64, max_x: f64, max_z: f64) -> ScanModel {
        ScanModel { area: [min_x, min_z, max_x, max_z], request: Default::default(), model: None }
    }

    pub fn add_tile(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.request.add_tile(bytes, self.area).map_err(|e| JsValue::from_str(&e))
    }

    /// `buildings::BuildingsReport`
    pub fn report_json(&mut self) -> Result<String, JsValue> {
        let m = buildings::Model::new(&self.request).map_err(|e| JsValue::from_str(&e))?;
        let json = serde_json::to_string(&m.report).map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.model = Some(m);
        // the model has its own copy
        self.request = Default::default();
        Ok(json)
    }

    /// `options`: name, projected, ground and thickness of `buildings::BuildingsRequest`.
    pub fn export(&self, options: &str, format: &str) -> Result<ExportedFile, JsValue> {
        let o = serde_json::from_str(options).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let m = self.model.as_ref().ok_or_else(|| JsValue::from_str("no report yet"))?;
        m.export(&o, format).map(ExportedFile).map_err(|e| JsValue::from_str(&e))
    }
}
