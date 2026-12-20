//! Checkpoint validation and independent accuracy assessment

use crate::primitives::*;
use crate::rmse::*;
use engineering_geometry::primitives::{Point3D, FeatureId, CrsRef};
use engineering_spatial::control::{CheckPoint, CheckPointSource as PointSource, ControlPointType, AccuracyMetadata};
use engineering_terrain::surface::EngineeringGrid;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

/// Checkpoint validation errors
#[derive(Debug, Error)]
pub enum CheckpointError {
    #[error("Insufficient checkpoints: need at least {0}, got {1}")]
    InsufficientCheckpoints(usize, usize),
    #[error("Checkpoint {0} outside project bounds")]
    OutOfBounds(FeatureId),
    #[error("Reference surface unavailable at checkpoint {0}")]
    NoReferenceSurface(FeatureId),
    #[error("Checkpoint coordinate system mismatch")]
    CrsMismatch,
    #[error("Project boundary has no area")]
    InvalidBoundary,
    #[error("Invalid checkpoint type for validation: {0:?}")]
    InvalidCheckpointType(PointSource),
}

/// Checkpoint validation result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointValidation {
    pub checkpoint_id: engineering_geometry::primitives::FeatureId,
    pub checkpoint_name: String,
    pub source: String,
    pub coordinate: engineering_geometry::primitives::Point3D,
    pub reference_elevation: Option<f64>,
    pub measured_elevation: f64,
    pub elevation_error: Option<f64>,
    pub horizontal_error: Option<f64>,
    pub error_3d: Option<f64>,
    pub severity: ValidationSeverity,
    pub tolerance_horizontal: f64,
    pub tolerance_vertical: f64,
    pub passes_horizontal: bool,
    pub passes_vertical: bool,
    pub notes: Vec<String>,
}

impl CheckpointValidation {
    pub fn new(
        cp: &CheckPoint,
        ref_elevation: Option<f64>,
        h_tolerance: f64,
        v_tolerance: f64,
    ) -> Self {
        let elevation_error = ref_elevation.map(|ref_z| (cp.coordinate.z - ref_z).abs());
        let passes_vertical = elevation_error.map_or(false, |e| e <= v_tolerance);

        // Horizontal error requires reference position
        let horizontal_error = None; // Would need reference XY
        let passes_horizontal = false; // Would need reference XY

        let severity = if passes_vertical {
            ValidationSeverity::Pass
        } else {
            match elevation_error {
                Some(e) if e > v_tolerance * 2.0 => ValidationSeverity::Critical,
                Some(_) => ValidationSeverity::Fail,
                None => ValidationSeverity::Warning,
            }
        };

        Self {
            checkpoint_id: engineering_geometry::primitives::FeatureId::new(),
            checkpoint_name: cp.name.clone(),
            source: format!("{:?}", cp.accuracy.source),
            coordinate: engineering_geometry::primitives::Point3D::new(cp.coordinate.x, cp.coordinate.y, cp.coordinate.z),
            reference_elevation: ref_elevation,
            measured_elevation: cp.coordinate.z,
            elevation_error,
            horizontal_error,
            error_3d: None,
            severity,
            tolerance_horizontal: h_tolerance,
            tolerance_vertical: v_tolerance,
            passes_horizontal,
            passes_vertical,
            notes: Vec::new(),
        }
    }

    pub fn passes(&self) -> bool {
        // checkpoints against a surface have no horizontal error to judge
        self.passes_vertical && (self.horizontal_error.is_none() || self.passes_horizontal)
    }
}

