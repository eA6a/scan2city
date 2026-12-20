//! Local engineering coordinate systems and site calibration

use crate::primitives::{Point3D, FeatureId};
use crate::crs::CrsRef;
use thiserror::Error;

// Re-export from crs
pub use crate::crs::{LocalEngineeringCrs, LocalOrigin};

/// Local engineering CRS error
#[derive(Debug, Error)]
pub enum LocalError {
    #[error("Insufficient control points: need at least {0}, got {1}")]
    InsufficientControlPoints(usize, usize),
    #[error("Calibration failed: {0}")]
    CalibrationFailed(String),
    #[error("Invalid transformation: {0}")]
    InvalidTransformation(String),
    #[error("CRS mismatch: {0}")]
    CrsMismatch(String),
}

/// Local engineering coordinate manager
/// Manages the three-tier coordinate system:
/// 1. Authoritative (CRS-referenced)
/// 2. Project Engineering (local engineering CRS)
/// 3. Rendering (Three.js scene units)
pub struct CoordinateManager {
    authoritative_crs: CrsRef,
    project_crs: Option<LocalEngineeringCrs>,
    rendering_origin: Option<Point3D>, // Project engineering coords of Three.js origin
}

impl CoordinateManager {
    /// Create new coordinate manager with authoritative CRS
    pub fn new(authoritative_crs: CrsRef) -> Self {
        Self {
            authoritative_crs,
            project_crs: None,
            rendering_origin: None,
        }
    }

    /// Set project engineering CRS (from site calibration)
    pub fn set_project_crs(&mut self, crs: LocalEngineeringCrs) {
        self.project_crs = Some(crs);
    }

    /// Set rendering origin (Three.js scene origin in project coordinates)
    pub fn set_rendering_origin(&mut self, origin: Point3D) {
        self.rendering_origin = Some(origin);
    }

    /// Authoritative -> Project Engineering
    pub fn authoritative_to_project(&self, auth: Point3D) -> Result<Point3D, LocalError> {
        let project_crs = self.project_crs.as_ref().ok_or(LocalError::CalibrationFailed("No project CRS set".to_string()))?;
        
        // Transform from authoritative CRS to parent CRS of local system
        // Then apply local transformation (origin shift, rotation, scale)
        self.transform_authoritative_to_local(auth, project_crs)
    }

    /// Project Engineering -> Authoritative
    pub fn project_to_authoritative(&self, proj: Point3D) -> Result<Point3D, LocalError> {
        let project_crs = self.project_crs.as_ref().ok_or(LocalError::CalibrationFailed("No project CRS set".to_string()))?;
        
        self.transform_local_to_authoritative(proj, project_crs)
    }

    /// Project Engineering -> Rendering (Three.js)
    pub fn project_to_rendering(&self, proj: Point3D) -> Result<Point3D, LocalError> {
        let origin = self.rendering_origin.ok_or(LocalError::InvalidTransformation("No rendering origin set".to_string()))?;
        
        Ok(Point3D::new(
            proj.x - origin.x,
            proj.y - origin.y,
            proj.z - origin.z,
        ))
    }

    /// Rendering -> Project Engineering
    pub fn rendering_to_project(&self, render: Point3D) -> Result<Point3D, LocalError> {
        let origin = self.rendering_origin.ok_or(LocalError::InvalidTransformation("No rendering origin set".to_string()))?;
        
        Ok(Point3D::new(
            render.x + origin.x,
            render.y + origin.y,
            render.z + origin.z,
        ))
    }

    /// Authoritative -> Rendering (combined)
    pub fn authoritative_to_rendering(&self, auth: Point3D) -> Result<Point3D, LocalError> {
        let proj = self.authoritative_to_project(auth)?;
        self.project_to_rendering(proj)
    }

    /// Rendering -> Authoritative (combined)
    pub fn rendering_to_authoritative(&self, render: Point3D) -> Result<Point3D, LocalError> {
        let proj = self.rendering_to_project(render)?;
        self.project_to_authoritative(proj)
    }

