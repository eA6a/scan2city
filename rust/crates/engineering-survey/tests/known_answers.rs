//! Known-answer tests for COGO (bearings clockwise from grid north, radians).

use engineering_geometry::primitives::FeatureId;
use engineering_survey::cogo::CogoEngine;
use engineering_survey::primitives::CogoPoint;
use std::f64::consts::{FRAC_PI_2, PI};

fn pt(n: f64, e: f64) -> CogoPoint {
    CogoPoint { id: FeatureId::new(), northing: n, easting: e, elevation: None, description: String::new() }
}

#[test]
fn inverse_of_a_3_4_5_triangle() {
    let r = CogoEngine::inverse(&pt(1000.0, 2000.0), &pt(1004.0, 2003.0)).unwrap();
    assert!((r.distance - 5.0).abs() < 1e-12);
    assert!((r.bearing - (3.0f64).atan2(4.0)).abs() < 1e-12); // N 36.87° E
}

#[test]
fn cardinal_bearings() {
    let o = pt(0.0, 0.0);
    for ((n, e), b) in [((1.0, 0.0), 0.0), ((0.0, 1.0), FRAC_PI_2), ((-1.0, 0.0), PI), ((0.0, -1.0), 3.0 * FRAC_PI_2)] {
        let r = CogoEngine::inverse(&o, &pt(n, e)).unwrap();
        assert!((r.bearing - b).abs() < 1e-12, "to ({n},{e}): {}", r.bearing);
    }
}

#[test]
fn forward_then_inverse_round_trips() {
    let a = pt(5000.0, 3000.0);
    let b = CogoEngine::forward(&a, 2.345, 123.456);
    let r = CogoEngine::inverse(&a, &b).unwrap();
    assert!((r.distance - 123.456).abs() < 1e-9);
    assert!((r.bearing - 2.345).abs() < 1e-12);
}

#[test]
fn area_of_a_rectangle() {
    let ring = [pt(0.0, 0.0), pt(0.0, 30.0), pt(20.0, 30.0), pt(20.0, 0.0)];
    assert!((CogoEngine::area_by_coordinates(&ring) - 600.0).abs() < 1e-9);
}
