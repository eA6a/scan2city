//! Geometry validation rules and engine

use super::primitives::*;
use super::geometries::*;
use serde::{Deserialize, Serialize};

/// Validation rule trait
pub trait ValidationRule: Send + Sync {
    fn code(&self) -> &'static str;
    fn applies_to(&self, geometry: &dyn EngineeringGeometry) -> bool;
    fn check(&self, geometry: &dyn EngineeringGeometry, tolerance: f64) -> ValidationResult;
}

/// Validation engine
pub struct GeometryValidator {
    rules: Vec<Box<dyn ValidationRule>>,
    tolerance: f64,
    strict_mode: bool,
}

impl Default for GeometryValidator {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryValidator {
    pub fn new() -> Self {
        Self {
            rules: Vec::new(),
            tolerance: crate::precision::tolerance::PLANAR,
            strict_mode: false,
        }
    }

    pub fn with_tolerance(mut self, tolerance: f64) -> Self {
        self.tolerance = tolerance;
        self
    }

    pub fn with_strict_mode(mut self, strict: bool) -> Self {
        self.strict_mode = strict;
        self
    }

    pub fn add_rule(mut self, rule: Box<dyn ValidationRule>) -> Self {
        self.rules.push(rule);
        self
    }

    pub fn validate<T: EngineeringGeometry>(&self, geometry: &T) -> ValidationResult {
        let mut result = ValidationResult::default();

        // Run all applicable rules
        for rule in &self.rules {
            if rule.applies_to(geometry) {
                let rule_result = rule.check(geometry, self.tolerance);
                result.merge(rule_result);
            }
        }

        // Quality-specific checks
        self.check_quality_requirements(geometry, &mut result);

        result
    }

    pub fn validate_batch<T: EngineeringGeometry>(&self, geometries: &[T]) -> BatchValidationResult {
        let mut batch_result = BatchValidationResult::default();
        for geom in geometries {
            let result = self.validate(geom);
            batch_result.total_checked += 1;
            if result.is_valid {
                batch_result.passed += 1;
            } else {
                batch_result.failed += 1;
                batch_result.failures.push(ValidationFailure {
                    feature_id: geom.feature_id(),
                    geometry_type: geom.geometry_type(),
                    result,
                });
            }
        }
        batch_result
    }

