//! C ABI over `mpt-lod2` for the native LoD2 layers (Android GLES/Vulkan, iOS Metal): MLT tile ->
//! LoD2 mesh, MapLibre-expression styles -> per-feature colour table, and the tile matrix.
//!
//! Threading: `mpt_lod2_tile_build` runs on any thread (each thread keeps its own footprint-shape
//! cache); a tile or style may be read from several threads but changed from one at a time.

use std::cell::RefCell;
use std::ffi::{c_char, CStr, CString};
use std::ptr;

use mpt_lod2::batch::ShapeCache;
use mpt_lod2::expr::Value;
use mpt_lod2::style::{Style, StyleFeature};
use mpt_lod2::tile::{build_tile, tile_frame, Tile};
use mpt_runtime::geo::{map_frame, MapView};

use crate::{guard, slice, MptMapView};

thread_local! {
    static SHAPES: RefCell<ShapeCache> = RefCell::new(ShapeCache::new(4096));
}

/// Bytes per vertex: pos f32×3 (tile-local metres, x east, y north, z up), normal snorm8×3,
/// surface u8 (`MPT_LOD2_WALL` / `MPT_LOD2_ROOF`), feature u32 (row/column in the colour table).
pub const MPT_LOD2_VERTEX_STRIDE: u32 = 20;
pub const MPT_LOD2_WALL: u32 = 0;
pub const MPT_LOD2_ROOF: u32 = 1;

pub struct MptLod2Tile(Tile);
pub struct MptLod2Style(Style);

/// A built tile's mesh; pointers stay valid until `mpt_lod2_tile_free`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MptLod2Mesh {
    pub vertices: *const u8,
    pub vertex_count: u32,
    pub indices: *const u32,
    pub index_count: u32,
    pub feature_count: u32,
    /// footprint shapes reused from the cache / built / failed (drawn flat)
    pub cache_hits: u32,
    pub built: u32,
    pub failed: u32,
}

unsafe fn cstr<'a>(s: *const c_char) -> Option<&'a str> {
    if s.is_null() {
        None
    } else {
        CStr::from_ptr(s).to_str().ok()
    }
}

unsafe fn json_arg(p: *const u8, len: usize) -> Result<serde_json::Value, String> {
    let b = slice(p, len).ok_or("null JSON")?;
    serde_json::from_slice(b).map_err(|e| format!("invalid JSON: {e}"))
}

/// Decode `layer` (e.g. "buildings") of an MLT tile z/x/y and build its LoD2 mesh. Null on error
/// (see `mpt_last_error`).
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_tile_build(bytes: *const u8, len: usize, z: u32, x: u32, y: u32, layer: *const c_char) -> *mut MptLod2Tile {
    guard(ptr::null_mut(), || {
        let b = slice(bytes, len).ok_or("null tile bytes")?;
        let layer = cstr(layer).unwrap_or("buildings");
        if z > 30 {
            return Err(format!("bad zoom {z}"));
        }
        let t = SHAPES.with(|c| build_tile(b, z, x, y, layer, &mut c.borrow_mut()))?;
        Ok(Box::into_raw(Box::new(MptLod2Tile(t))))
    })
}

#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_tile_free(tile: *mut MptLod2Tile) {
    if !tile.is_null() {
        drop(Box::from_raw(tile));
    }
}

#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_tile_mesh(tile: *const MptLod2Tile, out: *mut MptLod2Mesh) -> bool {
    let (Some(t), false) = (tile.as_ref(), out.is_null()) else { return false };
    let t = &t.0;
    *out = MptLod2Mesh {
        vertices: t.mesh.vertex_bytes().as_ptr(),
        vertex_count: t.mesh.verts.len() as u32,
        indices: t.mesh.idx.as_ptr(),
        index_count: t.mesh.idx.len() as u32,
        feature_count: t.features.len() as u32,
        cache_hits: t.stats.cache_hits,
        built: t.stats.built,
        failed: t.stats.failed,
    };
    true
}

fn to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => (*b).into(),
        Value::Num(n) => serde_json::Number::from_f64(*n).map_or(serde_json::Value::Null, Into::into),
        Value::Str(s) => s.clone().into(),
        Value::Color(_) => v.to_string_value().into(),
        Value::Array(a) => a.iter().map(to_json).collect(),
    }
}

