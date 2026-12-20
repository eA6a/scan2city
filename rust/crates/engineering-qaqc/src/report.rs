//! QA/QC validation report generation

use crate::primitives::*;
use crate::checkpoint::*;
use crate::accuracy::*;
use engineering_geometry::primitives::{FeatureId};
use engineering_spatial::primitives::{Point3D};
use engineering_spatial::crs::CrsRef;
use engineering_spatial::control::{CheckPoint, CheckPointSource, AccuracyMetadata};
use engineering_terrain::surface::EngineeringGrid;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

/// Report generation errors
#[derive(Debug, Error)]
pub enum ReportError {
    #[error("Template not found: {0}")]
    TemplateNotFound(String),
    #[error("Data validation failed: {0}")]
    DataValidation(String),
    #[error("Output format not supported: {0}")]
    UnsupportedFormat(String),
    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
    #[error("Checkpoint validation error: {0}")]
    CheckpointError(#[from] crate::checkpoint::CheckpointError),
    #[error("RMSE computation error: {0}")]
    RmseError(#[from] crate::rmse::RmseError),
    #[error("JSON serialization error: {0}")]
    JsonError(#[from] serde_json::Error),
}

/// Report output format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReportFormat {
    /// JSON format
    Json,
    /// HTML format
    Html,
    /// PDF format (requires external tool)
    Pdf,
    /// Markdown format
    Markdown,
    /// XML format (LandXML compatible)
    LandXml,
}

/// Validation report
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub header: ReportHeader,
    pub project_info: ProjectInfo,
    pub executive_summary: ExecutiveSummary,
    pub vertical_accuracy: VerticalAccuracy,
    /// None: checkpoints against a surface do not measure it.
    pub horizontal_accuracy: Option<HorizontalAccuracy>,
    pub checkpoint_validation: CheckpointNetworkValidation,
    pub distribution_analysis: Option<CheckpointDistributionAnalysis>,
    pub compliance_matrix: ComplianceMatrix,
    pub findings: Vec<Finding>,
    pub recommendations: Vec<Recommendation>,
    pub appendices: Vec<Appendix>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportHeader {
    pub report_id: FeatureId,
    pub title: String,
    pub version: String,
    pub date: chrono::DateTime<chrono::Utc>,
    pub author: String,
    pub organization: String,
    pub classification: ReportClassification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReportClassification {
    Public,
    Internal,
    Confidential,
    Restricted,
}

impl std::fmt::Display for ReportClassification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReportClassification::Public => write!(f, "Public"),
            ReportClassification::Internal => write!(f, "Internal"),
            ReportClassification::Confidential => write!(f, "Confidential"),
            ReportClassification::Restricted => write!(f, "Restricted"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub project_id: FeatureId,
    pub project_name: String,
    pub location: String,
    pub coordinate_system: String,
    pub vertical_datum: String,
    pub geoid_model: String,
    pub epoch: f64,
    pub survey_date: chrono::DateTime<chrono::Utc>,
    pub processing_date: chrono::DateTime<chrono::Utc>,
    pub survey_method: Vec<String>,
    pub equipment: Vec<EquipmentInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EquipmentInfo {
    pub type_name: String,
    pub manufacturer: String,
    pub model: String,
    pub serial_number: String,
    pub calibration_date: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutiveSummary {
    pub project_name: String,
    pub overall_result: OverallResult,
    pub vertical_rmse: f64,
    pub horizontal_rmse: Option<f64>,
    pub checkpoints_tested: usize,
    pub checkpoints_passed: usize,
    pub key_findings: Vec<String>,
    pub compliance_status: ComplianceStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverallResult {
    Pass,
    ConditionalPass,
    Fail,
}

impl std::fmt::Display for OverallResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OverallResult::Pass => write!(f, "Pass"),
            OverallResult::ConditionalPass => write!(f, "Conditional Pass"),
            OverallResult::Fail => write!(f, "Fail"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComplianceStatus {
    FullyCompliant,
    PartiallyCompliant,
    NonCompliant,
}

impl std::fmt::Display for ComplianceStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ComplianceStatus::FullyCompliant => write!(f, "Fully Compliant"),
            ComplianceStatus::PartiallyCompliant => write!(f, "Partially Compliant"),
            ComplianceStatus::NonCompliant => write!(f, "Non-Compliant"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    pub id: FeatureId,
    pub priority: RecommendationPriority,
    pub category: QualityCategory,
    pub description: String,
    pub rationale: String,
    pub responsible_party: String,
    pub due_date: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecommendationPriority {
    Critical,
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Appendix {
    pub label: String,
    pub title: String,
    pub content: String,
    pub tables: Vec<TableData>,
    pub figures: Vec<FigureData>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableData {
    pub caption: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FigureData {
    pub caption: String,
    pub data_type: FigureType,
    pub data: serde_json::Value, // Plotly, Vega, or image reference
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FigureType {
    Histogram,
    ScatterPlot,
    Map,
    Profile,
    CrossSection,
    Heatmap,
}

impl ValidationReport {
    pub fn generate(
        project_info: ProjectInfo,
        checkpoints: &[CheckPoint],
        reference_dtm: Option<&EngineeringGrid>,
        reference_tin: Option<&engineering_terrain::tin::EngineeringTIN>,
        // dx and dy, metres, of points identifiable in the data, when any were surveyed
        horizontal_errors: Option<(&[f64], &[f64])>,
        // needed for the distribution analysis
        project_boundary: Option<&[engineering_spatial::primitives::Point3D]>,
        config: &QaQcConfig,
    ) -> Result<Self, ReportError> {
        // Validate checkpoints
        let checkpoint_validation = CheckpointNetworkValidation::validate(
            checkpoints,
            reference_dtm,
            reference_tin,
            config,
        )?;

        // Compute accuracy; fails when the surface covers no checkpoint
        let vertical_accuracy = VerticalAccuracy::from_errors(&checkpoint_validation.vertical_errors, config.project_tolerance_vertical)?;
        let horizontal_accuracy = horizontal_errors.map(|(x, y)| HorizontalAccuracy::from_errors(x, y, config.project_tolerance_horizontal)).transpose()?;

        // Clone for later use in appendices
        let vertical_accuracy_clone = vertical_accuracy.clone();
        let horizontal_accuracy_clone = horizontal_accuracy.clone();
        let findings_clone = checkpoint_validation.findings.clone();
        let vertical_errors = checkpoint_validation.vertical_errors.clone();

        // Distribution analysis
        let distribution_analysis = match project_boundary {
            Some(boundary) if checkpoints.len() >= 3 => Some(CheckpointDistributionAnalysis::analyze(checkpoints, boundary)?),
            _ => None,
        };

        // Compliance matrix
        let compliance_matrix = ComplianceMatrix::evaluate(
            project_info.project_name.clone(),
            &vertical_accuracy,
            horizontal_accuracy.as_ref(),
            config.project_tolerance_horizontal,
            config.project_tolerance_vertical,
        );

        // Generate findings from checkpoint validation
        let mut findings = checkpoint_validation.findings.clone();

        // Add accuracy findings
        if !vertical_accuracy.passes {
            findings.push(Finding {
                id: engineering_geometry::primitives::FeatureId::new(),
                severity: ValidationSeverity::Fail,
                category: QualityCategory::Vertical,
                description: format!("Vertical RMSE ({:.3}m) exceeds project tolerance ({:.3}m)",
                    vertical_accuracy.rmse_z, config.project_tolerance_vertical),
                location: None,
                measured_value: vertical_accuracy.rmse_z,
                expected_value: 0.0,
                tolerance: config.project_tolerance_vertical,
                recommendation: "Review vertical control methodology or re-survey".to_string(),
            });
        }

        if let Some(horizontal_accuracy) = horizontal_accuracy.as_ref().filter(|h| !h.passes) {
            findings.push(Finding {
                id: engineering_geometry::primitives::FeatureId::new(),
                severity: ValidationSeverity::Fail,
                category: QualityCategory::Horizontal,
                description: format!("Horizontal RMSE ({:.3}m) exceeds project tolerance ({:.3}m)",
                    horizontal_accuracy.rmse_xy, config.project_tolerance_horizontal),
                location: None,
                measured_value: horizontal_accuracy.rmse_xy,
                expected_value: 0.0,
                tolerance: config.project_tolerance_horizontal,
                recommendation: "Review horizontal control methodology".to_string(),
            });
        }

        // Generate recommendations
        let recommendations = Self::generate_recommendations(&vertical_accuracy, horizontal_accuracy.as_ref());

        // Overall result
        // the accuracy decides; single checkpoints beyond tolerance are a condition
        let accurate = vertical_accuracy.passes && horizontal_accuracy.as_ref().map_or(true, |h| h.passes);
        let overall_result = if !accurate {
            OverallResult::Fail
        } else if findings.iter().any(|f| matches!(f.severity, ValidationSeverity::Fail | ValidationSeverity::Critical)) {
            OverallResult::ConditionalPass
        } else {
            OverallResult::Pass
        };

        // Executive summary
        let executive_summary = ExecutiveSummary {
            project_name: project_info.project_name.clone(),
            overall_result,
            vertical_rmse: vertical_accuracy.rmse_z,
            horizontal_rmse: horizontal_accuracy.as_ref().map(|h| h.rmse_xy),
            checkpoints_tested: checkpoints.len(),
            checkpoints_passed: checkpoint_validation.by_source.values().map(|s| s.pass_count).sum(),
            key_findings: findings.iter().map(|f| f.description.clone()).collect(),
            compliance_status: if compliance_matrix.overall_compliant {
                ComplianceStatus::FullyCompliant
            } else if compliance_matrix.results.values().any(|r| r.vertical_compliant && r.horizontal_compliant != Some(false)) {
                ComplianceStatus::PartiallyCompliant
            } else {
                ComplianceStatus::NonCompliant
            },
        };

        Ok(Self {
            header: ReportHeader {
                report_id: engineering_geometry::primitives::FeatureId::new(),
                title: format!("QA/QC Validation Report - {}", project_info.project_name),
                version: "1.0".to_string(),
                date: chrono::Utc::now(),
                author: "Engineering QA/QC System".to_string(),
                organization: "Engineering Department".to_string(),
                classification: ReportClassification::Internal,
            },
            project_info,
            executive_summary,
            vertical_accuracy,
            horizontal_accuracy,
            checkpoint_validation,
            distribution_analysis,
            compliance_matrix,
            findings,
            recommendations,
            appendices: Self::generate_appendices(&vertical_accuracy_clone, horizontal_accuracy_clone.as_ref(), &findings_clone, &vertical_errors),
        })
    }

    fn generate_recommendations(
        v_acc: &VerticalAccuracy,
        h_acc: Option<&HorizontalAccuracy>,
    ) -> Vec<Recommendation> {
        let mut recommendations = Vec::new();

        if !v_acc.passes {
            recommendations.push(Recommendation {
                id: FeatureId::new(),
                priority: RecommendationPriority::Critical,
                category: QualityCategory::Vertical,
                description: "Investigate the vertical errors".to_string(),
                rationale: format!("Vertical RMSE ({:.3}m) exceeds tolerance with mean error {:.3}m",
                    v_acc.rmse_z, v_acc.mean_error),
                responsible_party: "Survey Team Lead".to_string(),
                due_date: Some(chrono::Utc::now() + chrono::Duration::days(14)),
            });
        }

        if let Some(h_acc) = h_acc.filter(|h| !h.passes) {
            recommendations.push(Recommendation {
                id: FeatureId::new(),
                priority: RecommendationPriority::High,
                category: QualityCategory::Horizontal,
                description: "Review horizontal control network geometry".to_string(),
                rationale: format!("Horizontal RMSE ({:.3}m) exceeds tolerance", h_acc.rmse_xy),
                responsible_party: "Survey Team Lead".to_string(),
                due_date: Some(chrono::Utc::now() + chrono::Duration::days(21)),
            });
        }

        if v_acc.asprs_class != AsprsClass::Class1 && v_acc.asprs_class != AsprsClass::Class2 {
            recommendations.push(Recommendation {
                id: FeatureId::new(),
                priority: RecommendationPriority::Medium,
                category: QualityCategory::Vertical,
                description: "Consider upgrading survey methodology for higher accuracy class".to_string(),
                rationale: format!("Current ASPRS Class: {:?}, target: Class 1 or 2", v_acc.asprs_class),
                responsible_party: "Project Manager".to_string(),
                due_date: Some(chrono::Utc::now() + chrono::Duration::days(60)),
            });
        }

        recommendations
    }

    fn generate_appendices(
        v_acc: &VerticalAccuracy,
        h_acc: Option<&HorizontalAccuracy>,
        findings: &[Finding],
        vertical_errors: &[f64],
    ) -> Vec<Appendix> {
        let mut appendices = Vec::new();

        // Appendix A: Statistical Tables
        appendices.push(Appendix {
            label: "A".to_string(),
            title: "Statistical Summary Tables".to_string(),
            content: "Detailed statistical analysis of vertical and horizontal errors".to_string(),
            tables: std::iter::once(
                TableData {
                    caption: "Vertical Accuracy Statistics".to_string(),
                    headers: vec!["Metric".to_string(), "Value".to_string(), "Unit".to_string()],
                    rows: vec![
                        vec!["RMSE".to_string(), format!("{:.4}", v_acc.rmse_z), "m".to_string()],
                        vec!["Mean Error".to_string(), format!("{:.4}", v_acc.mean_error), "m".to_string()],
                        vec!["Std Dev".to_string(), format!("{:.4}", v_acc.std_dev), "m".to_string()],
                        vec!["NSSDA 95%".to_string(), format!("{:.4}", v_acc.nssda_95), "m".to_string()],
                        vec!["ASPRS Class".to_string(), format!("{:?}", v_acc.asprs_class), "".to_string()],
                        vec!["Sample Count".to_string(), v_acc.sample_count.to_string(), "".to_string()],
                    ],
                }).chain(h_acc.map(|h_acc|
                TableData {
                    caption: "Horizontal Accuracy Statistics".to_string(),
                    headers: vec!["Metric".to_string(), "Value".to_string(), "Unit".to_string()],
                    rows: vec![
                        vec!["RMSE XY".to_string(), format!("{:.4}", h_acc.rmse_xy), "m".to_string()],
                        vec!["RMSE X".to_string(), format!("{:.4}", h_acc.rmse_x), "m".to_string()],
                        vec!["RMSE Y".to_string(), format!("{:.4}", h_acc.rmse_y), "m".to_string()],
                        vec!["NSSDA 95%".to_string(), format!("{:.4}", h_acc.nssda_95), "m".to_string()],
                        vec!["ASPRS Class".to_string(), format!("{:?}", h_acc.asprs_class), "".to_string()],
                        vec!["Sample Count".to_string(), h_acc.sample_count.to_string(), "".to_string()],
                    ],
                })).collect(),
            figures: vec![FigureData {
                caption: "Vertical errors, surface - checkpoint (m)".to_string(),
                data_type: FigureType::Histogram,
                data: serde_json::json!({ "type": "histogram", "x": vertical_errors }),
            }],
        });

        // Appendix B: Findings Detail
        if !findings.is_empty() {
            appendices.push(Appendix {
                label: "B".to_string(),
                title: "Detailed Findings".to_string(),
                content: "Complete list of validation findings with locations and recommendations".to_string(),
                tables: vec![
                    TableData {
                        caption: "Validation Findings".to_string(),
                        headers: vec!["ID".to_string(), "Severity".to_string(), "Category".to_string(),
                            "Description".to_string(), "Recommendation".to_string()],
                        rows: findings.iter().map(|f| vec![
                            f.id.to_string(),
                            format!("{:?}", f.severity),
                            format!("{:?}", f.category),
                            f.description.clone(),
                            f.recommendation.clone(),
                        ]).collect(),
                    },
                ],
                figures: Vec::new(),
            });
        }

        appendices
    }

    /// Export report to specified format
    pub fn export(&self, format: ReportFormat, output_path: &std::path::Path) -> Result<(), ReportError> {
        match format {
            ReportFormat::Json => {
                let json = serde_json::to_string_pretty(self)?;
                std::fs::write(output_path, json)?;
            }
            ReportFormat::Markdown => {
                let md = self.to_markdown();
                std::fs::write(output_path, md)?;
            }
            ReportFormat::Html => {
                let html = self.to_html();
                std::fs::write(output_path, html)?;
            }
            ReportFormat::Pdf => {
                return Err(ReportError::UnsupportedFormat(
                    "PDF generation requires external tool (pandoc/wkhtmltopdf)".to_string()
                ));
            }
            ReportFormat::LandXml => {
                let xml = self.to_landxml();
                std::fs::write(output_path, xml)?;
            }
        }
        Ok(())
    }

    fn to_markdown(&self) -> String {
        let mut md = String::new();

        md.push_str(&format!("# {}\n\n", self.header.title));
        md.push_str(&format!("**Report ID:** {}\n", self.header.report_id));
        md.push_str(&format!("**Date:** {}\n", self.header.date.format("%Y-%m-%d %H:%M UTC")));
        md.push_str(&format!("**Author:** {}\n", self.header.author));
        md.push_str(&format!("**Classification:** {:?}\n\n", self.header.classification));

        md.push_str("## Project Information\n\n");
        md.push_str(&format!("- **Project:** {}\n", self.project_info.project_name));
        md.push_str(&format!("- **Location:** {}\n", self.project_info.location));
        md.push_str(&format!("- **CRS:** {}\n", self.project_info.coordinate_system));
        md.push_str(&format!("- **Vertical Datum:** {}\n", self.project_info.vertical_datum));
        md.push_str(&format!("- **Survey Date:** {}\n\n", self.project_info.survey_date.format("%Y-%m-%d")));

        md.push_str("## Executive Summary\n\n");
        md.push_str(&format!("- **Overall Result:** {:?}\n", self.executive_summary.overall_result));
        md.push_str(&format!("- **Vertical RMSE:** {:.4} m\n", self.executive_summary.vertical_rmse));
        md.push_str(&format!("- **Horizontal RMSE:** {}\n", metres(self.executive_summary.horizontal_rmse)));
        md.push_str(&format!("- **Checkpoints Tested:** {}\n", self.executive_summary.checkpoints_tested));
        md.push_str(&format!("- **Checkpoints Passed:** {}\n\n", self.executive_summary.checkpoints_passed));

        md.push_str("## Vertical Accuracy\n\n");
        md.push_str(&format!("- **RMSE:** {:.4} m\n", self.vertical_accuracy.rmse_z));
        md.push_str(&format!("- **Mean Error:** {:.4} m\n", self.vertical_accuracy.mean_error));
        md.push_str(&format!("- **Std Dev:** {:.4} m\n", self.vertical_accuracy.std_dev));
        md.push_str(&format!("- **NSSDA 95%:** {:.4} m\n", self.vertical_accuracy.nssda_95));
        md.push_str(&format!("- **ASPRS Class:** {:?}\n", self.vertical_accuracy.asprs_class));
        md.push_str(&format!("- **ISPRS Quality:** {:?}\n", self.vertical_accuracy.isprs_quality));
        md.push_str(&format!("- **Passes:** {}\n\n", self.vertical_accuracy.passes));

        md.push_str("## Horizontal Accuracy\n\n");
        match &self.horizontal_accuracy {
            None => md.push_str("Not measured.\n\n"),
            Some(h) => {
        md.push_str(&format!("- **RMSE XY:** {:.4} m\n", h.rmse_xy));
        md.push_str(&format!("- **RMSE X:** {:.4} m\n", h.rmse_x));
        md.push_str(&format!("- **RMSE Y:** {:.4} m\n", h.rmse_y));
        md.push_str(&format!("- **NSSDA 95%:** {:.4} m\n", h.nssda_95));
        md.push_str(&format!("- **ASPRS Class:** {:?}\n", h.asprs_class));
        md.push_str(&format!("- **Passes:** {}\n\n", h.passes));
            }
        }
        
        md.push_str("## Checkpoint Validation\n\n");
        md.push_str(&format!("- **Total Checkpoints:** {}\n", self.checkpoint_validation.total_checkpoints));
        md.push_str(&format!("- **Valid Checkpoints:** {}\n", self.checkpoint_validation.valid_checkpoints));
        md.push_str(&format!("- **Overall Pass:** {}\n\n", self.checkpoint_validation.overall_pass));

        if let Some(d) = &self.distribution_analysis {
            md.push_str("## Checkpoint Distribution\n\n");
            md.push_str(&format!("- **Project area:** {:.0} m²\n- **Density:** {:.1} per km²\n", d.total_area, d.checkpoint_density));
            md.push_str(&format!("- **Areas without checkpoints:** {}\n", d.void_areas.len()));
            for v in &d.void_areas {
                md.push_str(&format!("  - {:.0} m² around {:.1}, {:.1}\n", v.area, v.centroid.x, v.centroid.y));
            }
            md.push_str("\n");
        }

        if !self.findings.is_empty() {
            md.push_str("## Findings\n\n");
            for f in &self.findings {
                md.push_str(&format!("- **{:?}** ({:?}): {}\n", f.severity, f.category, f.description));
                md.push_str(&format!("  - Recommendation: {}\n", f.recommendation));
            }
            md.push_str("\n");
        }

        md.push_str("## Compliance Matrix\n\n");
        md.push_str(&format!("- **Overall Compliant:** {}\n\n", self.compliance_matrix.overall_compliant));

        for (std, comp) in &self.compliance_matrix.results {
            let horizontal = comp.horizontal_compliant.map_or("not measured".to_string(), |h| h.to_string());
            md.push_str(&format!("- **{:?}**: V={}, H={}\n", std, comp.vertical_compliant, horizontal));
        }

        md
    }

    fn to_html(&self) -> String {
        // Build HTML using string concatenation to avoid format! argument counting issues
        let mut html = String::new();
        html.push_str("<!DOCTYPE html>\n<html>\n<head>\n");
        html.push_str(&format!("    <title>{}</title>\n", escape(&self.header.title)));
        html.push_str(r#"    <style>
        body { font-family: Arial, sans-serif; margin: 40px; }
        h1, h2, h3 { color: #2c3e50; }
        table { border-collapse: collapse; width: 100%; margin: 20px 0; }
        th, td { border: 1px solid #ddd; padding: 8px; text-align: left; }
        th { background-color: #34495e; color: white; }
        .pass { color: #27ae60; font-weight: bold; }
        .fail { color: #e74c3c; font-weight: bold; }
        .warning { color: #f39c12; font-weight: bold; }
    </style>
</head>
<body>
"#);
        html.push_str(&format!("    <h1>{}</h1>\n", escape(&self.header.title)));
        html.push_str(&format!("    <p><strong>Report ID:</strong> {}<br>\n", self.header.report_id));
        html.push_str(&format!("    <strong>Date:</strong> {}<br>\n", self.header.date.format("%Y-%m-%d %H:%M UTC")));
        html.push_str(&format!("    <strong>Author:</strong> {}<br>\n", escape(&self.header.author)));
        html.push_str(&format!("    <strong>Classification:</strong> {}</p>\n", self.header.classification));

        html.push_str("    <h2>Project Information</h2>\n    <ul>\n");
        html.push_str(&format!("        <li><strong>Project:</strong> {}</li>\n", escape(&self.project_info.project_name)));
        html.push_str(&format!("        <li><strong>Location:</strong> {}</li>\n", escape(&self.project_info.location)));
        html.push_str(&format!("        <li><strong>CRS:</strong> {}</li>\n", escape(&self.project_info.coordinate_system)));
        html.push_str(&format!("        <li><strong>Vertical Datum:</strong> {}</li>\n", escape(&self.project_info.vertical_datum)));
        html.push_str(&format!("        <li><strong>Survey Date:</strong> {}</li>\n", self.project_info.survey_date.format("%Y-%m-%d")));
        html.push_str("    </ul>\n");

        html.push_str("    <h2>Executive Summary</h2>\n    <ul>\n");
        html.push_str(&format!("        <li><strong>Overall Result:</strong> <span class=\"{}\">{}</span></li>\n",
            match self.executive_summary.overall_result {
                OverallResult::Pass => "pass",
                OverallResult::ConditionalPass => "warning",
                OverallResult::Fail => "fail",
            },
            self.executive_summary.overall_result
        ));
        html.push_str(&format!("        <li><strong>Vertical RMSE:</strong> {:.4} m</li>\n", self.executive_summary.vertical_rmse));
        html.push_str(&format!("        <li><strong>Horizontal RMSE:</strong> {}</li>\n", metres(self.executive_summary.horizontal_rmse)));
        html.push_str(&format!("        <li><strong>Checkpoints Tested:</strong> {}</li>\n", self.executive_summary.checkpoints_tested));
        html.push_str(&format!("        <li><strong>Checkpoints Passed:</strong> {}</li>\n", self.executive_summary.checkpoints_passed));
        html.push_str("    </ul>\n");

        html.push_str("    <h2>Vertical Accuracy</h2>\n    <table>\n");
        html.push_str("        <tr><th>Metric</th><th>Value</th><th>Unit</th></tr>\n");
        html.push_str(&format!("        <tr><td>RMSE</td><td>{:.4}</td><td>m</td></tr>\n", self.vertical_accuracy.rmse_z));
        html.push_str(&format!("        <tr><td>Mean Error</td><td>{:.4}</td><td>m</td></tr>\n", self.vertical_accuracy.mean_error));
        html.push_str(&format!("        <tr><td>Std Dev</td><td>{:.4}</td><td>m</td></tr>\n", self.vertical_accuracy.std_dev));
        html.push_str(&format!("        <tr><td>NSSDA 95%</td><td>{:.4}</td><td>m</td></tr>\n", self.vertical_accuracy.nssda_95));
        html.push_str(&format!("        <tr><td>ASPRS Class</td><td>{}</td><td></td></tr>\n", self.vertical_accuracy.asprs_class));
        html.push_str(&format!("        <tr><td>ISPRS Quality</td><td>{:?}</td><td></td></tr>\n", self.vertical_accuracy.isprs_quality));
        let v_pass_str = if self.vertical_accuracy.passes { "pass" } else { "fail" };
        html.push_str(&format!("        <tr><td>Passes</td><td class=\"{}\">{}</td></tr>\n", v_pass_str, self.vertical_accuracy.passes));
        html.push_str("    </table>\n");

        html.push_str("    <h2>Horizontal Accuracy</h2>\n");
        if let Some(h) = &self.horizontal_accuracy {
        html.push_str("    <table>\n");
        html.push_str("        <tr><th>Metric</th><th>Value</th><th>Unit</th></tr>\n");
        html.push_str(&format!("        <tr><td>RMSE XY</td><td>{:.4}</td><td>m</td></tr>\n", h.rmse_xy));
        html.push_str(&format!("        <tr><td>RMSE X</td><td>{:.4}</td><td>m</td></tr>\n", h.rmse_x));
        html.push_str(&format!("        <tr><td>RMSE Y</td><td>{:.4}</td><td>m</td></tr>\n", h.rmse_y));
        html.push_str(&format!("        <tr><td>NSSDA 95%</td><td>{:.4}</td><td>m</td></tr>\n", h.nssda_95));
        html.push_str(&format!("        <tr><td>ASPRS Class</td><td>{}</td><td></td></tr>\n", h.asprs_class));
        let h_pass_str = if h.passes { "pass" } else { "fail" };
        html.push_str(&format!("        <tr><td>Passes</td><td class=\"{}\">{}</td></tr>\n", h_pass_str, h.passes));
        html.push_str("    </table>\n");
        } else {
            html.push_str("    <p>Not measured.</p>\n");
        }
        
        html.push_str("    <h2>Compliance Matrix</h2>\n");
        let comp_str = if self.compliance_matrix.overall_compliant { "pass" } else { "fail" };
        html.push_str(&format!("    <p><strong>Overall Compliant:</strong> <span class=\"{}\">{}</span></p>\n", comp_str, self.compliance_matrix.overall_compliant));

        html.push_str("</body>\n</html>");
        html
    }

    /// The figures as properties of the project.
    fn to_landxml(&self) -> String {
        let mut properties = vec![
            ("verticalRMSE", self.vertical_accuracy.rmse_z.to_string()),
            ("overallResult", format!("{:?}", self.executive_summary.overall_result)),
            ("compliant", self.compliance_matrix.overall_compliant.to_string()),
        ];
        if let Some(h) = &self.horizontal_accuracy {
            properties.insert(1, ("horizontalRMSE", h.rmse_xy.to_string()));
        }
        let properties: String = properties.iter().map(|(k, v)| format!("      <Property label=\"{k}\" value=\"{v}\"/>\n")).collect();
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2" version="1.2" date="{}" time="{}">
  <Units>
    <Metric linearUnit="meter" areaUnit="squareMeter" volumeUnit="cubicMeter" temperatureUnit="celsius" pressureUnit="HPA"/>
  </Units>
  <CoordinateSystem desc="{}"/>
  <Project name="{}" desc="QA/QC Validation Report">
    <Feature name="QAQCReport">
{properties}    </Feature>
  </Project>
  <Application name="Engineering QA/QC" version="1.0"/>
</LandXML>
"#,
            self.header.date.format("%Y-%m-%d"),
            self.header.date.format("%H:%M:%S"),
            escape(&self.project_info.coordinate_system),
            escape(&self.project_info.project_name),
        )
    }
}

fn metres(v: Option<f64>) -> String {
    v.map_or("not measured".to_string(), |v| format!("{v:.4} m"))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_report_generation() {
        let project_info = ProjectInfo {
            project_id: FeatureId::new(),
            project_name: "Test <Project>".to_string(),
            location: "Test Site".to_string(),
            coordinate_system: "EPSG:32633".to_string(),
            vertical_datum: "EGM2008".to_string(),
            geoid_model: "EGM2008".to_string(),
            epoch: 2024.0,
            survey_date: chrono::Utc::now(),
            processing_date: chrono::Utc::now(),
            survey_method: vec!["GNSS RTK".to_string()],
            equipment: vec![],
        };

        let cp = |x: f64, y: f64, z: f64| CheckPoint {
            id: engineering_spatial::primitives::FeatureId::new(),
            name: "CP".to_string(),
            coordinate: engineering_spatial::primitives::Point3D::new(x, y, z),
            crs: engineering_spatial::crs::CrsRef::new("EPSG:32633".to_string(), 1),
            accuracy: AccuracyMetadata::default(),
            source: CheckPointSource::HigherOrderSurvey,
            observation_date: chrono::Utc::now(),
        };
        let mut dtm = EngineeringGrid::new(engineering_geometry::primitives::Point2D::new(0.0, 0.0), 10.0, 10, 10, engineering_geometry::primitives::CrsRef::wgs84());
        dtm.values.fill(100.0);
        let boundary = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)].map(|(x, y)| engineering_spatial::primitives::Point3D::new(x, y, 0.0));
        let config = QaQcConfig { minimum_checkpoints: 2, project_tolerance_vertical: 0.06, project_tolerance_horizontal: 0.1, ..Default::default() };
        // the surface is 0.03 and 0.04 m too low and 0.05 m too high
        let points = [cp(10.0, 10.0, 100.03), cp(20.0, 10.0, 100.04), cp(10.0, 20.0, 99.95)];
        let make = |points: &[CheckPoint], h| ValidationReport::generate(project_info.clone(), points, Some(&dtm), None, h, Some(&boundary), &config);

        let r = make(&points, None).unwrap();
        assert!((r.vertical_accuracy.rmse_z - (0.005f64 / 3.0).sqrt()).abs() < 1e-4);
        assert!((r.vertical_accuracy.mean_error + 0.02 / 3.0).abs() < 1e-4);
        assert_eq!((r.horizontal_accuracy.is_none(), r.executive_summary.overall_result), (true, OverallResult::Pass));
        assert_eq!(r.executive_summary.checkpoints_passed, 3);
        let d = r.distribution_analysis.as_ref().unwrap();
        assert!((d.total_area - 1e4).abs() < 1e-6 && d.void_areas[0].centroid.x > 50.0);
        assert!(r.to_markdown().contains("**Horizontal RMSE:** not measured"));
        assert!(r.to_html().contains("Test &lt;Project&gt;") && r.to_html().contains("Not measured"));
        if let Ok(path) = std::env::var("QAQC_LANDXML") {
            std::fs::write(path, r.to_landxml()).unwrap();
        }

        // horizontal errors beyond tolerance fail it; so does a vertical bias; nothing covered is no report
        let r = make(&points, Some((&[0.3, 0.3], &[0.0, 0.0]))).unwrap();
        assert_eq!(r.executive_summary.overall_result, OverallResult::Fail);
        assert!((r.executive_summary.horizontal_rmse.unwrap() - 0.3).abs() < 1e-12);
        let r = make(&[cp(10.0, 10.0, 100.5), cp(20.0, 10.0, 100.5)], None).unwrap();
        assert_eq!((r.executive_summary.overall_result, r.executive_summary.compliance_status), (OverallResult::Fail, ComplianceStatus::NonCompliant));
        assert!(make(&[cp(500.0, 0.0, 1.0), cp(600.0, 0.0, 1.0)], None).is_err());
    }
}
