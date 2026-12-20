//! Known-answer tests: surfaces with closed-form areas, volumes and contours.
//! Points are fed in scrambled order, as real survey / LiDAR points arrive.

use engineering_geometry::primitives::{CrsRef, Point2D, Point3D};
use engineering_geometry::geometries::EngineeringPolygon;
use engineering_terrain::analysis::ContourParams;
use engineering_terrain::tin::{interpolate, tin_contours, EngineeringTIN, TinBuilder};
use engineering_terrain::volume::{tin_volume_above_datum, VolumeParams};

/// (n x n) grid over [0, size]^2 with z = f(x, y), inserted in a scrambled order.
fn grid_tin(n: usize, size: f64, f: impl Fn(f64, f64) -> f64) -> EngineeringTIN {
    let mut pts = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let (x, y) = (i as f64 * size / (n - 1) as f64, j as f64 * size / (n - 1) as f64);
            pts.push(Point3D::new(x, y, f(x, y)));
        }
    }
    // Deterministic scramble (LCG-driven Fisher-Yates).
    let mut s = 12345u64;
    for k in (1..pts.len()).rev() {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        pts.swap(k, (s >> 33) as usize % (k + 1));
    }
    let mut b = TinBuilder::new(CrsRef::wgs84());
    for p in pts {
        b.add_point(p);
    }
    b.build().expect("TIN builds")
}

fn square(size: f64) -> EngineeringPolygon {
    EngineeringPolygon::from_exterior(vec![
        Point2D::new(0.0, 0.0),
        Point2D::new(size, 0.0),
        Point2D::new(size, size),
        Point2D::new(0.0, size),
        Point2D::new(0.0, 0.0),
    ])
}

#[test]
fn tin_of_scattered_grid_covers_the_hull_exactly() {
    let tin = grid_tin(11, 10.0, |x, y| 2.0 * x + 3.0 * y + 5.0);
    // Planar triangulation of 121 points with 40 on the hull: 2n - 2 - h triangles.
    assert_eq!(tin.triangle_count(), 2 * 121 - 2 - 40);
    assert!((tin.total_area_2d() - 100.0).abs() < 1e-9, "2D area {}", tin.total_area_2d());
}

#[test]
fn interpolation_reproduces_a_plane() {
    let tin = grid_tin(11, 10.0, |x, y| 2.0 * x + 3.0 * y + 5.0);
    for (x, y) in [(3.3, 7.7), (0.1, 0.1), (9.95, 4.2), (5.0, 5.0)] {
        let z = interpolate(&tin, x, y).expect("inside the TIN");
        assert!((z - (2.0 * x + 3.0 * y + 5.0)).abs() < 1e-9, "z({x},{y}) = {z}");
    }
}

#[test]
fn volume_above_datum_matches_the_integral() {
    // Integral of 2x + 3y + 5 over [0,10]^2 = 1000 + 1500 + 500 = 3000 m^3.
    let tin = grid_tin(11, 10.0, |x, y| 2.0 * x + 3.0 * y + 5.0);
    let params = VolumeParams { cell_size: 0.5, ..Default::default() };
    let r = tin_volume_above_datum(&tin, 0.0, &square(10.0), &params).expect("volume");
    assert!((r.net_volume - 3000.0).abs() < 1e-6, "net volume {}", r.net_volume);
    assert!((r.total_area - 100.0).abs() < 1e-9, "area {}", r.total_area);
}

#[test]
fn contours_of_a_ramp_are_straight_full_width_lines() {
    // z = x: the contour at elevation k is the line x = k, 10 m long.
    let tin = grid_tin(11, 10.0, |x, _| x);
    let params = ContourParams { interval: 1.0, min_elevation: Some(1.0), max_elevation: Some(9.0), ..Default::default() };
    let contours = tin_contours(&tin, &params).expect("contours");
    for k in 1..=9 {
        let len: f64 = contours
            .iter()
            .filter(|c| (c.elevation - k as f64).abs() < 1e-9)
            .map(|c| c.geometry.length_2d())
            .sum();
        assert!((len - 10.0).abs() < 1e-6, "contour {k}: total length {len}");
    }
}