/// `{"id": ..., "properties": {...}}` of feature `index` (the vertex `feature` value), or null.
/// Free with `mpt_string_free`.
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_feature_json(tile: *const MptLod2Tile, index: u32) -> *mut c_char {
    let Some(f) = tile.as_ref().and_then(|t| t.0.features.get(index as usize)) else { return ptr::null_mut() };
    let props: serde_json::Map<_, _> = f.props.iter().map(|(k, v)| (k.clone(), to_json(v))).collect();
    let j = serde_json::json!({ "id": f.id, "properties": props });
    CString::new(j.to_string()).map_or(ptr::null_mut(), CString::into_raw)
}

/// A style from `{"paint": {"roof-color": <expr>, ...}, "filter": <expr>}` (UTF-8, `len` bytes).
/// Properties: roof-color, roof-opacity, wall-color, wall-opacity, height-scale.
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_style_new(json: *const u8, len: usize) -> *mut MptLod2Style {
    guard(ptr::null_mut(), || {
        let s = std::str::from_utf8(slice(json, len).ok_or("null style")?).map_err(|e| e.to_string())?;
        Ok(Box::into_raw(Box::new(MptLod2Style(Style::from_json(if s.trim().is_empty() { "{}" } else { s })?))))
    })
}

#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_style_free(style: *mut MptLod2Style) {
    if !style.is_null() {
        drop(Box::from_raw(style));
    }
}

/// Set one paint property to an expression (JSON; `null` restores the default).
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_style_set_paint(style: *mut MptLod2Style, name: *const c_char, json: *const u8, len: usize) -> bool {
    guard(false, || {
        let s = style.as_mut().ok_or("null style")?;
        s.0.set_paint(cstr(name).ok_or("bad name")?, json_arg(json, len)?)?;
        Ok(true)
    })
}

/// Set the filter expression (JSON; `null` clears it).
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_style_set_filter(style: *mut MptLod2Style, json: *const u8, len: usize) -> bool {
    guard(false, || {
        let s = style.as_mut().ok_or("null style")?;
        s.0.set_filter(json_arg(json, len)?);
        Ok(true)
    })
}

/// Bumps on every change: re-evaluate tables whose revision differs.
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_style_revision(style: *const MptLod2Style) -> u64 {
    style.as_ref().map_or(0, |s| s.0.revision)
}

/// True when tables must be re-evaluated on zoom change.
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_style_zoom_dependent(style: *const MptLod2Style) -> bool {
    style.as_ref().is_some_and(|s| s.0.zoom_dependent())
}

#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_style_height_scale(style: *const MptLod2Style, zoom: f64) -> f64 {
    style.as_ref().map_or(1.0, |s| s.0.height_scale(zoom))
}

/// Rows of the colour table for `features` features at `width` texels per row (2 per `width`).
#[no_mangle]
pub extern "C" fn mpt_lod2_table_rows(features: u32, width: u32) -> u32 {
    Style::table_rows(features as usize, width.max(1) as usize) as u32
}

/// Fill `out` (RGBA8, `width × mpt_lod2_table_rows × 4` bytes, at most `out_len`) with the
/// tile's per-feature wall (even rows) and roof (odd rows) colours; alpha 0 = filtered out.
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_style_table(style: *const MptLod2Style, tile: *const MptLod2Tile, zoom: f64, width: u32, out: *mut u8, out_len: usize) -> bool {
    guard(false, || {
        let (s, t) = (style.as_ref().ok_or("null style")?, tile.as_ref().ok_or("null tile")?);
        let w = width.max(1) as usize;
        let need = w * Style::table_rows(t.0.features.len(), w) * 4;
        if out.is_null() || out_len < need {
            return Err(format!("colour table needs {need} bytes"));
        }
        let feats: Vec<StyleFeature> = t.0.features.iter().map(|f| StyleFeature { id: Some(f.id as f64), props: &f.props }).collect();
        s.0.evaluate(&feats, zoom, w, std::slice::from_raw_parts_mut(out, need));
        Ok(true)
    })
}

/// Model matrix (column-major, f64) of tile z/x/y's LoD2 frame in Mercator units (0..1, y down):
/// metres -> Mercator with y flipped (north up) and heights scaled by `height_scale`.
pub fn lod2_model(z: u32, x: u32, y: u32, height_scale: f64) -> [f64; 16] {
    let (cx, cy, mpu) = tile_frame(z, x, y);
    let s = 1.0 / mpu;
    [s, 0.0, 0.0, 0.0, 0.0, -s, 0.0, 0.0, 0.0, 0.0, s * height_scale, 0.0, cx, cy, 0.0, 1.0]
}

