//! C ABI over the MPT3D decoder and streaming runtime, for the MapLibre Native layers.
//!
//! Two handles:
//! * [`MptRuntime`]: one per tileset. Each frame the layer passes MapLibre's projection and gets
//!   the tiles to draw / load / free, plus an f32 model-view-projection built in f64.
//! * [`MptTile`]: one decoded `.mpt` tile, with GPU-ready arrays the layer copies straight into
//!   Metal / Vulkan / GL buffers, and ray picking for taps.
//!
//! Rules: every pointer argument may be null (the call then fails softly); arrays returned in an
//! [`MptFrame`] stay valid until the next update of that runtime; arrays in an [`MptLayerInfo`]
//! stay valid while the tile lives. No call unwinds into C: panics become an error, read with
//! [`mpt_last_error`]. Handles are not thread-safe; decode tiles on any thread, but drive one
//! runtime from one thread.

#![allow(clippy::missing_safety_doc)]

use mpt_format::tileset::{Crs, Tileset};
use mpt_format::{oct_decode, ColumnValues, Layer, Tile};
use mpt_runtime::geo::{map_frame, mercator_model_matrix, tileset_mercator_matrix, MapView};
use mpt_runtime::lod::{Camera, Options, Runtime, Update};
use mpt_runtime::pick::pick_tile;
use std::cell::RefCell;
use std::ffi::{c_char, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

pub mod lod2;
pub use lod2::*;

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(msg: impl Into<String>) {
    let s = CString::new(msg.into().replace('\0', " ")).unwrap_or_default();
    LAST_ERROR.with(|e| *e.borrow_mut() = s);
}

/// Run `f`, turning a panic into an error and `fallback`.
fn guard<T>(fallback: T, f: impl FnOnce() -> Result<T, String>) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            set_error(e);
            fallback
        }
        Err(_) => {
            set_error("internal error (panic) in mpt");
            fallback
        }
    }
}

unsafe fn slice<'a, T>(p: *const T, len: usize) -> Option<&'a [T]> {
    if p.is_null() {
        return if len == 0 { Some(&[]) } else { None };
    }
    Some(std::slice::from_raw_parts(p, len))
}

/// Message of the last failed call on this thread (empty if none). Valid until the next failure.
#[no_mangle]
pub extern "C" fn mpt_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Library version, e.g. "0.1.0".
#[no_mangle]
pub extern "C" fn mpt_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr() as *const c_char
}

// ---------------------------------------------------------------------------------------------
// Runtime

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MptOptions {
    /// Pixels of geometric error allowed on screen (16 by default; lower = sharper, heavier).
    pub max_screen_error: f64,
    /// Decoded tile memory budget in bytes.
    pub budget_bytes: u64,
    /// Tile loads in flight at once.
    pub max_concurrent: u32,
}

#[no_mangle]
pub extern "C" fn mpt_default_options() -> MptOptions {
    let o = Options::default();
    MptOptions { max_screen_error: o.max_screen_error, budget_bytes: o.budget_bytes, max_concurrent: o.max_concurrent as u32 }
}

/// A MapLibre frame. `projection` is in world pixels (`world_size = 512 * 2^zoom` for MapLibre's
/// 512 px tiles), column-major, as `CustomLayerRenderParameters::projectionMatrix` gives it.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MptMapView {
    pub projection: [f64; 16],
    pub world_size: f64,
    pub viewport_height: f64,
    pub fov_y_radians: f64,
}

/// The result of an update. Arrays are tile ids, valid until the next update of the runtime.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MptFrame {
    pub visible: *const u32,
    pub visible_len: usize,
    pub load: *const u32,
    pub load_len: usize,
    pub evict: *const u32,
    pub evict_len: usize,
    /// Tileset-local metres -> clip space, for the shaders (map updates only; identity otherwise).
    pub mvp: [f32; 16],
    /// Camera position in tileset-local metres.
    pub camera_position: [f64; 3],
}

pub struct MptRuntime {
    rt: Runtime,
    crs: Crs,
    contents: Vec<Option<CString>>,
    last: Update,
    /// f64 model-view-projection of the last update, for picking.
    last_mvp: Option<[f64; 16]>,
}

