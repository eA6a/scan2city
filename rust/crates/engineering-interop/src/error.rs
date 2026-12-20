//! Error types for interoperability

use thiserror::Error;

/// Interoperability errors
#[derive(Debug, Error)]
pub enum InteropError {
    #[error("XML parsing error: {0}")]
    XmlParse(#[from] quick_xml::Error),
    
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    
    #[cfg(feature = "geopackage")]
    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    
    #[error("Unsupported format: {0}")]
    UnsupportedFormat(String),
    
    #[error("Missing required element: {0}")]
    MissingElement(String),
    
    #[error("Invalid geometry: {0}")]
    InvalidGeometry(String),
    
    #[error("Coordinate reference system mismatch: {0}")]
    CrsMismatch(String),
    
    #[error("Unsupported feature: {0}")]
    UnsupportedFeature(String),
    
    #[error("Conversion error: {0}")]
    Conversion(String),
    
    #[error("GDAL error: {0}")]
    #[cfg(feature = "gdal")]
    Gdal(String),
    
    #[error("Missing required attribute: {0}")]
    MissingAttribute(String),
    
    #[error("Invalid attribute value: {0}")]
    InvalidAttribute(String),
    
    #[error("XML attribute error: {0}")]
    XmlAttr(#[from] quick_xml::events::attributes::AttrError),
    
    #[cfg(feature = "geopackage")]
    #[error("Rusqlite error: {0}")]
    Rusqlite(#[from] rusqlite::Error),
    
    #[error("GDAL error: {0}")]
    Gdal(String),
}

/// Result type for interoperability operations
pub type InteropResult<T> = Result<T, InteropError>;