use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProjectBuilding {
    pub id: String,
    pub kind: String,
    pub x: f64,
    pub z: f64,
    pub rotation: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProjectLayout {
    pub buildings: Vec<ProjectBuilding>,
    pub width: u32,
    pub depth: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SceneMetrics {
    pub building_count: usize,
    pub residential_units: u64,
    pub mesh_vertex_budget: u64,
    pub draw_call_budget: u64,
}

/// Residences per building type. Must match `units` in `src/lib/buildings.ts`
/// (a test below pins every type so the two stay in step).
pub fn units_for_kind(kind: &str) -> u64 {
    match kind {
        "tower" => 120,
        // Phase 2 is the same tower sold off-plan; "phase2" is the legacy name
        "construction" | "phase2" => 120,
        "midrise" | "mid-rise" => 40,
        // a villa block is three villas
        "villa" | "villa-block" => 3,
        "najdi" => 1,
        "townhouse" => 4,
        _ => 0,
    }
}

pub fn calculate_scene_metrics(layout: &ProjectLayout) -> SceneMetrics {
    let residential_units = layout
        .buildings
        .iter()
        .map(|building| units_for_kind(&building.kind))
        .sum();
    let building_count = layout.buildings.len();
    SceneMetrics {
        building_count,
        residential_units,
        mesh_vertex_budget: building_count as u64 * 1_024,
        draw_call_budget: building_count as u64,
    }
}

pub fn validate_layout(layout: &ProjectLayout) -> Result<(), String> {
    if layout.width == 0 || layout.depth == 0 {
        return Err("Project bounds must be greater than zero".into());
    }
    if layout
        .buildings
        .iter()
        .any(|building| building.id.trim().is_empty())
    {
        return Err("Building IDs must not be empty".into());
    }
    let mut seen = std::collections::HashSet::new();
    if let Some(dup) = layout
        .buildings
        .iter()
        .find(|building| !seen.insert(building.id.as_str()))
    {
        return Err(format!("Duplicate building ID: {}", dup.id));
    }
    if layout.buildings.iter().any(|building| {
        !building.x.is_finite() || !building.z.is_finite() || !building.rotation.is_finite()
    }) {
        return Err("Building positions must be finite numbers".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn building(id: &str, kind: &str) -> ProjectBuilding {
        ProjectBuilding {
            id: id.into(),
            kind: kind.into(),
            x: 0.0,
            z: 0.0,
            rotation: 0.0,
        }
    }

    #[test]
    fn calculates_residential_units() {
        let layout = ProjectLayout {
            buildings: vec![building("t1", "tower"), building("m1", "midrise")],
            width: 100,
            depth: 100,
        };
        let metrics = calculate_scene_metrics(&layout);
        assert_eq!(metrics.residential_units, 160);
        assert_eq!(metrics.draw_call_budget, 2);
    }

    #[test]
    fn units_match_the_app_building_table() {
        // mirrors BUILDINGS in src/lib/buildings.ts
        for (kind, units) in [
            ("tower", 120),
            ("midrise", 40),
            ("villa", 3),
            ("najdi", 1),
            ("townhouse", 4),
            ("construction", 120),
            ("amenity", 0),
            ("mosque", 0),
            ("mall", 0),
            ("school", 0),
            ("souq", 0),
            ("office", 0),
            ("gate", 0),
            ("clubhouse", 0),
            ("clinic", 0),
            ("hotel", 0),
            ("sales", 0),
            ("expo", 0),
            ("roundabout", 0),
            ("parking", 0),
        ] {
            assert_eq!(units_for_kind(kind), units, "{kind}");
        }
    }

    #[test]
    fn demo_compound_counts_like_the_hud() {
        // 6 towers, 4 mid-rises, 1 Phase 2, 2 villa blocks, 1 townhouse row, 1 Najdi villa
        let mut buildings = Vec::new();
        for (i, kind) in ["tower"; 6]
            .iter()
            .chain(["midrise"; 4].iter())
            .chain(
                [
                    "construction",
                    "villa",
                    "villa",
                    "townhouse",
                    "najdi",
                    "mosque",
                    "school",
                ]
                .iter(),
            )
            .enumerate()
        {
            buildings.push(building(&format!("b{i}"), kind));
        }
        let metrics = calculate_scene_metrics(&ProjectLayout {
            buildings,
            width: 20,
            depth: 20,
        });
        assert_eq!(
            metrics.residential_units,
            6 * 120 + 4 * 40 + 120 + 2 * 3 + 4 + 1
        );
    }

    #[test]
    fn validates_bounds_ids_and_positions() {
        assert!(validate_layout(&ProjectLayout {
            buildings: vec![],
            width: 0,
            depth: 100
        })
        .is_err());
        assert!(validate_layout(&ProjectLayout {
            buildings: vec![building(" ", "tower")],
            width: 10,
            depth: 10
        })
        .is_err());
        assert!(validate_layout(&ProjectLayout {
            buildings: vec![building("a", "tower"), building("a", "villa")],
            width: 10,
            depth: 10
        })
        .is_err());
        let mut nan = building("n", "tower");
        nan.x = f64::NAN;
        assert!(validate_layout(&ProjectLayout {
            buildings: vec![nan],
            width: 10,
            depth: 10
        })
        .is_err());
        assert!(validate_layout(&ProjectLayout {
            buildings: vec![building("ok", "souq")],
            width: 10,
            depth: 10
        })
        .is_ok());
    }

    #[test]
    fn layout_round_trips_through_json() {
        let layout = ProjectLayout {
            buildings: vec![building("t1", "tower")],
            width: 20,
            depth: 20,
        };
        let json = serde_json::to_string(&layout).unwrap();
        assert_eq!(
            serde_json::from_str::<ProjectLayout>(&json).unwrap(),
            layout
        );
    }
}
