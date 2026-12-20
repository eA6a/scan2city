//! Corridor design: alignment-based 3D corridor modeling

use crate::primitives::*;
use engineering_survey::{cogo::CogoEngine, alignment::{HorizontalAlignment, VerticalAlignment}};
use engineering_geometry::primitives::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Corridor model combining horizontal, vertical, and template
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Corridor {
    pub id: FeatureId,
    pub name: String,
    pub horizontal: HorizontalAlignment,
    pub vertical: VerticalAlignment,
    pub templates: Vec<CorridorTemplate>,
    pub assemblies: Vec<CorridorAssembly>,
    pub surfaces: Vec<CorridorSurface>,
    pub station_range: (f64, f64),
}

impl Corridor {
    pub fn new(name: String, horizontal: HorizontalAlignment, vertical: VerticalAlignment) -> Self {
        let station_range = (
            horizontal.start_station.max(vertical.start_station),
            (horizontal.start_station + horizontal.total_length).min(vertical.start_station + vertical.total_length),
        );
        Self {
            id: FeatureId::new(),
            name,
            horizontal,
            vertical,
            templates: Vec::new(),
            assemblies: Vec::new(),
            surfaces: Vec::new(),
            station_range,
        }
    }

    pub fn add_template(&mut self, template: CorridorTemplate) {
        self.templates.push(template);
    }

    pub fn add_assembly(&mut self, assembly: CorridorAssembly) {
        self.assemblies.push(assembly);
    }

    /// Generate corridor surface at interval
    pub fn generate_surfaces(&mut self, interval: f64) -> Result<Vec<CorridorSurface>, CorridorError> {
        if !(interval > 0.0) || self.station_range.1 < self.station_range.0 {
            return Err(CorridorError::InvalidStationRange(format!("{:?} every {interval} m", self.station_range)));
        }
        let mut surfaces = Vec::new();
        let mut station = self.station_range.0;
        
        while station <= self.station_range.1 {
            let template = self.get_template_at_station(station)?;
            let assembly = self.get_assembly_at_station(station)?;
            
            let surface = self.build_cross_section(station, &template, &assembly)?;
            surfaces.push(surface);
            
            station += interval;
        }
        
        self.surfaces = surfaces.clone();
        Ok(surfaces)
    }

    fn get_template_at_station(&self, station: f64) -> Result<CorridorTemplate, CorridorError> {
        for template in &self.templates {
            if station >= template.station_range.0 && station <= template.station_range.1 {
                return Ok(template.clone());
            }
        }
        Err(CorridorError::NoTemplateAtStation(station))
    }

    fn get_assembly_at_station(&self, station: f64) -> Result<CorridorAssembly, CorridorError> {
        for assembly in &self.assemblies {
            if station >= assembly.station_range.0 && station <= assembly.station_range.1 {
                return Ok(assembly.clone());
            }
        }
        // Return default assembly
        Ok(CorridorAssembly::default())
    }

    /// Template points placed square to the alignment, left to right.
    fn build_cross_section(
        &self,
        station: f64,
        template: &CorridorTemplate,
        assembly: &CorridorAssembly,
    ) -> Result<CorridorSurface, CorridorError> {
        if template.superelevation.is_some() || !assembly.subassemblies.is_empty() {
            return Err(CorridorError::SurfaceGenerationFailed("superelevation and subassemblies are not implemented".to_string()));
        }
        let (center, bearing) = self.horizontal.pose_at_station(station)?;
        let elevation = self.vertical.elevation_at(station)?;
        let mut across: Vec<&TemplatePoint> = template.points.iter().collect();
        across.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        let points = across
            .into_iter()
            .map(|t| {
                let p = CogoEngine::forward(&center, bearing + std::f64::consts::FRAC_PI_2, t.offset);
                Point3DElevation::new(p.easting, p.northing, elevation + t.elevation)
            })
            .collect();
        Ok(CorridorSurface {
            id: FeatureId::new(),
            station,
            points,
            template_id: Some(template.id),
            assembly_id: None,
        })
    }
}

