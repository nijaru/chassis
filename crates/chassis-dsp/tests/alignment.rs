//! Whole-frame probe alignment, ambiguity and gain recovery.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{gain::reduction_db, response::locate_probe};
use heap::HeapProbe;

#[test]
fn bipolar_search_matches_exact_bit_agreement_at_every_offset() {
    // Four bipolar products sum to 4 minus twice the Hamming distance.
    let samples = |bits: u32, index: usize| if bits & (1 << index) == 0 { -1. } else { 1. };
    let guard = HeapProbe::start();
    for pattern in 0_u32..16 {
        let probe: [f64; 4] = core::array::from_fn(|i| samples(pattern, i));
        for bits in 0_u32..256 {
            let capture: [f64; 8] = core::array::from_fn(|i| samples(bits, i));
            let mut scores: [(usize, f64); 5] = core::array::from_fn(|i| {
                let differences = (((bits >> i) & 15) ^ pattern).count_ones();
                (i, 1. - f64::from(differences) * 0.5)
            });
            scores.sort_unstable_by(|(i, a), (j, b)| b.abs().total_cmp(&a.abs()).then(i.cmp(j)));
            let hit = locate_probe(&probe, &capture);
            if scores[0].1 == 0. {
                assert!(hit.is_none());
            } else {
                let hit = hit.unwrap();
                assert_eq!(hit.offset, scores[0].0);
                assert_eq!(hit.correlation.to_bits(), scores[0].1.to_bits());
                assert_eq!(hit.runner_up_magnitude, Some(scores[1].1.abs()));
            }
        }
    }
    guard.assert_empty();
}

#[test]
fn full_overlap_at_both_edges_recovers_applied_gain() {
    let probe = [0.5_f32, 0.25, -1., 0.125, -0.75, -0.5, 0.25];
    let guard = HeapProbe::start();
    for offset in [0, 1, 8, 16] {
        for gain in [-0.1, 0.1, -10., 10.] {
            let mut capture = [0.; 23];
            for (i, sample) in probe.iter().enumerate() {
                capture[offset + i] = f64::from(*sample) * gain;
            }
            let hit = locate_probe(&probe, &capture).unwrap();
            assert_eq!(hit.offset, offset);
            assert!((hit.correlation - gain.signum()).abs() < 1e-14);
            assert!(hit.runner_up_magnitude.unwrap() < 0.9);
            let expected = if gain.abs() < 1. { 20. } else { -20. };
            for (input, output) in probe.iter().zip(&capture[hit.offset..]) {
                assert!((reduction_db(*input, *output).unwrap() - expected).abs() < 1e-12);
            }
        }
    }
    guard.assert_empty();
}

#[test]
fn noisy_match_and_repeated_inversion_expose_competing_windows() {
    let probe = [1., 1., -1., 1.];
    let capture = [0., 1., 1., -1., 1., 0., -2., -2., 2., -2.];
    let tied = locate_probe(&probe, &capture).unwrap();
    assert_eq!(tied.offset, 1);
    assert_eq!(tied.runner_up_magnitude, Some(1.));
    let mut noisy = capture;
    noisy[1] += 0.25;
    let hit = locate_probe(&probe, &noisy).unwrap();
    assert_eq!(hit.offset, 6);
    assert_eq!(hit.correlation.to_bits(), (-1_f64).to_bits());
    let expected = 4.25 / (4. * (3. + 1.25_f64.powi(2))).sqrt();
    assert!((hit.runner_up_magnitude.unwrap() - expected).abs() < 1e-14);
    let noisy_hit = locate_probe(&probe, &noisy[..6]).unwrap();
    assert_eq!(noisy_hit.offset, 1);
    assert!((noisy_hit.correlation - expected).abs() < 1e-14);
    let restricted = locate_probe(&probe, &noisy[1..5]).unwrap();
    assert_eq!(restricted.offset, 0);
    assert!((restricted.correlation - expected).abs() < 1e-14);
    assert_eq!(restricted.runner_up_magnitude, None);
}

#[test]
fn window_scales_are_independent_even_at_opposite_finite_extremes() {
    let tiny = f64::from_bits(1);
    for (p, y) in [(tiny, f64::MAX), (f64::MAX, tiny)] {
        let hit = locate_probe(&[p, -p, p], &[p, 0., -y, y, -y]).unwrap();
        assert_eq!(hit.offset, 2);
        assert_eq!(hit.correlation.to_bits(), (-1_f64).to_bits());
    }
}

#[test]
fn invalid_samples_silence_and_orthogonality_give_no_match() {
    let guard = HeapProbe::start();
    assert!(locate_probe::<f64, _>(&[], &[1.]).is_none());
    assert!(locate_probe(&[1., 2.], &[1.]).is_none());
    assert!(locate_probe(&[0., 0.], &[1., 2.]).is_none());
    assert!(locate_probe(&[1., 2.], &[0.; 8]).is_none());
    assert!(locate_probe(&[1., 1.], &[-1., 1., -1.]).is_none());
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(locate_probe(&[bad, 1.], &[1., 1.]).is_none());
        assert!(locate_probe(&[1., 1.], &[1., 1., 0., bad]).is_none());
    }
    guard.assert_empty();
}
