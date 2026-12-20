//! Coordinate Reference System (CRS) definitions and management

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// CRS type hierarchy
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum CrsType {
    /// Geographic (lat/lon/height) — e.g., WGS84 (EPSG:4326), NAD83 (EPSG:4269)
    Geographic(GeographicCrs),
    /// Projected (easting/northing/elevation) — e.g., UTM zones, State Plane, NZTM2000
    Projected(ProjectedCrs),
    /// Geocentric (X/Y/Z from Earth center) — e.g., WGS84 geocentric (EPSG:4978)
    Geocentric(GeocentricCrs),
    /// Local Engineering (site calibration) — arbitrary origin, orientation, scale
    LocalEngineering(LocalEngineeringCrs),
    /// Compound (horizontal + vertical) — e.g., NZGD2000 + NZVD2016
    Compound(CompoundCrs),
}

/// Geographic CRS (lat/lon)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeographicCrs {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub datum: HorizontalDatum,
    pub prime_meridian: PrimeMeridian,
    pub unit: AngularUnit,
    pub axis_order: AxisOrder,
    pub epoch: Option<f64>,
}

/// Projected CRS (easting/northing)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectedCrs {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub base_geographic_crs: GeographicCrs,
    pub projection: Projection,
    pub unit: LinearUnit,
    pub axis_order: AxisOrder,
    pub epoch: Option<f64>,
}

/// Geocentric CRS (X/Y/Z)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeocentricCrs {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub datum: HorizontalDatum,
    pub unit: LinearUnit,
    pub axis_order: AxisOrder,
    pub epoch: Option<f64>,
}

/// Local Engineering CRS (site calibration)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalEngineeringCrs {
    pub name: String,
    pub description: String,
    pub origin: LocalOrigin,
    pub orientation: f64,           // Rotation from parent grid north (degrees)
    pub scale: f64,                 // Scale factor (1.0 = no distortion)
    pub parent_crs: Box<CrsType>,   // Usually a ProjectedCrs
    pub vertical_datum: Option<VerticalDatum>,
    pub epoch: Option<f64>,
}

/// Compound CRS (horizontal + vertical)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompoundCrs {
    pub horizontal: Box<CrsType>,
    pub vertical: VerticalCrs,
    pub name: String,
}

/// Vertical CRS
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalCrs {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub datum: VerticalDatum,
    pub unit: LinearUnit,
    pub axis_direction: VerticalAxisDirection,
}

/// Horizontal datum definition
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HorizontalDatum {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub ellipsoid: Ellipsoid,
    pub realization: Option<String>,
    pub is_dynamic: bool,
    pub plate: Option<String>,
}

