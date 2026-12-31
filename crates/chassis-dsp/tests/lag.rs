//! Bounded lag search against explicit index pairs and integer dot products.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::response::{correlation, estimate_lag, locate_probe};
use heap::HeapProbe;

#[test]
fn exhaustive_unequal_bipolar_captures_match_sorted_scores() {
    for bits in 0..2048 {
        let sign = |i: usize| if bits & (1 << i) == 0 { -1_i32 } else { 1 };
        let x: [_; 5] = std::array::from_fn(sign);
        let y: [_; 6] = std::array::from_fn(|i| sign(i + 5));
        for minimum in [2_u16, 4, 5] {
            let mut scores = vec![];
            for lag in -4_isize..=5 {
                let mut dot = 0;
                let mut count = 0;
                for (i, a) in x.iter().enumerate() {
                    if let Some(b) = i.checked_add_signed(lag).and_then(|j| y.get(j)) {
                        dot += a * b;
                        count += 1;
                    }
                }
                if count >= minimum {
                    scores.push((lag, count, f64::from(dot) / f64::from(count)));
                }
            }
            scores.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
            let hit = estimate_lag(&x, &y, isize::MIN..=isize::MAX, usize::from(minimum)).unwrap();
            assert_eq!(
                (hit.lag, hit.overlap),
                (scores[0].0, usize::from(scores[0].1))
            );
            assert_eq!(hit.correlation.to_bits(), scores[0].2.to_bits());
            assert_eq!(hit.runner_up_magnitude, Some(scores[1].2.abs()));
        }
    }
}

#[test]
fn signed_delays_inversion_and_restricted_ranges() {
    let x = [1_f32, -2., 3., 0., -1., 2.];
    let y = [7., 5., -0.5, 1., -1.5, 0., 0.5];
    let guard = HeapProbe::start();
    let hit = estimate_lag(&x, &y, -3..=2, 4).unwrap();
    assert_eq!((hit.lag, hit.overlap), (2, 5));
    assert!(hit.correlation < -0.999_999_999_999);
    let reverse = estimate_lag(&y, &x, -2..=3, 4).unwrap();
    assert_eq!((reverse.lag, reverse.overlap), (-2, 5));
    let partial = estimate_lag(&x, &y, 1..=1, 6).unwrap();
    assert_eq!(Some(partial.correlation), correlation(&x, &y[1..]));
    assert!(partial.correlation.abs() < 1.);
    assert_eq!(partial.runner_up_magnitude, None);
    guard.assert_empty();
}

#[test]
fn minimum_excludes_spurious_edge_matches_and_ties_use_first_lag() {
    let x = [1., 1., -1.];
    let y = [1., -1., 1.];
    let edge = estimate_lag(&x, &y, -2..=0, 1).unwrap();
    assert_eq!(edge.lag, -2);
    let interior = estimate_lag(&x, &y, -2..=0, 3).unwrap();
    assert_eq!(interior.lag, 0);
    assert!((interior.correlation + 1. / 3.).abs() < 1e-15);
    let tie = estimate_lag(&[1.; 5], &[-1.; 5], -2..=2, 3).unwrap();
    assert_eq!(tie.lag, -2);
    assert_eq!(tie.runner_up_magnitude, Some(1.));
}

#[test]
fn silence_is_skipped_but_zero_is_a_score_even_at_extreme_levels() {
    let tiny = f64::from_bits(1);
    let x = [tiny, tiny];
    let y = [f64::MAX, -f64::MAX, 0., 0.];
    let guard = HeapProbe::start();
    let hit = estimate_lag(&x, &y, 0..=0, 2).unwrap();
    assert_eq!(Some(hit.correlation), Some(0.));
    assert_eq!(locate_probe(&x, &y[..2]), None);
    let hit = estimate_lag(&x, &y, 0..=2, 2).unwrap();
    assert_eq!(hit.lag, 1);
    assert_eq!(hit.runner_up_magnitude, Some(0.));
    assert_eq!(estimate_lag(&x, &y, 2..=2, 2), None);
    guard.assert_empty();
}

#[test]
fn invalid_samples_outside_overlap_and_impossible_ranges_return_no_match() {
    let guard = HeapProbe::start();
    let x = [1.; 4];
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let y = [bad, 1., 1., 1.];
        assert_eq!(estimate_lag(&x, &y, 1..=2, 2), None);
        assert_eq!(estimate_lag(&y, &x, -2..=-1, 2), None);
    }
    for range in [
        isize::MIN..=-4,
        4..=isize::MAX,
        std::ops::RangeInclusive::new(2, 1),
    ] {
        assert_eq!(estimate_lag(&x, &x, range, 1), None);
    }
    for minimum in [0, 5, usize::MAX] {
        assert_eq!(estimate_lag(&x, &x, -1..=1, minimum), None);
    }
    assert_eq!(estimate_lag(&x[..0], &x, 0..=0, 1), None);
    guard.assert_empty();
}
