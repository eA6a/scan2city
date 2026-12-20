//! Primitive types for engineering-spatial

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 3D point
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point3D {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Point3D {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl From<[f64; 3]> for Point3D {
    fn from(arr: [f64; 3]) -> Self {
        Self::new(arr[0], arr[1], arr[2])
    }
}

impl From<Point3D> for [f64; 3] {
    fn from(pt: Point3D) -> Self {
        [pt.x, pt.y, pt.z]
    }
}

/// 2D point
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

impl Point2D {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Geographic coordinate (lat, lon, height)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeographicCoord {
    pub latitude: f64,
    pub longitude: f64,
    pub height: Option<f64>,
}

impl GeographicCoord {
    pub fn new(lat: f64, lon: f64, height: Option<f64>) -> Self {
        Self { latitude: lat, longitude: lon, height }
    }

    pub fn to_degrees(&self) -> (f64, f64) {
        (self.latitude, self.longitude)
    }
}

/// Projected coordinate (easting, northing, elevation)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ProjectedCoord {
    pub easting: f64,
    pub northing: f64,
    pub elevation: Option<f64>,
}

impl ProjectedCoord {
    pub fn new(easting: f64, northing: f64, elevation: Option<f64>) -> Self {
        Self { easting, northing, elevation }
    }
}

/// Coordinate tuple for generic use
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Coordinate {
    XY(f64, f64),
    XYZ(f64, f64, f64),
}

impl Coordinate {
    pub fn x(&self) -> f64 {
        match self { Coordinate::XY(x, _) | Coordinate::XYZ(x, _, _) => *x }
    }

    pub fn y(&self) -> f64 {
        match self { Coordinate::XY(_, y) | Coordinate::XYZ(_, y, _) => *y }
    }

    pub fn z(&self) -> Option<f64> {
        match self { Coordinate::XYZ(_, _, z) => Some(*z), _ => None }
    }
}

/// Feature ID (UUID v7)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FeatureId(pub Uuid);

impl FeatureId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn nil() -> Self {
        Self(Uuid::nil())
    }
}

impl Default for FeatureId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for FeatureId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<Uuid> for FeatureId {
    fn from(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl From<FeatureId> for Uuid {
    fn from(id: FeatureId) -> Self {
        id.0
    }
}