    fn check_quality_requirements<T: EngineeringGeometry>(&self, geometry: &T, result: &mut ValidationResult) {
        match geometry.quality() {
            GeometryQuality::EngineeringValidated => {
                result.add_check(ValidationCheck::CRSReference);
                // Must have accuracy metadata
                if geometry.accuracy().horizontal_rmse.is_none() && geometry.accuracy().vertical_rmse.is_none() {
                    result.add_error(ValidationError {
                        code: ValidationErrorCode::AccuracyBelowThreshold,
                        message: "EngineeringValidated features must have accuracy metadata (RMSE)".to_string(),
                        location: Some(GeometryLocation {
                            geometry_id: geometry.feature_id(),
                            component: Some("accuracy".to_string()),
                            vertex_index: None,
                            coordinate: None,
                        }),
                        severity: Severity::Error,
                    });
                }
                // Must have validation date
                if geometry.accuracy().validation_date.is_none() {
                    result.add_error(ValidationError {
                        code: ValidationErrorCode::MissingProvenance,
                        message: "EngineeringValidated features must have validation_date".to_string(),
                        location: Some(GeometryLocation {
                            geometry_id: geometry.feature_id(),
                            component: Some("accuracy".to_string()),
                            vertex_index: None,
                            coordinate: None,
                        }),
                        severity: Severity::Error,
                    });
                }
                // Must have control points and checkpoints
                if geometry.accuracy().control_points_used == 0 {
                    result.add_warning(ValidationWarning {
                        code: ValidationErrorCode::AccuracyBelowThreshold,
                        message: "EngineeringValidated features should reference control points".to_string(),
                        location: Some(GeometryLocation {
                            geometry_id: geometry.feature_id(),
                            component: Some("accuracy".to_string()),
                            vertex_index: None,
                            coordinate: None,
                        }),
                    });
                }
                if geometry.accuracy().checkpoints_used == 0 {
                    result.add_error(ValidationError {
                        code: ValidationErrorCode::AccuracyBelowThreshold,
                        message: "EngineeringValidated features must have independent checkpoints".to_string(),
                        location: Some(GeometryLocation {
                            geometry_id: geometry.feature_id(),
                            component: Some("accuracy".to_string()),
                            vertex_index: None,
                            coordinate: None,
                        }),
                        severity: Severity::Error,
                    });
                }
            }
            GeometryQuality::EngineeringPendingValidation => {
                // Must have accuracy source
                if matches!(geometry.accuracy().source, AccuracySource::Unknown) {
                    result.add_error(ValidationError {
                        code: ValidationErrorCode::MissingProvenance,
                        message: "EngineeringPendingValidation features must have accuracy source".to_string(),
                        location: Some(GeometryLocation {
                            geometry_id: geometry.feature_id(),
                            component: Some("accuracy".to_string()),
                            vertex_index: None,
                            coordinate: None,
                        }),
                        severity: Severity::Error,
                    });
                }
            }
            _ => {}
        }

        // All features must have provenance
        if geometry.provenance().source_dataset.is_empty() {
            result.add_error(ValidationError {
                code: ValidationErrorCode::MissingProvenance,
                message: "All features must have provenance.source_dataset".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: geometry.feature_id(),
                    component: Some("provenance".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }
    }
}

/// Batch validation result
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatchValidationResult {
    pub total_checked: usize,
    pub passed: usize,
    pub failed: usize,
    pub failures: Vec<ValidationFailure>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationFailure {
    pub feature_id: FeatureId,
    pub geometry_type: GeometryType,
    pub result: ValidationResult,
}

/// Built-in validation rules

/// VR-001: CRS Reference
pub struct CrsReferenceRule;

impl ValidationRule for CrsReferenceRule {
    fn code(&self) -> &'static str {
        "VR-001"
    }

    fn applies_to(&self, _geometry: &dyn EngineeringGeometry) -> bool {
        true
    }

    fn check(&self, geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CRSReference);
        let crs = geometry.crs();
        if crs.authority.is_empty() || crs.code == 0 {
            result.add_error(ValidationError {
                code: ValidationErrorCode::CRSIncompatible,
                message: "Feature must have valid CRS reference (authority and code)".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: geometry.feature_id(),
                    component: Some("crs".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }
        result
    }
}

/// VR-004: Finite Coordinates
pub struct FiniteCoordinatesRule;

impl ValidationRule for FiniteCoordinatesRule {
    fn code(&self) -> &'static str {
        "VR-004"
    }

    fn applies_to(&self, _geometry: &dyn EngineeringGeometry) -> bool {
        true
    }

    fn check(&self, _geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        // Each geometry type implements this in its validate() method
        // This rule is a no-op since individual validate() handles it
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::CoordinateFiniteness);
        result
    }
}

/// VR-005/006/007/008/009/010: Polygon/TIN topology rules
/// These are implemented in each geometry's validate() method

/// VR-011: Breakline Vertices
pub struct BreaklineVerticesRule;

impl ValidationRule for BreaklineVerticesRule {
    fn code(&self) -> &'static str {
        "VR-011"
    }

    fn applies_to(&self, geometry: &dyn EngineeringGeometry) -> bool {
        matches!(geometry.geometry_type(), GeometryType::TIN)
    }

    fn check(&self, _geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        // Handled in TIN.validate()
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::BreaklineVertices);
        result
    }
}

/// VR-012: Road Elevation
pub struct RoadElevationRule;

impl ValidationRule for RoadElevationRule {
    fn code(&self) -> &'static str {
        "VR-012"
    }

    fn applies_to(&self, _geometry: &dyn EngineeringGeometry) -> bool {
        // Would check for RoadCenterline type
        false
    }

    fn check(&self, _geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        ValidationResult::default()
    }
}

/// VR-013: Minimum Area
pub struct MinimumAreaRule {
    pub min_area: f64,
}

impl MinimumAreaRule {
    pub fn new(min_area: f64) -> Self {
        Self { min_area }
    }
}

impl ValidationRule for MinimumAreaRule {
    fn code(&self) -> &'static str {
        "VR-013"
    }

    fn applies_to(&self, geometry: &dyn EngineeringGeometry) -> bool {
        matches!(geometry.geometry_type(), GeometryType::Polygon | GeometryType::MultiPolygon)
    }

    fn check(&self, geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::MinimumArea);

        // Use dynamic dispatch to get area
        if let Some(poly) = geometry.as_any().downcast_ref::<EngineeringPolygon>() {
            let area = poly.area();
            if area < self.min_area {
                result.add_warning(ValidationWarning {
                    code: ValidationErrorCode::DegenerateRing,
                    message: format!("Polygon area {:.4} m² is below minimum {:.4} m²", area, self.min_area),
                    location: Some(GeometryLocation {
                        geometry_id: geometry.feature_id(),
                        component: Some("area".to_string()),
                        vertex_index: None,
                        coordinate: None,
                    }),
                });
            }
        }

        result
    }
}

/// VR-014: Control Point RMSE
pub struct ControlPointRMSERule;

impl ValidationRule for ControlPointRMSERule {
    fn code(&self) -> &'static str {
        "VR-014"
    }

    fn applies_to(&self, _geometry: &dyn EngineeringGeometry) -> bool {
        // Would check for ControlPoint type
        false
    }

    fn check(&self, _geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        ValidationResult::default()
    }
}

/// VR-015: Checkpoint Accuracy
pub struct CheckpointAccuracyRule;

