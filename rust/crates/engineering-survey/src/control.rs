//! Survey control points and network adjustment

use crate::primitives::*;
use engineering_geometry::primitives::*;
use engineering_spatial::primitives::ProjectedCoord;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Control point with full metadata
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlPoint {
    pub id: FeatureId,
    pub name: String,
    pub coordinate: ProjectedCoord,
    pub order: ControlOrder,
    pub class: ControlClass,
    pub datum: String,
    pub epoch: f64,
    pub metadata: ControlPointMetadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlOrder {
    /// Highest precision - national control
    OrderAA,
    /// High precision - primary control
    OrderA,
    /// Medium precision - secondary control
    OrderB,
    /// Lower precision - tertiary control
    OrderC,
}

impl ControlOrder {
    pub fn position_tolerance(&self) -> f64 {
        match self {
            ControlOrder::OrderAA => 0.003, // 3mm
            ControlOrder::OrderA => 0.01,   // 1cm
            ControlOrder::OrderB => 0.03,   // 3cm
            ControlOrder::OrderC => 0.1,    // 10cm
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlClass {
    Horizontal,
    Vertical,
    HorizontalVertical,
    ThreeD,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlPointMetadata {
    pub established_by: String,
    pub established_date: chrono::DateTime<chrono::Utc>,
    pub monument_type: String,
    pub stability: MonumentStability,
    pub access_notes: String,
    pub photos: Vec<String>,
    pub custom: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonumentStability {
    Stable,
    Fair,
    Poor,
    Destroyed,
}

/// GNSS observation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GnssObservation {
    pub id: FeatureId,
    pub point_id: FeatureId,
    pub session_id: FeatureId,
    pub start_time: chrono::DateTime<chrono::Utc>,
    pub end_time: chrono::DateTime<chrono::Utc>,
    pub satellite_count: u32,
    pub pdop: f64,
    pub hdop: f64,
    pub vdop: f64,
    pub rms: f64,
    pub fixed_solution: bool,
    pub baseline_vector: Option<BaselineVector>,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselineVector {
    pub from_point: FeatureId,
    pub to_point: FeatureId,
    pub dx: f64,
    pub dy: f64,
    pub dz: f64,
    pub std_dx: f64,
    pub std_dy: f64,
    pub std_dz: f64,
    pub correlation: [[f64; 3]; 3],
}

/// Control network for least squares adjustment
pub struct ControlNetwork {
    points: Vec<ControlPoint>,
    observations: Vec<GnssObservation>,
    fixed_points: Vec<FeatureId>,
}

impl ControlNetwork {
    pub fn new() -> Self {
        Self {
            points: Vec::new(),
            observations: Vec::new(),
            fixed_points: Vec::new(),
        }
    }

    pub fn add_point(&mut self, point: ControlPoint) {
        self.points.push(point);
    }

    pub fn add_observation(&mut self, obs: GnssObservation) {
        self.observations.push(obs);
    }

    pub fn fix_point(&mut self, id: FeatureId) {
        self.fixed_points.push(id);
    }

    /// Least squares adjustment of GNSS baselines, with the fixed points held.
    ///
    /// Each axis is weighted by the baseline's own standard deviation; correlations between axes
    /// are not used. One residual (adjusted minus observed) is returned per baseline.
    pub fn adjust(&self) -> Result<AdjustmentResult, ControlError> {
        if self.fixed_points.is_empty() {
            return Err(ControlError::NoFixedPoints);
        }
        let index = |id: FeatureId| self.points.iter().position(|p| p.id == id).ok_or(ControlError::ControlPointNotFound(id));
        let mut coords = Vec::with_capacity(self.points.len());
        for p in &self.points {
            let z = p.coordinate.elevation;
            if z.is_none() && self.fixed_points.contains(&p.id) {
                return Err(ControlError::AdjustmentFailed(format!("fixed point {} has no elevation", p.name)));
            }
            coords.push([p.coordinate.easting, p.coordinate.northing, z.unwrap_or(0.0)]);
        }
        for id in &self.fixed_points {
            index(*id)?;
        }
        let free: Vec<usize> = (0..self.points.len()).filter(|&i| !self.fixed_points.contains(&self.points[i].id)).collect();
        let unknown = |i: usize| free.iter().position(|&f| f == i);

        let mut baselines = Vec::new();
        for b in self.observations.iter().filter_map(|o| o.baseline_vector.as_ref()) {
            let std = [b.std_dx, b.std_dy, b.std_dz];
            if std.iter().any(|s| !(*s > 0.0)) {
                return Err(ControlError::AdjustmentFailed("baseline standard deviations must be positive".to_string()));
            }
            baselines.push((index(b.from_point)?, index(b.to_point)?, [b.dx, b.dy, b.dz], std));
        }

        for axis in 0..3 {
            let n = free.len();
            let mut m = vec![vec![0.0; n + 1]; n]; // normal equations, right-hand side last
            for (from, to, d, std) in &baselines {
                let w = 1.0 / (std[axis] * std[axis]);
                let l = d[axis] - (coords[*to][axis] - coords[*from][axis]);
                let ends = [(unknown(*from), -1.0), (unknown(*to), 1.0)];
                for (r, sr) in ends {
                    let Some(r) = r else { continue };
                    for (c, sc) in ends {
                        if let Some(c) = c {
                            m[r][c] += w * sr * sc;
                        }
                    }
                    m[r][n] += w * sr * l;
                }
            }
            for (k, x) in solve(m)?.into_iter().enumerate() {
                coords[free[k]][axis] += x;
            }
        }

        let mut adjusted_points = self.points.clone();
        for (p, c) in adjusted_points.iter_mut().zip(&coords) {
            if !self.fixed_points.contains(&p.id) {
                p.coordinate.easting = c[0];
                p.coordinate.northing = c[1];
                p.coordinate.elevation = Some(c[2]);
            }
        }
        let mut vpv = 0.0;
        let mut residuals = Vec::new();
        for (from, to, d, std) in &baselines {
            let v: [f64; 3] = std::array::from_fn(|k| coords[*to][k] - coords[*from][k] - d[k]);
            vpv += (0..3).map(|k| (v[k] / std[k]).powi(2)).sum::<f64>();
            residuals.push(Residual { point_id: self.points[*to].id, delta_e: v[0], delta_n: v[1], delta_z: v[2] });
        }
        let dof = 3 * (baselines.len() - free.len());
        Ok(AdjustmentResult {
            adjusted_points,
            residuals,
            sigma_0: if dof > 0 { (vpv / dof as f64).sqrt() } else { 0.0 },
            degrees_of_freedom: dof,
            passed_chi_square: (dof > 0).then(|| {
                // two-sided 95 % test, quantiles by Wilson-Hilferty
                let k = dof as f64;
                let q = |z: f64| k * (1.0 - 2.0 / (9.0 * k) + z * (2.0 / (9.0 * k)).sqrt()).max(0.0).powi(3);
                vpv >= q(-1.96) && vpv <= q(1.96)
            }),
        })
    }
}

/// Solve a symmetric positive definite system given as rows with the right-hand side last.
fn solve(mut m: Vec<Vec<f64>>) -> Result<Vec<f64>, ControlError> {
    let n = m.len();
    let scale = m.iter().enumerate().map(|(i, r)| r[i]).fold(0.0, f64::max);
    for i in 0..n {
        // a point without a path of baselines to a fixed point leaves a zero pivot
        if !(m[i][i] > 1e-12 * scale) {
            return Err(ControlError::InsufficientObservations);
        }
        for r in i + 1..n {
            let f = m[r][i] / m[i][i];
            for c in i..=n {
                m[r][c] -= f * m[i][c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let known: f64 = (i + 1..n).map(|c| m[i][c] * x[c]).sum();
        x[i] = (m[i][n] - known) / m[i][i];
    }
    Ok(x)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdjustmentResult {
    pub adjusted_points: Vec<ControlPoint>,
    pub residuals: Vec<Residual>,
    pub sigma_0: f64,
    pub degrees_of_freedom: usize,
    /// `None` without redundant observations: there is nothing to test.
    pub passed_chi_square: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Residual {
    pub point_id: FeatureId,
    pub delta_e: f64,
    pub delta_n: f64,
    pub delta_z: f64,
}

/// Traverse closure with control
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraverseWithControl {
    pub traverse_points: Vec<ControlPoint>,
    pub control_points: Vec<ControlPoint>,
    pub observations: Vec<SurveyObservation>,
    pub closure: TraverseClosure,
}

impl TraverseWithControl {
    pub fn check_closure(&self) -> Result<(), ControlError> {
        // Check if traverse closes on known control
        let end = self.traverse_points.last().ok_or(ControlError::InsufficientObservations)?;

        let control_end = self.control_points.iter()
            .find(|p| p.id == end.id)
            .ok_or(ControlError::ControlPointNotFound(end.id))?;

        let misclose = ((end.coordinate.easting - control_end.coordinate.easting).powi(2)
            + (end.coordinate.northing - control_end.coordinate.northing).powi(2)).sqrt();

        if misclose > control_end.order.position_tolerance() {
            return Err(ControlError::ClosureExceeded(misclose));
        }

        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum ControlError {
    #[error("No fixed points for adjustment")]
    NoFixedPoints,
    #[error("Control point not found: {0:?}")]
    ControlPointNotFound(FeatureId),
    #[error("Traverse closure exceeded: {0:.6}m")]
    ClosureExceeded(f64),
    #[error("Adjustment failed: {0}")]
    AdjustmentFailed(String),
    #[error("Insufficient observations")]
    InsufficientObservations,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(name: &str, e: f64, n: f64, z: f64) -> ControlPoint {
        ControlPoint {
            id: FeatureId::new(),
            name: name.to_string(),
            coordinate: ProjectedCoord::new(e, n, Some(z)),
            order: ControlOrder::OrderA,
            class: ControlClass::ThreeD,
            datum: "NZGD2000".to_string(),
            epoch: 2020.0,
            metadata: ControlPointMetadata {
                established_by: String::new(),
                established_date: chrono::Utc::now(),
                monument_type: String::new(),
                stability: MonumentStability::Stable,
                access_notes: String::new(),
                photos: vec![],
                custom: serde_json::Value::Null,
            },
        }
    }

    fn baseline(from: &ControlPoint, to: &ControlPoint, d: [f64; 3], std: f64) -> GnssObservation {
        let now = chrono::Utc::now();
        GnssObservation {
            id: FeatureId::new(), point_id: to.id, session_id: FeatureId::new(), start_time: now, end_time: now,
            satellite_count: 12, pdop: 1.0, hdop: 1.0, vdop: 1.0, rms: 0.0, fixed_solution: true,
            baseline_vector: Some(BaselineVector { from_point: from.id, to_point: to.id, dx: d[0], dy: d[1], dz: d[2], std_dx: std, std_dy: std, std_dz: std, correlation: [[0.0; 3]; 3] }),
            metadata: serde_json::Value::Null,
        }
    }

    #[test]
    fn a_triangle_spreads_its_misclosure_evenly() {
        // A fixed; A->B, B->C, C->A close 9 mm too long in easting: 3 mm each
        let (a, b, c) = (point("A", 0.0, 0.0, 10.0), point("B", 99.0, 1.0, 0.0), point("C", 60.0, 70.0, 0.0));
        let mut net = ControlNetwork::new();
        net.add_observation(baseline(&a, &b, [100.003, 0.0, 1.0], 0.003));
        net.add_observation(baseline(&b, &c, [-49.997, 80.0, 1.0], 0.003));
        net.add_observation(baseline(&c, &a, [-49.997, -80.0, -2.0], 0.003));
        net.fix_point(a.id);
        for p in [a, b, c] {
            net.add_point(p);
        }
        let r = net.adjust().unwrap();
        let at = |i: usize| (r.adjusted_points[i].coordinate.easting, r.adjusted_points[i].coordinate.northing, r.adjusted_points[i].coordinate.elevation.unwrap());
        for (got, want) in [(at(0), (0.0, 0.0, 10.0)), (at(1), (100.0, 0.0, 11.0)), (at(2), (50.0, 80.0, 12.0))] {
            assert!((got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9 && (got.2 - want.2).abs() < 1e-9, "{got:?} {want:?}");
        }
        assert!(r.residuals.iter().all(|v| (v.delta_e + 0.003).abs() < 1e-9 && v.delta_n.abs() < 1e-9));
        // vPv = 3 over 3 degrees of freedom
        assert_eq!((r.degrees_of_freedom, r.passed_chi_square), (3, Some(true)));
        assert!((r.sigma_0 - 1.0).abs() < 1e-6);
    }

    #[test]
    fn unconnected_points_are_refused() {
        let (a, b) = (point("A", 0.0, 0.0, 0.0), point("B", 1.0, 0.0, 0.0));
        let mut net = ControlNetwork::new();
        net.fix_point(a.id);
        net.add_point(a);
        net.add_point(b);
        assert!(matches!(net.adjust(), Err(ControlError::InsufficientObservations)));
    }
}
