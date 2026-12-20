//! Traverse computation and adjustment

use crate::primitives::*;
use engineering_geometry::primitives::*;
use engineering_spatial::primitives::ProjectedCoord;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Traverse computation engine
pub struct TraverseComputer {
    stations: Vec<TraverseStation>,
    known_points: Vec<SurveyPoint>,
    method: TraverseAdjustmentMethod,
    angular_tolerance: f64,   // seconds
    linear_tolerance: f64,    // ratio (1:N)
}

impl TraverseComputer {
    pub fn new(
        stations: Vec<TraverseStation>,
        known_points: Vec<SurveyPoint>,
        method: TraverseAdjustmentMethod,
    ) -> Self {
        Self {
            stations,
            known_points,
            method,
            angular_tolerance: 30.0,
            linear_tolerance: 10000.0,
        }
    }

    pub fn with_tolerances(mut self, angular_sec: f64, linear_ratio: f64) -> Self {
        self.angular_tolerance = angular_sec;
        self.linear_tolerance = linear_ratio;
        self
    }

    /// Compute traverse closure and adjusted coordinates.
    ///
    /// Each station's horizontal angle is turned clockwise from its backsight to its foresight;
    /// each vertical angle is a zenith angle. The last foresight must be a known point: the start
    /// (closed loop; the first backsight then lies on the line to the last station) or another
    /// control point (connecting traverse). A loop's angular misclosure is shared equally between
    /// the stations, holding the first leg's azimuth, before the coordinates are computed.
    pub fn compute(&self) -> Result<TraverseResult, TraverseError> {
        let misclosure = self.angular_misclosure()?;
        let raw = self.compute_raw_coordinates(misclosure.unwrap_or(0.0))?;
        let last = raw.last().unwrap();
        let target = self.find_point(last.id).map_err(|_| TraverseError::NotClosed)?.coordinate.clone();
        let (dn, de) = (last.coordinate.northing - target.northing, last.coordinate.easting - target.easting);
        let dh = last.coordinate.elevation.zip(target.elevation).map(|(a, b)| a - b);
        let linear_closure = dn.hypot(de);
        let total_length = self.compute_total_length(&raw)?;

        let (adjusted, adjustments) = self.adjust(&raw, [dn, de, dh.unwrap_or(0.0)], total_length, &target)?;
        // below a micrometre the misclosure is rounding, not measurement
        let precision_ratio = if linear_closure > 1e-6 { total_length / linear_closure } else { f64::INFINITY };
        let angular_closure = misclosure.unwrap_or(0.0).abs() * 3600.0;
        Ok(TraverseResult {
            angular_closure,
            linear_closure,
            precision_ratio,
            meets_tolerance: angular_closure <= self.angular_tolerance && precision_ratio >= self.linear_tolerance,
            raw_coordinates: raw,
            adjusted_coordinates: adjusted,
            adjustments,
        })
    }

    /// Observed minus theoretical angle sum in degrees, for a closed loop.
    fn angular_misclosure(&self) -> Result<Option<f64>, TraverseError> {
        if self.stations.is_empty() {
            return Err(TraverseError::NoStations);
        }
        if self.stations.len() < 2 {
            return Err(TraverseError::InsufficientStations);
        }
        let start = self.known_points.first().ok_or(TraverseError::NoKnownPoint)?;
        if self.stations.last().unwrap().foresight_id != Some(start.id) {
            return Ok(None);
        }
        let n = self.stations.len() as f64;
        let mut sum = 0.0;
        for s in &self.stations {
            sum += s.horizontal_angle.ok_or(TraverseError::MissingHorizontalAngle)?;
        }
        // interior angles when the loop runs counter-clockwise, exterior when clockwise
        let (inner, outer) = (sum - (n - 2.0) * 180.0, sum - (n + 2.0) * 180.0);
        Ok(Some(if inner.abs() <= outer.abs() { inner } else { outer }))
    }

