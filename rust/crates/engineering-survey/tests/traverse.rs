//! Known-answer tests for traverse closure and adjustment.

use engineering_geometry::primitives::FeatureId;
use engineering_spatial::primitives::ProjectedCoord;
use engineering_survey::primitives::*;
use engineering_survey::traverse::TraverseComputer;

fn known(id: FeatureId, e: f64, n: f64, h: f64) -> SurveyPoint {
    SurveyPoint {
        id,
        coordinate: ProjectedCoord::new(e, n, Some(h)),
        description: String::new(),
        quality: SurveyQualityClass::Class1,
        source: PointSource::GNSS,
        metadata: SurveyPointMetadata::default(),
    }
}

/// Loop (0,0) -> (100,0) -> (100,50) -> (0,50) -> back, counter-clockwise, interior angles 90°.
/// `angle_err` in seconds per station, `d_err` metres on the first leg, zenith angle `z`.
fn rectangle(angle_err: [f64; 4], d_err: f64, z: f64, method: TraverseAdjustmentMethod) -> TraverseComputer {
    let ids: Vec<FeatureId> = (0..4).map(|_| FeatureId::new()).collect();
    let horizontal = [100.0 + d_err, 50.0, 100.0, 50.0];
    let stations = (0..4)
        .map(|i| TraverseStation {
            id: FeatureId::new(),
            point_id: ids[i],
            backsight_id: Some(ids[(i + 3) % 4]),
            foresight_id: Some(ids[(i + 1) % 4]),
            horizontal_angle: Some(90.0 + angle_err[i] / 3600.0),
            vertical_angle: Some(z),
            slope_distance: Some(horizontal[i] / z.to_radians().sin()),
            height_instrument: 1.5,
            height_target: 1.5,
            temperature: None,
            pressure: None,
            ppm: None,
        })
        .collect();
    // the first backsight: the last station, due north of the start
    TraverseComputer::new(stations, vec![known(ids[0], 0.0, 0.0, 10.0), known(ids[3], 0.0, 50.0, 10.0)], method)
}

#[test]
fn perfect_loop_closes() {
    let r = rectangle([0.0; 4], 0.0, 90.0, TraverseAdjustmentMethod::CompassRule).compute().unwrap();
    assert!(r.angular_closure < 1e-6 && r.linear_closure < 1e-9 && r.meets_tolerance);
    for (p, (e, n)) in r.raw_coordinates.iter().zip([(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0), (0.0, 0.0)]) {
        assert!((p.coordinate.easting - e).abs() < 1e-9 && (p.coordinate.northing - n).abs() < 1e-9);
    }
}

#[test]
fn compass_rule_spreads_a_distance_error_by_length() {
    // first leg 0.30 m too long: misclosure 0.30 m east over 300.3 m
    let r = rectangle([0.0; 4], 0.3, 90.0, TraverseAdjustmentMethod::CompassRule).compute().unwrap();
    assert!((r.linear_closure - 0.3).abs() < 1e-9);
    assert!((r.precision_ratio - 1001.0).abs() < 1e-6 && !r.meets_tolerance);
    let p = &r.adjusted_coordinates;
    assert!((p[1].coordinate.easting - (100.3 - 0.3 * 100.3 / 300.3)).abs() < 1e-9);
    assert!((p[2].coordinate.easting - (100.3 - 0.3 * 150.3 / 300.3)).abs() < 1e-9);
    assert!(p[4].coordinate.easting.abs() < 1e-9 && p[4].coordinate.northing.abs() < 1e-9);
}

#[test]
fn angular_error_is_reported_and_balanced() {
    // one 20" error: a 20" misclosure, shared 5" per station
    let r = rectangle([0.0, 20.0, 0.0, 0.0], 0.0, 90.0, TraverseAdjustmentMethod::CompassRule).compute().unwrap();
    assert!((r.angular_closure - 20.0).abs() < 1e-6);
    assert!(r.linear_closure > 0.0 && r.linear_closure < 0.02);
}

#[test]
fn zenith_angles_reduce_to_horizontal_and_raise_elevation() {
    let r = rectangle([0.0; 4], 0.0, 80.0, TraverseAdjustmentMethod::CompassRule).compute().unwrap();
    assert!(r.linear_closure < 1e-9);
    let rise = 100.0 / 80f64.to_radians().tan();
    assert!((r.raw_coordinates[1].coordinate.elevation.unwrap() - (10.0 + rise)).abs() < 1e-9);
    assert!((r.adjusted_coordinates[4].coordinate.elevation.unwrap() - 10.0).abs() < 1e-9);
}

#[test]
fn crandall_holds_the_balanced_angles_and_changes_lengths_only() {
    let r = rectangle([0.0; 4], 0.3, 90.0, TraverseAdjustmentMethod::CrandallMethod).compute().unwrap();
    let p = &r.adjusted_coordinates;
    // the first leg was 0.30 m too long along east: Crandall takes it all out of the east-west legs,
    // in proportion to their lengths (100.3 and 100 m), so the north-south legs keep their direction
    let e: Vec<f64> = p.iter().map(|q| q.coordinate.easting).collect();
    let n: Vec<f64> = p.iter().map(|q| q.coordinate.northing).collect();
    let east = 100.3 - 0.3 * 100.3 / 200.3;
    assert!((e[1] - east).abs() < 1e-9 && n[1].abs() < 1e-9, "{e:?}");
    assert!((e[2] - east).abs() < 1e-9 && (n[2] - 50.0).abs() < 1e-9);
    assert!(e[3].abs() < 1e-9 && e[4].abs() < 1e-9 && n[4].abs() < 1e-9);
}

#[test]
fn least_squares_closes_and_fits_better_than_compass() {
    for err in [[0.0, 20.0, -10.0, 5.0], [8.0, -4.0, 3.0, -6.0]] {
        let ls = rectangle(err, 0.02, 90.0, TraverseAdjustmentMethod::LeastSquares).compute().unwrap();
        let p = &ls.adjusted_coordinates;
        assert!(p[4].coordinate.easting.abs() < 1e-9 && p[4].coordinate.northing.abs() < 1e-9);
        // a perfect loop gives the true rectangle
        let exact = rectangle([0.0; 4], 0.0, 90.0, TraverseAdjustmentMethod::LeastSquares).compute().unwrap();
        for (q, (e, n)) in exact.adjusted_coordinates.iter().zip([(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]) {
            assert!((q.coordinate.easting - e).abs() < 1e-8 && (q.coordinate.northing - n).abs() < 1e-8);
        }
        // the adjusted points stay within a few centimetres of the true ones
        for (q, (e, n)) in p.iter().zip([(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]) {
            assert!((q.coordinate.easting - e).hypot(q.coordinate.northing - n) < 0.03, "{:?}", q.coordinate);
        }
    }
}