    /// Check if coordinate manager is fully configured
    pub fn is_configured(&self) -> bool {
        self.project_crs.is_some() && self.rendering_origin.is_some()
    }

    /// Internal: Authoritative -> Local (project engineering)
    fn transform_authoritative_to_local(&self, auth: Point3D, local_crs: &crate::crs::LocalEngineeringCrs) -> Result<Point3D, LocalError> {
        let (o, l) = (&local_crs.origin.authoritative_coord, &local_crs.origin.local_coord);
        let (sin, cos) = local_crs.orientation.to_radians().sin_cos();
        let (dx, dy) = (auth.x - o.x, auth.y - o.y);
        // the plan is rotated and scaled; heights are only shifted
        Ok(Point3D::new(
            l.x + local_crs.scale * (dx * cos - dy * sin),
            l.y + local_crs.scale * (dx * sin + dy * cos),
            l.z + auth.z - o.z,
        ))
    }

    /// Internal: Local -> Authoritative
    fn transform_local_to_authoritative(&self, local: Point3D, local_crs: &crate::crs::LocalEngineeringCrs) -> Result<Point3D, LocalError> {
        let (o, l) = (&local_crs.origin.authoritative_coord, &local_crs.origin.local_coord);
        let (sin, cos) = local_crs.orientation.to_radians().sin_cos();
        let (dx, dy) = ((local.x - l.x) / local_crs.scale, (local.y - l.y) / local_crs.scale);
        Ok(Point3D::new(o.x + dx * cos + dy * sin, o.y - dx * sin + dy * cos, o.z + local.z - l.z))
    }
}