    fn compute_raw_coordinates(&self, misclosure_deg: f64) -> Result<Vec<SurveyPoint>, TraverseError> {
        let start = self.known_points.first().ok_or(TraverseError::NoKnownPoint)?;
        let correction = -misclosure_deg / self.stations.len() as f64;
        let mut coordinates = vec![start.clone()];
        let backsight = self.find_point(self.stations[0].backsight_id.ok_or(TraverseError::MissingBacksight)?)?;
        let mut back_bearing = Self::compute_bearing(&start.coordinate, &backsight.coordinate)?;

        for (i, station) in self.stations.iter().enumerate() {
            let angle = station.horizontal_angle.ok_or(TraverseError::MissingHorizontalAngle)?;
            let angle = if i == 0 { angle } else { angle + correction };
            let bearing = back_bearing + angle.to_radians();
            let fs_id = station.foresight_id.ok_or(TraverseError::MissingForesight)?;
            let dist = station.slope_distance.ok_or(TraverseError::MissingDistance)?;
            let zenith = station.vertical_angle.unwrap_or(90.0).to_radians();
            let horizontal = dist * zenith.sin();

            let prev = &coordinates.last().unwrap().coordinate;
            let elevation = prev.elevation.map(|h| h + station.height_instrument + dist * zenith.cos() - station.height_target);
            let coordinate = ProjectedCoord::new(prev.easting + horizontal * bearing.sin(), prev.northing + horizontal * bearing.cos(), elevation);
            coordinates.push(SurveyPoint {
                id: fs_id,
                coordinate,
                description: format!("Station {}", fs_id.0),
                quality: SurveyQualityClass::Class2,
                source: PointSource::Traverse,
                metadata: SurveyPointMetadata::default(),
            });
            back_bearing = bearing + std::f64::consts::PI;
        }
        Ok(coordinates)
    }

    /// Spread the misclosure `[northing, easting, elevation]` over the points.
    fn adjust(&self, raw: &[SurveyPoint], misclosure: [f64; 3], total_length: f64, target: &ProjectedCoord) -> Result<(Vec<SurveyPoint>, Vec<CoordinateAdjustment>), TraverseError> {
        // Crandall and least squares give the plan positions directly; the heights still go by length
        let plan = match self.method {
            TraverseAdjustmentMethod::CrandallMethod => Some(self.crandall(raw, [misclosure[0], misclosure[1]])?),
            TraverseAdjustmentMethod::LeastSquares => Some(self.least_squares(raw, target)?),
            _ => None,
        };
        let sum = |f: fn(&ProjectedCoord) -> f64| raw.windows(2).map(|w| (f(&w[1].coordinate) - f(&w[0].coordinate)).abs()).sum::<f64>();
        let (total_lat, total_dep) = (sum(|c| c.northing), sum(|c| c.easting));
        let share = |part: f64, total: f64| if total > 1e-12 { part / total } else { 0.0 };
        let (mut length, mut lat, mut dep) = (0.0, 0.0, 0.0);
        let (mut adjusted, mut adjustments) = (raw.to_vec(), Vec::new());
        for i in 1..raw.len() {
            let (a, b) = (&raw[i - 1], &raw[i]);
            length += Self::leg_length(a, b)?;
            lat += (b.coordinate.northing - a.coordinate.northing).abs();
            dep += (b.coordinate.easting - a.coordinate.easting).abs();
            let by_length = share(length, total_length);
            let (by_n, by_e) = match self.method {
                TraverseAdjustmentMethod::CompassRule => (by_length, by_length),
                TraverseAdjustmentMethod::TransitRule => (share(lat, total_lat), share(dep, total_dep)),
                TraverseAdjustmentMethod::CrandallMethod | TraverseAdjustmentMethod::LeastSquares => (0.0, 0.0),
            };
            let c = &mut adjusted[i].coordinate;
            let (dn, de) = match &plan {
                Some(p) => (p[i].0 - c.northing, p[i].1 - c.easting),
                None => (-misclosure[0] * by_n, -misclosure[1] * by_e),
            };
            c.northing += dn;
            c.easting += de;
            let dh = c.elevation.map(|_| -misclosure[2] * by_length);
            c.elevation = c.elevation.zip(dh).map(|(h, d)| h + d);
            adjustments.push(CoordinateAdjustment { point_id: raw[i].id, delta_northing: dn, delta_easting: de, delta_elevation: dh });
        }
        Ok((adjusted, adjustments))
    }