/// Vertical datum definition
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerticalDatum {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub datum_type: VerticalDatumType,
    pub realization: Option<String>,
    pub geoid_model: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerticalDatumType {
    Geoidal,
    Orthometric,
    Ellipsoidal,
    Tidal,
    Other,
}

/// Ellipsoid definition
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ellipsoid {
    pub authority: String,
    pub code: u32,
    pub name: String,
    pub semi_major_axis: f64,
    pub inverse_flattening: f64,
}

/// Prime meridian
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrimeMeridian {
    Greenwich,
    Paris,
    Other(i32), // longitude offset from Greenwich in arc-seconds * 1000
}

/// Angular unit
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AngularUnit {
    Degree,
    Gradian,
    Radian,
}

/// Linear unit
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinearUnit {
    Metre,
    Foot,
    USFoot,
}

/// Axis order
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AxisOrder {
    LatLon,
    LonLat,
    EastingNorthing,
    NorthingEasting,
    XYZ,
    ZXY,
}

/// Vertical axis direction
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerticalAxisDirection {
    Up,
    Down,
}

/// Projection definition
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Projection {
    pub method: ProjectionMethod,
    pub parameters: HashMap<String, f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectionMethod {
    TransverseMercator,
    UniversalTransverseMercator,
    HotineObliqueMercator,
    LambertConformalConic,
    LambertAzimuthalEqualArea,
    AlbersEqualArea,
    Stereographic,
    Mercator,
    ObliqueMercator,
    CassiniSoldner,
    Krovak,
}

/// Local origin definition
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalOrigin {
    pub control_point_id: Uuid,
    pub authoritative_coord: crate::primitives::Point3D,
    pub local_coord: crate::primitives::Point3D,
}

/// CRS reference (lightweight, for embedding in geometries)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrsRef {
    pub authority: String,
    pub code: u32,
    pub epoch: Option<f64>,
    pub vertical_datum: Option<String>,
    pub geoid_model: Option<String>,
}

impl CrsRef {
    pub fn new(authority: String, code: u32) -> Self {
        Self { authority, code, epoch: None, vertical_datum: None, geoid_model: None }
    }

    pub fn wgs84() -> Self {
        Self::new("EPSG".to_string(), 4326)
    }

    pub fn utm_zone(zone: u32, northern: bool) -> Self {
        let code = if northern { 32600 + zone } else { 32700 + zone };
        Self::new("EPSG".to_string(), code)
    }

    pub fn with_epoch(mut self, epoch: f64) -> Self {
        self.epoch = Some(epoch); self
    }

    pub fn with_vertical_datum(mut self, datum: String) -> Self {
        self.vertical_datum = Some(datum); self
    }

    pub fn with_geoid_model(mut self, model: String) -> Self {
        self.geoid_model = Some(model); self
    }

    pub fn is_geographic(&self) -> bool {
        self.authority == "EPSG" && self.code == 4326
    }

    pub fn is_projected(&self) -> bool {
        self.authority == "EPSG" && ((32601..=32660).contains(&self.code) || (32701..=32760).contains(&self.code))
    }
}

impl std::fmt::Display for CrsRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.authority, self.code)?;
        if let Some(epoch) = self.epoch {
            write!(f, "@{}", epoch)?;
        }
        Ok(())
    }
}

/// Predefined ellipsoids
pub mod ellipsoids {
    use super::Ellipsoid;

    pub fn wgs84() -> Ellipsoid {
        Ellipsoid { authority: "EPSG".to_string(), code: 7030, name: "WGS 84".to_string(), semi_major_axis: 6_378_137.0, inverse_flattening: 298.257_223_563 }
    }

    pub fn grs80() -> Ellipsoid {
        Ellipsoid { authority: "EPSG".to_string(), code: 7019, name: "GRS 1980".to_string(), semi_major_axis: 6_378_137.0, inverse_flattening: 298.257_222_101 }
    }
}

/// Predefined datums
pub mod datums {
    use super::{HorizontalDatum, VerticalDatum, VerticalDatumType};

    pub fn wgs84() -> HorizontalDatum {
        HorizontalDatum { authority: "EPSG".to_string(), code: 6326, name: "World Geodetic System 1984".to_string(), ellipsoid: crate::ellipsoids::wgs84(), realization: Some("G1762".to_string()), is_dynamic: true, plate: Some("Global".to_string()) }
    }

    pub fn nad83_2011() -> HorizontalDatum {
        HorizontalDatum { authority: "EPSG".to_string(), code: 1116, name: "NAD83 (2011)".to_string(), ellipsoid: crate::ellipsoids::grs80(), realization: Some("2011".to_string()), is_dynamic: true, plate: Some("North America".to_string()) }
    }

    pub fn nzgd2000() -> HorizontalDatum {
        HorizontalDatum { authority: "EPSG".to_string(), code: 6167, name: "New Zealand Geodetic Datum 2000".to_string(), ellipsoid: crate::ellipsoids::grs80(), realization: None, is_dynamic: false, plate: Some("Pacific".to_string()) }
    }

