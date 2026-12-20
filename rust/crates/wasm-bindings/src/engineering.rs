//! Engineering analysis for the web app: coarse JSON-in / JSON-out calls over the
//! `engineering-*` crates, meant to run in a Web Worker (src/workers/engineering.worker.ts).
//! The same functions back the `mpt qa` CLI, so web and CLI report identical numbers.

use engineering_geometry::geometries::EngineeringPolygon;
use engineering_geometry::primitives::{CrsRef, Point, Point2D, Point3D};
use engineering_geometry::primitives::FeatureId;
use engineering_qaqc::checkpoint::{hull, void_areas};
use engineering_qaqc::primitives::QualityCategory;
use engineering_qaqc::rmse::RmseResult;
use engineering_spatial::primitives::ProjectedCoord;
use engineering_survey::primitives::*;
use engineering_survey::traverse::TraverseComputer;
use engineering_terrain::analysis::ContourParams;
use engineering_terrain::tin::{interpolate, tin_contours, EngineeringTIN, TinBuilder};
use engineering_terrain::volume::{tin_volume_above_datum, VolumeParams};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct TerrainRequest {
    /// Ground points [x, y, z] in a projected CRS, metres.
    pub points: Vec<[f64; 3]>,
    /// Datum for the volume; defaults to the lowest point.
    pub datum: Option<f64>,
    /// Contour interval in metres; 0 or missing = no contours.
    #[serde(default)]
    pub contour_interval: f64,
    /// Every Nth contour is an index contour (default 5).
    pub index_every: Option<u32>,
    /// Volume grid cell in metres (default: ~1/200 of the extent).
    pub cell_size: Option<f64>,
}

#[derive(Serialize)]
pub struct Contour {
    pub z: f64,
    pub index: bool,
    pub coords: Vec<[f64; 2]>,
}

#[derive(Serialize)]
pub struct TerrainReport {
    pub vertices: usize,
    pub triangles: usize,
    pub area_2d: f64,
    pub area_3d: f64,
    pub z_min: f64,
    pub z_max: f64,
    pub datum: f64,
    /// Volume of ground above the datum, m³.
    pub volume_above_datum: f64,
    /// Volume of voids below the datum (where the surface dips under it), m³.
    pub volume_below_datum: f64,
    pub cell_size: f64,
    pub contours: Vec<Contour>,
}

fn build_tin(points: &[[f64; 3]]) -> Result<EngineeringTIN, String> {
    if points.len() < 3 {
        return Err(format!("need at least 3 points, got {}", points.len()));
    }
    let mut b = TinBuilder::new(CrsRef::wgs84());
    for p in points {
        if !(p[0].is_finite() && p[1].is_finite() && p[2].is_finite()) {
            return Err("points must be finite".into());
        }
        b.add_point(Point3D::new(p[0], p[1], p[2]));
    }
    b.build().map_err(|e| format!("TIN: {e}"))
}

fn xy(p: &Point) -> [f64; 2] {
    match p {
        Point::Point2D(p) => [p.x, p.y],
        Point::Point3D(p) => [p.x, p.y],
    }
}

