//! PROJ pipeline building utilities

use crate::crs::CrsRef;

/// Pipeline builder for PROJ transformation pipelines
pub struct PipelineBuilder {
    steps: Vec<String>,
}

impl PipelineBuilder {
    pub fn new() -> Self {
        Self { steps: Vec::new() }
    }

    pub fn add_step(&mut self, step: String) -> &mut Self {
        self.steps.push(step);
        self
    }

    pub fn add_unit_convert(&mut self, from: &str, to: &str) -> &mut Self {
        self.steps.push(format!("+proj=unitconvert +xy_in={} +xy_out={}", from, to));
        self
    }

    pub fn add_proj(&mut self, crs: &CrsRef) -> &mut Self {
        self.steps.push(format!("+init={}:{}", crs.authority, crs.code));
        self
    }

    pub fn add_inverse(&mut self) -> &mut Self {
        self.steps.push("+inv".to_string());
        self
    }

    pub fn build(self) -> String {
        format!("+proj=pipeline {}", self.steps.join(" +step "))
    }
}

/// Build PROJ pipeline from source to target CRS
pub fn build_pipeline(source: &CrsRef, target: &CrsRef) -> Result<String, crate::transform::TransformError> {
    let mut builder = PipelineBuilder::new();
    
    // Convert degrees to radians for geographic CRS
    if source.is_geographic() {
        builder.add_unit_convert("deg", "rad");
    }
    
    // Source CRS
    builder.add_proj(source);
    
    // Inverse if target is geographic
    if target.is_geographic() {
        builder.add_inverse();
    }
    
    // Target CRS
    builder.add_proj(target);
    
    // Convert radians to degrees if target is geographic
    if target.is_geographic() {
        builder.add_unit_convert("rad", "deg");
    }
    
    Ok(builder.build())
}
