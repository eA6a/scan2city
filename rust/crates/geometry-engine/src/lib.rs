use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Footprint {
    pub points: Vec<[f64; 2]>,
}

impl Footprint {
    /// Width (x) and depth (z) of the footprint's bounding box.
    pub fn size(&self) -> (f64, f64) {
        let (mut x0, mut x1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for [x, z] in &self.points {
            x0 = x0.min(*x);
            x1 = x1.max(*x);
            z0 = z0.min(*z);
            z1 = z1.max(*z);
        }
        if self.points.is_empty() {
            (0.0, 0.0)
        } else {
            (x1 - x0, z1 - z0)
        }
    }
}

/// Shoelace area of a simple polygon (either winding).
pub fn polygon_area(points: &[[f64; 2]]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..points.len() {
        let next = (i + 1) % points.len();
        sum += points[i][0] * points[next][1] - points[next][0] * points[i][1];
    }
    sum.abs() * 0.5
}

/// One grid cell of the master plan, in metres.
pub const CELL_M: f64 = 15.0;

/// Plot size in cells (x by z) per building type; mirrors `w`/`d` in `src/lib/buildings.ts`.
pub fn plot_cells(kind: &str) -> (f64, f64) {
    match kind {
        "tower" | "midrise" | "mid-rise" | "construction" | "phase2" | "mosque" | "parking"
        | "najdi" | "office" | "clinic" | "hotel" | "sales" => (2.0, 2.0),
        "villa" | "villa-block" | "school" | "townhouse" | "souq" | "clubhouse" => (3.0, 2.0),
        "gate" => (3.0, 1.0),
        "expo" => (5.0, 4.0),
        "amenity" | "mall" | "roundabout" => (3.0, 3.0),
        _ => (1.0, 1.0),
    }
}

/// Building outline centred on its plot, in metres (the plot less a landscaped margin).
pub fn building_footprint(kind: &str) -> Footprint {
    let (cw, cd) = plot_cells(kind);
    let width = cw * CELL_M * 0.92;
    let depth = cd * CELL_M * 0.92;
    Footprint {
        points: vec![
            [-width / 2.0, -depth / 2.0],
            [width / 2.0, -depth / 2.0],
            [width / 2.0, depth / 2.0],
            [-width / 2.0, depth / 2.0],
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_of_unit_square_and_degenerate_shapes() {
        assert_eq!(
            polygon_area(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]),
            1.0
        );
        assert_eq!(
            polygon_area(&[[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]),
            1.0
        );
        assert_eq!(polygon_area(&[[0.0, 0.0], [1.0, 1.0]]), 0.0);
    }

    #[test]
    fn footprints_follow_plot_sizes() {
        let tower = building_footprint("tower");
        let (w, d) = tower.size();
        assert!((w - 27.6).abs() < 1e-9 && (d - 27.6).abs() < 1e-9);
        let (w, d) = building_footprint("souq").size();
        assert!(w > d, "souq is a 3x2 plot");
        assert!((polygon_area(&building_footprint("mall").points) - (41.4 * 41.4)).abs() < 1e-6);
    }
}
