//! Where a tileset sits: in the platform's site frame (three.js scene in grid cells) or on a Web
//! Mercator map (MapLibre Native / GL JS). Everything is built in f64 and only the final
//! model-view-projection is cast to f32 ("relative to centre"): vertices are small local metres,
//! so a building stays rock steady at zoom 22 where raw Mercator floats would jitter.

use crate::lod::Camera;
use crate::math::{invert, mul, transform_point, Mat4};
use mpt_format::tileset::{Crs, GeoOrigin};

/// Must match `src/lib/osm.ts` (projector), so web and native place things identically.
pub const M_PER_DEG_LAT: f64 = 110_574.0;
pub const M_PER_DEG_LON_EQUATOR: f64 = 111_320.0;
/// Web Mercator circumference (EPSG:3857), metres.
pub const EARTH_CIRCUMFERENCE: f64 = 40_075_016.685_578_49;

/// The site a three.js scene is laid out on (`SceneFrame` in `src/mpt/tileset.ts`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SiteFrame {
    pub lat: f64,
    pub lon: f64,
    /// Grid rotation, degrees clockwise from north.
    pub rotation: f64,
    pub cell_meters: f64,
}

/// One yaw, one offset and one uniform scale (three.js `rotation.y`, `position`, `scale`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub position: [f64; 3],
    pub rotation_y: f64,
    pub scale: f64,
}

impl Placement {
    /// translate * rotateY * scale, column-major.
    pub fn matrix(&self) -> Mat4 {
        let (s, c) = self.rotation_y.sin_cos();
        let k = self.scale;
        let p = self.position;
        [c * k, 0.0, -s * k, 0.0, 0.0, k, 0.0, 0.0, s * k, 0.0, c * k, 0.0, p[0], p[1], p[2], 1.0]
    }
}

/// Port of `tilesetPlacement` (`src/mpt/tileset.ts`); both are tested against the same cases.
pub fn site_placement(crs: &Crs, frame: Option<&SiteFrame>, y_offset_metres: f64) -> Placement {
    let cm = frame.map_or(10.0, |f| f.cell_meters);
    let (Some(f), Some(o)) = (frame, crs.origin) else {
        return Placement { position: [0.0, y_offset_metres / cm, 0.0], rotation_y: 0.0, scale: 1.0 / cm };
    };
    let kx = M_PER_DEG_LON_EQUATOR * f.lat.to_radians().cos();
    let (dx, dz) = ((o.lon - f.lon) * kx, -(o.lat - f.lat) * M_PER_DEG_LAT);
    let (s, c) = f.rotation.to_radians().sin_cos();
    let (gx, gz) = (dx * c + dz * s, -dx * s + dz * c);
    Placement { position: [gx / cm, y_offset_metres / cm, gz / cm], rotation_y: (f.rotation - crs.rotation).to_radians(), scale: 1.0 / cm }
}

/// WGS84 -> Web Mercator unit square (x east 0..1 from -180, y south 0..1 from the north edge).
pub fn lnglat_to_mercator(lon: f64, lat: f64) -> [f64; 2] {
    let lat = lat.clamp(-85.051_128_78, 85.051_128_78).to_radians();
    [(lon + 180.0) / 360.0, (1.0 - (std::f64::consts::FRAC_PI_4 + lat / 2.0).tan().ln() / std::f64::consts::PI) / 2.0]
}

/// Mercator units per metre on the ground at a latitude (also used for heights, like MapLibre).
pub fn mercator_units_per_metre(lat: f64) -> f64 {
    1.0 / (EARTH_CIRCUMFERENCE * lat.to_radians().cos())
}

/// Tileset-local metres (x east, y up, z south, turned by `crs.rotation`) -> Mercator units
/// (x east, y south, z up). Multiply on the left by `projection * scale(worldSize)` to draw.
pub fn mercator_model_matrix(origin: GeoOrigin, rotation_deg: f64, height_metres: f64) -> Mat4 {
    let [mx, my] = lnglat_to_mercator(origin.lon, origin.lat);
    let k = mercator_units_per_metre(origin.lat);
    let (s, c) = rotation_deg.to_radians().sin_cos();
    // local x -> bearing rotation+90; local -z -> bearing rotation; local y -> up
    [c * k, s * k, 0.0, 0.0, 0.0, 0.0, k, 0.0, -s * k, c * k, 0.0, 0.0, mx, my, height_metres * k, 1.0]
}

/// The model matrix for a tileset on a map, from its `crs` (None when it has no georeference).
pub fn tileset_mercator_matrix(crs: &Crs, height_metres: f64) -> Option<Mat4> {
    crs.origin.map(|o| mercator_model_matrix(o, crs.rotation, height_metres))
}

/// A MapLibre frame: projection in world pixels (`worldSize = tileSize * 2^zoom`), as Native's
/// `CustomLayerRenderParameters::projectionMatrix` and GL JS's `transform.projMatrix` give it.
#[derive(Debug, Clone, Copy)]
pub struct MapView {
    pub projection: Mat4,
    pub world_size: f64,
    pub viewport_height: f64,
    pub fov_y_radians: f64,
}

/// What a native layer needs each frame: the f32 MVP for the shaders and the runtime's camera.
#[derive(Debug, Clone, Copy)]
pub struct MapFrame {
    pub mvp: [f32; 16],
    pub camera: Camera,
}

