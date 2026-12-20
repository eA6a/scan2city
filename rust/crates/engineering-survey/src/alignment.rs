//! Horizontal and vertical alignment design

use crate::primitives::*;
use crate::cogo::CogoEngine;
use engineering_geometry::primitives::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Horizontal alignment
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HorizontalAlignment {
    pub id: FeatureId,
    pub name: String,
    pub elements: Vec<HorizontalAlignmentElement>,
    pub start_station: f64,
    pub total_length: f64,
}

impl HorizontalAlignment {
    pub fn new(name: String, start_station: f64) -> Self {
        Self {
            id: FeatureId::new(),
            name,
            elements: Vec::new(),
            start_station,
            total_length: 0.0,
        }
    }

    pub fn add_tangent(&mut self, length: f64, start_direction: f64) -> Result<(), AlignmentError> {
        if let Some((_, end)) = self.end_pose()? {
            // the same bearing modulo a full turn
            if (end - start_direction).sin().abs() > 1e-9 || (end - start_direction).cos() < 0.0 {
                return Err(AlignmentError::DirectionMismatch);
            }
        }
        let start_point = if self.elements.is_empty() {
            CogoPoint {
                id: FeatureId::new(),
                northing: 0.0,
                easting: 0.0,
                elevation: None,
                description: "Start".to_string(),
            }
        } else {
            self.end_point()?
        };
        let element = HorizontalAlignmentElement {
            element_type: AlignmentElementType::Tangent,
            start_station: self.total_length + self.start_station,
            length,
            start_point,
            start_direction,
            radius: None,
            spiral_a: None,
            is_left: None,
        };
        self.elements.push(element);
        self.total_length += length;
        Ok(())
    }

    /// Point and bearing at `s` metres into element `i`. Bearings grow clockwise, so a left
    /// curve reduces them.
    fn pose_in(&self, i: usize, s: f64) -> Result<(CogoPoint, f64), AlignmentError> {
        let elem = &self.elements[i];
        let h0 = elem.start_direction;
        let sign = if elem.is_left.unwrap_or(false) { -1.0 } else { 1.0 };
        let radius = || elem.radius.filter(|r| *r > 0.0).ok_or_else(|| AlignmentError::InvalidCurve("radius must be positive".to_string()));
        Ok(match elem.element_type {
            AlignmentElementType::Tangent => (CogoEngine::forward(&elem.start_point, h0, s), h0),
            AlignmentElementType::CircularCurve => {
                let r = radius()?;
                let turn = sign * s / r;
                let chord = 2.0 * r * (turn.abs() / 2.0).sin();
                (CogoEngine::forward(&elem.start_point, h0 + turn / 2.0, chord), h0 + turn)
            }
            AlignmentElementType::SpiralCurve => {
                // clothoid: curvature changes linearly, 0 -> 1/R, or 1/R -> 0 when it leaves a curve
                let k = 1.0 / radius()?;
                let leaving = i > 0 && self.elements[i - 1].element_type == AlignmentElementType::CircularCurve;
                let (k0, k1) = if leaving { (k, 0.0) } else { (0.0, k) };
                let heading = |u: f64| h0 + sign * (k0 * u + (k1 - k0) * u * u / (2.0 * elem.length));
                // Simpson's rule along the curve
                let n = 64;
                let (mut north, mut east) = (0.0, 0.0);
                for j in 0..=n {
                    let w = if j == 0 || j == n { 1.0 } else if j % 2 == 1 { 4.0 } else { 2.0 };
                    let (sin, cos) = heading(s * j as f64 / n as f64).sin_cos();
                    north += w * cos;
                    east += w * sin;
                }
                let step = s / n as f64 / 3.0;
                let mut point = elem.start_point.clone();
                point.northing += north * step;
                point.easting += east * step;
                (point, heading(s))
            }
            AlignmentElementType::ParabolicCurve => return Err(AlignmentError::NotImplemented),
        })
    }

    fn end_pose(&self) -> Result<Option<(CogoPoint, f64)>, AlignmentError> {
        match self.elements.last() {
            Some(last) => self.pose_in(self.elements.len() - 1, last.length).map(Some),
            None => Ok(None),
        }
    }

    fn add_curved(&mut self, element_type: AlignmentElementType, length: f64, radius: f64, spiral_a: Option<f64>, is_left: bool) -> Result<(), AlignmentError> {
        if !(radius > 0.0 && length > 0.0) {
            return Err(AlignmentError::InvalidCurve(format!("radius {radius} and length {length} must be positive")));
        }
        let last = self.elements.last().ok_or(AlignmentError::NoPreviousElement)?;
        // between a spiral and a circular curve the radius and hand must agree
        if last.element_type != AlignmentElementType::Tangent
            && (last.is_left != Some(is_left) || last.radius.map_or(true, |r| (r - radius).abs() > 1e-6 * radius))
        {
            return Err(AlignmentError::InvalidCurve("radius and direction must match the adjoining curve".to_string()));
        }
        let (start_point, start_direction) = self.end_pose()?.ok_or(AlignmentError::NoPreviousElement)?;
        self.elements.push(HorizontalAlignmentElement {
            element_type,
            start_station: self.total_length + self.start_station,
            length,
            start_point,
            start_direction,
            radius: Some(radius),
            spiral_a,
            is_left: Some(is_left),
        });
        self.total_length += length;
        Ok(())
    }