pub fn terrain_report(req: &TerrainRequest) -> Result<TerrainReport, String> {
    let tin = build_tin(&req.points)?;
    let (mut x0, mut y0, mut z0) = (f64::MAX, f64::MAX, f64::MAX);
    let (mut x1, mut y1, mut z1) = (f64::MIN, f64::MIN, f64::MIN);
    for p in &req.points {
        x0 = x0.min(p[0]); y0 = y0.min(p[1]); z0 = z0.min(p[2]);
        x1 = x1.max(p[0]); y1 = y1.max(p[1]); z1 = z1.max(p[2]);
    }
    let datum = req.datum.unwrap_or(z0);
    let cell = req.cell_size.filter(|c| *c > 0.0).unwrap_or(((x1 - x0).max(y1 - y0) / 200.0).max(1e-3));
    let boundary = EngineeringPolygon::from_exterior(vec![
        Point2D::new(x0, y0), Point2D::new(x1, y0), Point2D::new(x1, y1), Point2D::new(x0, y1),
    ]);
    let params = VolumeParams { cell_size: cell, ..Default::default() };
    let vol = tin_volume_above_datum(&tin, datum, &boundary, &params).map_err(|e| format!("volume: {e}"))?;

    let mut contours = Vec::new();
    if req.contour_interval > 0.0 {
        let n = ((z1 - z0) / req.contour_interval).ceil();
        if n > 2000.0 {
            return Err(format!("contour interval {} m gives {n} levels; use a larger interval", req.contour_interval));
        }
        let cp = ContourParams {
            interval: req.contour_interval,
            index_interval: req.index_every.unwrap_or(5).max(1),
            ..Default::default()
        };
        for c in tin_contours(&tin, &cp).map_err(|e| format!("contours: {e}"))? {
            contours.push(Contour { z: c.elevation, index: c.index == 1, coords: c.geometry.coords.iter().map(xy).collect() });
        }
    }
    // The volume module labels ground above the datum "fill" (see QA_QC_REPORT.md); report it plainly.
    Ok(TerrainReport {
        vertices: tin.vertex_count(),
        triangles: tin.triangle_count(),
        area_2d: tin.total_area_2d(),
        area_3d: tin.total_area_3d(),
        z_min: z0,
        z_max: z1,
        datum,
        volume_above_datum: vol.fill_volume,
        volume_below_datum: vol.cut_volume,
        cell_size: cell,
        contours,
    })
}

#[derive(Deserialize)]
pub struct CheckpointRequest {
    /// Surface points [x, y, z] (e.g. LiDAR ground).
    pub surface: Vec<[f64; 3]>,
    /// Surveyed checkpoints: id and [x, y, z].
    pub checkpoints: Vec<Checkpoint>,
    /// Vertical RMSE tolerance in metres (default 0.10, ASPRS 10 cm class).
    pub tolerance: Option<f64>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Checkpoint {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Serialize)]
pub struct CheckpointResidual {
    pub id: String,
    pub surface_z: Option<f64>,
    /// surface − checkpoint, metres; None when outside the surface.
    pub dz: Option<f64>,
}

#[derive(Serialize)]
pub struct CheckpointReport {
    pub used: usize,
    pub outside: usize,
    pub tolerance: f64,
    pub rmse_z: f64,
    pub mean_dz: f64,
    pub std_dz: f64,
    pub max_abs_dz: f64,
    pub p95_abs_dz: f64,
    /// ASPRS 2014 / NSSDA vertical accuracy at 95 % (1.96 × RMSEz).
    pub nssda_95: f64,
    pub passes: bool,
    pub residuals: Vec<CheckpointResidual>,
    /// Parts of the surface without checkpoints, largest first: area in m² and centre. They lie
    /// farther from every checkpoint than the spacing of as many on an even grid.
    pub voids: Vec<CheckpointVoid>,
}

#[derive(Serialize)]
pub struct CheckpointVoid {
    pub area: f64,
    pub x: f64,
    pub y: f64,
}

pub fn checkpoint_report(req: &CheckpointRequest) -> Result<CheckpointReport, String> {
    let tin = build_tin(&req.surface)?;
    let tolerance = req.tolerance.unwrap_or(0.10);
    let mut residuals = Vec::with_capacity(req.checkpoints.len());
    let mut dz = Vec::new();
    for c in &req.checkpoints {
        // `interpolate` falls back to the nearest vertex outside the TIN; a checkpoint off the
        // surface has no residual, so test coverage first.
        let s = tin.locate_point(c.x, c.y).and_then(|_| interpolate(&tin, c.x, c.y).ok());
        let d = s.map(|s| s - c.z);
        if let Some(d) = d {
            dz.push(d);
        }
        residuals.push(CheckpointResidual { id: c.id.clone(), surface_z: s, dz: d });
    }
    if dz.is_empty() {
        return Err("no checkpoint falls inside the surface".into());
    }
    let on: Vec<[f64; 2]> = req.checkpoints.iter().zip(&residuals).filter(|(_, r)| r.dz.is_some()).map(|(c, _)| [c.x, c.y]).collect();
    let voids = void_areas(&on, &hull(req.surface.iter().map(|p| [p[0], p[1]])));
    let voids = voids.iter().map(|v| CheckpointVoid { area: v.area, x: v.centroid.x, y: v.centroid.y }).collect();
    let r = RmseResult::new(QualityCategory::Vertical, &dz, tolerance).map_err(|e| format!("RMSE: {e}"))?;
    Ok(CheckpointReport {
        used: dz.len(),
        outside: req.checkpoints.len() - dz.len(),
        tolerance,
        rmse_z: r.rmse,
        mean_dz: r.mean_error,
        std_dz: r.std_dev,
        max_abs_dz: r.max_error,
        p95_abs_dz: r.percentile_95,
        nssda_95: 1.96 * r.rmse,
        passes: r.passes,
        residuals,
        voids,
    })
}