pub fn map_frame(view: &MapView, model: &Mat4) -> MapFrame {
    let w = view.world_size;
    let scale = [w, 0.0, 0.0, 0.0, 0.0, w, 0.0, 0.0, 0.0, 0.0, w, 0.0, 0.0, 0.0, 0.0, 1.0];
    let mvp = mul(&view.projection, &mul(&scale, model));
    let position = eye_from_view_proj(&mvp).unwrap_or([0.0; 3]);
    MapFrame { mvp: mvp.map(|v| v as f32), camera: Camera::perspective(mvp, position, view.viewport_height, view.fov_y_radians) }
}

/// Eye position in the model frame of a perspective model-view-projection: the point that maps
/// to clip-space infinity along z.
pub fn eye_from_view_proj(mvp: &Mat4) -> Option<[f64; 3]> {
    let inv = invert(mvp)?;
    let e: [f64; 4] = std::array::from_fn(|r| inv[8 + r]);
    if e[3].abs() < 1e-300 {
        return None;
    }
    Some([e[0] / e[3], e[1] / e[3], e[2] / e[3]])
}

/// Clip -> normalised device coordinates of a local point (for tests and screen-space picking).
pub fn project(mvp: &Mat4, p: [f64; 3]) -> [f64; 3] {
    let c = transform_point(mvp, p);
    [c[0] / c[3], c[1] / c[3], c[2] / c[3]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::IDENTITY;

    const FRAME: SiteFrame = SiteFrame { lat: 24.834, lon: 46.68, rotation: 30.0, cell_meters: 10.0 };

    fn crs(lat: f64, lon: f64, rotation: f64) -> Crs {
        Crs { origin: Some(GeoOrigin { lat, lon, h: 0.0 }), projected: None, rotation }
    }

    fn apply(m: &Mat4, p: [f64; 3]) -> [f64; 3] {
        let r = transform_point(m, p);
        [r[0], r[1], r[2]]
    }

    // the same two cases as src/mpt/mpt.test.ts ("tileset placement")
    #[test]
    fn site_tileset_lands_on_the_site() {
        let p = site_placement(&crs(24.834, 46.68, 30.0), Some(&FRAME), 0.0);
        assert!(p.position.iter().all(|v| v.abs() < 1e-9));
        assert!(p.rotation_y.abs() < 1e-12);
        assert_eq!(p.scale, 0.1);
    }

    #[test]
    fn true_north_lidar_rotates_into_the_grid() {
        let east = 100.0 / (M_PER_DEG_LON_EQUATOR * 24.834f64.to_radians().cos());
        let p = site_placement(&crs(24.834, 46.68 + east, 0.0), Some(&FRAME), 0.0);
        let q = apply(&p.matrix(), [0.0, 0.0, -50.0]);
        let a = 30f64.to_radians();
        assert!((q[0] - (100.0 * a.cos() - 50.0 * a.sin()) / 10.0).abs() < 1e-3);
        assert!((q[2] - (-100.0 * a.sin() - 50.0 * a.cos()) / 10.0).abs() < 1e-3);
    }

    #[test]
    fn mercator_matrix_points_north_and_east() {
        let o = GeoOrigin { lat: 24.834, lon: 46.68, h: 0.0 };
        let m = mercator_model_matrix(o, 0.0, 0.0);
        let [mx, my] = lnglat_to_mercator(o.lon, o.lat);
        let k = mercator_units_per_metre(o.lat);
        let north = apply(&m, [0.0, 0.0, -100.0]);
        assert!((north[0] - mx).abs() < 1e-15 && (north[1] - (my - 100.0 * k)).abs() < 1e-15);
        let east = apply(&m, [100.0, 0.0, 0.0]);
        assert!((east[0] - (mx + 100.0 * k)).abs() < 1e-15);
        assert!((apply(&m, [0.0, 10.0, 0.0])[2] - 10.0 * k).abs() < 1e-18);
        // rotated 90: the frame's -z points east
        let r = mercator_model_matrix(o, 90.0, 0.0);
        let fwd = apply(&r, [0.0, 0.0, -100.0]);
        assert!((fwd[0] - (mx + 100.0 * k)).abs() < 1e-12 && (fwd[1] - my).abs() < 1e-12);
        // 1 km north is ~1 km on the map (within 1%: the site projector's 110574 m per degree of
        // latitude is ellipsoidal, Web Mercator is spherical)
        let lat_n = 24.834 + 1000.0 / M_PER_DEG_LAT;
        let my_n = lnglat_to_mercator(46.68, lat_n)[1];
        assert!(((my - my_n) / k - 1000.0).abs() < 10.0);
    }

    #[test]
    fn eye_is_recovered_from_the_mvp() {
        let fov = 50f64.to_radians();
        let f = 1.0 / (fov / 2.0).tan();
        let proj = [f, 0.0, 0.0, 0.0, 0.0, f, 0.0, 0.0, 0.0, 0.0, -1.0002, -1.0, 0.0, 0.0, -0.2, 0.0];
        let mut view = IDENTITY;
        view[12] = -3.0;
        view[13] = -4.0;
        view[14] = -5.0;
        let e = eye_from_view_proj(&mul(&proj, &view)).unwrap();
        assert!((e[0] - 3.0).abs() < 1e-9 && (e[1] - 4.0).abs() < 1e-9 && (e[2] - 5.0).abs() < 1e-9);
    }
}