    /// Crandall's method: the balanced angles are held and only the lengths change, each in proportion to the leg's
    /// length (weights 1/L). The correction of leg i is k_i u_i with k_i = L_i u_i·λ, where
    /// (Σ L_i u_i u_iᵀ) λ = −misclosure. Returns (northing, easting) of every point.
    fn crandall(&self, raw: &[SurveyPoint], w: [f64; 2]) -> Result<Vec<(f64, f64)>, TraverseError> {
        let legs: Vec<(f64, [f64; 2])> = raw
            .windows(2)
            .map(|p| {
                let d = [p[1].coordinate.northing - p[0].coordinate.northing, p[1].coordinate.easting - p[0].coordinate.easting];
                let l = d[0].hypot(d[1]);
                (l, if l > 0.0 { [d[0] / l, d[1] / l] } else { [0.0, 0.0] })
            })
            .collect();
        let mut m = [[0.0; 2]; 2];
        for (l, u) in &legs {
            for a in 0..2 {
                for b in 0..2 {
                    m[a][b] += l * u[a] * u[b];
                }
            }
        }
        let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
        if det.abs() < 1e-12 {
            return Err(TraverseError::AdjustmentFailed("Crandall's method needs legs in more than one direction".into()));
        }
        let lambda = [(-w[0] * m[1][1] + w[1] * m[0][1]) / det, (w[0] * m[1][0] - w[1] * m[0][0]) / det];
        let mut out = vec![(raw[0].coordinate.northing, raw[0].coordinate.easting)];
        for ((l, u), p) in legs.iter().zip(raw.windows(2)) {
            let k = l * (u[0] * lambda[0] + u[1] * lambda[1]);
            let (n0, e0) = *out.last().unwrap();
            let d = [p[1].coordinate.northing - p[0].coordinate.northing, p[1].coordinate.easting - p[0].coordinate.easting];
            out.push((n0 + d[0] + k * u[0], e0 + d[1] + k * u[1]));
        }
        Ok(out)
    }