    /// Circular curve after a tangent or an entry spiral.
    pub fn add_circular_curve(
        &mut self,
        radius: f64,
        delta: f64,
        is_left: bool,
    ) -> Result<(), AlignmentError> {
        let n = self.elements.len();
        let entry_spiral = n > 1 && self.elements[n - 1].element_type == AlignmentElementType::SpiralCurve && self.elements[n - 2].element_type == AlignmentElementType::Tangent;
        if n > 0 && self.elements[n - 1].element_type != AlignmentElementType::Tangent && !entry_spiral {
            return Err(AlignmentError::CurveMustFollowTangent);
        }
        self.add_curved(AlignmentElementType::CircularCurve, radius * delta.abs(), radius, None, is_left)
    }

    /// Clothoid: an entry spiral after a tangent, an exit spiral after a circular curve.
    pub fn add_spiral_curve(
        &mut self,
        length: f64,
        radius: f64,
        is_left: bool,
    ) -> Result<(), AlignmentError> {
        if self.elements.last().is_some_and(|e| e.element_type == AlignmentElementType::SpiralCurve) {
            return Err(AlignmentError::InvalidCurve("a spiral must follow a tangent or a circular curve".to_string()));
        }
        self.add_curved(AlignmentElementType::SpiralCurve, length, radius, Some((length * radius).sqrt()), is_left)
    }

    pub fn end_point(&self) -> Result<CogoPoint, AlignmentError> {
        Ok(self.end_pose()?.ok_or(AlignmentError::NoElements)?.0)
    }

    /// Station and offset (right positive) of the nearest point on the alignment.
    pub fn station_offset(&self, point: &CogoPoint) -> Result<StationOffset, AlignmentError> {
        // distance along the bearing and to the right of it
        let local = |i: usize, s: f64| -> Result<(f64, f64), AlignmentError> {
            let (p, h) = self.pose_in(i, s)?;
            let (dn, de) = (point.northing - p.northing, point.easting - p.easting);
            Ok((dn * h.cos() + de * h.sin(), de * h.cos() - dn * h.sin()))
        };
        let mut best: Option<(f64, f64, f64)> = None; // distance, station, offset
        for (i, elem) in self.elements.iter().enumerate() {
            let samples = 32;
            for j in 0..samples {
                let (mut a, mut b) = (elem.length * j as f64 / samples as f64, elem.length * (j + 1) as f64 / samples as f64);
                // the foot of the perpendicular is where the along-track distance changes sign
                if local(i, a)?.0 > 0.0 && local(i, b)?.0 < 0.0 {
                    for _ in 0..60 {
                        let m = 0.5 * (a + b);
                        if local(i, m)?.0 > 0.0 { a = m } else { b = m }
                    }
                }
                for s in [a, b] {
                    let (along, right) = local(i, s)?;
                    let dist = along.hypot(right);
                    if best.map_or(true, |(d, ..)| dist < d) {
                        best = Some((dist, elem.start_station + s, dist.copysign(right)));
                    }
                }
            }
        }
        let (_, station, offset) = best.ok_or(AlignmentError::NoElements)?;
        Ok(StationOffset { station, offset, elevation: point.elevation })
    }

    /// Point and bearing (radians, clockwise from north) at a station.
    pub fn pose_at_station(&self, station: f64) -> Result<(CogoPoint, f64), AlignmentError> {
        let i = element_at(self.elements.iter().map(|e| (e.start_station, e.length)), station)?;
        let e = &self.elements[i];
        self.pose_in(i, (station - e.start_station).clamp(0.0, e.length))
    }
}

/// The first element holding a station; a micrometre of slack for accumulated station sums.
fn element_at(mut elements: impl Iterator<Item = (f64, f64)>, station: f64) -> Result<usize, AlignmentError> {
    elements
        .position(|(start, length)| station >= start - 1e-6 && station <= start + length + 1e-6)
        .ok_or(AlignmentError::StationOutOfRange)
}

/// Vertical alignment
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalAlignment {
    pub id: FeatureId,
    pub name: String,
    pub elements: Vec<VerticalAlignmentElement>,
    pub start_station: f64,
    pub total_length: f64,
}

