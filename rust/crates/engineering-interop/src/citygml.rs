//! CityGML import/export
//!
//! CityGML is an OGC standard for 3D city models. Supports CityGML 2.0 and 3.0
//! for buildings, terrain, transportation, vegetation, and city furniture.

use crate::primitives::*;
use crate::error::*;
use std::io::Write;
use std::collections::HashMap;
use chrono::Utc;

/// CityGML reader; see [`crate::import`] for what it covers.
#[derive(Default)]
pub struct CityGmlReader;

impl CityGmlReader {
    pub fn new() -> Self {
        Self
    }

    /// Read the features of a file
    pub fn import_from_file<P: AsRef<std::path::Path>>(&self, path: P) -> InteropResult<ImportResult> {
        self.import_from_reader(std::fs::File::open(path)?)
    }

    pub fn import_from_reader<R: std::io::Read>(&self, reader: R) -> InteropResult<ImportResult> {
        crate::import::import_reader(InteropFormat::CityGML, reader)
    }
}

/// CityGML writer
pub struct CityGmlWriter {
    options: InteropOptions,
}

impl CityGmlWriter {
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
        crate::terrain_export::export_surface(writer, features, InteropFormat::CityGML, crate::terrain_export::citygml)
    }
}

/// Convert engineering terrain to CityGML
pub fn engineering_terrain_to_citygml(terrain: &engineering_terrain::surface::TerrainModel) -> InteropResult<InteropFeature> {
    let geometry = crate::terrain_export::terrain_surface(terrain)?;
    Ok(InteropFeature {
        id: terrain.model_id,
        feature_type: InteropFeatureType::Surface,
        geometry,
        properties: HashMap::new(),
        crs: Some(terrain.vertical_crs.clone()),
        metadata: FeatureMetadata {
            created_at: Utc::now(),
            source: "Engineering Terrain".to_string(),
            version: "1.0".to_string(),
            tags: Vec::new(),
        },
    })
}
