//! LandXML import/export
//!
//! LandXML is an XML-based format for civil engineering data including:
//! - Alignments (horizontal, vertical, superelevation)
//! - Surfaces (TIN, grid, contours)
//! - Pipes (storm, sanitary, water)
//! - Parcels
//! - Points, monuments

use crate::primitives::*;
use crate::error::*;
use std::io::Write;
use std::collections::HashMap;
use chrono::Utc;

/// LandXML reader; see [`crate::import`] for what it covers.
#[derive(Default)]
pub struct LandXmlReader;

impl LandXmlReader {
    pub fn new() -> Self {
        Self
    }

    /// Read the features of a file
    pub fn import_from_file<P: AsRef<std::path::Path>>(&self, path: P) -> InteropResult<ImportResult> {
        self.import_from_reader(std::fs::File::open(path)?)
    }

    pub fn import_from_reader<R: std::io::Read>(&self, reader: R) -> InteropResult<ImportResult> {
        crate::import::import_reader(InteropFormat::LandXML, reader)
    }
}

/// LandXML writer
pub struct LandXmlWriter {
    options: InteropOptions,
}

impl LandXmlWriter {
    pub fn new(options: InteropOptions) -> Self {
        Self { options }
    }

    /// Export one terrain surface to a file, which is written only when the export succeeds.
    pub fn export_to_file<P: AsRef<std::path::Path>>(&self, path: P, features: &[InteropFeature]) -> InteropResult<ExportResult> {
        let mut out = Vec::new();
        let mut result = self.export_to_writer(&mut out, features)?;
        std::fs::write(&path, out)?;
        result.file_path = path.as_ref().display().to_string();
        Ok(result)
    }

    /// Export one terrain surface. Other feature types are not implemented and are refused.
    pub fn export_to_writer<W: Write>(&self, writer: W, features: &[InteropFeature]) -> InteropResult<ExportResult> {
        crate::terrain_export::export_surface(writer, features, InteropFormat::LandXML, crate::terrain_export::landxml)
    }
}

/// Convert engineering types to LandXML features
pub fn engineering_surface_to_landxml(surface: &engineering_terrain::surface::TerrainModel) -> InteropResult<InteropFeature> {
    let geometry = crate::terrain_export::terrain_surface(surface)?;
    Ok(InteropFeature {
        id: surface.model_id,
        feature_type: InteropFeatureType::Surface,
        geometry,
        properties: HashMap::new(),
        crs: Some(surface.vertical_crs.clone()),
        metadata: FeatureMetadata {
            created_at: Utc::now(),
            source: "Engineering Terrain".to_string(),
            version: "1.0".to_string(),
            tags: Vec::new(),
        },
    })
}

/// Convert engineering alignment to LandXML
pub fn engineering_alignment_to_landxml(
    horizontal: &engineering_survey::alignment::HorizontalAlignment,
    vertical: &engineering_survey::alignment::VerticalAlignment,
) -> InteropResult<InteropFeature> {
    Ok(InteropFeature {
        id: horizontal.id,
        feature_type: InteropFeatureType::Alignment,
        geometry: InteropGeometry::Alignment(AlignmentData {
            name: horizontal.name.clone(),
            horizontal: horizontal.elements.iter().map(|e| AlignmentElement {
                element_type: format!("{:?}", e.element_type),
                start_station: e.start_station,
                length: e.length,
                geometry: Vec::new(),
                parameters: HashMap::new(),
            }).collect(),
            vertical: vertical.elements.iter().map(|e| VerticalElement {
                element_type: format!("{:?}", e.element_type),
                start_station: e.start_station,
                length: e.length,
                start_elevation: e.start_elevation,
                start_grade: e.start_grade,
                end_grade: e.end_grade,
                k_value: e.k_value,
            }).collect(),
            stations: Vec::new(),
        }),
        properties: HashMap::new(),
        crs: None,
        metadata: FeatureMetadata {
            created_at: Utc::now(),
            source: "Engineering Survey".to_string(),
            version: "1.0".to_string(),
            tags: Vec::new(),
        },
    })
}
