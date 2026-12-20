//! Accuracy standards and classification (ASPRS, ISPRS, NMAS, ISO 19157)

use crate::primitives::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// ASPRS Accuracy Standards (2014/2019)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AsprsClass {
    /// Class 1: 0.05m RMSEz (lidar)
    Class1,
    /// Class 2: 0.10m RMSEz (lidar)
    Class2,
    /// Class 3: 0.20m RMSEz (lidar)
    Class3,
    /// Class 4: 0.30m RMSEz (photogrammetry)
    Class4,
    /// Class 5: 0.50m RMSEz (photogrammetry)
    Class5,
    /// Class 6: 1.00m RMSEz (photogrammetry)
    Class6,
    /// Class 7: 2.00m RMSEz (photogrammetry)
    Class7,
    /// Class 8: 5.00m RMSEz (photogrammetry)
    Class8,
    /// Class 9: 10.00m RMSEz (photogrammetry)
    Class9,
}

impl std::fmt::Display for AsprsClass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AsprsClass::Class1 => write!(f, "Class 1"),
            AsprsClass::Class2 => write!(f, "Class 2"),
            AsprsClass::Class3 => write!(f, "Class 3"),
            AsprsClass::Class4 => write!(f, "Class 4"),
            AsprsClass::Class5 => write!(f, "Class 5"),
            AsprsClass::Class6 => write!(f, "Class 6"),
            AsprsClass::Class7 => write!(f, "Class 7"),
            AsprsClass::Class8 => write!(f, "Class 8"),
            AsprsClass::Class9 => write!(f, "Class 9"),
        }
    }
}

impl AsprsClass {
    pub fn rmse_z(&self) -> f64 {
        match self {
            AsprsClass::Class1 => 0.05,
            AsprsClass::Class2 => 0.10,
            AsprsClass::Class3 => 0.20,
            AsprsClass::Class4 => 0.30,
            AsprsClass::Class5 => 0.50,
            AsprsClass::Class6 => 1.00,
            AsprsClass::Class7 => 2.00,
            AsprsClass::Class8 => 5.00,
            AsprsClass::Class9 => 10.00,
        }
    }

    pub fn horizontal_rmse(&self) -> f64 {
        // ASPRS horizontal is typically 1.0-1.5x vertical for lidar
        // For photogrammetry classes, horizontal is ~2-3x vertical
        match self {
            AsprsClass::Class1 => 0.07,
            AsprsClass::Class2 => 0.14,
            AsprsClass::Class3 => 0.28,
            AsprsClass::Class4 => 0.60,
            AsprsClass::Class5 => 1.00,
            AsprsClass::Class6 => 2.00,
            AsprsClass::Class7 => 4.00,
            AsprsClass::Class8 => 10.00,
            AsprsClass::Class9 => 20.00,
        }
    }

    pub fn classify_vertical(rmse_z: f64) -> Self {
        if rmse_z <= 0.05 { AsprsClass::Class1 }
        else if rmse_z <= 0.10 { AsprsClass::Class2 }
        else if rmse_z <= 0.20 { AsprsClass::Class3 }
        else if rmse_z <= 0.30 { AsprsClass::Class4 }
        else if rmse_z <= 0.50 { AsprsClass::Class5 }
        else if rmse_z <= 1.00 { AsprsClass::Class6 }
        else if rmse_z <= 2.00 { AsprsClass::Class7 }
        else if rmse_z <= 5.00 { AsprsClass::Class8 }
        else { AsprsClass::Class9 }
    }

    pub fn classify_horizontal(rmse_xy: f64) -> Self {
        if rmse_xy <= 0.07 { AsprsClass::Class1 }
        else if rmse_xy <= 0.14 { AsprsClass::Class2 }
        else if rmse_xy <= 0.28 { AsprsClass::Class3 }
        else if rmse_xy <= 0.60 { AsprsClass::Class4 }
        else if rmse_xy <= 1.00 { AsprsClass::Class5 }
        else if rmse_xy <= 2.00 { AsprsClass::Class6 }
        else if rmse_xy <= 4.00 { AsprsClass::Class7 }
        else if rmse_xy <= 10.00 { AsprsClass::Class8 }
        else { AsprsClass::Class9 }
    }
}