impl MptRuntime {
    fn frame(&self, mvp: [f32; 16], camera: &Camera) -> MptFrame {
        MptFrame {
            visible: self.last.visible.as_ptr(),
            visible_len: self.last.visible.len(),
            load: self.last.load.as_ptr(),
            load_len: self.last.load.len(),
            evict: self.last.evict.as_ptr(),
            evict_len: self.last.evict.len(),
            mvp,
            camera_position: camera.position,
        }
    }
}

/// Create a runtime from the bytes of a tileset.json. Null on error (see `mpt_last_error`).
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_new(json: *const u8, len: usize, options: MptOptions) -> *mut MptRuntime {
    guard(ptr::null_mut(), || {
        let bytes = slice(json, len).ok_or("null tileset json")?;
        let ts: Tileset = serde_json::from_slice(bytes).map_err(|e| format!("invalid tileset.json: {e}"))?;
        if ts.format != mpt_format::tileset::TILESET_FORMAT {
            return Err(format!("not an MPT3D tileset (format {:?})", ts.format));
        }
        let opts = Options { max_screen_error: options.max_screen_error, budget_bytes: options.budget_bytes, max_concurrent: options.max_concurrent.max(1) as usize };
        let rt = Runtime::new(&ts, opts);
        let contents = (0..rt.len() as u32).map(|i| rt.content(i).and_then(|c| CString::new(c).ok())).collect();
        Ok(Box::into_raw(Box::new(MptRuntime { rt, crs: ts.crs, contents, last: Update::default(), last_mvp: None })))
    })
}

#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_free(rt: *mut MptRuntime) {
    if !rt.is_null() {
        drop(Box::from_raw(rt));
    }
}

#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_tile_count(rt: *const MptRuntime) -> u32 {
    rt.as_ref().map_or(0, |r| r.rt.len() as u32)
}

/// `.mpt` path of a tile relative to tileset.json (null if the tile has no content). Owned by the
/// runtime.
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_content(rt: *const MptRuntime, id: u32) -> *const c_char {
    rt.as_ref().and_then(|r| r.contents.get(id as usize)?.as_ref()).map_or(ptr::null(), |c| c.as_ptr())
}

/// Tile bounds in tileset-local metres: `out[0..3]` min, `out[3..6]` max.
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_tile_bounds(rt: *const MptRuntime, id: u32, out: *mut f64) -> bool {
    let (Some(r), false) = (rt.as_ref(), out.is_null()) else { return false };
    let Some(b) = r.rt.bounds(id) else { return false };
    let o = std::slice::from_raw_parts_mut(out, 6);
    o[..3].copy_from_slice(&b.min);
    o[3..].copy_from_slice(&b.max);
    true
}

/// Tileset origin (WGS84) and frame rotation: `out = [lat, lon, h, rotation_deg]`. False when the
/// tileset is not georeferenced.
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_origin(rt: *const MptRuntime, out: *mut f64) -> bool {
    let (Some(r), false) = (rt.as_ref(), out.is_null()) else { return false };
    let Some(o) = r.crs.origin else { return false };
    std::slice::from_raw_parts_mut(out, 4).copy_from_slice(&[o.lat, o.lon, o.h, r.crs.rotation]);
    true
}

/// Per-frame update for a tileset on a MapLibre map. `height_metres` lifts the tileset (its
/// origin height is not applied: MapLibre's ground is at 0 without terrain). False when the
/// tileset has no georeference.
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_update_map(rt: *mut MptRuntime, view: *const MptMapView, height_metres: f64, out: *mut MptFrame) -> bool {
    guard(false, || {
        let (Some(r), Some(v), false) = (rt.as_mut(), view.as_ref(), out.is_null()) else { return Err("null argument".into()) };
        let model = tileset_mercator_matrix(&r.crs, height_metres).ok_or("tileset has no georeference (crs.origin)")?;
        let mf = map_frame(&MapView { projection: v.projection, world_size: v.world_size, viewport_height: v.viewport_height, fov_y_radians: v.fov_y_radians }, &model);
        r.last = r.rt.update(&mf.camera);
        r.last_mvp = Some(mf.camera.view_proj);
        *out = r.frame(mf.mvp, &mf.camera);
        Ok(true)
    })
}

