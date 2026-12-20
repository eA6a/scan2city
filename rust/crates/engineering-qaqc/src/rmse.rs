//! RMSE (Root Mean Square Error) computation and analysis

use crate::primitives::*;
use engineering_geometry::primitives::*;
use engineering_spatial::control::{CheckPoint, CheckPointSource as PointSource, ControlPointType, AccuracyMetadata};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

/// RMSE computation errors
#[derive(Debug, Error)]
pub enum RmseError {
    #[error("Insufficient data points: need at least {0}, got {1}")]
    InsufficientData(usize, usize),
    #[error("Coordinate mismatch: checkpoint {0} not found in reference")]
    CoordinateMismatch(FeatureId),
    #[error("Invalid tolerance: {0}")]
    InvalidTolerance(String),
    #[error("Mismatched coordinate reference systems")]
    CrsMismatch,
}

/// RMSE result for a single dimension
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RmseResult {
    pub category: QualityCategory,
    pub rmse: f64,
    pub mean_error: f64,
    pub std_dev: f64,
    pub max_error: f64,
    pub sample_count: usize,
    pub tolerance: f64,
    pub passes: bool,
    pub percentile_95: f64,
    pub percentile_99: f64,
}

impl RmseResult {
    pub fn new(category: QualityCategory, errors: &[f64], tolerance: f64) -> Result<Self, RmseError> {
        if errors.is_empty() {
            return Err(RmseError::InsufficientData(1, 0));
        }
        
        let stats = StatisticalSummary::from_values(errors);
        let max_error = errors.iter().fold(0.0f64, |a, &b| a.max(b.abs()));
        let passes = stats.rmse <= tolerance;
        
        Ok(Self {
            category,
            rmse: stats.rmse,
            mean_error: stats.mean,
            std_dev: stats.std_dev,
            max_error,
            sample_count: stats.count,
            tolerance,
            passes,
            percentile_95: stats.percentile_95,
            percentile_99: stats.percentile_99,
        })
    }
    
    pub fn pass_rate(&self) -> f64 {
        if self.passes { 1.0 } else { 0.0 }
    }
}

/// Combined 2D/3D RMSE
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombinedRmse {
    pub horizontal: RmseResult,
    pub vertical: RmseResult,
    pub combined_3d: Option<RmseResult>,
    pub overall_pass: bool,
}

impl CombinedRmse {
    pub fn new(
        horizontal_errors: &[f64],
        vertical_errors: &[f64],
        h_tolerance: f64,
        v_tolerance: f64,
    ) -> Result<Self, RmseError> {
        let horizontal = RmseResult::new(QualityCategory::Horizontal, horizontal_errors, h_tolerance)?;
        let vertical = RmseResult::new(QualityCategory::Vertical, vertical_errors, v_tolerance)?;
        
        // Compute 3D combined if both dimensions have data
        let combined_3d = if !horizontal_errors.is_empty() && !vertical_errors.is_empty() {
            let combined_errors: Vec<f64> = horizontal_errors.iter()
                .zip(vertical_errors.iter())
                .map(|(h, v)| (h * h + v * v).sqrt())
                .collect();
            let tolerance_3d = (h_tolerance * h_tolerance + v_tolerance * v_tolerance).sqrt();
            Some(RmseResult::new(QualityCategory::Combined, &combined_errors, tolerance_3d)?)
        } else {
            None
        };
        
        let overall_pass = horizontal.passes && vertical.passes 
            && combined_3d.as_ref().map_or(true, |c| c.passes);
        
        Ok(Self {
            horizontal,
            vertical,
            combined_3d,
            overall_pass,
        })
    }
}

/// RMSE by checkpoint type
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RmseByType {
    pub by_type: HashMap<String, RmseResult>,
    pub overall: RmseResult,
}

impl RmseByType {
    pub fn compute(
        checkpoints: &[CheckPoint],
        reference_surface: &dyn Fn(engineering_geometry::primitives::Point3D) -> Option<f64>,
        tolerance: f64,
    ) -> Result<Self, RmseError> {
        let mut by_type: HashMap<String, Vec<f64>> = HashMap::new();
        let mut all_errors = Vec::new();
        
        for cp in checkpoints {
            let geo_coord = engineering_geometry::primitives::Point3D::new(cp.coordinate.x, cp.coordinate.y, cp.coordinate.z);
            if let Some(ref_z) = reference_surface(geo_coord) {
                let error = (cp.coordinate.z - ref_z).abs();
                let source_key = format!("{:?}", cp.accuracy.source);
                by_type.entry(source_key).or_default().push(error);
                all_errors.push(error);
            }
        }
        
        if all_errors.is_empty() {
            return Err(RmseError::InsufficientData(1, 0));
        }
        
        let overall = RmseResult::new(QualityCategory::Vertical, &all_errors, tolerance)?;
        
        let mut by_type_results = HashMap::new();
        for (ptype, errors) in by_type {
            if !errors.is_empty() {
                by_type_results.insert(ptype, RmseResult::new(QualityCategory::Vertical, &errors, tolerance)?);
            }
        }
        
        Ok(Self {
            by_type: by_type_results,
            overall,
        })
    }
}