/// Where the tileset's local frame sits in its projected CRS.
#[derive(Deserialize, Clone)]
pub struct Projected {
    pub epsg: u32,
    /// Easting, northing, height of the local origin.
    pub origin: [f64; 3],
}

/// The TIN of some points with its triangles counter-clockwise, and its contours (interval 0 = none).
#[allow(clippy::type_complexity)]
pub(crate) fn terrain_mesh(pts: &[[f64; 3]], contour_interval: f64) -> Result<(Vec<[f64; 3]>, Vec<[u32; 3]>, Vec<Contour>), String> {
    let tin = build_tin(pts)?;
    let mut contours = Vec::new();
    if contour_interval > 0.0 {
        contours = terrain_report(&TerrainRequest { points: pts.to_vec(), datum: None, contour_interval, index_every: None, cell_size: None })?.contours;
    }
    let faces = tin
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            let (p, q, r) = (&tin.vertices[a as usize], &tin.vertices[b as usize], &tin.vertices[c as usize]);
            let up = (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x) > 0.0;
            if up { [a, b, c] } else { [a, c, b] }
        })
        .collect();
    Ok((tin.vertices.iter().map(|v| [v.x, v.y, v.z]).collect(), faces, contours))
}

#[derive(Deserialize, Clone)]
pub struct TraverseRequest {
    /// Start point: easting, northing and, when known, height.
    pub easting: f64,
    pub northing: f64,
    pub height: Option<f64>,
    /// Azimuth of the first leg, degrees clockwise from grid north.
    pub azimuth: f64,
    pub stations: Vec<TraverseLeg>,
    /// Transit rule instead of the compass (Bowditch) rule.
    #[serde(default)]
    pub transit: bool,
    /// "compass", "transit", "crandall" or "least_squares"; wins over `transit` when given.
    #[serde(default)]
    pub method: Option<String>,
    /// Allowed angular misclosure, seconds (default 30).
    pub angular_tolerance: Option<f64>,
    /// Required precision 1:N (default 10000).
    pub min_precision: Option<f64>,
}

/// One station of a closed loop; its leg runs to the next station, the last one back to the start.
#[derive(Deserialize, Clone)]
pub struct TraverseLeg {
    pub id: String,
    /// Clockwise from the previous station to the next, decimal degrees.
    pub angle: f64,
    /// Slope distance to the next station, metres.
    pub distance: f64,
    /// Zenith angle, degrees; missing = horizontal distance.
    pub zenith: Option<f64>,
}

#[derive(Serialize)]
pub struct TraversePoint {
    pub id: String,
    pub easting: f64,
    pub northing: f64,
    pub height: Option<f64>,
    /// Size of the horizontal correction, metres.
    pub correction: f64,
}

#[derive(Serialize)]
pub struct TraverseReport {
    pub length: f64,
    /// Seconds.
    pub angular_misclosure: f64,
    pub linear_misclosure: f64,
    /// N of 1:N; None when the loop closes exactly.
    pub precision: Option<f64>,
    pub passes: bool,
    pub area: f64,
    pub points: Vec<TraversePoint>,
}