    /// Least squares: the new stations' plan positions that best fit every measured angle and distance
    /// (Gauss-Newton, weights 1/σ²: 5" for an angle, 3 mm + 3 ppm for a distance), with the start, its backsight
    /// and the closing point held. Returns (northing, easting) of every point.
    fn least_squares(&self, raw: &[SurveyPoint], target: &ProjectedCoord) -> Result<Vec<(f64, f64)>, TraverseError> {
        let n = self.stations.len();
        let mut p: Vec<(f64, f64)> = raw.iter().map(|q| (q.coordinate.northing, q.coordinate.easting)).collect();
        p[n] = (target.northing, target.easting);
        let back = self.find_point(self.stations[0].backsight_id.ok_or(TraverseError::MissingBacksight)?)?.coordinate.clone();
        let back = (back.northing, back.easting);
        let m = 2 * (n - 1); // unknowns: easting, northing of stations 1..n-1
        if m == 0 {
            return Ok(p);
        }
        let angle_sd = (5.0 / 3600f64).to_radians();
        let col = |i: usize| if i >= 1 && i < n { Some(2 * (i - 1)) } else { None };
        // (∂/∂E, ∂/∂N) of the azimuth and the length from a to b, with respect to b's coordinates
        let az = |a: (f64, f64), b: (f64, f64)| {
            let (dn, de) = (b.0 - a.0, b.1 - a.1);
            let d2 = dn * dn + de * de;
            (de.atan2(dn), [dn / d2, -de / d2], d2.sqrt(), [de / d2.sqrt(), dn / d2.sqrt()])
        };
        for _ in 0..20 {
            let mut nm = vec![vec![0.0; m]; m];
            let mut rhs = vec![0.0; m];
            let mut add = |row: &[(Option<usize>, [f64; 2])], misfit: f64, w: f64| {
                for (ci, gi) in row {
                    let Some(ci) = ci else { continue };
                    for k in 0..2 {
                        rhs[ci + k] += w * gi[k] * misfit;
                        for (cj, gj) in row {
                            let Some(cj) = cj else { continue };
                            for l in 0..2 {
                                nm[ci + k][cj + l] += w * gi[k] * gj[l];
                            }
                        }
                    }
                }
            };
            for (i, s) in self.stations.iter().enumerate() {
                let horizontal = s.slope_distance.ok_or(TraverseError::MissingDistance)? * s.vertical_angle.unwrap_or(90.0).to_radians().sin();
                let (afwd, gf, len, gl) = az(p[i], p[i + 1]);
                let sd = 0.003 + 3e-6 * horizontal;
                add(&[(col(i + 1), gl), (col(i), [-gl[0], -gl[1]])], horizontal - len, 1.0 / (sd * sd));
                let b = if i == 0 { back } else { p[i - 1] };
                let (aback, gb, _, _) = az(p[i], b);
                let observed = s.horizontal_angle.ok_or(TraverseError::MissingHorizontalAngle)?.to_radians();
                let computed = afwd - aback;
                let misfit = (observed - computed + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                let back_col = if i == 0 { None } else { col(i - 1) };
                add(
                    &[(col(i + 1), gf), (back_col, [-gb[0], -gb[1]]), (col(i), [-gf[0] + gb[0], -gf[1] + gb[1]])],
                    misfit,
                    1.0 / (angle_sd * angle_sd),
                );
            }
            let dx = solve(nm, rhs).ok_or_else(|| TraverseError::AdjustmentFailed("the least squares normal equations are singular".into()))?;
            for i in 1..n {
                let c = 2 * (i - 1);
                p[i].1 += dx[c];
                p[i].0 += dx[c + 1];
            }
            if dx.iter().all(|v| v.abs() < 1e-10) {
                break;
            }
        }
        Ok(p)
    }

    fn compute_total_length(&self, coords: &[SurveyPoint]) -> Result<f64, TraverseError> {
        let mut total = 0.0;
        for i in 1..coords.len() {
            total += Self::leg_length(&coords[i - 1], &coords[i])?;
        }
        Ok(total)
    }

    fn leg_length(a: &SurveyPoint, b: &SurveyPoint) -> Result<f64, TraverseError> {
        let dn = a.coordinate.northing - b.coordinate.northing;
        let de = a.coordinate.easting - b.coordinate.easting;
        Ok((dn * dn + de * de).sqrt())
    }

    fn compute_bearing(from: &ProjectedCoord, to: &ProjectedCoord) -> Result<f64, TraverseError> {
        let dn = to.northing - from.northing;
        let de = to.easting - from.easting;
        Ok(de.atan2(dn))
    }

    fn find_point(&self, id: FeatureId) -> Result<&SurveyPoint, TraverseError> {
        self.known_points.iter()
            .find(|p| p.id == id)
            .ok_or(TraverseError::PointNotFound(id))
    }
}

/// Gaussian elimination with partial pivoting; None if singular.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let r = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[r][c].abs() < 1e-300 {
            return None;
        }
        a.swap(r, c);
        b.swap(r, c);
        for i in c + 1..n {
            let f = a[i][c] / a[c][c];
            for j in c..n {
                a[i][j] -= f * a[c][j];
            }
            b[i] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for c in (0..n).rev() {
        x[c] = (b[c] - (c + 1..n).map(|j| a[c][j] * x[j]).sum::<f64>()) / a[c][c];
    }
    Some(x)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraverseResult {
    pub angular_closure: f64,
    pub linear_closure: f64,
    pub precision_ratio: f64,
    pub meets_tolerance: bool,
    pub raw_coordinates: Vec<SurveyPoint>,
    pub adjusted_coordinates: Vec<SurveyPoint>,
    pub adjustments: Vec<CoordinateAdjustment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoordinateAdjustment {
    pub point_id: FeatureId,
    pub delta_northing: f64,
    pub delta_easting: f64,
    pub delta_elevation: Option<f64>,
}

#[derive(Debug, Error)]
pub enum TraverseError {
    #[error("No stations provided")]
    NoStations,
    #[error("No known control point")]
    NoKnownPoint,
    #[error("Insufficient stations (need at least 2)")]
    InsufficientStations,
    #[error("Missing backsight for station")]
    MissingBacksight,
    #[error("Missing foresight for station")]
    MissingForesight,
    #[error("Missing distance")]
    MissingDistance,
    #[error("The traverse does not end on a known point, so it has no closure")]
    NotClosed,
    #[error("Missing horizontal angle")]
    MissingHorizontalAngle,
    #[error("Point not found: {0:?}")]
    PointNotFound(FeatureId),
    #[error("Coordinate computation failed: {0}")]
    ComputationFailed(String),
    #[error("Adjustment failed: {0}")]
    AdjustmentFailed(String),
}