/// Circular error probable (CEP) and spherical error probable (SEP)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CepSep {
    pub cep_50: f64,   // 50% circular error probable
    pub cep_90: f64,   // 90% circular error probable
    pub cep_95: f64,   // 95% circular error probable
    pub sep_50: f64,   // 50% spherical error probable
    pub sep_90: f64,   // 90% spherical error probable
    pub sep_95: f64,   // 95% spherical error probable
}

impl CepSep {
    /// Compute CEP/SEP from horizontal and vertical errors
    pub fn from_errors(horizontal_errors: &[f64], vertical_errors: &[f64]) -> Self {
        // CEP: radius containing p of the horizontal errors; SEP: radius containing p of the
        // 3D errors, where each point's horizontal and vertical errors are combined *before*
        // sorting (inputs are per point, in the same order).
        use crate::primitives::nearest_rank;
        let n = horizontal_errors.len();
        if n == 0 {
            return Self::default();
        }
        let mut h: Vec<f64> = horizontal_errors.iter().map(|e| e.abs()).collect();
        h.sort_by(|a, b| a.total_cmp(b));
        let mut combined: Vec<f64> = horizontal_errors
            .iter()
            .enumerate()
            .map(|(i, he)| {
                let ve = vertical_errors.get(i).copied().unwrap_or(0.0);
                (he * he + ve * ve).sqrt()
            })
            .collect();
        combined.sort_by(|a, b| a.total_cmp(b));

        let (cep_50, cep_90, cep_95) = (nearest_rank(&h, 0.50), nearest_rank(&h, 0.90), nearest_rank(&h, 0.95));
        let (sep_50, sep_90, sep_95) = (nearest_rank(&combined, 0.50), nearest_rank(&combined, 0.90), nearest_rank(&combined, 0.95));

        Self {
            cep_50,
            cep_90,
            cep_95,
            sep_50,
            sep_90,
            sep_95,
        }
    }
}

impl Default for CepSep {
    fn default() -> Self {
        Self {
            cep_50: 0.0,
            cep_90: 0.0,
            cep_95: 0.0,
            sep_50: 0.0,
            sep_90: 0.0,
            sep_95: 0.0,
        }
    }
}

/// RMSE trend analysis
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RmseTrend {
    pub spatial_trend: Option<SpatialTrend>,
    pub temporal_trend: Option<TemporalTrend>,
    pub systematic_bias: f64,
}

/// Spatial trend in RMSE
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialTrend {
    pub gradient_north: f64,
    pub gradient_east: f64,
    pub correlation_coefficient: f64,
}

/// Temporal trend in RMSE
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemporalTrend {
    pub slope: f64, // RMSE change per day
    pub r_squared: f64,
    pub seasonality_detected: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_rmse_result() {
        let errors = vec![0.01, 0.02, 0.015, 0.03, 0.025];
        let result = RmseResult::new(QualityCategory::Vertical, &errors, 0.05).unwrap();
        
        assert!(result.passes);
        assert!(result.rmse > 0.0);
        assert_eq!(result.sample_count, 5);
    }
    
    #[test]
    fn test_combined_rmse() {
        let h_errors = vec![0.02, 0.03, 0.025];
        let v_errors = vec![0.04, 0.05, 0.045];
        
        let result = CombinedRmse::new(&h_errors, &v_errors, 0.05, 0.10).unwrap();
        
        assert!(result.horizontal.passes);
        assert!(result.vertical.passes);
        assert!(result.overall_pass);
        assert!(result.combined_3d.is_some());
    }
    
    #[test]
    fn test_cep_sep() {
        let h_errors = vec![0.01, 0.02, 0.03, 0.04, 0.05];
        let v_errors = vec![0.02, 0.03, 0.04, 0.05, 0.06];
        
        let cep_sep = CepSep::from_errors(&h_errors, &v_errors);
        
        assert!(cep_sep.cep_50 > 0.0);
        assert!(cep_sep.cep_95 > cep_sep.cep_50);
        assert!(cep_sep.sep_95 > cep_sep.sep_50);
    }
}