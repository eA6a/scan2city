//! PROJ wrapper for coordinate transformations

#[cfg(feature = "proj")]
use proj::Proj;

#[cfg(not(feature = "proj"))]
mod proj_stub {
    
    use crate::transform::TransformError;

    /// Without the `proj` feature there is no transformation to run, so none can be created.
    pub struct Proj;

    impl Proj {
        pub fn new(_pipeline: &str) -> Result<Self, TransformError> {
            Err(TransformError::ProjError("built without the `proj` feature".to_string()))
        }

        pub fn transform(&self, _xyz: &mut [f64; 3]) -> Result<(), TransformError> {
            Err(TransformError::ProjError("built without the `proj` feature".to_string()))
        }
    }
}

#[cfg(feature = "proj")]
pub use proj::Proj;

#[cfg(not(feature = "proj"))]
pub use proj_stub::Proj;