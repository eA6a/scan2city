//! Visual regression testing framework
//!
//! Provides automated screenshot comparison for rendering parity validation.

use crate::error::RendererError;
use image::{ImageBuffer, Rgba, DynamicImage, ImageError, GenericImageView};
use std::path::{Path, PathBuf};
use serde::{Serialize, Deserialize};
use std::io;
use std::fs;

/// Configuration for visual regression testing
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualRegressionConfig {
    /// Threshold for pixel difference (0.0 to 1.0)
    pub threshold: f32,
    /// Maximum allowed percentage of differing pixels
    pub max_diff_percentage: f32,
    /// Ignore anti-aliasing differences
    pub ignore_aa: bool,
    /// Output directory for diff images
    pub output_dir: PathBuf,
    /// Baseline directory for reference images
    pub baseline_dir: PathBuf,
}

impl Default for VisualRegressionConfig {
    fn default() -> Self {
        Self {
            threshold: 0.05,
            max_diff_percentage: 0.5,
            ignore_aa: true,
            output_dir: PathBuf::from("test_output/visual_regression"),
            baseline_dir: PathBuf::from("test_baselines/visual_regression"),
        }
    }
}

/// Result of a visual regression test
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualRegressionResult {
    pub test_name: String,
    pub passed: bool,
    pub diff_percentage: f32,
    pub total_pixels: u32,
    pub diff_pixels: u32,
    pub diff_image_path: Option<PathBuf>,
    pub baseline_image_path: PathBuf,
    pub actual_image_path: PathBuf,
    pub error_message: Option<String>,
}

/// Visual regression test runner
pub struct VisualRegressionTester {
    config: VisualRegressionConfig,
    results: Vec<VisualRegressionResult>,
}

impl VisualRegressionTester {
    pub fn new(config: VisualRegressionConfig) -> Self {
        Self {
            config,
            results: Vec::new(),
        }
    }
    
    /// Compare two images and return regression result
    pub fn compare_images(
        &mut self,
        test_name: &str,
        actual: &DynamicImage,
        baseline: &DynamicImage,
    ) -> Result<VisualRegressionResult, RendererError> {
        // Ensure images are same size
        if actual.dimensions() != baseline.dimensions() {
            return Ok(VisualRegressionResult {
                test_name: test_name.to_string(),
                passed: false,
                diff_percentage: 100.0,
                total_pixels: 0,
                diff_pixels: 0,
                diff_image_path: None,
                baseline_image_path: self.config.baseline_dir.join(format!("{}.png", test_name)),
                actual_image_path: self.config.output_dir.join(format!("{}_actual.png", test_name)),
                error_message: Some(format!("Image dimensions mismatch: actual {}x{}, baseline {}x{}", 
                    actual.width(), actual.height(), baseline.width(), baseline.height())),
            });
        }
        
        let (width, height) = actual.dimensions();
        let total_pixels = width * height;
        
        let actual_rgba = actual.to_rgba8();
        let baseline_rgba = baseline.to_rgba8();
        
        let mut diff_pixels = 0u32;
        let mut diff_image = ImageBuffer::<Rgba<u8>, _>::new(width, height);
        
        for y in 0..height {
            for x in 0..width {
                let actual_pixel = actual_rgba.get_pixel(x, y);
                let baseline_pixel = baseline_rgba.get_pixel(x, y);
                
                let diff = self.pixel_diff(actual_pixel, baseline_pixel);
                
                if diff > self.config.threshold {
                    diff_pixels += 1;
                    diff_image.put_pixel(x, y, Rgba([255, 0, 0, 255])); // Red for differences
                } else {
                    diff_image.put_pixel(x, y, Rgba([0, 255, 0, 255])); // Green for match
                }
            }
        }
        
        let diff_percentage = (diff_pixels as f32 / total_pixels as f32) * 100.0;
        let passed = diff_percentage <= self.config.max_diff_percentage;
        
        // Save images
        fs::create_dir_all(&self.config.output_dir)?;
        
        let actual_path = self.config.output_dir.join(format!("{}_actual.png", test_name));
        let diff_path = self.config.output_dir.join(format!("{}_diff.png", test_name));
        let baseline_path = self.config.baseline_dir.join(format!("{}.png", test_name));
        
        actual.save(&actual_path).map_err(|e| RendererError::IoError(e.to_string()))?;
        let mut diff_image = diff_image;
        diff_image.save(&diff_path).map_err(|e| RendererError::ImageError(e.to_string()))?;
        
        // Save baseline if it doesn't exist
        if !baseline_path.exists() {
            fs::create_dir_all(&self.config.baseline_dir)?;
            baseline.save(&baseline_path).map_err(|e| RendererError::ImageError(e.to_string()))?;
        }
        
        let result = VisualRegressionResult {
            test_name: test_name.to_string(),
            passed,
            diff_percentage,
            total_pixels,
            diff_pixels,
            diff_image_path: Some(diff_path.clone()),
            baseline_image_path: baseline_path.clone(),
            actual_image_path: actual_path.clone(),
            error_message: if passed { None } else { Some(format!("Diff percentage {:.2}% exceeds threshold {:.2}%", diff_percentage, self.config.max_diff_percentage)) },
        };
        
        self.results.push(result.clone());
        Ok(result)
    }
    