    pub fn egm2008() -> VerticalDatum {
        VerticalDatum { authority: "EPSG".to_string(), code: 1027, name: "EGM2008 geoid".to_string(), datum_type: VerticalDatumType::Geoidal, realization: Some("EGM2008".to_string()), geoid_model: Some("egm08_25".to_string()) }
    }

    pub fn geoid18() -> VerticalDatum {
        VerticalDatum { authority: "EPSG".to_string(), code: 1031, name: "GEOID18".to_string(), datum_type: VerticalDatumType::Geoidal, realization: Some("GEOID18".to_string()), geoid_model: Some("geoid18".to_string()) }
    }

    pub fn nzvd2016() -> VerticalDatum {
        VerticalDatum { authority: "EPSG".to_string(), code: 1169, name: "NZVD2016".to_string(), datum_type: VerticalDatumType::Orthometric, realization: Some("NZVD2016".to_string()), geoid_model: Some("nzgeoid2016".to_string()) }
    }
}

/// Predefined CRS
pub mod predefined {
    use super::{CrsType, GeographicCrs, ProjectedCrs, Projection, ProjectionMethod, LinearUnit, AxisOrder, AngularUnit, PrimeMeridian};
    use super::datums::{wgs84 as wgs84_datum, nzgd2000};
    
    use std::collections::HashMap;

    pub fn wgs84_geo() -> CrsType {
        CrsType::Geographic(GeographicCrs {
            authority: "EPSG".to_string(), code: 4326, name: "WGS 84".to_string(),
            datum: wgs84_datum(), prime_meridian: PrimeMeridian::Greenwich,
            unit: AngularUnit::Degree, axis_order: AxisOrder::LatLon, epoch: Some(2020.0),
        })
    }

    pub fn utm_zone(zone: u32, northern: bool) -> CrsType {
        let code = if northern { 32600 + zone } else { 32700 + zone };
        let hemi = if northern { "N" } else { "S" };
        let mut params = HashMap::new();
        params.insert("zone".to_string(), zone as f64);
        params.insert("hemisphere".to_string(), if northern { 1.0 } else { 0.0 });

        CrsType::Projected(ProjectedCrs {
            authority: "EPSG".to_string(), code, name: format!("WGS 84 / UTM zone {}{}", zone, hemi),
            base_geographic_crs: GeographicCrs {
                authority: "EPSG".to_string(), code: 4326, name: "WGS 84".to_string(),
                datum: super::datums::wgs84(), prime_meridian: PrimeMeridian::Greenwich,
                unit: AngularUnit::Degree, axis_order: AxisOrder::LatLon, epoch: Some(2020.0),
            },
            projection: Projection { method: ProjectionMethod::UniversalTransverseMercator, parameters: params },
            unit: LinearUnit::Metre, axis_order: AxisOrder::EastingNorthing, epoch: Some(2020.0),
        })
    }

    pub fn nztm2000() -> CrsType {
        CrsType::Projected(ProjectedCrs {
            authority: "EPSG".to_string(), code: 2193, name: "NZGD2000 / New Zealand Transverse Mercator 2000".to_string(),
            base_geographic_crs: GeographicCrs {
                authority: "EPSG".to_string(), code: 4167, name: "NZGD2000".to_string(),
                datum: nzgd2000(), prime_meridian: PrimeMeridian::Greenwich,
                unit: AngularUnit::Degree, axis_order: AxisOrder::LatLon, epoch: Some(2000.0),
            },
            projection: Projection {
                method: ProjectionMethod::TransverseMercator,
                parameters: {
                    let mut m = HashMap::new();
                    m.insert("latitude_of_origin".to_string(), 0.0);
                    m.insert("central_meridian".to_string(), 173.0);
                    m.insert("scale_factor".to_string(), 0.9996);
                    m.insert("false_easting".to_string(), 1_600_000.0);
                    m.insert("false_northing".to_string(), 10_000_000.0);
                    m
                }
            },
            unit: LinearUnit::Metre, axis_order: AxisOrder::EastingNorthing, epoch: Some(2000.0),
        })
    }
}