/// MVP of tile z/x/y's LoD2 mesh on a MapLibre frame (f64 maths, cast to f32 at the end).
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_tile_mvp(view: *const MptMapView, z: u32, x: u32, y: u32, height_scale: f64, out: *mut f32) -> bool {
    let (Some(v), false) = (view.as_ref(), out.is_null()) else { return false };
    if z > 30 {
        return false;
    }
    let mf = map_frame(&MapView { projection: v.projection, world_size: v.world_size, viewport_height: v.viewport_height, fov_y_radians: v.fov_y_radians }, &lod2_model(z, x, y, height_scale));
    std::slice::from_raw_parts_mut(out, 16).copy_from_slice(&mf.mvp);
    true
}

/// A tile address.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MptLod2TileId {
    pub z: u32,
    pub x: u32,
    pub y: u32,
}

/// The view's ground footprint (Mercator box) and centre, from the inverse projection: a 5×5 grid
/// of screen rays meets the ground plane; rays above the horizon are cut at `horizon` world px.
fn ground_box(v: &MptMapView) -> Option<([f64; 4], [f64; 2])> {
    let inv = mpt_runtime::math::invert(&v.projection)?;
    let w = v.world_size;
    let horizon = 3.0 * v.viewport_height.max(256.0);
    let ray = |nx: f64, ny: f64| -> Option<[f64; 2]> {
        let un = |z: f64| {
            let c = mpt_runtime::math::transform_point(&inv, [nx, ny, z]);
            [c[0] / c[3], c[1] / c[3], c[2] / c[3]]
        };
        let (a, b) = (un(-1.0), un(1.0));
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if !len.is_finite() || len == 0.0 {
            return None;
        }
        let t = if d[2].abs() > 1e-12 { -a[2] / d[2] } else { -1.0 };
        let t = if t > 0.0 { t.min(horizon / len) } else { horizon / len };
        Some([a[0] + d[0] * t, a[1] + d[1] * t])
    };
    let mut bx = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for i in 0..5 {
        for j in 0..5 {
            let p = ray(-1.0 + i as f64 * 0.5, -1.0 + j as f64 * 0.5)?;
            bx = [bx[0].min(p[0]), bx[1].min(p[1]), bx[2].max(p[0]), bx[3].max(p[1])];
        }
    }
    let c = ray(0.0, 0.0)?;
    Some((bx.map(|v| (v / w).clamp(0.0, 1.0)), [c[0] / w, c[1] / w]))
}

