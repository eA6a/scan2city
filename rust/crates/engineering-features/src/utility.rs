//! Utility network engineering: water, sewer, storm, gas, electric, telecom

use crate::primitives::*;
use engineering_geometry::primitives::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use std::collections::{HashMap, HashSet};

/// Utility network design and analysis
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UtilityNetwork {
    pub id: FeatureId,
    pub name: String,
    pub utility_type: UtilityType,
    pub segments: Vec<UtilitySegment>,
    pub structures: Vec<UtilityStructure>,
}

impl UtilityNetwork {
    pub fn new(name: String, utility_type: UtilityType) -> Self {
        Self {
            id: FeatureId::new(),
            name,
            utility_type,
            segments: Vec::new(),
            structures: Vec::new(),
        }
    }

    pub fn add_segment(&mut self, segment: UtilitySegment) {
        self.segments.push(segment);
    }

    pub fn add_structure(&mut self, structure: UtilityStructure) {
        self.structures.push(structure);
    }

    /// Validate network connectivity
    pub fn validate_topology(&self) -> Result<TopologyReport, UtilityError> {
        let errors = Vec::new();
        let mut warnings = Vec::new();

        // Check for dangling segments
        let mut connections: HashMap<Point3DElevation, Vec<FeatureId>> = HashMap::new();
        
        for seg in &self.segments {
            connections.entry(seg.start_point).or_default().push(seg.id);
            connections.entry(seg.end_point).or_default().push(seg.id);
        }

        for (point, segs) in &connections {
            if segs.len() == 1 {
                // Check if it's a structure
                let has_structure = self.structures.iter().any(|s| s.location == *point);
                if !has_structure {
                    warnings.push(TopologyIssue {
                        severity: Severity::Warning,
                        element_id: segs[0],
                        message: "Dangling segment endpoint".to_string(),
                        suggestion: "Add structure or connect to another segment".to_string(),
                    });
                }
            }
        }

        // Check structure connectivity
        for structure in &self.structures {
            let connected = self.segments.iter().any(|s| 
                s.start_point == structure.location || s.end_point == structure.location
            );
            if !connected {
                warnings.push(TopologyIssue {
                    severity: Severity::Warning,
                    element_id: structure.id,
                    message: "Isolated structure".to_string(),
                    suggestion: "Connect to network segments".to_string(),
                });
            }
        }

        Ok(TopologyReport {
            network_id: self.id,
            segment_count: self.segments.len(),
            structure_count: self.structures.len(),
            errors,
            warnings,
        })
    }