/// NMAS (National Map Accuracy Standards) - USGS
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NmasClass {
    /// 1:20,000 scale equivalent
    Nmas1, // 0.3048m (1 ft) at 90% confidence
    /// 1:24,000 scale equivalent
    Nmas2, // 0.6096m (2 ft) at 90% confidence
}

impl NmasClass {
    pub fn rmse_z_90(&self) -> f64 {
        match self {
            NmasClass::Nmas1 => 0.3048,
            NmasClass::Nmas2 => 0.6096,
        }
    }

    pub fn rmse_z(&self) -> f64 {
        // Convert 90% confidence to 1-sigma (68%)
        // For normal distribution: 90% = 1.645 sigma
        self.rmse_z_90() / 1.645
    }
}

/// ISPRS (International Society for Photogrammetry and Remote Sensing) standards
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IsprsQuality {
    /// Very high accuracy (engineering survey)
    VeryHigh,
    /// High accuracy (mapping)
    High,
    /// Medium accuracy (GIS)
    Medium,
    /// Low accuracy (reconnaissance)
    Low,
}

impl std::fmt::Display for IsprsQuality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IsprsQuality::VeryHigh => write!(f, "Very High"),
            IsprsQuality::High => write!(f, "High"),
            IsprsQuality::Medium => write!(f, "Medium"),
            IsprsQuality::Low => write!(f, "Low"),
        }
    }
}

impl IsprsQuality {
    pub fn vertical_rmse(&self) -> f64 {
        match self {
            IsprsQuality::VeryHigh => 0.02,
            IsprsQuality::High => 0.05,
            IsprsQuality::Medium => 0.15,
            IsprsQuality::Low => 0.50,
        }
    }

    pub fn horizontal_rmse(&self) -> f64 {
        match self {
            IsprsQuality::VeryHigh => 0.03,
            IsprsQuality::High => 0.08,
            IsprsQuality::Medium => 0.25,
            IsprsQuality::Low => 1.00,
        }
    }
}

/// ISO 19157 Data Quality Elements
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Iso19157Measure {
    /// Absolute external positional accuracy
    AbsoluteExternalPositionalAccuracy,
    /// Relative internal positional accuracy
    RelativeInternalPositionalAccuracy,
    /// Gridded data positional accuracy
    GriddedDataPositionalAccuracy,
    /// Absolute or external completeness
    CompletenessCommission,
    /// Completeness omission
    CompletenessOmission,
    /// Conceptual consistency
    ConceptualConsistency,
    /// Domain consistency
    DomainConsistency,
    /// Format consistency
    FormatConsistency,
    /// Topological consistency
    TopologicalConsistency,
}

/// Accuracy assessment result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccuracyAssessment {
    pub standard: AccuracyStandard,
    pub vertical: VerticalAccuracy,
    pub horizontal: Option<HorizontalAccuracy>,
    pub overall_class: Option<AsprsClass>,
    pub meets_project_spec: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalAccuracy {
    pub rmse_z: f64,
    pub mean_error: f64,
    pub std_dev: f64,
    pub nssda_95: f64, // NSSDA 95% confidence
    pub asprs_class: AsprsClass,
    pub nmas_class: Option<NmasClass>,
    pub isprs_quality: IsprsQuality,
    pub sample_count: usize,
    pub tolerance: f64,
    pub passes: bool,
}