/// Corridor assembly (collection of subassemblies)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CorridorAssembly {
    pub id: FeatureId,
    pub name: String,
    pub station_range: (f64, f64),
    pub subassemblies: Vec<Subassembly>,
    pub targets: Vec<Target>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subassembly {
    pub id: FeatureId,
    pub name: String,
    pub side: Side,
    pub points: Vec<SubassemblyPoint>,
    pub conditions: Vec<Condition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SubassemblyPoint {
    pub offset: f64,
    pub elevation: f64,
    pub width: Option<f64>,
    pub slope: f64,
    pub material: MaterialType,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Condition {
    TargetSurface { surface_id: FeatureId, offset: f64 },
    TargetOffset { offset: f64, elevation: f64 },
    Width { min: f64, max: f64 },
    Slope { min: f64, max: f64 },
    Elevation { min: f64, max: f64 },
    Custom { name: String, expression: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub id: FeatureId,
    pub target_type: TargetType,
    pub geometry: Vec<Point3DElevation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetType {
    Surface,
    Offset,
    Width,
    Elevation,
}

/// Corridor surface (generated cross-section)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorridorSurface {
    pub id: FeatureId,
    pub station: f64,
    pub points: Vec<Point3DElevation>,
    pub template_id: Option<FeatureId>,
    pub assembly_id: Option<FeatureId>,
}

/// Corridor region (bounded by surfaces)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorridorRegion {
    pub id: FeatureId,
    pub name: String,
    pub surfaces: Vec<CorridorSurface>,
    pub material: MaterialType,
    pub volume: Option<f64>,
}

#[derive(Debug, Error)]
pub enum CorridorError {
    #[error("No template at station {0}")]
    NoTemplateAtStation(f64),
    #[error("No assembly at station {0}")]
    NoAssemblyAtStation(f64),
    #[error("Invalid station range: {0}")]
    InvalidStationRange(String),
    #[error("Template overlap at station {0}")]
    TemplateOverlap(f64),
    #[error("Invalid template: {0}")]
    InvalidTemplate(String),
    #[error("Surface generation failed: {0}")]
    SurfaceGenerationFailed(String),
    #[error("Volume computation failed: {0}")]
    VolumeComputationFailed(String),
    #[error("Alignment error: {0}")]
    Alignment(#[from] engineering_survey::alignment::AlignmentError),
    #[error("COGO error: {0}")]
    Cogo(#[from] engineering_survey::cogo::CogoError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_corridor_creation() {
        let horiz = engineering_survey::alignment::HorizontalAlignment::new("Test".to_string(), 0.0);
        let vert = engineering_survey::alignment::VerticalAlignment::new("Test".to_string(), 0.0);
        let corridor = Corridor::new("Test Corridor".to_string(), horiz, vert);
        assert_eq!(corridor.name, "Test Corridor");
    }

    #[test]
    fn cross_sections_follow_the_alignment() {
        let mut h = HorizontalAlignment::new("H".to_string(), 0.0);
        h.add_tangent(100.0, 0.0).unwrap();
        h.add_circular_curve(50.0, std::f64::consts::PI, false).unwrap(); // U-turn to the right
        let mut v = VerticalAlignment::new("V".to_string(), 0.0);
        v.add_tangent(300.0, 0.01).unwrap();
        let mut c = Corridor::new("C".to_string(), h, v);
        let at = |offset, elevation| TemplatePoint { offset, elevation, slope: 0.0, material: MaterialType::Surface, width: None };
        c.add_template(CorridorTemplate { id: FeatureId::new(), name: "T".to_string(), points: vec![at(4.0, -0.1), at(-4.0, -0.2)], station_range: (0.0, 1000.0), superelevation: None });
        let station = 100.0 + 25.0 * std::f64::consts::PI; // the top of the curve
        let s = c.generate_surfaces(station).unwrap();
        assert_eq!(s.len(), 2);
        let near = |p: &Point3DElevation, e: f64, n: f64| (p.easting - e).abs() < 1e-9 && (p.northing - n).abs() < 1e-9;
        // heading north at the start: left is west
        assert!(near(&s[0].points[0], -4.0, 0.0) && near(&s[0].points[1], 4.0, 0.0), "{:?}", s[0].points);
        // heading east at E 50, N 150: left is north
        let p = &s[1].points;
        assert!(near(&p[0], 50.0, 154.0) && near(&p[1], 50.0, 146.0), "{p:?}");
        assert!((p[0].elevation - (station * 0.01 - 0.2)).abs() < 1e-9);
        assert!(c.generate_surfaces(0.0).is_err());
    }
}