    /// Segments reached from a point, nearest first. With `max_distance`, those that start
    /// within that length of pipe.
    pub fn trace(
        &self,
        start_point: Point3DElevation,
        direction: TraceDirection,
        max_distance: Option<f64>,
    ) -> Result<Vec<FeatureId>, UtilityError> {
        let mut visited = HashSet::new();
        let mut found = HashSet::new();
        let mut result = Vec::new();
        let mut queue = vec![(0.0f64, start_point)];

        while let Some(nearest) = (0..queue.len()).min_by(|&a, &b| queue[a].0.total_cmp(&queue[b].0)) {
            let (distance, current) = queue.swap_remove(nearest);
            if max_distance.is_some_and(|m| distance > m) || !visited.insert(current) {
                continue;
            }
            for seg in &self.segments {
                let next = if seg.start_point == current && direction != TraceDirection::Upstream {
                    seg.end_point
                } else if seg.end_point == current && direction != TraceDirection::Downstream {
                    seg.start_point
                } else {
                    continue;
                };
                if found.insert(seg.id) {
                    result.push(seg.id);
                }
                queue.push((distance + seg.length, next));
            }
        }

        Ok(result)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TraceDirection {
    Upstream,
    Downstream,
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopologyReport {
    pub network_id: FeatureId,
    pub segment_count: usize,
    pub structure_count: usize,
    pub errors: Vec<TopologyIssue>,
    pub warnings: Vec<TopologyIssue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopologyIssue {
    pub severity: Severity,
    pub element_id: FeatureId,
    pub message: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// Water network hydraulic analysis
pub struct WaterNetworkAnalyzer;

impl WaterNetworkAnalyzer {
    /// Velocity and Hazen-Williams head loss of each water pipe for its given flow. Pressures
    /// and the split of flow between pipes are not solved.
    pub fn analyze_hydraulics(
        network: &UtilityNetwork,
        demands: &HashMap<FeatureId, f64>, // L/s
        roughness: f64, // C factor
    ) -> Result<HydraulicResults, UtilityError> {
        let mut results = HydraulicResults {
            network_id: network.id,
            pipe_flows: HashMap::new(),
            pipe_velocities: HashMap::new(),
            headlosses: HashMap::new(),
            deficiencies: Vec::new(),
        };

        for seg in &network.segments {
            if seg.utility_type != UtilityType::Water { continue; }
            
            let flow = demands.get(&seg.id).copied().ok_or_else(|| UtilityError::InsufficientData(format!("no flow for pipe {:?}", seg.id)))?; // L/s
            let diameter_m = seg.diameter / 1000.0; // mm to m
            let area = std::f64::consts::PI * diameter_m * diameter_m / 4.0;
            let velocity = (flow / 1000.0) / area; // m/s
            
            let headloss = if flow > 0.0 {
                // SI form: flow in m³/s
                10.67 * seg.length * (flow / 1000.0 / roughness).powf(1.852) / diameter_m.powf(4.8704)
            } else { 0.0 };
            
            results.pipe_flows.insert(seg.id, flow);
            results.pipe_velocities.insert(seg.id, velocity);
            results.headlosses.insert(seg.id, headloss);
            
            if velocity > 2.0 {
                results.deficiencies.push(Deficiency {
                    element_id: seg.id,
                    deficiency_type: DeficiencyType::ExcessiveVelocity,
                    value: velocity,
                    limit: 2.0,
                    message: format!("Velocity {:.2} m/s exceeds 2.0 m/s", velocity),
                });
            }
            
            if headloss > 10.0 {
                results.deficiencies.push(Deficiency {
                    element_id: seg.id,
                    deficiency_type: DeficiencyType::ExcessiveHeadloss,
                    value: headloss,
                    limit: 10.0,
                    message: format!("Headloss {:.2} m exceeds 10 m", headloss),
                });
            }
        }

        Ok(results)
    }

    /// Not implemented: the flow available at a hydrant needs a solved pressure network.
    pub fn fire_flow_analysis(
        _network: &UtilityNetwork,
        _fire_demand: f64, // L/s
        _min_pressure: f64, // kPa
    ) -> Result<FireFlowResults, UtilityError> {
        Err(UtilityError::HydraulicFailed("fire flow analysis is not implemented".to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HydraulicResults {
    pub network_id: FeatureId,
    pub pipe_flows: HashMap<FeatureId, f64>,     // L/s
    pub pipe_velocities: HashMap<FeatureId, f64>, // m/s
    pub headlosses: HashMap<FeatureId, f64>,     // m
    pub deficiencies: Vec<Deficiency>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FireFlowResults {
    pub network_id: FeatureId,
    pub available_flows: HashMap<FeatureId, f64>,    // L/s
    pub residual_pressures: HashMap<FeatureId, f64>, // kPa
    pub passed: HashMap<FeatureId, bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Deficiency {
    pub element_id: FeatureId,
    pub deficiency_type: DeficiencyType,
    pub value: f64,
    pub limit: f64,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeficiencyType {
    ExcessiveVelocity,
    ExcessiveHeadloss,
    InsufficientPressure,
    InadequateFireFlow,
    PipeUndersized,
    StructureDeficient,
}

/// Sewer network hydraulic analysis
pub struct SewerNetworkAnalyzer;

impl SewerNetworkAnalyzer {
    /// Manning's equation for gravity sewer
    pub fn analyze_manning(
        network: &UtilityNetwork,
        flows: &HashMap<FeatureId, f64>, // m³/s
        manning_n: f64,
    ) -> Result<SewerHydraulicResults, UtilityError> {
        let mut results = SewerHydraulicResults {
            network_id: network.id,
            pipe_capacities: HashMap::new(),
            pipe_flows: HashMap::new(),
            pipe_velocities: HashMap::new(),
            pipe_depths: HashMap::new(),
            surcharged: Vec::new(),
        };

        for seg in &network.segments {
            if seg.utility_type != UtilityType::Sewer && seg.utility_type != UtilityType::StormDrain { 
                continue; 
            }
            
            let flow = flows.get(&seg.id).copied().unwrap_or(0.0); // m³/s
            let diameter = seg.diameter / 1000.0; // m
            let slope = seg.slope;
            
            if !(diameter > 0.0 && slope > 0.0 && manning_n > 0.0) {
                return Err(UtilityError::HydraulicFailed(format!("pipe {:?} needs a positive diameter and slope", seg.id)));
            }
            let capacity = crate::drainage::full_flow(diameter, manning_n, slope);
            let depth = crate::drainage::normal_depth(diameter, manning_n, slope, flow);
            let depth_ratio = depth / diameter;
            let area = crate::drainage::wetted(diameter, depth).0;
            let velocity = if area > 0.0 { flow / area } else { 0.0 };

            results.pipe_capacities.insert(seg.id, capacity);
            results.pipe_flows.insert(seg.id, flow);
            results.pipe_velocities.insert(seg.id, velocity);
            results.pipe_depths.insert(seg.id, depth);
            
            if depth_ratio > 0.85 {
                results.surcharged.push(SurchargeInfo {
                    pipe_id: seg.id,
                    depth_ratio,
                    flow,
                    capacity,
                });
            }
        }

        Ok(results)
    }

    /// Check minimum slopes per standards
    pub fn check_minimum_slopes(network: &UtilityNetwork) -> Vec<SlopeViolation> {
        let mut violations = Vec::new();
        
        let min_slopes = [
            (100.0, 0.006),  // 100mm
            (150.0, 0.004),  // 150mm
            (200.0, 0.0025), // 200mm
            (250.0, 0.002),  // 250mm
            (300.0, 0.0015), // 300mm
            (375.0, 0.0012), // 375mm
            (450.0, 0.001),  // 450mm
            (525.0, 0.0008), // 525mm
            (600.0, 0.0006), // 600mm
        ];
        
        for seg in &network.segments {
            if seg.utility_type != UtilityType::Sewer { continue; }
            
            let min_slope = min_slopes.iter()
                .find(|(d, _)| seg.diameter <= *d)
                .map(|(_, s)| *s)
                .unwrap_or(0.0005);
            
            if seg.slope < min_slope {
                violations.push(SlopeViolation {
                    pipe_id: seg.id,
                    diameter: seg.diameter,
                    actual_slope: seg.slope,
                    min_slope,
                    deficiency: (min_slope - seg.slope) / min_slope * 100.0,
                });
            }
        }
        
        violations
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SewerHydraulicResults {
    pub network_id: FeatureId,
    pub pipe_capacities: HashMap<FeatureId, f64>, // m³/s
    pub pipe_flows: HashMap<FeatureId, f64>,
    pub pipe_velocities: HashMap<FeatureId, f64>,
    pub pipe_depths: HashMap<FeatureId, f64>, // m
    pub surcharged: Vec<SurchargeInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurchargeInfo {
    pub pipe_id: FeatureId,
    pub depth_ratio: f64,
    pub flow: f64,
    pub capacity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlopeViolation {
    pub pipe_id: FeatureId,
    pub diameter: f64,
    pub actual_slope: f64,
    pub min_slope: f64,
    pub deficiency: f64, // percentage
}

/// Electrical network analysis
pub struct ElectricalNetworkAnalyzer;

impl ElectricalNetworkAnalyzer {
    /// Resistive voltage drop of balanced three-phase loads (line voltage; reactance neglected)
    pub fn voltage_drop(
        network: &UtilityNetwork,
        loads: &HashMap<FeatureId, f64>, // kW
        power_factor: f64,
        source_voltage: f64, // V
    ) -> Result<VoltageDropResults, UtilityError> {
        let mut results = VoltageDropResults {
            network_id: network.id,
            segment_voltage_drops: HashMap::new(),
            segment_currents: HashMap::new(),
            violations: Vec::new(),
        };

        if !(source_voltage > 0.0 && power_factor > 0.0 && power_factor <= 1.0) {
            return Err(UtilityError::InsufficientData("voltage must be positive and the power factor in (0, 1]".to_string()));
        }
        let sqrt3 = 3f64.sqrt();

        for seg in &network.segments {
            if seg.utility_type != UtilityType::Electric { continue; }
            
            let load = loads.get(&seg.id).copied().unwrap_or(0.0); // kW
            let current = load * 1000.0 / (sqrt3 * source_voltage * power_factor);
            
            let resistance_per_km = Self::resistance_per_km(seg.material, seg.diameter)?;
            let length_km = seg.length / 1000.0;
            let voltage_drop = sqrt3 * current * resistance_per_km * length_km * power_factor;
            let voltage_drop_pct = voltage_drop / source_voltage * 100.0;
            
            results.segment_voltage_drops.insert(seg.id, voltage_drop);
            results.segment_currents.insert(seg.id, current);
            
            if voltage_drop_pct > 3.0 {
                results.violations.push(VoltageViolation {
                    segment_id: seg.id,
                    voltage_drop_pct,
                    limit_pct: 3.0,
                    message: format!("Voltage drop {:.1}% exceeds 3%", voltage_drop_pct),
                });
            }
        }

        Ok(results)
    }

    fn resistance_per_km(material: PipeMaterial, diameter_mm: f64) -> Result<f64, UtilityError> {
        let resistivity = match material {
            PipeMaterial::Copper => 0.021,
            PipeMaterial::Steel => 0.15,
            PipeMaterial::Aluminum => 0.034,
            _ => return Err(UtilityError::InsufficientData(format!("{material:?} is not a conductor"))),
        };
        
        let area_mm2 = std::f64::consts::PI * (diameter_mm / 2.0).powi(2);
        Ok(resistivity / area_mm2 * 1000.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoltageDropResults {
    pub network_id: FeatureId,
    pub segment_voltage_drops: HashMap<FeatureId, f64>,
    pub segment_currents: HashMap<FeatureId, f64>,
    pub violations: Vec<VoltageViolation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoltageViolation {
    pub segment_id: FeatureId,
    pub voltage_drop_pct: f64,
    pub limit_pct: f64,
    pub message: String,
}

#[derive(Debug, Error)]
pub enum UtilityError {
    #[error("Invalid network topology: {0}")]
    InvalidTopology(String),
    #[error("Hydraulic calculation failed: {0}")]
    HydraulicFailed(String),
    #[error("Element not found: {0:?}")]
    ElementNotFound(FeatureId),
    #[error("Invalid utility type for operation: {0:?}")]
    InvalidUtilityType(UtilityType),
    #[error("Convergence failed")]
    ConvergenceFailed,
    #[error("Insufficient data: {0}")]
    InsufficientData(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_utility_network() {
        let mut network = UtilityNetwork::new("Test Water".to_string(), UtilityType::Water);
        assert_eq!(network.utility_type, UtilityType::Water);
    }

    #[test]
    fn test_sewer_minimum_slopes() {
        let mut network = UtilityNetwork::new("Test Sewer".to_string(), UtilityType::Sewer);
        
        network.add_segment(UtilitySegment {
            id: FeatureId::new(),
            utility_type: UtilityType::Sewer,
            material: PipeMaterial::PVC,
            diameter: 150.0,
            start_point: Point3DElevation::new(0.0, 0.0, 100.0),
            end_point: Point3DElevation::new(100.0, 0.0, 99.5),
            depth: 2.0,
            slope: 0.002, // Below minimum 0.004 for 150mm
            length: 100.0,
            network_id: FeatureId::new(),
        });
        
        let violations = SewerNetworkAnalyzer::check_minimum_slopes(&network);
        assert_eq!(violations.len(), 1);
        assert!((violations[0].min_slope - 0.004).abs() < 0.0001);
    }

    fn segment(utility_type: UtilityType, material: PipeMaterial, diameter: f64, from: f64, to: f64) -> UtilitySegment {
        UtilitySegment {
            id: FeatureId::new(), utility_type, material, diameter,
            start_point: Point3DElevation::new(from, 0.0, 0.0), end_point: Point3DElevation::new(to, 0.0, 0.0),
            depth: 1.0, slope: 0.01, length: (to - from).abs(), network_id: FeatureId::new(),
        }
    }

    #[test]
    fn hazen_williams_head_loss() {
        // 50 L/s through 1000 m of 250 mm pipe, C 130
        let mut net = UtilityNetwork::new("W".to_string(), UtilityType::Water);
        net.add_segment(segment(UtilityType::Water, PipeMaterial::PVC, 250.0, 0.0, 1000.0));
        let id = net.segments[0].id;
        let r = WaterNetworkAnalyzer::analyze_hydraulics(&net, &HashMap::from([(id, 50.0)]), 130.0).unwrap();
        // S = 10.67 (0.05/130)^1.852 / 0.25^4.8704
        assert!((r.headlosses[&id] - 4.32).abs() < 0.01, "{}", r.headlosses[&id]);
        assert!((r.pipe_velocities[&id] - 1.0186).abs() < 1e-3);
        assert!(WaterNetworkAnalyzer::analyze_hydraulics(&net, &HashMap::new(), 130.0).is_err());
        assert!(WaterNetworkAnalyzer::fire_flow_analysis(&net, 30.0, 140.0).is_err());
    }

    #[test]
    fn trace_follows_direction_and_distance() {
        let mut net = UtilityNetwork::new("S".to_string(), UtilityType::Sewer);
        for k in 0..3 {
            net.add_segment(segment(UtilityType::Sewer, PipeMaterial::PVC, 150.0, k as f64 * 100.0, (k + 1) as f64 * 100.0));
        }
        let ids: Vec<_> = net.segments.iter().map(|s| s.id).collect();
        let from = Point3DElevation::new(100.0, 0.0, 0.0);
        assert_eq!(net.trace(from, TraceDirection::Downstream, None).unwrap(), ids[1..]);
        assert_eq!(net.trace(from, TraceDirection::Upstream, None).unwrap(), ids[..1]);
        assert_eq!(net.trace(from, TraceDirection::Downstream, Some(50.0)).unwrap(), ids[1..2]);
    }

    #[test]
    fn three_phase_voltage_drop() {
        // dV = P R L / V: 40 kW at 400 V over 100 m of 10 mm copper (0.2674 ohm/km)
        let mut net = UtilityNetwork::new("E".to_string(), UtilityType::Electric);
        net.add_segment(segment(UtilityType::Electric, PipeMaterial::Copper, 10.0, 0.0, 100.0));
        let id = net.segments[0].id;
        let r = ElectricalNetworkAnalyzer::voltage_drop(&net, &HashMap::from([(id, 40.0)]), 0.8, 400.0).unwrap();
        assert!((r.segment_voltage_drops[&id] - 2.674).abs() < 1e-3, "{}", r.segment_voltage_drops[&id]);
        assert!((r.segment_currents[&id] - 72.17).abs() < 0.01);
    }
}