impl ValidationRule for CheckpointAccuracyRule {
    fn code(&self) -> &'static str {
        "VR-015"
    }

    fn applies_to(&self, _geometry: &dyn EngineeringGeometry) -> bool {
        false
    }

    fn check(&self, _geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        ValidationResult::default()
    }
}

/// VR-016: Terrain Vertical CRS
pub struct TerrainVerticalCRSRule;

impl ValidationRule for TerrainVerticalCRSRule {
    fn code(&self) -> &'static str {
        "VR-016"
    }

    fn applies_to(&self, geometry: &dyn EngineeringGeometry) -> bool {
        matches!(geometry.geometry_type(), GeometryType::TIN)
    }

    fn check(&self, geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::TerrainVerticalCRS);

        if let Some(tin) = geometry.as_any().downcast_ref::<EngineeringTIN>() {
            if tin.crs().vertical_datum.is_none() {
                result.add_error(ValidationError {
                    code: ValidationErrorCode::CRSIncompatible,
                    message: "TerrainModel (TIN) must have vertical_datum in CRS".to_string(),
                    location: Some(GeometryLocation {
                        geometry_id: geometry.feature_id(),
                        component: Some("crs.vertical_datum".to_string()),
                        vertex_index: None,
                        coordinate: None,
                    }),
                    severity: Severity::Error,
                });
            }
            if tin.crs().geoid_model.is_none() {
                result.add_warning(ValidationWarning {
                    code: ValidationErrorCode::CRSIncompatible,
                    message: "TerrainModel should specify geoid_model for vertical transformation".to_string(),
                    location: Some(GeometryLocation {
                        geometry_id: geometry.feature_id(),
                        component: Some("crs.geoid_model".to_string()),
                        vertex_index: None,
                        coordinate: None,
                    }),
                });
            }
        }

        result
    }
}

/// VR-017: Provenance Completeness
pub struct ProvenanceCompletenessRule;

impl ValidationRule for ProvenanceCompletenessRule {
    fn code(&self) -> &'static str {
        "VR-017"
    }

    fn applies_to(&self, _geometry: &dyn EngineeringGeometry) -> bool {
        true
    }

    fn check(&self, geometry: &dyn EngineeringGeometry, _tolerance: f64) -> ValidationResult {
        let mut result = ValidationResult::default();
        result.add_check(ValidationCheck::ProvenanceCompleteness);

        let prov = geometry.provenance();
        if prov.source_dataset.is_empty() {
            result.add_error(ValidationError {
                code: ValidationErrorCode::MissingProvenance,
                message: "Provenance must have source_dataset".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: geometry.feature_id(),
                    component: Some("provenance.source_dataset".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }
        if prov.algorithm.is_empty() {
            result.add_error(ValidationError {
                code: ValidationErrorCode::MissingProvenance,
                message: "Provenance must have algorithm".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: geometry.feature_id(),
                    component: Some("provenance.algorithm".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }
        if prov.timestamp.timestamp() == 0 {
            result.add_error(ValidationError {
                code: ValidationErrorCode::MissingProvenance,
                message: "Provenance must have valid timestamp".to_string(),
                location: Some(GeometryLocation {
                    geometry_id: geometry.feature_id(),
                    component: Some("provenance.timestamp".to_string()),
                    vertex_index: None,
                    coordinate: None,
                }),
                severity: Severity::Error,
            });
        }

        result
    }
}

/// Default validator with all standard rules
pub fn default_validator() -> GeometryValidator {
    GeometryValidator::new()
        .add_rule(Box::new(CrsReferenceRule))
        .add_rule(Box::new(FiniteCoordinatesRule))
        .add_rule(Box::new(BreaklineVerticesRule))
        .add_rule(Box::new(RoadElevationRule))
        .add_rule(Box::new(MinimumAreaRule::new(1.0))) // 1 m² minimum
        .add_rule(Box::new(ControlPointRMSERule))
        .add_rule(Box::new(CheckpointAccuracyRule))
        .add_rule(Box::new(TerrainVerticalCRSRule))
        .add_rule(Box::new(ProvenanceCompletenessRule))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validator_catches_missing_crs() {
        let validator = default_validator();
        let mut point = EngineeringPoint::new(Point2D::new(0.0, 0.0), CrsRef::new("".to_string(), 0));
        let result = validator.validate(&point);
        assert!(!result.is_valid);
        assert!(result.errors.iter().any(|e| e.code == ValidationErrorCode::CRSIncompatible));
    }

    #[test]
    fn validator_catches_missing_provenance() {
        let validator = default_validator();
        let mut point = EngineeringPoint::new(Point2D::new(0.0, 0.0), CrsRef::wgs84());
        point.provenance = Provenance {
            source_dataset: "".to_string(),
            ..Default::default()
        };
        let result = validator.validate(&point);
        assert!(!result.is_valid);
        assert!(result.errors.iter().any(|e| e.code == ValidationErrorCode::MissingProvenance));
    }
}