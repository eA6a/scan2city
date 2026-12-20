//! Drainage engineering: stormwater, hydrology, hydraulic design

use crate::primitives::*;
use engineering_geometry::primitives::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Drainage network design and analysis
pub struct DrainageNetwork {
    pub id: FeatureId,
    pub name: String,
    pub pipes: Vec<DrainagePipe>,
    pub structures: Vec<DrainageStructure>,
    pub basins: Vec<DrainageBasin>,
    pub outfalls: Vec<Outfall>,
}

impl DrainageNetwork {
    pub fn new(name: String) -> Self {
        Self {
            id: FeatureId::new(),
            name,
            pipes: Vec::new(),
            structures: Vec::new(),
            basins: Vec::new(),
            outfalls: Vec::new(),
        }
    }

    pub fn add_pipe(&mut self, pipe: DrainagePipe) {
        self.pipes.push(pipe);
    }

    pub fn add_structure(&mut self, structure: DrainageStructure) {
        self.structures.push(structure);
    }

    pub fn add_basin(&mut self, basin: DrainageBasin) {
        self.basins.push(basin);
    }

    pub fn add_outfall(&mut self, outfall: Outfall) {
        self.outfalls.push(outfall);
    }
}

/// Outfall point
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outfall {
    pub id: FeatureId,
    pub name: String,
    pub location: Point3DElevation,
    pub invert_elevation: f64,
    pub receiving_water: String,
    pub tide_gate: bool,
}

/// Hydrologic analysis using Rational Method
pub struct RationalMethodAnalyzer;

impl RationalMethodAnalyzer {
    /// Compute peak runoff: Q = C * I * A / 360
    /// Q = peak flow (m³/s), C = runoff coefficient, I = intensity (mm/hr), A = area (ha)
    pub fn peak_flow(
        basin: &DrainageBasin,
        storm: &DesignStorm,
    ) -> f64 {
        let area_ha = basin.area / 10000.0; // m² to ha
        let intensity = storm.intensity; // mm/hr
        let c = basin.runoff_coefficient;
        
        // Rational formula: Q = C * I * A / 360
        // where I is in mm/hr, A is in ha, Q is in m³/s
        c * intensity * area_ha / 360.0
    }