/// Per-frame update with a camera already in tileset-local metres (any engine, any projection).
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_update(rt: *mut MptRuntime, view_proj: *const f64, camera_position: *const f64, sse_factor: f64, perspective: bool, out: *mut MptFrame) -> bool {
    guard(false, || {
        let (Some(r), Some(vp), Some(cp), false) = (rt.as_mut(), slice(view_proj, 16), slice(camera_position, 3), out.is_null()) else { return Err("null argument".into()) };
        let cam = Camera { view_proj: vp.try_into().unwrap(), position: cp.try_into().unwrap(), sse_factor, perspective };
        r.last = r.rt.update(&cam);
        r.last_mvp = Some(cam.view_proj);
        let mut id = [0f32; 16];
        for i in 0..4 {
            id[i * 5] = 1.0;
        }
        *out = r.frame(id, &cam);
        Ok(true)
    })
}

/// A ray (tileset-local metres) through a screen point of the last update, in normalised device
/// coordinates (x right, y up, -1..1). Feed it to `mpt_tile_pick` for each visible tile.
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_pick_ray(rt: *const MptRuntime, ndc_x: f64, ndc_y: f64, origin: *mut f64, dir: *mut f64) -> bool {
    let (Some(r), false, false) = (rt.as_ref(), origin.is_null(), dir.is_null()) else { return false };
    let Some((o, d)) = r.last_mvp.and_then(|m| mpt_runtime::pick::ray_from_ndc(&m, ndc_x, ndc_y)) else { return false };
    std::slice::from_raw_parts_mut(origin, 3).copy_from_slice(&o);
    std::slice::from_raw_parts_mut(dir, 3).copy_from_slice(&d);
    true
}

/// A requested tile is ready on the GPU (`bytes`: its memory, e.g. `mpt_tile_gpu_bytes`). False
/// means the runtime no longer wants it: free it.
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_tile_loaded(rt: *mut MptRuntime, id: u32, bytes: u64) -> bool {
    rt.as_mut().is_some_and(|r| r.rt.tile_loaded(id, bytes))
}

#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_tile_failed(rt: *mut MptRuntime, id: u32) {
    if let Some(r) = rt.as_mut() {
        r.rt.tile_failed(id);
    }
}

/// Forget all loaded tiles (after the host freed them, e.g. on context loss).
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_reset(rt: *mut MptRuntime) {
    if let Some(r) = rt.as_mut() {
        r.rt.reset();
    }
}

/// Decoded tile memory the runtime is tracking, in bytes.
#[no_mangle]
pub unsafe extern "C" fn mpt_runtime_bytes(rt: *const MptRuntime) -> u64 {
    rt.as_ref().map_or(0, |r| r.rt.stats().bytes)
}

// ---------------------------------------------------------------------------------------------
// Placement helpers (for single `.mpt` models placed by the app)

/// Local metres (x east, y up, z south, turned `rotation_deg` clockwise) at `lat, lon` ->
/// Mercator units, column-major f64.
#[no_mangle]
pub unsafe extern "C" fn mpt_mercator_model_matrix(lat: f64, lon: f64, height_metres: f64, rotation_deg: f64, out: *mut f64) -> bool {
    if out.is_null() {
        return false;
    }
    let m = mercator_model_matrix(mpt_format::tileset::GeoOrigin { lat, lon, h: 0.0 }, rotation_deg, height_metres);
    std::slice::from_raw_parts_mut(out, 16).copy_from_slice(&m);
    true
}

/// MVP for a model matrix on a MapLibre frame, built in f64 and cast to f32 at the end.
#[no_mangle]
pub unsafe extern "C" fn mpt_map_mvp(view: *const MptMapView, model: *const f64, out: *mut f32) -> bool {
    let (Some(v), Some(m), false) = (view.as_ref(), slice(model, 16), out.is_null()) else { return false };
    let mf = map_frame(&MapView { projection: v.projection, world_size: v.world_size, viewport_height: v.viewport_height, fov_y_radians: v.fov_y_radians }, &m.try_into().unwrap());
    std::slice::from_raw_parts_mut(out, 16).copy_from_slice(&mf.mvp);
    true
}

