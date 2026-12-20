//! Engineering QA/QC
//!
//! Quality assurance and quality control for engineering geospatial data.
//! Includes RMSE computation, checkpoint validation, ISPRS/ASPRS accuracy
//! classification, and validation report generation.

pub mod primitives;
pub mod rmse;
pub mod checkpoint;
pub mod accuracy;
pub mod report;

pub use primitives::*;
pub use rmse::*;
pub use checkpoint::*;
pub use accuracy::*;
pub use report::*;