impl VerticalAlignment {
    pub fn new(name: String, start_station: f64) -> Self {
        Self {
            id: FeatureId::new(),
            name,
            elements: Vec::new(),
            start_station,
            total_length: 0.0,
        }
    }

    pub fn add_tangent(&mut self, length: f64, grade: f64) -> Result<(), AlignmentError> {
        let start_elevation = self.end_elevation()?;
        let element = VerticalAlignmentElement {
            element_type: VerticalElementType::Tangent,
            start_station: self.total_length + self.start_station,
            length,
            start_elevation,
            start_grade: grade,
            end_grade: None,
            k_value: None,
        };
        self.elements.push(element);
        self.total_length += length;
        Ok(())
    }

    pub fn add_parabolic_curve(&mut self, length: f64, grade_in: f64, grade_out: f64) -> Result<(), AlignmentError> {
        let start_elevation = self.end_elevation()?;
        let k = length / (grade_out - grade_in).abs();
        let element = VerticalAlignmentElement {
            element_type: VerticalElementType::ParabolicCurve,
            start_station: self.total_length + self.start_station,
            length,
            start_elevation,
            start_grade: grade_in,
            end_grade: Some(grade_out),
            k_value: Some(k),
        };
        self.elements.push(element);
        self.total_length += length;
        Ok(())
    }

    fn end_elevation(&self) -> Result<f64, AlignmentError> {
        self.elements.last().map_or(Ok(0.0), |e| Ok(Self::in_element(e, e.length)?.0))
    }

    /// Elevation and grade `x` metres into an element.
    fn in_element(elem: &VerticalAlignmentElement, x: f64) -> Result<(f64, f64), AlignmentError> {
        let g1 = elem.start_grade;
        let r = match (elem.element_type, elem.end_grade) {
            (VerticalElementType::Tangent, _) => 0.0,
            // the grade changes by g2 - g1 over the length of the curve
            (VerticalElementType::ParabolicCurve, Some(g2)) if elem.length > 0.0 => (g2 - g1) / elem.length,
            (VerticalElementType::ParabolicCurve, _) => return Err(AlignmentError::InvalidCurve("a parabola needs a length and an end grade".to_string())),
            (VerticalElementType::CircularCurve, _) => return Err(AlignmentError::NotImplemented),
        };
        Ok((elem.start_elevation + g1 * x + 0.5 * r * x * x, g1 + r * x))
    }

    fn at(&self, station: f64) -> Result<(f64, f64), AlignmentError> {
        let e = &self.elements[element_at(self.elements.iter().map(|e| (e.start_station, e.length)), station)?];
        Self::in_element(e, (station - e.start_station).clamp(0.0, e.length))
    }

    /// Get elevation at station
    pub fn elevation_at(&self, station: f64) -> Result<f64, AlignmentError> {
        Ok(self.at(station)?.0)
    }

    /// Get grade at station
    pub fn grade_at(&self, station: f64) -> Result<f64, AlignmentError> {
        Ok(self.at(station)?.1)
    }
}

/// Combined horizontal + vertical alignment
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alignment3D {
    pub horizontal: HorizontalAlignment,
    pub vertical: VerticalAlignment,
}

impl Alignment3D {
    pub fn new(horizontal: HorizontalAlignment, vertical: VerticalAlignment) -> Self {
        Self { horizontal, vertical }
    }

    /// Get 3D point at station
    pub fn point_at_station(&self, station: f64) -> Result<CogoPoint, AlignmentError> {
        let (mut point, _) = self.horizontal.pose_at_station(station)?;
        point.elevation = Some(self.vertical.elevation_at(station)?);
        Ok(point)
    }

    /// Generate cross-section stations
    pub fn cross_section_stations(&self, interval: f64) -> Vec<f64> {
        let mut stations = Vec::new();
        let mut s = self.horizontal.start_station.max(self.vertical.start_station);
        let end = (self.horizontal.start_station + self.horizontal.total_length)
            .min(self.vertical.start_station + self.vertical.total_length);
        while s <= end {
            stations.push(s);
            s += interval;
        }
        stations
    }
}


