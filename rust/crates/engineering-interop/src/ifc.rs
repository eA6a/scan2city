//! IFC (Industry Foundation Classes) import/export
//!
//! IFC is the open BIM standard for building and infrastructure data exchange.
//! Supports IFC4/IFC4x3 schema for buildings, infrastructure, and civil works.

use crate::primitives::*;
use crate::error::*;
use std::io::Write;
use std::collections::HashMap;
use chrono::Utc;
use engineering_geometry::primitives::Point3D;
use engineering_features::primitives::Point3DElevation;

/// IFC reader; see [`crate::import`] for what it covers.
#[derive(Default)]
pub struct IfcReader;

impl IfcReader {
    pub fn new() -> Self {
        Self
    }

    /// Read the features of a file
    pub fn import_from_file<P: AsRef<std::path::Path>>(&self, path: P) -> InteropResult<ImportResult> {
        self.import_from_reader(std::fs::File::open(path)?)
    }

    pub fn import_from_reader<R: std::io::Read>(&self, reader: R) -> InteropResult<ImportResult> {
        crate::import::import_reader(InteropFormat::IFC, reader)
    }
}

/// IFC writer
pub struct IfcWriter {
    options: InteropOptions,
}

impl IfcWriter {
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
        crate::terrain_export::export_surface(writer, features, InteropFormat::IFC, crate::terrain_export::ifc)
    }
}

/// Convert engineering types to IFC features
pub fn engineering_building_to_ifc(building: &engineering_features::primitives::BuildingData) -> InteropResult<InteropFeature> {
    // Convert building data to IFC feature
    Ok(InteropFeature {
        id: building.id,
        feature_type: InteropFeatureType::Building,
        geometry: InteropGeometry::Building(BuildingData {
            building_id: building.id.to_string(),
            name: building.name.clone(),
            footprint: building.footprint.iter().map(|p| crate::primitives::Point3D::new(p.easting, p.northing, p.elevation)).collect(),
            holes: building.holes.iter().map(|h| h.iter().map(|p| crate::primitives::Point3D::new(p.easting, p.northing, p.elevation)).collect()).collect(),
            height: building.height,
            levels: building.levels,
            roof_type: building.roof_type.clone(),
            usage: building.usage.clone(),
        }),
        properties: HashMap::new(),
        crs: None,
        metadata: FeatureMetadata {
            created_at: Utc::now(),
            source: "Engineering Features".to_string(),
            version: "1.0".to_string(),
            tags: Vec::new(),
        },
    })
}