    /// Time of concentration in minutes, for a flow path `length` metres long with a mean
    /// slope in m/m. No minimum is applied.
    pub fn time_of_concentration(
        basin: &DrainageBasin,
        method: TcMethod,
        length: f64,
        slope: f64,
    ) -> Result<f64, DrainageError> {
        if !(length > 0.0 && slope > 0.0) {
            return Err(DrainageError::InsufficientData("flow path length and slope must be positive".to_string()));
        }
        match method {
            TcMethod::Kirpich => Ok(0.0195 * length.powf(0.77) * slope.powf(-0.385)),
            // 1.8 (1.1 - C) L^0.5 / S^(1/3), L in feet and S in percent
            TcMethod::FAA => Ok(1.8 * (1.1 - basin.runoff_coefficient) * (length / 0.3048).sqrt() / (slope * 100.0).cbrt()),
            TcMethod::SCS => Err(DrainageError::InsufficientData("the SCS lag method needs a curve number, which basins do not carry".to_string())),
            TcMethod::Custom(_) => Err(DrainageError::InsufficientData("custom formulas are not implemented".to_string())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TcMethod {
    Kirpich,
    FAA,
    SCS,
    Custom(String),
}

const G: f64 = 9.81;

/// Root of an increasing function between `lo` and `hi`.
fn bisect(mut lo: f64, mut hi: f64, f: impl Fn(f64) -> f64) -> f64 {
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if f(mid) < 0.0 { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi)
}

/// Root of an increasing function of depth, over any range.
fn solve_depth(f: impl Fn(f64) -> f64) -> Result<f64, DrainageError> {
    let mut hi = 1.0;
    while !(f(hi) >= 0.0) {
        hi *= 2.0;
        if hi > 1e6 {
            return Err(DrainageError::ConvergenceFailed);
        }
    }
    Ok(bisect(0.0, hi, f))
}

/// Flow area, wetted perimeter and top width of a circular pipe at a depth (metres).
pub(crate) fn wetted(d: f64, depth: f64) -> (f64, f64, f64) {
    let theta = 2.0 * (1.0 - 2.0 * (depth / d).clamp(0.0, 1.0)).acos();
    (d * d / 8.0 * (theta - theta.sin()), d * theta / 2.0, d * (theta / 2.0).sin())
}

fn manning(area: f64, perimeter: f64, n: f64, slope: f64) -> f64 {
    if perimeter > 0.0 { area / n * (area / perimeter).powf(2.0 / 3.0) * slope.sqrt() } else { 0.0 }
}

/// Manning flow of a full circular pipe, m³/s.
pub(crate) fn full_flow(d: f64, n: f64, slope: f64) -> f64 {
    let (a, p, _) = wetted(d, d);
    manning(a, p, n, slope)
}

/// Manning normal depth in a circular pipe; the diameter when the pipe runs full.
pub(crate) fn normal_depth(d: f64, n: f64, slope: f64, flow: f64) -> f64 {
    if flow <= 0.0 {
        0.0
    } else if flow >= full_flow(d, n, slope) {
        d
    } else {
        bisect(0.0, d, |y| {
            let (a, p, _) = wetted(d, y);
            manning(a, p, n, slope) - flow
        })
    }
}

/// Depth where Q² T = g A³ in a circular pipe.
fn critical_depth(d: f64, flow: f64) -> f64 {
    if flow <= 0.0 {
        return 0.0;
    }
    bisect(0.0, d, |y| {
        let (a, _, t) = wetted(d, y);
        G * a * a * a - flow * flow * t
    })
}

/// Diameter (m) and slope of a circular pipe laid downhill; nothing else is implemented.
fn pipe_geometry(pipe: &DrainagePipe) -> Result<(f64, f64), DrainageError> {
    if pipe.pipe_type != DrainagePipeType::Circular {
        return Err(DrainageError::HydraulicFailed(format!("{:?} sections are not implemented", pipe.pipe_type)));
    }
    let slope = (pipe.start_invert - pipe.end_invert) / pipe.length;
    if !(pipe.diameter > 0.0 && pipe.length > 0.0 && pipe.manning_n > 0.0 && slope > 0.0) {
        return Err(DrainageError::HydraulicFailed(format!("pipe {:?} needs a positive diameter, length, roughness and fall", pipe.id)));
    }
    Ok((pipe.diameter / 1000.0, slope))
}

fn same_place(a: &Point3DElevation, b: &Point3DElevation) -> bool {
    (a.easting - b.easting).hypot(a.northing - b.northing) < 1e-3
}

/// Hydraulic analysis of storm sewer using Manning's
pub struct StormSewerAnalyzer;

impl StormSewerAnalyzer {
    /// Peak flow and hydraulic grade line of each pipe.
    ///
    /// Pipes join where one ends at the plan position another starts. A basin drains into the
    /// pipe that carries its id. Peak flows are added without routing or travel time, and losses
    /// at structures are not included. `tailwater` is the water elevation at the outfalls.
    pub fn analyze(
        network: &DrainageNetwork,
        storm: &DesignStorm,
        tailwater: f64,
    ) -> Result<StormSewerResults, DrainageError> {
        let pipes = &network.pipes;
        if let Some(b) = network.basins.iter().find(|b| !pipes.iter().any(|p| p.id == b.id)) {
            return Err(DrainageError::InvalidNetwork(format!("basin {} drains into no pipe", b.name)));
        }
        let order = Self::upstream_first(pipes)?;
        let downstream = |i: usize| (0..pipes.len()).filter(move |&j| j != i && same_place(&pipes[i].end_point, &pipes[j].start_point));

        let mut flows: Vec<f64> = pipes
            .iter()
            .map(|p| network.basins.iter().filter(|b| b.id == p.id).map(|b| RationalMethodAnalyzer::peak_flow(b, storm)).sum())
            .collect();
        for &i in &order {
            let mut out = downstream(i);
            if let Some(j) = out.next() {
                if out.next().is_some() {
                    return Err(DrainageError::InvalidNetwork(format!("flow splits after pipe {:?}", pipes[i].id)));
                }
                flows[j] += flows[i];
            }
        }

        let mut results = StormSewerResults {
            network_id: network.id,
            pipe_results: Vec::new(),
            structure_results: Vec::new(),
            surcharged_pipes: Vec::new(),
            flooding: Vec::new(),
        };
        let mut hgl = vec![tailwater; pipes.len()]; // at the upstream end of each pipe
        for &i in order.iter().rev() {
            let below = downstream(i).next().map_or(tailwater, |j| hgl[j]);
            let r = Self::analyze_pipe(&pipes[i], flows[i], below)?;
            hgl[i] = r.upstream_hgl;
            if r.surcharged {
                results.surcharged_pipes.push(pipes[i].id);
            }
            results.pipe_results.push(r);
        }
        results.pipe_results.reverse();

        for structure in &network.structures {
            let level = (0..pipes.len())
                .flat_map(|i| [(pipes[i].start_point, hgl[i]), (pipes[i].end_point, downstream(i).next().map_or(tailwater, |j| hgl[j]))])
                .filter(|(at, _)| same_place(at, &structure.location))
                .map(|(_, h)| h)
                .reduce(f64::max)
                .ok_or(DrainageError::StructureNotFound(structure.id))?;
            let flooded = level > structure.rim_elevation;
            if flooded {
                results.flooding.push(FloodingInfo { structure_id: structure.id, depth: level - structure.rim_elevation });
            }
            results.structure_results.push(StructureHydraulicResult { structure_id: structure.id, hgl: level, flooded });
        }
        Ok(results)
    }

    /// Pipe indices with every pipe after the ones that flow into it.
    fn upstream_first(pipes: &[DrainagePipe]) -> Result<Vec<usize>, DrainageError> {
        let mut order: Vec<usize> = Vec::with_capacity(pipes.len());
        while order.len() < pipes.len() {
            let next = (0..pipes.len()).find(|i| {
                !order.contains(i) && (0..pipes.len()).all(|j| j == *i || order.contains(&j) || !same_place(&pipes[j].end_point, &pipes[*i].start_point))
            });
            order.push(next.ok_or_else(|| DrainageError::InvalidNetwork("pipes form a loop".to_string()))?);
        }
        Ok(order)
    }

    fn analyze_pipe(
        pipe: &DrainagePipe,
        flow: f64,
        downstream_hgl: f64,
    ) -> Result<PipeHydraulicResult, DrainageError> {
        let (d, slope) = pipe_geometry(pipe)?;
        let capacity = full_flow(d, pipe.manning_n, slope);
        let normal = normal_depth(d, pipe.manning_n, slope, flow);
        let (full_area, _, _) = wetted(d, d);
        // slope needed to push the flow through the full section: Sf = S (Q / Qfull)²
        let friction_slope = slope * (flow / capacity).powi(2);
        // the pipe runs full if it is over capacity or drowned at its outlet
        let full = flow > capacity || downstream_hgl >= pipe.end_invert + d;
        let upstream_hgl = if full {
            (downstream_hgl.max(pipe.end_invert + d) + friction_slope * pipe.length).max(pipe.start_invert + normal)
        } else {
            downstream_hgl.max(pipe.start_invert + normal)
        };
        let area = if full { full_area } else { wetted(d, normal).0 };
        Ok(PipeHydraulicResult {
            pipe_id: pipe.id,
            flow,
            capacity,
            velocity: if area > 0.0 { flow / area } else { 0.0 },
            normal_depth: normal,
            critical_depth: critical_depth(d, flow),
            friction_slope,
            upstream_hgl,
            downstream_hgl,
            surcharged: upstream_hgl > pipe.start_invert + d + 1e-9,
            flow_excess: (flow - capacity).max(0.0),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StormSewerResults {
    pub network_id: FeatureId,
    pub pipe_results: Vec<PipeHydraulicResult>,
    pub structure_results: Vec<StructureHydraulicResult>,
    pub surcharged_pipes: Vec<FeatureId>,
    pub flooding: Vec<FloodingInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PipeHydraulicResult {
    pub pipe_id: FeatureId,
    pub flow: f64,
    pub capacity: f64,
    pub velocity: f64,
    pub normal_depth: f64,
    pub critical_depth: f64,
    pub friction_slope: f64,
    pub upstream_hgl: f64,
    pub downstream_hgl: f64,
    pub surcharged: bool,
    pub flow_excess: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructureHydraulicResult {
    pub structure_id: FeatureId,
    pub hgl: f64,
    /// The grade line is above the rim.
    pub flooded: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloodingInfo {
    pub structure_id: FeatureId,
    pub depth: f64,
}

/// Culvert hydraulic analysis
pub struct CulvertAnalyzer;

impl CulvertAnalyzer {
    /// Headwater of a circular concrete culvert with a square-edged headwall (FHWA HDS-5),
    /// the larger of inlet and outlet control.
    ///
    /// Headwater and tailwater are depths above the inlet and outlet inverts. Outlet control
    /// assumes full flow, which HDS-5 accepts while the headwater is at least 0.75 D.
    pub fn analyze(
        culvert: &DrainagePipe,
        tailwater: f64,
        flow: f64,
    ) -> Result<CulvertResult, DrainageError> {
        let (d, slope) = pipe_geometry(culvert).map_err(|e| DrainageError::InvalidCulvert(e.to_string()))?;
        if culvert.material != PipeMaterial::Concrete {
            return Err(DrainageError::InvalidCulvert("inlet coefficients are implemented for concrete pipe only".to_string()));
        }
        if !(flow > 0.0) {
            return Err(DrainageError::InvalidCulvert("flow must be positive".to_string()));
        }
        let (area, perimeter, _) = wetted(d, d);
        let dc = critical_depth(d, flow);

        // Inlet control, HDS-5 chart 1 scale 1
        let q = 1.811 * flow / (area * d.sqrt());
        let unsubmerged = |q: f64| {
            let dc = critical_depth(d, q * area * d.sqrt() / 1.811);
            let a = wetted(d, dc).0;
            let velocity = q * area * d.sqrt() / 1.811 / a;
            (dc + velocity * velocity / (2.0 * G)) / d + 0.0098 * q.powf(2.0) - 0.5 * slope
        };
        let submerged = |q: f64| 0.0398 * q * q + 0.67 - 0.5 * slope;
        let hw_inlet = d * if q <= 3.5 {
            unsubmerged(q)
        } else if q >= 4.0 {
            submerged(q)
        } else {
            let t = (q - 3.5) / 0.5;
            (1.0 - t) * unsubmerged(3.5) + t * submerged(4.0)
        };

        // Outlet control: entrance (0.5), friction and exit losses for full flow
        let velocity = flow / area;
        let r = area / perimeter;
        let losses = (1.0 + 0.5 + 19.63 * culvert.manning_n.powi(2) * culvert.length / r.powf(4.0 / 3.0)) * velocity * velocity / (2.0 * G);
        let hw_outlet = tailwater.max((dc + d) / 2.0) + losses - culvert.length * slope;

        // at the outlet: the greater of tailwater and normal depth under inlet control, critical depth otherwise
        let inlet = hw_inlet > hw_outlet;
        let depth = tailwater.max(if inlet { normal_depth(d, culvert.manning_n, slope, flow) } else { dc }).min(d);
        Ok(CulvertResult {
            culvert_id: culvert.id,
            flow,
            headwater: hw_inlet.max(hw_outlet),
            tailwater,
            control_type: if inlet { ControlType::InletControl } else { ControlType::OutletControl },
            outlet_velocity: flow / wetted(d, depth).0,
            headwater_inlet: hw_inlet,
            headwater_outlet: hw_outlet,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlType {
    InletControl,
    OutletControl,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CulvertResult {
    pub culvert_id: FeatureId,
    pub flow: f64,
    pub headwater: f64,
    pub tailwater: f64,
    pub control_type: ControlType,
    pub outlet_velocity: f64,
    pub headwater_inlet: f64,
    pub headwater_outlet: f64,
}

/// Open channel hydraulics
pub struct OpenChannelAnalyzer;

impl OpenChannelAnalyzer {
    /// Normal depth for trapezoidal channel
    pub fn normal_depth_trapezoidal(
        bottom_width: f64,
        side_slope: f64, // H:V
        slope: f64,
        manning_n: f64,
        flow: f64,
    ) -> Result<f64, DrainageError> {
        if !(bottom_width >= 0.0 && side_slope >= 0.0 && slope > 0.0 && manning_n > 0.0 && flow > 0.0) {
            return Err(DrainageError::InsufficientData("slope, roughness and flow must be positive".to_string()));
        }
        solve_depth(|y| {
            let area = (bottom_width + side_slope * y) * y;
            manning(area, bottom_width + 2.0 * y * (1.0 + side_slope * side_slope).sqrt(), manning_n, slope) - flow
        })
    }

    /// Critical depth for trapezoidal channel
    pub fn critical_depth_trapezoidal(
        bottom_width: f64,
        side_slope: f64,
        flow: f64,
    ) -> Result<f64, DrainageError> {
        // Q² T = g A³
        solve_depth(|y| {
            let area = (bottom_width + side_slope * y) * y;
            G * area.powi(3) - flow * flow * (bottom_width + 2.0 * side_slope * y)
        })
    }

    /// Shear stress and scour check
    pub fn shear_stress(
        depth: f64,
        slope: f64,
        density: f64, // kg/m³ (water = 1000)
    ) -> f64 {
        // τ = γ * d * S
        density * G * depth * slope // Pa
    }

    /// Maximum permissible velocity for channel lining
    pub fn max_permissible_velocity(lining: ChannelLining) -> f64 {
        match lining {
            ChannelLining::Earth => 0.6,
            ChannelLining::Grass => 1.2,
            ChannelLining::Riprap => 3.0,
            ChannelLining::Concrete => 6.0,
            ChannelLining::Geotextile => 2.0,
            ChannelLining::Custom(v) => v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ChannelLining {
    Earth,
    Grass,
    Riprap,
    Concrete,
    Geotextile,
    Custom(f64),
}

/// Detention/Retention pond design
pub struct PondDesigner;

impl PondDesigner {
    /// Design detention pond for peak flow attenuation
    pub fn design_detention_pond(
        inflow_hydrograph: &[(f64, f64)], // (time_min, flow_m3s)
        target_outflow: f64,
        max_depth: f64,
        side_slope: f64,
    ) -> Result<PondDesign, DrainageError> {
        if !(max_depth > 0.0 && side_slope >= 0.0 && target_outflow >= 0.0) || inflow_hydrograph.windows(2).any(|w| w[1].0 <= w[0].0) {
            return Err(DrainageError::InsufficientData("depth must be positive and hydrograph times increasing".to_string()));
        }
        // storage over time, with the outflow at its target whenever there is water to release
        let (mut storage, mut max_storage) = (0.0f64, 0.0f64);
        for w in inflow_hydrograph.windows(2) {
            let seconds = (w[1].0 - w[0].0) * 60.0;
            storage = (storage + (0.5 * (w[0].1 + w[1].1) - target_outflow) * seconds).max(0.0);
            max_storage = max_storage.max(storage);
        }

        // square pond: V = b² h + 2 b z h² + 4/3 z² h³
        let (h, z) = (max_depth, side_slope);
        let c = 4.0 / 3.0 * z * z * h * h * h - max_storage;
        if c >= 0.0 {
            return Err(DrainageError::HydraulicFailed(format!("{max_storage:.1} m³ does not fill a pond {h} m deep with these side slopes")));
        }
        let bottom_width = (-2.0 * z * h * h + (4.0 * z * z * h.powi(4) - 4.0 * h * c).sqrt()) / (2.0 * h);
        let bottom_length = bottom_width;

        Ok(PondDesign {
            storage_volume: max_storage,
            max_depth,
            bottom_width,
            bottom_length,
            side_slope,
            top_width: bottom_width + 2.0 * max_depth * side_slope,
            top_length: bottom_length + 2.0 * max_depth * side_slope,
            freeboard: 0.3,
            outlet_config: OutletConfig::default(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PondDesign {
    pub storage_volume: f64,
    pub max_depth: f64,
    pub bottom_width: f64,
    pub bottom_length: f64,
    pub side_slope: f64,
    pub top_width: f64,
    pub top_length: f64,
    pub freeboard: f64,
    pub outlet_config: OutletConfig,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OutletConfig {
    pub orifice_diameter: f64,
    pub orifice_invert: f64,
    pub weir_length: f64,
    pub weir_elevation: f64,
}

/// Water quality / BMP design
pub struct WaterQualityDesigner;

impl WaterQualityDesigner {
    /// Water quality volume in m³ by the Simple Method: P Rv A. `impervious_pct` is a fraction, 0 to 1.
    pub fn water_quality_volume(
        drainage_area: f64, // ha
        impervious_pct: f64,
        rainfall_depth: f64, // mm
    ) -> f64 {
        let rv = 0.05 + 0.9 * impervious_pct; // Runoff coefficient
        rainfall_depth / 1000.0 * rv * drainage_area * 10_000.0
    }

    /// Size bioretention cell
    pub fn bioretention_sizing(
        wqv: f64, // m³
        ponding_depth: f64, // m
        media_depth: f64, // m
        porosity: f64,
        _drainage_area: f64, // ha
    ) -> BioretentionDesign {
        let surface_area = wqv / (ponding_depth + media_depth * porosity);
        
        BioretentionDesign {
            surface_area,
            ponding_depth,
            media_depth,
            porosity,
            underdrain_diameter: 0.15,
            overflow_elevation: ponding_depth * 0.8,
            mulch_depth: 0.075,
            planting_soil_depth: media_depth - 0.15,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BioretentionDesign {
    pub surface_area: f64,
    pub ponding_depth: f64,
    pub media_depth: f64,
    pub porosity: f64,
    pub underdrain_diameter: f64,
    pub overflow_elevation: f64,
    pub mulch_depth: f64,
    pub planting_soil_depth: f64,
}

#[derive(Debug, Error)]
pub enum DrainageError {
    #[error("Invalid drainage network: {0}")]
    InvalidNetwork(String),
    #[error("Hydraulic calculation failed: {0}")]
    HydraulicFailed(String),
    #[error("Pipe not found: {0:?}")]
    PipeNotFound(FeatureId),
    #[error("Structure not found: {0:?}")]
    StructureNotFound(FeatureId),
    #[error("Basin not found: {0:?}")]
    BasinNotFound(FeatureId),
    #[error("Invalid culvert parameters: {0}")]
    InvalidCulvert(String),
    #[error("Convergence failed in hydraulic calculation")]
    ConvergenceFailed,
    #[error("Insufficient data: {0}")]
    InsufficientData(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rational_method() {
        let basin = DrainageBasin {
            id: FeatureId::new(),
            name: "Test".to_string(),
            boundary: vec![],
            area: 50000.0, // 5 ha
            time_of_concentration: 15.0,
            runoff_coefficient: 0.6,
            design_storm: DesignStorm {
                return_period: 10,
                duration: 30.0,
                intensity: 50.0,
                method: StormMethod::Rational,
            },
        };
        
        let storm = DesignStorm {
            return_period: 10,
            duration: 30.0,
            intensity: 50.0,
            method: StormMethod::Rational,
        };
        
        let flow = RationalMethodAnalyzer::peak_flow(&basin, &storm);
        // 50 mm/hr over 5 ha: 0.6 * (0.05 / 3600) * 50000 = 0.4167 m³/s
        assert!((flow - 0.417).abs() < 0.01);
    }

    #[test]
    fn test_open_channel() {
        let depth = OpenChannelAnalyzer::normal_depth_trapezoidal(
            2.0,  // bottom width
            2.0,  // 2:1 side slope
            0.001, // slope
            0.03,  // manning's n
            1.0,   // 1 m³/s
        ).unwrap();
        
        // put back into Manning's equation
        let (a, p) = (2.0 * depth + 2.0 * depth * depth, 2.0 + 2.0 * depth * 5f64.sqrt());
        assert!((a / 0.03 * (a / p).powf(2.0 / 3.0) * 0.001f64.sqrt() - 1.0).abs() < 1e-9, "{depth}");
    }

    #[test]
    fn test_critical_depth() {
        let depth = OpenChannelAnalyzer::critical_depth_trapezoidal(
            2.0, 2.0, 1.0
        ).unwrap();
        // Froude number 1
        let a = 2.0 * depth + 2.0 * depth * depth;
        assert!(((2.0 + 4.0 * depth) / (9.81 * a.powi(3)) - 1.0).abs() < 1e-9, "{depth}");
        // rectangular: (q²/g)^(1/3)
        assert!((OpenChannelAnalyzer::critical_depth_trapezoidal(2.0, 0.0, 4.0).unwrap() - (4.0f64 / 9.81).cbrt()).abs() < 1e-9);
    }

    fn pipe(diameter: f64, from: (f64, f64), to: (f64, f64)) -> DrainagePipe {
        DrainagePipe {
            id: FeatureId::new(), pipe_type: DrainagePipeType::Circular, material: PipeMaterial::Concrete,
            diameter, length: (to.0 - from.0).abs(), start_invert: from.1, end_invert: to.1, slope: 0.0,
            start_point: Point3DElevation::new(from.0, 0.0, from.1), end_point: Point3DElevation::new(to.0, 0.0, to.1),
            manning_n: 0.013, capacity: None,
        }
    }

    #[test]
    fn circular_pipe_hydraulics() {
        // 600 mm at 1 %, n 0.013: 0.614 m³/s full, and half of that at half depth
        let full = full_flow(0.6, 0.013, 0.01);
        assert!((full - 0.614).abs() < 1e-3, "{full}");
        assert!((normal_depth(0.6, 0.013, 0.01, full / 2.0) - 0.3).abs() < 1e-9);
        assert_eq!(normal_depth(0.6, 0.013, 0.01, 2.0 * full), 0.6);
        let yc = critical_depth(0.6, 0.3);
        let (a, _, t) = wetted(0.6, yc);
        assert!((0.09 * t / (9.81 * a.powi(3)) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn storm_sewer_adds_flows_and_backs_up() {
        let storm = DesignStorm { return_period: 10, duration: 10.0, intensity: 36.0, method: StormMethod::Rational };
        let mut net = DrainageNetwork::new("N".to_string());
        // listed downstream first on purpose
        net.add_pipe(pipe(600.0, (100.0, 9.0), (200.0, 8.0)));
        net.add_pipe(pipe(600.0, (0.0, 10.0), (100.0, 9.0)));
        for p in net.pipes.clone() {
            // C I A / 360 = 1 x 36 x 2 / 360 = 0.2 m³/s each
            net.add_basin(DrainageBasin { id: p.id, name: "B".to_string(), boundary: vec![], area: 20_000.0, time_of_concentration: 10.0, runoff_coefficient: 1.0, design_storm: storm.clone() });
        }
        net.add_structure(DrainageStructure { id: FeatureId::new(), structure_type: DrainageStructureType::Manhole, location: Point3DElevation::new(100.0, 0.0, 12.0), rim_elevation: 12.0, invert_elevations: vec![], diameter: 1.2, depth: 3.0, grate_type: None });

        let free = StormSewerAnalyzer::analyze(&net, &storm, 8.0).unwrap();
        let by = |r: &StormSewerResults, i: usize| r.pipe_results.iter().find(|p| p.pipe_id == net.pipes[i].id).unwrap().clone();
        assert!((by(&free, 1).flow - 0.2).abs() < 1e-12 && (by(&free, 0).flow - 0.4).abs() < 1e-12);
        assert!(free.surcharged_pipes.is_empty() && !free.structure_results[0].flooded);
        assert!((free.structure_results[0].hgl - 9.0 - by(&free, 0).normal_depth).abs() < 1e-9);

        // a high tailwater fills both pipes: the grade line rises by Sf L = fall x (Q/Qfull)²
        let drowned = StormSewerAnalyzer::analyze(&net, &storm, 12.0).unwrap();
        let rise = (0.4 / full_flow(0.6, 0.013, 0.01)).powi(2);
        assert!((drowned.structure_results[0].hgl - 12.0 - rise).abs() < 1e-9);
        assert_eq!((drowned.surcharged_pipes.len(), drowned.flooding.len()), (2, 1));

        net.add_pipe(pipe(600.0, (200.0, 8.0), (0.0, 7.0)));
        assert!(StormSewerAnalyzer::analyze(&net, &storm, 8.0).is_err(), "a loop");
    }

    #[test]
    fn culvert_controls() {
        // 1.2 m pipe, 30 m long, 2.8 m³/s
        let steep = CulvertAnalyzer::analyze(&pipe(1200.0, (0.0, 10.0), (30.0, 9.4)), 0.5, 2.8).unwrap();
        assert_eq!(steep.control_type, ControlType::InletControl);
        // Ku Q / (A D^0.5) = 4.09, submerged: HW/D = 0.0398 x 4.09² + 0.67 - 0.01
        assert!((steep.headwater / 1.2 - 1.3268).abs() < 2e-3, "{}", steep.headwater / 1.2);
        let drowned = CulvertAnalyzer::analyze(&pipe(1200.0, (0.0, 10.0), (30.0, 9.9)), 2.0, 2.8).unwrap();
        assert_eq!(drowned.control_type, ControlType::OutletControl);
        // V²/2g = 0.3124; 1.5 + 19.63 x 0.013² x 30 / 0.3^(4/3) = 1.9955
        assert!((drowned.headwater - (2.0 + 1.9955 * 0.3124 - 0.1)).abs() < 2e-3, "{}", drowned.headwater);
        let mut steel = pipe(1200.0, (0.0, 10.0), (30.0, 9.4));
        steel.material = PipeMaterial::Steel;
        assert!(CulvertAnalyzer::analyze(&steel, 0.5, 2.8).is_err());
    }

    #[test]
    fn ponds_hold_the_excess_volume() {
        // a triangle peaking at 2 m³/s after 30 min, released at 1: 1800 x 1 / 2 = 900 m³ above 1 m³/s
        let pond = PondDesigner::design_detention_pond(&[(0.0, 0.0), (15.0, 1.0), (30.0, 2.0), (45.0, 1.0), (60.0, 0.0)], 1.0, 2.0, 3.0).unwrap();
        assert!((pond.storage_volume - 900.0).abs() < 1e-9);
        let (b, t) = (pond.bottom_width, pond.top_width);
        assert!((2.0 / 3.0 * (b * b + t * t + b * t) - 900.0).abs() < 1e-6);
        // 25 mm over 1 ha, half impervious: 0.025 x 0.5 x 10000
        assert!((WaterQualityDesigner::water_quality_volume(1.0, 0.5, 25.0) - 125.0).abs() < 1e-9);
    }

    #[test]
    fn time_of_concentration_formulas() {
        let storm = DesignStorm { return_period: 10, duration: 30.0, intensity: 50.0, method: StormMethod::Rational };
        let basin = DrainageBasin { id: FeatureId::new(), name: String::new(), boundary: vec![], area: 1.0, time_of_concentration: 0.0, runoff_coefficient: 0.6, design_storm: storm };
        let tc = |m, l, s| RationalMethodAnalyzer::time_of_concentration(&basin, m, l, s);
        // 0.0195 x 1000^0.77 x 0.01^-0.385 = 0.0195 x 204.17 x 5.888
        assert!((tc(TcMethod::Kirpich, 1000.0, 0.01).unwrap() - 23.44).abs() < 0.02);
        // 1.8 x 0.5 x sqrt(400 ft) / 1 %^(1/3)
        assert!((tc(TcMethod::FAA, 121.92, 0.01).unwrap() - 18.0).abs() < 1e-9);
        assert!(tc(TcMethod::SCS, 100.0, 0.01).is_err() && tc(TcMethod::Kirpich, 0.0, 0.01).is_err());
    }

    /// Worked examples of FHWA HEC-22, 4th edition (2024); printed to three figures.
    #[test]
    fn hec_22_examples() {
        const FT: f64 = 0.3048;
        const CFS: f64 = FT * FT * FT;
        let near = |got: f64, printed: f64| assert!((got / printed - 1.0).abs() < 0.01, "{got} is not {printed}");
        // 4.3: rational method, 43.3 acres; the manual rounds the unit factor 1.0083 to 1
        for (c, inches, cfs) in [(0.235, 1.9, 19.3), (0.315, 2.3, 31.4)] {
            let storm = DesignStorm { return_period: 10, duration: 60.0, intensity: inches * 25.4, method: StormMethod::Rational };
            let basin = DrainageBasin { id: FeatureId::new(), name: String::new(), boundary: vec![], area: 43.3 * 4046.8564224, time_of_concentration: 0.0, runoff_coefficient: c, design_storm: storm.clone() };
            near(RationalMethodAnalyzer::peak_flow(&basin, &storm) / CFS, cfs * 1.0083);
        }
        // 6.1: a trapezoidal channel 1.6 ft deep carries 55.7 ft3/s
        near(OpenChannelAnalyzer::normal_depth_trapezoidal(2.6 * FT, 3.0, 0.01, 0.03, 55.7 * CFS).unwrap() / FT, 1.6);
        // 9.1: 21 inch concrete and 24 inch corrugated pipe, full
        near(full_flow(1.75 * FT, 0.013, 0.015) / CFS, 19.3);
        near(full_flow(2.0 * FT, 0.017, 0.015) / CFS, 21.1);
    }
}