/// Site calibration from control points
pub struct SiteCalibration {
    pub project_name: String,
    pub authoritative_crs: CrsRef,
    pub control_points: Vec<ControlPointObservation>,
    pub local_origin: LocalOrigin,
    pub orientation: OrientationMethod,
    pub scale_method: ScaleMethod,
    /// Counter-clockwise rotation from the authoritative grid to the local one, degrees.
    pub rotation: f64,
    pub scale: f64,
    pub residuals: CalibrationResiduals,
    pub quality: CalibrationQuality,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ControlPointObservation {
    pub point_id: FeatureId,
    pub authoritative: crate::primitives::Point3D,
    pub local: crate::primitives::Point3D,
    pub weight: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OrientationMethod {
    /// True north at the centre of the site, from the grid's convergence (Transverse Mercator grids).
    TrueNorth,
    /// Local north is grid north: no rotation.
    GridNorth,
    /// The bearing of the line through the first two control points.
    ControlLine,
    /// The rotation that best fits all the control points.
    ExistingSite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScaleMethod {
    None,
    /// The inverse of the grid's scale factor at the first control point.
    SinglePoint,
    /// The scale that best fits all the control points.
    MultiPoint,
    /// The inverse of the grid's scale factor at the centre of the site.
    ProjectionScale,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CalibrationResiduals {
    pub horizontal_rms: f64,
    pub vertical_rms: f64,
    pub max_horizontal: f64,
    pub max_vertical: f64,
    pub per_point: Vec<PointResidual>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PointResidual {
    pub point_id: FeatureId,
    pub horizontal: f64,
    pub vertical: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CalibrationQuality {
    Excellent,  // < 5mm RMS
    Good,       // 5-10mm RMS
    Acceptable, // 10-20mm RMS
    Poor,       // > 20mm RMS
}

impl SiteCalibration {
    /// Weighted least squares fit of shift, and where asked rotation and scale, from projected
    /// coordinates to local ones. Heights get a shift only.
    pub fn compute(
        project_name: String,
        authoritative_crs: CrsRef,
        observations: Vec<ControlPointObservation>,
        orientation: OrientationMethod,
        scale_method: ScaleMethod,
    ) -> Result<Self, LocalError> {
        if observations.len() < 2 {
            return Err(LocalError::InsufficientControlPoints(2, observations.len()));
        }
        if authoritative_crs.is_geographic() {
            return Err(LocalError::CrsMismatch("control points must be in projected coordinates, not degrees".to_string()));
        }
        // the grid's own convergence and scale, where true north or the projection scale are asked for
        let factors = |p: Point3D| {
            crate::transform::grid_factors(&authoritative_crs, &crate::primitives::Coordinate::XY(p.x, p.y))
                .map_err(|e| LocalError::CalibrationFailed(format!("true north and projection scale need the grid's convergence and scale: {e}")))
        };
        let w: f64 = observations.iter().map(|o| o.weight).sum();
        if !(w > 0.0) || observations.iter().any(|o| o.weight < 0.0) {
            return Err(LocalError::CalibrationFailed("weights must be positive".to_string()));
        }
        let centroid = |get: fn(&ControlPointObservation) -> Point3D| {
            let mut c = [0.0; 3];
            for o in &observations {
                let q = get(o);
                for (c, v) in c.iter_mut().zip([q.x, q.y, q.z]) {
                    *c += o.weight * v / w;
                }
            }
            c
        };
        let (ca, cl) = (centroid(|o| o.authoritative), centroid(|o| o.local));
        // sums of squares, dot and cross products about the centroids
        let (mut sq, mut dot, mut cross) = (0.0, 0.0, 0.0);
        for o in &observations {
            let (ux, uy) = (o.authoritative.x - ca[0], o.authoritative.y - ca[1]);
            let (vx, vy) = (o.local.x - cl[0], o.local.y - cl[1]);
            sq += o.weight * (ux * ux + uy * uy);
            dot += o.weight * (ux * vx + uy * vy);
            cross += o.weight * (ux * vy - uy * vx);
        }
        if !(sq > 0.0) {
            return Err(LocalError::CalibrationFailed("control points coincide".to_string()));
        }
        let rotation = match orientation {
            OrientationMethod::ControlLine => {
                let (a, b) = (&observations[0], &observations[1]);
                let angle = |p: Point3D, q: Point3D| (q.y - p.y).atan2(q.x - p.x);
                angle(a.local, b.local) - angle(a.authoritative, b.authoritative)
            }
            OrientationMethod::ExistingSite => cross.atan2(dot),
            // true north at the centre of the site becomes local north
            OrientationMethod::TrueNorth => -factors(Point3D::new(ca[0], ca[1], ca[2]))?.convergence.to_radians(),
            OrientationMethod::GridNorth => 0.0,
        };
        let (sin, cos) = rotation.sin_cos();
        // grid lengths back to lengths on the ellipsoid
        let scale = match scale_method {
            ScaleMethod::MultiPoint => (dot * cos + cross * sin) / sq,
            ScaleMethod::SinglePoint => 1.0 / factors(observations[0].authoritative)?.scale,
            ScaleMethod::ProjectionScale => 1.0 / factors(Point3D::new(ca[0], ca[1], ca[2]))?.scale,
            ScaleMethod::None => 1.0,
        };
        if !(scale > 0.0) {
            return Err(LocalError::CalibrationFailed("the control points do not fit: scale is not positive".to_string()));
        }
        let fit = |p: Point3D| {
            let (dx, dy) = (p.x - ca[0], p.y - ca[1]);
            Point3D::new(cl[0] + scale * (dx * cos - dy * sin), cl[1] + scale * (dx * sin + dy * cos), cl[2] + p.z - ca[2])
        };

        let per_point: Vec<PointResidual> = observations
            .iter()
            .map(|o| {
                let f = fit(o.authoritative);
                PointResidual { point_id: o.point_id, horizontal: (f.x - o.local.x).hypot(f.y - o.local.y), vertical: (f.z - o.local.z).abs() }
            })
            .collect();
        let rms = |get: fn(&PointResidual) -> f64| (per_point.iter().map(|r| get(r).powi(2)).sum::<f64>() / per_point.len() as f64).sqrt();
        let max = |get: fn(&PointResidual) -> f64| per_point.iter().map(get).fold(0.0, f64::max);
        let residuals = CalibrationResiduals {
            horizontal_rms: rms(|r| r.horizontal),
            vertical_rms: rms(|r| r.vertical),
            max_horizontal: max(|r| r.horizontal),
            max_vertical: max(|r| r.vertical),
            per_point,
        };
        let quality = match residuals.horizontal_rms.max(residuals.vertical_rms) {
            r if r < 0.005 => CalibrationQuality::Excellent,
            r if r < 0.010 => CalibrationQuality::Good,
            r if r < 0.020 => CalibrationQuality::Acceptable,
            _ => CalibrationQuality::Poor,
        };
        let first = &observations[0];
        let local_origin = LocalOrigin {
            control_point_id: first.point_id.into(),
            authoritative_coord: first.authoritative,
            local_coord: fit(first.authoritative),
        };
        Ok(Self {
            project_name,
            authoritative_crs,
            local_origin,
            orientation,
            scale_method,
            rotation: rotation.to_degrees(),
            scale,
            residuals,
            quality,
            control_points: observations,
        })
    }

    /// Convert to LocalEngineeringCrs
    pub fn to_local_crs(&self) -> crate::crs::LocalEngineeringCrs {
        crate::crs::LocalEngineeringCrs {
            name: format!("{}_Local", self.project_name),
            description: format!("Site calibration for {}", self.project_name),
            origin: self.local_origin.clone(),
            orientation: self.rotation,
            scale: self.scale,
            parent_crs: Box::new(crate::transform::crs_from_ref(&self.authoritative_crs)),
            vertical_datum: self.authoritative_crs.vertical_datum.as_ref().map(|name| crate::crs::VerticalDatum {
                authority: "EPSG".to_string(),
                code: 0,
                name: name.clone(),
                datum_type: crate::crs::VerticalDatumType::Geoidal,
                realization: None,
                geoid_model: self.authoritative_crs.geoid_model.clone(),
            }),
            epoch: self.authoritative_crs.epoch,
        }
    }
}

/// Coordinate inspector for UI
pub struct CoordinateInspector {
    manager: CoordinateManager,
}

impl CoordinateInspector {
    pub fn new(manager: CoordinateManager) -> Self {
        Self { manager }
    }

    /// Get all three coordinate representations for a point
    pub fn inspect(&self, auth: crate::primitives::Point3D) -> Result<CoordinateTriplet, LocalError> {
        let proj = self.manager.authoritative_to_project(auth)?;
        let render = self.manager.project_to_rendering(proj)?;

        Ok(CoordinateTriplet {
            authoritative: auth,
            project: proj,
            rendering: render,
        })
    }
}

/// Three-tier coordinate representation
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CoordinateTriplet {
    pub authoritative: crate::primitives::Point3D,
    pub project: crate::primitives::Point3D,
    pub rendering: crate::primitives::Point3D,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Local = 1.0004 x rotation by 30 degrees about (1000, 2000) + (500, 800), 10 m lower.
    fn site(noise: f64) -> Vec<ControlPointObservation> {
        let (sin, cos) = 30f64.to_radians().sin_cos();
        [(1000.0, 2000.0), (1300.0, 2000.0), (1300.0, 2400.0), (1000.0, 2400.0)]
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| {
                let (dx, dy) = (x - 1000.0, y - 2000.0);
                let e = if i % 2 == 0 { noise } else { -noise };
                ControlPointObservation {
                    point_id: FeatureId::new(),
                    authoritative: Point3D::new(x, y, 50.0),
                    local: Point3D::new(500.0 + 1.0004 * (dx * cos - dy * sin) + e, 800.0 + 1.0004 * (dx * sin + dy * cos), 40.0 + e),
                    weight: 1.0,
                }
            })
            .collect()
    }

    fn utm() -> CrsRef {
        CrsRef::new("EPSG".to_string(), 32760)
    }

    #[test]
    fn calibration_recovers_rotation_scale_and_shift() {
        let c = SiteCalibration::compute("S".into(), utm(), site(0.0), OrientationMethod::ExistingSite, ScaleMethod::MultiPoint).unwrap();
        assert!((c.rotation - 30.0).abs() < 1e-9 && (c.scale - 1.0004).abs() < 1e-12, "{} {}", c.rotation, c.scale);
        assert!(c.residuals.max_horizontal < 1e-9 && c.quality == CalibrationQuality::Excellent);
        let line = SiteCalibration::compute("S".into(), utm(), site(0.0), OrientationMethod::ControlLine, ScaleMethod::None).unwrap();
        assert!((line.rotation - 30.0).abs() < 1e-9);
        // without the scale, each corner is 0.0004 x 250 m from where it should be
        assert!((line.residuals.horizontal_rms - 0.1).abs() < 1e-9 && line.quality == CalibrationQuality::Poor);

        let mut m = CoordinateManager::new(utm());
        m.set_project_crs(c.to_local_crs());
        for o in site(0.0) {
            let l = m.authoritative_to_project(o.authoritative).unwrap();
            assert!((l.x - o.local.x).abs() < 1e-9 && (l.y - o.local.y).abs() < 1e-9 && (l.z - o.local.z).abs() < 1e-9, "{l:?}");
            let back = m.project_to_authoritative(l).unwrap();
            assert!((back.x - o.authoritative.x).abs() < 1e-9 && (back.y - o.authoritative.y).abs() < 1e-9 && (back.z - 50.0).abs() < 1e-9);
        }
    }

    #[test]
    fn residuals_are_measured_not_assumed() {
        let c = SiteCalibration::compute("S".into(), utm(), site(0.006), OrientationMethod::ExistingSite, ScaleMethod::MultiPoint).unwrap();
        // alternating +-6 mm in height cannot be absorbed by a shift
        assert!((c.residuals.vertical_rms - 0.006).abs() < 1e-9 && (c.residuals.max_vertical - 0.006).abs() < 1e-9);
        assert_eq!(c.quality, CalibrationQuality::Good);
        assert!(SiteCalibration::compute("S".into(), CrsRef::new("EPSG".into(), 3857), site(0.0), OrientationMethod::TrueNorth, ScaleMethod::None).is_err());
        assert!(SiteCalibration::compute("S".into(), CrsRef::wgs84(), site(0.0), OrientationMethod::GridNorth, ScaleMethod::None).is_err());
    }

    #[test]
    fn true_north_and_projection_scale_come_from_the_grid() {
        let c = SiteCalibration::compute("S".into(), utm(), site(0.0), OrientationMethod::TrueNorth, ScaleMethod::ProjectionScale).unwrap();
        let obs = site(0.0);
        let n = obs.len() as f64;
        let (e, nn) = (obs.iter().map(|o| o.authoritative.x).sum::<f64>() / n, obs.iter().map(|o| o.authoritative.y).sum::<f64>() / n);
        let f = crate::grid::TmGrid::for_epsg(32760).unwrap().factors(e, nn);
        assert!((c.rotation + f.convergence).abs() < 1e-9 && (c.scale - 1.0 / f.scale).abs() < 1e-12, "{} {}", c.rotation, c.scale);
        let one = SiteCalibration::compute("S".into(), utm(), site(0.0), OrientationMethod::GridNorth, ScaleMethod::SinglePoint).unwrap();
        let a = obs[0].authoritative;
        assert!((one.scale - 1.0 / crate::grid::TmGrid::for_epsg(32760).unwrap().factors(a.x, a.y).scale).abs() < 1e-12);
    }
}