    /// Compare rendered frame with baseline
    pub fn test_render<F>(
        &mut self,
        test_name: &str,
        render_fn: F,
        baseline_path: Option<&Path>,
    ) -> Result<VisualRegressionResult, RendererError>
    where
        F: FnOnce() -> Result<DynamicImage, RendererError>,
    {
        let actual = render_fn()?;
        
        let baseline = if let Some(path) = baseline_path {
            DynamicImage::ImageRgba8(image::open(path).map_err(|e| RendererError::ImageError(e.to_string()))?.to_rgba8())
        } else {
            let baseline_path = self.config.baseline_dir.join(format!("{}.png", test_name));
            if baseline_path.exists() {
                DynamicImage::ImageRgba8(image::open(&baseline_path).map_err(|e| RendererError::ImageError(e.to_string()))?.to_rgba8())
            } else {
                // First run - save as baseline
                fs::create_dir_all(&self.config.baseline_dir)?;
                let baseline_path = self.config.baseline_dir.join(format!("{}.png", test_name));
                actual.save(&baseline_path).map_err(|e| RendererError::ImageError(e.to_string()))?;
                
                return Ok(VisualRegressionResult {
                    test_name: test_name.to_string(),
                    passed: true,
                    diff_percentage: 0.0,
                    total_pixels: actual.width() * actual.height(),
                    diff_pixels: 0,
                    diff_image_path: None,
                    baseline_image_path: baseline_path.clone(),
                    actual_image_path: baseline_path,
                    error_message: None,
                });
            }
        };
        
        self.compare_images(test_name, &actual, &baseline)
    }
    
    /// Calculate pixel difference (0.0 to 1.0)
    fn pixel_diff(&self, a: &image::Rgba<u8>, b: &image::Rgba<u8>) -> f32 {
        if self.config.ignore_aa {
            // Use perceptual difference that's more tolerant to anti-aliasing
            let dr = (a[0] as f32 - b[0] as f32).abs() / 255.0;
            let dg = (a[1] as f32 - b[1] as f32).abs() / 255.0;
            let db = (a[2] as f32 - b[2] as f32).abs() / 255.0;
            let da = (a[3] as f32 - b[3] as f32).abs() / 255.0;
            
            // Weighted color difference (luminance-weighted)
            (0.299 * dr + 0.587 * dg + 0.114 * db + 0.1 * da).min(1.0)
        } else {
            // Simple Euclidean distance in RGBA space
            let dr = (a[0] as f32 - b[0] as f32).abs() / 255.0;
            let dg = (a[1] as f32 - b[1] as f32).abs() / 255.0;
            let db = (a[2] as f32 - b[2] as f32).abs() / 255.0;
            let da = (a[3] as f32 - b[3] as f32).abs() / 255.0;
            
            ((dr * dr + dg * dg + db * db + da * da) / 4.0).sqrt().min(1.0)
        }
    }
    
    /// Get all results
    pub fn results(&self) -> &[VisualRegressionResult] {
        &self.results
    }
    