/// Tiles to draw for a MapLibre frame: zoom `floor(zoom)` clamped to `minzoom..=maxzoom`, covering
/// the view's ground footprint, most urgent first (distance to the centre in tile widths, as the
/// web layer orders them), at most `cap`. Returns the count written (0 below `minzoom - 0.5`).
#[no_mangle]
pub unsafe extern "C" fn mpt_lod2_cover(view: *const MptMapView, minzoom: u32, maxzoom: u32, out: *mut MptLod2TileId, cap: u32) -> u32 {
    let (Some(v), false) = (view.as_ref(), out.is_null()) else { return 0 };
    let vz = (v.world_size / 512.0).log2();
    if !vz.is_finite() || vz < minzoom as f64 - 0.5 {
        return 0;
    }
    let z = (vz.floor().max(0.0) as u32).clamp(minzoom, maxzoom.max(minzoom)).min(30);
    let Some((b, c)) = ground_box(v) else { return 0 };
    let n = (1u64 << z) as f64;
    let cell = |t: f64| ((t * n).floor()).clamp(0.0, n - 1.0) as u32;
    let mut tiles = Vec::new();
    for x in cell(b[0])..=cell(b[2]) {
        for y in cell(b[1])..=cell(b[3]) {
            let d = ((x as f64 + 0.5) / n - c[0]).hypot((y as f64 + 0.5) / n - c[1]);
            tiles.push((d, MptLod2TileId { z, x, y }));
            if tiles.len() > 4096 {
                break;
            }
        }
    }
    tiles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let k = tiles.len().min(cap as usize);
    for (i, t) in tiles[..k].iter().enumerate() {
        *out.add(i) = t.1;
    }
    k as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lod2_through_the_c_abi() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../public/gis/port-waikato/mlt/16");
        let Some(xd) = std::fs::read_dir(dir).ok().and_then(|mut d| d.next()).and_then(Result::ok) else { return };
        let x: u32 = xd.file_name().to_string_lossy().parse().unwrap();
        let f = std::fs::read_dir(xd.path()).unwrap().next().unwrap().unwrap();
        let y: u32 = f.file_name().to_string_lossy().trim_end_matches(".mlt").parse().unwrap();
        let bytes = std::fs::read(f.path()).unwrap();
        unsafe {
            let t = mpt_lod2_tile_build(bytes.as_ptr(), bytes.len(), 16, x, y, c"buildings".as_ptr());
            assert!(!t.is_null());
            let mut m: MptLod2Mesh = std::mem::zeroed();
            assert!(mpt_lod2_tile_mesh(t, &mut m));
            assert_eq!(m.index_count % 3, 0);
            if m.feature_count > 0 {
                let j = mpt_lod2_feature_json(t, 0);
                let v: serde_json::Value = serde_json::from_str(CStr::from_ptr(j).to_str().unwrap()).unwrap();
                assert!(v["properties"]["height"].is_number());
                crate::mpt_string_free(j);
            }
            let st = br##"{"paint":{"wall-color":"#ff0000"},"filter":[">=",["get","height"],0]}"##;
            let s = mpt_lod2_style_new(st.as_ptr(), st.len());
            assert!(!s.is_null());
            let rows = mpt_lod2_table_rows(m.feature_count, 256) as usize;
            let mut table = vec![0u8; 256 * rows * 4];
            assert!(mpt_lod2_style_table(s, t, 16.0, 256, table.as_mut_ptr(), table.len()));
            if m.feature_count > 0 {
                assert_eq!(&table[0..4], &[255, 0, 0, 255]);
            }
            assert!(!mpt_lod2_style_table(s, t, 16.0, 256, table.as_mut_ptr(), 3), "short buffer refused");
            let bad = b"[\"nope\"";
            assert!(!mpt_lod2_style_set_paint(s, c"roof-color".as_ptr(), bad.as_ptr(), bad.len()));
            mpt_lod2_style_free(s);
            mpt_lod2_tile_free(t);
        }
    }

    #[test]
    fn tile_model_puts_metres_at_their_mercator_position() {
        let (z, x, y) = (16, 64573, 40116);
        let m = lod2_model(z, x, y, 1.0);
        let (cx, cy, mpu) = tile_frame(z, x, y);
        // 100 m east, 50 m north of the tile centre
        let (px, py) = (m[0] * 100.0 + m[4] * 50.0 + m[12], m[1] * 100.0 + m[5] * 50.0 + m[13]);
        assert!((px - (cx + 100.0 / mpu)).abs() < 1e-15);
        assert!((py - (cy - 50.0 / mpu)).abs() < 1e-15);
    }

    #[test]
    fn cover_looks_down_on_the_centre_tile() {
        // straight down on (174.71, -37.39) at zoom 16.3
        let zoom = 16.3f64;
        let w = 512.0 * zoom.exp2();
        let (mx, my) = ((174.71 + 180.0) / 360.0, {
            let l = (-37.39f64).to_radians();
            (1.0 - (l.tan() + 1.0 / l.cos()).ln() / std::f64::consts::PI) / 2.0
        });
        let fov = 0.6435f64;
        let f = 1.0 / (fov / 2.0).tan();
        let (near, far) = (1.0, 1e5);
        let h = 1000.0 * 0.5 / (fov / 2.0).tan(); // 1000 px viewport: one world px per screen px
        let proj = [f, 0.0, 0.0, 0.0, 0.0, f, 0.0, 0.0, 0.0, 0.0, (far + near) / (near - far), -1.0, 0.0, 0.0, 2.0 * far * near / (near - far), 0.0];
        let view = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -mx * w, -my * w, -h, 1.0];
        let v = MptMapView { projection: mpt_runtime::math::mul(&proj, &view), world_size: w, viewport_height: 1000.0, fov_y_radians: fov };
        let mut out = [MptLod2TileId::default(); 64];
        let n = unsafe { mpt_lod2_cover(&v, 13, 16, out.as_mut_ptr(), 64) } as usize;
        let want = MptLod2TileId { z: 16, x: (mx * 65536.0) as u32, y: (my * 65536.0) as u32 };
        assert_eq!(out[0], want);
        // a 1000 px view at 16.3 spans ~1.2 tiles of 512·2^0.3 px: a handful of tiles
        assert!((1..=9).contains(&n), "{n}");
        assert!(out[..n].iter().all(|t| t.z == 16 && t.x.abs_diff(want.x) <= 1 && t.y.abs_diff(want.y) <= 1));
        assert_eq!(unsafe { mpt_lod2_cover(&v, 17, 18, out.as_mut_ptr(), 64) }, 0, "below minzoom");
    }
}