/// Checkpoint network validation summary
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointNetworkValidation {
    pub project_id: engineering_geometry::primitives::FeatureId,
    pub total_checkpoints: usize,
    pub valid_checkpoints: usize,
    pub by_source: HashMap<String, SourceValidation>,
    pub horizontal_rmse: Option<RmseResult>,
    pub vertical_rmse: Option<RmseResult>,
    pub overall_pass: bool,
    pub findings: Vec<Finding>,
    /// Surface - checkpoint for each checkpoint the surface covers, metres.
    pub vertical_errors: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceValidation {
    pub source: String,
    pub count: usize,
    pub pass_count: usize,
    pub vertical_rmse: Option<RmseResult>,
    pub horizontal_rmse: Option<RmseResult>,
    pub severity: ValidationSeverity,
}

impl CheckpointNetworkValidation {
    /// Validate a set of checkpoints against reference surfaces
    pub fn validate(
        checkpoints: &[CheckPoint],
        reference_dtm: Option<&EngineeringGrid>,
        reference_tin: Option<&engineering_terrain::tin::EngineeringTIN>,
        config: &QaQcConfig,
    ) -> Result<Self, CheckpointError> {
        if checkpoints.len() < config.minimum_checkpoints {
            return Err(CheckpointError::InsufficientCheckpoints(
                config.minimum_checkpoints,
                checkpoints.len(),
            ));
        }

        let mut by_source: HashMap<String, SourceValidation> = HashMap::new();
        let mut h_errors = Vec::new();
        let mut v_errors = Vec::new();
        let mut findings = Vec::new();
        let mut source_errors: HashMap<String, Vec<f64>> = HashMap::new();

        for cp in checkpoints {
            // Get reference elevation from DTM or TIN
            let ref_elevation = match (reference_dtm, reference_tin) {
                (Some(dtm), _) => Self::interpolate_dtm(dtm, cp.coordinate),
                (None, Some(tin)) => Self::interpolate_tin(tin, cp.coordinate),
                _ => None,
            };

            let validation = CheckpointValidation::new(
                cp,
                ref_elevation,
                config.project_tolerance_horizontal,
                config.project_tolerance_vertical,
            );

            // surface - checkpoint, with its sign, so the mean shows a bias
            let signed = validation.reference_elevation.map(|z| z - validation.measured_elevation);
            v_errors.extend(signed);
            if let Some(e) = validation.horizontal_error {
                h_errors.push(e);
            }

            // Update source statistics
            let source_key = format!("{:?}", cp.accuracy.source);
            source_errors.entry(source_key.clone()).or_default().extend(signed);
            let source_val = by_source.entry(source_key).or_insert_with(|| SourceValidation {
                source: format!("{:?}", cp.accuracy.source),
                count: 0,
                pass_count: 0,
                vertical_rmse: None,
                horizontal_rmse: None,
                severity: ValidationSeverity::Pass,
            });

            source_val.count += 1;
            if validation.passes() {
                source_val.pass_count += 1;
            }

            // Add findings for failed checkpoints
            if !validation.passes() {
                if let Some(e) = validation.elevation_error {
                    findings.push(Finding {
                        id: engineering_geometry::primitives::FeatureId::new(),
                        severity: validation.severity,
                        category: QualityCategory::Vertical,
                        description: format!("Checkpoint {} elevation error {:.3}m exceeds tolerance {:.3}m",
                            cp.name, e, config.project_tolerance_vertical),
                        location: Some(engineering_geometry::primitives::Point3D::new(cp.coordinate.x, cp.coordinate.y, cp.coordinate.z)),
                        measured_value: e,
                        expected_value: 0.0,
                        tolerance: config.project_tolerance_vertical,
                        recommendation: "Investigate vertical control or surface model".to_string(),
                    });
                }
            }
        }

        for (key, errors) in &source_errors {
            let source = by_source.get_mut(key).expect("same keys");
            source.vertical_rmse = RmseResult::new(QualityCategory::Vertical, errors, config.project_tolerance_vertical).ok();
            source.severity = match &source.vertical_rmse {
                Some(r) if r.passes => ValidationSeverity::Pass,
                Some(_) => ValidationSeverity::Fail,
                None => ValidationSeverity::Warning,
            };
        }

        // Overall RMSE
        let vertical_rmse = if !v_errors.is_empty() {
            Some(RmseResult::new(QualityCategory::Vertical, &v_errors, config.project_tolerance_vertical).unwrap())
        } else {
            None
        };

        let horizontal_rmse = if !h_errors.is_empty() {
            Some(RmseResult::new(QualityCategory::Horizontal, &h_errors, config.project_tolerance_horizontal).unwrap())
        } else {
            None
        };

        // nothing compared is not a pass
        let overall_pass = vertical_rmse.as_ref().is_some_and(|r| r.passes)
            && horizontal_rmse.as_ref().map_or(true, |r| r.passes);

        Ok(Self {
            project_id: engineering_geometry::primitives::FeatureId::new(),
            total_checkpoints: checkpoints.len(),
            valid_checkpoints: v_errors.len(), // those the surface covers
            by_source,
            horizontal_rmse,
            vertical_rmse,
            overall_pass,
            findings,
            vertical_errors: v_errors,
        })
    }

    /// Interpolate elevation from DTM grid
    fn interpolate_dtm(dtm: &EngineeringGrid, coord: engineering_spatial::primitives::Point3D) -> Option<f64> {
        dtm.interpolate(coord.x, coord.y)
    }

    /// Interpolate elevation from TIN
    fn interpolate_tin(tin: &engineering_terrain::tin::EngineeringTIN, coord: engineering_spatial::primitives::Point3D) -> Option<f64> {
        engineering_terrain::tin::interpolate(tin, coord.x, coord.y).ok()
    }
}

/// Checkpoint distribution analysis
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointDistributionAnalysis {
    pub total_area: f64,
    pub checkpoint_density: f64, // per sq km
    pub nearest_neighbor_mean: f64,
    pub nearest_neighbor_std: f64,
    pub coverage_uniformity: f64, // 0-1, higher = more uniform
    /// Parts of the project farther from every checkpoint than `sqrt(total_area / count)`, the
    /// spacing of as many checkpoints on an even grid; largest first. Even cover has none.
    pub void_areas: Vec<PolygonVoid>,
    pub clustering_index: f64, // Clark-Evans index
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolygonVoid {
    pub boundary: Vec<Point3D>,
    /// Covered islands inside the boundary; not part of `area`.
    pub holes: Vec<Vec<Point3D>>,
    pub area: f64,
    pub centroid: Point3D,
}

/// The convex hull of points, for a surface without a boundary of its own.
pub fn hull(points: impl Iterator<Item = [f64; 2]>) -> Vec<[f64; 2]> {
    use geo::ConvexHull;
    geo::MultiPoint::from_iter(points.map(|p| geo::Point::new(p[0], p[1]))).convex_hull().exterior().0.iter().map(|c| [c.x, c.y]).collect()
}

/// The boundary less a disc about each checkpoint, without scraps under 1% of a disc; the radius is
/// as [`CheckpointDistributionAnalysis::void_areas`] says.
pub fn void_areas(checkpoints: &[[f64; 2]], boundary: &[[f64; 2]]) -> Vec<PolygonVoid> {
    use geo::{Area, BooleanOps, Centroid, Coord, LineString, MultiPolygon, Polygon};
    use std::f64::consts::{PI, TAU};
    const N: usize = 64;
    // work near zero; polygons with the area of the discs
    let Some(&[ox, oy]) = boundary.first() else { return vec![] };
    let ring = |points: &mut dyn Iterator<Item = (f64, f64)>| Polygon::new(LineString(points.map(|(x, y)| Coord { x, y }).collect()), vec![]);
    let whole = ring(&mut boundary.iter().map(|p| (p[0] - ox, p[1] - oy)));
    let radius = (whole.unsigned_area() / checkpoints.len().max(1) as f64).sqrt();
    let r = radius * (2.0 * PI / (N as f64 * (TAU / N as f64).sin())).sqrt();
    let mut left = MultiPolygon(vec![whole]);
    for c in checkpoints {
        let disc = ring(&mut (0..N).map(|i| TAU * i as f64 / N as f64).map(|a| (c[0] - ox + r * a.cos(), c[1] - oy + r * a.sin())));
        left = left.difference(&disc);
    }
    let points = |l: &LineString<f64>| l.0.iter().map(|p| Point3D::new(p.x + ox, p.y + oy, 0.0)).collect::<Vec<_>>();
    let mut out: Vec<PolygonVoid> = left
        .0
        .iter()
        .filter(|p| p.unsigned_area() > 0.01 * PI * radius * radius)
        .filter_map(|p| {
            let c = p.centroid()?;
            Some(PolygonVoid {
                boundary: points(p.exterior()),
                holes: p.interiors().iter().map(points).collect(),
                area: p.unsigned_area(),
                centroid: Point3D::new(c.x() + ox, c.y() + oy, 0.0),
            })
        })
        .collect();
    out.sort_by(|a, b| b.area.total_cmp(&a.area));
    out
}

impl CheckpointDistributionAnalysis {
    pub fn analyze(
        checkpoints: &[CheckPoint],
        project_boundary: &[engineering_spatial::primitives::Point3D],
    ) -> Result<Self, CheckpointError> {
        if checkpoints.len() < 3 {
            return Err(CheckpointError::InsufficientCheckpoints(3, checkpoints.len()));
        }

        // Compute project area (simplified)
        let total_area = Self::polygon_area(project_boundary);
        if !(total_area > 0.0) {
            return Err(CheckpointError::InvalidBoundary);
        }

        // Nearest neighbor distances
        let mut nn_distances = Vec::new();
        for i in 0..checkpoints.len() {
            let mut min_dist = f64::INFINITY;
            for j in 0..checkpoints.len() {
                if i != j {
                    let dx = checkpoints[i].coordinate.x - checkpoints[j].coordinate.x;
                    let dy = checkpoints[i].coordinate.y - checkpoints[j].coordinate.y;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist < min_dist {
                        min_dist = dist;
                    }
                }
            }
            nn_distances.push(min_dist);
        }

        let nn_mean = nn_distances.iter().sum::<f64>() / nn_distances.len() as f64;
        let nn_std = {
            let variance: f64 = nn_distances.iter()
                .map(|d| (d - nn_mean).powi(2))
                .sum::<f64>() / nn_distances.len() as f64;
            variance.sqrt()
        };

        // Clark-Evans clustering index
        // R = observed mean NN distance / expected mean NN distance for random
        let expected_nn = 0.5 / (checkpoints.len() as f64 / total_area).sqrt();
        let clustering_index = nn_mean / expected_nn;

        // Coverage uniformity (simplified)
        let coverage_uniformity = 1.0 - (nn_std / nn_mean).min(1.0);

        Ok(Self {
            total_area,
            checkpoint_density: checkpoints.len() as f64 / total_area * 1_000_000.0, // per sq km
            nearest_neighbor_mean: nn_mean,
            nearest_neighbor_std: nn_std,
            coverage_uniformity,
            void_areas: void_areas(&checkpoints.iter().map(|c| [c.coordinate.x, c.coordinate.y]).collect::<Vec<_>>(), &project_boundary.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()),
            clustering_index,
        })
    }

    fn polygon_area(polygon: &[engineering_spatial::primitives::Point3D]) -> f64 {
        let mut area = 0.0;
        for i in 0..polygon.len() {
            let j = (i + 1) % polygon.len();
            area += polygon[i].x * polygon[j].y - polygon[j].x * polygon[i].y;
        }
        area.abs() * 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engineering_spatial::primitives::{Point3D, FeatureId};
    use engineering_spatial::crs::CrsRef;
    use engineering_spatial::control::{CheckPoint, CheckPointSource, AccuracyMetadata};

    #[test]
    fn test_checkpoint_validation() {
        let cp = CheckPoint {
            id: FeatureId::new(),
            name: "CP-001".to_string(),
            coordinate: Point3D::new(1000.0, 2000.0, 100.5),
            crs: engineering_spatial::crs::CrsRef::new("PROJECT".to_string(), 1),
            accuracy: AccuracyMetadata::default(),
            source: CheckPointSource::HigherOrderSurvey,
            observation_date: chrono::Utc::now(),
        };

        let validation = CheckpointValidation::new(&cp, Some(100.0), 0.05, 0.10);

        assert_eq!(validation.elevation_error, Some(0.5));
        assert!(!validation.passes_vertical); // 0.5 > 0.10
        assert_eq!(validation.severity, ValidationSeverity::Critical);
    }

    #[test]
    fn a_network_passes_and_reports_each_source() {
        use engineering_spatial::control::AccuracySource;
        let mut dtm = EngineeringGrid::new(engineering_geometry::primitives::Point2D::new(0.0, 0.0), 10.0, 3, 3, engineering_geometry::primitives::CrsRef::wgs84());
        for r in 0..3 {
            for c in 0..3 {
                dtm.set(r, c, 100.0);
            }
        }
        let cp = |x: f64, z: f64, source| CheckPoint {
            id: FeatureId::new(),
            name: "CP".to_string(),
            coordinate: Point3D::new(x, 15.0, z),
            crs: CrsRef::new("PROJECT".to_string(), 1),
            accuracy: AccuracyMetadata { source, ..Default::default() },
            source: CheckPointSource::HigherOrderSurvey,
            observation_date: chrono::Utc::now(),
        };
        let config = QaQcConfig { minimum_checkpoints: 3, project_tolerance_vertical: 0.10, ..Default::default() };
        // the last one is off the surface
        let points = [cp(5.0, 100.03, AccuracySource::GNSS), cp(15.0, 99.96, AccuracySource::GNSS), cp(20.0, 100.2, AccuracySource::TotalStation), cp(500.0, 0.0, AccuracySource::GNSS)];
        let r = CheckpointNetworkValidation::validate(&points, Some(&dtm), None, &config).unwrap();
        assert_eq!((r.total_checkpoints, r.valid_checkpoints, r.by_source.len()), (4, 3, 2));
        let gnss = &r.by_source["GNSS"];
        assert_eq!((gnss.count, gnss.pass_count), (3, 2));
        assert!((gnss.vertical_rmse.as_ref().unwrap().rmse - (0.0025f64 / 2.0).sqrt()).abs() < 1e-4);
        let total_station = &r.by_source["TotalStation"];
        assert_eq!((total_station.pass_count, total_station.severity), (0, ValidationSeverity::Fail));
    }

    #[test]
    fn voids_are_what_lies_beyond_the_even_spacing() {
        let cp = |x: f64, y: f64| CheckPoint {
            id: FeatureId::new(),
            name: "CP".to_string(),
            coordinate: Point3D::new(400_000.0 + x, 5_800_000.0 + y, 0.0),
            crs: CrsRef::new("PROJECT".to_string(), 1),
            accuracy: AccuracyMetadata::default(),
            source: CheckPointSource::HigherOrderSurvey,
            observation_date: chrono::Utc::now(),
        };
        let boundary: Vec<Point3D> = [(0.0, 0.0), (400.0, 0.0), (400.0, 400.0), (0.0, 400.0)].iter().map(|(x, y)| Point3D::new(400_000.0 + x, 5_800_000.0 + y, 0.0)).collect();
        let run = |c: &[CheckPoint]| CheckpointDistributionAnalysis::analyze(c, &boundary).unwrap().void_areas;
        // an even 4 x 4 grid covers everything
        let even: Vec<_> = (0..16).map(|i| cp(50.0 + 100.0 * (i % 4) as f64, 50.0 + 100.0 * (i / 4) as f64)).collect();
        assert!(run(&even).is_empty());
        // all sixteen at the centre: a ring, the square less a circle of radius 100
        let v = run(&vec![cp(200.0, 200.0); 16]);
        assert_eq!((v.len(), v[0].holes.len()), (1, 1));
        assert!((v[0].area - (160_000.0 - std::f64::consts::PI * 1e4)).abs() < 1.0, "{}", v[0].area);
        assert!((v[0].centroid.x - 400_200.0).abs() < 0.01 && (v[0].centroid.y - 5_800_200.0).abs() < 0.01);
        assert!(CheckpointDistributionAnalysis::analyze(&even, &boundary[..2]).is_err());
    }

    #[test]
    fn test_distribution_analysis() {
        let checkpoints = vec![
            CheckPoint {
                id: FeatureId::new(),
                name: "CP-1".to_string(),
                coordinate: Point3D::new(0.0, 0.0, 100.0),
                crs: engineering_spatial::crs::CrsRef::new("TEST".to_string(), 1),
                accuracy: AccuracyMetadata::default(),
                source: CheckPointSource::HigherOrderSurvey,
                observation_date: chrono::Utc::now(),
            },
            CheckPoint {
                id: FeatureId::new(),
                name: "CP-2".to_string(),
                coordinate: Point3D::new(100.0, 0.0, 100.0),
                crs: engineering_spatial::crs::CrsRef::new("TEST".to_string(), 1),
                accuracy: AccuracyMetadata::default(),
                source: CheckPointSource::HigherOrderSurvey,
                observation_date: chrono::Utc::now(),
            },
            CheckPoint {
                id: FeatureId::new(),
                name: "CP-3".to_string(),
                coordinate: Point3D::new(50.0, 100.0, 100.0),
                crs: engineering_spatial::crs::CrsRef::new("TEST".to_string(), 1),
                accuracy: AccuracyMetadata::default(),
                source: CheckPointSource::HigherOrderSurvey,
                observation_date: chrono::Utc::now(),
            },
        ];

        let boundary = vec![
            Point3D::new(-50.0, -50.0, 0.0),
            Point3D::new(150.0, -50.0, 0.0),
            Point3D::new(150.0, 150.0, 0.0),
            Point3D::new(-50.0, 150.0, 0.0),
        ];

        let analysis = CheckpointDistributionAnalysis::analyze(&checkpoints, &boundary).unwrap();

        assert!(analysis.nearest_neighbor_mean > 0.0);
        assert!(analysis.clustering_index > 0.0);
        assert!(analysis.coverage_uniformity >= 0.0 && analysis.coverage_uniformity <= 1.0);
    }
}