// ---------------------------------------------------------------------------------------------
// Tiles

/// `MptLayerInfo::kind` (a plain integer, so zero-initialised C structs stay valid).
pub const MPT_LAYER_MESH: u32 = 1;
pub const MPT_LAYER_POINTS: u32 = 2;

/// One layer of a decoded tile. Vertex positions are u16 normalised to the layer box: draw them
/// with `model * translate(offset) * scale(scale)`. Null pointers mean "attribute absent".
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MptLayerInfo {
    /// `MPT_LAYER_MESH` or `MPT_LAYER_POINTS`.
    pub kind: u32,
    /// Layer box minimum, tileset-local metres.
    pub offset: [f64; 3],
    /// Layer box size (at least 1e-4 per axis).
    pub scale: [f64; 3],
    pub vertex_count: u32,
    /// 3 x u16 per vertex (normalised).
    pub positions: *const u16,
    /// 3 x i16 per vertex: unit model-space normals (normalised). Mesh only.
    pub normals: *const i16,
    /// 2 x f32 per vertex. Mesh only.
    pub uvs: *const f32,
    /// `color_components` x u8 per vertex (4 = sRGB RGBA for meshes, 3 = RGB for points).
    pub colors: *const u8,
    pub color_components: u32,
    /// Per-vertex feature id. Mesh only.
    pub feature_ids: *const u32,
    /// Index buffer: `index_count` entries of `index_size` bytes (2 or 4). Mesh only.
    pub indices: *const u8,
    pub index_count: u32,
    pub index_size: u32,
    pub group_count: u32,
    pub material_count: u32,
    pub texture_count: u32,
    /// ASPRS class per point. Points only.
    pub classification: *const u8,
    /// u16 normalised intensity per point. Points only.
    pub intensity: *const u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MptGroup {
    pub start: u32,
    pub count: u32,
    pub material: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MptMaterial {
    /// Linear RGBA factor.
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    /// 0 opaque, 1 mask, 2 blend.
    pub alpha_mode: u32,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    /// Texture indices into the layer, or -1.
    pub base_color_texture: i32,
    pub normal_texture: i32,
    pub metal_rough_texture: i32,
    pub emissive_texture: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MptTexture {
    /// Encoded image bytes (PNG, JPEG, WebP, AVIF or KTX2): decode with the platform codec.
    pub data: *const u8,
    pub len: usize,
    /// MIME type, NUL-terminated.
    pub mime: *const c_char,
    /// glTF wrap S, T (33071 clamp, 33648 mirrored, 10497 repeat).
    pub wrap: [u32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct MptHit {
    pub layer: u32,
    /// Row in the layer's feature table, or 0xFFFFFFFF.
    pub feature: u32,
    pub triangle: u32,
    pub distance: f64,
}

struct NativeLayer {
    positions: Vec<u16>,
    normals: Vec<i16>,
    uvs: Vec<f32>,
    colors: Vec<u8>,
    index16: Vec<u16>,
    mimes: Vec<CString>,
}

pub struct MptTile {
    tile: Tile,
    layers: Vec<NativeLayer>,
    gpu_bytes: u64,
}

fn native_layer(l: &Layer) -> NativeLayer {
    match l {
        Layer::Mesh(m) => {
            let normals = m.normals.as_ref().map_or_else(Vec::new, |n| n.iter().flat_map(|e| oct_decode(*e).map(|v| (v * 32767.0).round() as i16)).collect());
            let uvs = m.uvs.as_ref().map_or_else(Vec::new, |uv| (0..m.positions.len()).flat_map(|i| uv.get(i)).collect());
            let colors = m.colors.as_ref().map_or_else(Vec::new, |c| c.concat());
            let index16 = if m.positions.len() <= 1 << 16 { m.indices.iter().map(|&i| i as u16).collect() } else { Vec::new() };
            let mimes = m.textures.iter().map(|t| CString::new(t.mime.clone()).unwrap_or_default()).collect();
            NativeLayer { positions: m.positions.concat(), normals, uvs, colors, index16, mimes }
        }
        Layer::Points(p) => NativeLayer { positions: p.positions.concat(), normals: vec![], uvs: vec![], colors: p.colors.as_ref().map_or_else(Vec::new, |c| c.concat()), index16: vec![], mimes: vec![] },
    }
}

fn gpu_bytes(t: &MptTile) -> u64 {
    let mut b = 0usize;
    for (nl, l) in t.layers.iter().zip(&t.tile.layers) {
        b += nl.positions.len() * 2 + nl.normals.len() * 2 + nl.uvs.len() * 4 + nl.colors.len();
        match l {
            Layer::Mesh(m) => {
                b += if nl.index16.is_empty() { m.indices.len() * 4 } else { nl.index16.len() * 2 };
                b += m.feature_ids.as_ref().map_or(0, |f| f.len() * 4);
                // textures: count decoded RGBA at the encoded size x 4 as a cheap estimate
                b += m.textures.iter().map(|t| t.data.len() * 4).sum::<usize>();
            }
            Layer::Points(p) => b += p.classification.as_ref().map_or(0, |c| c.len()) + p.intensity.as_ref().map_or(0, |i| i.len() * 2),
        }
    }
    b as u64
}

/// Decode `.mpt` bytes. Null on error (see `mpt_last_error`). Safe on any thread.
#[no_mangle]
pub unsafe extern "C" fn mpt_tile_decode(bytes: *const u8, len: usize) -> *mut MptTile {
    guard(ptr::null_mut(), || {
        let b = slice(bytes, len).ok_or("null tile bytes")?;
        let tile = mpt_format::decode::decode_tile(b).map_err(|e| format!("invalid MPT3D tile: {e:?}"))?;
        let layers = tile.layers.iter().map(native_layer).collect();
        let mut t = MptTile { tile, layers, gpu_bytes: 0 };
        t.gpu_bytes = gpu_bytes(&t);
        Ok(Box::into_raw(Box::new(t)))
    })
}

#[no_mangle]
pub unsafe extern "C" fn mpt_tile_free(tile: *mut MptTile) {
    if !tile.is_null() {
        drop(Box::from_raw(tile));
    }
}

/// Approximate GPU memory of the tile, for `mpt_runtime_tile_loaded`.
#[no_mangle]
pub unsafe extern "C" fn mpt_tile_gpu_bytes(tile: *const MptTile) -> u64 {
    tile.as_ref().map_or(0, |t| t.gpu_bytes)
}

#[no_mangle]
pub unsafe extern "C" fn mpt_tile_layer_count(tile: *const MptTile) -> u32 {
    tile.as_ref().map_or(0, |t| t.tile.layers.len() as u32)
}

fn ptr_or_null<T>(v: &[T]) -> *const T {
    if v.is_empty() {
        ptr::null()
    } else {
        v.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn mpt_tile_layer(tile: *const MptTile, index: u32, out: *mut MptLayerInfo) -> bool {
    let (Some(t), false) = (tile.as_ref(), out.is_null()) else { return false };
    let (Some(l), Some(nl)) = (t.tile.layers.get(index as usize), t.layers.get(index as usize)) else { return false };
    let scale = |b: &mpt_format::Bounds| b.size().map(|s| s.max(1e-4));
    *out = match l {
        Layer::Mesh(m) => MptLayerInfo {
            kind: MPT_LAYER_MESH,
            offset: m.bounds.min,
            scale: scale(&m.bounds),
            vertex_count: m.positions.len() as u32,
            positions: ptr_or_null(&nl.positions),
            normals: ptr_or_null(&nl.normals),
            uvs: ptr_or_null(&nl.uvs),
            colors: ptr_or_null(&nl.colors),
            color_components: if nl.colors.is_empty() { 0 } else { 4 },
            feature_ids: m.feature_ids.as_deref().map_or(ptr::null(), ptr_or_null),
            indices: if nl.index16.is_empty() { ptr_or_null(&m.indices) as *const u8 } else { nl.index16.as_ptr() as *const u8 },
            index_count: m.indices.len() as u32,
            index_size: if nl.index16.is_empty() { 4 } else { 2 },
            group_count: m.groups.len() as u32,
            material_count: m.materials.len() as u32,
            texture_count: m.textures.len() as u32,
            classification: ptr::null(),
            intensity: ptr::null(),
        },
        Layer::Points(p) => MptLayerInfo {
            kind: MPT_LAYER_POINTS,
            offset: p.bounds.min,
            scale: scale(&p.bounds),
            vertex_count: p.positions.len() as u32,
            positions: ptr_or_null(&nl.positions),
            normals: ptr::null(),
            uvs: ptr::null(),
            colors: ptr_or_null(&nl.colors),
            color_components: if nl.colors.is_empty() { 0 } else { 3 },
            feature_ids: ptr::null(),
            indices: ptr::null(),
            index_count: 0,
            index_size: 0,
            group_count: 0,
            material_count: 0,
            texture_count: 0,
            classification: p.classification.as_deref().map_or(ptr::null(), ptr_or_null),
            intensity: p.intensity.as_deref().map_or(ptr::null(), ptr_or_null),
        },
    };
    true
}

/// SAFETY: `tile` is null or live, and the returned borrows end before the tile is freed.
unsafe fn mesh<'a>(tile: *const MptTile, layer: u32) -> Option<(&'a mpt_format::MeshLayer, &'a NativeLayer)> {
    let t = tile.as_ref()?;
    match (t.tile.layers.get(layer as usize)?, t.layers.get(layer as usize)?) {
        (Layer::Mesh(m), nl) => Some((m, nl)),
        _ => None,
    }
}

#[no_mangle]
pub unsafe extern "C" fn mpt_tile_group(tile: *const MptTile, layer: u32, index: u32, out: *mut MptGroup) -> bool {
    let (Some((m, _)), false) = (mesh(tile, layer), out.is_null()) else { return false };
    let Some(g) = m.groups.get(index as usize) else { return false };
    *out = MptGroup { start: g.start, count: g.count, material: g.material };
    true
}

#[no_mangle]
pub unsafe extern "C" fn mpt_tile_material(tile: *const MptTile, layer: u32, index: u32, out: *mut MptMaterial) -> bool {
    let (Some((m, _)), false) = (mesh(tile, layer), out.is_null()) else { return false };
    let Some(mt) = m.materials.get(index as usize) else { return false };
    let tex = |t: Option<u32>| t.map_or(-1, |v| v as i32);
    *out = MptMaterial {
        base_color: mt.base_color,
        metallic: mt.metallic,
        roughness: mt.roughness,
        emissive: mt.emissive,
        alpha_mode: mt.alpha_mode as u32,
        alpha_cutoff: mt.alpha_cutoff,
        double_sided: mt.double_sided,
        base_color_texture: tex(mt.base_color_tex),
        normal_texture: tex(mt.normal_tex),
        metal_rough_texture: tex(mt.metal_rough_tex),
        emissive_texture: tex(mt.emissive_tex),
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn mpt_tile_texture(tile: *const MptTile, layer: u32, index: u32, out: *mut MptTexture) -> bool {
    let (Some((m, nl)), false) = (mesh(tile, layer), out.is_null()) else { return false };
    let (Some(t), Some(mime)) = (m.textures.get(index as usize), nl.mimes.get(index as usize)) else { return false };
    *out = MptTexture { data: t.data.as_ptr(), len: t.data.len(), mime: mime.as_ptr(), wrap: [t.wrap[0] as u32, t.wrap[1] as u32] };
    true
}

/// Nearest hit of a ray (tileset-local metres) on the tile's meshes.
#[no_mangle]
pub unsafe extern "C" fn mpt_tile_pick(tile: *const MptTile, origin: *const f64, dir: *const f64, out: *mut MptHit) -> bool {
    guard(false, || {
        let (Some(t), Some(o), Some(d), false) = (tile.as_ref(), slice(origin, 3), slice(dir, 3), out.is_null()) else { return Err("null argument".into()) };
        Ok(match pick_tile(&t.tile, o.try_into().unwrap(), d.try_into().unwrap()) {
            Some(h) => {
                *out = MptHit { layer: h.layer, feature: h.feature, triangle: h.triangle, distance: h.t };
                true
            }
            None => false,
        })
    })
}

/// Properties of a feature as a JSON object (`{"name": "...", "height": 12.5}`), or null. Free
/// with `mpt_string_free`.
#[no_mangle]
pub unsafe extern "C" fn mpt_tile_feature_json(tile: *const MptTile, layer: u32, feature: u32) -> *mut c_char {
    let Some((m, _)) = mesh(tile, layer) else { return ptr::null_mut() };
    if feature as usize >= m.features.count {
        return ptr::null_mut();
    }
    let i = feature as usize;
    let mut obj = serde_json::Map::new();
    for c in &m.features.columns {
        let v = match &c.values {
            ColumnValues::Str(v) => v.get(i).cloned().flatten().map(serde_json::Value::from),
            ColumnValues::F64(v) => v.get(i).copied().flatten().map(serde_json::Value::from),
            ColumnValues::I64(v) => v.get(i).copied().flatten().map(serde_json::Value::from),
            ColumnValues::Bool(v) => v.get(i).copied().flatten().map(serde_json::Value::from),
        };
        if let Some(v) = v {
            obj.insert(c.name.clone(), v);
        }
    }
    CString::new(serde_json::Value::Object(obj).to_string()).map_or(ptr::null_mut(), CString::into_raw)
}

#[no_mangle]
pub unsafe extern "C" fn mpt_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    const TILESET: &str = r#"{"format":"mpt-tileset","version":1,"name":"t","kind":"model",
      "crs":{"origin":{"lat":24.834,"lon":46.68,"h":0},"rotation":0},
      "root":{"bounds":{"min":[-10,0,-10],"max":[10,20,10]},"error":0.8,"refine":"replace","content":"lod1.mpt",
        "children":[{"bounds":{"min":[-10,0,-10],"max":[10,20,10]},"error":0,"refine":"replace","content":"full.mpt"}]}}"#;

    /// A MapLibre-like view: looking straight down on the tileset origin from `altitude` metres.
    fn map_view(altitude_m: f64) -> MptMapView {
        let zoom = 18.0;
        let world_size = 512.0 * 2f64.powf(zoom);
        let [mx, my] = mpt_runtime::geo::lnglat_to_mercator(46.68, 24.834);
        let px_per_m = world_size * mpt_runtime::geo::mercator_units_per_metre(24.834);
        let fov = 0.6435f64;
        let f = 1.0 / (fov / 2.0).tan();
        let (near, far) = (1.0, 1e7);
        let proj = [f, 0.0, 0.0, 0.0, 0.0, f, 0.0, 0.0, 0.0, 0.0, (far + near) / (near - far), -1.0, 0.0, 0.0, 2.0 * far * near / (near - far), 0.0];
        // view: camera above (mx, my) in world pixels, looking down -z
        let h = altitude_m * px_per_m;
        let view = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -mx * world_size, -my * world_size, -h, 1.0];
        MptMapView { projection: mpt_runtime::math::mul(&proj, &view), world_size, viewport_height: 1000.0, fov_y_radians: fov }
    }

    #[test]
    fn runtime_round_trip_through_the_c_abi() {
        unsafe {
            let rt = mpt_runtime_new(TILESET.as_ptr(), TILESET.len(), mpt_default_options());
            assert!(!rt.is_null());
            assert_eq!(mpt_runtime_tile_count(rt), 2);
            assert_eq!(CStr::from_ptr(mpt_runtime_content(rt, 1)).to_str().unwrap(), "full.mpt");
            let mut origin = [0.0; 4];
            assert!(mpt_runtime_origin(rt, origin.as_mut_ptr()));
            assert_eq!(origin[0], 24.834);

            let mut frame = std::mem::zeroed::<MptFrame>();
            assert!(mpt_runtime_update_map(rt, &map_view(60.0), 0.0, &mut frame));
            // the camera sits 60 m above the tileset origin, in local metres (y up)
            assert!((frame.camera_position[1] - 60.0).abs() < 1e-3, "{:?}", frame.camera_position);
            assert!(frame.camera_position[0].abs() < 1e-3 && frame.camera_position[2].abs() < 1e-3);
            let load = std::slice::from_raw_parts(frame.load, frame.load_len).to_vec();
            assert_eq!(load, vec![0, 1]);
            for id in load {
                assert!(mpt_runtime_tile_loaded(rt, id, 1000));
            }
            assert!(mpt_runtime_update_map(rt, &map_view(60.0), 0.0, &mut frame));
            assert_eq!(std::slice::from_raw_parts(frame.visible, frame.visible_len), &[1]);
            // the tileset origin projects to the screen centre
            let m: [f64; 16] = frame.mvp.map(|v| v as f64);
            let ndc = mpt_runtime::geo::project(&m, [0.0, 0.0, 0.0]);
            assert!(ndc[0].abs() < 1e-4 && ndc[1].abs() < 1e-4);
            // a tap at the screen centre looks straight down onto the origin
            let (mut o, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(mpt_runtime_pick_ray(rt, 0.0, 0.0, o.as_mut_ptr(), d.as_mut_ptr()));
            assert!(d[1] < -0.999 && o[0].abs() < 1e-3 && o[2].abs() < 1e-3, "{o:?} {d:?}");
            mpt_runtime_free(rt);

            let bad = b"{}";
            assert!(mpt_runtime_new(bad.as_ptr(), bad.len(), mpt_default_options()).is_null());
            assert!(CStr::from_ptr(mpt_last_error()).to_str().unwrap().contains("tileset"));
        }
    }

    #[test]
    #[ignore = "requires shipped model file"]
    fn decodes_a_shipped_model() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../public/models/mpt/souq.mpt")).unwrap();
        unsafe {
            let t = mpt_tile_decode(bytes.as_ptr(), bytes.len());
            assert!(!t.is_null());
            assert_eq!(mpt_tile_layer_count(t), 1);
            let mut info = std::mem::zeroed::<MptLayerInfo>();
            assert!(mpt_tile_layer(t, 0, &mut info));
            assert_eq!(info.kind, MPT_LAYER_MESH);
            assert!(info.vertex_count > 0 && info.index_count % 3 == 0);
            assert!(!info.positions.is_null() && !info.normals.is_null());
            // normals are unit length
            let n = std::slice::from_raw_parts(info.normals, 3);
            let l = n.iter().map(|&v| (v as f64 / 32767.0).powi(2)).sum::<f64>().sqrt();
            assert!((l - 1.0).abs() < 0.01);
            let mut mat = std::mem::zeroed::<MptMaterial>();
            assert!(mpt_tile_material(t, 0, 0, &mut mat));
            assert!(mpt_tile_gpu_bytes(t) > 0);
            if info.texture_count > 0 {
                let mut tex = std::mem::zeroed::<MptTexture>();
                assert!(mpt_tile_texture(t, 0, 0, &mut tex));
                assert!(CStr::from_ptr(tex.mime).to_str().unwrap().starts_with("image/"));
            }
            // a ray straight down through the middle of the model hits it
            let c: [f64; 3] = std::array::from_fn(|a| info.offset[a] + info.scale[a] / 2.0);
            let mut hit = MptHit::default();
            assert!(mpt_tile_pick(t, [c[0], info.offset[1] + info.scale[1] + 10.0, c[2]].as_ptr(), [0.0, -1.0, 0.0].as_ptr(), &mut hit));
            if hit.feature != u32::MAX {
                let s = mpt_tile_feature_json(t, hit.layer, hit.feature);
                assert!(!s.is_null());
                mpt_string_free(s);
            }
            mpt_tile_free(t);
            assert!(mpt_tile_decode(b"nope".as_ptr(), 4).is_null());
        }
    }
}