#[derive(Debug, Error)]
pub enum AlignmentError {
    #[error("No elements in alignment")]
    NoElements,
    #[error("No previous element to connect to")]
    NoPreviousElement,
    #[error("Curve must follow tangent")]
    CurveMustFollowTangent,
    #[error("Direction mismatch at element junction")]
    DirectionMismatch,
    #[error("Station out of range")]
    StationOutOfRange,
    #[error("Not implemented")]
    NotImplemented,
    #[error("Invalid curve parameters: {0}")]
    InvalidCurve(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_horizontal_alignment() {
        let mut align = HorizontalAlignment::new("Test".to_string(), 0.0);
        align.add_tangent(100.0, 0.0).unwrap(); // North
        align.add_circular_curve(100.0, std::f64::consts::PI / 2.0, true).unwrap(); // 90° left
        align.add_tangent(100.0, -std::f64::consts::FRAC_PI_2).unwrap(); // West
        let end = align.end_point().unwrap();
        assert!((end.northing - 200.0).abs() < 1e-9 && (end.easting + 200.0).abs() < 1e-9, "{end:?}");

        assert!((align.total_length - (100.0 + 157.0796 + 100.0)).abs() < 0.01);
    }

    #[test]
    fn test_vertical_alignment() {
        let mut align = VerticalAlignment::new("Test".to_string(), 0.0);
        align.add_tangent(100.0, 0.05).unwrap(); // 5% grade
        align.add_parabolic_curve(100.0, 0.05, -0.03).unwrap(); // Crest curve
        align.add_tangent(100.0, -0.03).unwrap(); // -3% grade

        let elev = align.elevation_at(150.0).unwrap(); // Middle of curve
        // 50 m into the curve: 5 + 0.05*50 + 0.5*(-0.08/100)*50^2 = 6.5
        assert!((elev - 6.5).abs() < 1e-9);
        assert!((align.grade_at(150.0).unwrap() - 0.01).abs() < 1e-12);
        // the curve ends at 5 + (0.05 - 0.03)/2*100 = 6 and the last tangent falls 3 m
        assert!((align.elevation_at(200.0).unwrap() - 6.0).abs() < 1e-9);
        assert!((align.elevation_at(300.0).unwrap() - 3.0).abs() < 1e-9);
    }

    fn at(northing: f64, easting: f64) -> CogoPoint {
        CogoPoint { id: FeatureId::new(), northing, easting, elevation: None, description: String::new() }
    }

    #[test]
    fn stations_and_offsets_on_a_right_curve() {
        // north 100 m, then right around a centre at (N 100, E 100)
        let mut a = HorizontalAlignment::new("R".to_string(), 1000.0);
        a.add_tangent(100.0, 0.0).unwrap();
        a.add_circular_curve(100.0, std::f64::consts::FRAC_PI_2, false).unwrap();
        let r = a.station_offset(&at(40.0, -7.0)).unwrap();
        assert!((r.station - 1040.0).abs() < 1e-9 && (r.offset + 7.0).abs() < 1e-9, "{r:?}");
        // 90 m from the centre at 45 degrees: 10 m right of the middle of the curve
        let k = 90.0 * std::f64::consts::FRAC_1_SQRT_2;
        let r = a.station_offset(&at(100.0 + k, 100.0 - k)).unwrap();
        assert!((r.station - 1100.0 - 25.0 * std::f64::consts::PI).abs() < 1e-6 && (r.offset - 10.0).abs() < 1e-9, "{r:?}");
    }

    #[test]
    fn spirals_match_the_series_and_are_symmetric() {
        let (l, r) = (60.0, 200.0);
        let spiral = CogoEngine::spiral_parameters(l, r);
        let mut a = HorizontalAlignment::new("S".to_string(), 0.0);
        a.add_tangent(50.0, 0.0).unwrap();
        a.add_spiral_curve(l, r, false).unwrap();
        let (p, h) = a.pose_at_station(50.0 + l).unwrap();
        assert!((p.northing - 50.0 - spiral.x).abs() < 1e-5 && (p.easting - spiral.y).abs() < 1e-5, "{p:?} {spiral:?}");
        assert!((h - spiral.theta_s).abs() < 1e-12);
        a.add_circular_curve(r, 0.3, false).unwrap();
        a.add_spiral_curve(l, r, false).unwrap();
        let total = 0.3 + 2.0 * spiral.theta_s;
        a.add_tangent(50.0, total).unwrap(); // the bearing turned by both spiral angles and the curve
        // the whole curve is symmetric: both ends are at the same distance from the intersection point
        let end = a.pose_at_station(50.0 + 2.0 * l + 0.3 * r).unwrap().0;
        let t_out = end.easting / total.sin();
        let t_in = end.northing - 50.0 - t_out * total.cos();
        assert!((t_in - t_out).abs() < 1e-6, "{t_in} {t_out}");
        assert!(a.add_circular_curve(0.0, 0.1, true).is_err());
    }

    #[test]
    fn combined_alignment_gives_plan_position_and_elevation() {
        let mut h = HorizontalAlignment::new("H".to_string(), 0.0);
        h.add_tangent(100.0, std::f64::consts::FRAC_PI_2).unwrap();
        let mut v = VerticalAlignment::new("V".to_string(), 0.0);
        v.add_tangent(100.0, 0.02).unwrap();
        let p = Alignment3D::new(h, v).point_at_station(30.0).unwrap();
        assert!((p.easting - 30.0).abs() < 1e-9 && p.northing.abs() < 1e-9 && (p.elevation.unwrap() - 0.6).abs() < 1e-12);
    }
}