    /// Generate HTML report
    pub fn generate_report(&self, output_path: &Path) -> Result<(), RendererError> {
        let mut html = String::new();
        html.push_str("<!DOCTYPE html>\n<html>\n<head>\n    <title>Visual Regression Test Report</title>\n    <style>\n        body { font-family: monospace; margin: 20px; }\n        .test { margin: 20px 0; padding: 10px; border: 1px solid #ccc; }\n        .passed { border-color: green; background: #e8f5e9; }\n        .failed { border-color: red; background: #fdeaea; }\n        img { max-width: 400px; margin: 5px; }\n        .images { display: flex; flex-wrap: wrap; }\n        .stats { margin: 10px 0; }\n    </style>\n</head>\n<body>\n    <h1>Visual Regression Test Report</h1>\n");
        
        let passed = self.results.iter().filter(|r| r.passed).count();
        let failed = self.results.iter().filter(|r| !r.passed).count();
        
        html.push_str(&format!(
            "<p>Total: {} | Passed: {} | Failed: {}</p>",
            self.results.len(), passed, failed
        ));
        
        for result in &self.results {
            let class = if result.passed { "passed" } else { "failed" };
            let status = if result.passed { "PASSED" } else { "FAILED" };
            let _error_msg = result.error_message.as_deref().unwrap_or("");
            let baseline_path = result.baseline_image_path.display().to_string();
            let actual_path = result.actual_image_path.display().to_string();
            let _diff_path = result.diff_image_path.as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "".to_string());
            
            html.push_str(&format!(
r#"
<div class="test {class}">
    <h2>{name} - {status}</h2>
    <div class="stats">
        <strong>Diff:</strong> {diff:.2}% ({diff_pixels}/{total} pixels)
        {error}
    </div>
    <div class="images">
        <div>
            <p>Baseline</p>
            <img src="{baseline}">
        </div>
        <div>
            <p>Actual</p>
            <img src="{actual}">
        </div>
        <div>
            <p>Diff</p>
            <img src="{diff_path}">
        </div>
    </div>
</div>
"#,
                class = if result.passed { "passed" } else { "failed" },
                name = result.test_name,
                status = if result.passed { "PASSED" } else { "FAILED" },
                diff = result.diff_percentage,
                diff_pixels = result.diff_pixels,
                total = result.total_pixels,
                error = result.error_message.as_deref().unwrap_or(""),
                baseline = result.baseline_image_path.display().to_string(),
                actual = result.actual_image_path.display().to_string(),
                diff_path = result.diff_image_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "".to_string()),
            ));
        }
        
        html.push_str("</body></html>");
        fs::write(output_path, html).map_err(|e| RendererError::IoError(e.to_string()))?;
        Ok(())
    }
    
    /// Clear results
    pub fn clear(&mut self) {
        self.results.clear();
    }
}

/// Visual regression error types
#[derive(Debug, thiserror::Error)]
pub enum VisualRegressionError {
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Image error: {0}")]
    ImageError(String),
}

impl From<std::io::Error> for VisualRegressionError {
    fn from(e: std::io::Error) -> Self {
        VisualRegressionError::IoError(e.to_string())
    }
}

impl From<image::ImageError> for VisualRegressionError {
    fn from(e: image::ImageError) -> Self {
        VisualRegressionError::ImageError(e.to_string())
    }
}

impl From<VisualRegressionError> for RendererError {
    fn from(e: VisualRegressionError) -> Self {
        match e {
            VisualRegressionError::IoError(s) => RendererError::IoError(s),
            VisualRegressionError::ImageError(s) => RendererError::ImageError(s),
        }
    }
}

/// Helper for capturing framebuffer in headless rendering
#[allow(dead_code)]
pub struct FrameCapture {
    width: u32,
    height: u32,
}

impl FrameCapture {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageBuffer, Rgba};
    
    #[test]
    fn test_pixel_diff_identical() {
        let config = VisualRegressionConfig::default();
        let tester = VisualRegressionTester::new(config);
        
        let a = Rgba([100, 150, 200, 255]);
        let b = Rgba([100, 150, 200, 255]);
        let diff = tester.pixel_diff(&a, &b);
        assert_eq!(diff, 0.0);
    }
    
    #[test]
    fn test_pixel_diff_different() {
        let config = VisualRegressionConfig::default();
        let tester = VisualRegressionTester::new(config);
        
        let a = Rgba([100, 150, 200, 255]);
        let b = Rgba([150, 100, 150, 255]);
        let diff = tester.pixel_diff(&a, &b);
        assert!(diff > 0.0);
        assert!(diff <= 1.0);
    }
    
    #[test]
    fn test_visual_regression_baseline_creation() {
        let config = VisualRegressionConfig {
            baseline_dir: PathBuf::from("/tmp/test_baselines"),
            output_dir: PathBuf::from("/tmp/test_output"),
            ..Default::default()
        };
        
        let mut tester = VisualRegressionTester::new(config);
        
        let img = DynamicImage::ImageRgba8(ImageBuffer::from_fn(10, 10, |x, y| {
            Rgba([x as u8 * 25, y as u8 * 25, 128, 255])
        }));
        
        let result = tester.test_render("test_pattern", || Ok(img.clone()), None).unwrap();
        assert!(result.passed);
        assert_eq!(result.diff_percentage, 0.0);
    }
}