impl VerticalAccuracy {
    pub fn from_errors(errors: &[f64], tolerance: f64) -> Result<Self, crate::rmse::RmseError> {
        if errors.is_empty() {
            return Err(crate::rmse::RmseError::InsufficientData(1, 0));
        }

        let rmse_result = crate::rmse::RmseResult::new(QualityCategory::Vertical, errors, tolerance)?;

        // NSSDA 95% = 1.96 * RMSE (for normal distribution)
        let nssda_95 = 1.96 * rmse_result.rmse;

        let asprs_class = AsprsClass::classify_vertical(rmse_result.rmse);
        let nmas_class = if rmse_result.rmse <= NmasClass::Nmas1.rmse_z() {
            Some(NmasClass::Nmas1)
        } else if rmse_result.rmse <= NmasClass::Nmas2.rmse_z() {
            Some(NmasClass::Nmas2)
        } else {
            None
        };

        let isprs_quality = if rmse_result.rmse <= IsprsQuality::VeryHigh.vertical_rmse() {
            IsprsQuality::VeryHigh
        } else if rmse_result.rmse <= IsprsQuality::High.vertical_rmse() {
            IsprsQuality::High
        } else if rmse_result.rmse <= IsprsQuality::Medium.vertical_rmse() {
            IsprsQuality::Medium
        } else {
            IsprsQuality::Low
        };

        Ok(Self {
            rmse_z: rmse_result.rmse,
            mean_error: rmse_result.mean_error,
            std_dev: rmse_result.std_dev,
            nssda_95,
            asprs_class,
            nmas_class,
            isprs_quality,
            sample_count: rmse_result.sample_count,
            tolerance,
            passes: rmse_result.passes,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HorizontalAccuracy {
    pub rmse_xy: f64,
    pub rmse_x: f64,
    pub rmse_y: f64,
    pub mean_error_x: f64,
    pub mean_error_y: f64,
    pub nssda_95: f64,
    pub asprs_class: AsprsClass,
    pub sample_count: usize,
    pub tolerance: f64,
    pub passes: bool,
}

impl HorizontalAccuracy {
    pub fn from_errors(x_errors: &[f64], y_errors: &[f64], tolerance: f64) -> Result<Self, crate::rmse::RmseError> {
        if x_errors.is_empty() || y_errors.is_empty() || x_errors.len() != y_errors.len() {
            return Err(crate::rmse::RmseError::InsufficientData(x_errors.len().max(y_errors.len()), x_errors.len()));
        }

        let xy_errors: Vec<f64> = x_errors.iter()
            .zip(y_errors.iter())
            .map(|(x, y)| (x * x + y * y).sqrt())
            .collect();

        let rmse_result = crate::rmse::RmseResult::new(QualityCategory::Horizontal, &xy_errors, tolerance)?;

        let x_result = crate::rmse::RmseResult::new(QualityCategory::Horizontal, x_errors, tolerance)?;
        let y_result = crate::rmse::RmseResult::new(QualityCategory::Horizontal, y_errors, tolerance)?;

        // NSSDA (FGDC-STD-007.3): 2.4477 times the RMSE of one axis, which is 1.7308 times the
        // radial RMSE when both axes are alike
        let nssda_95 = 1.7308 * rmse_result.rmse;

        let asprs_class = AsprsClass::classify_horizontal(rmse_result.rmse);

        Ok(Self {
            rmse_xy: rmse_result.rmse,
            rmse_x: x_result.rmse,
            rmse_y: y_result.rmse,
            mean_error_x: x_result.mean_error,
            mean_error_y: y_result.mean_error,
            nssda_95,
            asprs_class,
            sample_count: rmse_result.sample_count,
            tolerance,
            passes: rmse_result.passes,
        })
    }
}

/// Accuracy compliance matrix
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComplianceMatrix {
    pub project_name: String,
    pub assessment_date: chrono::DateTime<chrono::Utc>,
    pub standards_checked: Vec<AccuracyStandard>,
    pub results: HashMap<AccuracyStandard, StandardCompliance>,
    pub overall_compliant: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandardCompliance {
    pub standard: AccuracyStandard,
    pub vertical_compliant: bool,
    /// None: horizontal accuracy was not measured.
    pub horizontal_compliant: Option<bool>,
    pub vertical_class: String,
    pub horizontal_class: String,
    pub margin_vertical: f64, // Positive = exceeds requirement
    pub margin_horizontal: Option<f64>,
    pub notes: Vec<String>,
}

impl ComplianceMatrix {
    pub fn evaluate(
        project_name: String,
        vertical_accuracy: &VerticalAccuracy,
        horizontal_accuracy: Option<&HorizontalAccuracy>,
        project_tolerance_h: f64,
        project_tolerance_v: f64,
    ) -> Self {
        let standards = vec![
            AccuracyStandard::ASPRS,
            AccuracyStandard::NMAS,
            AccuracyStandard::USGS,
        ];

        let mut results = HashMap::new();

        for standard in &standards {
            let (v_compliant, v_class, v_margin) = match standard {
                AccuracyStandard::ASPRS => {
                    let margin = project_tolerance_v - vertical_accuracy.rmse_z;
                    (vertical_accuracy.passes, format!("{:?}", vertical_accuracy.asprs_class), margin)
                }
                AccuracyStandard::NMAS => {
                    if let Some(nmas) = &vertical_accuracy.nmas_class {
                        let margin = project_tolerance_v - vertical_accuracy.rmse_z;
                        (vertical_accuracy.passes, format!("{:?}", nmas), margin)
                    } else {
                        (false, "None".to_string(), -vertical_accuracy.rmse_z)
                    }
                }
                _ => (vertical_accuracy.passes, "Project".to_string(), project_tolerance_v - vertical_accuracy.rmse_z),
            };

            let h_compliant = horizontal_accuracy.map(|h| h.passes);
            let h_margin = horizontal_accuracy.map(|h| project_tolerance_h - h.rmse_xy);
            let h_class = match (horizontal_accuracy, standard) {
                (None, _) => "Not measured".to_string(),
                (Some(h), AccuracyStandard::ASPRS) => format!("{:?}", h.asprs_class),
                _ => "Project".to_string(),
            };

            results.insert(*standard, StandardCompliance {
                standard: *standard,
                vertical_compliant: v_compliant,
                horizontal_compliant: h_compliant,
                vertical_class: v_class,
                horizontal_class: h_class,
                margin_vertical: v_margin,
                margin_horizontal: h_margin,
                notes: Vec::new(),
            });
        }

        let overall_compliant = results.values().all(|r| r.vertical_compliant && r.horizontal_compliant != Some(false));

        Self {
            project_name,
            assessment_date: chrono::Utc::now(),
            standards_checked: standards,
            results,
            overall_compliant,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_asprs_classification() {
        assert_eq!(AsprsClass::classify_vertical(0.03), AsprsClass::Class1);
        assert_eq!(AsprsClass::classify_vertical(0.08), AsprsClass::Class2);
        assert_eq!(AsprsClass::classify_vertical(0.15), AsprsClass::Class3);
        assert_eq!(AsprsClass::classify_vertical(0.25), AsprsClass::Class4);
        assert_eq!(AsprsClass::classify_vertical(0.40), AsprsClass::Class5);
        assert_eq!(AsprsClass::classify_vertical(0.80), AsprsClass::Class6);
        assert_eq!(AsprsClass::classify_vertical(1.50), AsprsClass::Class7);
        assert_eq!(AsprsClass::classify_vertical(3.00), AsprsClass::Class8);
        assert_eq!(AsprsClass::classify_vertical(8.00), AsprsClass::Class9);
    }

    #[test]
    fn test_vertical_accuracy() {
        let errors = vec![0.01, 0.02, 0.015, 0.03, 0.025];
        let acc = VerticalAccuracy::from_errors(&errors, 0.05).unwrap();

        assert!(acc.passes);
        assert_eq!(acc.asprs_class, AsprsClass::Class1); // ~0.022 RMSE -> Class 1 (<= 0.05)
        assert!(acc.nssda_95 > 0.0);
    }

    #[test]
    fn test_horizontal_accuracy() {
        let x_errors = vec![0.01, 0.02, 0.015];
        let y_errors = vec![0.02, 0.025, 0.03];
        let acc = HorizontalAccuracy::from_errors(&x_errors, &y_errors, 0.05).unwrap();

        assert!(acc.passes);
        // both axes alike: 2.4477 times the RMSE of one
        let one = HorizontalAccuracy::from_errors(&[0.1, -0.1], &[0.1, -0.1], 0.2).unwrap();
        assert!((one.nssda_95 - 0.24477).abs() < 1e-5);
    }

    #[test]
    fn test_compliance_matrix() {
        let v_errors = vec![0.02, 0.03, 0.025];
        let h_x = vec![0.01, 0.02];
        let h_y = vec![0.015, 0.025];

        let v_acc = VerticalAccuracy::from_errors(&v_errors, 0.05).unwrap();
        let h_acc = HorizontalAccuracy::from_errors(&h_x, &h_y, 0.05).unwrap();

        let matrix = ComplianceMatrix::evaluate(
            "Test Project".to_string(),
            &v_acc,
            Some(&h_acc),
            0.05,
            0.10,
        );

        assert!(matrix.overall_compliant);
        assert!(matrix.results.contains_key(&AccuracyStandard::ASPRS));
    }
}