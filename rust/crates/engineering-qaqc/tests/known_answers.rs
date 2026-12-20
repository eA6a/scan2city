//! Known-answer tests for accuracy statistics (hand-computed values).

use engineering_qaqc::primitives::{nearest_rank, QualityCategory, StatisticalSummary};
use engineering_qaqc::rmse::{CepSep, RmseResult};

#[test]
fn rmse_mean_and_std_of_a_small_sample() {
    // errors 3, -4: RMSE = sqrt((9 + 16) / 2) = 3.5355..., mean = -0.5, population sd = 3.5
    let s = StatisticalSummary::from_values(&[3.0, -4.0]);
    assert!((s.rmse - 12.5f64.sqrt()).abs() < 1e-12);
    assert!((s.mean + 0.5).abs() < 1e-12);
    assert!((s.std_dev - 3.5).abs() < 1e-12);
}

#[test]
fn nearest_rank_percentiles() {
    let v: Vec<f64> = (1..=20).map(f64::from).collect(); // 1..20
    assert_eq!(nearest_rank(&v, 0.95), 19.0); // ceil(19.0) = 19th value
    assert_eq!(nearest_rank(&v, 0.50), 10.0);
    assert_eq!(nearest_rank(&v, 1.00), 20.0);
    assert_eq!(nearest_rank(&v, 0.0), 1.0);
}

#[test]
fn percentiles_use_error_magnitudes() {
    // One large negative error must show up in the 95% figure.
    let mut e = vec![0.01; 19];
    e.push(-0.50);
    let s = StatisticalSummary::from_values(&e);
    assert_eq!(s.percentile_99, 0.50);
    let r = RmseResult::new(QualityCategory::Vertical, &e, 0.2).unwrap();
    assert_eq!(r.percentile_99, 0.50);
}

#[test]
fn sep_pairs_each_points_own_errors() {
    // Point A: (h 3, v 4) -> 5. Point B: (h 4, v 0) -> 4. Sorting h and v separately would
    // pair (3, 0) and (4, 4) -> 3 and 5.66; the right 3D errors are 4 and 5.
    let c = CepSep::from_errors(&[3.0, 4.0], &[4.0, 0.0]);
    assert_eq!(c.sep_50, 4.0);
    assert_eq!(c.sep_95, 5.0);
    assert_eq!(c.cep_50, 3.0);
    assert_eq!(c.cep_95, 4.0);
}
