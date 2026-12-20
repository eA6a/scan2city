//! Primitive types for QA/QC

use engineering_geometry::primitives::{FeatureId, Point2D, Point3D, CrsRef};
use engineering_spatial::primitives::{Coordinate, ProjectedCoord, GeographicCoord};
use engineering_spatial::control::{CheckPoint, CheckPointSource as PointSource, ControlPointType, AccuracyMetadata};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Quality metric category
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityCategory {
    /// Horizontal position accuracy
    Horizontal,
    /// Vertical (elevation) accuracy
    Vertical,
    /// Combined 3D accuracy
    Combined,
    /// Relative accuracy (between points)
    Relative,
}

/// Accuracy standard reference
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccuracyStandard {
    /// ASPRS positional accuracy standards
    ASPRS,
    /// NMAS (National Map Accuracy Standards)
    NMAS,
    /// USGS standards
    USGS,
    /// ISO 19157 geographic information quality
    ISO19157,
    /// Custom project specification
    Custom,
}

/// Validation result severity
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValidationSeverity {
    /// Within tolerance - passes
    Pass,
    /// Marginal - within 2x tolerance
    Warning,
    /// Exceeds tolerance - fails
    Fail,
    /// Critical failure
    Critical,
}

impl std::fmt::Display for ValidationSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValidationSeverity::Pass => write!(f, "Pass"),
            ValidationSeverity::Warning => write!(f, "Warning"),
            ValidationSeverity::Fail => write!(f, "Fail"),
            ValidationSeverity::Critical => write!(f, "Critical"),
        }
    }
}

/// Statistical summary
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatisticalSummary {
    pub count: usize,
    pub mean: f64,
    pub std_dev: f64,
    pub min: f64,
    pub max: f64,
    pub median: f64,
    pub rmse: f64,
    pub percentile_95: f64,
    pub percentile_99: f64,
}

impl StatisticalSummary {
    pub fn from_values(values: &[f64]) -> Self {
        if values.is_empty() {
            return Self::default();
        }
        
        let mut sorted = values.to_vec();
        sorted.sort_by(|a, b| a.total_cmp(b));
        
        let count = sorted.len();
        let sum: f64 = sorted.iter().sum();
        let mean = sum / count as f64;
        
        let variance: f64 = sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / count as f64;
        let std_dev = variance.sqrt();
        
        let min = sorted[0];
        let max = sorted[count - 1];
        let median = if count % 2 == 0 {
            (sorted[count / 2 - 1] + sorted[count / 2]) / 2.0
        } else {
            sorted[count / 2]
        };
        
        let rmse = (sorted.iter().map(|v| v * v).sum::<f64>() / count as f64).sqrt();
        
        // Accuracy percentiles are of error *magnitudes* ("95% of points are within ..."),
        // so a large negative error counts as much as a large positive one.
        let mut magnitudes: Vec<f64> = sorted.iter().map(|v| v.abs()).collect();
        magnitudes.sort_by(|a, b| a.total_cmp(b));
        let percentile_95 = nearest_rank(&magnitudes, 0.95);
        let percentile_99 = nearest_rank(&magnitudes, 0.99);
        
        Self {
            count,
            mean,
            std_dev,
            min,
            max,
            median,
            rmse,
            percentile_95,
            percentile_99,
        }
    }
}

impl Default for StatisticalSummary {
    fn default() -> Self {
        Self {
            count: 0,
            mean: 0.0,
            std_dev: 0.0,
            min: 0.0,
            max: 0.0,
            median: 0.0,
            rmse: 0.0,
            percentile_95: 0.0,
            percentile_99: 0.0,
        }
    }
}

/// Error budget allocation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorBudget {
    pub horizontal_allowance: f64,
    pub vertical_allowance: f64,
    pub systematic_allowance: f64,
    pub random_allowance: f64,
    pub source_breakdown: HashMap<String, f64>,
}

impl Default for ErrorBudget {
    fn default() -> Self {
        Self {
            horizontal_allowance: 0.05,
            vertical_allowance: 0.10,
            systematic_allowance: 0.02,
            random_allowance: 0.08,
            source_breakdown: HashMap::new(),
        }
    }
}

/// QA/QC configuration
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QaQcConfig {
    pub standard: AccuracyStandard,
    pub project_tolerance_horizontal: f64,
    pub project_tolerance_vertical: f64,
    pub confidence_level: f64, // e.g., 0.95 for 95%
    pub error_budget: ErrorBudget,
    pub require_checkpoint_validation: bool,
    pub minimum_checkpoints: usize,
    pub checkpoint_distribution: CheckpointDistribution,
}

impl Default for QaQcConfig {
    fn default() -> Self {
        Self {
            standard: AccuracyStandard::ASPRS,
            project_tolerance_horizontal: 0.05,
            project_tolerance_vertical: 0.10,
            confidence_level: 0.95,
            error_budget: ErrorBudget::default(),
            require_checkpoint_validation: true,
            minimum_checkpoints: 20,
            checkpoint_distribution: CheckpointDistribution::default(),
        }
    }
}

/// Checkpoint distribution requirements
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckpointDistribution {
    /// Random distribution across project area
    Random,
    /// Grid-based distribution
    Grid,
    /// Stratified by land cover
    Stratified,
    /// Edge-focused
    EdgeFocused,
    /// Custom pattern
    Custom,
}

impl Default for CheckpointDistribution {
    fn default() -> Self {
        Self::Random
    }
}

/// QA/QC issue finding
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub id: FeatureId,
    pub severity: ValidationSeverity,
    pub category: QualityCategory,
    pub description: String,
    pub location: Option<Point3D>,
    pub measured_value: f64,
    pub expected_value: f64,
    pub tolerance: f64,
    pub recommendation: String,
}

/// Nearest-rank percentile of an ascending slice: the smallest value with at least `p` of the
/// data at or below it (index `ceil(n p) - 1`).
pub fn nearest_rank(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (sorted.len() as f64 * p).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}