pub fn traverse_report(req: &TraverseRequest) -> Result<TraverseReport, String> {
    let n = req.stations.len();
    if n < 3 {
        return Err(format!("a closed traverse needs at least 3 stations, got {n}"));
    }
    let numbers = req.stations.iter().flat_map(|s| [s.angle, s.distance, s.zenith.unwrap_or(90.0)]);
    if !numbers.chain([req.easting, req.northing, req.azimuth]).all(f64::is_finite) || req.stations.iter().any(|s| s.distance <= 0.0) {
        return Err("angles and distances must be numbers, distances above zero".into());
    }
    let ids: Vec<FeatureId> = (0..n).map(|_| FeatureId::new()).collect();
    let known = |id, e, n, h| SurveyPoint {
        id,
        coordinate: ProjectedCoord::new(e, n, h),
        description: String::new(),
        quality: SurveyQualityClass::Class1,
        source: PointSource::Traverse,
        metadata: SurveyPointMetadata::default(),
    };
    // the first backsight only carries a direction: first-leg azimuth minus the first angle
    let back = (req.azimuth - req.stations[0].angle).to_radians();
    let mark = known(FeatureId::new(), req.easting + 1000.0 * back.sin(), req.northing + 1000.0 * back.cos(), None);
    let stations = req
        .stations
        .iter()
        .enumerate()
        .map(|(i, s)| TraverseStation {
            id: FeatureId::new(),
            point_id: ids[i],
            backsight_id: Some(if i == 0 { mark.id } else { ids[i - 1] }),
            foresight_id: Some(ids[(i + 1) % n]),
            horizontal_angle: Some(s.angle),
            vertical_angle: s.zenith,
            slope_distance: Some(s.distance),
            height_instrument: 0.0,
            height_target: 0.0,
            temperature: None,
            pressure: None,
            ppm: None,
        })
        .collect();
    let method = match req.method.as_deref() {
        Some("transit") => TraverseAdjustmentMethod::TransitRule,
        Some("crandall") => TraverseAdjustmentMethod::CrandallMethod,
        Some("least_squares") => TraverseAdjustmentMethod::LeastSquares,
        Some("compass") => TraverseAdjustmentMethod::CompassRule,
        Some(other) => return Err(format!("unknown adjustment method {other:?}; use compass, transit, crandall or least_squares")),
        None if req.transit => TraverseAdjustmentMethod::TransitRule,
        None => TraverseAdjustmentMethod::CompassRule,
    };
    let r = TraverseComputer::new(stations, vec![known(ids[0], req.easting, req.northing, req.height), mark], method)
        .with_tolerances(req.angular_tolerance.unwrap_or(30.0), req.min_precision.unwrap_or(10_000.0))
        .compute()
        .map_err(|e| e.to_string())?;
    let xy: Vec<(f64, f64)> = r.adjusted_coordinates.iter().map(|p| (p.coordinate.easting, p.coordinate.northing)).collect();
    // relative to the start: full coordinates would lose the small area in the products
    let (e0, n0) = xy[0];
    let area = xy.windows(2).map(|w| (w[0].0 - e0) * (w[1].1 - n0) - (w[1].0 - e0) * (w[0].1 - n0)).sum::<f64>().abs() / 2.0;
    let length = r.raw_coordinates.windows(2).map(|w| (w[1].coordinate.easting - w[0].coordinate.easting).hypot(w[1].coordinate.northing - w[0].coordinate.northing)).sum();
    let points = r.adjusted_coordinates[..n]
        .iter()
        .enumerate()
        .map(|(i, p)| TraversePoint {
            id: req.stations[i].id.clone(),
            easting: p.coordinate.easting,
            northing: p.coordinate.northing,
            height: p.coordinate.elevation,
            correction: if i == 0 { 0.0 } else { r.adjustments[i - 1].delta_easting.hypot(r.adjustments[i - 1].delta_northing) },
        })
        .collect();
    Ok(TraverseReport {
        length,
        angular_misclosure: r.angular_closure,
        linear_misclosure: r.linear_closure,
        precision: r.precision_ratio.is_finite().then_some(r.precision_ratio),
        passes: r.meets_tolerance,
        area,
        points,
    })
}

pub fn traverse_report_json(json: &str) -> Result<String, String> {
    let req: TraverseRequest = serde_json::from_str(json).map_err(|e| format!("request: {e}"))?;
    serde_json::to_string(&traverse_report(&req)?).map_err(|e| e.to_string())
}

pub fn terrain_report_json(json: &str) -> Result<String, String> {
    let req: TerrainRequest = serde_json::from_str(json).map_err(|e| format!("request: {e}"))?;
    serde_json::to_string(&terrain_report(&req)?).map_err(|e| e.to_string())
}

