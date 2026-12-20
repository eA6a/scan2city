//! GNSS observation processing and baseline computation

use crate::control::BaselineVector;
use engineering_geometry::primitives::*;
use engineering_spatial::primitives::{Coordinate, ProjectedCoord};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// GNSS session
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GnssSession {
    pub id: FeatureId,
    pub name: String,
    pub start_time: chrono::DateTime<chrono::Utc>,
    pub end_time: chrono::DateTime<chrono::Utc>,
    pub receivers: Vec<GnssReceiver>,
    pub satellites: Vec<Satellite>,
    pub processing_options: ProcessingOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GnssReceiver {
    pub id: FeatureId,
    pub point_id: FeatureId,
    pub antenna_type: String,
    pub antenna_height: f64,
    pub receiver_type: String,
    pub firmware: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Satellite {
    pub prn: u32,
    pub system: GnssSystem,
    pub elevation: f64,
    pub azimuth: f64,
    pub snr: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GnssSystem {
    GPS,
    GLONASS,
    Galileo,
    BeiDou,
    QZSS,
    IRNSS,
    SBAS,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessingOptions {
    pub elevation_mask: f64,       // degrees
    pub snr_mask: f64,
    pub max_pdop: f64,
    pub ionosphere_model: IonosphereModel,
    pub troposphere_model: TroposphereModel,
    pub ambiguity_resolution: AmbiguityResolution,
    pub frequency: FrequencyStrategy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IonosphereModel {
    None,
    Broadcast,
    SBAS,
    DualFrequency,
    IONEX,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TroposphereModel {
    None,
    Saastamoinen,
    Hopfield,
    VMF1,
    Custom(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AmbiguityResolution {
    Float,
    Fixed,
    Best,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrequencyStrategy {
    L1Only,
    L1L2,
    L1L2L5,
    AllAvailable,
}

/// Baseline computation from double differences
pub struct BaselineProcessor {
    options: ProcessingOptions,
}

impl BaselineProcessor {
    pub fn new(options: ProcessingOptions) -> Self {
        Self { options }
    }

    /// Mean of the baseline components already solved per observation, with their scatter.
    /// Carrier phases are not processed (no double differences or ambiguity resolution).
    pub fn compute_baseline(
        &self,
        rover: &GnssReceiver,
        base: &GnssReceiver,
        observations: &[CarrierPhaseObs],
    ) -> Result<BaselineVector, GnssError> {
        let used: Vec<&CarrierPhaseObs> = observations.iter().filter(|o| o.snr >= self.options.snr_mask).collect();
        if used.len() < 4 {
            return Err(GnssError::InsufficientSatellites(used.len() as u32));
        }
        let n = used.len() as f64;
        let mean_std = |get: fn(&CarrierPhaseObs) -> f64| {
            let mean = used.iter().map(|o| get(o)).sum::<f64>() / n;
            (mean, (used.iter().map(|o| (get(o) - mean).powi(2)).sum::<f64>() / n).sqrt())
        };
        let ((dx, std_dx), (dy, std_dy), (dz, std_dz)) = (mean_std(|o| o.dx), mean_std(|o| o.dy), mean_std(|o| o.dz));

        Ok(BaselineVector {
            from_point: base.point_id,
            to_point: rover.point_id,
            dx,
            dy,
            dz,
            std_dx,
            std_dy,
            std_dz,
            correlation: [[0.0; 3]; 3], // not estimated
        })
    }

    /// Not implemented here: use [`crate::control::ControlNetwork::adjust`].
    pub fn adjust_network(
        &self,
        _baselines: &[BaselineVector],
        _fixed_points: &[FeatureId],
    ) -> Result<Vec<AdjustedPoint>, GnssError> {
        Err(GnssError::NotImplemented)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CarrierPhaseObs {
    pub satellite: Satellite,
    pub epoch: chrono::DateTime<chrono::Utc>,
    pub frequency: u32,
    pub phase: f64,      // cycles
    pub snr: f64,
    pub dx: f64,         // computed baseline component
    pub dy: f64,
    pub dz: f64,
    pub ambiguity: f64,  // cycles
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdjustedPoint {
    pub point_id: FeatureId,
    pub coordinate: ProjectedCoord,
    pub std_dev: (f64, f64, f64), // N, E, U
    pub correlation: [[f64; 3]; 3],
}

/// PPP (Precise Point Positioning)
pub struct PppProcessor {
    options: ProcessingOptions,
}

impl PppProcessor {
    pub fn new(options: ProcessingOptions) -> Self {
        Self { options }
    }

    /// Process single receiver with precise orbits/clocks
    pub fn process(&self, _receiver: &GnssReceiver, _observations: &[CarrierPhaseObs]) -> Result<ProjectedCoord, GnssError> {
        // PPP implementation would:
        // 1. Use precise orbits and clocks (IGS)
        // 2. Apply ionosphere-free combination
        // 3. Estimate troposphere, receiver clock, ambiguities
        // 4. Converge to cm-level

        Err(GnssError::NotImplemented)
    }
}

/// RTK (Real-Time Kinematic) processor
pub struct RtkProcessor {
    options: ProcessingOptions,
    base_station: Option<GnssReceiver>,
}

impl RtkProcessor {
    pub fn new(options: ProcessingOptions) -> Self {
        Self { options, base_station: None }
    }

    pub fn set_base(&mut self, base: GnssReceiver) {
        self.base_station = Some(base);
    }

    /// Process rover observations with base corrections
    pub fn process_epoch(
        &mut self,
        _rover: &GnssReceiver,
        _rover_obs: &[CarrierPhaseObs],
        _base_obs: &[CarrierPhaseObs],
    ) -> Result<ProjectedCoord, GnssError> {
        if self.base_station.is_none() {
            return Err(GnssError::NoBaseStation);
        }

        // 1. Form double differences
        // 2. Resolve integer ambiguities (LAMBDA method)
        // 3. Compute fixed solution
        // 4. Validate with ratio test

        Err(GnssError::NotImplemented)
    }
}

#[derive(Debug, Error)]
pub enum GnssError {
    #[error("Insufficient satellites: {0}")]
    InsufficientSatellites(u32),
    #[error("No base station configured")]
    NoBaseStation,
    #[error("Ambiguity resolution failed")]
    AmbiguityFailed,
    #[error("Convergence not achieved")]
    ConvergenceFailed,
    #[error("Invalid observation data: {0}")]
    InvalidObservation(String),
    #[error("Not implemented")]
    NotImplemented,
    #[error("Processing failed: {0}")]
    ProcessingFailed(String),
}

impl Default for ProcessingOptions {
    fn default() -> Self {
        Self {
            elevation_mask: 15.0,
            snr_mask: 35.0,
            max_pdop: 5.0,
            ionosphere_model: IonosphereModel::DualFrequency,
            troposphere_model: TroposphereModel::Saastamoinen,
            ambiguity_resolution: AmbiguityResolution::Fixed,
            frequency: FrequencyStrategy::L1L2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_processing_options_default() {
        let opts = ProcessingOptions::default();
        assert_eq!(opts.elevation_mask, 15.0);
        assert_eq!(opts.ambiguity_resolution, AmbiguityResolution::Fixed);
    }
}