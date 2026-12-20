//! Engineering Terrain
//!
//! Terrain engineering: DTM/DSM/TIN surfaces, breaklines, contours,
//! profiles, cross-sections, cut/fill volumes, surface comparison.

pub mod primitives;
pub mod surface;
pub mod analysis;
pub mod volume;
pub mod tin;
pub mod contour;
pub mod profile;
pub mod section;
pub mod comparison;
pub mod earthwork;

// Re-exports - explicit to avoid ambiguous glob re-exports
// Note: tin_contours is only re-exported from analysis (tin module has internal implementation)
// Note: SurfaceReference is only re-exported from comparison (volume module has its own)
pub use primitives::*;
pub use surface::*;
pub use analysis::{
    ContourLine, ContourParams, ContourSmoothing,
    SlopeAspectGrid, HillshadeGrid, CurvatureGrid, ViewshedResult, WatershedResult,
    tin_contours, grid_contours, grid_slope_aspect, grid_hillshade, grid_curvature,
    AnalysisError,
};
pub use volume::{
    CutFillResult, SurfaceReference as VolumeSurfaceReference,
    VolumeParams, VolumeMethod,
    MassHaulPoint, MassHaulDiagram,
    tin_cut_fill, tin_volume_above_datum, tin_volume_vs_reference,
    prism_volume, pyramid_volume, frustum_volume, prismoidal_volume, average_end_area_volume,
    generate_mass_haul, EarthworkReport, earthwork_balance,
    VolumeError,
};
pub use tin::{
    BreaklineType, Breakline, EngineeringTIN, TinBuilder,
    interpolate, TinError,
};
pub use contour::{
    ContourDataset,
    generate_tin_contours, generate_grid_contours, smooth_contours, label_contours,
    filter_contours_by_length, filter_contours_by_elevation, merge_adjacent_contours,
    ContourError,
};
pub use profile::{
    ProfilePoint, Profile, ProfileParams, SlopeUnits, ProfileInterpolation,
    tin_profile, grid_profile, tin_multi_offset_profile,
    ProfileError,
};
pub use section::{
    CrossSectionPoint, CrossSection, SectionParams,
    tin_cross_sections, grid_cross_sections, tin_cross_sections_at_stations,
    SectionError,
};
pub use comparison::{
    SurfaceComparison, SurfaceReference,
    ComparisonStatistics, ChangePolygon, ChangeType,
    compare_tins, compare_grids, compare_tin_grid,
    dtm_dsm_comparison, existing_vs_design, change_detection,
    ComparisonError,
};