pub fn checkpoint_report_json(json: &str) -> Result<String, String> {
    let req: CheckpointRequest = serde_json::from_str(json).map_err(|e| format!("request: {e}"))?;
    serde_json::to_string(&checkpoint_report(&req)?).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
pub struct GridRequest {
    pub epsg: u32,
    pub easting: f64,
    pub northing: f64,
}

#[derive(Serialize, Debug)]
pub struct GridReport {
    pub lat: f64,
    pub lon: f64,
    /// Degrees, grid north clockwise from true north.
    pub convergence: f64,
    pub scale: f64,
}

/// Convergence and scale where a survey sits on its grid (UTM, NZTM, MGI Austria GK).
pub fn grid_factors_json(json: &str) -> Result<String, String> {
    let req: GridRequest = serde_json::from_str(json).map_err(|e| format!("request: {e}"))?;
    let grid = engineering_spatial::TmGrid::for_epsg(req.epsg).ok_or_else(|| format!("EPSG:{} is not a Transverse Mercator grid this code knows", req.epsg))?;
    let (lat, lon) = grid.inverse(req.easting, req.northing);
    let f = grid.factors_at(lat, lon);
    serde_json::to_string(&GridReport { lat, lon, convergence: f.convergence, scale: f.scale }).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
pub struct SiteRequest {
    /// The parcel's corners, easting and northing in metres, in order.
    pub ring: Vec<[f64; 2]>,
    /// The side on the street, from ring[front_edge] to the next corner.
    #[serde(default)]
    pub front_edge: usize,
    pub front: f64,
    pub rear: f64,
    pub side: f64,
    /// Rational method: runoff coefficient, rainfall intensity in mm/h, flow path slope in m/m.
    pub runoff_coefficient: f64,
    pub intensity: f64,
    pub slope: f64,
}

#[derive(Serialize, Debug)]
pub struct SiteReport {
    pub area: f64,
    pub perimeter: f64,
    pub frontage: f64,
    pub depth: f64,
    pub shape_index: f64,
    pub buildable_area: f64,
    /// The building envelope, easting and northing, closed (first corner repeated); empty when nothing is left to build on.
    pub envelope: Vec<[f64; 2]>,
    /// Longest flow path taken as the parcel's diagonal, in metres, and Kirpich time in minutes.
    pub flow_length: f64,
    pub time_of_concentration: f64,
    /// Peak runoff, m³/s.
    pub peak_flow: f64,
}

pub fn site_report(req: &SiteRequest) -> Result<SiteReport, String> {
    use engineering_features::drainage::{RationalMethodAnalyzer, TcMethod};
    use engineering_features::parcel::{ParcelAnalyzer, SubdivisionEngine};
    use engineering_features::primitives::*;
    if req.ring.len() < 3 {
        return Err("a parcel needs at least 3 corners".into());
    }
    let exterior: Vec<Point3DElevation> = req.ring.iter().map(|p| Point3DElevation::new(p[0], p[1], 0.0)).collect();
    let area = req.ring.iter().zip(req.ring.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs() / 2.0;
    let setbacks = SetbackRequirements { front: req.front, rear: req.rear, side_left: req.side, side_right: req.side, corner: req.side };
    let parcel = ParcelPolygon {
        id: FeatureId::nil(),
        exterior: exterior.clone(),
        holes: vec![],
        area,
        parcel_type: ParcelType::Residential,
        zoning: String::new(),
        setbacks: setbacks.clone(),
    };
    let a = ParcelAnalyzer::analyze(&parcel, req.front_edge).map_err(|e| e.to_string())?;
    let envelope = SubdivisionEngine::building_envelope(&parcel, &setbacks, req.front_edge).map_err(|e| e.to_string())?;
    let (x0, y0, x1, y1) = a.bounding_box;
    let flow_length = (x1 - x0).hypot(y1 - y0);
    let basin = DrainageBasin {
        id: FeatureId::nil(),
        name: "site".into(),
        boundary: exterior,
        area,
        time_of_concentration: 0.0,
        runoff_coefficient: req.runoff_coefficient,
        design_storm: DesignStorm { return_period: 10, duration: 0.0, intensity: req.intensity, method: StormMethod::Rational },
    };
    let tc = RationalMethodAnalyzer::time_of_concentration(&basin, TcMethod::Kirpich, flow_length, req.slope).map_err(|e| e.to_string())?;
    let peak_flow = RationalMethodAnalyzer::peak_flow(&basin, &basin.design_storm);
    Ok(SiteReport {
        area,
        perimeter: a.perimeter,
        frontage: a.frontage,
        depth: a.depth,
        shape_index: a.shape_index,
        buildable_area: a.buildable_area,
        envelope: envelope.iter().map(|p| [p.easting, p.northing]).collect(),
        flow_length,
        time_of_concentration: tc,
        peak_flow,
    })
}

pub fn site_report_json(json: &str) -> Result<String, String> {
    let req: SiteRequest = serde_json::from_str(json).map_err(|e| format!("request: {e}"))?;
    serde_json::to_string(&site_report(&req)?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_report_on_a_rectangular_lot() {
        // 30 m on the street, 40 m deep; 6 m front and rear, 3 m sides leave 24 x 28 m
        let req = SiteRequest { ring: vec![[0.0, 0.0], [30.0, 0.0], [30.0, 40.0], [0.0, 40.0]], front_edge: 0, front: 6.0, rear: 6.0, side: 3.0, runoff_coefficient: 0.9, intensity: 100.0, slope: 0.02 };
        let r = site_report(&req).unwrap();
        assert!((r.area - 1200.0).abs() < 1e-9 && (r.perimeter - 140.0).abs() < 1e-9 && (r.frontage - 30.0).abs() < 1e-9 && (r.depth - 40.0).abs() < 1e-9);
        assert!((r.buildable_area - 24.0 * 28.0).abs() < 1e-6, "{}", r.buildable_area);
        // Q = C I A / 360 with A in hectares
        assert!((r.peak_flow - 0.9 * 100.0 * 0.12 / 360.0).abs() < 1e-12);
        assert!((r.flow_length - 50.0).abs() < 1e-9 && (r.time_of_concentration - 0.0195 * 50f64.powf(0.77) * 0.02f64.powf(-0.385)).abs() < 1e-9);
        assert!(site_report(&SiteRequest { ring: vec![[0.0, 0.0], [1.0, 0.0]], ..req }).is_err());
    }


    fn plane(n: usize) -> Vec<[f64; 3]> {
        let mut v = Vec::new();
        for i in 0..n {
            for j in 0..n {
                let (x, y) = (i as f64, j as f64);
                v.push([x, y, 2.0 * x + 3.0 * y + 5.0]);
            }
        }
        v
    }

    #[test]
    fn terrain_report_on_a_plane() {
        let r = terrain_report(&TerrainRequest { points: plane(11), datum: Some(0.0), contour_interval: 10.0, index_every: Some(5), cell_size: Some(0.5) }).unwrap();
        assert_eq!(r.triangles, 200);
        assert!((r.area_2d - 100.0).abs() < 1e-9);
        assert!((r.volume_above_datum - 3000.0).abs() < 1e-6, "{}", r.volume_above_datum);
        assert!(r.volume_below_datum.abs() < 1e-9);
        // z spans 5..55: levels 10..50 → 5 contours, 50 is an index contour
        let levels: Vec<f64> = r.contours.iter().map(|c| c.z).collect();
        assert_eq!(levels.len(), 5, "{levels:?}");
        assert!(r.contours.iter().any(|c| c.index && (c.z - 50.0).abs() < 1e-9));
    }

    #[test]
    fn checkpoints_against_a_plane() {
        // Checkpoints 0.03 m below and 0.04 m above the surface: RMSE = sqrt((9+16)/2) cm.
        let cps = vec![
            Checkpoint { id: "a".into(), x: 2.5, y: 2.5, z: 2.0 * 2.5 + 3.0 * 2.5 + 5.0 - 0.03 },
            Checkpoint { id: "b".into(), x: 7.5, y: 4.0, z: 2.0 * 7.5 + 3.0 * 4.0 + 5.0 + 0.04 },
            Checkpoint { id: "out".into(), x: 50.0, y: 50.0, z: 0.0 },
        ];
        let r = checkpoint_report(&CheckpointRequest { surface: plane(11), checkpoints: cps, tolerance: Some(0.05) }).unwrap();
        // two checkpoints near the diagonal of the 10 m square leave its corners open
        assert!(!r.voids.is_empty() && r.voids.iter().map(|v| v.area).sum::<f64>() < 50.0);
        assert_eq!((r.used, r.outside), (2, 1));
        assert!((r.rmse_z - 12.5f64.sqrt() / 100.0).abs() < 1e-9, "{}", r.rmse_z);
        assert!(r.passes);
        assert!(r.residuals[2].dz.is_none());
    }

    #[test]
    fn bad_requests_are_errors_not_panics() {
        assert!(terrain_report_json("{\"points\":[[0,0,0],[1,1,1]]}").is_err());
        assert!(terrain_report_json("not json").is_err());
        assert!(checkpoint_report_json("{\"surface\":[[0,0,0],[1,0,0],[0,1,0]],\"checkpoints\":[]}").is_err());
    }

    #[test]
    fn export_places_the_terrain_in_its_crs() {
        use crate::export::ExportRequest;
        // local (x 1, z 2) is 1 m east and 2 m south of the origin
        let pts = vec![[0.0, 0.0, 5.0], [10.0, 0.0, 5.0], [0.0, 10.0, 5.0], [1.0, 2.0, 7.0]];
        let req = |f: &str| ExportRequest { points: pts.clone(), format: f.into(), name: "t".into(), projected: Some(Projected { epsg: 2193, origin: [1000.0, 2000.0, 100.0] }), contour_interval: 1.0, cell: None };
        let terrain_export = |r: &ExportRequest| crate::export::terrain_export(r).map(|o| String::from_utf8(o.bytes).unwrap());
        let x = terrain_export(&req("landxml")).unwrap();
        assert!(x.contains(">1998.000 1001.000 107.000</P>"), "{x}");
        assert!(x.contains("<Contour elev=\"106.000\">"));
        assert!(terrain_export(&req("citygml")).unwrap().contains("1001.000 1998.000 107.000"));
        assert!(terrain_export(&req("ifc")).unwrap().contains("(1.0000,-2.0000,7.0000)"));
        assert!(terrain_export(&req("dwg")).is_err());
    }

    #[test]
    fn traverse_of_a_rectangle() {
        let leg = |id: &str, distance| TraverseLeg { id: id.into(), angle: 90.0, distance, zenith: None };
        let mut req = TraverseRequest { easting: 1752639.0, northing: 5860319.0, height: None, azimuth: 90.0, stations: vec![leg("A", 100.0), leg("B", 50.0), leg("C", 100.0), leg("D", 50.0)], transit: false, method: None, angular_tolerance: None, min_precision: None };
        let r = traverse_report(&req).unwrap();
        assert!(r.passes && (r.area - 5000.0).abs() < 1e-4 && r.angular_misclosure < 1e-6, "{}", r.area);
        assert!((r.points[2].easting - 1752739.0).abs() < 1e-6 && (r.points[2].northing - 5860369.0).abs() < 1e-6);
        req.stations[0].distance = 100.3;
        let r = traverse_report(&req).unwrap();
        assert!((r.linear_misclosure - 0.3).abs() < 1e-6 && !r.passes);
        // every method adjusts the loop; the corrections stay below the 0.30 m misclosure, and Crandall like the compass
        // rule leaves the first corner on its east-west line
        let corner = |m: &str| {
            let mut q = req.clone();
            q.method = Some(m.into());
            let r = traverse_report(&q).unwrap();
            assert!((r.points[0].easting - 1752639.0).abs() < 1e-9 && r.points.len() == 4, "{m}");
            (r.points[1].easting - 1752739.0, r.points[1].northing - 5860319.0)
        };
        for m in ["compass", "transit", "crandall", "least_squares"] {
            let (de, dn) = corner(m);
            assert!(de.hypot(dn) < 0.3, "{m}: {de} {dn}");
        }
        assert!(corner("crandall").1.abs() < 1e-9 && corner("compass").1.abs() < 1e-9);
        let mut bad = req.clone();
        bad.method = Some("magic".into());
        assert!(traverse_report(&bad).is_err());
        req.stations.truncate(2);
        assert!(traverse_report(&req).is_err());
    }
}