#[test]
fn sections_and_profiles_follow_a_bend_with_left_negative() {
    // z = 2x + 3y; north 10 m, then east 10 m
    let tin = grid_tin(11, 20.0, |x, y| 2.0 * x + 3.0 * y);
    let line = engineering_geometry::geometries::EngineeringLineString::new_2d(
        vec![Point2D::new(5.0, 5.0), Point2D::new(5.0, 15.0), Point2D::new(15.0, 15.0)],
        engineering_geometry::primitives::CrsRef::wgs84(),
    );
    let params = engineering_terrain::section::SectionParams { width: 4.0, ..Default::default() };
    let s = engineering_terrain::section::tin_cross_sections_at_stations(&tin, &line, &[4.0, 16.0], &params).expect("sections");
    let z = |i: usize, offset: f64| s[i].points.iter().find(|p| (p.offset - offset).abs() < 1e-9).expect("sampled").elevation;
    // heading north at (5, 9): left is west
    assert!((z(0, -2.0) - (2.0 * 3.0 + 27.0)).abs() < 1e-9 && (z(0, 2.0) - (2.0 * 7.0 + 27.0)).abs() < 1e-9);
    // heading east at (11, 15) on the second leg: left is north
    assert!((z(1, -2.0) - (22.0 + 51.0)).abs() < 1e-9 && (z(1, 2.0) - (22.0 + 39.0)).abs() < 1e-9);
    // the surface ends with the triangles
    assert!(interpolate(&tin, -1.0, 5.0).is_err());
}


fn grid(n: u32, cell: f64, z: impl Fn(f64, f64) -> f64) -> engineering_terrain::surface::EngineeringGrid {
    let crs = engineering_geometry::primitives::CrsRef::wgs84();
    let mut g = engineering_terrain::surface::EngineeringGrid::new(Point2D::new(0.0, 0.0), cell, n, n, crs);
    for r in 0..n {
        for c in 0..n {
            let p = g.grid_to_world(r, c);
            g.set(r, c, z(p.x, p.y) as f32);
        }
    }
    g
}

#[test]
fn grid_contours_of_a_ramp_cross_the_grid() {
    // z = x between cell centres 0.5 and 10.5: ten metres of contour at each level
    let params = ContourParams { interval: 2.0, min_elevation: Some(1.0), max_elevation: Some(9.0), ..Default::default() };
    let g = grid(11, 1.0, |x, _| x);
    let lines = engineering_terrain::analysis::grid_contours(&g, &params).unwrap();
    assert_eq!(lines.iter().map(|l| l.elevation).collect::<Vec<_>>(), [2.0, 4.0, 6.0, 8.0]);
    assert!(lines.iter().all(|l| (l.geometry.length_2d() - 10.0).abs() < 1e-5));
    // no contour is as long as 11 m, and a zero interval is refused
    let long = ContourParams { min_length: 11.0, ..params.clone() };
    assert!(engineering_terrain::analysis::grid_contours(&g, &long).unwrap().is_empty());
    assert!(engineering_terrain::analysis::grid_contours(&g, &ContourParams { interval: 0.0, ..params }).is_err());
}

#[test]
fn aspect_is_the_downslope_bearing() {
    use engineering_terrain::analysis::grid_slope_aspect;
    for (a, b, bearing) in [(0.0, -1.0, 0.0), (-1.0, 0.0, 90.0), (0.0, 1.0, 180.0), (1.0, 0.0, 270.0), (-1.0, -1.0, 45.0)] {
        let r = grid_slope_aspect(&grid(3, 2.0, |x, y| a * x + b * y)).unwrap();
        assert!((r.aspect.get(1, 1).unwrap() - bearing).abs() < 1e-3, "{a} {b}");
        let slope = (a * a + b * b as f64).sqrt().atan().to_degrees();
        assert!((r.slope.get(1, 1).unwrap() as f64 - slope).abs() < 1e-3);
    }
}

#[test]
fn hillshade_is_the_angle_to_the_sun() {
    use engineering_terrain::analysis::grid_hillshade;
    let shade = |a: f64, b: f64, az: f64, alt: f64| grid_hillshade(&grid(3, 1.0, |x, y| a * x + b * y), az, alt).unwrap().values.get(1, 1).unwrap();
    // flat: 255 sin 20; a 45 degree slope square to the sun: 255; the same slope turned away: 0
    assert_eq!(shade(0.0, 0.0, 315.0, 20.0), 87.0);
    assert_eq!(shade(-1.0, 0.0, 90.0, 45.0), 255.0);
    assert_eq!(shade(-1.0, 0.0, 270.0, 45.0), 0.0);
}

#[test]
fn curvature_of_a_bowl_and_a_channel() {
    use engineering_terrain::analysis::grid_curvature;
    // z = x^2: all curvature is along the slope, -2; z = x^2 + 10 y: across it
    let r = grid_curvature(&grid(5, 1.0, |x, _| x * x)).unwrap();
    assert!((r.profile.get(2, 2).unwrap() + 2.0).abs() < 1e-4 && r.plan.get(2, 2).unwrap().abs() < 1e-4);
    let r = grid_curvature(&grid(5, 1.0, |x, y| (x - 2.5) * (x - 2.5) + 10.0 * y)).unwrap();
    assert!(r.profile.get(2, 2).unwrap().abs() < 1e-4 && (r.plan.get(2, 2).unwrap() - 2.0).abs() < 1e-4);
    assert!((r.combined.get(2, 2).unwrap() + 2.0).abs() < 1e-4);
}
